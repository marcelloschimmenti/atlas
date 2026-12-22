#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Verifica Frontend, Build UI & Dry-Run Mobile (`scripts/check/frontend.sh`)
# Esegue lo stesso gate rapido usato in GitHub Actions (`tauri-check.yml` e
# `release.yml`): installazione deterministica `npm ci` (opzionale), controllo
# TypeScript, compilazione Vite per Tauri e dry-run Android / iOS.
#
# Variabili ambiente opzionali:
#   ATLAS_SKIP_INSTALL=1   Salta `npm ci` (utile in sviluppo locale se già installato)
#   ATLAS_SKIP_BUILD=1     Salta `npm run build:ui:tauri`

# === 2. Configurazione Sicura & Posizionamento Root ===
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "${ROOT_DIR}"

# === 3. Installazione Dipendenze Frontend ===
if [ "${ATLAS_SKIP_INSTALL:-0}" != "1" ]; then
  echo "[ATLAS] Installazione deterministica dipendenze frontend (npm ci)..."
  npm --prefix frontend ci --no-audit --no-fund
else
  echo "[ATLAS] Salto npm ci (ATLAS_SKIP_INSTALL=1)."
fi

# === 4. Lint TypeScript & Build Vite Tauri ===
echo "[ATLAS] Verifica statica TypeScript (tsc --noEmit)..."
npm run lint

if [ "${ATLAS_SKIP_BUILD:-0}" != "1" ]; then
  echo "[ATLAS] Compilazione frontend condiviso in frontend/dist/..."
  npm run build:ui:tauri
fi

# === 5. Dry-Run Patch Android / Fire TV / Auto e iOS ===
echo "[ATLAS] Dry-run verifica integrazione Android / Fire TV / Auto..."
node src-tauri/android-firetv/patch-android-manifest.mjs --check

echo "[ATLAS] Dry-run verifica integrazione iOS SLM..."
node src-tauri/ios-assistant/patch-ios-project.mjs --check

echo "[ATLAS] Verifica frontend completata con successo."
