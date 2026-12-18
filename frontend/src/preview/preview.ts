// Anteprima: una casella per pagina; l'SVG si scarica solo per le pagine
// visibili il cui hash è cambiato.

import { client } from "../protocol/client";
import { h } from "../ui/dom";

interface PageInfo {
  hash: string;
  width: number;
  height: number;
}

interface PageView {
  box: HTMLDivElement;
  image: HTMLImageElement | null;
  /** Hash dell'SVG attualmente mostrato. */
  shown: string;
  visible: boolean;
}

export type Zoom = "width" | "page" | number;

const PT_TO_PX = 96 / 72;
const STEPS = [0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4];

export class Preview {
  readonly scroller = h("div", { class: "preview-scroll", tabIndex: 0 });
  readonly toolbar: HTMLElement;
  private sheet = h("div", { class: "preview-sheet" });
  private pages: PageView[] = [];
  private info: PageInfo[] = [];
  private revision = 0;
  private zoom: Zoom = "width";
  private inflight = false;
  private again = false;
  private observer: IntersectionObserver;
  private zoomSelect: HTMLSelectElement;
  private pageInput = h("input", { class: "page-input", value: "0", inputMode: "numeric" });
  private pageCount = h("span", {}, "0");
  onZoomChange: (zoom: Zoom) => void = () => {};
  /** Doppio click: pagina (da 0) e coordinate in pt dall'angolo in alto a sinistra. */
  onJump: (revision: number, page: number, x: number, y: number) => void = () => {};
  /** Comando "mostra il cursore nell'anteprima". */
  onLocate: () => void = () => {};
  onExport: () => void = () => {};
  onExportMenu: (event: MouseEvent) => void = () => {};

  constructor() {
    this.scroller.append(this.sheet);
    this.observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const page = this.pages[Number((entry.target as HTMLElement).dataset.index)];
          if (page) page.visible = entry.isIntersecting;
        }
        void this.fetch();
      },
      { root: this.scroller, rootMargin: "50% 0px" },
    );

    this.zoomSelect = h(
      "select",
      {
        title: "Zoom",
        onchange: () => {
          const value = this.zoomSelect.value;
          this.setZoom(value === "width" || value === "page" ? value : Number(value));
        },
      },
      h("option", { value: "width" }, "Adatta larghezza"),
      h("option", { value: "page" }, "Adatta pagina"),
      ...STEPS.map((s) => h("option", { value: String(s) }, `${Math.round(s * 100)}%`)),
    );
    this.pageInput.onchange = () => this.scrollToPage(Number(this.pageInput.value) - 1);
    this.toolbar = h(
      "div",
      { class: "preview-toolbar" },
      h("button", { title: "Pagina precedente", onclick: () => this.scrollToPage(this.currentPage() - 1) }, "‹"),
      h("span", { class: "page-indicator" }, "Pagina ", this.pageInput, " di ", this.pageCount),
      h("button", { title: "Pagina successiva", onclick: () => this.scrollToPage(this.currentPage() + 1) }, "›"),
      h("span", { class: "spacer" }),
      h("button", { title: "Vai alla posizione del cursore (Ctrl+J)", onclick: () => this.onLocate() }, "⌖"),
      h("button", { title: "Riduci", onclick: () => this.stepZoom(-1) }, "−"),
      this.zoomSelect,
      h("button", { title: "Ingrandisci", onclick: () => this.stepZoom(1) }, "+"),
      h("button", { class: "primary", onclick: () => this.onExport() }, "Esporta PDF"),
      h("button", { title: "Altri formati", onclick: (e: MouseEvent) => this.onExportMenu(e) }, "▾"),
    );

    this.scroller.onscroll = () => this.updateIndicator();
    this.scroller.addEventListener(
      "wheel",
      (event) => {
        if (!event.ctrlKey) return;
        event.preventDefault();
        this.stepZoom(event.deltaY < 0 ? 1 : -1);
      },
      { passive: false },
    );
    new ResizeObserver(() => this.layout()).observe(this.scroller);
    this.scroller.ondblclick = (event) => {
      const box = (event.target as HTMLElement).closest<HTMLElement>(".page");
      if (!box) return;
      const rect = box.getBoundingClientRect();
      const index = Number(box.dataset.index);
      const scale = rect.width / this.info[index].width;
      this.onJump(this.revision, index, (event.clientX - rect.left) / scale, (event.clientY - rect.top) / scale);
    };
  }

  update(revision: number, info: PageInfo[]): void {
    this.revision = revision;
    this.info = info;
    while (this.pages.length > info.length) {
      const page = this.pages.pop()!;
      this.observer.unobserve(page.box);
      if (page.image) URL.revokeObjectURL(page.image.src);
      page.box.remove();
    }
    while (this.pages.length < info.length) {
      const box = h("div", { class: "page" });
      box.dataset.index = String(this.pages.length);
      this.sheet.append(box);
      this.pages.push({ box, image: null, shown: "", visible: false });
      this.observer.observe(box);
    }
    this.pageCount.textContent = String(info.length);
    this.layout();
    this.updateIndicator();
    void this.fetch();
  }

  clear(): void {
    this.update(0, []);
    this.scroller.scrollTop = 0;
  }

  setZoom(zoom: Zoom): void {
    const center = this.scroller.scrollTop + this.scroller.clientHeight / 2;
    const ratio = center / Math.max(1, this.scroller.scrollHeight);
    this.zoom = zoom;
    this.layout();
    this.scroller.scrollTop = ratio * this.scroller.scrollHeight - this.scroller.clientHeight / 2;
    this.onZoomChange(zoom);
  }

  getZoom(): Zoom {
    return this.zoom;
  }

  private stepZoom(direction: 1 | -1): void {
    const current = this.scaleFor(this.currentPage()) / PT_TO_PX;
    const next =
      direction > 0
        ? (STEPS.find((s) => s > current + 0.001) ?? STEPS[STEPS.length - 1])
        : ([...STEPS].reverse().find((s) => s < current - 0.001) ?? STEPS[0]);
    this.setZoom(next);
  }

  /** Pixel CSS per punto tipografico. */
  private scaleFor(index: number): number {
    const page = this.info[index];
    if (!page) return PT_TO_PX;
    if (typeof this.zoom === "number") return this.zoom * PT_TO_PX;
    const width = Math.max(50, this.scroller.clientWidth - 32) / page.width;
    if (this.zoom === "width") return width;
    return Math.min(width, Math.max(50, this.scroller.clientHeight - 32) / page.height);
  }

  private layout(): void {
    this.zoomSelect.value = String(this.zoom);
    this.info.forEach((page, i) => {
      const scale = this.scaleFor(i);
      this.pages[i].box.style.width = `${page.width * scale}px`;
      this.pages[i].box.style.height = `${page.height * scale}px`;
    });
  }

  private async fetch(): Promise<void> {
    if (this.inflight) {
      this.again = true;
      return;
    }
    const indices = this.pages
      .map((page, i) => (page.visible && page.shown !== this.info[i].hash ? i : -1))
      .filter((i) => i >= 0);
    if (!indices.length) return;
    this.inflight = true;
    try {
      const results = await client.request<{ index: number; hash: string; svg: string }[]>(
        "preview.pages",
        { revision: this.revision, indices },
      );
      await Promise.all(results.map((r) => this.show(r.index, r.hash, r.svg)));
    } catch (error: any) {
      // "stale": è in arrivo un risultato più recente.
      if (error.code !== "stale") console.error(error);
    }
    this.inflight = false;
    if (this.again) {
      this.again = false;
      void this.fetch();
    }
  }

  /** Sostituisce l'immagine solo quando la nuova è pronta: niente sfarfallio. */
  private async show(index: number, hash: string, svg: string): Promise<void> {
    const page = this.pages[index];
    if (!page) return;
    const image = new Image();
    image.draggable = false;
    image.alt = `Pagina ${index + 1}`;
    image.src = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
    await image.decode().catch(() => {});
    if (this.pages[index] !== page) return URL.revokeObjectURL(image.src);
    if (page.image) {
      URL.revokeObjectURL(page.image.src);
      page.image.replaceWith(image);
    } else {
      page.box.prepend(image);
    }
    page.image = image;
    page.shown = hash;
  }

  currentPage(): number {
    const middle = this.scroller.getBoundingClientRect().top + this.scroller.clientHeight / 2;
    let low = 0;
    let high = this.pages.length - 1;
    while (low < high) {
      const mid = (low + high) >> 1;
      if (this.pages[mid].box.getBoundingClientRect().bottom < middle) low = mid + 1;
      else high = mid;
    }
    return low;
  }

  private updateIndicator(): void {
    if (document.activeElement === this.pageInput) return;
    this.pageInput.value = String(this.pages.length ? this.currentPage() + 1 : 0);
  }

  scrollToPage(index: number): void {
    const page = this.pages[Math.max(0, Math.min(index, this.pages.length - 1))];
    page?.box.scrollIntoView({ block: "start" });
  }

  /** Porta in vista un punto della pagina e lo evidenzia brevemente. */
  reveal(index: number, x: number, y: number): void {
    const page = this.pages[index];
    if (!page) return;
    const scale = this.scaleFor(index);
    const marker = h("div", { class: "jump-marker" });
    marker.style.left = `${x * scale}px`;
    marker.style.top = `${y * scale}px`;
    page.box.append(marker);
    marker.scrollIntoView({ block: "center", inline: "nearest" });
    setTimeout(() => marker.remove(), 1600);
  }
}
