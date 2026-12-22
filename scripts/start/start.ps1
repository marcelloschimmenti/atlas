# === 1. Intestazione e Scopo del File ===
# ATLAS — Wrapper Avvio Sviluppo Windows PowerShell (`scripts/start/start.ps1`)
# Permette di avviare rapidamente ATLAS in sviluppo su Windows delegando
# al launcher unificato Node.js `scripts/start/dev.mjs`.
#
# Esempi:
#   .\scripts\start\start.ps1
#   .\scripts\start\start.ps1 -Mode ui
#   .\scripts\start\start.ps1 -Mode preview

# === 2. Parametri di Ingresso ===
param(
    [ValidateSet("tauri", "ui", "preview", "android")]
    [string]$Mode = "tauri",

    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$ExtraArgs
)

# Interrompe immediatamente lo script in caso di errori imprevisti.
$ErrorActionPreference = "Stop"

# === 3. Controllo Prerequisiti & Avvio Launcher ===
if (-not (Get-Command node -ErrorAction SilentlyContinue)) {
    Write-Error "[ATLAS] Node.js 22+ non trovato nel PATH."
    exit 1
}

$DevScript = Join-Path $PSScriptRoot "dev.mjs"
$NodeArgs = @($DevScript, "--mode", $Mode)
if ($ExtraArgs) {
    $NodeArgs += $ExtraArgs
}

& node @NodeArgs
exit $LASTEXITCODE
