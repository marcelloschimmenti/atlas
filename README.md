# ATLAS — Stato del Progetto e Contesto

> **Istruzione per Antigravity su un nuovo PC:**  
> L'utente non è un programmatore e vuole costruire un assistente personale stile **ATLAS di Iron Man**, **100% gratuito** (solo API e strumenti senza costi), con istruzioni chiare passo passo. Leggi questo file per riprendere esattamente da dove abbiamo lasciato.

---

## 1. Architettura Attuale (`v3.3.0`)
Il progetto adotta un'architettura multipiattaforma unificata basata su **Tauri 2 (Rust)** + **Frontend modulare React 19 / TypeScript / Vite** con un unico backend condiviso privo di limiti CORS, affiancata dal fallback locale Node.js/Express e dal supporto sideloading iOS:

- `src-tauri/crates/atlas-core/` — **Backend unificato Rust condiviso** (zero limiti CORS, `28` unit test offline):
  - `src/types.rs` e `src/lib.rs`: schema dati e facciata thread-safe `AtlasCore` (inclusi `quick_ask`, `get_car_cards`, ricerca FTS5, backup `.atlasbak` e Google Cloud Sync).
  - `src/storage.rs` e `src/vault.rs`: persistenza transazionale su **SQLite WAL + indice FTS5** (`atlas.db`) con migrazione automatica dal vecchio `memoria_atlas.json`, esportazione/ripristino `.atlasbak` e **Vault cifrato AES-256-GCM** (`vault.enc` + Portachiavi OS su desktop) per proteggere API key e segreti OAuth separatamente dal database.
  - `src/cloud_sync.rs`: autenticazione **Google OAuth 2.0** (`pkce` loopback locale per Desktop e `device` flow per Mobile/Fire TV) e sincronizzazione **End-to-End Encrypted (E2EE)** su Google Drive (`appDataFolder`, file `atlas-sync-v1.atlasbak`).
  - `src/models.rs`: discovery live parallela dei modelli da **Google Gemini**, **Groq**, **OpenAI** e **Anthropic** con paginazione, filtro modelli non-chat e deprecati, cache di sessione e nessuna lista hardcoded di fallback.
  - `src/ai.rs`: streaming SSE nativo Rust multi-provider, ricerca web gratuita (DuckDuckGo HTML + fallback Wikipedia IT), parser `[AZIONE:...]` / `[RICERCA:...]` e sintesi vocale WAV **Gemini TTS** (`gemini-3.8-flash-lite-tts`).
  - `src/weather.rs`, `src/system.rs` e `src/notifications.rs`: Open-Meteo + reverse geocoding (Nominatim/BigDataCloud), telemetria hardware `sysinfo` + profilo dispositivo (`desktop`, `smartphone`, `tablet`, `fire_tv`, `smart_tv`, `car`) con catalogo/avvio app (`avvia_app`) e registro notifiche/log.
- `src-tauri/crates/atlas-ffi/` — **Bridge C-ABI nativo (`atlas_ffi.h` / `libatlas_ffi.so` / `libatlas_ffi.a`)**: espone `AtlasCore` tramite puntatori sicuri `extern "C"` (2 unit test offline) per alimentare **Android Auto (JNI)** e **Amazon Vega OS / Kepler (C++17)**.
- `src-tauri/` — **Shell Nativa Tauri 2**: finestra desktop nativa con tema scuro `#04090f`, minimizzazione automatica nella **System Tray** (`Mostra / Nascondi ATLAS`, `Esci da ATLAS`), **scorciatoia globale da tastiera opzionale** (`CommandOrControl+Shift+Space`, disattivata di default in `capabilities/desktop.json`), bridge JNI integrato per **Android Auto** (`jni` in `libatlas_tauri_lib.so`) e predisposizione Android/Fire TV (`android-firetv/patch-android-manifest.mjs`, `MainActivity.kt` con gestione `WindowInsetsCompat`, bridge `getDeviceInfo`/`getInstalledApps`/`launchApp`, permessi/voce/GPS/batteria).
- `frontend/` — **Frontend HUD React 19 + TypeScript + Vite (`56` moduli bundlati)**:
  - `src/core/`: astrazione `AtlasTransport` con auto-rilevamento `TauriTransport` (IPC Rust) → `VegaTransport` (bridge Kepler) → `HttpTransport` (Express), registro dinamico `PluginRegistry` (`sidebar` / `modal` / `view`) e motore di navigazione spaziale **Modalità TV 10-foot D-pad** (`tvNavigation.ts` con auto-rilevamento Fire TV / Android TV / Vega OS).
  - `src/ui/`: `App.tsx`, `Topbar.tsx` (Notifiche log, menu dinamico widget/plugin e menu `☰` con `Memoria & Backup`, toggle `Modalità TV` e `Scorciatoia globale`), `HoloOrb.tsx`, `ChatPanel.tsx` (animazione olografica di attesa e accesso alla modale Appunti), `DraggableModal.tsx` (modali desktop trascinabili), plugin built-in (`annotationsPlugin` modale **Appunti** per-chat, `systemPlugin` modale **SISTEMA & DISPOSITIVO** con launcher app, `weatherPlugin` con icona GPS Outline Minimal) e modali (`StorageModal`, `AppearanceModal`, `VoicesModal`, `SavedChatsModal`, `ApiKeysModal`, `ShutdownModal`).
- `integrations/android-auto/` — Modulo **Android Auto** (`CarAppService` con `minCarApiLevel=1`, `AtlasCarScreen` con `ListTemplate`/`MessageTemplate`, bridge Kotlin `AtlasCoreBridge.kt` su `libatlas_tauri_lib.so` / `libatlas_ffi.so`, shim JNI `atlas_jni.c`, `automotive_app_desc.xml`).
- `integrations/vega-os/` — Kit **Amazon Vega OS (Kepler)** per i nuovi dispositivi Amazon Fire TV senza Android (`AtlasVegaTurboModule.h` / `.cpp` C++17 RAII su `libatlas_ffi.a`, `manifest.toml` e guida `README.md`).
- `server.ts` & `src/brain.ts` — Fallback locale **Node.js 22+ / Express / TypeScript** (`http://localhost:3000`) che serve automaticamente il bundle `static/dist/index.html` (o `templates/index.html` come fallback), condivide in tempo reale lo stesso `atlas.db` (via **`node:sqlite`**, WAL + FTS5) e `vault.enc` dell'app Tauri ed espone le API REST/SSE (inclusi ricerca memoria, `.atlasbak` e Google Cloud Sync).
- `templates/index.html`, `static/` & `mobile_android/` — Asset HUD condivisi (`style.css`, icone Nebulosa), layer PWA e progetto Capacitor iOS per la build `.ipa` non firmata.
- `.github/workflows/tauri-check.yml` & `.github/workflows/release.yml` — Verifica continua parallela su `main` (`lint`, build duale Express/Tauri, dry-run Fire TV/Auto e `30` unit test Rust su Linux e Windows) e pipeline release multipiattaforma con upload diretto sulla GitHub Release su tag `v*.*.*`.
- `atlas.db` & `vault.enc` — Archiviano in locale fatti a lungo termine (`fatti`), cronologia recente, `chat_salvate`, preferenze HUD e segreti cifrati (con migrazione automatica dal vecchio `memoria_atlas.json`, esclusi da Git).

---

## 2. Funzionalità Già Implementate e Verificate
1. **Desktop Nativo, System Tray & Scorciatoia Opzionale (Tauri 2):**
   - Finestra desktop nativa con icona nella **System Tray** (clic sinistro per mostrare/nascondere, menu tray per uscita reale, chiusura finestra minimizzata in tray).
   - **Scorciatoia globale opzionale** (`Ctrl+Shift+Spazio` / `CommandOrControl+Shift+Space`), disattivata di default e attivabile/disattivabile dal menu `☰` su desktop.
2. **Cervello & Sync Live Multi-Provider (Gemini, Groq, ChatGPT, Claude):**
   - Unico backend Rust `atlas-core` senza limiti CORS su tutte le piattaforme (con fallback Express in dev browser).
   - **Sincronizzazione live reale dei modelli** ad ogni avvio e salvataggio delle API Key senza liste hardcoded di fallback, con filtro automatico di modelli non-chat e deprecati e reset pulito dello stato UI.
   - Streaming in tempo reale (`atlas://chat-stream` su Tauri IPC / SSE su HTTP), ricerca web gratuita (DuckDuckGo HTML + fallback Wikipedia IT) con link alle fonti, toggle **Rapido**/**Profondo**, memoria persistente (`[AZIONE:MEMORIZZA:...]`, `[AZIONE:IMPOSTA_NOME:...]`, `[AZIONE:STATO_PC]`, `[AZIONE:METEO:...]`) e sintesi vocale **Gemini TTS** (`Kore`, `Zephyr`, `Charon`, `Fenrir`, `Puck`) con fallback `speechSynthesis`.
3. **Interfaccia HUD Modulare (`PluginRegistry`), Notifiche & Meteo Open-Meteo:**
   - Architettura a plugin estensibile in `frontend/src/core/pluginRegistry.ts` per aggiungere nuove viste, widget sidebar e modali trascinabili senza modificare il core applicativo.
   - Centro notifiche/log in topbar (`#btn-notifications`) con avviso automatico offline e contatori errori/avvisi.
   - Widget **Meteo Locale** con Open-Meteo + previsioni 3 giorni + autocomplete + reverse geocoding GPS (Nominatim/BigDataCloud), **Diagnostica Sistema** (`sysinfo`), modale **Appunti** legati alle singole chat, animazione olografica di attesa in chat e modale **Aspetto** (`Chiaro`/`Scuro`/`Sistema`, 5 layout, 5 colori, 5 preset font).
4. **Supporto Smart TV (Fire TV / Android TV / Vega OS) & Android Auto:**
   - **Modalità TV (10-foot)** con navigazione spaziale telecomando **D-pad** e attivazione automatica su Fire Stick / Fire TV / Android TV / Amazon Vega OS.
   - **Android Auto** tramite `CarAppService` nativo condiviso con la memoria locale del dispositivo.
5. **Storage SQLite, Vault Cifrato, Backup `.atlasbak` & Google Drive Sync E2EE (`☰ → Memoria & Backup`):**
   - Archiviazione locale transazionale su **SQLite (WAL + FTS5)** con separazione delle chiavi API e token OAuth nel **Vault AES-256-GCM** (integrato con Portachiavi OS su desktop).
   - Ricerca full-text istantanea in annotazioni e chat salvate, esportazione/ripristino portatile `.atlasbak` (PBKDF2-SHA256 + AES-256-GCM) e sincronizzazione cloud cifrata **End-to-End** nella cartella privata `appDataFolder` di **Google Drive** (via OAuth 2.0 PKCE su Desktop o Device Flow su Mobile/TV).

---

## 3. Avvio, Sviluppo e Test
- **Prerequisiti:** **Node.js 22+** (`npm`) per il frontend/server Express; per compilare localmente la shell nativa desktop/Android è necessaria la toolchain **Rust** (`rustup` + build tools C++/Android NDK). Tutte le build ufficiali e i test Rust girano comunque automaticamente su GitHub Actions ad ogni push su `main`.
- **Configurazione chiavi API:** al primo avvio (o da `☰ → Chiavi`), inserire la chiave Google Gemini e/o quelle opzionali (Groq, OpenAI, Anthropic); vengono salvate nel **Vault cifrato locale** (`vault.enc` / Portachiavi OS, mai in chiaro nel database) e sincronizzate su Drive solo con passphrase E2EE di almeno 8 caratteri.
- **Avvio rapido server web (fallback Node/Express):** doppio clic su `avvia_atlas.bat` (Windows), `.\avvia_atlas.ps1` (PowerShell) oppure `./avvia_atlas.sh` (Linux/macOS), oppure `npm run dev`.
- **Comandi principali di sviluppo e verifica:**
  - `npm install` e `npm --prefix frontend install` — installano le dipendenze root e del frontend React 19 + Vite + Tauri CLI.
  - `npm run dev:ui` — avvia Vite HMR in sviluppo (`http://localhost:5173`) con proxy verso `server.ts`.
  - `npm run build:ui` / `npm run build:ui:tauri` — compila il bundle React 19 per Express (`static/dist/`) e per Tauri (`frontend/dist/`).
  - `npm run lint` / `npm run lint:ui` — verifica statica TypeScript (`tsc --noEmit`) su backend Node e frontend React.
  - `npm run tauri:dev` / `npm run tauri:build` — avvia o compila localmente la finestra nativa Tauri 2 dalla root del repository.
  - `node src-tauri/android-firetv/patch-android-manifest.mjs --check` — verifica dry-run dell'integrazione Leanback Fire TV e Android Auto.
  - `cargo test --manifest-path src-tauri/Cargo.toml --workspace` — esegue tutti gli unit test Rust (`atlas-core` + `atlas-ffi`).
- **Cartelle e segreti da non committare su Git:** `node_modules/`, `frontend/node_modules/`, `frontend/dist/`, `static/dist/`, `src-tauri/target/`, `src-tauri/gen/`, `dist/`, `dists/`, `logs/`, `.env`, `memoria_atlas.json*`, `atlas.db*`, `vault.enc`, `.atlas_device.key`, `*.atlasbak`, `*.jks`, `*.keystore`.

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

## 3.22 Aggiornamenti Successivi (02–03/12/2026 — v3.0.0: Architettura Unificata React 19 + Tauri 2 + Rust Core, Fire TV, Android Auto & Amazon Vega OS)
- **Modali HUD, Widget Dinamici & Sync Modelli Reale (`frontend/`, `src/brain.ts`, `server.ts`):** introdotte le modali trascinabili, il menu dinamico widget/plugin in topbar, la modale unificata Meteo+Previsioni, il centro notifiche dei log e la sincronizzazione live dei modelli ad ogni avvio/salvataggio senza fallback hardcoded e con filtraggio dei modelli deprecati o non testuali.
- **Fase 1 — Frontend Modulare React 19 + TypeScript + Vite (`frontend/`):** migrata l'interfaccia HUD a React 19 con `PluginRegistry` (`sidebar`/`modal`/`view`), `AtlasTransport`, `HttpTransport` e navigazione 10-foot **Modalità TV D-pad** (`tvNavigation.ts` + `tv.css`), preservando `templates/index.html` per il fallback legacy e iOS.
- **Fase 2 — Backend Unificato Rust (`atlas-core`) & Shell Nativa Tauri 2 (`src-tauri/`):** creato il crate Rust condiviso `atlas-core` (AI multi-provider SSE, ricerca web, meteo, diagnostica `sysinfo`, memoria atomica e Gemini TTS senza limiti CORS, con 15 unit test), affiancato alla shell Tauri 2 (`TauriTransport`) dotata di finestra nativa, **System Tray** e **scorciatoia globale opzionale** (`capabilities/desktop.json`).
- **Fase 3 — FFI C-ABI (`atlas-ffi`), Android / Fire TV, Android Auto & Amazon Vega OS:** creato il bridge C-ABI `atlas-ffi` (`atlas_ffi.h`, 2 unit test), lo script post-init `patch-android-manifest.mjs` per Fire TV Leanback e Android Auto, il modulo Kotlin `CarAppService` (`integrations/android-auto/`), il trasporto/bridge C++17 per Amazon Vega OS / Kepler (`integrations/vega-os/`, `VegaTransport`) e le pipeline aggiornate `.github/workflows/tauri-check.yml` e `.github/workflows/release.yml` (verificate 7/7 verdi con pubblicazione del tag `v3.0.0`).

## 3.23 Aggiornamenti Successivi (04/12/2026 — v3.0.1: Fix Bootstrap, Quota Gemini & Cache Meteo GPS)
- **Fix loop bootstrap & stato iniziale AI (`frontend/src/ui/App.tsx`):** stabilizzato `refreshWeather` tramite ref (`weatherRefreshingRef`, `weatherGpsRef`, `refreshWeatherRef`) per impedire il re-trigger ciclico del `useEffect` di avvio che esauriva la quota `Read API requests` di Google Gemini, e introdotto `aiStatusChecked` per evitare il falso stato `Chiavi API` prima del completamento della sincronizzazione iniziale.
- **Cache coordinate GPS per frazioni locali (`src-tauri/crates/atlas-core/src/weather.rs`, `src/brain.ts`):** sostituita la cache solo-nome della località GPS con la cache completa `(lat, lon, nome)` (`ultima_posizione_gps` / `ultimaPosizioneGps`), eliminando i falsi avvisi meteo quando Open-Meteo Geocoding non riconosce frazioni risolte via reverse geocoding.
- **Cooldown anti-raffica modelli (`src-tauri/crates/atlas-core/src/models.rs`, `src/brain.ts`):** aggiunto cooldown di `15s` su `force_refresh` a firma chiavi invariata e stato `ai_online`, evitando doppie richieste a Gemini in React `StrictMode` pur mantenendo l'azzeramento immediato della cache al cambio chiavi.

## 3.24 Aggiornamenti Successivi (04/12/2026 — v3.0.2: Icona Adattiva & Permessi Sensori Android)
- **Icona adattiva ATLAS su Android (`src-tauri/android-firetv/patch-android-manifest.mjs`):** integrata nella fase post-init di Tauri Android la copia automatica delle icone Nebulosa (`mipmap-mdpi` → `mipmap-xxxhdpi`), dei descriptor adattivi `mipmap-anydpi-v26/ic_launcher*.xml` e dello sfondo `#050a14` (`values/ic_launcher_background.xml`), rimuovendo i residui dell'icona predefinita di Tauri.
- **Permessi sensori & bridge nativo Android (`src-tauri/android-firetv/MainActivity.kt`, `patch-android-manifest.mjs`, `frontend/src/ui/App.tsx`, `frontend/src/ui/components/ChatPanel.tsx`):** dichiarati nel manifest Android `ACCESS_COARSE_LOCATION`, `ACCESS_FINE_LOCATION`, `RECORD_AUDIO`, `MODIFY_AUDIO_SETTINGS`, feature hardware opzionali (`required="false"` per compatibilità Fire TV) e `<queries>` per `TTS_SERVICE` / `RecognitionService`; aggiunto il bridge Kotlin `window.AtlasAndroid` su `TauriActivity` per dettatura vocale nativa con richiesta permesso microfono runtime, fallback GPS `LocationManager` e lettura reale della batteria.

## 3.25 Aggiornamenti Successivi (04/12/2026 — v3.1.0: SQLite + Vault Cifrato, Backup `.atlasbak`, Google Drive Sync E2EE & Ottimizzazione CI/CD)
- **Step 1 — Persistenza SQLite WAL + FTS5 & Vault AES-256-GCM (`src-tauri/crates/atlas-core/src/{storage,vault,types,lib}.rs`, `src-tauri/src/lib.rs`, `src/brain.ts`, `server.ts`):**
  - Migrata la memoria persistente di ATLAS su **SQLite** (`atlas.db` con `journal_mode=WAL` e indici full-text **FTS5** `fatti_fts` / `chat_fts`) con importazione automatica e backup di sicurezza (`.migrated.bak`) dal precedente `memoria_atlas.json`.
  - Isolate API key e segreti nel **Vault cifrato AES-256-GCM** (`vault.enc` + chiave dispositivo `.atlas_device.key` o Portachiavi OS tramite feature `os-keyring` abilitata su desktop).
  - Introdotto il formato di esportazione/ripristino **`.atlasbak`** con cifratura opzionale PBKDF2-HMAC-SHA256 (`210.000` iterazioni) + AES-256-GCM e blocco sicurezza che richiede una passphrase di almeno 8 caratteri per includere le chiavi API.
- **Step 2 — Google OAuth 2.0 & Sync Google Drive `appDataFolder` E2EE (`src-tauri/crates/atlas-core/src/cloud_sync.rs`, `src/brain.ts`, `server.ts`, `frontend/src/core/*`):**
  - Implementato il flusso **OAuth 2.0 PKCE (S256)** con listener loopback locale `127.0.0.1:0` per Desktop/Browser e il flusso **Device Flow** per Android, iOS e Fire TV, salvando il refresh token esclusivamente nel Vault cifrato.
  - Aggiunta la sincronizzazione `sync` (merge + upload), `push` e `pull` sullo snapshot `atlas-sync-v1.atlasbak` nella cartella privata `appDataFolder` di Google Drive; le chiavi API vengono incluse nel sync solo con passphrase E2EE (`>= 8` caratteri).
- **Modale Unificata `☰ → Memoria & Backup` (`frontend/src/ui/modals/StorageModal.tsx`, `Topbar.tsx`, `App.tsx`, `static/style.css`):** aggiunta la modale scorrevole (`.storage-modal-card`) con stato archivio/sicurezza locale, configurazione e sync Google Drive E2EE, ricerca FTS5 istantanea in note/chat ed export/import `.atlasbak`.
- **Ottimizzazione Pipeline CI/CD & Profilo Release (`.github/workflows/release.yml`, `.github/workflows/tauri-check.yml`, `src-tauri/Cargo.toml`):**
  - Limitata la build Android ai due target ARM reali (`aarch64-linux-android` e `armv7-linux-androideabi`), riusando NDK/SDK preinstallati ed eliminando la doppia build frontend e l'upload della cache Gradle su tag.
  - Condivisa la cache Rust (`shared-key: "atlas-rust"`, lettura su tag senza upload superflui) e `npm` su tutti i job, parallelizzati `frontend-check` e `tauri-check`, rimosso il `cargo check` ridondante prima di `cargo test`, aggiunti `--no-install-recommends`, `concurrency` e `[profile.release] strip = true`.

## 3.26 Aggiornamenti Successivi (04–05/12/2026 — v3.1.1: Stop TTS Automatico, Icone Azioni Chat, Fix Proxy `tauri:dev`, Condivisione Real-Time `atlas.db` & Bridge Android Auto)
- **Lettura vocale esclusivamente manuale (`frontend/src/ui/App.tsx`):** rimossa la pronuncia automatica (`speakText`) al termine delle risposte in chat; l'ascolto avviene solo su richiesta tramite la voce **Ascolta** nel menu contestuale della risposta (`⋯`) o la prova voce in **Voci**, con reset immediato del nucleo olografico al termine dello stream.
- **Icone Outline Minimal allineate al tema (`frontend/src/ui/icons.tsx`, `ChatPanel.tsx`, `static/style.css`):** sostituite le emoji residue e aggiunte le icone vettoriali monocromatiche `currentColor` (`IconThumbUp`, `IconThumbDown`, `IconRefresh`, `IconCopy`, `IconCheck`, `IconEdit`, `IconMoreHorizontal`, `IconBranch`, `IconSpeaker`, `IconNotes`, `IconMail`, `IconLink`, `IconDownload`, `IconPrinter`) su tutte le azioni e voci del menu contestuale dei messaggi, adattate dinamicamente a tutti i temi e colori.
- **Fix errori proxy Vite in `tauri:dev` (`frontend/vite.config.ts`):** aggiunto il plugin `serveLocalStaticAssets` per servire `/manifest.json` e `/static/*` da disco senza dipendere dal server Express `:3000` e disattivato il proxy `/api` quando Vite è avviato per Tauri.
- **Condivisione real-time `atlas.db` + chiavi API tra App nativa e WebApp (`src-tauri/crates/atlas-core/src/{vault,storage}.rs`, `src/brain.ts`):** allineata `DATA_DIR` di Express alla directory utente Tauri (`com.atlas.assistant`), migrato `src/brain.ts` su **`node:sqlite`** (`atlas.db` WAL + FTS5 + `kv_meta`), sincronizzata la chiave master AES-256-GCM con `.atlas_device.key`, aggiunto `PRAGMA busy_timeout = 5000` e introdotta l'invalidazione cache basata su file-stamp (`StorageStamp`), verificata con nuovi unit test (`test_vault_chiave_file_condivisa`, `test_condivisione_realtime_tra_due_store`).
- **Fix manifest & bridge JNI Android Auto nell'APK (`src-tauri/android-firetv/patch-android-manifest.mjs`, `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs`, `integrations/android-auto/kotlin/.../AtlasCoreBridge.kt`):** aggiunto `androidx.car.app.minCarApiLevel=1` e icona/etichetta sul servizio `AtlasCarAppService`, e integrati gli entry-point JNI (`jni = "0.21"`) direttamente in `libatlas_tauri_lib.so` (caricata per prima da `AtlasCoreBridge`).

## 3.27 Aggiornamenti Successivi (05/12/2026 — v3.2.0: Appunti per Singola Chat in Modale, Safe-Area Mobile & Animazione di Attesa Chat)
- **Appunti legati alle singole chat (`src-tauri/crates/atlas-core/src/{types,storage,lib,cloud_sync}.rs`, `src/brain.ts`, `frontend/src/core/{types,constants}.ts`):**
  - Rinominato **Annotazioni → Appunti** in tutta l'interfaccia, nei backup/sync e nella ricerca FTS5 (`chat_fts`).
  - Aggiunto `appunti` su `ChatSalvata` e la colonna SQLite `chat_salvate.appunti_json` con migrazione automatica in-place senza perdita di dati.
  - All'avvio di una nuova chat (`nuova_chat`), gli appunti correnti vengono archiviati nella chat appena chiusa e l'elenco attivo si svuota; al caricamento di una chat salvata (`apri_chat_salvata`), gli appunti associati vengono ripristinati e sincronizzati in tempo reale tra `atlas-core` e `src/brain.ts` (verificato anche nei test Rust e `node:sqlite`).
- **Modale dedicata Appunti nella finestra chat (`frontend/src/ui/plugins/annotationsPlugin.tsx`, `ChatPanel.tsx`, `App.tsx`, `SavedChatsModal.tsx`, `StorageModal.tsx`, `static/style.css`):** convertito il plugin `annotationsPlugin` da sidebar a `slot: "modal"` (`APPUNTI`) con form inline di inserimento, aggiunto il pulsante `#btn-chat-notes` con badge contatore (`.chat-notes-badge`) nella barra della chat e adattato il layout della griglia principale con `.hud-grid.no-sidebar`.
- **Fix sovrapposizione topbar e barre di sistema su dispositivi mobili (`src-tauri/android-firetv/{MainActivity.kt,patch-android-manifest.mjs}`, `frontend/index.html`, `templates/index.html`, `static/style.css`):**
  - Integrata in `MainActivity.kt` la gestione nativa `WindowInsetsCompat` (`systemBars()`, `displayCutout()`, `ime()`) su `android.R.id.content` con `WindowInsetsCompat.CONSUMED` e sfondo HUD `#04090f`, evitando la sovrapposizione su Android 15 edge-to-edge e il doppio padding (con verifica automatica in `patch-android-manifest.mjs --check`).
  - Aggiunto `viewport-fit=cover` nei meta viewport (preservando intatti tutti i segnaposto del template) e regole `env(safe-area-inset-*)` su `.topbar`, `.hud-grid` mobile e `.notif-dropdown` per iOS/PWA e browser mobili.
- **Animazione olografica di attesa in chat (`frontend/src/core/types.ts`, `frontend/src/ui/App.tsx`, `ChatPanel.tsx`, `static/style.css`):** sostituito il balloon vuoto mostrato dopo l'invio del prompt con l'indicatore animato `.msg.atlas.msg-thinking` (mini-orb rotante, 5 barre equalizzate e stato streaming live `streamStatus`, coerente con tutte le palette colore e Dark/Light mode), nascondendo orario e icone azione (`.msg-footer`) fino al completamento della risposta.

## 3.28 Aggiornamenti Successivi (07/12/2026 — v3.2.1: Fix Colori Tema Chiaro, Barre di Sistema Android & Altezza Chat Mobile)
- **Correzione completa colori e contrasti in Tema Chiaro (`static/style.css`):**
  - Introdotta la variabile `--border` in `:root` con override dedicato in `body.mode-light` (`rgba(15, 23, 42, 0.14)`).
  - Corretti gli sfondi scuri e i contrasti nella modale **Memoria & Backup** (`.storage-section`, `.storage-stat-item`, `.storage-hit-item`, `.storage-hit-kind`, input/select) e nella sezione **Sincronizzazione Cloud** (`.cloud-status-pill`, `.cloud-guide`, `.cloud-auth-box`, `.cloud-connected-panel`, `.cloud-code-box`).
  - Allineati i selettori dei messaggi chat nel tema chiaro a `.msg.atlas` / `.msg.user`, migliorato il contrasto di pulsanti primari/badge/danger (`.send-btn`, `.small-btn.primary-mini`, `.chat-notes-badge`, `.ctrl-btn.primary`, `.ctrl-btn.btn-danger`), tag notifiche e bordi input nella modale **Appunti**.
- **Sincronizzazione dinamica barre di sistema Android (`src-tauri/android-firetv/MainActivity.kt`, `frontend/src/ui/App.tsx`):** aggiunto `setSystemBarsTheme(isLight, bgHex)` sul bridge `window.AtlasAndroid` e aggiornamento automatico di `<meta name="theme-color">` al cambio tra tema chiaro/scuro e palette colori.
- **Altezza a pieno schermo chat su mobile & fix clipping (`static/style.css`):** esteso `#root` a `100dvh` in layout flex con `.hud-grid` (`grid-template-rows: auto minmax(0, 1fr)`), `.right-col` (`flex: 1 1 auto; min-height: 0`) e `.chat-card` (`height: 100%; min-height: 220px` al posto di `55vh`), aggiungendo `flex-shrink: 0` su `.msg` per prevenire la compressione verticale dei messaggi e dell'animazione `.msg.atlas.msg-thinking`.

## 3.29 Aggiornamenti Successivi (07/12/2026 — v3.3.0: Fase 1 System Agent — Profilo Dispositivo, Catalogo/Avvio App & Upload Diretto Release)
- **Consapevolezza del dispositivo, profilo hardware/OS & catalogo app (`src-tauri/crates/atlas-core/src/{types,system,ai,lib}.rs`, `src-tauri/src/lib.rs`, `src/brain.ts`, `server.ts`):**
  - Introdotti `DeviceProfile`, `DeviceContextOverride`, `InstalledApp` e `LaunchAppResponse` per riconoscere automaticamente il tipo di dispositivo (`desktop`, `smartphone`, `tablet`, `fire_tv`, `smart_tv`, `car`), modello CPU e core, OS e versione, architettura, RAM/disco e indicizzare le applicazioni di sistema e installate (Menu Start Windows `.lnk` + utility di sistema, `.desktop` Linux, `.app` macOS, `PackageManager` Android/Fire TV).
  - Iniettata la sezione `DISPOSITIVO E SISTEMA ATTUALE` nel prompt di ATLAS con stile di risposta adattivo per dispositivo (inclusa la guida in Android Auto tramite contesto JNI `"car"`), ed estese le azioni `[AZIONE:APRI_APP:...]` e `[AZIONE:INFO_SISTEMA]` / `[AZIONE:STATO_PC]`, oltre ai nuovi endpoint `/api/device`, `/api/device/context`, `/api/apps/launch` e ai comandi Tauri `get_device_profile`, `sync_device_context`, `launch_app`.
- **Bridge nativo Android/Fire TV & Manifest (`src-tauri/android-firetv/{MainActivity.kt,patch-android-manifest.mjs}`):** aggiunti `getDeviceInfo()`, `getInstalledApps()` e `launchApp(query)` su `window.AtlasAndroid`, dichiarato `QUERY_ALL_PACKAGES` e l'intent launcher in `<queries>` (verificati in `--check`).
- **UI Modale Sistema, Launcher App & Icona GPS SVG (`frontend/src/core/*`, `frontend/src/ui/{App.tsx,icons.tsx,plugins/systemPlugin.tsx,plugins/weatherPlugin.tsx}`, `static/style.css`):**
  - Arricchita la modale **SISTEMA & DISPOSITIVO** (`systemPlugin.tsx`) con badge tipo dispositivo, specifiche CPU/OS/host ed elenco ricercabile delle applicazioni con pulsante di reset rapido (`.device-apps-clear-btn`) e pulsante **Apri**; aggiunta l'esecuzione automatica in `App.tsx` per le azioni `APRI_APP:` su Android e `APRI_URL:`.
  - Sostituita l'emoji `📍` nell'intestazione della modale Meteo con l'icona vettoriale `IconMapPin` allineata allo stile Outline Minimal del tema.
- **Fix Pipeline Release CI/CD (`.github/workflows/release.yml`):** eliminati `actions/upload-artifact` e `actions/download-artifact` caricando gli asset compilati direttamente sulla bozza GitHub Release (`gh release upload`) e liberando gli artefatti obsoleti nel job `lint`, evitando il limite da 500 MB degli Actions Artifacts.

---

## 4. Prossimi Obiettivi Concordati
- **Roadmap Upgrade "ATLAS System Agent" (fasi successive alla Fase 1 completata in `v3.3.0`):**
  - **Fase 2 — Integrazione Google Workspace:** Google Calendar (lettura/creazione/modifica eventi), Google Tasks (liste attività e promemoria) e Gmail (lettura/riassunto e bozze) tramite OAuth 2.0 già presente, con anteprima e conferma esplicita in chat per azioni di scrittura/invio.
  - **Fase 3 — Continuità Cross-Device automatica:** UUID sessione, auto-sync E2EE su Google Drive (`appDataFolder`) di chat attiva + appunti e banner di handoff PC ↔ Smartphone.
  - **Fase 4 — Consapevolezza Contesto/Abitudini, Notifiche Native & Motore Proattivo:** notifiche OS native Desktop/Android/PWA e alert proattivi (es. meteo anticipato rispetto ad eventi in calendario, briefing mattutino).
  - **Fase 5 — ATLAS Agente Integrato nel Sistema:** autostart desktop + overlay scorciatoia, ruolo assistente Android (`ACTION_ASSIST`), Quick Settings Tile Android e schede proattive Android Auto.
- **Regola sulle build:** non rigenerare pacchetti locali in `dists/` dopo le modifiche; le distribuzioni ufficiali per tutte le piattaforme vengono compilate automaticamente su GitHub Actions al push di un nuovo tag SemVer (`vX.Y.Z`).
- **Versionamento Release (SemVer `MAJOR.MINOR.PATCH`):** ad ogni nuovo tag verrà determinato automaticamente l'incremento (`major`, `minor` o `patch`), chiedendo conferma all'utente in caso di dubbio (ultima release pubblicata: `v3.3.0`).
- **Porting Multipiattaforma Tauri 2 + FFI (attivo su GitHub Actions):**
  - **Verifica continua (`main`):** ad ogni push o PR su `main`, [tauri-check.yml](.github/workflows/tauri-check.yml) verifica in parallelo TypeScript, build Vite duale, dry-run Fire TV/Auto e tutti i `30` unit test Rust (`28` in `atlas-core` + `2` in `atlas-ffi`) su Linux e Windows.
  - **Release Cloud Multipiattaforma:** ad ogni tag `vX.Y.Z` (o avvio manuale `workflow_dispatch`), [release.yml](.github/workflows/release.yml) compila automaticamente e pubblica nella GitHub Release:
    - **Desktop Windows (Tauri 2):** `Atlas-Windows-vX.Y.Z-Setup.exe` (NSIS) e `Atlas-Windows-vX.Y.Z-Setup.msi` (WiX).
    - **Desktop Linux (Tauri 2):** `Atlas-Linux-vX.Y.Z-amd64.deb`, `Atlas-Linux-vX.Y.Z-x86_64.rpm` e `Atlas-Linux-vX.Y.Z-x86_64.AppImage`.
    - **Desktop macOS (Tauri 2):** `Atlas-macOS-vX.Y.Z-arm64.dmg`.
    - **Mobile Android + Fire TV (Leanback) + Android Auto:** `Atlas-Android-FireTV-Auto-vX.Y.Z.apk` firmato con i GitHub Secrets.
    - **Amazon Vega OS / Kepler (nuovi dispositivi Fire TV):** `Atlas-VegaOS-Kit-vX.Y.Z.tar.gz` (`libatlas_ffi.a` ARM64 + header C + bridge C++17 + bundle UI `frontend/dist`).
    - **Mobile iOS:** supporto **PWA** integrato + `Atlas-iOS-unsigned-vX.Y.Z.ipa` via `macos-latest` (opzioni 100% gratuite, senza account Apple Developer a pagamento).
