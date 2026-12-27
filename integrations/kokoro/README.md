# Integrazione Opzionale Kokoro-FastAPI (TTS Naturale 100% Locale)

Questa cartella contiene gli script di avvio opzionali per **Kokoro-FastAPI** (`http://127.0.0.1:8880`), un server TTS open-source gratuito compatibile con l'API OpenAI `/v1/audio/speech` già supportata da ATLAS.

> **Nota importante:** Kokoro è **facoltativo**. Se hai già installato **Whisper STT** e **Piper TTS** dalla modale `Sistema → Impostazioni → Voci`, la voce 100% offline di ATLAS funziona già senza avviare alcun server aggiuntivo.

## 1. Avvio rapido con Docker (consigliato)

- **Windows (PowerShell):**
  ```powershell
  .\integrations\kokoro\start.ps1
  ```
- **Linux / macOS:**
  ```bash
  chmod +x ./integrations/kokoro/start.sh
  ./integrations/kokoro/start.sh
  ```

Lo script espone il server esclusivamente su **`127.0.0.1:8880`** (non esposto alla LAN esterna per sicurezza).

## 2. Configurazione in ATLAS

1. Apri **`Menu Widget → Sistema → Impostazioni → Voci`**.
2. Nella sezione **`VOCE 100% OFFLINE`**:
   - **Endpoint Kokoro HTTP:** `http://127.0.0.1:8880`
   - **Voce Kokoro:** `Automatica`, `if_sara` (IT Donna), `im_nicola` (IT Uomo), `af_heart` o `am_adam`
   - **Velocità Kokoro:** `0.5` – `2.0` (default `1.0`)
3. Premi **`Verifica Motori`**: la pillola **`Kokoro HTTP`** diventerà verde (**Online**).
4. Premi **`Salva Voce Offline`**.

## 3. Alternativa senza Docker (Python / `uv`)

Se Docker non è installato, **Kokoro-FastAPI** richiede **Python 3.10–3.12** (non Python 3.13/3.15 per compatibilità con le librerie audio/PyTorch) e `uv` (`https://docs.astral.sh/uv/`):

```bash
git clone https://github.com/remsky/Kokoro-FastAPI.git
cd Kokoro-FastAPI
uv run --python 3.12 uvicorn api.src.main:app --host 127.0.0.1 --port 8880
```
