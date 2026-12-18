// Supporto al linguaggio: evidenziazione, rientro, commenti e chiusura
// automatica, basati sul parser di Typst compilato in WASM.

import { indentService, indentUnit } from "@codemirror/language";
import {
  EditorSelection,
  EditorState,
  Prec,
  StateEffect,
  StateField,
  type Extension,
  type Range,
} from "@codemirror/state";
import {
  Decoration,
  EditorView,
  ViewPlugin,
  keymap,
  type DecorationSet,
  type ViewUpdate,
} from "@codemirror/view";
import init, { SyntaxDoc } from "../wasm/syntax_wasm";

export const loadSyntax = () => init();

// Stesso ordine di `tag_index` in crates/syntax-wasm.
const TAGS = [
  "comment", "punctuation", "escape", "strong", "emph", "link", "raw", "label", "ref",
  "heading", "list-marker", "list-term", "math-delimiter", "math-operator", "math-paren",
  "keyword", "operator", "number", "string", "function", "interpolated", "error",
];
const MARKS = TAGS.map((tag) => Decoration.mark({ class: `tok-${tag}` }));

const syntaxField = StateField.define<{ doc: SyntaxDoc }>({
  create: (state) => ({ doc: new SyntaxDoc(state.doc.toString()) }),
  update(value, tr) {
    if (!tr.docChanged) return value;
    const changes: [number, number, string][] = [];
    tr.changes.iterChanges((from, to, _fromB, _toB, inserted) => {
      changes.push([from, to, inserted.toString()]);
    });
    // Dall'ultima alla prima: gli offset precedenti restano validi.
    for (const [from, to, insert] of changes.reverse()) value.doc.edit(from, to, insert);
    return { doc: value.doc };
  },
});

export function syntaxContext(state: EditorState, pos: number): string {
  return state.field(syntaxField, false)?.doc.context(pos) ?? "markup";
}

const highlighter = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = this.build(view);
    }
    update(update: ViewUpdate) {
      if (update.docChanged || update.viewportChanged) this.decorations = this.build(update.view);
    }
    build(view: EditorView): DecorationSet {
      const { doc } = view.state.field(syntaxField);
      const ranges: Range<Decoration>[] = [];
      for (const { from, to } of view.visibleRanges) {
        const spans = doc.highlights(from, to);
        for (let i = 0; i < spans.length; i += 3) {
          ranges.push(MARKS[spans[i + 2]].range(spans[i], spans[i + 1]));
        }
      }
      return Decoration.set(ranges, true);
    }
  },
  { decorations: (v) => v.decorations },
);

const indentation = indentService.of((context, pos) => {
  const field = context.state.field(syntaxField, false);
  if (!field) return null;
  let level = field.doc.indent_level(pos);
  if (/^\s*[)\]}]/.test(context.textAfterPos(pos)) && level > 0) level -= 1;
  return level * context.unit;
});

// ---- Chiusura automatica ------------------------------------------------

const PAIRS: Record<string, string> = {
  "(": ")", "[": "]", "{": "}", '"': '"', $: "$", "*": "*", _: "_",
};
const CLOSERS = new Set(Object.values(PAIRS));
const addClosers = StateEffect.define<number[]>();
const dropCloser = StateEffect.define<number>();

/** Posizioni dei delimitatori inseriti automaticamente e non ancora superati. */
const pendingClosers = StateField.define<number[]>({
  create: () => [],
  update(value, tr) {
    let next = value;
    if (tr.docChanged) {
      next = next
        .filter((pos) => !tr.changes.touchesRange(pos, pos + 1) || tr.changes.mapPos(pos, 1) > pos)
        .map((pos) => tr.changes.mapPos(pos, 1));
    }
    for (const effect of tr.effects) {
      if (effect.is(addClosers)) next = [...next, ...effect.value];
      if (effect.is(dropCloser)) next = next.filter((pos) => pos !== effect.value);
    }
    return next;
  },
});

function shouldPair(state: EditorState, open: string, pos: number): boolean {
  const context = syntaxContext(state, pos);
  if (context === "comment" || context === "raw" || context === "string") return false;
  const before = state.sliceDoc(Math.max(0, pos - 1), pos);
  const after = state.sliceDoc(pos, pos + 1);
  if (before === "\\") return false;
  if (after && !/[\s)\]}$,.;:]/.test(after)) return false;
  if (open === "*" || open === "_") return context === "markup" && !/[\p{L}\p{N}]/u.test(before);
  if (open === '"') return !/[\p{L}\p{N}]/u.test(before);
  if (open === "$") return context !== "math";
  return true;
}

const autoClose = EditorView.inputHandler.of((view, from, to, text) => {
  const { state } = view;
  if (view.composing || state.readOnly || text.length !== 1) return false;
  const main = state.selection.main;
  if (from !== main.from || to !== main.to) return false;

  // Scavalca un delimitatore inserito automaticamente.
  if (
    main.empty &&
    CLOSERS.has(text) &&
    state.field(pendingClosers).includes(from) &&
    state.sliceDoc(from, from + 1) === text
  ) {
    view.dispatch({ selection: { anchor: from + 1 }, effects: dropCloser.of(from) });
    return true;
  }

  const close = PAIRS[text];
  if (!close) return false;

  if (!main.empty) {
    // Racchiude la selezione.
    const context = syntaxContext(state, from);
    if ((text === "*" || text === "_") && context !== "markup") return false;
    view.dispatch(
      state.changeByRange((range) => ({
        changes: [
          { from: range.from, insert: text },
          { from: range.to, insert: close },
        ],
        range: EditorSelection.range(range.anchor + 1, range.head + 1),
      })),
      { userEvent: "input.type" },
    );
    return true;
  }

  if (state.selection.ranges.length > 1 || !shouldPair(state, text, from)) return false;
  view.dispatch({
    changes: { from, insert: text + close },
    selection: { anchor: from + 1 },
    effects: addClosers.of([from + 1]),
    userEvent: "input.type",
    scrollIntoView: true,
  });
  return true;
});

const deletePair = (view: EditorView): boolean => {
  const { state } = view;
  const main = state.selection.main;
  if (!main.empty || state.selection.ranges.length > 1 || main.from === 0) return false;
  if (!state.field(pendingClosers).includes(main.from)) return false;
  const open = state.sliceDoc(main.from - 1, main.from);
  if (PAIRS[open] !== state.sliceDoc(main.from, main.from + 1)) return false;
  view.dispatch({
    changes: { from: main.from - 1, to: main.from + 1 },
    userEvent: "delete.backward",
  });
  return true;
};

export function typstLanguage(): Extension {
  return [
    syntaxField,
    highlighter,
    indentation,
    indentUnit.of("  "),
    pendingClosers,
    autoClose,
    Prec.high(keymap.of([{ key: "Backspace", run: deletePair }])),
    EditorState.languageData.of(() => [
      { commentTokens: { line: "//", block: { open: "/*", close: "*/" } } },
    ]),
  ];
}
