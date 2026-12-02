param(
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
Set-Location -Path $PSScriptRoot

if (-not $Version) {
    $pkgPath = Join-Path $PSScriptRoot "package.json"
    if (Test-Path $pkgPath) {
        $pkg = Get-Content $pkgPath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($pkg.version) { $Version = [string]$pkg.version }
    }
    if (-not $Version) { $Version = "1.0.0" }
}

# Prepara cartella portabile senza creare lo ZIP
& (Join-Path $PSScriptRoot "build_windows.ps1") -Version $Version -SkipZip
if ($LASTEXITCODE -ne 0) {
    throw "Errore nella preparazione dei file Windows."
}

$distWin = Join-Path $PSScriptRoot "dists\windows"
$outDir = Join-Path $distWin "Atlas-v$Version"
if (-not (Test-Path $outDir)) {
    throw "Cartella sorgente non trovata: $outDir"
}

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
    throw "Installer atteso non trovato: $setupExe"
}

Write-Host "WINDOWS_INSTALLER_OK: $setupExe"
