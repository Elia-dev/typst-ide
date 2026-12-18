// Albero del progetto: operazioni sui file, trascinamento e caricamento.

import type { Editors } from "../editor/editors";
import { BackendError, client, token } from "../protocol/client";
import { ask, confirmAction } from "../ui/dialog";
import { h } from "../ui/dom";
import { contextMenu, type MenuItem } from "../ui/menu";

export interface Entry {
  path: string;
  name: string;
  dir: boolean;
}

const DRAG_TYPE = "application/x-typst-ide-path";
const parentOf = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));
const join = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);
const isWithin = (path: string, base: string) => path === base || path.startsWith(`${base}/`);

export class Explorer {
  private list = h("div", { class: "tree", tabIndex: 0 });
  private entries: Entry[] = [];
  private main: string | null = null;
  private expanded = new Set<string>();
  private selected: string | null = null;
  private badges = new Map<string, "error" | "warning">();
  private picker = h("input", { type: "file", multiple: true, hidden: true });
  private pickerTarget = "";
  readonly element: HTMLElement;

  constructor(private editors: Editors) {
    this.element = h(
      "aside",
      { class: "explorer" },
      h(
        "div",
        { class: "explorer-toolbar" },
        h("strong", {}, "File"),
        h("span", { class: "spacer" }),
        h("button", { title: "Nuovo file", onclick: () => void this.create(this.targetDir(), false) }, "+ File"),
        h("button", { title: "Nuova cartella", onclick: () => void this.create(this.targetDir(), true) }, "+ Cartella"),
        h("button", { title: "Carica file", onclick: () => this.pickFiles(this.targetDir()) }, "⤒"),
      ),
      this.list,
      this.picker,
    );
    this.picker.onchange = () => {
      const files = [...(this.picker.files ?? [])];
      void this.upload(files.map((file) => ({ file, path: join(this.pickerTarget, file.name) })));
      this.picker.value = "";
    };
    this.list.oncontextmenu = (e) => this.menu(e, null);
    this.list.onkeydown = (e) => {
      const entry = this.entries.find((x) => x.path === this.selected);
      if (!entry) return;
      if (e.key === "Delete") void this.remove(entry);
      if (e.key === "F2") void this.rename(entry);
      if (e.key === "Enter") this.activate(entry);
    };
    this.dropTarget(this.list, "");
  }

  update(entries: Entry[], main: string | null): void {
    this.entries = entries;
    this.main = main;
    this.render();
  }

  setActive(path: string | null): void {
    this.selected = path;
    for (let dir = path && parentOf(path); dir; dir = parentOf(dir)) this.expanded.add(dir);
    this.render();
  }

  setBadges(files: Map<string, "error" | "warning">): void {
    this.badges = files;
    this.render();
  }

  /** Gravità del file o, per le cartelle chiuse, del loro contenuto. */
  private badgeOf(entry: Entry): "error" | "warning" | undefined {
    if (!entry.dir) return this.badges.get(entry.path);
    if (this.expanded.has(entry.path)) return undefined;
    const inside = [...this.badges].filter(([path]) => isWithin(path, entry.path)).map(([, s]) => s);
    return inside.includes("error") ? "error" : inside[0];
  }

  private render(): void {
    const scroll = this.list.scrollTop;
    const visible = this.entries.filter((entry) => {
      for (let dir = parentOf(entry.path); dir; dir = parentOf(dir)) {
        if (!this.expanded.has(dir)) return false;
      }
      return true;
    });
    this.list.replaceChildren(...visible.map((entry) => this.row(entry)));
    this.list.scrollTop = scroll;
  }

  private row(entry: Entry): HTMLElement {
    const open = this.expanded.has(entry.path);
    const badge = this.badgeOf(entry);
    const row = h(
      "div",
      {
        class: `entry${entry.path === this.selected ? " selected" : ""}`,
        title: entry.path,
        draggable: true,
        onclick: () => {
          this.selected = entry.path;
          this.activate(entry);
        },
        oncontextmenu: (e: MouseEvent) => this.menu(e, entry),
        ondragstart: (e: DragEvent) => e.dataTransfer!.setData(DRAG_TYPE, entry.path),
      },
      h("span", { class: "twisty" }, entry.dir ? (open ? "▾" : "▸") : ""),
      h("span", { class: "name" }, entry.name),
      entry.path === this.main && h("span", { class: "main-mark", title: "File principale" }, "main"),
      badge && h("span", { class: `badge ${badge}`, title: badge === "error" ? "Errori" : "Avvisi" }, "●"),
    );
    row.dataset.path = entry.path;
    row.style.paddingLeft = `${6 + (entry.path.split("/").length - 1) * 14}px`;
    this.dropTarget(row, entry.dir ? entry.path : parentOf(entry.path));
    return row;
  }

  private activate(entry: Entry): void {
    if (entry.dir) {
      if (!this.expanded.delete(entry.path)) this.expanded.add(entry.path);
      this.render();
    } else {
      this.editors.open(entry.path).catch((error) => alert(error.message));
    }
  }

  private targetDir(): string {
    const entry = this.entries.find((x) => x.path === this.selected);
    if (!entry) return "";
    return entry.dir ? entry.path : parentOf(entry.path);
  }

  private menu(event: MouseEvent, entry: Entry | null): void {
    event.preventDefault();
    event.stopPropagation();
    const dir = !entry ? "" : entry.dir ? entry.path : parentOf(entry.path);
    const items: MenuItem[] = [
      { label: "Nuovo file…", run: () => void this.create(dir, false) },
      { label: "Nuova cartella…", run: () => void this.create(dir, true) },
      { label: "Carica file…", run: () => this.pickFiles(dir) },
    ];
    if (entry) {
      this.selected = entry.path;
      this.render();
      items.push("separator");
      if (!entry.dir && entry.path.endsWith(".typ") && entry.path !== this.main) {
        items.push({
          label: "Imposta come file principale",
          run: () => void this.setMain(entry.path),
        });
      }
      items.push(
        { label: "Rinomina…", run: () => void this.rename(entry) },
        { label: "Elimina…", run: () => void this.remove(entry) },
      );
    }
    contextMenu(event.clientX, event.clientY, items);
  }

  private async run<T>(action: () => Promise<T>): Promise<T | undefined> {
    try {
      return await action();
    } catch (error: any) {
      alert(error.message);
    }
  }

  private async create(dir: string, isDir: boolean): Promise<void> {
    const name = await ask(isDir ? "Nuova cartella" : "Nuovo file", dir ? `${dir}/` : "", "Crea");
    if (!name) return;
    await this.run(async () => {
      await client.request("fs.create", { path: name, dir: isDir });
      for (let d = isDir ? name : parentOf(name); d; d = parentOf(d)) this.expanded.add(d);
      if (!isDir) await this.editors.open(name);
    });
  }

  private async setMain(path: string): Promise<void> {
    await this.run(async () => {
      await client.request("project.setMain", { path });
      this.main = path;
      this.render();
    });
  }

  private async rename(entry: Entry): Promise<void> {
    const to = await ask("Rinomina o sposta", entry.path, "Rinomina");
    if (to && to !== entry.path) await this.move(entry.path, to);
  }

  /** Salva, sposta e riapre le schede coinvolte nella nuova posizione. */
  async move(from: string, to: string): Promise<void> {
    await this.run(async () => {
      const open = [...this.editors.files.keys()].filter((p) => isWithin(p, from));
      const active = this.editors.active;
      for (const path of open) await this.editors.save(path);
      if (open.some((p) => this.editors.isDirty(this.editors.files.get(p)!))) {
        throw new Error("Ci sono modifiche non salvate: risolvi il conflitto prima di spostare.");
      }
      const info = await client.request("fs.rename", { from, to });
      const moved = (p: string) => to + p.slice(from.length);
      for (const path of open) this.editors.drop(path);
      for (const dir of [...this.expanded]) {
        if (isWithin(dir, from)) this.expanded.add(moved(dir));
      }
      this.update(info.tree, info.main);
      for (const path of open) await this.editors.open(moved(path));
      if (active && open.includes(active)) await this.editors.open(moved(active));
    });
  }

  private async remove(entry: Entry): Promise<void> {
    const what = entry.dir ? `la cartella "${entry.path}" e tutto il suo contenuto` : `"${entry.path}"`;
    if (!(await confirmAction("Elimina", `Spostare nel cestino ${what}?`, "Elimina"))) return;
    await this.run(async () => {
      try {
        await client.request("fs.delete", { path: entry.path });
      } catch (error) {
        if (!(error instanceof BackendError) || error.code !== "no-trash") throw error;
        const text = `Il cestino non è disponibile. Eliminare definitivamente ${what}?`;
        if (!(await confirmAction("Elimina definitivamente", text, "Elimina per sempre"))) return;
        await client.request("fs.delete", { path: entry.path, permanent: true });
      }
      for (const path of [...this.editors.files.keys()]) {
        if (isWithin(path, entry.path)) this.editors.drop(path);
      }
    });
  }

  private pickFiles(dir: string): void {
    this.pickerTarget = dir;
    this.picker.click();
  }

  private async upload(files: { file: File; path: string }[]): Promise<void> {
    for (const { file, path } of files) {
      const send = (overwrite: boolean) =>
        fetch(`/upload?path=${encodeURIComponent(path)}&overwrite=${overwrite}&token=${token}`, {
          method: "POST",
          body: file,
        });
      let response = await send(false);
      if (response.status === 409) {
        if (!(await confirmAction("Carica file", `"${path}" esiste già. Sostituirlo?`, "Sostituisci"))) {
          continue;
        }
        response = await send(true);
      }
      if (!response.ok) alert(`${path}: ${await response.text()}`);
    }
  }

  private dropTarget(element: HTMLElement, dir: string): void {
    element.ondragover = (e) => {
      const types = e.dataTransfer!.types;
      if (!types.includes(DRAG_TYPE) && !types.includes("Files")) return;
      e.preventDefault();
      e.stopPropagation();
      element.classList.add("drop");
    };
    element.ondragleave = () => element.classList.remove("drop");
    element.ondrop = (e) => {
      e.preventDefault();
      e.stopPropagation();
      element.classList.remove("drop");
      const from = e.dataTransfer!.getData(DRAG_TYPE);
      if (from) {
        const to = join(dir, from.split("/").pop()!);
        if (to !== from) void this.move(from, to);
      } else {
        void droppedFiles(e.dataTransfer!, dir).then((files) => this.upload(files));
      }
    };
  }
}

/** File trascinati dal sistema operativo, comprese le cartelle. */
async function droppedFiles(data: DataTransfer, dir: string) {
  const out: { file: File; path: string }[] = [];
  const walk = async (entry: any, prefix: string): Promise<void> => {
    const path = join(prefix, entry.name);
    if (entry.isFile) {
      out.push({ file: await new Promise<File>((ok, ko) => entry.file(ok, ko)), path });
      return;
    }
    const reader = entry.createReader();
    // readEntries restituisce al massimo un blocco per volta.
    for (;;) {
      const batch: any[] = await new Promise((ok, ko) => reader.readEntries(ok, ko));
      if (!batch.length) break;
      for (const child of batch) await walk(child, path);
    }
  };
  // Le voci vanno lette prima di qualunque await: poi il DataTransfer si svuota.
  const entries = [...data.items].map((item) => item.webkitGetAsEntry()).filter(Boolean);
  for (const entry of entries) await walk(entry, dir);
  return out;
}
