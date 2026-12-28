#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Aggiornamento Nota Stato Build Apple (`scripts/release/update-apple-note.sh`)
# Inserisce, aggiorna o rimuove in modo idempotente un blocco di avviso delimitato
# dai marker HTML `<!-- ATLAS_APPLE_STATUS_START -->` / `<!-- ATLAS_APPLE_STATUS_END -->`
# nel testo di una GitHub Release, preservando intatte tutte le altre note di rilascio.
#
# Utilizzato da:
#   - `scripts/release/publish-release.sh` quando `.dmg`/`.ipa` non sono ancora pronti;
#   - `.github/workflows/release-apple.yml` quando il backfill allega gli asset mancanti.
#
# Uso:
#   ./scripts/release/update-apple-note.sh <tag> <clear|pending|failed>

# === 2. Configurazione Sicura & Validazione Argomenti ===
set -euo pipefail

TAG="${1:-}"
MODE="${2:-clear}"

if [ -z "${TAG}" ]; then
  echo "::error::Tag release mancante." >&2
  exit 1
fi

case "${MODE}" in
  clear|pending|failed) ;;
  *)
    echo "::error::Modalità non valida '${MODE}' (atteso: clear|pending|failed)." >&2
    exit 1
    ;;
esac

# === 3. Aggiornamento Idempotente del Body della Release ===
CURRENT_BODY="$(gh release view "${TAG}" --json body --jq '.body // ""')"

TMP_BODY="$(mktemp)"
trap 'rm -f "${TMP_BODY}"' EXIT

CURRENT_BODY="${CURRENT_BODY}" MODE="${MODE}" node <<'EOF' > "${TMP_BODY}"
const START = "<!-- ATLAS_APPLE_STATUS_START -->";
const END = "<!-- ATLAS_APPLE_STATUS_END -->";

const raw = process.env.CURRENT_BODY || "";
const mode = process.env.MODE || "clear";

// Rimuove eventuale blocco precedente (anche in caso di riesecuzioni multiple).
const blockRe = new RegExp(`\\n*${START}[\\s\\S]*?${END}\\n*`, "g");
const cleaned = raw.replace(blockRe, "\n\n").trim();

let notice = "";
if (mode === "pending") {
  notice = [
    START,
    "> **Nota macOS / iOS:** i runner GitHub `macos-latest` (arm64) erano saturi durante la pubblicazione di questa release.",
    "> Gli asset per Windows, Linux, Android/Fire TV/Auto e Amazon Vega OS sono già disponibili qui sotto.",
    "> I file `macOS .dmg` e `iOS .ipa` verranno compilati e allegati automaticamente dal workflow `Backfill Apple Release` appena un runner macOS sarà disponibile.",
    END,
  ].join("\n");
} else if (mode === "failed") {
  notice = [
    START,
    "> **Nota macOS / iOS:** la build Apple ha riscontrato un errore durante questa release e richiede verifica dei log.",
    "> Gli asset per Windows, Linux, Android/Fire TV/Auto e Amazon Vega OS sono comunque regolarmente pubblicati.",
    "> Dopo il fix sarà possibile riallineare `.dmg` e `.ipa` tramite il workflow `Backfill Apple Release`.",
    END,
  ].join("\n");
}

if (notice) {
  process.stdout.write(cleaned ? `${cleaned}\n\n${notice}\n` : `${notice}\n`);
} else {
  process.stdout.write(cleaned ? `${cleaned}\n` : "");
}
EOF

gh release edit "${TAG}" --notes-file "${TMP_BODY}"
echo "[ATLAS] Nota stato Apple aggiornata su ${TAG} (mode=${MODE})."
