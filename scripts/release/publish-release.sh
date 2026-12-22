#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Pubblicazione Finale GitHub Release (`scripts/release/publish-release.sh`)
# Verifica che sulla bozza di release siano effettivamente presenti degli asset
# caricati dai job multipiattaforma e pubblica la release marcandola `latest`.
#
# Uso:
#   ./scripts/release/publish-release.sh <tag>

# === 2. Configurazione Sicura & Controllo Parametri ===
set -euo pipefail

TAG="${1:-${TAG:-}}"
if [ -z "${TAG}" ]; then
  echo "::error::Tag release mancante." >&2
  exit 1
fi

# === 3. Verifica Asset & Pubblicazione ===
ASSET_COUNT="$(gh release view "${TAG}" --json assets --jq '.assets | length')"
echo "[ATLAS] Asset presenti su ${TAG}: ${ASSET_COUNT}"

if [ "${ASSET_COUNT:-0}" -eq 0 ]; then
  echo "::error::Nessun asset caricato sulla bozza release ${TAG}." >&2
  exit 1
fi

gh release edit "${TAG}" --draft=false --latest
echo "[ATLAS] Release ${TAG} pubblicata come latest."
