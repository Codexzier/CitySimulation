#!/usr/bin/env bash
# Startet die Stadtsimulation ohne Docker auf diesem Rechner (z. B. PC mit x86-64).
# Standard: nur lokal erreichbar unter http://localhost:8080.
#
#   ./scripts/start-lokal.sh
#   PORT=8090 ./scripts/start-lokal.sh            # anderer Port
#   ADRESSE=0.0.0.0 ./scripts/start-lokal.sh      # auch im Heimnetz erreichbar
#
# Alle weiteren Einstellungen wie in docker-compose.yml als Umgebungsvariablen.
# Kennwort und Schlüssel liest das Skript wie docker compose aus .env (cp -n .env.example .env);
# Angaben beim Aufruf haben Vorrang vor .env.
# Beenden mit Strg+C: Die Städte werden vorher gespeichert (./data/spielstaende/).
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -f .env ]; then
  while IFS='=' read -r name wert || [ -n "$name" ]; do
    [[ "$name" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || continue   # Kommentare und Leerzeilen
    [ -n "${!name+x}" ] && continue                          # beim Aufruf gesetzt
    eval "export $name=$wert"
  done < .env
fi

fehlt() {
  echo "Fehlt: $1" >&2
  echo "       $2" >&2
  exit 1
}
command -v cargo >/dev/null || fehlt "Rust (cargo)" "https://rustup.rs – danach ein neues Terminal öffnen"
command -v node >/dev/null || fehlt "Node.js 18 oder neuer" "z. B. sudo apt install nodejs npm"
command -v npm >/dev/null || fehlt "npm" "z. B. sudo apt install npm"

# three.js einmalig holen, Modelle bei jedem Start frisch auspacken (dauert wenige Sekunden)
if [ ! -d node_modules/three ]; then
  npm ci --omit=dev --no-audit --no-fund
fi
node scripts/prepare-assets.mjs

export ADRESSE="${ADRESSE:-127.0.0.1}"
exec cargo run --release --locked
