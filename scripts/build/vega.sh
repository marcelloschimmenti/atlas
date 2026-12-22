#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Build Kit Amazon Vega OS ARM64 (`scripts/build/vega.sh`)
# Cross-compila la libreria statica C-ABI `libatlas_ffi.a` per architettura
# `aarch64-unknown-linux-gnu` e impacchetta il kit completo per Kepler/Vega OS:
#   - `lib/aarch64-linux-gnu/libatlas_ffi.a`
#   - `include/atlas_ffi.h`
#   - Bridge C++17 & `manifest.toml` aggiornato da `integrations/vega-os/`
#   - Bundle UI condiviso da `frontend/dist/`
# Output: `dists/vega/Atlas-VegaOS-Kit-v<VER>.tar.gz`.
#
# Variabili ambiente opzionali:
#   ATLAS_INSTALL_VEGA_DEPS=1   Installa cross-compilatore gcc/g++ aarch64 (CI)
#   ATLAS_SKIP_INSTALL=1        Salta `npm ci`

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

echo "[ATLAS] Build Kit Amazon Vega OS — versione v${VER}"

# === 3. Dipendenze Cross-Compilazione ARM64 Opzionali ===
if [ "${ATLAS_INSTALL_VEGA_DEPS:-0}" = "1" ] && command -v apt-get >/dev/null 2>&1; then
  echo "[ATLAS] Installazione cross-compilatore ARM64..."
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends gcc-aarch64-linux-gnu g++-aarch64-linux-gnu
fi

# === 4. Compilazione Frontend & Libreria Statica FFI ARM64 ===
if [ "${ATLAS_SKIP_INSTALL:-0}" != "1" ]; then
  npm --prefix frontend ci --no-audit --no-fund
fi
npm run build:ui:tauri

export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="${CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER:-aarch64-linux-gnu-gcc}"
export CC_aarch64_unknown_linux_gnu="${CC_aarch64_unknown_linux_gnu:-aarch64-linux-gnu-gcc}"
export AR_aarch64_unknown_linux_gnu="${AR_aarch64_unknown_linux_gnu:-aarch64-linux-gnu-ar}"

echo "[ATLAS] Compilazione libatlas_ffi.a (aarch64-unknown-linux-gnu)..."
cargo build --manifest-path src-tauri/crates/atlas-ffi/Cargo.toml --release --target aarch64-unknown-linux-gnu

# === 5. Impacchettamento Archivio `.tar.gz` ===
KIT_DIR="build_vega_tmp/Atlas-VegaOS-Kit-v${VER}"
rm -rf "${KIT_DIR}"
mkdir -p "${KIT_DIR}/lib/aarch64-linux-gnu" "${KIT_DIR}/include" "${KIT_DIR}/ui" dists/vega

cp src-tauri/target/aarch64-unknown-linux-gnu/release/libatlas_ffi.a "${KIT_DIR}/lib/aarch64-linux-gnu/"
cp src-tauri/crates/atlas-ffi/include/atlas_ffi.h "${KIT_DIR}/include/"
cp -R integrations/vega-os/* "${KIT_DIR}/"
sed -i "s/^version = \".*\"/version = \"${VER}\"/" "${KIT_DIR}/manifest.toml"
cp -R frontend/dist/* "${KIT_DIR}/ui/"

tar -czf "dists/vega/Atlas-VegaOS-Kit-v${VER}.tar.gz" -C build_vega_tmp "Atlas-VegaOS-Kit-v${VER}"
echo "[ATLAS] Kit Amazon Vega OS pronto: dists/vega/Atlas-VegaOS-Kit-v${VER}.tar.gz"
