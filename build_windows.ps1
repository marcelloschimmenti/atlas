param(
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
Set-Location -Path $PSScriptRoot

$py = Join-Path $PSScriptRoot "venv\Scripts\python.exe"
if (-not (Test-Path $py)) {
    throw "venv\Scripts\python.exe non trovato."
}

if (-not $Version) {
    $gradlePath = Join-Path $PSScriptRoot "mobile_android\android\app\build.gradle"
    $gradleRaw = Get-Content $gradlePath -Raw -Encoding UTF8
    if ($gradleRaw -match 'versionName\s+"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        $Version = "1.0.0"
    }
}

$appName = "Atlas-v$Version"
$distWin = Join-Path $PSScriptRoot "dists\windows"
$workTmp = Join-Path $PSScriptRoot "build_win_tmp"
New-Item -ItemType Directory -Force -Path $distWin | Out-Null

$pyArgs = @(
    "-m", "PyInstaller",
    "--noconfirm", "--clean", "--windowed", "--onedir",
    "--name", $appName,
    "--icon", (Join-Path $PSScriptRoot "static\atlas.ico"),
    "--add-data", "$(Join-Path $PSScriptRoot 'templates');templates",
    "--add-data", "$(Join-Path $PSScriptRoot 'static');static",
    "--add-data", "$(Join-Path $PSScriptRoot '.env.example');.",
    "--collect-all", "edge_tts",
    "--collect-all", "webview",
    "--distpath", $distWin,
    "--workpath", $workTmp,
    "--specpath", $workTmp,
    (Join-Path $PSScriptRoot "desktop_app.py")
)

& $py @pyArgs
if ($LASTEXITCODE -ne 0) {
    throw "Errore durante la compilazione PyInstaller."
}

if (Test-Path $workTmp) {
    Remove-Item $workTmp -Recurse -Force -ErrorAction SilentlyContinue
}

$outDir = Join-Path $distWin $appName
$zipDst = Join-Path $distWin "Atlas-Windows-v$Version-x64.zip"
if (Test-Path $zipDst) { Remove-Item $zipDst -Force }
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($outDir, $zipDst, [System.IO.Compression.CompressionLevel]::Optimal, $true)

Write-Host "WINDOWS_BUILD_OK: $outDir\$appName.exe"
Write-Host "WINDOWS_ZIP_OK: $zipDst"
