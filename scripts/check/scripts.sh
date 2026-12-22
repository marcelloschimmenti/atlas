#!/usr/bin/env bash
# ==============================================================================
# ATLAS CI - Verifica Sintassi e Line Ending degli Script Multipiattaforma
# Controlla tutti gli script `.sh` (bash -n + LF), `.mjs` (node --check + LF)
# e i patcher mobile Android/iOS, prevenendo regressioni silenziose in CI.
# ==============================================================================

set -euo pipefail

# === 1. Posizionamento nella radice del repository ===
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO_ROOT"

ERRORS=0

# === 2. Controllo script Shell (.sh): sintassi bash -n e line ending LF ===
echo "[ATLAS] === Verifica sintassi e LF per script .sh ==="
while IFS= read -r -d '' file; do
  if ! bash -n "$file"; then
    echo "[ATLAS][ERR] Sintassi Bash non valida: $file" >&2
    ERRORS=$((ERRORS + 1))
  fi
  if LC_ALL=C grep -q $'\r' "$file"; then
    echo "[ATLAS][ERR] Rilevato CRLF in script .sh (atteso LF): $file" >&2
    ERRORS=$((ERRORS + 1))
  fi
done < <(find scripts -type f -name "*.sh" -print0 | sort -z)

# === 3. Controllo script Node (.mjs): sintassi node --check e line ending LF ===
echo "[ATLAS] === Verifica sintassi e LF per script .mjs ==="
while IFS= read -r -d '' file; do
  if ! node --check "$file"; then
    echo "[ATLAS][ERR] Sintassi Node ESM non valida: $file" >&2
    ERRORS=$((ERRORS + 1))
  fi
  if LC_ALL=C grep -q $'\r' "$file"; then
    echo "[ATLAS][ERR] Rilevato CRLF in script .mjs (atteso LF): $file" >&2
    ERRORS=$((ERRORS + 1))
  fi
done < <(find scripts src-tauri/android-firetv src-tauri/ios-assistant -maxdepth 2 -type f -name "*.mjs" -print0 2>/dev/null | sort -z)

# === 4. Esito finale ===
if [[ "$ERRORS" -gt 0 ]]; then
  echo "[ATLAS][ERR] Verifica script fallita ($ERRORS errori)." >&2
  exit 1
fi

echo "[ATLAS] Tutti gli script .sh e .mjs verificati con successo."
