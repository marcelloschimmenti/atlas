# ============================================================================
# ATLAS HUD - Script Build Pacchetto Portabile Windows (.zip)
# Prepara la cartella `dists\windows\Atlas-v<version>` includendo Node.js,
# sorgenti, dipendenze production-only e launcher `Avvia_ATLAS.bat`.
# Usa `-SkipZip` quando invocato dallo script installer per evitare doppie build.
# ============================================================================

param(
    [string]$Version = "",
    [switch]$SkipZip
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
Set-Location -Path $PSScriptRoot

# === 1. Verifica Prerequisiti & Risoluzione Versione SemVer ===
$nodeCmd = Get-Command node -ErrorAction SilentlyContinue
if (-not $nodeCmd) {
    throw "Node.js non trovato nel PATH."
}
$npmCmd = Get-Command npm.cmd -ErrorAction SilentlyContinue
if (-not $npmCmd) {
    throw "npm non trovato nel PATH."
}

if (-not $Version) {
    $pkgPath = Join-Path $PSScriptRoot "package.json"
    if (Test-Path $pkgPath) {
        $pkg = Get-Content $pkgPath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($pkg.version) { $Version = [string]$pkg.version }
    }
    if (-not $Version) {
        $gradlePath = Join-Path $PSScriptRoot "mobile_android\android\app\build.gradle"
        if (Test-Path $gradlePath) {
            $gradleRaw = Get-Content $gradlePath -Raw -Encoding UTF8
            if ($gradleRaw -match 'versionName\s+"([^"]+)"') {
                $Version = $Matches[1]
            }
        }
    }
    if (-not $Version) { $Version = "1.0.0" }
}

# === 2. Copia Asset, Sorgenti & Installazione Dipendenze Production-Only ===
$appName = "Atlas-v$Version"
$distWin = Join-Path $PSScriptRoot "dists\windows"
$outDir = Join-Path $distWin $appName
if (Test-Path $outDir) { Remove-Item $outDir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

# Copia binario Node.js portabile e file applicazione (solo dipendenze di produzione)
Copy-Item -Path $nodeCmd.Source -Destination (Join-Path $outDir "node.exe") -Force
foreach ($file in @("server.ts", "package.json", "package-lock.json", "metadata.json", ".env.example")) {
    $srcFile = Join-Path $PSScriptRoot $file
    if (Test-Path $srcFile) {
        Copy-Item -Path $srcFile -Destination (Join-Path $outDir $file) -Force
    }
}
foreach ($dir in @("src", "templates", "static")) {
    $srcDir = Join-Path $PSScriptRoot $dir
    if (Test-Path $srcDir) {
        Copy-Item -Path $srcDir -Destination (Join-Path $outDir $dir) -Recurse -Force
    }
}

Push-Location $outDir
try {
    if (Test-Path "package-lock.json") {
        & npm.cmd ci --omit=dev --no-audit --no-fund
    } else {
        & npm.cmd install --omit=dev --no-audit --no-fund
    }
    if ($LASTEXITCODE -ne 0) {
        throw "Errore durante l'installazione delle dipendenze di produzione."
    }
} finally {
    Pop-Location
}
Remove-Item (Join-Path $outDir "package-lock.json") -Force -ErrorAction SilentlyContinue

# === 3. Generazione Launcher Batch & Archiviazione ZIP Finale ===
# Launcher portabile autonomo (non richiede Node.js preinstallato)
$batContent = @'
@echo off
title ATLAS - HUD Server
cd /d "%~dp0"

if not exist ".env" if exist ".env.example" (
    copy ".env.example" ".env" >nul
    echo [AVVISO] Creato .env da .env.example. Inserisci la tua GEMINI_API_KEY in .env!
)

echo [AVVIO] Avvio ATLAS HUD su http://localhost:3000 ...
start /b "" powershell -NoProfile -Command "for($i=0;$i -lt 40;$i++){try{$r=Invoke-WebRequest -UseBasicParsing http://127.0.0.1:3000/api/settings -TimeoutSec 1;if($r.StatusCode -eq 200){Start-Process 'http://localhost:3000';break}}catch{Start-Sleep -Milliseconds 250}}"
set "ATLAS_MANAGED_RESTART=1"
:run_server
"%~dp0node.exe" "%~dp0server.ts"
set "ATLAS_EXIT=%errorlevel%"
if "%ATLAS_EXIT%"=="75" (
    echo.
    echo [RIAVVIO] Riavvio del server ATLAS in corso...
    goto run_server
)
if not "%ATLAS_EXIT%"=="0" pause
exit /b %ATLAS_EXIT%
'@
[System.IO.File]::WriteAllText((Join-Path $outDir "Avvia_ATLAS.bat"), $batContent, [System.Text.Encoding]::ASCII)

Write-Host "WINDOWS_BUILD_OK: $outDir\Avvia_ATLAS.bat"
if (-not $SkipZip) {
    $zipDst = Join-Path $distWin "Atlas-Windows-v$Version-x64.zip"
    if (Test-Path $zipDst) { Remove-Item $zipDst -Force }
    & tar.exe -a -cf $zipDst -C $distWin $appName
    if ($LASTEXITCODE -ne 0) {
        throw "Errore creazione archivio ZIP."
    }
    Write-Host "WINDOWS_ZIP_OK: $zipDst"
}
