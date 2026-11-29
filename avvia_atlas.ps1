$ErrorActionPreference = "Stop"

try {
    $Host.UI.RawUI.WindowTitle = "ATLAS - HUD Server"
} catch { }

Set-Location -Path $PSScriptRoot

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

# 1. Controllo presenza di Python
$pythonCmd = Get-Command python -ErrorAction SilentlyContinue
if (-not $pythonCmd) {
    Write-Host "[ERRORE] Python non trovato sul PC!"
    Write-Host ""
    Write-Host "Per installare Python segui questi passaggi:"
    Write-Host "  1. Vai su: https://www.python.org/downloads/"
    Write-Host "  2. Scarica e avvia l'installer per Windows."
    Write-Host '  3. IMPORTANTE: spunta la casella "Add python.exe to PATH" in basso!'
    Write-Host '  4. Clicca "Install Now" e al termine riavvia questo file.'
    Write-Host ""
    $apri = Read-Host "Vuoi aprire subito la pagina di download di Python? (S/N)"
    if ($apri -match "^[sS]$") {
        Start-Process "https://www.python.org/downloads/"
    }
    Pause-Exit 1
}

$pyVersion = (& python --version 2>&1)
Write-Host "[OK] $pyVersion trovato."

# 2. Controllo presenza di pip
try {
    & python -m pip --version | Out-Null
} catch {
    Write-Host "[AVVISO] pip non trovato. Provo a ripristinarlo con ensurepip..."
    try {
        & python -m ensurepip --upgrade | Out-Null
        & python -m pip --version | Out-Null
    } catch {
        Write-Host "[ERRORE] Impossibile trovare o installare pip."
        Write-Host "Reinstalla Python da https://www.python.org/downloads/ assicurandoti"
        Write-Host 'che le opzioni "pip" e "Add python.exe to PATH" siano selezionate.'
        Pause-Exit 1
    }
}
Write-Host "[OK] pip disponibile."

# 3. Controllo esistenza e validità della cartella venv
$venvPython = Join-Path $PSScriptRoot "venv\Scripts\python.exe"
$venvValido = $false
if (Test-Path $venvPython) {
    try {
        & $venvPython --version | Out-Null
        if ($LASTEXITCODE -eq 0) { $venvValido = $true }
    } catch { }
}

if (-not $venvValido) {
    Write-Host ""
    Write-Host '[INFO] Ambiente virtuale "venv" assente o non compatibile. Creazione in corso...'
    if (Test-Path (Join-Path $PSScriptRoot "venv")) {
        Remove-Item -Recurse -Force (Join-Path $PSScriptRoot "venv")
    }
    & python -m venv venv
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $venvPython)) {
        Write-Host "[ERRORE] Impossibile creare l'ambiente virtuale venv."
        Pause-Exit 1
    }
    Write-Host '[OK] Ambiente virtuale "venv" creato.'
    Write-Host "[INFO] Installazione delle librerie da requirements.txt..."
    & $venvPython -m pip install --upgrade pip
    & $venvPython -m pip install -r requirements.txt
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[ERRORE] Alcune librerie non sono state installate correttamente."
        Pause-Exit 1
    }
    Write-Host "[OK] Tutte le librerie installate con successo!"
} else {
    Write-Host '[OK] Ambiente virtuale "venv" presente.'
}

# 4. Attivazione logica dell'ambiente virtuale per la sessione corrente
$venvDir = Join-Path $PSScriptRoot "venv"
$venvScripts = Join-Path $venvDir "Scripts"
if ($env:VIRTUAL_ENV -ne $venvDir) {
    $env:VIRTUAL_ENV = $venvDir
    $env:PATH = "$venvScripts;$env:PATH"
    Write-Host "[OK] Ambiente virtuale attivato."
} else {
    Write-Host "[OK] Ambiente virtuale gia attivo: $env:VIRTUAL_ENV"
}

# 5. Controllo file .env
if (-not (Test-Path ".env") -and (Test-Path ".env.example")) {
    Copy-Item ".env.example" ".env"
    Write-Host ""
    Write-Host "[AVVISO] Creato il file .env da .env.example."
    Write-Host "Ricorda di aprire .env e incollare la tua chiave API gratuita di Google Gemini!"
}

# 6. Avvio interfaccia HUD (apre il browser solo quando il server risponde)
Write-Host ""
Write-Host "[AVVIO] Apertura interfaccia HUD..."
$openBrowserCmd = 'for($i=0;$i -lt 40;$i++){try{$r=Invoke-WebRequest -UseBasicParsing http://127.0.0.1:5000/api/settings -TimeoutSec 1;if($r.StatusCode -eq 200){Start-Process "http://localhost:5000";break}}catch{Start-Sleep -Milliseconds 250}}'
Start-Process powershell -WindowStyle Hidden -ArgumentList "-NoProfile", "-Command", $openBrowserCmd

& $venvPython server.py
exit $LASTEXITCODE
