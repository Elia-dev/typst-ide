import "./style.css";
import { Problems } from "./editor/diagnostics";
import { Editors } from "./editor/editors";
import { loadSyntax } from "./editor/typst";
import { Preview } from "./preview/preview";
import { client, token } from "./protocol/client";
import { h } from "./ui/dom";
import { splitter } from "./ui/splitter";

interface ProjectInfo {
  root: string;
  main: string | null;
  tree: { path: string; name: string; dir: boolean }[];
}

await loadSyntax();

const editors = new Editors();
const preview = new Preview();
const problems = new Problems(editors);
editors.onActiveChange = (path) => path && problems.apply(path);
const status = h("span", { class: "status" }, "Connessione…");
const title = h("span", { class: "project-title" });

const editorColumn = h("section", { class: "editor-column" }, editors.tabs, editors.banner, editors.host);
editorColumn.append(
  splitter(
    "y",
    () => problems.panel.offsetHeight,
    (height) => (problems.panel.style.height = `${Math.max(28, Math.min(height, editorColumn.clientHeight - 100))}px`),
    -1,
  ),
  problems.panel,
);
const previewColumn = h("section", { class: "preview-column" }, preview.toolbar, preview.scroller);
const workspace = h("main", { class: "workspace" });
workspace.append(
  editorColumn,
  splitter(
    "x",
    () => previewColumn.offsetWidth,
    (width) => (previewColumn.style.width = `${Math.max(200, Math.min(width, workspace.clientWidth - 250))}px`),
    -1,
  ),
  previewColumn,
);
document.getElementById("app")!.append(
  h("header", { class: "topbar" }, h("strong", {}, "Typst IDE"), title, h("span", { class: "spacer" }), status),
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
  if (info.main) await editors.open(info.main);
  await client.request("preview.refresh");
}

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
const current = await client.request<ProjectInfo | null>("project.current");
if (current) await showProject(current);
else {
  const path = prompt("Cartella del progetto da aprire:");
  if (path) await showProject(await client.request("project.open", { path }));
}
