// Schermata iniziale: apri, crea, progetti recenti.

import { client } from "../protocol/client";
import { ask, pickFolder } from "./dialog";
import { h } from "./dom";

export function startScreen(
  open: (request: () => Promise<any>) => Promise<boolean>,
  canClose: boolean,
): void {
  document.querySelector(".start")?.remove();
  const recent = h("div", { class: "recent" });
  const screen = h("div", { class: "start" });
  const choose = async (method: string, params: unknown) => (await open(() => client.request(method, params))) && screen.remove();

  screen.append(
    h(
      "div",
      { class: "start-card" },
      h("h1", {}, "Typst IDE"),
      h(
        "div",
        { class: "buttons" },
        h(
          "button",
          {
            class: "primary",
            onclick: async () => {
              const path = await pickFolder("Apri cartella", "Apri questa cartella");
              if (path) await choose("project.open", { path });
            },
          },
          "Apri cartella…",
        ),
        h(
          "button",
          {
            onclick: async () => {
              const parent = await pickFolder("Dove creare il progetto?", "Scegli");
              if (!parent) return;
              const name = await ask("Nome del nuovo progetto", "", "Crea");
              if (name) await choose("project.create", { parent, name });
            },
          },
          "Nuovo progetto…",
        ),
        canClose && h("button", { onclick: () => screen.remove() }, "Annulla"),
      ),
      h("h2", {}, "Progetti recenti"),
      recent,
    ),
  );
  document.body.append(screen);

  void client.request<string[]>("project.recent").then((paths) => {
    recent.replaceChildren(
      ...(paths.length
        ? paths.map((path) =>
            h(
              "button",
              { onclick: () => void choose("project.open", { path }) },
              h("strong", {}, path.split(/[\\/]/).pop()!),
              h("span", { class: "where" }, path),
            ),
          )
        : [h("span", { class: "where" }, "Nessuno.")]),
    );
  });
}
