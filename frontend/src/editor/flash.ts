// Evidenziazione temporanea di una riga (salto dall'anteprima o dai problemi).

import { StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView, type DecorationSet } from "@codemirror/view";

const setFlash = StateEffect.define<number | null>();
const line = Decoration.line({ class: "cm-flash" });

export const flashLine = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    value = value.map(tr.changes);
    for (const effect of tr.effects) {
      if (!effect.is(setFlash)) continue;
      value = effect.value === null ? Decoration.none : Decoration.set([line.range(effect.value)]);
    }
    return value;
  },
  provide: (field) => EditorView.decorations.from(field),
});

export function reveal(view: EditorView, pos: number): void {
  const at = Math.max(0, Math.min(pos, view.state.doc.length));
  view.dispatch({
    selection: { anchor: at },
    effects: [
      EditorView.scrollIntoView(at, { y: "center" }),
      setFlash.of(view.state.doc.lineAt(at).from),
    ],
  });
  view.focus();
  setTimeout(() => view.dispatch({ effects: setFlash.of(null) }), 1200);
}
