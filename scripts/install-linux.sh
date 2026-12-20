#!/usr/bin/env bash
# Installa typst-ide nel menu delle applicazioni dell'utente (senza sudo).
# Richiede di aver già eseguito scripts/build.sh.
#   scripts/install-linux.sh              installa o aggiorna
#   scripts/install-linux.sh --uninstall  rimuove
set -euo pipefail
cd "$(dirname "$0")/.."

data="${XDG_DATA_HOME:-$HOME/.local/share}"
bin="$HOME/.local/bin"
icon="$data/icons/hicolor/scalable/apps/typst-ide.svg"
entry="$data/applications/typst-ide.desktop"

if [[ "${1:-}" == --uninstall ]]; then
  [[ -x $bin/typst-ide-app ]] && "$bin/typst-ide-app" --quit
  rm -f "$bin/typst-ide" "$bin/typst-ide-app" "$icon" "$entry"
  echo "Rimosso."
  exit 0
fi

[[ -x target/release/typst-ide ]] || { echo "prima esegui scripts/build.sh" >&2; exit 1; }
# Il server acceso userebbe ancora la versione vecchia.
[[ -x $bin/typst-ide-app ]] && "$bin/typst-ide-app" --quit

install -Dm755 target/release/typst-ide "$bin/typst-ide"
install -Dm755 scripts/typst-ide-app.sh "$bin/typst-ide-app"
install -Dm644 frontend/public/favicon.svg "$icon"
# Senza questo GTK si fida di un eventuale icon-theme.cache vecchio e non
# vede l'icona appena copiata.
touch "$data/icons/hicolor"
mkdir -p "$(dirname "$entry")"
cat >"$entry" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Typst IDE
Comment=Editor Typst locale con anteprima in tempo reale
Exec="$bin/typst-ide-app"
Icon=typst-ide
Terminal=false
# Classe della finestra --app di Chrome: la barra le assegna questa voce.
StartupWMClass=127.0.0.1
Categories=Office;
Keywords=typst;editor;documenti;pdf;
Actions=quit;

[Desktop Action quit]
Name=Chiudi il server
Exec="$bin/typst-ide-app" --quit
DESKTOP
command -v update-desktop-database >/dev/null && update-desktop-database "$(dirname "$entry")" || true
echo "Installato: cerca \"Typst IDE\" nel menu."
