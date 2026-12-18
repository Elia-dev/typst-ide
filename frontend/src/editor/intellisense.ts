// Completamento, tooltip, aiuto firma e "vai alla definizione".

import {
  autocompletion,
  snippet,
  startCompletion,
  type Completion,
  type CompletionContext,
  type CompletionResult,
} from "@codemirror/autocomplete";
import { Prec, StateEffect, StateField, type Extension } from "@codemirror/state";
import {
  EditorView,
  ViewPlugin,
  hoverTooltip,
  keymap,
  showTooltip,
  type Tooltip,
  type ViewUpdate,
} from "@codemirror/view";
import { client } from "../protocol/client";
import { debounce, h } from "../ui/dom";
import { fileUrl, type Editors } from "./editors";
import { syntaxContext } from "./typst";

interface Item {
  kind: string;
  label: string;
  apply: string | null;
  detail: string | null;
  symbol: string | null;
}

const ICONS: Record<string, string> = {
  func: "function", type: "type", param: "property", constant: "constant",
  path: "text", dir: "namespace", package: "namespace", label: "variable",
  font: "text", symbol: "constant", syntax: "keyword",
};

/** Il backend va interrogato solo dove un suggerimento ha senso. */
function wantsCompletion(context: CompletionContext): boolean {
  if (context.explicit) return true;
  const kind = syntaxContext(context.state, context.pos);
  if (kind === "comment" || kind === "raw") return false;
  const line = context.state.doc.lineAt(context.pos);
  const before = line.text.slice(0, context.pos - line.from);
  if (/[#@<][\p{L}\p{N}_.-]*$/u.test(before)) return true;
  if (kind === "string") return true;
  if (kind === "math") return /(\p{L}{2,}|\p{L}\.\p{L}*)$/u.test(before);
  if (kind === "code") return /([\p{L}_][\p{L}\p{N}_-]*|[.(,:]\s?|")$/u.test(before);
  return false;
}

/** La sintassi degli snippet di CodeMirror dà un significato anche a `#{`. */
const escapeSnippet = (text: string) => text.replace(/#\{/g, "#\\{");

function toCompletion(item: Item): Completion {
  const text = item.apply ?? item.label;
  return {
    label: item.label,
    type: ICONS[item.kind] ?? "text",
    detail: item.symbol ?? (item.kind === "dir" ? "cartella" : undefined),
    info: item.detail ?? undefined,
    apply: (view, completion, from, to) => {
      // La virgoletta chiusa automaticamente fa già parte del suggerimento.
      if (text.endsWith('"') && view.state.sliceDoc(to, to + 1) === '"') to += 1;
      if (text.includes("${")) snippet(escapeSnippet(text))(view, completion, from, to);
      else {
        view.dispatch({
          changes: { from, to, insert: text },
          selection: { anchor: from + text.length },
          userEvent: "input.complete",
        });
      }
      if (item.kind === "dir") startCompletion(view);
    },
  };
}

function completionSource(path: string) {
  return async (context: CompletionContext): Promise<CompletionResult | null> => {
    if (!wantsCompletion(context)) return null;
    const result = await client
      .request<{ from: number; options: Item[] } | null>("ide.complete", {
        path,
        offset: context.pos,
        explicit: context.explicit,
      })
      .catch(() => null);
    if (context.aborted || !result?.options.length) return null;
    const paths = result.options.some((o) => o.kind === "path" || o.kind === "dir");
    return {
      from: result.from,
      options: result.options.map(toCompletion),
      validFor: paths ? undefined : /^[\p{L}\p{N}_-]*$/u,
    };
  };
}

interface Hover {
  text: string | null;
  code: string | null;
  docs: string | null;
  image: string | null;
}

function hover(path: string): Extension {
  return hoverTooltip(async (view, pos) => {
    const doc = view.state.doc;
    const info = await client
      .request<Hover | null>("ide.tooltip", { path, offset: pos })
      .catch(() => null);
    if (!info || view.state.doc !== doc) return null;
    return {
      pos,
      above: true,
      create: () => ({
        dom: h(
          "div",
          { class: "hover" },
          info.image && h("img", { src: fileUrl(info.image), alt: info.image }),
          info.code && h("pre", {}, info.code),
          info.text && h("div", {}, info.text),
          info.docs && h("div", { class: "hint" }, info.docs),
        ),
      }),
    };
  }, { hoverTime: 350 });
}

interface Signature {
  name: string;
  params: { label: string; docs: string }[];
  active: number | null;
}

const setSignature = StateEffect.define<Tooltip | null>();

const signatureField = StateField.define<Tooltip | null>({
  create: () => null,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setSignature)) return effect.value;
    return value && { ...value, pos: tr.changes.mapPos(value.pos) };
  },
  provide: (field) => showTooltip.from(field),
});

function signatureTooltip(pos: number, signature: Signature): Tooltip {
  const active = signature.active === null ? undefined : signature.params[signature.active];
  return {
    pos,
    above: true,
    create: () => ({
      dom: h(
        "div",
        { class: "signature" },
        h(
          "code",
          {},
          `${signature.name}(`,
          ...signature.params.flatMap((param, i) => [
            i > 0 ? ", " : "",
            h("span", { class: i === signature.active ? "active" : "" }, param.label),
          ]),
          ")",
        ),
        active?.docs && h("div", { class: "hint" }, active.docs),
      ),
    }),
  };
}

function signatureHelp(path: string): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      private sequence = 0;
      private request = debounce((view: EditorView) => void this.ask(view), 150);
      constructor(_view: EditorView) {}
      update(update: ViewUpdate) {
        // Solo in seguito ad azioni dell'utente sul testo o sul cursore.
        if (update.docChanged || update.selectionSet) this.request(update.view);
        else if (update.focusChanged && !update.view.hasFocus) this.sequence++;
      }
      async ask(view: EditorView) {
        const sequence = ++this.sequence;
        const { doc, selection } = view.state;
        const pos = selection.main.head;
        const kind = syntaxContext(view.state, pos);
        let info: Signature | null = null;
        if (selection.main.empty && (kind === "code" || kind === "math" || kind === "string")) {
          info = await client
            .request<Signature | null>("ide.signature", { path, offset: pos })
            .catch(() => null);
        }
        if (sequence !== this.sequence || view.state.doc !== doc) return;
        const next = info ? signatureTooltip(pos, info) : null;
        if (next || view.state.field(signatureField)) {
          view.dispatch({ effects: setSignature.of(next) });
        }
      }
      destroy() {
        this.sequence++;
      }
    },
  );
  return [
    signatureField,
    plugin,
    Prec.low(
      keymap.of([
        {
          key: "Escape",
          run: (view) => {
            if (!view.state.field(signatureField)) return false;
            view.dispatch({ effects: setSignature.of(null) });
            return true;
          },
        },
      ]),
    ),
  ];
}

function gotoDefinition(path: string, editors: Editors): Extension {
  return EditorView.domEventHandlers({
    mousedown(event, view) {
      if (!(event.ctrlKey || event.metaKey) || event.button !== 0) return false;
      const offset = view.posAtCoords({ x: event.clientX, y: event.clientY });
      if (offset === null) return false;
      event.preventDefault();
      void client
        .request<{ path: string; offset: number } | null>("ide.definition", { path, offset })
        .then((place) => place && editors.goTo(place.path, place.offset))
        .catch(() => {});
      return true;
    },
  });
}

export function intellisense(editors: Editors): (path: string) => Extension {
  return (path) =>
    path.endsWith(".typ")
      ? [
          autocompletion({ override: [completionSource(path)] }),
          hover(path),
          signatureHelp(path),
          gotoDefinition(path, editors),
        ]
      : [];
}
