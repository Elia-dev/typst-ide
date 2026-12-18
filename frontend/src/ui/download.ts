import { token } from "../protocol/client";
import { h } from "./dom";

/** Scarica un'esportazione; gli errori di compilazione diventano un avviso. */
export async function exportDocument(format: "pdf" | "png" | "svg", page = 0): Promise<void> {
  const response = await fetch(`/export/${format}?page=${page}&token=${token}`);
  if (!response.ok) return alert(await response.text());
  const disposition = response.headers.get("content-disposition") ?? "";
  const name = decodeURIComponent(disposition.split("''")[1] ?? `documento.${format}`);
  const url = URL.createObjectURL(await response.blob());
  h("a", { href: url, download: name }).click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
