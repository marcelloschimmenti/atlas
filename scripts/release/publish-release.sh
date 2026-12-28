#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Pubblicazione Finale GitHub Release (`scripts/release/publish-release.sh`)
# Verifica che sulla bozza di release siano presenti degli asset caricati dai job
# multipiattaforma core e pubblica la release marcandola `latest` anche qualora
# il solo job `build-apple` sia rimasto bloccato in coda sui runner GitHub macOS.
#
# Variabili ambiente opzionali:
#   APPLE_RESULT  Esito del job `build-apple` (`success`, `cancelled`, `failure`, `skipped`)
#
# Uso:
#   ./scripts/release/publish-release.sh <tag>

# === 2. Configurazione Sicura & Controllo Parametri ===
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TAG="${1:-${TAG:-}}"
APPLE_RESULT="${APPLE_RESULT:-unknown}"

if [ -z "${TAG}" ]; then
  echo "::error::Tag release mancante." >&2
  exit 1
fi

# === 3. Verifica Asset Presenti & Controllo Piattaforme Apple ===
RELEASE_JSON="$(gh release view "${TAG}" --json assets)"
ASSET_COUNT="$(printf '%s' "${RELEASE_JSON}" | jq '.assets | length')"
HAS_MACOS="$(printf '%s' "${RELEASE_JSON}" | jq '[.assets[].name | endswith(".dmg")] | any')"
HAS_IOS="$(printf '%s' "${RELEASE_JSON}" | jq '[.assets[].name | endswith(".ipa")] | any')"

echo "[ATLAS] Asset presenti su ${TAG}: ${ASSET_COUNT} (macOS .dmg=${HAS_MACOS}, iOS .ipa=${HAS_IOS}, build-apple=${APPLE_RESULT})"

if [ "${ASSET_COUNT:-0}" -eq 0 ]; then
  echo "::error::Nessun asset caricato sulla bozza release ${TAG}." >&2
  exit 1
fi

# === 4. Nota Idempotente Stato Apple (se mancano .dmg / .ipa) ===
if [ "${HAS_MACOS}" = "true" ] && [ "${HAS_IOS}" = "true" ]; then
  bash "${SCRIPT_DIR}/update-apple-note.sh" "${TAG}" clear
  APPLE_SUMMARY="Completi (macOS .dmg + iOS .ipa allegati)"
elif [ "${APPLE_RESULT}" = "failure" ]; then
  bash "${SCRIPT_DIR}/update-apple-note.sh" "${TAG}" failed
  APPLE_SUMMARY="Mancanti (errore build Apple: verificare log del job build-apple)"
  echo "::warning::Release ${TAG} pubblicata senza asset Apple per errore di build (verificare log build-apple)."
else
  bash "${SCRIPT_DIR}/update-apple-note.sh" "${TAG}" pending
  APPLE_SUMMARY="In attesa di runner GitHub macOS (backfill automatico via release-apple.yml)"
  echo "::warning::Release ${TAG} pubblicata senza asset Apple (build-apple=${APPLE_RESULT}); backfill automatico programmato."
fi

# === 5. Pubblicazione Release & Riepilogo Workflow ===
gh release edit "${TAG}" --draft=false --latest
echo "[ATLAS] Release ${TAG} pubblicata come latest."

if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  {
    echo "### Release \`${TAG}\` pubblicata"
    echo "- **Asset caricati:** \`${ASSET_COUNT}\`"
    echo "- **Stato macOS/iOS:** ${APPLE_SUMMARY}"
  } >> "${GITHUB_STEP_SUMMARY}"
fi
