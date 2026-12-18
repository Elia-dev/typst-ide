import { h } from "./dom";

/**
 * Separatore trascinabile. `apply` riceve lo spostamento in pixel rispetto
 * all'inizio del trascinamento; `start` legge la dimensione di partenza.
 */
export function splitter(
  axis: "x" | "y",
  start: () => number,
  apply: (size: number) => void,
  direction: 1 | -1 = 1,
  done: () => void = () => {},
): HTMLElement {
  const element = h("div", { class: `splitter splitter-${axis}` });
  element.onpointerdown = (down) => {
    down.preventDefault();
    element.setPointerCapture(down.pointerId);
    const origin = axis === "x" ? down.clientX : down.clientY;
    const initial = start();
    document.body.classList.add("resizing");
    element.onpointermove = (move) => {
      const delta = (axis === "x" ? move.clientX : move.clientY) - origin;
      apply(initial + delta * direction);
    };
    element.onlostpointercapture = () => {
      element.onpointermove = null;
      document.body.classList.remove("resizing");
      done();
    };
  };
  return element;
}
