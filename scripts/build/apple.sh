#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Build Apple Tauri 2: macOS `.dmg` & iOS `.ipa` (`scripts/build/apple.sh`)
# Esegue in sequenza su un singolo runner macOS:
#   1) Compilazione immagine disco macOS (`dists/macos/Atlas-macOS-v<VER>-arm64.dmg`)
#   2) Inizializzazione Tauri iOS, patch bridge SLM, precompilazione staticlib
#      Rust `aarch64-apple-ios`, neutralizzazione phase `xcode-script`,
#      archivio Xcode senza firma e impacchettamento `.ipa` per sideloading
#      gratuito (`dists/ios/Atlas-iOS-unsigned-v<VER>.ipa`).
#
# Uso:
#   ./scripts/build/apple.sh [version] [--only-macos | --only-ios]

# === 2. Configurazione Sicura & Parsing Argomenti ===
set -euo pipefail

if [ "$(uname -s)" != "Darwin" ]; then
  echo "[ATLAS] Errore: questo script richiede macOS con Xcode installato." >&2
  exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "${ROOT_DIR}"

VER=""
BUILD_MACOS=1
BUILD_IOS=1

for arg in "$@"; do
  case "$arg" in
    --only-macos) BUILD_IOS=0 ;;
    --only-ios) BUILD_MACOS=0 ;;
    --help|-h)
      echo "Uso: $0 [version] [--only-macos | --only-ios]"
      exit 0
      ;;
    *)
      VER="$arg"
      ;;
  esac
done

if [ -z "${VER}" ]; then
  VER="$(node -e "console.log(JSON.parse(require('fs').readFileSync('src-tauri/tauri.conf.json','utf8')).version)")"
fi
VER="${VER#v}"

echo "[ATLAS] Build Apple Tauri 2 — versione v${VER} (macOS=${BUILD_MACOS}, iOS=${BUILD_IOS})"

# === 3. Dipendenze Frontend ===
if [ "${ATLAS_SKIP_INSTALL:-0}" != "1" ]; then
  npm --prefix frontend ci --no-audit --no-fund
fi

# === 4. Compilazione macOS `.dmg` ===
if [ "${BUILD_MACOS}" = "1" ]; then
  echo "[ATLAS] Compilazione immagine disco macOS (.dmg)..."
  node frontend/node_modules/@tauri-apps/cli/tauri.js build --bundles dmg
  mkdir -p dists/macos
  cp src-tauri/target/release/bundle/dmg/*.dmg "dists/macos/Atlas-macOS-v${VER}-arm64.dmg"
  echo "[ATLAS] Artefatto macOS pronto: dists/macos/Atlas-macOS-v${VER}-arm64.dmg"
fi

# === 5. Compilazione iOS `.ipa` Non Firmato (sideloading gratuito) ===
if [ "${BUILD_IOS}" = "1" ]; then
  export CI="${CI:-true}"
  export APPLE_DEVELOPMENT_TEAM="${APPLE_DEVELOPMENT_TEAM:-0000000000}"

  echo "[ATLAS] Inizializzazione progetto Tauri iOS e patch bridge SLM..."
  node frontend/node_modules/@tauri-apps/cli/tauri.js ios init --ci
  node src-tauri/ios-assistant/patch-ios-project.mjs

  XCODE_PROJ="$(find src-tauri/gen/apple -maxdepth 2 -name '*.xcodeproj' -type d | head -n 1)"
  if [ -z "${XCODE_PROJ}" ]; then
    echo "::error::Progetto Xcode Tauri iOS non generato in src-tauri/gen/apple." >&2
    exit 1
  fi

  # Precompila direttamente la staticlib Rust per evitare `tauri ios xcode-script`,
  # che richiederebbe un profilo di firma attivo e `cli-options-server.json`.
  export IPHONEOS_DEPLOYMENT_TARGET=14.0
  export SDKROOT="$(xcrun --sdk iphoneos --show-sdk-path)"
  echo "[ATLAS] Compilazione staticlib Rust aarch64-apple-ios (--release)..."
  cargo build --manifest-path src-tauri/Cargo.toml --target aarch64-apple-ios --release --lib
  mkdir -p src-tauri/gen/apple/Externals/arm64/release
  cp src-tauri/target/aarch64-apple-ios/release/libatlas_tauri_lib.a \
    src-tauri/gen/apple/Externals/arm64/release/libapp.a

  # Neutralizza la build phase `xcode-script` nel `project.pbxproj` mantenendo
  # intatte tutte le altre phase e rimuovendo eventuali riferimenti `x86_64`.
  PBXPROJ="${XCODE_PROJ}/project.pbxproj"
  PBXPROJ="${PBXPROJ}" node <<'EOF'
const fs = require("fs");
const p = process.env.PBXPROJ;
if (!p) throw new Error("Variabile PBXPROJ non impostata");
let s = fs.readFileSync(p, "utf8");
let replaced = 0;
s = s.replace(/(shellScript\s*=\s*")((?:\\.|[^"\\])*)(";)/g, (full, pre, body, post) => {
  if (body.includes("xcode-script")) {
    replaced++;
    console.log("Build phase neutralizzata:", body.slice(0, 160));
    return `${pre}echo Rust staticlib precompilata per iOS arm64;\\n${post}`;
  }
  return full;
});
if (replaced === 0) {
  const allScripts = [...s.matchAll(/shellScript\s*=\s*"(?:\\.|[^"\\])*";/g)].map((m) => m[0]);
  console.error("shellScript trovati in project.pbxproj:", allScripts);
  throw new Error("Build phase xcode-script non trovata in project.pbxproj");
}
s = s.replace(/[ \t]*"[^"]*x86_64[^"]*libapp\.a",?\r?\n/g, "");
fs.writeFileSync(p, s);
EOF

  SCHEME="$(xcodebuild -list -project "${XCODE_PROJ}" | awk '/Schemes:/{f=1;next} f && NF{gsub(/^[ \t]+|[ \t]+$/,""); print; exit}')"
  SCHEME="${SCHEME:-ATLAS_iOS}"
  echo "[ATLAS] Archivio Xcode Tauri iOS: progetto=${XCODE_PROJ} scheme=${SCHEME}"

  rm -rf build_ipa
  mkdir -p build_ipa
  xcodebuild archive \
    -project "${XCODE_PROJ}" \
    -scheme "${SCHEME}" \
    -configuration release \
    -sdk iphoneos \
    -destination 'generic/platform=iOS' \
    -archivePath build_ipa/Atlas.xcarchive \
    CODE_SIGNING_ALLOWED=NO \
    CODE_SIGNING_REQUIRED=NO \
    CODE_SIGN_IDENTITY="" \
    DEVELOPMENT_TEAM="" \
    PROVISIONING_PROFILE_SPECIFIER=""

  APP_BUNDLE="$(find build_ipa/Atlas.xcarchive/Products/Applications -maxdepth 1 -name '*.app' -type d | head -n 1)"
  if [ -z "${APP_BUNDLE}" ]; then
    echo "::error::Nessun bundle .app trovato in build_ipa/Atlas.xcarchive/Products/Applications." >&2
    exit 1
  fi

  mkdir -p dists/ios build_ipa/Payload
  cp -R "${APP_BUNDLE}" build_ipa/Payload/
  (cd build_ipa && zip -r "../dists/ios/Atlas-iOS-unsigned-v${VER}.ipa" Payload)
  echo "[ATLAS] Artefatto iOS pronto: dists/ios/Atlas-iOS-unsigned-v${VER}.ipa"
fi
