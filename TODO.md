# ATLAS — Spunti e idee per espandere/migliorare

## 1. Nuove funzionalità

- [x] (Completato in `v3.9.0` — Fase 7) Controllo multimediale e di sistema avanzato, come regolare volume, luminosità o gestire file e screenshot locali su comando _(controlli media/volume/luminosità, blocco/sospensione con conferma, cattura screenshot + analisi Vision AI e ricerca/lettura/riassunto/rinomina/spostamento file locali in whitelist protetta)_
- [x] (Completato in `v3.8.0` — Fase 6) Briefing mattutino proattivo che incroci meteo, impegni del giorno ed email urgenti _(con classificazione locale email urgenti, mittenti prioritari, incrocio meteo × agenda, "Ascolta Briefing" e refresh periodico configurabile)_
- [x] (Completato in `v3.11.0` — Fase 9) Integrazione con la domotica per controllare luci e dispositivi di casa _(modulo `smarthome.rs` + parità Node/Express, Home Assistant REST API con token nel Vault, connettori LAN Shelly/Philips Hue/WLED/Tasmota/Webhook, scene multi-step, widget HUD "Casa & Domotica" con schedulazione periodica configurabile, conferma esplicita per serrature/allarmi e tag `[AZIONE:DOMOTICA]` / `[AZIONE:DOMOTICA_SCENA]`)_
- [x] (Completato in `v3.10.0` — Fase 8) Accesso diretto a Google Drive e OneDrive per cercare, leggere e riassumere documenti al volo _(ricerca e lettura documenti `.docx`/`.pdf`/Google Docs/Sheets, tab Documenti in Workspace, riassunto AI, salvataggio negli Appunti e tag `[AZIONE:CLOUD_CERCA]`/`[AZIONE:CLOUD_LEGGI]`)_
- [x] (Completato — Fase 11) Interazione vocale fluida con attivazione a parola chiave, così da non dover necessariamente usare la tastiera per interpellare ATLAS.
- [x] (Completato — Fase 13) Integrazione con la messaggistica istantanea, come WhatsApp o Telegram, per consentire ad ATLAS di leggere e inviare risposte rapide.
- [x] (Completato — Fase 12) Aggiunta di routine automatiche basate su orari o posizione.
- [x] (Completato — Fase 11) Possibilità di analizzare documenti cartacei o oggetti tramite la webcam del PC o la fotocamera dello smartphone
- [x] (Completato — Fase 12) Routine automatiche contestuali configurabili con apposito pannello di gestione che consentano di segiure una o più azioni in modo automatico al verificarsi di determinati eventi o condizioni (es. "Modalità Lavoro" che con un solo comando apre le app che più utilizzate, silenzi le notifiche e prepari l'ambiente)
- [x] (Completato — Fase 11) Gestione intelligente degli appunti che permetta di riassumere, tradurre o estrarre dati al volo da qualsiasi testo o codice che si è appena copiato
- [x] (Completato — Fase 11) Aggiunta di una modalità di ascolto continuo con parola di attivazione
- [x] (Completato — Fase 14) Monitoraggio di script locali o repository Git
- [x] (Completato — Fase 11) Analisi visiva contestuale dello schermo: lettura al volo di messaggi d'errore nel codice o tabelle complesse e proposizione di soluzioni
- [x] (Completato — Fase 13) Memoria semantica trasversale capace di incrociare email, file locali e appunti per rispondere a domande articolate sui progetti
- [x] (Completato — Fase 12) Modalità "Focus" con timer intelligenti e report settimanali sulle abitudini
- [x] (Completato — Fase 14) Automazione intelligente del browser: compilazione moduli ripetitivi, monitoraggio pagine web specifiche con avviso quando cambia qualcosa di importante
- [x] (Completato — Fase 13) Trascrizione e sintesi automatica di note vocali o riunioni, con estrazione diretta dei punti d'azione verso le liste attività
- [x] (Completato — Fase 14) Modulo di manutenzione proattiva del PC con segnalazione file duplicati o pesanti in cartelle poste sotto monitoraggio e suggerimenti di ottimizzazione e pulizia
- [x] (Completato — Fase 12) Sistema di notifiche intelligenti e filtrate: intercettazione di avvisi in arrivo con eventuale filtraggio solo per quelli davvero urgenti e raggruppamento del resto in un comodo riepilogo
- [x] (Completato — Fase 14) Integrazione monitoraggio rete e sicurezza locale, per avvisare se un processo consuma troppa banda o risorse o se la VPN si disconnette all'improvviso durante il lavoro
- [x] (Completato — Fase 11) Generatore rapido di snippet e template personalizzati per creare al volo email ricorrenti, documenti o blocchi di codice semplicemente dettando poche parole chiave
- [x] (Completato — Estensione Browser/Web reale) Introdurre un **Bridge HTTP/SSE locale in Rust (`axum`) sopra `atlas-core` + `HttpTransport`** lato frontend (Opzione 2): abilita funzionamento reale da browser in sviluppo (`localhost:5173` con SQLite/Vault reali e zero limiti CORS) e modalità opzionale **Web Companion LAN / Self-Hosted** protetta da PIN/token per accedere ad ATLAS da qualunque browser (iPhone Safari, tablet, Chromebook, Smart TV, PC bloccati), con fallback automatico su `BrowserPreviewTransport` quando il backend locale non è avviato.

## 2. Miglioramenti e modifiche

- [x] (Completato in `v3.8.0` — Fase 6) Scheduling della sincronizzazione automatica periodica sui cloud connessi _(frequenza configurabile, backup giornaliero, pausa batteria scarica, background/tray, sync multi-provider su `"auto"` e storico ultimi 10 sync)_
- [x] (Completato — Fase 10) Aumentare la fluidità dell'App su dispositivi mobili: funziona bene ma si potrebbe migliorare l'esperienza rendendo l'interfaccia un po' più reattiva e meno "scattosa" specialmente nella visualizzazione delle modali più o meno complesse _(mount condizionale delle modali aperte, pausa animazioni orb dietro modali, disattivazione `backdrop-filter` su mobile, `contain` + `React.memo` + debounce ricerca file)_
- [x] (Completato — Fase 10) Il banner relativo al brefing del giorno posizionato in alto nel widget chat risulta troppo invadente sopratutto su mobile dove occupa una porzione considerevole dell'area visibile. Potrebbe esere traasformto in una notitifica pop-up che scompare dopo qualche secondo o che può essere chiusa con un click che apre la modale del briefing. Quando si chiude la modale la notifica del briefing può rimanere visibile nell'apposito menu da dedicargli. _(Trasformato in notifica pop-up `.briefing-toast` auto-dismiss 7s cliccabile verso "Attività" e persistente nella sezione dedicata del menu Notifiche)_
- [x] (Completato — Fase 10) Il banner relativo al "Continua da..." un altro dispsitivo posizionato in alto nel widget chat risulta troppo invadente e in ogni caso non c'è, secondo me necessità di intervento da parte dell'utente: allienamento, sincronizzaizone, ripresa e continuità delle attività devono avvenire automaticamente ed in modo assolutamente trasparente per l'utente. _(Rimosso `.handoff-banner` e applicato `acceptSessionHandoff` automatico e trasparente durante `triggerAutoSync`)_
- [x] (Completato — Fase 10) Le opzioni "Riavvia server" e "Spegni ATLAS" devono essere rimosse dal toast menu perché non sono più necessarie: ATLAS dovrà essere spento tramite l'opzione "Esci ds ATLAS" già presente nel menu contestuale accessibile dall'icona di ATLAS presente nel System Tray. Valuteremo in seguito se inserire nel menu constestuale del System Yray anche l'opzione di riavvio del server
- [x] (Completato — Fase 10) Il menu "Sistema" e la relativa modale "Sistema & Dispositivo" devono essere rinominati in "Info"
- [x] (Completato — Fase 10) Nella modale "Info" i grafici a barre orizzontali di utilizzo della CPU e RAM devono essere uniformati alla visualizzazione a caselle come Disco e Batteria: utilizza una visualizzazione a lancette (tipo tachimentro) per rappresentare l'utilizzo di CPU, RAM, Disco e Batteria. _(Sostituiti con griglia uniforme 2×2 `TelemetryGauge` a lancetta SVG)_
- [x] (Completato — Fase 10) Nell menu dei widget deve essere creata una nuova Opzione "sistema" che apre un sottomenu contenente l'opzione "Info" (ex menu Sistema già rinominato) e tutte le opzioni presenti nel toast menu. A questo punto il toast menu dovrebbe essere rimasto vuoto e può essere eliminato
- [x] (Completato — Fase 10) La modale "Workspace & Account" deve essere rinominata in "Workspace" esttamente come la voce di menu che la richiama
- [x] (Completato — Fase 10) Il menu "Casa & Domotica" e la relativa modale richiamata devono essere rinominati in "Domotica"
- [x] (Completato — Fase 10) Il menu "Memoria & Backup" e la relativa modale richiamata devono essere rinominati in "Backup"
- [x] (Completato — Fase 10) Il menu "Briefing" e la relativa modale devono richiamata essere rinominati in "Attività"
- [x] (Completato — Fase 10) Rimuovere dalla topbar: la scritta ATLAS, il widget menu spostandolo nel main HUD in alto a destra ed il menu delle notifiche spostandolo nel main HUD in alto a sinistra. A questo punto la topbar dovrebbe essere rimasta vuota e può essere eliminata
- [x] (Completato — Fase 10) Il salvataggio delle chat devere esseere effettuato automaticamente ogni 30 se e ad ogni chiusura dell'App _(comando `save_current_chat` idempotente, timer 30s + `visibilitychange`/`pagehide` + `flush_and_sync_before_exit` su chiusura/tray)_
- [x] (Completato — Fase 10) La sincronizzazione, oltre alla schedulazione automatica periodica ed a quella manuale tramite appositi tasti presenti nella modale, deve essere fatta automaticamente ad ofni avvio di ATLAS e, se possibile, prima di ogni chiusura. Nessun messaggio deve essere perso in tutte le fasi e nei cambi di dispositivo
- [x] (Completato — Fase 10) Rinominare la Pipeline CI/CD "Release Multipiattaforma ATLAS" in "Release ATLAS"

## 3. Bugfix

- [x] (Risolto in `v3.7.1`) Su dispositivo mobile (Android) l'accesso con Google o Microsoft non funziona: cliccando su Accedi con Google e su Accedi con Microsoft si apre il pop-up per l'inserimento delle credenziali ma il processo di login si interrompe prima della scelta dei servizi da collegare mostrando pagina nera vuota. _(Risolto aprendo OAuth nel browser di sistema Android tramite `AtlasAndroid.openExternalUrl` con `Intent.ACTION_VIEW` + `BROWSABLE` e pagina callback mobile-friendly)._
- [x] (Risolto in `v3.8.0`) L'auto-sync in modalità `Automatico` saltava Google Drive quando OneDrive risultava il provider attivo; inoltre il banner cross-device e il banner Briefing su mobile sforavano lateralmente i bordi della chat. _(Risolto sincronizzando in `"auto"` tutti i provider connessi e applicando wrapping/vincoli `max-width`/`min-width: 0` su mobile per `.handoff-banner` e `.proactive-banner`)._

## 4. Nuova Roadmap Evolutiva `v4.4+ → v5.0` (100% gratuita)

### Fase 15 (`v4.4.0`) — AI Locale Offline-First & RAG sui Documenti

- [x] (Completato in `v4.4.0` — Fase 15) Connettore AI Locale gratuito (`Ollama` / `LM Studio` / endpoint OpenAI-compatibili locali): discovery automatica modelli (`localhost:11434`), streaming nativo Rust in `ai.rs` e fallback automatico offline.
- [x] (Completato in `v4.4.0` — Fase 15) RAG Locale su cartelle autorizzate: chunking e indicizzazione incrementale di PDF, DOCX, Markdown e codice in `storage.rs` + `rag.rs` (SQLite FTS5 + embedding locali opzionali) con citazione precisa di file e pagina.

### Fase 16 (`v4.5.0`) — Motore Agentico Multi-Step & Supporto `MCP`

- [x] (Completato in `v4.5.0` — Fase 16) Client nativo Model Context Protocol (`MCP` stdio / HTTP SSE) in Rust per collegare tool esterni gratuiti configurabili dalla UI con controllo permessi granulare.
- [x] (Completato in `v4.5.0` — Fase 16) Loop agentico `Pianifica → Esegui → Verifica` in chat per concatenare più azioni in un solo task con card interattiva di approvazione prima delle scritture o operazioni critiche.

### Fase 17 (`v4.6.0`) — Voce Streaming a Bassa Latenza, TV & Android Auto Evoluto

- [x] (Completato in `v4.6.0` — Fase 17) TTS progressivo per frasi durante lo streaming SSE (`streamingTts.ts`) con interruzione immediata ("Barge-in") quando l'utente riprende a parlare in modalità **Live**.
- [x] (Completato in `v4.6.0` — Fase 17) Comandi vocali, sintesi Android `TextToSpeech` e azioni rapide Domotica/Briefing su Android Auto (`AtlasCarScreen.kt`) e modalità 10-foot Cinema potenziata su Fire TV / Vega OS (D-pad, tasto Indietro e anelli focus high-contrast).
- [x] (Completato in `v4.6.0` — Fase 17) `QuickOverlayModal` contestuale su Desktop con suggerimenti immediati da clipboard e ultimi comandi inviati.

### Fase 18 (`v4.7.0`) — Standard Aperti (CalDAV/IMAP) & Domotica Real-Time (`mDNS` / `MQTT`)

- [x] (Completato in `v4.7.0` — Fase 18) Connettori aperti **IMAP/SMTP** (compatibili Proton Bridge e LAN), **CalDAV/CardDAV** (Nextcloud, iCloud App Password, `.ics`/`.vcf`) e **feed RSS / iCal** in `open_standards.rs`.
- [x] (Completato in `v4.7.0` — Fase 18) Domotica in tempo reale via **WebSocket Home Assistant** (`/api/websocket`), client **MQTT v3.1.1** locale leggero e auto-discovery `mDNS` (`224.0.0.251:5353`) in LAN per rilevare dispositivi Shelly, Hue Bridge, WLED e HA in `smarthome_realtime.rs`.

### Fase 19 (`v5.0.0`) — ATLAS Mesh (Sync P2P LAN), Plugin Utente & Test E2E UI

- [x] (Completato in `v5.0.0` — Fase 19) **ATLAS Mesh (Sync P2P LAN Cifrata):** sincronizzazione diretta Desktop ↔ Smartphone ↔ Tablet sulla stessa Wi-Fi tramite `web_bridge.rs` (`/api/mesh/exchange`) + `mesh_plugins.rs` (AES-256-GCM + pairing QR/PIN) senza passare dal cloud in rete locale.
- [x] (Completato in `v5.0.0` — Fase 19) Loader sicuro per **plugin utente esterni** da cartella locale (`<data_dir>/plugins/*.json`) basati su manifest JSON dichiarativi (`UserPluginModal.tsx`) senza ricompilare l'applicazione.
- [x] (Completato in `v5.0.0` — Fase 19) Suite di **test End-to-End (Playwright)** (`frontend/e2e/atlas.spec.ts`) su tema Chiaro/Scuro/Auto, layout Desktop/Mobile, modali e chat integrata nella CI di `.github/workflows/tauri-check.yml`.

## 5. Roadmap Integrata AI Locale / Ollama Multipiattaforma (`v5.1+`, 100% gratuita)

- [x] (Completato — Roadmap Ollama Livello 1) **Livello 1 — Desktop (Gestione guidata Ollama senza clonare i sorgenti):** mantenuti i soli script leggeri di installazione in `integrations/ollama/` (`install.ps1` Windows, `install.sh` Linux/macOS); rilevamento da `atlas-core` binario/`localhost:11434`, consiglio modello in base a `ram_total_gb` rilevata da `SistemaService` e avvio/download guidato (`/api/pull`) dalla UI (`Widget → Sistema → Chiavi`).
- [x] (Completato — Roadmap Ollama Livello 2) **Livello 2 — Mobile / Tablet / TV in LAN (Host Ollama su PC via Web Bridge / ATLAS Mesh):** esposto Ollama Desktop ai peer Mobile/TV sulla stessa Wi-Fi tramite route autenticate con PIN in `web_bridge.rs` (`/api/local-ai/status`, `/api/local-ai/chat`, `/api/local-ai/chat/stream`, `/api/local-ai/embeddings`) abbinate al pairing **ATLAS Mesh** (`mesh_plugins.rs` + `X-Atlas-Mesh-Pin`), evitando di aprire la porta `:11434` priva di autenticazione in rete locale.
- [x] (Completato — Roadmap Ollama Livello 3) **Livello 3 — Mobile 100% On-Device Offline (fuori casa senza PC né Internet):** fallback su Small Language Models (`1B–1.5B`) tramite bridge nativi OS (`AtlasAndroid.getOnDeviceLlmStatus`/`generateOnDeviceLlm` per Gemini Nano/AICore/MediaPipe su Android e hook `AtlasIos` CoreML/Foundation Models su iOS), feature flag opzionale `embedded-slm` in `atlas-core` con catalogo/download `Q4_K_M` on-demand solo su RAM ≥ 6 GB (`~5.5 GiB`) e fallback deterministico offline su appunti/RAG FTS5/telemetria (ordine: `Cloud → Localhost → Nodo Ollama Mesh/LAN → SLM On-Device → Offline deterministico`).

## 6. Nuova Roadmap Evolutiva `v5.2+` e Rifiniture (100% gratuita)

### Fase 20 (`v5.2.0`) — Pulizia Repository, Zero-Warning Rust & Parità Vega OS / FFI

- [x] (Completato — Fase 20) Rimozione file obsoleti/transitori (`samples/`, `debug.log`), regole CSS orfane (`static/style.css`) e commenti legacy; aggiornamento `README.md`.
- [x] (Completato — Fase 20) Azzeramento warning `cargo clippy` (`atlas-core`, `atlas-tauri`, `atlas-ffi`) e warning cross-compilazione Android (`device_control.rs`, `system.rs`), integrando `cargo clippy` in `.github/workflows/tauri-check.yml`.
- [x] (Completato — Fase 20) Estensione `atlas-ffi` (`include/atlas_ffi.h`, `src/lib.rs`), `AtlasVegaTurboModule` (`integrations/vega-os/`) e `VegaTransport` per supportare AI Locale/Ollama Mesh LAN, `probe_local_ai`, `get_local_ai_guide`, chat JSON unificata, suggest città, pairing Mesh e stato proattivo anche su Amazon Vega OS.

### Fase 21 (`v5.3.0`) — Motore SLM On-Device Reale & Auto-Discovery Mesh LAN

- [x] (Completato — Fase 21) Auto-discovery `mDNS` in Wi-Fi dei nodi **ATLAS Mesh + Ollama LAN** riutilizzando `smarthome_realtime.rs` senza inserire manualmente l'IP locale.
- [x] (Completato — Fase 21) Runtime SLM On-Device reale dietro feature `embedded-slm` (runner `Q4_K_M` Desktop) e bridge nativo Swift (`AtlasIos` CoreML / Foundation Models) + runtime Android ML Kit GenAI / MediaPipe.
- [x] (Completato — Fase 21) Badge diagnostico in chat/HUD che mostra lo stadio AI effettivo usato (`Cloud`, `Localhost`, `Ollama Mesh`, `SLM On-Device`, `Offline deterministico`).

### Fase 22 (`v5.4.0`) — Rifiniture UX Quotidiane & Copertura E2E Completa

- [x] (Completato — Fase 22) Pillola Meteo HUD con stato cached/offline chiaro e condivisione automatica meteo verso `ProactiveService` al boot (evitando doppie richieste di rete).
- [x] (Completato — Fase 22) Estensione suite **Playwright E2E** (`Meteo`, `Voci`, `Notifiche`, `Studio`, `Backup`) e test di integrazione HTTP reali contro `web_bridge.rs` avviato in CI.

### Consolidamento & Patch Post-Release (`v5.4.1` – `v5.4.5`)

- [x] (Completato in `v5.4.1`–`v5.4.2`) Zero-warning cross-platform Rust (Linux/macOS/iOS), hardening TypeScript (`noUnusedLocals`, `noUnusedParameters`, `noFallthroughCasesInSwitch`), pulizia duplicazioni (`opsPlugin.tsx`, `weatherPlugin.tsx`), rimozione `.unwrap()` in `weather.rs` e fallback `Response.error()` in `sw.js`.
- [x] (Completato in `v5.4.3`) Fix visuali CSS (`AppearanceModal` `.font-sample` e `<select>` Light Mode chevron/padding in `style.css`), conformità HTML5 (`frontend/index.html`), `@types/node` + `forceConsistentCasingInFileNames` in `tsconfig.json` e azzeramento avvisi `markdownlint` + `cspell.json`.
- [x] (Completato in `v5.4.4` + `0c89644`) Fix build/warning `aarch64-apple-ios` (`productivity.rs`, `device_control.rs`, `system.rs`), job CI `apple-check` in `tauri-check.yml`, caching release + gating pubblicazione in `release.yml` e profilo `[profile.dev]` snello in `src-tauri/Cargo.toml`.
- [x] (Completato in `v5.4.5`) Streaming nativo Ollama `/api/chat` (`keep_alive`, `num_ctx`/`num_predict` per **Rapido / Profondo**, fallback `/v1/chat/completions`), prompt locale compatto (`ai.rs`), fix CSS pulsante fotocamera chat (`ChatPanel.tsx` + test E2E `atlas.spec.ts`), isolamento Playwright dal Web Bridge locale e fix `clippy` macOS (`system.rs`).

## 7. Nuova Roadmap Evolutiva `v5.5+ → v6.0` (100% gratuita)

### Fase 23 (`v5.5.0`) — Qualità, Accessibilità WCAG AA, Avvio Rapido & Verifica Live

- [x] (Completato — Fase 23) **Audit & Fix Accessibilità WCAG AA:** corretti i contrasti insufficienti in modalità Chiara (`default` `--cyan` `#0284c7` → `#0369a1`, `quantum-green` `#059669` → `#047857`, `ultron-crimson` `--text-dim` `#6b7280` → `#4b5563`), esteso `prefers-reduced-motion` a CSS globale e renderer Canvas `Fluid Orbit 3C`, e potenziato `DraggableModal.tsx` (`role="dialog"`, `aria-modal`, `aria-labelledby`, focus trap `Tab` e ripristino focus alla chiusura).
- [x] (Completato — Fase 23) **Avvio Rapido & Offline-First:** caricamento asincrono non-bloccante dei Google Fonts in `frontend/index.html` (+ `<meta name="color-scheme">` e fallback `<noscript>`) e verifica live con `ollama` (`qwen2.5:1.5b` freddo `4.4s` / caldo `< 1s`) e controllo `adb devices`.
- [ ] (In attesa di dispositivo USB) Verifica end-to-end su smartphone Android / Android Auto reali via `adb` (non rilevati dispositivi collegati in questa sessione).

### Fase 24 (`v5.6.0`) — AI Locale & Voce 100% Offline (`Whisper` STT + `Piper` / `Kokoro` TTS)

- [x] (Completato — Fase 24) Integrazione STT locale gratuito (`whisper.cpp` CLI / server HTTP compatibile `/v1/audio/transcriptions` e `/inference` in `local_voice.rs` + helper `frontend/src/core/localVoice.ts`) per trascrizione vocale 100% offline.
- [x] (Completato — Fase 24) Integrazione TTS locale gratuito (**Kokoro** HTTP `:8880` / **Piper** CLI `.onnx`) come fallback automatico offline/zero-quota in `AtlasCore::synthesize_tts` prima di Web Speech, con pannello di stato e configurazione in `VoicesModal.tsx`.

### Fase 25 (`v5.7.0`) — Timeline Giornaliera, Trigger Multi-Condizione & Report PDF Ricchi

- [x] (Completato in `v5.7.0` — Fase 25) Dashboard/timeline giornaliera unificata in `proactivePlugin.tsx` (`#daily-timeline-section`: Briefing, Meteo, Focus attivo, Routine odierne e Alert proattivi).
- [x] (Completato in `v5.7.0` — Fase 25) Trigger vocali/domotici personalizzati multi-condizione (`find_due_routines_multi` / `weather_matches_condition` / `voice_phrase` + `require_all_conditions` AND/OR in `routines.rs`, `types.rs` e `routinesPlugin.tsx`).
- [x] (Completato in `v5.7.0` — Fase 25) Esportazione e condivisione di verbali riunioni, Timeline giornaliera e Briefing in report PDF A4 impaginati anti-XSS (`frontend/src/core/reportExport.ts`).

### Fase 26 (`v6.0.0`) — Onboarding Guidato, Documentazione & Audit Sicurezza

- [x] (Completato su `main` — Fase 26) Onboarding guidato al primo avvio (`OnboardingModal.tsx`, 4 passaggi: tema, AI Cloud/Locale, voce offline, meteo e backup/ATLAS Mesh, riapribile da `Sistema → Guida iniziale` con test E2E Desktop/Mobile).
- [x] (Completato su `main` — Fase 26) Audit completo sicurezza e permessi su `web_bridge.rs`, `mcp.rs`, `mesh_plugins.rs` e `device_control.rs` con fix di hardening applicati e riepilogo in `SECURITY_AUDIT.md`.
