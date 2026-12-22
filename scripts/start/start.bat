@echo off
:: === 1. Intestazione e Scopo del File ===
:: ATLAS — Avvio Rapido Doppio-Click Windows (`scripts/start/start.bat`)
:: Avvia ATLAS in modalità sviluppo desktop Tauri 2 tramite `dev.mjs`.
:: È possibile passare una modalità come primo argomento (`tauri`, `ui`, `preview`).

:: === 2. Configurazione Ambiente ===
setlocal
set "SCRIPT_DIR=%~dp0"
set "MODE=%~1"
if "%MODE%"=="" set "MODE=tauri"

:: Verifica disponibilità di Node.js prima del lancio.
where node >nul 2>nul
if errorlevel 1 (
    echo [ATLAS] Errore: Node.js 22+ non trovato nel PATH.
    pause
    exit /b 1
)

:: === 3. Avvio Launcher ===
node "%SCRIPT_DIR%dev.mjs" --mode "%MODE%"
if errorlevel 1 (
    echo [ATLAS] Avvio terminato con errori.
    pause
    exit /b 1
)
endlocal
