import "./style.css";
import { Problems } from "./editor/diagnostics";
import { Editors } from "./editor/editors";
import { intellisense } from "./editor/intellisense";
import { loadSyntax } from "./editor/typst";
import { Explorer, type Entry } from "./explorer/tree";
import { Preview } from "./preview/preview";
import { client, token } from "./protocol/client";
import { h } from "./ui/dom";
import { splitter } from "./ui/splitter";
import { exportDocument } from "./ui/download";
import { contextMenu } from "./ui/menu";
import { loadSettings, save, settings } from "./ui/settings";
import { startScreen } from "./ui/start";

interface ProjectInfo {
  root: string;
  main: string | null;
  tree: Entry[];
}

await loadSyntax();

const editors = new Editors();
editors.extensions.push(intellisense(editors));
const preview = new Preview();
const problems = new Problems(editors);
const explorer = new Explorer(editors);
editors.onActiveChange = (path) => {
  explorer.setActive(path);
  if (path) problems.apply(path);
};
problems.onReport = (files) => explorer.setBadges(files);
const status = h("span", { class: "status" }, "Connessione…");
const title = h("span", { class: "project-title" });

const editorColumn = h("section", { class: "editor-column" }, editors.tabs, editors.banner, editors.host);
editorColumn.append(
  splitter(
    "y",
    () => problems.panel.offsetHeight,
    (height) => (problems.panel.style.height = `${Math.max(28, Math.min(height, editorColumn.clientHeight - 100))}px`),
    -1,
    () => save({ problemsHeight: problems.panel.offsetHeight }),
  ),
  problems.panel,
);
const previewColumn = h("section", { class: "preview-column" }, preview.toolbar, preview.scroller);
const workspace = h("main", { class: "workspace" });
const sidebarSplitter = splitter(
  "x",
  () => explorer.element.offsetWidth,
  (width) => (explorer.element.style.width = `${Math.max(120, Math.min(width, 600))}px`),
  1,
  () => save({ sidebarWidth: explorer.element.offsetWidth }),
);
function showSidebar(visible: boolean): void {
  explorer.element.hidden = !visible;
  sidebarSplitter.hidden = !visible;
}
function toggleSidebar(): void {
  showSidebar(!!explorer.element.hidden);
  save({ sidebarHidden: !!explorer.element.hidden });
}
workspace.append(
  explorer.element,
  sidebarSplitter,
  editorColumn,
  splitter(
    "x",
    () => previewColumn.offsetWidth,
    (width) => {
      const max = workspace.clientWidth - 250;
      previewColumn.style.width = `${(Math.max(200, Math.min(width, max)) / workspace.clientWidth) * 100}%`;
    },
    -1,
    () => save({ previewShare: previewColumn.offsetWidth / workspace.clientWidth }),
  ),
  previewColumn,
);
document.getElementById("app")!.append(
  h(
    "header",
    { class: "topbar" },
    h("button", { title: "Mostra o nascondi i file (Ctrl+B)", onclick: toggleSidebar }, "☰"),
    h("strong", {}, "Typst IDE"),
    title,
    h("button", { onclick: () => startScreen(openProject, !!project) }, "Progetti…"),
    h("span", { class: "spacer" }),
    status,
    h("button", { title: "Impostazioni", onclick: settingsMenu }, "⚙"),
  ),
  workspace,
);

client.on("compile.status", ({ state, millis }) => {
  status.className = `status ${state}`;
  status.textContent =
    state === "compiling" ? "Compilazione…" : `${state === "ok" ? "Compilato" : "Errore"} · ${millis} ms`;
});
client.on("compile.result", ({ revision, pages }) => preview.update(revision, pages));

let project: ProjectInfo | null = null;

async function showProject(info: ProjectInfo): Promise<void> {
  project = info;
  title.textContent = info.root.split(/[\\/]/).pop()!;
  editors.reset();
  preview.clear();
  problems.clear();
  explorer.update(info.tree, info.main);
  if (info.main) await editors.open(info.main);
  await client.request("preview.refresh");
}

async function openProject(request: () => Promise<ProjectInfo>): Promise<boolean> {
  try {
    // I buffer vanno salvati prima che il backend cambi progetto.
    await editors.saveAll();
    const dirty = [...editors.files.values()].filter((f) => editors.isDirty(f));
    if (dirty.length && !confirm("Ci sono modifiche non salvate che andranno perse. Continuare?")) {
      return false;
    }
    await showProject(await request());
    return true;
  } catch (error: any) {
    alert(error.message);
    return false;
  }
}

type Target =
  | { kind: "file"; path: string; offset: number }
  | { kind: "url"; url: string }
  | { kind: "position"; page: number; x: number; y: number };

preview.onJump = async (revision, page, x, y) => {
  try {
    const target = await client.request<Target | null>("jump.fromClick", { revision, page, x, y });
    if (!target) return;
    // Il doppio click seleziona del testo: non serve.
    getSelection()?.removeAllRanges();
    if (target.kind === "file") await editors.goTo(target.path, target.offset);
    else if (target.kind === "position") preview.reveal(target.page, target.x, target.y);
    // Solo schemi innocui: il link viene dal documento.
    else if (/^(https?|mailto):/i.test(target.url)) window.open(target.url, "_blank", "noopener");
  } catch (error: any) {
    if (error.code !== "stale") alert(error.message);
  }
};

async function locateCursor(): Promise<void> {
  const file = editors.current;
  if (!file?.state) return;
  const offset = editors.view.state.selection.main.head;
  const points = await client.request<{ page: number; x: number; y: number }[]>("jump.fromCursor", {
    path: file.path,
    offset,
  });
  if (!points.length) return;
  // Con più occorrenze si preferisce la più vicina alla pagina in vista.
  const current = preview.currentPage();
  points.sort((a, b) => Math.abs(a.page - current) - Math.abs(b.page - current));
  preview.reveal(points[0].page, points[0].x, points[0].y);
}
editors.onLocate = () => void locateCursor();
preview.onLocate = () => void locateCursor();

client.on("fs.changed", (info: ProjectInfo) => {
  if (project?.root === info.root) explorer.update(info.tree, info.main);
});
client.on("doc.externalChange", ({ path, kind }) => {
  const file = editors.files.get(path);
  if (!file) return;
  if (!editors.isDirty(file)) {
    if (kind === "deleted") editors.drop(path);
    else void editors.reload(path);
  } else editors.setConflict(path, kind);
});
addEventListener("keydown", (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key === "b") {
    event.preventDefault();
    toggleSidebar();
  }
});

const systemDark = matchMedia("(prefers-color-scheme: dark)");

function applyTheme(): void {
  const dark = settings.theme === "dark" || (settings.theme === "system" && systemDark.matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  editors.setDark(dark);
}
systemDark.onchange = applyTheme;

function setFontSize(size: number): void {
  const fontSize = Math.max(9, Math.min(size, 28));
  document.documentElement.style.setProperty("--editor-font-size", `${fontSize}px`);
  editors.view.requestMeasure();
  save({ fontSize });
}

function applySettings(): void {
  applyTheme();
  setFontSize(settings.fontSize);
  explorer.element.style.width = `${settings.sidebarWidth}px`;
  showSidebar(!settings.sidebarHidden);
  previewColumn.style.width = `${settings.previewShare * 100}%`;
  problems.panel.style.height = `${settings.problemsHeight}px`;
  problems.setCollapsed(settings.problemsCollapsed);
  preview.setZoom(settings.zoom);
  problems.onToggle = (problemsCollapsed) => save({ problemsCollapsed });
  preview.onZoomChange = (zoom) => save({ zoom });
}

function settingsMenu(event: MouseEvent): void {
  const theme = (value: typeof settings.theme, label: string) => ({
    label: `${settings.theme === value ? "● " : "○ "}${label}`,
    run: () => {
      save({ theme: value });
      applyTheme();
    },
  });
  contextMenu(event.clientX, event.clientY, [
    theme("system", "Tema di sistema"),
    theme("light", "Tema chiaro"),
    theme("dark", "Tema scuro"),
    "separator",
    { label: `Carattere più grande (ora ${settings.fontSize}px)`, run: () => setFontSize(settings.fontSize + 1) },
    { label: "Carattere più piccolo", run: () => setFontSize(settings.fontSize - 1) },
  ]);
}

async function exportAs(format: "pdf" | "png" | "svg"): Promise<void> {
  // L'esportazione usa i buffer del backend, già allineati all'editor.
  await editors.saveAll();
  await exportDocument(format, preview.currentPage());
}
preview.onExport = () => void exportAs("pdf");
preview.onExportMenu = (event) =>
  contextMenu(event.clientX, event.clientY, [
    { label: "PDF (tutto il documento)", run: () => void exportAs("pdf") },
    { label: "PNG (pagina corrente)", run: () => void exportAs("png") },
    { label: "SVG (pagina corrente)", run: () => void exportAs("svg") },
  ]);

client.onReconnect = async () => {
  if (!project) return;
  const current = await client.request<ProjectInfo | null>("project.current");
  if (current?.root !== project.root) await client.request("project.open", { path: project.root });
  for (const file of editors.files.values()) await editors.resync(file);
  await client.request("preview.refresh");
};
client.onStatus = (connected) => {
  if (!connected) {
    status.className = "status error";
    status.textContent = token ? "Disconnesso" : "Token mancante: usa l'indirizzo stampato dal server";
  }
};

window.addEventListener("beforeunload", (event) => {
  if ([...editors.files.values()].some((f) => editors.isDirty(f))) {
    void editors.saveAll();
    event.preventDefault();
  }
});

client.connect();
await loadSettings();
applySettings();
const current = await client.request<ProjectInfo | null>("project.current");
if (current) await showProject(current);
else {
  // Si riapre l'ultimo progetto; "Progetti…" porta alla schermata iniziale.
  const [last] = await client.request<string[]>("project.recent");
  if (!last || !(await openProject(() => client.request("project.open", { path: last })))) {
    startScreen(openProject, false);
  }
}
