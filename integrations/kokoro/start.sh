#!/usr/bin/env bash
# === 1. Intestazione & Ruolo dello Script ===
# ATLAS — Avvio Opzionale Server TTS Locale Kokoro-FastAPI (Linux / macOS)
# Espone http://127.0.0.1:8880 compatibile con /v1/audio/speech (100% gratuito).
# Nota: Kokoro e' opzionale; Whisper STT + Piper TTS funzionano gia' senza server.

set -euo pipefail

# === 2. Parametri Configurabili ===
# Porta locale loopback su cui esporre il servizio Kokoro-FastAPI.
PORT="${KOKORO_PORT:-8880}"
CONTAINER_NAME="${KOKORO_CONTAINER:-atlas-kokoro-tts}"
IMAGE="${KOKORO_IMAGE:-ghcr.io/remsky/kokoro-fastapi-cpu:latest}"

# === 3. Verifica Docker & Avvio Container ===
if command -v docker >/dev/null 2>&1; then
  echo "[ATLAS Kokoro] Docker rilevato. Avvio su http://127.0.0.1:${PORT} ..."

  # Riutilizza il container esistente se gia' creato in precedenza.
  if docker ps -a --format '{{.Names}}' | grep -qx "${CONTAINER_NAME}"; then
    docker start "${CONTAINER_NAME}" >/dev/null
  else
    docker run -d \
      --name "${CONTAINER_NAME}" \
      -p "127.0.0.1:${PORT}:8880" \
      --restart unless-stopped \
      "${IMAGE}" >/dev/null
  fi

  echo "[ATLAS Kokoro] Server avviato! Premi 'Verifica Motori' in ATLAS -> Voci."
  exit 0
fi

# === 4. Istruzioni Fallback senza Docker (Python 3.12 + uv) ===
echo "[ATLAS Kokoro] Docker non rilevato su questo sistema."
echo "Alternative gratuite:"
echo "  1) Installa Docker e riesegui questo script."
echo "  2) Oppure usa uv + Python 3.12:"
echo "     git clone https://github.com/remsky/Kokoro-FastAPI.git"
echo "     cd Kokoro-FastAPI"
echo "     uv run --python 3.12 uvicorn api.src.main:app --host 127.0.0.1 --port ${PORT}"
echo ""
echo "Nota: Piper TTS e Whisper STT funzionano gia' 100% offline senza server."
exit 1
