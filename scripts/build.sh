#!/usr/bin/env bash
# Costruisce l'eseguibile autonomo e il relativo archivio in dist/.
set -euo pipefail
cd "$(dirname "$0")/.."

need() {
  command -v "$1" >/dev/null || { echo "manca '$1': vedi README.md" >&2; exit 1; }
}
need cargo
need npm
need node
need wasm-bindgen
rustup target list --installed 2>/dev/null | grep -qx wasm32-unknown-unknown || {
  echo "manca il target: rustup target add wasm32-unknown-unknown" >&2
  exit 1
}

wanted=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
found=$(wasm-bindgen --version | awk '{print $2}')
if [[ "$wanted" != "$found" ]]; then
  echo "wasm-bindgen-cli $found, serve $wanted: cargo install wasm-bindgen-cli --version $wanted" >&2
  exit 1
fi

(cd frontend && npm ci --no-fund --no-audit && npm run build)
cargo build --release --locked -p ide-server

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
host=$(rustc -vV | sed -n 's/^host: //p')
name="typst-ide-$version-$host"
exe=typst-ide
[[ "$host" == *windows* ]] && exe=typst-ide.exe

rm -rf "dist/$name"
mkdir -p "dist/$name"
cp "target/release/$exe" README.md LICENSE "dist/$name/"
node scripts/licenses.mjs "$host" "dist/$name/THIRD-PARTY-NOTICES.txt"
tar -C dist -czf "dist/$name.tar.gz" "$name"
echo "Pronto: dist/$name/$exe e dist/$name.tar.gz"
