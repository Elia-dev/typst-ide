#!/usr/bin/env bash
# Avvio di typst-ide dal menu: un solo server, aperto in una finestra dedicata.
#   typst-ide-app          apre l'IDE (avvia il server se serve)
#   typst-ide-app --quit   chiude il server
set -eu
umask 077
bin="$HOME/.local/bin/typst-ide"
run="${XDG_RUNTIME_DIR:-$HOME/.cache}/typst-ide"
mkdir -p "$run"

fail() {
  echo "$1" >&2
  command -v notify-send >/dev/null && notify-send -i typst-ide "Typst IDE" "$1"
  exit 1
}

# Vero se il pid salvato è ancora il nostro server (anche dopo un aggiornamento).
running() {
  [[ -s $run/pid ]] && [[ "$(readlink "/proc/$(cat "$run/pid")/exe" 2>/dev/null)" == "$bin"* ]]
}

# Evita due server con un doppio clic sul menu.
exec 9>"$run/lock"
flock 9

if [[ "${1:-}" == --quit ]]; then
  if running; then kill "$(cat "$run/pid")"; fi
  rm -f "$run/pid"
  exit 0
fi

if ! running; then
  setsid "$bin" --no-open >"$run/log" 2>&1 9>&- &
  echo $! >"$run/pid"
  for _ in $(seq 50); do
    grep -q 'http://' "$run/log" && break
    sleep 0.1
  done
fi
url=$(grep -o 'http://[^ ]*' "$run/log" | head -1) || fail "Avvio non riuscito: vedi $run/log"

for browser in google-chrome chromium chromium-browser; do
  if command -v "$browser" >/dev/null; then
    setsid "$browser" --app="$url" >/dev/null 2>&1 9>&- &
    exit 0
  fi
done
setsid xdg-open "$url" >/dev/null 2>&1 9>&- &
