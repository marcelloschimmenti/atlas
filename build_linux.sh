#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
ROOT_DIR="$(pwd)"
mkdir -p "$ROOT_DIR/dists/linux"

if [ ! -d "venv_linux" ]; then
  python3 -m venv venv_linux
fi

source venv_linux/bin/activate
pip install --upgrade pip
pip install -r requirements.txt -r requirements-build.txt

pyinstaller --noconfirm --clean --windowed --onedir \
  --name Atlas \
  --add-data "$ROOT_DIR/templates:templates" \
  --add-data "$ROOT_DIR/static:static" \
  --add-data "$ROOT_DIR/.env.example:." \
  --collect-all piper \
  --collect-all edge_tts \
  --collect-all webview \
  --distpath "$ROOT_DIR/dists/linux" \
  --workpath "$ROOT_DIR/build_linux_tmp" \
  --specpath "$ROOT_DIR/build_linux_tmp" \
  "$ROOT_DIR/desktop_app.py"

rm -rf build_linux_tmp
tar -czf "dists/linux/Atlas-Linux-x64.tar.gz" -C "dists/linux" "Atlas"
echo "[OK] Build Linux completata: dists/linux/Atlas e dists/linux/Atlas-Linux-x64.tar.gz"
