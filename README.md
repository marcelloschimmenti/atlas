# ATLAS — Stato del Progetto e Contesto

> **Istruzione per Antigravity su un nuovo PC:**  
> L'utente non è un programmatore e vuole costruire un assistente personale stile **ATLAS di Iron Man**, **100% gratuito** (solo API e strumenti senza costi), con istruzioni chiare passo passo. Leggi questo file per riprendere esattamente da dove abbiamo lasciato.

---

## 1. Architettura Attuale
Il progetto è strutturato con **Backend API REST (Node.js 22 / Express / TypeScript)** separato dal **Frontend (HTML/CSS/JS)**, mantenendo invariata l'interfaccia HUD e tutti gli endpoint API:

- `src/brain.ts` — Cervello AI multi-provider (`@google/genai` per Google Gemini + connettori HTTP per Groq, OpenAI e Anthropic), memoria persistente, ricerca web (DuckDuckGo + Wikipedia), meteo (Open-Meteo + reverse geocoding), diagnostica di sistema (moduli nativi Node.js `os` e `fs.statfsSync`) e sintesi vocale server-side (**Gemini TTS** `gemini-3.8-flash-lite-tts`).
- `server.ts` — Server Express in TypeScript eseguito nativamente su Node.js 22 (`0.0.0.0:3000`), con cache disabilitata su `/` e `/static/*`, rendering di `templates/index.html`, streaming SSE (`/api/chat/stream`), endpoint `/api/chat`, `/api/ai/models` (alias `/api/gemini/models`), `/api/chats*`, `/api/memory*`, `/api/weather*`, `/api/status`, `/api/settings`, `/api/voices*`, `/api/tts`, `/api/restart` e `/api/shutdown`.
- `package.json`, `package-lock.json` & `tsconfig.json` — Gestione dipendenze npm di produzione (`express`, `dotenv`, `@google/genai`) e `devDependencies` (`typescript`, `@types/express`, `@types/node`) con script `npm run dev` / `npm start` (`node server.ts`), `npm run build` e `npm run lint` (`tsc --noEmit`).
- `avvia_atlas.bat`, `avvia_atlas.ps1`, `avvia_atlas.sh` — Launcher locali multipiattaforma per Node.js 22+ / `npm` (installano `node_modules` se assenti, creano `.env` da `.env.example`, avviano `node server.ts` e aprono `http://localhost:3000`).
- `build_windows.ps1`, `build_windows_installer.ps1`, `installer_windows.iss`, `installer_windows.wxs`, `build_linux.sh`, `build_linux_packages.sh`, `build_android.ps1` — Script per generare pacchetti portabili autonomi Windows/Linux (con binario `node` integrato e sole dipendenze `--omit=dev`), gli installer Windows (`.exe` con Inno Setup 6 e `.msi` con WiX Toolset), i pacchetti Linux (`.deb` / `.rpm`) e l'APK Android.
- `metadata.json` — Metadati dell'applicazione HUD (nome, descrizione, permessi `microphone`/`geolocation` e capability `MAJOR_CAPABILITY_SERVER_SIDE_GEMINI_API`).
- `templates/index.html` — Interfaccia HUD responsive (desktop + smartphone) con pannello `💬 CHAT` (controlli `Nuova`, `Salvate`, `Azzera`), selettore multi-provider `#cfg-model` e toggle `#btn-thinking-mode` (`Rapido`/`Profondo`) sotto il nucleo olografico, menu azioni in alto a destra (`☰` con `Aspetto`, `Voci`, `Chiavi`/stato provider, `Riavvia server`, `Spegni ATLAS`) e modali dedicate.
- `static/style.css` — Stili HUD con modalità `Chiaro`/`Scuro`/`Sistema`, 5 layout indipendenti (`@media (min-width: 1025px)`), 5 combinazioni colori, 5 preset di font, nucleo "Nebulosa", `color-scheme` e stili `<optgroup>`/`<option>` per `#cfg-model` e ottimizzazione mobile (`<= 1024px` e `<= 600px`).
- `static/app.js` — Logica frontend (diagnostica live, meteo GPS/manuale con autocomplete, icone SVG e modale previsioni, chat in streaming SSE e chat salvate, selettore multi-provider `#cfg-model`, microfono browser, audio TTS con fallback `speechSynthesis`, modali Voci, Aspetto, Stato Provider AI e conferma spegnimento, riavvio server con auto-reload).
- `static/mobile_standalone.js` — Motore standalone per l'app mobile Android (intercetta le chiamate `/api/*` usando `localStorage`, contatta direttamente i provider AI, Open-Meteo per meteo/previsioni, batteria del dispositivo e sintesi vocale).
- `.env.example` — Template variabili d'ambiente lato server per `GEMINI_API_KEY`, `GROQ_API_KEY`, `OPENAI_API_KEY` e `ANTHROPIC_API_KEY`.
- `memoria_atlas.json` — Salva fatti a lungo termine (`fatti`), cronologia recente (`conversazione`), chat salvate (`chat_salvate`) e preferenze HUD/utente (`impostazioni`: `voce`, `ragionamento_rapido`, `modo_tema`, `layout`, `colore`, `font`, `meteo`, `ai_provider`, `ai_model`, `nome_utente`).
- `mobile_android/` — Progetto Capacitor Android (`com.atlas.assistant`) per l'app Android standalone.
- `static/manifest.json`, `static/sw.js`, `static/icon.svg`, `static/icon-192.png`, `static/icon-512.png`, `static/atlas.ico` — Supporto PWA per Android/iOS e icone con design **Nebulosa**.

---

## 2. Funzionalità Già Implementate e Verificate
1. **Cervello & Ragionamento Multi-Provider (Gemini, Groq, ChatGPT, Claude):**
   - Gestisce cronologia conversazione e memoria a lungo termine (`[AZIONE:MEMORIZZA:...]`, `[AZIONE:IMPOSTA_NOME:...]`), oltre alle azioni `[AZIONE:STATO_PC]` e `[AZIONE:METEO:...]`.
   - Integrazione nativa lato server con l'SDK `@google/genai` (modello predefinito `gemini-4-hydrogen`, con controllo `thinkingLevel` `LOW`/`HIGH` per la modalità **Rapido** / **Profondo**), più connettori HTTP per Groq, OpenAI e Anthropic configurabili via variabili d'ambiente server.
   - Streaming SSE in tempo reale su `/api/chat/stream` (con fallback automatico su `/api/chat`) e filtro in diretta dei tag `[RICERCA:...]` / `[AZIONE:...]`.
2. **Ricerca Online Gratuita:**
   - Quando servono dati aggiornati, ATLAS usa `[RICERCA:query]` interrogando DuckDuckGo HTML (con fallback su Wikipedia IT API), sintetizza i risultati e mostra i link delle fonti in chat.
3. **Sintesi Vocale Ibrida (Gemini TTS + Fallback Browser):**
   - **Gemini TTS (`gemini-3.8-flash-lite-tts`):** voci preconfigurate `Kore` (predefinita), `Zephyr`, `Charon`, `Fenrir` e `Puck` con output audio WAV lato server su `/api/tts`.
   - Fallback automatico sulla sintesi vocale del browser (`window.speechSynthesis`, `it-IT`) qualora l'endpoint TTS non sia disponibile.
   - Modale **Voci** per provare (`Prova`) e applicare la voce preferita (riproduzione vocale solo su richiesta tramite **Ascolta** o **Prova**).
4. **Meteo Intelligente (Open-Meteo + Geocoding/Reverse Geocoding):**
   - Configurazione centralizzata sul nodo `meteo` di `memoria_atlas.json` (validato all'avvio con `validaNodoMeteo` / `isValidMeteoNode`).
   - Rilevamento automatico GPS dal browser (`📍`) con reverse geocoding (Nominatim + fallback BigDataCloud) e fallback predefinito su **Palermo**.
   - Icone SVG dinamiche e badge fascia oraria (`Alba`, `Mattina`, `Pomeriggio`, `Sera`, `Notte`), modale previsioni 3 giorni, ricerca manuale con autocomplete e refresh manuale/orario.
5. **Personalizzazione HUD Separata (`Aspetto`):**
   - Modale con anteprima live e salvataggio persistente in 4 sezioni:
     1. **Modalità Tema:** `Chiaro`, `Scuro`, `Sistema`.
     2. **5 Layout indipendenti:** `classic`, `command`, `terminal`, `tower`, `overview`.
     3. **5 Combinazioni colori:** `holo-cyan`, `mark-gold`, `quantum-green`, `ultron-crimson`, `aether-minimal`.
     4. **5 Font di visualizzazione:** `holo-hud`, `cyber-tech`, `minimal-modern`, `tactical-sci`, `high-readability`.
6. **Provider AI, Modelli & Diagnostica di Sistema:**
   - Chiavi API gestite esclusivamente lato server tramite variabili d'ambiente (`GEMINI_API_KEY`, `GROQ_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`); la modale **Provider AI** mostra lo stato di configurazione in sola lettura senza esporre né richiedere chiavi nel browser.
   - Selettore `#cfg-model` sotto il nucleo olografico con discovery dinamico via `/api/ai/models` raggruppato per `<optgroup>`.
   - Diagnostica di sistema in tempo reale (`/api/status`) tramite API native Node.js (CPU, RAM, disco e uptime).
7. **Riavvio e Spegnimento:**
   - Menu azioni in alto a destra (`☰`) con tutte le azioni principali, inclusi **Riavvia server** (`POST /api/restart`, reset cache e reload) e **Spegni ATLAS** (modale di conferma dedicata `#shutdown-modal` e `POST /api/shutdown`).

---

## 3. Avvio e Ambiente di Esecuzione
- **Prerequisiti:** **Node.js 22+** (verificato localmente con `v26.14.0` LTS) e `npm`.
- **Variabili d'ambiente:** copiare `.env.example` in `.env` (oppure configurare i segreti nell'ambiente di hosting) impostando `GEMINI_API_KEY` e, facoltativamente, `GROQ_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`. Non caricare mai `.env` su repository pubblici.
- **Avvio rapido (consigliato):** doppio clic su `avvia_atlas.bat` (Windows), `.\avvia_atlas.ps1` (PowerShell) oppure `./avvia_atlas.sh` (Linux/macOS).
- **Comandi principali:**
  - `npm install` *(su Windows PowerShell usare `npm.cmd install` se l'ExecutionPolicy blocca gli script `.ps1`)* — installa le dipendenze Node.js (`express`, `dotenv`, `@google/genai`, `typescript`, `@types/*`).
  - `npm run dev` / `npm start` — avvia il server ATLAS su `http://0.0.0.0:3000`.
  - `npm run build` / `npm run lint` — verifica i tipi TypeScript (`tsc --noEmit`).
- **Cartelle e segreti da non sincronizzare su Git:** `node_modules/`, `dist/`, `dists/`, `logs/`, `memoria_atlas.json`, `.env`, `*.jks`, `*.keystore`, `mobile_android/android/keystore.properties`.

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

## 3.14 Aggiornamenti Successivi (01–02/12/2026 — v2.0.0: Migrazione Backend Node.js / TypeScript & Pipeline CI/CD)
- **Porting Backend da Python/Flask a Node.js/Express TypeScript (`server.ts`, `src/brain.ts`, `package.json`, `tsconfig.json`, `metadata.json`):** rimossi i vecchi sorgenti Python (`server.py`, `brain.py`, `atlas.py`, `desktop_app.py`, `requirements*.txt`) e riscritti tutti gli endpoint REST e SSE su Express in ascolto diretto su `0.0.0.0:3000` (esecuzione nativa `node server.ts` su Node.js 22, senza conflitti con `PORT=8080` del proxy e con bind immediato all'avvio).
- **Integrazione `@google/genai` & Gemini TTS (`src/brain.ts`, `templates/index.html`, `static/app.js`):** adottato l'SDK ufficiale `@google/genai` lato server con modello predefinito `gemini-4-hydrogen`, supporto a `thinkingLevel` (`LOW`/`HIGH`) per la modalità **Rapido**/**Profondo**, sintesi vocale server-side con `gemini-3.8-flash-lite-tts` (`Kore`, `Zephyr`, `Charon`, `Fenrir`, `Puck`) e fallback automatico su `window.speechSynthesis`.
- **Sicurezza Chiavi API & Metadati (`templates/index.html`, `static/app.js`, `.env.example`, `metadata.json`):** rimossi gli input delle API Key dal browser sostituendo la modale con lo stato dei provider in sola lettura basato sulle variabili d'ambiente server, aggiunta `GEMINI_API_KEY` a `.env.example` e sincronizzati i meta tag HTML con `metadata.json`.
- **Riallineamento Launcher, Ambiente & Build Multipiattaforma (`avvia_atlas.bat`, `avvia_atlas.ps1`, `avvia_atlas.sh`, `build_windows.ps1`, `build_linux.sh`, `.github/workflows/release.yml`, `.gitignore`, `.vscode/settings.json`):** aggiornati i launcher locali per Node.js 22+ / `npm` sulla porta `3000`, aggiunti `node_modules/` e `dist/` a `.gitignore`, rimossi i residui Python locali e convertite le build desktop Windows/Linux/macOS in pacchetti portabili autonomi con binario `node` integrato e check `npm run lint` su GitHub Actions.

## 3.15 Aggiornamenti Successivi (02/12/2026 — v2.0.1)
- **Ottimizzazione Pacchetti Desktop (`package.json`, `package-lock.json`, `build_windows.ps1`, `build_linux.sh`, `.github/workflows/release.yml`):** spostati `typescript`, `@types/node` e `@types/express` in `devDependencies`; i pacchetti portabili Windows/Linux/macOS installano ora le sole dipendenze di produzione (`npm ci --omit=dev`), escludendo ~32 MB di file superflui (`tsconfig.json`, `package-lock.json` e `devDependencies`).
- **Cache CI/CD & GitHub Actions Node 24 (`.github/workflows/release.yml`):** aggiornate le action a `checkout@v6`, `setup-node@v6`, `setup-java@v5`, `upload-artifact@v7` e `download-artifact@v8`, abilitata la cache `npm` su tutti i job e la cache `gradle` su Android.
- **Fix Warning macOS, iOS & Android (`.github/workflows/release.yml`, `MainActivity.java`, `README.md`):** rinominato il pacchetto macOS in `Atlas-macOS-vX.Y.Z-arm64.dmg`, aggiunto `-destination 'generic/platform=iOS'` a `xcodebuild` e aggiornato `UtteranceProgressListener` (`@Deprecated` su `onError(String)` + `onError(String, int)`) in `MainActivity.java`.

## 3.16 Aggiornamenti Successivi (02/12/2026 — v2.0.2)
- **Pipeline CI/CD snella & Zero Warning Node 20 (`.github/workflows/release.yml`):** introdotto il job dedicato `lint` (`needs: [lint]` sui job desktop) eliminando il doppio `npm ci` su Windows/Linux/macOS, impostato `archive: false` su `actions/upload-artifact@v7` per evitare la doppia compressione degli artefatti e sostituito `softprops/action-gh-release@v2` con `gh release` nativo.
- **iOS in lockfile & Pulizia Android (`mobile_android/package.json`, `mobile_android/package-lock.json`, `gradle-wrapper.properties`, `build.gradle`, `app/build.gradle`):** aggiunto `@capacitor/ios` (`^8.6.3`) al lockfile di `mobile_android` (rimuovendo `continue-on-error: true` e l'installazione runtime), rimosso il blocco `flatDir` inutilizzato, aggiornato `rootProject.layout.buildDirectory` e ripristinato Gradle `8.14.3-bin.zip` compatibile con AGP `8.13.0`.

## 3.17 Aggiornamenti Successivi (02/12/2026 — v2.0.3)
- **Fix Download Artefatti & ZIP Windows POSIX (`.github/workflows/release.yml`, `build_windows.ps1`):** aggiunto `skip-decompress: true` su `actions/download-artifact@v8` nel job `release` (evitando la decompressione automatica di `Atlas-Windows-vX.Y.Z-x64.zip`) e sostituito `ZipFile::CreateFromDirectory` con `tar.exe -a -cf` in `build_windows.ps1` per generare archivi `.zip` con separatori `/` standard POSIX.
- **Verifica Pipeline CI/CD `v2.0.3`:** tutti e 7 i job (`lint`, Windows, Linux, Android, macOS `arm64`, iOS, `release`) completati con successo (`0` errori, `0` warning Node.js 20, cache npm/Gradle attive e 5/5 artefatti pubblicati correttamente su GitHub Releases).

## 3.18 Aggiornamenti Successivi (02/12/2026 — v2.0.4)
- **Spegnimento & Riavvio Reali (`server.ts`, `avvia_atlas.*`, `build_windows.ps1`, `build_linux.sh`, `.github/workflows/release.yml`):** implementato `gracefulExit()` in `server.ts` per `/api/shutdown` (uscita con codice `0`) e `/api/restart` (uscita con codice `75` quando avviato da launcher `ATLAS_MANAGED_RESTART=1`, oppure respawn staccato se eseguito direttamente), con loop di riavvio automatico in tutti i launcher locali e portabili (Windows, Linux, macOS).
- **URL di avvio in console (`server.ts`):** aggiornato il log di startup da `http://0.0.0.0:3000` a `http://localhost:3000` mantenendo invariato il bind su `0.0.0.0:3000`.

## 3.19 Aggiornamenti Successivi (02/12/2026 — v2.1.0)
- **Nuovo Job Installer Windows (`installer_windows.iss`, `build_windows_installer.ps1`, `build_windows.ps1`, `.github/workflows/release.yml`):** aggiunto il job `build-windows-installer` (`Build Windows (Installer .exe)`) basato su **Inno Setup 6** per generare `Atlas-Windows-vX.Y.Z-Setup.exe` con installazione per-utente in `%LOCALAPPDATA%\Programs\ATLAS` senza UAC (`PrivilegesRequired=lowest`), aggiornamento in-place preservando `.env` e `memoria_atlas.json`, e flag `-SkipZip` su `build_windows.ps1`.

## 3.20 Aggiornamenti Successivi (02/12/2026 — v2.2.0)
- **Installer Windows `.msi` (`installer_windows.wxs`, `build_windows_installer.ps1`, `.github/workflows/release.yml`):** esteso il job `build-windows-installer` (`Build Windows (Installer .exe / .msi)`) con **WiX Toolset** (`Scope="perUser"`, `LocalAppDataFolder\Programs\ATLAS`) per generare `Atlas-Windows-vX.Y.Z-Setup.msi` accanto a `Atlas-Windows-vX.Y.Z-Setup.exe`.
- **Pacchetti Linux `.deb` e `.rpm` (`build_linux_packages.sh`, `build_linux.sh`, `src/brain.ts`, `.github/workflows/release.yml`, `.gitignore`):** aggiunto il job `build-linux-packages` (`Build Linux (Pacchetti .deb / .rpm)`) che genera `Atlas-Linux-vX.Y.Z-amd64.deb` e `Atlas-Linux-vX.Y.Z-x86_64.rpm` (con `/usr/bin/atlas`, desktop entry e icone `hicolor`), e introdotto il supporto a `ATLAS_DATA_DIR` in `src/brain.ts` per salvare `.env` e `memoria_atlas.json` in `~/.config/atlas`.

## 3.21 Aggiornamenti Successivi (02/12/2026 — v2.2.1)
- **Fix WiX Toolset `5.0.2` & Compressione Linux (`.github/workflows/release.yml`, `build_windows_installer.ps1`, `build_linux_packages.sh`):** fissata la versione `5.0.2` di `wix` (risolvendo l'errore `WIX7015` della v7 sull'EULA OSMF) e velocizzata la compressione di `.deb` (`-Zxz -z2`) e `.rpm` (`_binary_payload w2T.xzdio`).
- **Unificazione Job Windows & Linux (`.github/workflows/release.yml`, `build_windows_installer.ps1`, `build_linux_packages.sh`):** uniti i due job Windows nell'unico job `build-windows` (`Build Windows (.zip / .exe / .msi)`) e i due job Linux nell'unico job `build-linux` (`Build Linux (.tar.gz / .deb / .rpm)`), con i nuovi flag `-SkipPrepare` e `--skip-prepare` per riutilizzare la cartella già preparata senza ripetere `npm ci --omit=dev`.

---

## 4. Prossimi Obiettivi Concordati
- Continuare l'aggiunta di eventuali nuove funzionalità richieste dall'utente.
- **Regola sulle build:** non rigenerare pacchetti locali in `dists/` dopo le modifiche; le distribuzioni ufficiali per tutte le piattaforme vengono compilate automaticamente su GitHub Actions al push di un nuovo tag SemVer (`vX.Y.Z`).
- **Versionamento Release (SemVer `MAJOR.MINOR.PATCH`):** ad ogni nuovo tag verrà determinato automaticamente l'incremento (`major`, `minor` o `patch`), chiedendo conferma all'utente in caso di dubbio (ultima release pubblicata: `v2.2.1`).
- **Porting Multipiattaforma (attivo su GitHub Actions):**
  - **Automazione Cloud Multipiattaforma (GitHub Actions):** ad ogni tag `vX.Y.Z` (o avvio manuale `workflow_dispatch`), [release.yml](.github/workflows/release.yml) compila automaticamente tutte e 5 le piattaforme su runner gratuiti (`windows-latest`, `ubuntu-latest`, `macos-latest`) e pubblica gli artefatti nella GitHub Release:
    - **Desktop Windows:** `Atlas-Windows-vX.Y.Z-x64.zip` portabile (`build_windows.ps1`) + `Atlas-Windows-vX.Y.Z-Setup.exe` e `Atlas-Windows-vX.Y.Z-Setup.msi` installer (`build_windows_installer.ps1` + `installer_windows.iss` / `installer_windows.wxs`).
    - **Desktop Linux:** `Atlas-Linux-vX.Y.Z-x64.tar.gz` portabile (`build_linux.sh`) + `Atlas-Linux-vX.Y.Z-amd64.deb` e `Atlas-Linux-vX.Y.Z-x86_64.rpm` (`build_linux_packages.sh`).
    - **Mobile Android:** `Atlas-vX.Y.Z.apk` (anche in locale con `build_android.ps1`).
    - **Mobile iOS:** supporto **PWA** integrato + `Atlas-iOS-unsigned-vX.Y.Z.ipa` via `macos-latest` (opzioni 100% gratuite, senza account Apple Developer a pagamento).
    - **Desktop macOS:** `Atlas-macOS-vX.Y.Z-arm64.dmg` via `macos-latest`.
