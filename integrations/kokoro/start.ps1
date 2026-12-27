# === 1. Intestazione & Ruolo dello Script ===
# ATLAS — Avvio Opzionale Server TTS Locale Kokoro-FastAPI (Windows)
# Espone http://127.0.0.1:8880 compatibile con /v1/audio/speech (100% gratuito).
# Nota: Kokoro e' opzionale; Whisper STT + Piper TTS funzionano gia' senza server.

# === 2. Parametri Configurabili ===
param(
    # Porta locale TCP su cui esporre Kokoro-FastAPI (solo loopback 127.0.0.1).
    [int]$Port = 8880,
    # Nome container Docker riutilizzabile tra avvii successivi.
    [string]$ContainerName = "atlas-kokoro-tts",
    # Immagine CPU ufficiale e gratuita di Kokoro-FastAPI.
    [string]$Image = "ghcr.io/remsky/kokoro-fastapi-cpu:latest"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

# === 3. Verifica Docker & Avvio Container ===
# Se Docker e' presente, avvia (o riavvia) il container vincolato a 127.0.0.1 per sicurezza.
$dockerCmd = Get-Command docker -ErrorAction SilentlyContinue
if ($null -ne $dockerCmd) {
    Write-Host "[ATLAS Kokoro] Docker rilevato. Avvio su http://127.0.0.1:$Port ..." -ForegroundColor Cyan

    # Controlla se il container esiste gia' per evitare duplicati.
    $existing = docker ps -a --filter "name=^/$ContainerName$" --format "{{.Names}}" 2>$null
    if ($existing -eq $ContainerName) {
        docker start $ContainerName | Out-Null
    } else {
        docker run -d `
            --name $ContainerName `
            -p "127.0.0.1:${Port}:8880" `
            --restart unless-stopped `
            $Image | Out-Null
    }

    Write-Host "[ATLAS Kokoro] Server avviato! Premi 'Verifica Motori' in ATLAS -> Voci." -ForegroundColor Green
    exit 0
}

# === 4. Istruzioni Fallback senza Docker (Python 3.12 + uv) ===
Write-Host "[ATLAS Kokoro] Docker non rilevato su questo PC." -ForegroundColor Yellow
Write-Host "Opzioni gratuite alternative:" -ForegroundColor White
Write-Host "  1) Installa Docker Desktop e riesegui questo script."
Write-Host "  2) Oppure usa uv + Python 3.12 (Kokoro-FastAPI non supporta ancora Python 3.13+):"
Write-Host "     git clone https://github.com/remsky/Kokoro-FastAPI.git"
Write-Host "     cd Kokoro-FastAPI"
Write-Host "     uv run --python 3.12 uvicorn api.src.main:app --host 127.0.0.1 --port $Port"
Write-Host ""
Write-Host "Nota: in alternativa puoi usare subito Piper TTS (gia' integrato in 1 clic in ATLAS)." -ForegroundColor Cyan
exit 1
