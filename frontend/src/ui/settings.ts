// Impostazioni persistenti: il backend le conserva tra un avvio e l'altro.

import { client } from "../protocol/client";
import { debounce } from "./dom";

export interface Settings {
  theme: "system" | "light" | "dark";
  fontSize: number;
  sidebarWidth: number;
  sidebarHidden: boolean;
  /** Frazione dello spazio di lavoro. */
  previewShare: number;
  problemsHeight: number;
  problemsCollapsed: boolean;
  zoom: "width" | "page" | number;
}

export const settings: Settings = {
  theme: "system",
  fontSize: 14,
  sidebarWidth: 220,
  sidebarHidden: false,
  previewShare: 0.45,
  problemsHeight: 130,
  problemsCollapsed: false,
  zoom: "width",
};

let pending: Partial<Settings> = {};
const flush = debounce(() => {
  void client.request("settings.set", pending).catch(() => {});
  pending = {};
}, 300);

export function save(changes: Partial<Settings>): void {
  Object.assign(settings, changes);
  Object.assign(pending, changes);
  flush();
}

export async function loadSettings(): Promise<void> {
  const stored = await client.request<Partial<Settings>>("settings.get");
  Object.assign(settings, stored);
}
