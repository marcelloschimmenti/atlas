@echo off
title ATLAS - HUD Server
cd /d "%~dp0"

echo ============================================================
echo        ATLAS - Controllo Ambiente di Sistema
echo ============================================================
echo.

:: 1. Controllo presenza di Python
python --version >nul 2>&1
if errorlevel 1 goto no_python
for /f "tokens=*" %%i in ('python --version 2^>^&1') do echo [OK] %%i trovato.

:: 2. Controllo presenza di pip
python -m pip --version >nul 2>&1
if errorlevel 1 goto fix_pip
goto pip_ok

:fix_pip
echo [AVVISO] pip non trovato. Provo a ripristinarlo con ensurepip...
python -m ensurepip --upgrade
python -m pip --version >nul 2>&1
if errorlevel 1 goto no_pip

:pip_ok
echo [OK] pip disponibile.

:: 3. Controllo esistenza e validita della cartella venv
if not exist "venv\Scripts\python.exe" goto create_venv
"venv\Scripts\python.exe" --version >nul 2>&1
if errorlevel 1 (
    echo [AVVISO] Ambiente virtuale "venv" non valido su questo PC. Rimozione e ricreazione...
    rmdir /s /q "venv"
    goto create_venv
)
echo [OK] Ambiente virtuale "venv" presente.
goto check_active_venv

:create_venv
echo.
echo [INFO] Ambiente virtuale "venv" non trovato. Creazione in corso...
python -m venv venv
if errorlevel 1 goto err_venv
echo [OK] Ambiente virtuale "venv" creato.
echo [INFO] Installazione delle librerie da requirements.txt...
call "venv\Scripts\activate.bat"
python -m pip install --upgrade pip
pip install -r requirements.txt
if errorlevel 1 goto err_pip_install
echo [OK] Tutte le librerie installate con successo!
goto check_env

:check_active_venv
:: 4. Attivazione del venv se non e gia attivo
if defined VIRTUAL_ENV goto venv_already_active
echo [INFO] Attivazione dell'ambiente virtuale venv...
call "venv\Scripts\activate.bat"
if errorlevel 1 goto err_activate
echo [OK] Ambiente virtuale attivato.
goto check_env

:venv_already_active
echo [OK] Ambiente virtuale gia attivo: %VIRTUAL_ENV%

:check_env
:: 5. Controllo file .env
if exist ".env" goto start_atlas
if not exist ".env.example" goto start_atlas
copy ".env.example" ".env" >nul
echo.
echo [AVVISO] Creato il file .env da .env.example.
echo Ricorda di aprire .env e incollare la tua chiave API gratuita di Google Gemini!

:start_atlas
echo.
echo [AVVIO] Apertura interfaccia HUD...
start /b "" powershell -NoProfile -Command "for($i=0;$i -lt 40;$i++){try{$r=Invoke-WebRequest -UseBasicParsing http://127.0.0.1:5000/api/settings -TimeoutSec 1;if($r.StatusCode -eq 200){Start-Process 'http://localhost:5000';break}}catch{Start-Sleep -Milliseconds 250}}"
python server.py
exit /b 0

:no_python
echo [ERRORE] Python non trovato sul PC!
echo.
echo Per installare Python segui questi passaggi:
echo   1. Vai su: https://www.python.org/downloads/
echo   2. Scarica e avvia l'installer per Windows.
echo   3. IMPORTANTE: spunta la casella "Add python.exe to PATH" in basso!
echo   4. Clicca "Install Now" e al termine riavvia questo file.
echo.
set /p APRI_PYTHON="Vuoi aprire subito la pagina di download di Python? (S/N): "
if /i "%APRI_PYTHON%"=="S" start "" https://www.python.org/downloads/
pause
exit /b 1

:no_pip
echo [ERRORE] Impossibile trovare o installare pip.
echo Reinstalla Python da https://www.python.org/downloads/ assicurandoti
echo che le opzioni "pip" e "Add python.exe to PATH" siano selezionate.
pause
exit /b 1

:err_venv
echo [ERRORE] Impossibile creare l'ambiente virtuale venv.
pause
exit /b 1

:err_pip_install
echo [ERRORE] Alcune librerie non sono state installate correttamente.
pause
exit /b 1

:err_activate
echo [ERRORE] Impossibile attivare il venv.
pause
exit /b 1
