:: ============================================================================
:: ATLAS HUD - Launcher Principale Windows (Batch)
:: Verifica Node.js/npm, installa le dipendenze se mancanti, prepara `.env`,
:: apre il browser all'avvio del server e gestisce il loop di riavvio (exit 75).
:: ============================================================================
@echo off
title ATLAS - HUD Server
cd /d "%~dp0"

echo ============================================================
echo        ATLAS - Controllo Ambiente di Sistema
echo ============================================================
echo.

:: === 1. Verifica Prerequisiti di Sistema ===
:: 1. Controllo presenza di Node.js (22+ LTS)
node --version >nul 2>&1
if errorlevel 1 goto no_node
for /f "tokens=*" %%i in ('node --version 2^>^&1') do echo [OK] Node.js %%i trovato.

:: 2. Controllo presenza di npm
call npm --version >nul 2>&1
if errorlevel 1 goto no_npm
for /f "tokens=*" %%i in ('call npm --version 2^>^&1') do echo [OK] npm %%i disponibile.

:: 3. Controllo dipendenze node_modules
if exist "node_modules\" (
    echo [OK] Cartella "node_modules" presente.
    goto check_env
)

echo.
echo [INFO] Cartella "node_modules" non trovata. Installazione dipendenze npm...
call npm install --no-audit --no-fund
if errorlevel 1 goto err_npm_install
echo [OK] Tutte le dipendenze installate con successo!

:: === 2. Configurazione Ambiente & Avvio Server HUD ===
:check_env
:: 4. Controllo file .env
if exist ".env" goto start_atlas
if not exist ".env.example" goto start_atlas
copy ".env.example" ".env" >nul
echo.
echo [AVVISO] Creato il file .env da .env.example.
echo Ricorda di aprire .env e incollare la tua chiave API gratuita di Google Gemini!

:start_atlas
echo.
echo [AVVIO] Apertura interfaccia HUD...
start /b "" powershell -NoProfile -Command "for($i=0;$i -lt 40;$i++){try{$r=Invoke-WebRequest -UseBasicParsing http://127.0.0.1:3000/api/settings -TimeoutSec 1;if($r.StatusCode -eq 200){Start-Process 'http://localhost:3000';break}}catch{Start-Sleep -Milliseconds 250}}"
set "ATLAS_MANAGED_RESTART=1"
:run_server
node server.ts
set "ATLAS_EXIT=%errorlevel%"
if "%ATLAS_EXIT%"=="75" (
    echo.
    echo [RIAVVIO] Riavvio del server ATLAS in corso...
    goto run_server
)
exit /b %ATLAS_EXIT%

:: === 3. Gestione Errori & Istruzioni Installazione ===
:no_node
echo [ERRORE] Node.js non trovato sul PC!
echo.
echo Per installare Node.js 22 LTS segui questi passaggi:
echo   1. Vai su: https://nodejs.org/
echo   2. Scarica e avvia l'installer LTS per Windows (.msi).
echo   3. Lascia selezionata l'opzione per aggiungere Node.js al PATH.
echo   4. Al termine dell'installazione riavvia questo file.
echo.
set /p APRI_NODE="Vuoi aprire subito la pagina di download di Node.js? (S/N): "
if /i "%APRI_NODE%"=="S" start "" https://nodejs.org/
pause
exit /b 1

:no_npm
echo [ERRORE] npm non trovato sul PC.
echo Reinstalla Node.js LTS da https://nodejs.org/ assicurandoti che npm sia incluso.
pause
exit /b 1

:err_npm_install
echo [ERRORE] Alcune dipendenze npm non sono state installate correttamente.
pause
exit /b 1
