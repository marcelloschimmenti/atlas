#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Build Pacchetti Nativi Linux Tauri 2 (`scripts/build/linux.sh`)
# Compila i pacchetti nativi Linux tramite Tauri 2:
#   - `.deb`      (`dists/linux/Atlas-Linux-v<VER>-amd64.deb`)
#   - `.rpm`      (`dists/linux/Atlas-Linux-v<VER>-x86_64.rpm`)
#   - `.AppImage` (`dists/linux/Atlas-Linux-v<VER>-x86_64.AppImage`)
#
# Variabili ambiente opzionali:
#   ATLAS_INSTALL_LINUX_DEPS=1   Installa dipendenze WebKit/GTK/rpm via apt-get (CI)
#   ATLAS_SKIP_INSTALL=1         Salta `npm ci`

# === 2. Configurazione Sicura & Risoluzione Versione ===
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "${ROOT_DIR}"

VER="${1:-}"
if [ -z "${VER}" ]; then
  VER="$(node -e "console.log(JSON.parse(require('fs').readFileSync('src-tauri/tauri.conf.json','utf8')).version)")"
fi
VER="${VER#v}"

echo "[ATLAS] Build Linux Tauri 2 — versione v${VER}"

# === 3. Dipendenze Sistema Linux Opzionali (Ubuntu/Debian CI) ===
if [ "${ATLAS_INSTALL_LINUX_DEPS:-0}" = "1" ] && command -v apt-get >/dev/null 2>&1; then
  echo "[ATLAS] Installazione dipendenze Tauri & packaging Linux..."
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends \
    libwebkit2gtk-4.1-dev \
    libayatana-appindicator3-dev \
    librsvg2-dev \
    patchelf \
    libgtk-3-dev \
    libxdo-dev \
    rpm
fi

# === 4. Installazione Dipendenze Frontend ===
if [ "${ATLAS_SKIP_INSTALL:-0}" != "1" ]; then
  echo "[ATLAS] Installazione dipendenze frontend (npm ci)..."
  npm --prefix frontend ci --no-audit --no-fund
fi

# === 5. Compilazione Bundle Linux & Copia Artefatti ===
export NO_STRIP="${NO_STRIP:-true}"
export APPIMAGE_EXTRACT_AND_RUN="${APPIMAGE_EXTRACT_AND_RUN:-1}"

echo "[ATLAS] Avvio tauri build (--bundles deb,rpm,appimage)..."
node frontend/node_modules/@tauri-apps/cli/tauri.js build --bundles deb,rpm,appimage

mkdir -p dists/linux
cp src-tauri/target/release/bundle/deb/*.deb "dists/linux/Atlas-Linux-v${VER}-amd64.deb"
cp src-tauri/target/release/bundle/rpm/*.rpm "dists/linux/Atlas-Linux-v${VER}-x86_64.rpm"
cp src-tauri/target/release/bundle/appimage/*.AppImage "dists/linux/Atlas-Linux-v${VER}-x86_64.AppImage"

echo "[ATLAS] Pacchetti Linux pronti in dists/linux/."
