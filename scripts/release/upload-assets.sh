#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Upload Asset Release con Retry (`scripts/release/upload-assets.sh`)
# Carica uno o più file sulla bozza GitHub Release (`--clobber`) applicando
# fino a 3 tentativi con backoff lineare (`5s`, `10s`) contro errori transitori
# di rete o concorrenza tra runner paralleli.
#
# Uso:
#   ./scripts/release/upload-assets.sh <tag> <file1> [file2 ...]

# === 2. Configurazione Sicura & Validazione Parametri ===
set -euo pipefail

if [ "$#" -lt 2 ]; then
  echo "Uso: $0 <tag> <file1> [file2 ...]" >&2
  exit 1
fi

TAG="$1"
shift

for f in "$@"; do
  if [ ! -f "$f" ]; then
    echo "::error::Asset mancante per upload su ${TAG}: ${f}" >&2
    exit 1
  fi
done

# === 3. Upload con Retry ===
for attempt in 1 2 3; do
  echo "[ATLAS] Upload su ${TAG} (tentativo ${attempt}/3): $*"
  if gh release upload "${TAG}" "$@" --clobber; then
    echo "[ATLAS] Upload completato su ${TAG}."
    exit 0
  fi
  if [ "${attempt}" -lt 3 ]; then
    delay=$((5 * attempt))
    echo "[ATLAS] Upload fallito, nuovo tentativo tra ${delay}s..."
    sleep "${delay}"
  fi
done

echo "::error::Upload su ${TAG} fallito dopo 3 tentativi." >&2
exit 1
