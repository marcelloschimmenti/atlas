# ATLAS — Assistente Personale Olografico Multipiattaforma

![ATLAS Logo](static/icon.svg)

Assistente AI personale stile HUD costruito con **Tauri 2 (Rust)** e **React 19 + TypeScript + Vite**.

100% gratuito · Privacy-first locale · Unico backend condiviso senza limiti CORS

---

## Funzionalità principali

- **Interfaccia HUD Olografica & Finestra Borderless:** nucleo animato *Fluid Orbit 3C* su Canvas 2D reattivo agli stati (`idle`, `active`, `thinking`) e ai temi Scuro/Chiaro, menu a 3 livelli (`Chat`, `Strumenti`, `Sistema → Info, Configurazione, Impostazioni`), pulsanti solo-icona **`Live`** e **`TV`** con tooltip, barra superiore borderless Desktop trascinabile con controlli finestra integrati, System Tray con icone SDF (`Richiamo Rapido`, `Avvio automatico PC`, `Scorciatoia globale`, `Riavvia / Reset cache`), tema **Chiaro / Scuro / Auto (Alba & Tramonto Open-Meteo)**, 5 palette colore e 5 preset tipografici.
- **AI Multi-Provider Live, AI Locale Offline & Streaming SSE/NDJSON:** discovery dinamica senza liste statiche su **Google Gemini**, **Groq**, **OpenAI**, **Anthropic**, **OpenRouter (OAuth PKCE 1-clic)**, **Mistral AI**, **GitHub Models** e runtime **AI Locale (`Ollama` / `LM Studio`)** su `localhost:11434` con failover automatico cross-provider e fallback offline, streaming nativo Ollama `/api/chat` (`keep_alive` e opzioni **Rapido / Profondo**), ricerca web (`SearXNG` opzionale → DuckDuckGo + Wikipedia IT) con citazione fonti, chat full-screen con esportazione Markdown/PDF e sintesi vocale **Gemini TTS**.
- **Voce Live Hands-Free (`"Hey ATLAS"`), Voce 100% Offline & Quick Overlay:** attivazione vocale continua dal pulsante **Live** nell'HUD, **TTS progressivo per frasi** con *Barge-in*, trascrizione/sintesi locale guidata 1-clic (**Whisper STT** + **Kokoro / Piper TTS**), **Quick Overlay (`Ctrl+K`)** contestuale su clipboard/comandi recenti e supporto completo **Android Auto (TTS vivavoce, consumi `kWh`)** / **Fire TV 10-foot Cinema** / **Wearables** (Wear OS, Amazfit/Zepp, Gadgetbridge).
- **Memoria Persistente, Vault Cifrato & Continuità E2EE:** database locale **SQLite WAL + indice FTS5** (`atlas.db`), **Vault AES-256-GCM** (`vault.enc` + Portachiavi OS su desktop), backup portatili `.atlasbak` (anche periodici su NAS/cartella locale) e sincronizzazione cloud cifrata End-to-End 1-click su **Google Drive**, **Microsoft OneDrive** e **WebDAV / Nextcloud** (con PAT e credenziali OAuth BYO protetti da passphrase, scheduler automatico, guardia anti-wipe, handoff cross-device e tombstones).
- **Google Workspace, Microsoft Graph & Standard Aperti:** lettura e operazioni assistite da conferma in chat per Google Calendar, Google Tasks, Gmail BYO, Google Drive, Outlook Calendar, Microsoft To Do, Outlook Mail e OneDrive (inclusa estrazione `.docx`, `.pdf`, Docs/Sheets), oltre ai connettori **Standard Aperti** gratuiti **CalDAV / iCal (`.ics`)**, **CardDAV (`.vcf`)**, **Feed RSS/Atom** e **IMAP/SMTP** (Nextcloud, Proton Bridge, server self-hosted).
- **Motore Proattivo, Briefing 2.0, Meteo & Aria:** apprendimento locale delle abitudini, pop-up Briefing del giorno (meteo × agenda × email urgenti), qualità dell'aria e pollini **Open-Meteo**, stime percorso **OSRM** Casa↔Lavoro, push remoto opzionale **`ntfy.sh` / `Gotify`** e notifiche OS native su Windows, macOS, Linux, Android e Web/PWA.
- **Ecosistema Widget Integrato:**
  - **Attività:** briefing giornaliero, Timeline unificata esportabile in PDF A4, scadenze e avvisi proattivi.
  - **Studio:** visione webcam/fotocamera/schermo (OCR, debug errori, tabelle), appunti intelligenti della clipboard e snippet riutilizzabili.
  - **Routine & Focus:** routine contestuali multi-step e multi-condizione (orario, geofence GPS, meteo, voce, trigger energia/domotica), timer **Focus** con pillola live nell'HUD e filtro notifiche (`Scudo Focus` + Digest).
  - **Hub Conoscenza:** memoria semantica trasversale, **RAG locale** incrementale su cartelle autorizzate (PDF, DOCX, Markdown, codice con SQLite FTS5 + embedding locali opzionali), vault **`Obsidian`**, documenti **`Paperless-ngx`**, trascrizione/sintesi riunioni e messaggistica **Telegram / WhatsApp** con conferma esplicita.
  - **Domotica & Energia:** modalità semplice 1-clic, **Home Assistant** (REST + WebSocket + OAuth guidato), **10 connettori** (*Shelly Cloud*, *LG ThinQ*, *BTicino/Legrand*, *Tuya/SmartLife*, *SmartThings*, *Vimar*, *AVE*, *Tapo*, *SwitchBot*, *EZVIZ*), **Matter Multi-Admin** (con scanner QR `BarcodeDetector`), **MQTT v3.1.1**, auto-discovery **`mDNS`**, **Kodi / Jellyfin LAN**, dashboard **kWh** con fasce **ARERA F1/F2/F3**, **Fronius Solar / Shelly Pro 3EM**, soglie contatore e alert termici.
  - **Centro Ops:** manutenzione PC (file pesanti/duplicati con conferma), stato rete/VPN (**Tailscale** / **WireGuard**)/processi, monitoraggio repository Git/script locali, automazione browser, push remoto **`ntfy.sh`/`Gotify`** e client **Tool MCP** (`stdio` / `HTTP SSE` JSON-RPC 2.0 con permessi granulari) integrato nel motore agentico `Pianifica → Esegui → Verifica`.
  - **Web Companion LAN, ATLAS Mesh P2P & Plugin Utente:** bridge HTTP/SSE locale (`axum`) opzionalmente abilitabile in rete locale con accesso PIN/Token (`X-Atlas-Token`), **ATLAS Mesh** per sincronizzazione diretta P2P LAN cifrata (AES-256-GCM + QR/PIN), loader dinamico per **plugin JSON dichiarativi utente** (`<data_dir>/plugins/*.json`) e suite **Playwright E2E** su Desktop/Mobile.

---

## Piattaforme supportate e distribuzione

Le build ufficiali vengono compilate automaticamente su GitHub Actions ([`release.yml`](.github/workflows/release.yml)) al push di un tag SemVer `vX.Y.Z` (con pubblicazione immediata degli artefatti core e backfill automatico `.dmg`/`.ipa` via [`release-apple.yml`](.github/workflows/release-apple.yml)):

| Piattaforma | Target / Artefatto | Note |
| :--- | :--- | :--- |
| **Windows** | `Atlas-Windows-vX.Y.Z-Setup.exe` / `.msi` | Finestra borderless, System Tray, autostart e Toast nativi |
| **Linux** | `.deb` / `.rpm` / `.AppImage` | Tauri 2 + `notify-send` + autostart XDG |
| **macOS** | `Atlas-macOS-vX.Y.Z-arm64.dmg` | Apple Silicon + `UNUserNotificationCenter` |
| **Android / Fire TV / Android Auto** | `Atlas-Android-FireTV-Auto-vX.Y.Z.apk` | Assistente Android, Quick Tile, Modalità TV D-pad e `CarAppService` |
| **Amazon Vega OS (Kepler)** | `Atlas-VegaOS-Kit-vX.Y.Z.tar.gz` | Libreria statica `libatlas_ffi.a` ARM64 + bridge C++17 + `frontend/dist` |
| **iOS / iPadOS** | PWA + `Atlas-iOS-unsigned-vX.Y.Z.ipa` | Compilabile gratuitamente per sideloading senza account a pagamento |
| **Browser / LAN** | Web Companion (`axum` + `HttpTransport`) | Eseguibile da Vite dev (`localhost:5173`) o dal bridge locale (`localhost:47821`) |

---

## Architettura del repository

```text
atlas/
├── frontend/                   # UI React 19 + TypeScript + Vite (code-splitting su plugin e modali)
│   └── src/
│       ├── core/               # Trasporti (Tauri, HTTP, Vega, BrowserPreview), Registry, Wake Word, TV D-pad
│       └── ui/                 # HUD, Canvas Fluid Orbit 3C, ChatPanel, plugin on-demand e modali
├── src-tauri/                  # Shell nativa Tauri 2 (Desktop Tray, DWM/Tema, Bridge HTTP/SSE, JNI)
│   ├── crates/
│   │   ├── atlas-core/         # Backend unificato Rust condiviso (AI, SQLite FTS5, Vault, Sync, Domotica, Meteo)
│   │   └── atlas-ffi/          # Bridge C-ABI nativo per Android Auto e Amazon Vega OS
│   └── android-firetv/         # Estensioni Android/Fire TV (MainActivity, Quick Tile, manifest Leanback)
├── integrations/
│   ├── android-auto/           # Modulo Kotlin CarAppService + JNI
│   ├── kokoro/                 # Script bootstrap Kokoro TTS locale
│   ├── matter/                 # Guida Matter Multi-Admin
│   ├── ollama/                 # Script bootstrap ufficiali Ollama (Windows/Linux/macOS)
│   ├── vega-os/                # Kit C++17 TurboModule per Amazon Vega OS
│   └── wearables/              # Guide Wear OS / Amazfit / Zepp / Gadgetbridge
├── static/                     # CSS modulare (`style.css` + 6 file in `styles/`), PWA, SW e icone SVG/PNG
├── SECURITY_AUDIT.md           # Audit sicurezza, allowlist e controlli permessi (fino a v9.1.1)
├── STATO.md                    # Stato tecnico dettagliato e storico completo delle release
├── TODO.md                     # Elenco spunti evolutivi e tracciamento completamenti
└── AGENTS.md                   # Standard di sviluppo, commenti e vincoli del repository
```

---

## Avvio rapido per sviluppatori

### Prerequisiti

- **Node.js 22+** (`npm`)
- **Rust** (`rustup`, toolchain stabile + build tools C++ di sistema; per Android/iOS servono rispettivamente Android SDK/NDK o Xcode)

### Comandi principali

```bash
# 1. Installa le dipendenze del frontend
npm --prefix frontend install

# 2. Avvia la finestra desktop nativa Tauri 2 con hot-reload Vite
npm run tauri:dev

# 3. Solo frontend in sviluppo browser (http://localhost:5173)
npm run dev

# 4. Verifica statica TypeScript e build di produzione UI (frontend/dist/)
npm run lint
npm run build:ui:tauri

# 5. Esegue tutti i 139 unit test Rust (atlas-core + atlas-ffi + atlas-tauri-lib)
cargo test --manifest-path src-tauri/Cargo.toml --workspace

# 6. Suite test End-to-End Playwright (14 test: 7 scenari Desktop + Mobile)
npm run test:e2e
```

### Configurazione chiavi API e segreti

ATLAS non usa file `.env` per i dati utente: avvia l'app e apri **Widget → Sistema → Impostazioni → Chiavi** per collegare **OpenRouter (OAuth PKCE 1-clic)** oppure inserire le chiavi gratuite/opzionali **Google Gemini**, Groq, OpenAI, Anthropic, Mistral AI e GitHub Models. Tutti i segreti, PAT e token OAuth vengono cifrati localmente nel **Vault AES-256-GCM** (`vault.enc`).

---

## Privacy, costi e documentazione tecnica

- **100% gratuito:** usa esclusivamente SDK, librerie open-source, Open-Meteo, DuckDuckGo/Wikipedia e piani gratuiti dei provider collegati dall'utente.
- **Privacy locale:** chat, appunti, abitudini, notifiche e segreti restano sul dispositivo (`atlas.db` e `vault.enc`); la sincronizzazione cloud avviene solo su richiesta dell'utente con cifratura End-to-End protetta da passphrase.
- Per la storia completa delle versioni, i dettagli sui moduli Rust e le istruzioni CI/CD consulta [`STATO.md`](STATO.md) e [`AGENTS.md`](AGENTS.md).
