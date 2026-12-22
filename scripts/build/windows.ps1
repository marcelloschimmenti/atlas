# === 1. Intestazione e Scopo del File ===
# ATLAS — Build Pacchetti Nativi Windows Tauri 2 (`scripts/build/windows.ps1`)
# Compila gli installer Windows per-utente tramite Tauri 2:
#   - NSIS (`dists/windows/Atlas-Windows-v<VER>-Setup.exe`)
#   - WiX  (`dists/windows/Atlas-Windows-v<VER>-Setup.msi`)
# Usato sia dal job `build-windows` di GitHub Actions sia per eventuali build
# locali manuali su Windows.
#
# Esempi:
#   .\scripts\build\windows.ps1 -Version 6.0.0
#   .\scripts\build\windows.ps1 -Version 6.0.0 -SkipInstall

# === 2. Parametri di Ingresso ===
param(
    [string]$Version = "",
    [switch]$SkipInstall,
    [switch]$NoCopy
)

# Interrompe l'esecuzione al primo errore PowerShell.
$ErrorActionPreference = "Stop"

# === 3. Risoluzione Percorsi & Versione ===
$RootDir = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Set-Location $RootDir

if ([string]::IsNullOrWhiteSpace($Version)) {
    $Conf = Get-Content (Join-Path $RootDir "src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json
    $Version = [string]$Conf.version
}
$Version = $Version.TrimStart("v")

Write-Host "[ATLAS] Build Windows Tauri 2 - versione v$Version"

# === 4. Installazione Dipendenze Frontend (opzionale) ===
if (-not $SkipInstall) {
    Write-Host "[ATLAS] Installazione dipendenze frontend (npm ci)..."
    & npm --prefix frontend ci --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

# === 5. Compilazione Installer NSIS e WiX ===
Write-Host "[ATLAS] Avvio tauri build (--bundles nsis,msi)..."
& node frontend/node_modules/@tauri-apps/cli/tauri.js build --bundles nsis,msi
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

if ($NoCopy) {
    Write-Host "[ATLAS] Build completata (-NoCopy attivo)."
    exit 0
}

# === 6. Raccolta Artefatti con Nomenclatura Ufficiale ===
$OutDir = Join-Path $RootDir "dists\windows"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$Exe = Get-ChildItem -Path "src-tauri\target\release\bundle\nsis" -Filter *.exe | Select-Object -First 1
$Msi = Get-ChildItem -Path "src-tauri\target\release\bundle\msi" -Filter *.msi | Select-Object -First 1

if (-not $Exe -or -not $Msi) {
    throw "[ATLAS] Installer Windows (.exe / .msi) non trovati dopo tauri build."
}

Copy-Item $Exe.FullName (Join-Path $OutDir "Atlas-Windows-v$Version-Setup.exe") -Force
Copy-Item $Msi.FullName (Join-Path $OutDir "Atlas-Windows-v$Version-Setup.msi") -Force

Write-Host "[ATLAS] Pacchetti Windows pronti in: $OutDir"
