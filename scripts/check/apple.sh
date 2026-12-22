#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Verifica Cross-Platform Apple (`scripts/check/apple.sh`)
# Esegue su macOS la verifica `cargo clippy` sia sul target desktop macOS sia
# sulla staticlib `aarch64-apple-ios` utilizzata per il sideloading `.ipa`.
#
# Variabili ambiente opzionali:
#   ATLAS_SKIP_INSTALL=1   Salta `npm ci` prima del build frontend

# === 2. Configurazione Sicura & Verifica Piattaforma ===
set -euo pipefail

if [ "$(uname -s)" != "Darwin" ]; then
  echo "[ATLAS] Avviso: questo script richiede macOS (Darwin) con Xcode." >&2
  exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "${ROOT_DIR}"

# === 3. Preparazione Frontend per `tauri::generate_context!` ===
if [ "${ATLAS_SKIP_INSTALL:-0}" != "1" ]; then
  npm --prefix frontend ci --no-audit --no-fund
fi
npm run build:ui:tauri

# === 4. Verifica Clippy Desktop macOS & Target iOS ===
echo "[ATLAS] Clippy desktop macOS (--all-targets -- -D warnings)..."
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings

echo "[ATLAS] Clippy staticlib iOS (aarch64-apple-ios --lib -- -D warnings)..."
cargo clippy --manifest-path src-tauri/Cargo.toml --target aarch64-apple-ios --lib -- -D warnings

echo "[ATLAS] Verifica Apple (macOS + iOS) completata con successo."
