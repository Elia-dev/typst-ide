// Finestre modali: richiesta di testo, conferma e scelta di una cartella.

import { client } from "../protocol/client";
import { h } from "./dom";

export function modal<T>(
  title: string,
  body: (close: (value: T | null) => void) => HTMLElement,
): Promise<T | null> {
  return new Promise((resolve) => {
    const dialog = h("dialog", { class: "modal" });
    let result: T | null = null;
    const close = (value: T | null) => {
      result = value;
      dialog.close();
    };
    dialog.append(h("h2", {}, title), body(close));
    dialog.onclose = () => {
      dialog.remove();
      resolve(result);
    };
    document.body.append(dialog);
    dialog.showModal();
  });
}

export function ask(title: string, initial = "", action = "OK"): Promise<string | null> {
  return modal<string>(title, (close) => {
    const input = h("input", { value: initial, spellcheck: false });
    // Preseleziona il nome senza estensione.
    const start = initial.lastIndexOf("/") + 1;
    const dot = initial.lastIndexOf(".");
    queueMicrotask(() => input.setSelectionRange(start, dot > start ? dot : initial.length));
    return h(
      "form",
      {
        onsubmit: (e: Event) => {
          e.preventDefault();
          close(input.value.trim() || null);
        },
      },
      input,
      h(
        "div",
        { class: "buttons" },
        h("button", { type: "button", onclick: () => close(null) }, "Annulla"),
        h("button", { class: "primary" }, action),
      ),
    );
  });
}

export async function confirmAction(title: string, text: string, action: string): Promise<boolean> {
  const result = await modal<boolean>(title, (close) =>
    h(
      "div",
      {},
      h("p", {}, text),
      h(
        "div",
        { class: "buttons" },
        h("button", { onclick: () => close(null) }, "Annulla"),
        h("button", { class: "primary", onclick: () => close(true) }, action),
      ),
    ),
  );
  return !!result;
}

interface Listing {
  path: string;
  parent: string | null;
  dirs: { name: string; path: string }[];
}

/** Il browser non dà percorsi reali: si naviga il filesystem tramite il backend. */
export function pickFolder(title: string, action: string): Promise<string | null> {
  return modal<string>(title, (close) => {
    let sequence = 0;
    let typed = false;
    const location = h("input", { class: "picker-path", spellcheck: false });
    const list = h("div", { class: "picker-list" });
    const error = h("div", { class: "form-error" });
    location.oninput = () => (typed = true);
    const go = async (path: string | null) => {
      const request = ++sequence;
      typed = false;
      try {
        const data = await client.request<Listing>("dir.browse", { path });
        // Una risposta in ritardo non deve sovrascrivere ciò che si sta scrivendo.
        if (request !== sequence || typed) return;
        location.value = data.path;
        error.textContent = "";
        list.replaceChildren(
          ...(data.parent ? [h("button", { onclick: () => void go(data.parent) }, "↑ ..")] : []),
          ...data.dirs.map((d) => h("button", { onclick: () => void go(d.path) }, `📁 ${d.name}`)),
        );
      } catch (e: any) {
        error.textContent = e.message;
      }
    };
    location.onkeydown = (e) => e.key === "Enter" && void go(location.value);
    void go(null);
    return h(
      "div",
      {},
      location,
      list,
      error,
      h(
        "div",
        { class: "buttons" },
        h("button", { onclick: () => close(null) }, "Annulla"),
        h("button", { class: "primary", onclick: () => close(location.value.trim() || null) }, action),
      ),
    );
  });
}
