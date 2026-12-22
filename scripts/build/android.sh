#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Build Android / Fire TV / Android Auto (`scripts/build/android.sh`)
# Gestisce:
#   1) Riuso/installazione pacchetti Android SDK & NDK 27.x (esportati anche in
#      `GITHUB_ENV`/`GITHUB_PATH` quando è in esecuzione su GitHub Actions).
#   2) `tauri android init --ci`, patch Leanback/Android Auto/Quick Tile/Icone e
#      `tauri android build --apk --ci --target aarch64 --target armv7`.
#   3) Allineamento (`zipalign`) e firma persistente (`apksigner`) tramite
#      `ATLAS_KEYSTORE_BASE64` (CI) oppure keystore locale opzionale.
#
# Variabili ambiente principali:
#   ATLAS_KEYSTORE_BASE64, ATLAS_KEYSTORE_PASSWORD, ATLAS_KEY_ALIAS, ATLAS_KEY_PASSWORD
#   ATLAS_SETUP_SDK_ONLY=1   Prepara solo SDK/NDK senza compilare
#   ATLAS_SKIP_INSTALL=1     Salta `npm ci`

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

# === 3. Verifica & Configurazione Android SDK / NDK ===
setup_android_sdk() {
  local sdk_dir="${ANDROID_HOME:-/usr/local/lib/android/sdk}"
  local sdkmanager
  sdkmanager="$(find "${sdk_dir}/cmdline-tools" -name sdkmanager -type f 2>/dev/null | sort -V | tail -n 1 || true)"
  if [ -z "${sdkmanager}" ]; then
    echo "::error::sdkmanager non trovato in ${sdk_dir}/cmdline-tools" >&2
    exit 1
  fi

  local ndk_dir
  ndk_dir="$(find "${sdk_dir}/ndk" -maxdepth 1 -mindepth 1 -type d -name '27.*' 2>/dev/null | sort -V | tail -n 1 || true)"
  local pkgs=()
  if [ -z "${ndk_dir}" ]; then
    pkgs+=("ndk;27.2.12479018")
    ndk_dir="${sdk_dir}/ndk/27.2.12479018"
  fi
  if [ ! -d "${sdk_dir}/platforms/android-35" ]; then
    pkgs+=("platforms;android-35")
  fi
  if [ ! -d "${sdk_dir}/build-tools/35.0.0" ]; then
    pkgs+=("build-tools;35.0.0")
  fi
  if [ "${#pkgs[@]}" -gt 0 ]; then
    yes | "${sdkmanager}" --sdk_root="${sdk_dir}" --licenses >/dev/null || true
    "${sdkmanager}" --sdk_root="${sdk_dir}" "${pkgs[@]}"
  fi

  export ANDROID_HOME="${sdk_dir}"
  export ANDROID_SDK_ROOT="${sdk_dir}"
  export NDK_HOME="${ndk_dir}"
  export ANDROID_NDK_HOME="${ndk_dir}"
  export PATH="$(dirname "${sdkmanager}"):${sdk_dir}/platform-tools:${PATH}"

  # Quando gira in GitHub Actions propaga le variabili agli step successivi.
  if [ -n "${GITHUB_ENV:-}" ]; then
    echo "ANDROID_HOME=${sdk_dir}" >> "${GITHUB_ENV}"
    echo "ANDROID_SDK_ROOT=${sdk_dir}" >> "${GITHUB_ENV}"
    echo "NDK_HOME=${ndk_dir}" >> "${GITHUB_ENV}"
    echo "ANDROID_NDK_HOME=${ndk_dir}" >> "${GITHUB_ENV}"
  fi
  if [ -n "${GITHUB_PATH:-}" ]; then
    echo "$(dirname "${sdkmanager}")" >> "${GITHUB_PATH}"
    echo "${sdk_dir}/platform-tools" >> "${GITHUB_PATH}"
  fi
}

setup_android_sdk
if [ "${ATLAS_SETUP_SDK_ONLY:-0}" = "1" ]; then
  echo "[ATLAS] Setup Android SDK/NDK completato."
  exit 0
fi

# === 4. Build Tauri Android + Patch Fire TV / Android Auto ===
echo "[ATLAS] Build Android / Fire TV / Android Auto — versione v${VER}"
if [ "${ATLAS_SKIP_INSTALL:-0}" != "1" ]; then
  npm --prefix frontend ci --no-audit --no-fund
fi
mkdir -p frontend/dist
node frontend/node_modules/@tauri-apps/cli/tauri.js android init --ci
node src-tauri/android-firetv/patch-android-manifest.mjs
node frontend/node_modules/@tauri-apps/cli/tauri.js android build --apk --ci --target aarch64 --target armv7

UNSIGNED_APK="$(find src-tauri/gen/android/app/build/outputs/apk -type f -name '*release*.apk' | head -n 1 || true)"
if [ -z "${UNSIGNED_APK}" ]; then
  echo "::error::Nessun APK generato da Tauri Android build." >&2
  exit 1
fi

# === 5. Allineamento & Firma Release APK ===
mkdir -p dists/android
OUT_APK="dists/android/Atlas-Android-FireTV-Auto-v${VER}.apk"

if [ -n "${ATLAS_KEYSTORE_BASE64:-}" ]; then
  TMP_KS="atlas-release.jks"
  TMP_ALIGNED="aligned.apk"
  trap 'rm -f "${TMP_KS}" "${TMP_ALIGNED}"' EXIT
  echo "${ATLAS_KEYSTORE_BASE64}" | base64 -d > "${TMP_KS}"
  "${ANDROID_HOME}/build-tools/35.0.0/zipalign" -f -p 4 "${UNSIGNED_APK}" "${TMP_ALIGNED}"
  "${ANDROID_HOME}/build-tools/35.0.0/apksigner" sign \
    --ks "${TMP_KS}" \
    --ks-pass "pass:${ATLAS_KEYSTORE_PASSWORD}" \
    --ks-key-alias "${ATLAS_KEY_ALIAS}" \
    --key-pass "pass:${ATLAS_KEY_PASSWORD}" \
    --out "${OUT_APK}" \
    "${TMP_ALIGNED}"
  rm -f "${TMP_KS}" "${TMP_ALIGNED}"
  trap - EXIT
else
  echo "::error::Secret ATLAS_KEYSTORE_BASE64 non configurato." >&2
  exit 1
fi

echo "[ATLAS] APK firmato pronto: ${OUT_APK}"
