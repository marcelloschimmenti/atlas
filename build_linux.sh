#!/usr/bin/env bash
# ============================================================================
# ATLAS HUD - Script Build Pacchetto Portabile Linux (.tar.gz)
# Crea il bundle autonomo in `dists/linux/Atlas` con binario Node.js,
# sorgenti, dipendenze production-only e launcher `avvia_atlas.sh`.
# Passare `--skip-tar` per preparare solo la cartella per `.deb`/`.rpm`.
# ============================================================================
set -euo pipefail

cd "$(dirname "$0")"
ROOT_DIR="$(pwd)"
VER="${1:-}"
SKIP_TAR="${2:-}"

# === 1. Verifica Node.js & Risoluzione Versione SemVer ===
if ! command -v node >/dev/null 2>&1; then
  echo "[ERRORE] Node.js non trovato nel PATH." >&2
  exit 1
fi

if [ -z "$VER" ] && [ -f "$ROOT_DIR/package.json" ]; then
  VER="$(node -e "console.log(JSON.parse(require('fs').readFileSync('package.json','utf8')).version || '')")"
fi

# === 2. Copia Sorgenti, Binario Node.js & Dipendenze Production-Only ===
DIST_DIR="$ROOT_DIR/dists/linux"
APP_DIR="$DIST_DIR/Atlas"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR"

cp "$(command -v node)" "$APP_DIR/node"
chmod +x "$APP_DIR/node"

for f in server.ts package.json package-lock.json metadata.json .env.example; do
  if [ -f "$ROOT_DIR/$f" ]; then
    cp "$ROOT_DIR/$f" "$APP_DIR/$f"
  fi
done

for d in src templates static; do
  if [ -d "$ROOT_DIR/$d" ]; then
    cp -R "$ROOT_DIR/$d" "$APP_DIR/$d"
  fi
done

if [ -f "$APP_DIR/package-lock.json" ]; then
  (cd "$APP_DIR" && npm ci --omit=dev --no-audit --no-fund)
else
  (cd "$APP_DIR" && npm install --omit=dev --no-audit --no-fund)
fi
rm -f "$APP_DIR/package-lock.json"

# === 3. Generazione Launcher Linux & Archiviazione .tar.gz ===
cat <<'EOF' > "$APP_DIR/avvia_atlas.sh"
#!/usr/bin/env bash
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$DIR" || exit 1

if [ ! -f ".env" ] && [ -f ".env.example" ]; then
  cp ".env.example" ".env"
  echo "[AVVISO] Creato .env da .env.example. Inserisci la tua GEMINI_API_KEY in .env!"
fi

echo "[AVVIO] Avvio ATLAS HUD su http://localhost:3000 ..."
(
  for _ in $(seq 1 40); do
    if "$DIR/node" -e "fetch('http://127.0.0.1:3000/api/settings').then(r => process.exit(r.status === 200 ? 0 : 1)).catch(() => process.exit(1))" >/dev/null 2>&1; then
      if command -v xdg-open >/dev/null 2>&1; then
        xdg-open "http://localhost:3000" >/dev/null 2>&1 &
      elif command -v gio >/dev/null 2>&1; then
        gio open "http://localhost:3000" >/dev/null 2>&1 &
      elif command -v sensible-browser >/dev/null 2>&1; then
        sensible-browser "http://localhost:3000" >/dev/null 2>&1 &
      fi
      break
    fi
    sleep 0.25
  done
) &

export ATLAS_MANAGED_RESTART=1
while true; do
  "$DIR/node" "$DIR/server.ts"
  EXIT_CODE=$?
  if [ "$EXIT_CODE" -eq 75 ]; then
    echo
    echo "[RIAVVIO] Riavvio del server ATLAS in corso..."
    continue
  fi
  exit "$EXIT_CODE"
done
EOF
chmod +x "$APP_DIR/avvia_atlas.sh"

if [ "$SKIP_TAR" != "--skip-tar" ]; then
  if [ -n "$VER" ]; then
    ARCHIVE_NAME="Atlas-Linux-v${VER}-x64.tar.gz"
  else
    ARCHIVE_NAME="Atlas-Linux-x64.tar.gz"
  fi

  tar -czf "$DIST_DIR/$ARCHIVE_NAME" -C "$DIST_DIR" "Atlas"
  echo "[OK] Build Linux completata: $APP_DIR e $DIST_DIR/$ARCHIVE_NAME"
else
  echo "[OK] File Linux preparati in $APP_DIR"
fi
