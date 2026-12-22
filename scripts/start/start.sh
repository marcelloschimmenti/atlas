#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Wrapper Avvio Sviluppo POSIX (`scripts/start/start.sh`)
# Avvia rapidamente l'ambiente di sviluppo ATLAS su Linux e macOS delegando
# al launcher unificato Node.js `scripts/start/dev.mjs`.
#
# Uso:
#   ./scripts/start/start.sh [tauri|ui|preview|android|ios] [argomenti extra...]

# === 2. Configurazione Sicura Shell ===
set -euo pipefail

# Individua la directory dello script anche se invocato da un percorso relativo.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Verifica che Node.js sia presente nel PATH prima di avviare il launcher.
if ! command -v node >/dev/null 2>&1; then
  echo "[ATLAS] Errore: Node.js 22+ non trovato nel PATH." >&2
  exit 1
fi

# === 3. Avvio Launcher Multipiattaforma ===
# Inoltra tutti gli argomenti preservando gli spazi originali (`"$@"`).
exec node "${SCRIPT_DIR}/dev.mjs" "$@"
