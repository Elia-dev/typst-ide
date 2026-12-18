// Scrive le note di licenza di tutto ciò che finisce nell'eseguibile.
// Uso: node scripts/licenses.mjs <host-triple> <file di uscita>
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const [host, out] = process.argv.slice(2);
if (!host || !out) throw new Error("uso: node scripts/licenses.mjs <host-triple> <uscita>");

const cargo = (...args) =>
  execFileSync("cargo", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 });
const LICENSE_FILE = /^(licen[sc]e|copying|notice|unlicense|copyright)/i;

const texts = new Map(); // testo -> componenti che lo usano
const components = [];

function add(name, version, license, dir, extra = []) {
  const id = `${name} ${version}`;
  components.push(`- ${id} (${license})`);
  const files = readdirSync(dir).filter((f) => LICENSE_FILE.test(f));
  for (const file of [...files, ...extra]) {
    const path = join(dir, file);
    if (!existsSync(path) || !statSync(path).isFile()) continue;
    const text = readFileSync(path, "utf8").replace(/\r\n/g, "\n").trim();
    if (!texts.has(text)) texts.set(text, []);
    texts.get(text).push(`${id}: ${file}`);
  }
  // Senza file propri la licenza deve permettere di allegare il testo standard.
  if (files.length === 0) {
    if (!/Apache-2\.0|0BSD|CC0/.test(license)) {
      throw new Error(`${id} (${license}): nessun testo di licenza, va aggiunto a mano`);
    }
  }
}

// Crate: dipendenze normali del server (per l'host) e del modulo WASM.
const seen = new Set();
for (const [crate, target] of [["ide-server", host], ["syntax-wasm", "wasm32-unknown-unknown"]]) {
  const meta = JSON.parse(
    cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", target),
  );
  const packages = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const stack = [meta.packages.find((p) => p.name === crate && !p.source).id];
  const visited = new Set();
  while (stack.length) {
    const id = stack.pop();
    if (visited.has(id)) continue;
    visited.add(id);
    for (const dep of nodes.get(id).deps) {
      if (dep.dep_kinds.some((k) => k.kind === null)) stack.push(dep.pkg);
    }
    const p = packages.get(id);
    if (!p.source || seen.has(id)) continue;
    seen.add(id);
    add(p.name, p.version, p.license, dirname(p.manifest_path), ["assets/LICENSE.txt"]);
  }
}

// Pacchetti npm inclusi nel bundle (esclusi quelli di solo sviluppo).
const lock = JSON.parse(readFileSync(join(root, "frontend/package-lock.json"), "utf8"));
for (const [path, p] of Object.entries(lock.packages)) {
  if (!path || p.dev) continue;
  add(path.replace(/^.*node_modules\//, ""), p.version, p.license, join(root, "frontend", path));
}

const embedded = cargo("run", "--quiet", "--locked", "-p", "ide-core", "--example", "embedded_notices");
const rule = "=".repeat(78);
const section = (title, body) => `${rule}\n${title}\n${rule}\n\n${body}\n`;
const apache = readFileSync(join(root, "scripts/licenses/Apache-2.0.txt"), "utf8").trim();

writeFileSync(
  out,
  [
    "Note di licenza dei componenti di terzi inclusi in typst-ide.\n",
    section(
      "COMPONENTI",
      "I sorgenti di ogni crate (anche di quelle MPL-2.0) sono su https://crates.io,\n" +
        "quelli dei pacchetti npm su https://www.npmjs.com.\n\n" +
        components.sort().join("\n"),
    ),
    section(
      "Apache License 2.0",
      "Vale per i componenti Apache-2.0 che non includono un proprio file di licenza\n" +
        "(tra cui le crate di Typst, (c) The Typst Project Developers).\n\n" + apache,
    ),
    ...[...texts].map(([text, users]) => section(users.join("\n"), text)),
    section("DATI INCORPORATI", embedded.trim()),
  ].join("\n"),
);
console.log(`Note di licenza: ${components.length} componenti in ${out}`);
