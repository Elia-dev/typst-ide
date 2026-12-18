// Errori e avvisi: sottolineature nell'editor e pannello "Problemi".

import { setDiagnostics, lintGutter, type Diagnostic as LintDiagnostic } from "@codemirror/lint";
import type { Text } from "@codemirror/state";
import { client } from "../protocol/client";
import { h } from "../ui/dom";
import type { Editors } from "./editors";

export interface Problem {
  severity: "error" | "warning";
  message: string;
  hints: string[];
  location: { path: string; from: number; to: number; line: number; column: number } | null;
}

interface Report {
  items: Problem[];
  /** Versioni dei documenti a cui si riferiscono le posizioni. */
  versions: Record<string, number>;
}

function toLint(problem: Problem, doc: Text): LintDiagnostic {
  const { from, to } = problem.location!;
  let start = Math.min(from, doc.length);
  let end = Math.min(Math.max(to, start), doc.length);
  // Un intervallo vuoto non si vedrebbe.
  if (start === end) {
    if (end < doc.lineAt(start).to) end += 1;
    else if (start > 0) start -= 1;
  }
  return {
    from: start,
    to: end,
    severity: problem.severity,
    message: problem.message,
    renderMessage: () => messageNode(problem),
  };
}

function messageNode(problem: Problem): HTMLElement {
  return h(
    "div",
    {},
    h("div", {}, problem.message),
    ...problem.hints.map((hint) => h("div", { class: "hint" }, `Suggerimento: ${hint}`)),
  );
}

export class Problems {
  private report: Report = { items: [], versions: {} };
  private list = h("div", { class: "problems-list" });
  private summary = h("span", {}, "Problemi");
  private collapsed = false;
  readonly panel: HTMLElement;
  /** Chiamata a ogni nuovo rapporto: percorso → gravità peggiore. */
  onReport: (files: Map<string, Problem["severity"]>) => void = () => {};
  onToggle: (collapsed: boolean) => void = () => {};

  constructor(private editors: Editors) {
    const header = h(
      "button",
      { class: "problems-header", onclick: () => this.setCollapsed(!this.collapsed) },
      this.summary,
    );
    this.panel = h("div", { class: "problems" }, header, this.list);
    editors.extensions.push(() => lintGutter());
    client.on("diagnostics", (report: Report) => {
      this.report = report;
      for (const path of editors.files.keys()) this.apply(path);
      this.render();
    });
  }

  setCollapsed(collapsed: boolean): void {
    this.collapsed = collapsed;
    this.panel.classList.toggle("collapsed", collapsed);
    this.onToggle(collapsed);
  }

  clear(): void {
    this.report = { items: [], versions: {} };
    this.render();
  }

  /** Applica al buffer di `path`, se è ancora quello compilato. */
  apply(path: string): void {
    const file = this.editors.files.get(path);
    if (!file?.state) return;
    const version = this.report.versions[path];
    if (version !== undefined && version !== file.version) return;
    const active = path === this.editors.active;
    const state = active ? this.editors.view.state : file.state;
    const found = this.report.items
      .filter((p) => p.location?.path === path)
      .map((p) => toLint(p, state.doc));
    const spec = setDiagnostics(state, found);
    if (active) this.editors.view.dispatch(spec);
    file.state = active ? this.editors.view.state : state.update(spec).state;
  }

  private render(): void {
    const { items } = this.report;
    const errors = items.filter((p) => p.severity === "error").length;
    this.summary.textContent = items.length
      ? `Problemi — ${errors} errori, ${items.length - errors} avvisi`
      : "Problemi — nessuno";

    this.list.replaceChildren(
      ...items.map((problem) => {
        const at = problem.location;
        return h(
          "div",
          {
            class: `problem ${problem.severity}`,
            onclick: () => at && void this.editors.goTo(at.path, at.from),
          },
          messageNode(problem),
          at && h("span", { class: "where" }, `${at.path}:${at.line}:${at.column}`),
        );
      }),
    );

    const files = new Map<string, Problem["severity"]>();
    for (const { location, severity } of items) {
      if (location && files.get(location.path) !== "error") files.set(location.path, severity);
    }
    this.onReport(files);
  }
}
