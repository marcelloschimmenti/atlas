# ============================================================================
# ATLAS HUD - Launcher Principale Windows (PowerShell)
# Verifica Node.js/npm, installa le dipendenze se mancanti, inizializza `.env`,
# apre il browser quando `/api/settings` risponde e gestisce exit code 75.
# ============================================================================

$ErrorActionPreference = "Stop"

try {
    $Host.UI.RawUI.WindowTitle = "ATLAS - HUD Server"
} catch { }

Set-Location -Path $PSScriptRoot

# === 1. Configurazione Terminale & Helper Uscita ===
function Pause-Exit {
    param([int]$Code = 1)
    Write-Host ""
    Read-Host "Premi INVIO per chiudere" | Out-Null
    exit $Code
}

Write-Host "============================================================"
Write-Host "       ATLAS - Controllo Ambiente di Sistema (PS)"
Write-Host "============================================================"
Write-Host ""

# === 2. Verifica Prerequisiti (Node.js, npm, node_modules, .env) ===
# 1. Controllo presenza di Node.js
$nodeCmd = Get-Command node -ErrorAction SilentlyContinue
if (-not $nodeCmd) {
    Write-Host "[ERRORE] Node.js non trovato sul PC!"
    Write-Host ""
    Write-Host "Per installare Node.js 22 LTS segui questi passaggi:"
    Write-Host "  1. Vai su: https://nodejs.org/"
    Write-Host "  2. Scarica e avvia l'installer LTS per Windows (.msi)."
    Write-Host "  3. Lascia selezionata l'opzione per aggiungere Node.js al PATH."
    Write-Host "  4. Al termine dell'installazione riavvia questo script."
    Write-Host ""
    $apri = Read-Host "Vuoi aprire subito la pagina di download di Node.js? (S/N)"
    if ($apri -match "^[sS]$") {
        Start-Process "https://nodejs.org/"
    }
    Pause-Exit 1
}

$nodeVersion = (& node --version 2>&1)
Write-Host "[OK] Node.js $nodeVersion trovato."

# 2. Controllo presenza di npm
$npmCmd = Get-Command npm.cmd -ErrorAction SilentlyContinue
if (-not $npmCmd) {
    Write-Host "[ERRORE] npm non trovato sul PC."
    Write-Host "Reinstalla Node.js LTS da https://nodejs.org/ assicurandoti che npm sia incluso."
    Pause-Exit 1
}

$npmVersion = (& npm.cmd --version 2>&1)
Write-Host "[OK] npm $npmVersion disponibile."

# 3. Controllo dipendenze node_modules
if (-not (Test-Path (Join-Path $PSScriptRoot "node_modules"))) {
    Write-Host ""
    Write-Host '[INFO] Cartella "node_modules" non trovata. Installazione dipendenze npm...'
    & npm.cmd install --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[ERRORE] Alcune dipendenze npm non sono state installate correttamente."
        Pause-Exit 1
    }
    Write-Host "[OK] Tutte le dipendenze installate con successo!"
} else {
    Write-Host '[OK] Cartella "node_modules" presente.'
}

# 4. Controllo file .env
if (-not (Test-Path ".env") -and (Test-Path ".env.example")) {
    Copy-Item ".env.example" ".env"
    Write-Host ""
    Write-Host "[AVVISO] Creato il file .env da .env.example."
    Write-Host "Ricorda di aprire .env e incollare la tua chiave API gratuita di Google Gemini!"
}

# === 3. Avvio Server HUD & Loop Gestione Riavvio (Exit Code 75) ===
# 5. Avvio interfaccia HUD (apre il browser solo quando il server risponde)
Write-Host ""
Write-Host "[AVVIO] Apertura interfaccia HUD..."
$openBrowserCmd = 'for($i=0;$i -lt 40;$i++){try{$r=Invoke-WebRequest -UseBasicParsing http://127.0.0.1:3000/api/settings -TimeoutSec 1;if($r.StatusCode -eq 200){Start-Process "http://localhost:3000";break}}catch{Start-Sleep -Milliseconds 250}}'
Start-Process powershell -WindowStyle Hidden -ArgumentList "-NoProfile", "-Command", $openBrowserCmd

$env:ATLAS_MANAGED_RESTART = "1"
do {
    & node server.ts
    $exitCode = $LASTEXITCODE
    if ($exitCode -eq 75) {
        Write-Host ""
        Write-Host "[RIAVVIO] Riavvio del server ATLAS in corso..."
    }
} while ($exitCode -eq 75)
exit $exitCode
