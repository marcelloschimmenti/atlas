#!/usr/bin/env bash
# === 1. Intestazione e Scopo del File ===
# ATLAS — Preparazione Bozza GitHub Release (`scripts/release/prepare-release.sh`)
# Libera gli Actions Artifacts non scaduti per evitare il limite gratuito da
# 500 MB e crea (se non esiste ancora) la bozza della GitHub Release per il tag
# corrente, esportando `tag=vX.Y.Z` in `$GITHUB_OUTPUT`.
#
# Variabili richieste:
#   GH_TOKEN, GH_REPO, TAG (opzionale; fallback `GITHUB_REF_NAME`)
# Opzionali:
#   TARGET_SHA (per `workflow_dispatch`)

# === 2. Configurazione Sicura ===
set -euo pipefail

TAG="${TAG:-${GITHUB_REF_NAME:-}}"
if [ -z "${TAG}" ]; then
  echo "::error::Variabile TAG o GITHUB_REF_NAME non valorizzata." >&2
  exit 1
fi

# === 3. Pulizia Artefatti Scaduti / Residui ===
if [ -n "${GH_REPO:-}" ]; then
  for artifact_id in $(gh api --paginate "repos/${GH_REPO}/actions/artifacts" --jq '.artifacts[] | select(.expired == false) | .id' 2>/dev/null || true); do
    gh api -X DELETE "repos/${GH_REPO}/actions/artifacts/${artifact_id}" >/dev/null 2>&1 || true
  done
fi

# === 4. Esportazione Output & Creazione Bozza Release ===
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  echo "tag=${TAG}" >> "${GITHUB_OUTPUT}"
fi

if ! gh release view "${TAG}" >/dev/null 2>&1; then
  if [ -n "${TARGET_SHA:-}" ]; then
    gh release create "${TAG}" --draft --target "${TARGET_SHA}" --title "${TAG}" --generate-notes
  else
    gh release create "${TAG}" --draft --title "${TAG}" --generate-notes
  fi
fi

echo "[ATLAS] Bozza release pronta per il tag ${TAG}."
