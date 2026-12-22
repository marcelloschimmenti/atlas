#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Suite Test End-to-End Playwright (`scripts/check/e2e.sh`)
# Compila il bundle Tauri in `frontend/dist/`, opzionalmente installa il browser
# Chromium (usato nei runner CI) ed esegue i test E2E Desktop + Mobile.
#
# Variabili ambiente opzionali:
#   ATLAS_SKIP_INSTALL=1       Salta `npm ci`
#   ATLAS_INSTALL_BROWSERS=1   Esegue `playwright install chromium --with-deps`
#   ATLAS_SKIP_BUILD=1         Salta `npm run build:ui:tauri`

# === 2. Configurazione Sicura & Posizionamento Root ===
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "${ROOT_DIR}"

# === 3. Preparazione Dipendenze & Bundle Frontend ===
if [ "${ATLAS_SKIP_INSTALL:-0}" != "1" ]; then
  npm --prefix frontend ci --no-audit --no-fund
fi

if [ "${ATLAS_SKIP_BUILD:-0}" != "1" ]; then
  npm run build:ui:tauri
fi

# === 4. Installazione Opzionale Chromium (CI) ===
if [ "${ATLAS_INSTALL_BROWSERS:-0}" = "1" ]; then
  echo "[ATLAS] Installazione Chromium Playwright con dipendenze OS..."
  npx --prefix frontend playwright install chromium --with-deps
fi

# === 5. Esecuzione Test Playwright ===
echo "[ATLAS] Avvio suite Playwright E2E (Desktop + Mobile)..."
npm --prefix frontend run test:e2e

echo "[ATLAS] Suite Playwright E2E completata con successo."
