#!/usr/bin/env bash

echo "============================================================"
echo "       ATLAS - Controllo Ambiente di Sistema (Linux)"
echo "============================================================"
echo

cd "$(dirname "${BASH_SOURCE[0]}")" || exit 1

pause_exit() {
  local code="${1:-1}"
  echo
  read -r -p "Premi INVIO per chiudere..." _
  exit "$code"
}

# 1. Controllo presenza di Python 3
PYTHON_CMD=""
if command -v python3 >/dev/null 2>&1; then
  PYTHON_CMD="python3"
elif command -v python >/dev/null 2>&1; then
  PYTHON_CMD="python"
fi

if [ -z "$PYTHON_CMD" ]; then
  echo "[ERRORE] Python 3 non trovato sul sistema!"
  echo
  echo "Per installare Python 3 su Linux esegui il comando adatto alla tua distribuzione:"
  echo "  - Ubuntu / Debian / Mint: sudo apt update && sudo apt install -y python3 python3-pip python3-venv"
  echo "  - Fedora:                 sudo dnf install -y python3 python3-pip"
  echo "  - Arch / Manjaro:         sudo pacman -S --needed python python-pip"
  pause_exit 1
fi

echo "[OK] $($PYTHON_CMD --version 2>&1) trovato ($PYTHON_CMD)."

# 2. Controllo presenza di pip
if ! "$PYTHON_CMD" -m pip --version >/dev/null 2>&1; then
  echo "[AVVISO] pip non trovato. Provo a ripristinarlo con ensurepip..."
  "$PYTHON_CMD" -m ensurepip --upgrade >/dev/null 2>&1 || true
  if ! "$PYTHON_CMD" -m pip --version >/dev/null 2>&1; then
    echo "[ERRORE] Impossibile trovare o installare pip."
    echo "Su Ubuntu/Debian installalo con: sudo apt install -y python3-pip python3-venv"
    pause_exit 1
  fi
fi
echo "[OK] pip disponibile."

# 3. Controllo esistenza della cartella venv_linux per Linux (separata da venv Windows)
VENV_DIR="venv_linux"
if [ ! -x "$VENV_DIR/bin/python" ] || ! "$VENV_DIR/bin/python" --version >/dev/null 2>&1; then
  echo
  echo "[INFO] Ambiente virtuale Linux \"$VENV_DIR\" non trovato o non valido. Creazione in corso..."
  rm -rf "$VENV_DIR"
  if ! "$PYTHON_CMD" -m venv "$VENV_DIR"; then
    echo "[ERRORE] Impossibile creare l'ambiente virtuale $VENV_DIR."
    echo "Su Ubuntu/Debian assicurati di aver installato: sudo apt install -y python3-venv"
    pause_exit 1
  fi
  echo "[OK] Ambiente virtuale \"$VENV_DIR\" creato."
  echo "[INFO] Installazione delle librerie da requirements.txt..."
  # shellcheck disable=SC1091
  source "$VENV_DIR/bin/activate"
  python -m pip install --upgrade pip
  if ! pip install -r requirements.txt; then
    echo "[ERRORE] Alcune librerie non sono state installate correttamente."
    pause_exit 1
  fi
  echo "[OK] Tutte le librerie installate con successo!"
else
  echo "[OK] Ambiente virtuale \"$VENV_DIR\" presente."
  # 4. Attivazione del venv se non è già attivo
  if [ "${VIRTUAL_ENV:-}" != "$(pwd)/$VENV_DIR" ]; then
    echo "[INFO] Attivazione dell'ambiente virtuale $VENV_DIR..."
    # shellcheck disable=SC1091
    if ! source "$VENV_DIR/bin/activate"; then
      echo "[ERRORE] Impossibile attivare $VENV_DIR."
      pause_exit 1
    fi
    echo "[OK] Ambiente virtuale attivato."
  else
    echo "[OK] Ambiente virtuale già attivo: $VIRTUAL_ENV"
  fi
fi

# 5. Controllo file .env
if [ ! -f ".env" ] && [ -f ".env.example" ]; then
  cp ".env.example" ".env"
  echo
  echo "[AVVISO] Creato il file .env da .env.example."
  echo "Ricorda di aprire .env e incollare la tua chiave API gratuita di Google Gemini!"
fi

# 6. Avvio interfaccia HUD
echo
echo "[AVVIO] Apertura interfaccia HUD..."
(
  for _ in $(seq 1 40); do
    if python -c "import urllib.request; r = urllib.request.urlopen('http://127.0.0.1:5000/api/settings', timeout=1); exit(0 if r.status == 200 else 1)" >/dev/null 2>&1; then
      if command -v xdg-open >/dev/null 2>&1; then
        xdg-open "http://localhost:5000" >/dev/null 2>&1 &
      elif command -v gio >/dev/null 2>&1; then
        gio open "http://localhost:5000" >/dev/null 2>&1 &
      elif command -v sensible-browser >/dev/null 2>&1; then
        sensible-browser "http://localhost:5000" >/dev/null 2>&1 &
      fi
      break
    fi
    sleep 0.25
  done
) &

python server.py
exit 0
