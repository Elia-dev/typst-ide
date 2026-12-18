type Child = Node | string | null | undefined | false;

/** Crea un elemento: `h("div", { class: "x", onclick }, figli…)`. */
export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Record<string, any> = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key === "class") element.className = value;
    else if (key.startsWith("on")) (element as any)[key] = value;
    else if (key in element) (element as any)[key] = value;
    else element.setAttribute(key, value);
  }
  element.append(...children.filter((c): c is Node | string => !!c));
  return element;
}

export function debounce<A extends unknown[]>(fn: (...args: A) => void, ms: number) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  return (...args: A) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), ms);
  };
}
