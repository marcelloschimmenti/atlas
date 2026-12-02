# ============================================================================
# ATLAS HUD - Script Build Installer Windows (.exe + .msi)
# Compila l'installer Inno Setup (`.exe`) e il pacchetto WiX Toolset (`.msi`)
# a partire dalla cartella portabile preparata da `build_windows.ps1`.
# Usa `-SkipPrepare` in CI quando la cartella portabile e gia pronta.
# ============================================================================

param(
    [string]$Version = "",
    [switch]$SkipPrepare
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
Set-Location -Path $PSScriptRoot

# === 1. Risoluzione Versione & Preparazione Sorgenti Windows ===
if (-not $Version) {
    $pkgPath = Join-Path $PSScriptRoot "package.json"
    if (Test-Path $pkgPath) {
        $pkg = Get-Content $pkgPath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($pkg.version) { $Version = [string]$pkg.version }
    }
    if (-not $Version) { $Version = "1.0.0" }
}

if (-not $SkipPrepare) {
    # Prepara cartella portabile senza creare lo ZIP
    & (Join-Path $PSScriptRoot "build_windows.ps1") -Version $Version -SkipZip
    if ($LASTEXITCODE -ne 0) {
        throw "Errore nella preparazione dei file Windows."
    }
}

$distWin = Join-Path $PSScriptRoot "dists\windows"
$outDir = Join-Path $distWin "Atlas-v$Version"
if (-not (Test-Path $outDir)) {
    throw "Cartella sorgente non trovata: $outDir"
}

# === 2. Compilazione Installer EXE (Inno Setup 6) ===
$iscc = $null
$isccCmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
if ($isccCmd) {
    $iscc = $isccCmd.Source
} else {
    $candidates = @(
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe",
        (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe")
    )
    foreach ($c in $candidates) {
        if ($c -and (Test-Path $c)) {
            $iscc = $c
            break
        }
    }
}

if (-not $iscc) {
    throw "Inno Setup 6 (ISCC.exe) non trovato. Installalo con: winget install -e --id JRSoftware.InnoSetup"
}

$issPath = Join-Path $PSScriptRoot "installer_windows.iss"
& $iscc "/DAppVersion=$Version" "/DSourceDir=$outDir" "/O$distWin" $issPath
if ($LASTEXITCODE -ne 0) {
    throw "Errore durante la compilazione dell'installer Inno Setup."
}

$setupExe = Join-Path $distWin "Atlas-Windows-v$Version-Setup.exe"
if (-not (Test-Path $setupExe)) {
    throw "Installer EXE atteso non trovato: $setupExe"
}

Write-Host "WINDOWS_INSTALLER_EXE_OK: $setupExe"

# === 3. Compilazione Pacchetto MSI (WiX Toolset) ===
# Compilazione installer MSI con WiX Toolset
$wix = $null
$wixCmd = Get-Command wix.exe -ErrorAction SilentlyContinue
if ($wixCmd) {
    $wix = $wixCmd.Source
} else {
    $wixLocal = Join-Path $env:USERPROFILE ".dotnet\tools\wix.exe"
    if (Test-Path $wixLocal) { $wix = $wixLocal }
}

if (-not $wix) {
    throw "WiX Toolset (wix.exe) non trovato. Installalo con: dotnet tool install --global wix --version 5.0.2"
}

$msiVersion = ($Version -split '-')[0]
$iconPath = Join-Path $PSScriptRoot "static\atlas.ico"
$wxsPath = Join-Path $PSScriptRoot "installer_windows.wxs"
$msiDst = Join-Path $distWin "Atlas-Windows-v$Version-Setup.msi"
if (Test-Path $msiDst) { Remove-Item $msiDst -Force }

& $wix build $wxsPath -arch x64 -d "AppVersion=$msiVersion" -d "SourceDir=$outDir" -d "IconPath=$iconPath" -o $msiDst
if ($LASTEXITCODE -ne 0) {
    throw "Errore durante la compilazione dell'installer MSI con WiX."
}

if (-not (Test-Path $msiDst)) {
    throw "Installer MSI atteso non trovato: $msiDst"
}

Write-Host "WINDOWS_INSTALLER_MSI_OK: $msiDst"
