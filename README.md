# ATLAS — Stato del Progetto e Contesto

> **Istruzione per Antigravity su un nuovo PC:**  
> L'utente non è un programmatore e vuole costruire un assistente personale stile **ATLAS di Iron Man**, **100% gratuito** (solo API e strumenti senza costi), con istruzioni chiare passo passo. Leggi questo file per riprendere esattamente da dove abbiamo lasciato.

---

## 1. Architettura Attuale
Il progetto è già strutturato con **Backend API REST (Python/Flask)** separato dal **Frontend (HTML/CSS/JS)** per facilitare il futuro porting multipiattaforma:

- `brain.py` — Cervello AI, memoria persistente, ricerca web, meteo, diagnostica PC e sintesi vocale doppia (Edge TTS + Piper TTS).
- `server.py` — Server Flask (`0.0.0.0:5000`) accessibile da PC (`localhost:5000`) e da smartphone sulla stessa rete Wi-Fi, con log rotanti nella cartella `logs/`, cache disabilitata su `/` e `/static/*`, endpoint `/api/tts/local`, `/api/ai/models` (alias `/api/gemini/models`), `/api/chats*`, `/api/restart` e `/api/shutdown`.
- `templates/index.html` — Interfaccia HUD responsive (desktop + smartphone) con pannello `💬 CHAT` (controlli `Nuova`, `Salvate`, `Azzera`, `🔊 Voce` e selettore `#cfg-model`), menu azioni in alto a destra (`☰` con `🎨 Aspetto`, `🎭 Voci`, `🔑 Chiavi`, `Riavvia server`, `Spegni ATLAS`) e modali `🎨`, `🎭`, `🔑`, `📂`, `📅`, `⏻`.
- `static/style.css` — Stili HUD con modalità `Chiaro`/`Scuro`/`Sistema`, 5 layout indipendenti (`@media (min-width: 1025px)`), 5 combinazioni colori, 5 preset di font, nucleo "Nebulosa", `color-scheme` e stili `<optgroup>`/`<option>` per `#cfg-model` e ottimizzazione mobile (`<= 1024px` e `<= 600px`).
- `static/app.js` — Logica frontend (orologio, diagnostica live, meteo GPS/manuale con autocomplete, icone SVG e modale previsioni, chat salvate/nuove, selettore multi-provider `#cfg-model`, toggle voce nella barra chat, microfono browser, audio TTS, modali Voci, Aspetto, Chiavi API multi-provider e conferma spegnimento, riavvio server con auto-reload).
- `static/mobile_standalone.js` — Motore standalone per l'app mobile Android (intercetta le chiamate `/api/*` usando `localStorage`, contatta direttamente i 7 provider AI, Open-Meteo per meteo/previsioni, batteria del dispositivo e sintesi vocale `speechSynthesis`).
- `avvia_atlas.bat` — Launcher Windows CMD (CRLF) che controlla Python, `pip`, crea/ripara/attiva `venv\`, controlla `.env`, attende che `server.py` risponda prima di aprire il browser e lascia visibile `Press CTRL+C to quit` e il prompt `Terminare il processo batch (S/N)?`.
- `avvia_atlas.ps1` — Launcher Windows PowerShell equivalente (verifica e ripara `venv\` se necessario).
- `avvia_atlas.sh` — Launcher Linux Bash (LF) che usa `venv_linux/` separato da `venv/` Windows per evitare conflitti in cartelle condivise/WSL.
- `requirements.txt` — Dipendenze Python (compatibili anche con Python 3.14/3.15 Windows senza compilatore C++, usando `sounddevice` + `numpy` al posto di `pyaudio`, e riproduzione audio browser/Windows senza `pygame`).
- `.env` / `.env.example` — Valori di fallback per `GEMINI_API_KEY`, `GROQ_API_KEY`, `OPENROUTER_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `PERPLEXITY_API_KEY` e `OLLAMA_URL` (rimosso `NOME_UTENTE`).
- `memoria_atlas.json` — Salva fatti a lungo termine (`fatti`), cronologia recente (`conversazione`) e tutte le impostazioni utente (`impostazioni`: `voce`, `voce_attiva`, `modo_tema`, `layout`, `colore`, `font`, `meteo`, `ai_provider`, `ai_model`, `gemini_api_key`, `gemini_model`, `groq_api_key`, `openrouter_api_key`, `openai_api_key`, `anthropic_api_key`, `perplexity_api_key`, `ollama_url`, `nome_utente`).
- `desktop_app.py` — Launcher desktop standalone con `pywebview` (finestra nativa senza browser né console visibile).
- `requirements-build.txt` — Dipendenze aggiuntive per la compilazione desktop (`pywebview`, `pyinstaller`).
- `build_windows.ps1`, `build_linux.sh`, `build_android.ps1` — Script di build locali per Windows, Linux e Android nella root del progetto.
- `mobile_android/` — Progetto Capacitor Android (`com.atlas.assistant`) per generare l'app Android standalone.
- `static/manifest.json`, `static/sw.js`, `static/icon.svg`, `static/icon-192.png`, `static/icon-512.png`, `static/atlas.ico` — Supporto PWA per Android/iOS e icona desktop Windows con design **Nebulosa**.
- `dists/` — Cartella temporanea opzionale (esclusa da Git) creata al volo solo in caso di build locali; i pacchetti ufficiali sono pubblicati nelle GitHub Releases.
- `.vscode/settings.json` — Imposta `python.defaultInterpreterPath` su `${workspaceFolder}\venv\Scripts\python.exe` così l'editor riconosce subito le librerie del `venv`.
- `atlas.py` — Vecchia versione solo da terminale (mantenuta come riferimento, il progetto principale ora usa `server.py`).

---

## 2. Funzionalità Già Implementate e Verificate
1. **Cervello & Ragionamento Multi-Provider (Gemini, Groq, OpenRouter, ChatGPT, Claude, Perplexity, Ollama):**
   - Gestisce cronologia conversazione e memoria a lungo termine (`[AZIONE:MEMORIZZA:...]`, `[AZIONE:IMPOSTA_NOME:...]`).
   - Esegue azioni locali Windows (`APRI_APP`, `APRI_URL`, `STATO_PC`, `METEO`).
   - Router unificato `_chiama_ai()` con connettore nativo Gemini, connettore nativo Anthropic (`_chiama_anthropic()`) e connettore standard `_chiama_openai_compatible()` (Groq, OpenRouter modelli `:free`, ChatGPT/OpenAI, Perplexity, Ollama locale) con fallback automatico intra-provider e cross-provider.
2. **Ricerca Online Gratuita:**
   - Quando servono dati aggiornati, ATLAS usa `[RICERCA:query]` interrogando DuckDuckGo HTML (con fallback su Wikipedia IT API), sintetizza i risultati e mostra i link delle fonti in chat.
3. **Sintesi Vocale Ibrida (Online + Locale Offline):**
   - **Edge TTS (Online):** `Isabella` (predefinita, italiana nativa), `Elsa`, `Diego` e `Giuseppe` (con `pitch="-6Hz"`, `rate="-4%"`), più `Florian` e `Seraphina` multilingua.
   - **Piper TTS (Locale Offline):** `piper:it_IT-riccardo-x_low` (Uomo) e `piper:it_IT-paola-medium` (Donna) con download automatico dei modelli `.onnx` in `voices/`.
   - Modale `🎭` per provare (`▶ Prova`) e applicare le voci, salvando la scelta in `memoria_atlas.json`.
   - Saluto vocale automatico all'avvio: su PC locale (`localhost`/`127.0.0.1`), se il browser blocca l'autoplay (`NotAllowedError`), il server riproduce il saluto direttamente dagli altoparlanti Windows tramite `/api/tts/local`; da smartphone resta attivo il tocco sullo schermo.
4. **Meteo Intelligente (`wttr.in` + Open-Meteo Geocoding):**
   - Configurazione centralizzata esclusivamente sul nodo `meteo` di `memoria_atlas.json` (validato all'avvio con `valida_nodo_meteo` / `isValidMeteoNode`).
   - Rilevamento automatico GPS dal browser (`📍`, timeout 15s) con visualizzazione immediata del fallback **Palermo** in attesa della risposta GPS (o se il nodo `meteo` manca/non è valido).
   - Icone SVG realistiche e badge dinamico basati su `weather_code` e fascia oraria (`Alba`, `Mattina`, `Pomeriggio`, `Sera`, `Notte`).
   - Pulsante `🔍` per ricerca manuale full-text con menu a tendina suggerimenti (Open-Meteo Geocoding gratuito) e salvataggio persistente su server.
5. **Personalizzazione HUD Separata (`🎨`):**
   - Modale `🎨` con anteprima live e salvataggio persistente, ordinata in 4 sezioni:
     1. **Modalità Tema:** `Chiaro`, `Scuro`, `Sistema` (segue Windows in tempo reale).
     2. **5 Layout indipendenti:** `classic`, `command`, `terminal`, `tower`, `overview`.
     3. **5 Combinazioni colori:** `holo-cyan`, `mark-gold`, `quantum-green`, `ultron-crimson`, `aether-minimal` (con anteprime adattate a chiaro/scuro).
     4. **5 Font di visualizzazione:** `holo-hud`, `cyber-tech`, `minimal-modern`, `tactical-sci`, `high-readability`.
6. **Impostazioni & Rilevamento Utente (`⚙️`):**
   - Nome utente rilevato automaticamente dall'account loggato nel sistema operativo (estraendo solo il primo nome se composto da Nome e Cognome), con eventuale override manuale nelle Impostazioni e fallback su `NOME_UTENTE` in `.env`.
   - Modale `⚙️` per configurare e salvare in `memoria_atlas.json` `GEMINI_API_KEY` e `NOME_UTENTE`, con pulsante `↩️` per azzerare il singolo campo e `Reset` globale per tornare ai valori di fallback in `.env`.
   - Selettore `GEMINI_MODEL` nell'intestazione del widget `💬 CHAT` (formato `Model Name (model-code)`), ripulito lasciando solo gli **11 modelli chat funzionanti** via `/api/gemini/models`, preselezionato da `gemini_model` in `memoria_atlas.json` se valido (altrimenti fallback su `gemini-flash-latest`) e salvato istantaneamente al cambio.
7. **Log, Riavvio e Spegnimento:**
   - Cartella `logs/` con file `atlas_AAAA-MM-GG_HH-MM-SS.log`, rotazione a 5 MB (max 3 backup) e conservazione ultimi 15 file.
   - Menu azioni in alto a destra (`☰`) con tutte le azioni principali, incluso **Riavvia server** (`POST /api/restart` con attesa automatica e reload pagina) e **Spegni ATLAS** (modale di conferma dedicata `Vuoi spegnere ATLAS?` e `POST /api/shutdown`).

---

## 3. Nota per la Sincronizzazione tra PC
- **Non caricare su repository pubblici:** `.env` (contiene la chiave API).
- **Non copiare/sincronizzare tra PC (si ricreano da soli):** `venv/`, `venv_linux/`, `logs/`, `__pycache__/`, `voices/` (i modelli Piper si riscaricano automaticamente al primo utilizzo).
  - **Importante per `venv/`:** non va mai copiato da un altro PC perché contiene percorsi assoluti del vecchio utente/Python. Se presente per errore dopo una copia, va eliminato prima di avviare `avvia_atlas.bat`.
- Su un nuovo PC Windows basta copiare la cartella (senza `venv/`), creare/copiare `.env` con la propria chiave Gemini e fare doppio clic su `avvia_atlas.bat` (oppure eseguire `.\avvia_atlas.ps1` da PowerShell).
- Su un PC Linux basta copiare la cartella (senza `venv/` e `venv_linux/`), creare/copiare `.env` ed eseguire `chmod +x avvia_atlas.sh && ./avvia_atlas.sh` (creerà `venv_linux/` in automatico).
- **Ambiente attuale verificato:** Python `3.15.2` (`venv\`) su Windows con tutte le dipendenze di `requirements.txt` (escluso `piper-tts` tramite marker `python_version < "3.15"` per assenza di `onnxruntime` su 3.15) e `requirements-build.txt` (`pywebview`, `pyinstaller`) installate e funzionanti; restano attive tutte le 6 voci online **Edge TTS**. (Su altro PC verificato anche Python `3.14.7` con `piper-tts` attivo.)

---

## 3.1 Milestone Fissata — ATLAS HUD (27/11/2026)
- **Identità e UI:** progetto rinominato interamente in **ATLAS** (rimossi tutti i riferimenti a Jarvis/Stark).
- **Nucleo olografico "Nebulosa":** nucleo parlante traslucido con scanlines, filamenti rotanti e fascio di proiezione inferiore, circondato da 4 strati nebulosa sfumati con pulviscolo stellare e reattività agli stati `active` / `thinking`.
- **Gestione Chat (`💬 CHAT`):**
  - Pulsanti `+ Nuova` (salva la chat corrente e ne apre una nuova), `📂 Salvate` (modale di selezione/eliminazione chat salvate con salvataggio automatico di quella aperta) e `🗑️ Azzera`.
  - Titoli automatici sintetici generati dal contenuto della chat (`genera_titolo_chat()`).
  - Avvio del server/app sempre su una nuova chat (archiviando in automatico l'eventuale sessione precedente).
- **Widget aggiornati:**
  - **⚙️ Diagnostica Sistema:** barre CPU e RAM con gradiente dinamico verde → giallo → rosso proporzionale alla percentuale e icone sulle label (`🖥️ CPU`, `🧩 RAM`, `💾 DISCO`, `🔋 BATTERIA`).
  - **🌤️ Meteo Locale:** icone sulle label (`🌡️ PERCEPITA`, `💧 UMIDITÀ`, `💨 VENTO`) e pulsante `📅` con modale delle previsioni dei prossimi giorni (`wttr.in`).
  - **📝 Annotazioni:** widget memoria a lungo termine rinominato in Annotazioni.

## 3.2 Aggiornamenti Successivi (27/11/2026 — Pomeriggio)
- **Menu azioni in alto a destra (`☰`):** raggruppati tutti i pulsanti della topbar (`Temi e Layout`, `Voci`, `Impostazioni`, `Voce attiva/disattiva`, `Riavvia server`, `Spegni ATLAS`) in un menu a tendina/toast compatto.
- **Riavvio e Spegnimento:**
  - Aggiunto **Riavvia server** (`POST /api/restart`, icona SVG freccia circolare verde) con attesa automatica del server e refresh della pagina.
  - Sostituito il `confirm()` del browser allo spegnimento con la modale dedicata `#shutdown-modal` (`"Vuoi spegnere ATLAS?"`).
- **Widget Chat & Mobile:**
  - Su dispositivi mobili (`<= 1024px`) i pulsanti `+ Nuova`, `📂 Salvate` e `🗑️ Azzera` mostrano solo l'icona (`➕`, `📂`, `🗑️`).
  - Rimosso il badge `WEB SEARCH + AI` e spostato al suo posto il selettore rapido `GEMINI_MODEL` nel formato `Model Name (model-code)`.
- **Prerequisiti APK Android (verificati sul PC):** Python 3.15.2 (`venv\`) pronto; per un eventuale APK locale con Capacitor mancano ancora `Node.js`, `JDK 17/21 LTS` (JDK 27 sconsigliata per incompatibilità Gradle) e `Android SDK` (`ANDROID_HOME`).

## 3.3 Aggiornamenti Successivi (28/11/2026 — Notte)
- **Pulizia modelli Gemini & fallback robusto:** filtrati i modelli non testuali, deprecati (`2.5-*`) e a quota 0; rimosso `GEMINI_MODEL` da `.env`/`.env.example`; preselezione da `memoria_atlas.json` con fallback su `gemini-flash-latest` e gestione automatica di `ReadTimeout` / `high demand` / `404` in `_chiama_gemini()`.
- **Centralizzazione meteo su `memoria_atlas.json`:** rimosso `CITTA_DEFAULT` da `.env`/`.env.example` e rimosso il campo **LOCALITÀ METEO** dalla modale `⚙️`; validazione del nodo `meteo` all'avvio con fallback predefinito su **Palermo**.
- **Compatibilità Python 3.15.2:** ricostruito `venv\` su Python `3.15.2` e aggiunto il marker `python_version < "3.15"` a `piper-tts` in `requirements.txt` (mantenendo `pywebview`, `pyinstaller` e tutte le voci online Edge TTS pienamente operativi).

## 3.4 Aggiornamenti Successivi (28/11/2026 — Pomeriggio)
- **Controllo voce nella barra chat:** spostato il toggle `🔊 Voce` / `🔇 Muto` (`#btn-toggle-voice`) dal menu `☰` nella barra controlli della chat accanto a `➕ Nuova`, `📂 Salvate` e `🗑️ Azzera`.
- **Architettura Multi-Provider AI:** aggiunto supporto a **Groq**, **OpenRouter** (modelli `:free`) e **Ollama** (locale) oltre a **Google Gemini**, con campi chiave dedicati nella modale `⚙️`, discovery dinamico su `/api/ai/models`, menu `#cfg-model` raggruppato per `<optgroup>` e fallback cross-provider automatico in `_chiama_ai()`.

## 3.5 Aggiornamenti Successivi (29/11/2026 — Notte)
- **Nuovi provider AI (7 totali):** aggiunto supporto a **ChatGPT (OpenAI)**, **Claude (Anthropic)** (`_chiama_anthropic()`) e **Perplexity** (`sonar*`), con relative variabili in `.env`/`.env.example` e campi nella modale `🔑 Chiavi` (con `OLLAMA_URL` spostato all'ultimo posto).
- **Menu `☰` & UI:** rinominato `Temi e Layout` in `🎨 Aspetto` e `Impostazioni` in `🔑 Chiavi`; corretto il contrasto di `#cfg-model` in tema scuro (`color-scheme: dark` + stile `<optgroup>`).
- **Nome utente, saluti & pulizia:** rimosso `NOME_UTENTE` da `.env` e da `🔑 Chiavi` (priorità: utente loggato nel SO → `nome_utente` in `memoria_atlas.json` → richiesta in chat con `[AZIONE:IMPOSTA_NOME:...]`); ATLAS non pronuncia né scrive mai il nome utente nelle risposte né nei saluti (`"Ciao, sono Atlas, il tuo assistente digitale personale! Come posso aiutarti?"`, `"Arrivederci!"`). Rimossi `jarvis.py` e `static/jarvis.ico` obsoleti.
- **Icone Nebulosa:** rigenerate `static/icon.svg`, `static/icon-192.png`, `static/icon-512.png` e `static/atlas.ico` con il nuovo design Nebulosa.

## 3.6 Aggiornamenti Successivi (29/11/2026 — App Android Standalone)
- **Motore Standalone Mobile (`static/mobile_standalone.js`):** implementato il layer client-side che attiva `window.ATLAS_STANDALONE` e intercetta le chiamate `/api/*`, salvando impostazioni, chat salvate, memoria e stato nel `localStorage` del telefono, senza necessità di configurare alcun URL o tenere acceso il PC.
- **Provider AI, Meteo e Voce su Android:** su app standalone ATLAS chiama direttamente dal telefono tutti i 7 provider AI (Gemini, Groq, OpenRouter, ChatGPT/OpenAI, Claude/Anthropic, Perplexity, oltre a un eventuale Ollama in rete locale), legge meteo e previsioni via Open-Meteo, monitora la batteria del dispositivo e usa la sintesi vocale nativa Android (`speechSynthesis` tramite `window.ATLAS_SPEAK_STANDALONE` in `static/app.js`).
- **Ambiente Capacitor & Build APK (`build_android.ps1`):** configurato `ANDROID_HOME` (`C:\Users\marce\AppData\Local\Android\Sdk`), OpenJDK 21 LTS (Temurin) e Node.js `v26.13.1`; inizializzato il progetto Capacitor in `mobile_android/` (`com.atlas.assistant`) e compilato con successo l'APK debug standalone `dists/android/Atlas-Android-debug.apk`.

## 3.7 Aggiornamenti Successivi (29/11/2026 — Mattina / v1.1.0 & Repository GitHub)
- **Fix App Android (`MainActivity.java`, `build_android.ps1`, `static/mobile_standalone.js`, `static/app.js`, `static/style.css`):**
  - Icona adattiva Android aggiornata con sfondo `#050a14` (`ic_launcher_background.xml`) e `ic_launcher_foreground.png` generato da `static/icon-512.png`.
  - Risolto l'overflow laterale dei widget su schermi stretti e al cambio preset font (`min-width: 0`, `max-width: 100%`, `overflow-x: hidden`, `minmax(0, 1fr)`).
  - Aggiunto bridge nativo Java `AtlasNative` in `MainActivity.java` per diagnostica reale su Android (`getSystemStats()` con CPU, RAM, disco e batteria) e fallback GPS (`getLocation()`), collegati a `/api/status` e `loadWeatherByGpsOrDefault()`.
  - Aggiunto reverse geocoding automatico (`BigDataCloud` + fallback `Nominatim`) in `handleWeather()` per mostrare il nome reale della località GPS invece di `Posizione GPS`.
- **UI & Build `v1.1.0`:** spostato il selettore modello `#cfg-model` sotto il nucleo olografico (`templates/index.html`, `static/style.css`), introdotto il versionamento unificato SemVer `Atlas-vMAJOR.MINOR.PATCH` per Android (`build_android.ps1`) e Windows (`build_windows.ps1`), e rigenerati `Atlas-v1.1.0.apk`, `Atlas-v1.1.0.exe` e `Atlas-Windows-v1.1.0-x64.zip`.
- **Repository Git & GitHub:** inizializzato repository Git (`main`) con `.gitignore` (esclusi `.env`, `memoria_atlas.json`, `venv/`, `logs/`, `node_modules/` e binari di distribuzione), ricostruita la cronologia dei commit con tag `v1.1.0` e pubblicato su `https://github.com/marcelloschimmenti/atlas.git`.

## 3.8 Aggiornamenti Successivi (29–30/11/2026 — v1.2.0)
- **Pulizia provider AI (4 principali):** rimosso il supporto per OpenRouter, Perplexity e Ollama da `brain.py`, `server.py`, `templates/index.html`, `static/app.js`, `static/mobile_standalone.js` e `.env.example`, mantenendo **Google Gemini**, **Groq**, **ChatGPT (OpenAI)** e **Claude (Anthropic)**.
- **Sintesi vocale nativa Android (`MainActivity.java`, `static/mobile_standalone.js`, `build_android.ps1`):** integrato `android.speech.tts.TextToSpeech` in italiano tramite `AtlasNative.speak()` / `stopSpeak()` e query `TTS_SERVICE` nel manifest per Android 11+.
- **Meteo GPS in chat & Reverse Geocoding (`brain.py`, `server.py`, `static/app.js`, `static/mobile_standalone.js`):** collegato `weather_context` alla chat (risponde alle richieste meteo generiche usando la località GPS attiva, o chiede la città se assente) e aggiunto `_reverse_geocode_nome()` con **Nominatim** + fallback **BigDataCloud** per evitare troncamenti di `wttr.in` (es. *Villagrazia di Carini*).
- **Diagnostica CPU Android (`MainActivity.java`, `templates/index.html`, `static/app.js`):** implementato il calcolo CPU a 3 livelli (`/proc/stat` → frequenza normalizzata `(cur - min)/(max - min)` sui core online → `Process.getElapsedCpuTime()`) con etichetta dinamica `CPU` / `CPU (Freq)` / `CPU (App)`.
- **Azioni Chat & Icone SVG Outline Minimal (`brain.py`, `server.py`, `templates/index.html`, `static/app.js`, `static/style.css`, `static/mobile_standalone.js`):** aggiunti `/api/chat/truncate` e `/api/chat/fork`, azioni per messaggio (Copia, Modifica e reinvia, `👍`/`👎`, Rigenera, Nuova chat da qui, Ascolta, Salva in Annotazioni, Condividi/Email, Visualizza fonti, Scarica `.md`, Converti in PDF) e uniformate tutte le icone dell'interfaccia con il set **Outline Minimal (SVG)** (solo icona su mobile `<= 1024px`).

## 3.9 Aggiornamenti Successivi (30/11/2026 — v1.3.0)
- **Sintesi vocale solo su richiesta (`templates/index.html`, `static/app.js`):** rimossa la lettura vocale automatica all'avvio e dopo le risposte in chat; rimosso `#btn-toggle-voice` dalla barra chat; ATLAS pronuncia i testi esclusivamente tramite il pulsante **Ascolta** (o **Prova** nella modale Voci).
- **Meteo Open-Meteo su Desktop (`brain.py`):** sostituito `wttr.in` con **Open-Meteo** (`api.open-meteo.com/v1/forecast` + `geocoding-api.open-meteo.com/v1/search`) in `ottieni_meteo_dettagliato()` con helper `_wmo_to_info()` e `_geocode_citta_open_meteo()`, eliminando i falsi rilevamenti di `wttr.in`.
- **Scroll interno chat & Scrollbar HUD (`static/style.css`):** bloccata l'altezza della griglia e di `.chat-card` su tutti e 5 i layout desktop (`minmax(0, 1fr)`, `min-height: 0` su `.chat-messages`) per mantenere lo scrolling confinato nella sola chat; aggiunta scrollbar HUD sottile (`6px`) coerente con i temi (`--cyan-dim` / `--cyan`).
- **Topbar, Status Mobile & Icona Elimina Chat (`templates/index.html`, `static/style.css`, `static/app.js`):** rimosso l'orologio dalla topbar; centrato il titolo `ATLAS` con lo status `● ONLINE` a sinistra (`grid-template-columns: 1fr auto 1fr`); reso visibile `.status-pill` anche su mobile (`<= 600px`); sostituita l'icona `×` di eliminazione delle chat salvate con l'icona SVG Outline Minimal.

## 3.10 Aggiornamenti Successivi (30/11/2026 — CI/CD Cloud v1.3.1 & Pulizia Progetto)
- **Pipeline Cloud Multipiattaforma ([release.yml](.github/workflows/release.yml)):** configurata e verificata con successo su tutte e 5 le piattaforme (`v1.3.1` verde su **Windows**, **Linux**, **Android**, **macOS** e **iOS** con Python `3.14` e Node `22` LTS). Risolti i path assoluti PyInstaller in `build_linux.sh` e rimosso `android-actions/setup-android` obsoleto sfruttando l'SDK preinstallato sui runner Ubuntu.
- **Ordine Repository & Ambiente Locale:**
  - Spostato `build_linux.sh` nella root accanto a `build_windows.ps1` e `build_android.ps1`.
  - Rimossa la cartella `dists/` dal repository e ignorata interamente in `.gitignore` (le distribuzioni ufficiali vivono ora nelle **GitHub Releases**).
  - Rimosse le cartelle locali non necessarie (`venv_linux/`, `mobile_android/node_modules/`, `mobile_android/www/`, cache Gradle/build, `.idea/`) e riallineato l'ambiente virtuale Python locale in `venv/`.

## 3.11 Aggiornamenti Successivi (01/12/2026 — v1.4.0)
- **Streaming SSE delle risposte (`brain.py`, `server.py`, `static/app.js`, `static/mobile_standalone.js`):** aggiunto l'endpoint `/api/chat/stream` (con fallback automatico su `/api/chat`) e connettori SSE per Gemini, OpenAI/Groq e Anthropic con decodifica UTF-8 esplicita e filtro dei tag `[RICERCA:...]` / `[AZIONE:...]`.
- **Prestazioni & Modalità Rapido/Profondo (`brain.py`, `templates/index.html`, `static/style.css`, `static/app.js`, `static/mobile_standalone.js`):** aggiunto riuso connessioni `_HTTP_SESSION`, fallback lazy in `_chiama_ai()`, timeout con `AbortController` e discovery parallelo su mobile, e toggle `#btn-thinking-mode` (**Rapido** `thinkingBudget: 0` / **Profondo**) con fallback automatico su `400`.
- **Modelli aggiornati & Refresh automatico (`brain.py`, `static/app.js`, `static/mobile_standalone.js`):** aggiornati i cataloghi/filtri di Claude (5.5/5.2), OpenAI (GPT-6/GPT-5), Groq e Gemini escludendo i modelli deprecati, con aggiornamento automatico ad ogni avvio e salvataggio delle API Key.

## 3.12 Aggiornamenti Successivi (01/12/2026 — v1.4.1)
- **Firma APK persistente & `versionCode` automatico (`mobile_android/android/app/build.gradle`, `.github/workflows/release.yml`, `build_android.ps1`, `.gitignore`):** configurata la firma release (`signingConfigs.release`) con keystore persistente (`atlas-release.jks` + `keystore.properties` in locale, esclusi da Git; `ATLAS_KEYSTORE_BASE64`, `ATLAS_KEYSTORE_PASSWORD`, `ATLAS_KEY_ALIAS`, `ATLAS_KEY_PASSWORD` nei GitHub Secrets) e calcolo automatico del `versionCode` dal tag SemVer (`MAJOR * 10000 + MINOR * 100 + PATCH`), consentendo aggiornamenti Android in-place senza conflitti di firma né perdita di dati.
- **Distribuzione iOS gratuita confermata:** mantenuta la build `.ipa` non firmata (`Atlas-iOS-unsigned-vX.Y.Z.ipa`) per sideloading gratuito (AltStore / Sideloadly con Apple ID gratuito) oltre alla PWA integrata, senza account Apple Developer a pagamento.

## 3.13 Aggiornamenti Successivi (01/12/2026 — v1.5.0)
- **Header Widget Meteo (`templates/index.html`, `static/style.css`):** spostato `#weather-city` sotto il titolo `METEO LOCALE` (`.weather-title-group`), mantenendo titolo e pulsanti sempre allineati su una sola riga (`white-space: nowrap`, `flex-wrap: nowrap`) sia su desktop che su mobile.
- **Refresh Meteo Manuale & Orario (`templates/index.html`, `static/style.css`, `static/app.js`):** aggiunto il pulsante `#btn-weather-refresh` (con animazione `.is-refreshing`) e un timer automatico ogni ora (`setInterval` 60 min); in modalità GPS riesegue la localizzazione prima di aggiornare il meteo, mentre in modalità manuale aggiorna solo i dati meteo della località visualizzata.
- **Adattamento Altezza, Larghezza & Proiezione Nucleo (`templates/index.html`, `static/style.css`):** impostato `align-self: start` su `.card-diag` e `.card-weather` nei layout desktop, ottimizzata la griglia `layout-terminal` a 3 righe (`auto minmax(0, 1fr) auto`) per eliminare gli spazi vuoti tra i widget, aggiunto `.orb-brand-group` + `.core-info-group` per mantenere `ATLAS` centrato sotto il nucleo in tutti i layout (incluso `tower`) e rimosso il limite `max-width: 1600px` su `.hud-grid` (`max-width: 100%`) per sfruttare l'intera larghezza della finestra.

---

## 4. Prossimi Obiettivi Concordati
- Continuare l'aggiunta di eventuali nuove funzionalità richieste dall'utente.
- **Regola sulle build:** non rigenerare pacchetti locali in `dists/` dopo le modifiche; le distribuzioni ufficiali per tutte le piattaforme vengono compilate automaticamente su GitHub Actions al push di un nuovo tag SemVer (`vX.Y.Z`).
- **Versionamento Release (SemVer `MAJOR.MINOR.PATCH`):** ad ogni nuovo tag verrà determinato automaticamente l'incremento (`major`, `minor` o `patch`), chiedendo conferma all'utente in caso di dubbio (ultima release pubblicata: `v1.5.0`).
- **Porting Multipiattaforma (attivo su GitHub Actions):**
  - **Automazione Cloud Multipiattaforma (GitHub Actions):** ad ogni tag `vX.Y.Z` (o avvio manuale `workflow_dispatch`), [release.yml](.github/workflows/release.yml) compila automaticamente tutte e 5 le piattaforme su runner gratuiti (`windows-latest`, `ubuntu-latest`, `macos-latest`) e pubblica gli artefatti nella GitHub Release:
    - **Desktop Windows:** `Atlas-Windows-vX.Y.Z-x64.zip` (anche in locale con `build_windows.ps1`).
    - **Desktop Linux:** `Atlas-Linux-vX.Y.Z-x64.tar.gz` (anche in locale su Linux/WSL2 con `build_linux.sh`).
    - **Mobile Android:** `Atlas-vX.Y.Z.apk` (anche in locale con `build_android.ps1`).
    - **Mobile iOS:** supporto **PWA** integrato + `Atlas-iOS-unsigned-vX.Y.Z.ipa` via `macos-latest` (opzioni 100% gratuite, senza account Apple Developer a pagamento).
    - **Desktop macOS:** `Atlas-macOS-vX.Y.Z.dmg` via `macos-latest`.
