// Schede, buffer aperti e sincronizzazione con il backend.

import { indentWithTab } from "@codemirror/commands";
import { openSearchPanel } from "@codemirror/search";
import { Compartment, EditorState, Text, type Extension } from "@codemirror/state";
import { EditorView, keymap, type ViewUpdate } from "@codemirror/view";
import { basicSetup } from "codemirror";
import { client, BackendError, token } from "../protocol/client";
import { debounce, h } from "../ui/dom";
import { flashLine, reveal } from "./flash";
import { typstLanguage } from "./typst";

const AUTOSAVE_MS = 1000;

export interface OpenFile {
  path: string;
  /** `null` per i file binari, mostrati in sola visualizzazione. */
  state: EditorState | null;
  version: number;
  saved: Text;
  readonly: boolean;
  /** Il disco è cambiato mentre c'erano modifiche locali. */
  conflict: null | "changed" | "deleted";
  scroll?: ReturnType<EditorView["scrollSnapshot"]>;
  autosave: () => void;
}

const theme = new Compartment();

export class Editors {
  readonly tabs = h("div", { class: "tabs" });
  readonly banner = h("div", { class: "banner", hidden: true });
  readonly host = h("div", { class: "editor-host" });
  readonly files = new Map<string, OpenFile>();
  active: string | null = null;
  readonly view = new EditorView({ parent: this.host });

  /** Estensioni aggiunte da altri moduli (diagnostiche, completamento…). */
  extensions: ((path: string) => Extension)[] = [];
  onActiveChange: (path: string | null) => void = () => {};
  onEdit: (path: string, update: ViewUpdate) => void = () => {};
  onLocate: () => void = () => {};
  private dark = false;
  private opening = new Map<string, Promise<OpenFile>>();

  constructor() {
    this.host.append(h("div", { class: "editor-empty" }, "Nessun file aperto"));
  }

  get current(): OpenFile | undefined {
    return this.active ? this.files.get(this.active) : undefined;
  }

  setDark(dark: boolean): void {
    this.dark = dark;
    if (this.current?.state) this.applyTheme();
  }

  private applyTheme(): void {
    this.view.dispatch({ effects: theme.reconfigure(EditorView.darkTheme.of(this.dark)) });
  }

  private createState(path: string, text: string, readonly: boolean): EditorState {
    return EditorState.create({
      doc: text,
      extensions: [
        // Prima di basicSetup, per avere la precedenza sulle sue scorciatoie.
        this.extensions.map((extension) => extension(path)),
        keymap.of([
          { key: "Mod-s", run: () => (void this.save(path), true), preventDefault: true },
          { key: "Mod-j", run: () => (this.onLocate(), true), preventDefault: true },
          { key: "Mod-h", run: openSearchPanel, preventDefault: true },
          indentWithTab,
        ]),
        path.endsWith(".typ") ? typstLanguage() : [],
        basicSetup,
        EditorView.lineWrapping,
        flashLine,
        theme.of(EditorView.darkTheme.of(this.dark)),
        EditorState.readOnly.of(readonly),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) this.changed(path, update);
        }),
      ],
    });
  }

  async open(path: string): Promise<OpenFile> {
    let file = this.files.get(path);
    if (!file) {
      let promise = this.opening.get(path);
      if (!promise) {
        promise = this.load(path).finally(() => this.opening.delete(path));
        this.opening.set(path, promise);
      }
      file = await promise;
    }
    this.activate(path);
    return file;
  }

  /** Apre il file (se serve) e posiziona il cursore, evidenziando la riga. */
  async goTo(path: string, pos: number): Promise<void> {
    const file = await this.open(path);
    if (file.state) reveal(this.view, pos);
  }

  private async load(path: string): Promise<OpenFile> {
    let file: OpenFile;
    const autosave = debounce(() => void this.save(path), AUTOSAVE_MS);
    try {
      const doc = await client.request("doc.open", { path });
      const state = this.createState(path, doc.text, doc.readonly);
      file = {
        path,
        state,
        version: doc.version,
        saved: EditorState.create({ doc: doc.saved }).doc,
        readonly: doc.readonly,
        conflict: null,
        autosave,
      };
    } catch (error) {
      if (!(error instanceof BackendError) || error.code !== "binary") throw error;
      file = { path, state: null, version: 0, saved: Text.empty, readonly: true, conflict: null, autosave };
    }
    this.files.set(path, file);
    return file;
  }

  activate(path: string | null): void {
    this.stash();
    this.active = path;
    const file = this.current;
    this.host.querySelector(".binary")?.remove();
    this.host.querySelector<HTMLElement>(".editor-empty")!.hidden = !!file;
    this.view.dom.hidden = !file?.state;
    if (file?.state) {
      this.view.setState(file.state);
      this.applyTheme();
      if (file.scroll) this.view.dispatch({ effects: file.scroll });
      this.view.focus();
    } else if (file) {
      this.host.append(binaryView(file.path));
    }
    this.renderChrome();
    this.onActiveChange(path);
  }

  private stash(): void {
    const file = this.current;
    if (file?.state) {
      file.state = this.view.state;
      file.scroll = this.view.scrollSnapshot();
    }
  }

  isDirty(file: OpenFile): boolean {
    const doc = this.textOf(file);
    return !!doc && !doc.eq(file.saved);
  }

  textOf(file: OpenFile): Text | null {
    if (!file.state) return null;
    return file.path === this.active ? this.view.state.doc : file.state.doc;
  }

  private changed(path: string, update: ViewUpdate): void {
    const file = this.files.get(path);
    if (!file) return;
    file.state = update.state;
    const changes: { from: number; to: number; insert: string }[] = [];
    update.changes.iterChanges((from, to, _fromB, _toB, inserted) => {
      changes.push({ from, to, insert: inserted.toString() });
    });
    changes.reverse();
    file.version += 1;
    client.request("doc.change", { path, version: file.version, changes }).catch((error) => {
      if (error.code === "stale") void this.resync(file);
    });
    this.onEdit(path, update);
    this.renderTabs();
    if (!file.conflict) file.autosave();
  }

  async save(path: string, force = false): Promise<void> {
    const file = this.files.get(path);
    if (!file?.state || file.readonly) return;
    if (file.conflict && !force) return this.renderBanner();
    const doc = this.textOf(file)!;
    if (doc.eq(file.saved) && !force) return;
    try {
      await client.request("doc.save", { path, force });
      file.saved = doc;
      file.conflict = null;
    } catch (error) {
      if (error instanceof BackendError && error.code === "conflict") file.conflict = "changed";
      else console.error(error);
    }
    this.renderChrome();
  }

  setConflict(path: string, kind: "changed" | "deleted"): void {
    const file = this.files.get(path);
    if (!file) return;
    file.conflict = kind;
    this.renderChrome();
  }

  async saveAll(): Promise<void> {
    await Promise.all([...this.files.keys()].map((path) => this.save(path)));
  }

  /** Riporta il backend allo stato del buffer (riconnessione, disallineamento). */
  async resync(file: OpenFile): Promise<void> {
    const text = this.textOf(file);
    if (!text) return;
    const doc = await client.request("doc.open", { path: file.path, text: text.toString() });
    file.version = doc.version;
    // Se intanto si è scritto ancora, si riallinea con il testo più recente.
    if (!this.textOf(file)!.eq(text)) return this.resync(file);
    this.renderChrome();
    file.autosave();
  }

  /** Sostituisce il contenuto dopo una modifica esterna. */
  async reload(path: string): Promise<void> {
    const file = this.files.get(path);
    if (!file?.state) return;
    const cursor = (path === this.active ? this.view.state : file.state).selection.main.head;
    await client.request("doc.close", { path });
    const doc = await client.request("doc.open", { path });
    const scroll = path === this.active ? this.view.scrollSnapshot() : file.scroll;
    file.state = this.createState(path, doc.text, doc.readonly);
    file.state = file.state.update({
      selection: { anchor: Math.min(cursor, file.state.doc.length) },
    }).state;
    file.saved = file.state.doc;
    file.version = doc.version;
    file.conflict = null;
    file.scroll = scroll;
    if (path === this.active) {
      this.view.setState(file.state);
      this.applyTheme();
      if (scroll) this.view.dispatch({ effects: scroll.map(this.view.state.changes([])) });
    }
    this.renderChrome();
  }

  async close(path: string): Promise<void> {
    const file = this.files.get(path);
    if (!file) return;
    if (this.isDirty(file)) await this.save(path);
    if (this.isDirty(file) && !confirm(`"${path}" ha modifiche non salvate. Chiudere comunque?`)) {
      return;
    }
    this.drop(path);
  }

  /** Chiude senza salvare. */
  drop(path: string): void {
    const file = this.files.get(path);
    if (!file) return;
    const paths = [...this.files.keys()];
    const index = paths.indexOf(path);
    if (path === this.active) {
      this.activate(paths[index + 1] ?? paths[index - 1] ?? null);
    }
    this.files.delete(path);
    if (file.state) void client.request("doc.close", { path }).catch(() => {});
    this.renderChrome();
  }

  reset(): void {
    this.files.clear();
    this.active = null;
    this.activate(null);
  }

  private renderChrome(): void {
    this.renderTabs();
    this.renderBanner();
  }

  private renderTabs(): void {
    this.tabs.replaceChildren(
      ...[...this.files.values()].map((file) =>
        h(
          "div",
          {
            class: `tab${file.path === this.active ? " active" : ""}`,
            title: file.path,
            onclick: () => this.activate(file.path),
            onauxclick: (e: MouseEvent) => e.button === 1 && void this.close(file.path),
          },
          h("span", {}, file.path.split("/").pop()!),
          h("button", {
            class: `tab-close${this.isDirty(file) ? " dirty" : ""}`,
            title: this.isDirty(file) ? "Modifiche non salvate" : "Chiudi",
            onclick: (e: MouseEvent) => {
              e.stopPropagation();
              void this.close(file.path);
            },
          }),
        ),
      ),
    );
  }

  private renderBanner(): void {
    const file = this.current;
    this.banner.hidden = !file?.conflict;
    if (!file?.conflict) return;
    const deleted = file.conflict === "deleted";
    this.banner.replaceChildren(
      h("span", {}, deleted ? "Il file è stato eliminato da disco." : "Il file è cambiato su disco."),
      h("button", { onclick: () => void this.save(file.path, true) }, "Tieni la mia versione"),
      h(
        "button",
        { onclick: () => (deleted ? this.drop(file.path) : void this.reload(file.path)) },
        deleted ? "Chiudi la scheda" : "Carica quella su disco",
      ),
    );
  }
}

export function fileUrl(path: string): string {
  return `/file?path=${encodeURIComponent(path)}&token=${token}`;
}

function binaryView(path: string): HTMLElement {
  const image = /\.(png|jpe?g|gif|svg|webp)$/i.test(path);
  return h(
    "div",
    { class: "binary" },
    image ? h("img", { src: fileUrl(path), alt: path }) : h("p", {}, "File binario: nessuna anteprima."),
  );
}
