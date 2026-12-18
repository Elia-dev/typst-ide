import { h } from "./dom";

export type MenuItem = { label: string; run: () => void } | "separator";

let open: HTMLElement | null = null;

export function closeMenu(): void {
  open?.remove();
  open = null;
}

export function contextMenu(x: number, y: number, items: MenuItem[]): void {
  closeMenu();
  open = h(
    "div",
    { class: "menu", role: "menu" },
    ...items.map((item) =>
      item === "separator"
        ? h("hr")
        : h(
            "button",
            {
              role: "menuitem",
              onclick: () => {
                closeMenu();
                item.run();
              },
            },
            item.label,
          ),
    ),
  );
  document.body.append(open);
  const { width, height } = open.getBoundingClientRect();
  open.style.left = `${Math.min(x, innerWidth - width - 4)}px`;
  open.style.top = `${Math.min(y, innerHeight - height - 4)}px`;
}

addEventListener("pointerdown", (e) => open && !open.contains(e.target as Node) && closeMenu(), true);
addEventListener("keydown", (e) => e.key === "Escape" && closeMenu());
addEventListener("blur", closeMenu);
