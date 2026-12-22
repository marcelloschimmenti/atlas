#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Verifica Workspace Rust (`scripts/check/rust.sh`)
# Esegue i controlli qualitativi e di regressione sul backend Rust condiviso
# (`atlas-core`, `atlas-ffi`, `atlas-tauri`): Clippy strict (`-D warnings`),
# check della feature opzionale `embedded-slm` e unit test completi del workspace.
#
# Uso:
#   ./scripts/check/rust.sh [--with-frontend] [--skip-clippy] [--skip-slm]
#
# Variabili ambiente opzionali:
#   ATLAS_INSTALL_LINUX_DEPS=1   Installa dipendenze WebKit/GTK via apt-get (CI Ubuntu)
#   ATLAS_SKIP_INSTALL=1         Salta `npm ci` quando è attivo `--with-frontend`

# === 2. Configurazione Sicura & Parsing Opzioni ===
set -euo pipefail

WITH_FRONTEND=0
SKIP_CLIPPY=0
SKIP_SLM=0

for arg in "$@"; do
  case "$arg" in
    --with-frontend) WITH_FRONTEND=1 ;;
    --skip-clippy) SKIP_CLIPPY=1 ;;
    --skip-slm) SKIP_SLM=1 ;;
    --help|-h)
      echo "Uso: $0 [--with-frontend] [--skip-clippy] [--skip-slm]"
      exit 0
      ;;
    *)
      echo "[ATLAS] Opzione sconosciuta: ${arg}" >&2
      exit 1
      ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "${ROOT_DIR}"

# === 3. Dipendenze Sistema Linux Opzionali (solo Ubuntu/Debian CI) ===
if [ "${ATLAS_INSTALL_LINUX_DEPS:-0}" = "1" ] && command -v apt-get >/dev/null 2>&1; then
  echo "[ATLAS] Installazione dipendenze Linux WebKit/GTK/AppIndicator..."
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends \
    libwebkit2gtk-4.1-dev \
    libayatana-appindicator3-dev \
    librsvg2-dev \
    patchelf \
    libgtk-3-dev \
    libxdo-dev
fi

# === 4. Preparazione Frontend Opzionale (necessario per tauri::generate_context!) ===
if [ "${WITH_FRONTEND}" = "1" ]; then
  if [ "${ATLAS_SKIP_INSTALL:-0}" != "1" ]; then
    npm --prefix frontend ci --no-audit --no-fund
  fi
  npm run build:ui:tauri
fi

# === 5. Controllo Clippy & Feature `embedded-slm` ===
if [ "${SKIP_CLIPPY}" != "1" ]; then
  echo "[ATLAS] Esecuzione cargo clippy (--all-targets -- -D warnings)..."
  cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
fi

if [ "${SKIP_SLM}" != "1" ]; then
  echo "[ATLAS] Verifica compilazione feature opzionale embedded-slm..."
  cargo check --manifest-path src-tauri/Cargo.toml -p atlas-core --features embedded-slm
fi

# === 6. Esecuzione Unit Test Workspace Rust ===
echo "[ATLAS] Esecuzione unit test workspace Rust..."
cargo test --manifest-path src-tauri/Cargo.toml --workspace -- --nocapture

echo "[ATLAS] Verifica workspace Rust completata con successo."
