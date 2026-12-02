#!/usr/bin/env bash
# ============================================================================
# ATLAS HUD - Launcher Principale Linux / macOS
# Verifica Node.js/npm, installa le dipendenze se mancanti, prepara `.env`,
# apre il browser predefinito quando il server risponde e gestisce exit 75.
# ============================================================================

echo "============================================================"
echo "       ATLAS - Controllo Ambiente di Sistema (Linux/macOS)"
echo "============================================================"
echo

cd "$(dirname "${BASH_SOURCE[0]}")" || exit 1

# === 1. Helper Uscita & Verifica Prerequisiti ===
pause_exit() {
  local code="${1:-1}"
  echo
  read -r -p "Premi INVIO per chiudere..." _
  exit "$code"
}

# 1. Controllo presenza di Node.js
if ! command -v node >/dev/null 2>&1; then
  echo "[ERRORE] Node.js non trovato sul sistema!"
  echo
  echo "Installa Node.js 22+ LTS dal sito ufficiale (https://nodejs.org/) oppure:"
  echo "  - Ubuntu / Debian / Mint: curl -fsSL https://deb.nodesource.com/setup_22.x | sudo -E bash - && sudo apt-get install -y nodejs"
  echo "  - Fedora:                 sudo dnf install -y nodejs npm"
  echo "  - Arch / Manjaro:         sudo pacman -S --needed nodejs npm"
  echo "  - macOS (Homebrew):       brew install node@22"
  pause_exit 1
fi

echo "[OK] Node.js $(node --version 2>&1) trovato."

# 2. Controllo presenza di npm
if ! command -v npm >/dev/null 2>&1; then
  echo "[ERRORE] npm non trovato sul sistema."
  pause_exit 1
fi

echo "[OK] npm $(npm --version 2>&1) disponibile."

# 3. Controllo dipendenze node_modules
if [ ! -d "node_modules" ]; then
  echo
  echo "[INFO] Cartella \"node_modules\" non trovata. Installazione dipendenze npm..."
  if ! npm install --no-audit --no-fund; then
    echo "[ERRORE] Alcune dipendenze npm non sono state installate correttamente."
    pause_exit 1
  fi
  echo "[OK] Tutte le dipendenze installate con successo!"
else
  echo "[OK] Cartella \"node_modules\" presente."
fi

# 4. Controllo file .env
if [ ! -f ".env" ] && [ -f ".env.example" ]; then
  cp ".env.example" ".env"
  echo
  echo "[AVVISO] Creato il file .env da .env.example."
  echo "Ricorda di aprire .env e incollare la tua chiave API gratuita di Google Gemini!"
fi

# === 2. Avvio Interfaccia HUD & Loop Riavvio (Exit Code 75) ===
# 5. Avvio interfaccia HUD
echo
echo "[AVVIO] Apertura interfaccia HUD..."
(
  for _ in $(seq 1 40); do
    if node -e "fetch('http://127.0.0.1:3000/api/settings').then(r => process.exit(r.status === 200 ? 0 : 1)).catch(() => process.exit(1))" >/dev/null 2>&1; then
      if command -v xdg-open >/dev/null 2>&1; then
        xdg-open "http://localhost:3000" >/dev/null 2>&1 &
      elif command -v gio >/dev/null 2>&1; then
        gio open "http://localhost:3000" >/dev/null 2>&1 &
      elif command -v sensible-browser >/dev/null 2>&1; then
        sensible-browser "http://localhost:3000" >/dev/null 2>&1 &
      elif command -v open >/dev/null 2>&1; then
        open "http://localhost:3000" >/dev/null 2>&1 &
      fi
      break
    fi
    sleep 0.25
  done
) &

export ATLAS_MANAGED_RESTART=1
while true; do
  node server.ts
  EXIT_CODE=$?
  if [ "$EXIT_CODE" -eq 75 ]; then
    echo
    echo "[RIAVVIO] Riavvio del server ATLAS in corso..."
    continue
  fi
  exit "$EXIT_CODE"
done
