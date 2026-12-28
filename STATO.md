# ATLAS — Stato del Progetto e Contesto

> **Istruzione per Antigravity / collaboratori su un nuovo PC:**  
> L'utente non è un programmatore e costruisce un assistente personale stile **ATLAS**, **100% gratuito** (solo API, SDK e strumenti senza costi), con indicazioni chiare passo passo. Leggi prima questo file insieme a [`TODO.md`](TODO.md).

> **Stato rapido (28/12/2026):**  
> Ultima release pubblicata: **`v9.1.1`** · **Commit CI successivo (`e6b96eb`):** pubblicazione `release.yml` disaccoppiata da `build-apple`, backfill automatico [release-apple.yml](.github/workflows/release-apple.yml) e `apple-check` su PR / `workflow_dispatch` / notturno (`04:23 UTC`).  
> Test: **`139` unit test Rust** (`130` `atlas-core` + `3` `atlas-ffi` + `6` `atlas-tauri-lib`) · **`14/14` Playwright E2E** · **`clippy --workspace --all-targets -- -D warnings`: 0 warning**.

## Indice

1. [Architettura Attuale](#1-architettura-attuale)
2. [Funzionalità Attive per Dominio](#2-funzionalità-attive-per-dominio)
3. [Ambiente, Comandi & Pipeline CI/CD](#3-ambiente-comandi--pipeline-cicd)
4. [Riepilogo Roadmap & Prossimi Passi](#4-riepilogo-roadmap--prossimi-passi)
5. [Changelog Recente (`v5.5.0 → v9.1.1`)](#5-changelog-recente-v550--v911)
6. [Archivio Release Precedenti (`v1.0.0 → v5.4.5`)](#6-archivio-release-precedenti-v100--v545)

---

## 1. Architettura Attuale

ATLAS usa un'unica codebase multipiattaforma basata su **Tauri 2 (Rust)** e **React 19 + TypeScript + Vite**, con un solo backend condiviso privo di limiti CORS su Desktop (Windows/Linux/macOS), Android/Fire TV/Android Auto, iOS (sideloading `.ipa`), Amazon Vega OS e Web Companion browser.

### 1.1 Backend Condiviso Rust — `src-tauri/crates/atlas-core/` (`130` test)

- **Facciata & Schema (`src/lib.rs`, `src/types.rs`):** facciata thread-safe `AtlasCore` (`quick_ask`, `get_car_cards`, `probe_local_ai`, `synthesize_tts`, RPC unificate).
- **AI, Modelli & RAG (`src/ai/`, `src/models.rs`, `src/local_ai.rs`, `src/rag.rs`):**
  - Discovery live multi-provider (**Gemini**, **Groq**, **OpenAI**, **Anthropic**, **OpenRouter OAuth PKCE**, **Mistral**, **GitHub Models**, **Ollama / LM Studio** locale) senza liste hardcoded di fallback e failover automatico cross-provider.
  - Streaming SSE/NDJSON nativo (Ollama `/api/chat` con `keep_alive` e opzioni `Rapido`/`Profondo`), loop agentico `Pianifica → Esegui → Verifica`, ricerca web (`SearXNG` opzionale → DuckDuckGo HTML + Wikipedia IT in `ai/web_search.rs`), Vision AI (`analizza_immagine`).
  - Catena AI a 5 stadi: `Cloud → Localhost → Nodo Ollama Mesh/LAN → SLM On-Device → Offline deterministico`.
  - **RAG Locale** (`rag.rs`): indicizzazione incrementale di PDF, DOCX, Markdown e codice in SQLite FTS5 + embedding Ollama opzionali + fallback coseno TF.
- **Voce Locale & TTS (`src/local_voice.rs`, `src/ai/`):**
  - **Whisper STT** (HTTP `/v1/audio/transcriptions` / `/inference` multipart RFC 7578 puro o `whisper-cli` `.bin`).
  - **Kokoro** HTTP (`:8880`) e **Piper** CLI (`.onnx` via `stdin`), con catena TTS `Gemini TTS → Kokoro/Piper → Web Speech` e setup guidato 1-clic.
- **Persistenza, Sicurezza & Sync (`src/storage/`, `src/vault.rs`, `src/cloud_sync/`, `src/mesh_plugins.rs`, `src/selfhost_integrations.rs`):**
  - **SQLite WAL + FTS5** (`atlas.db`) con tombstones (`deleted_chats` / `deleted_facts`), `device_id`, UUID sessione e cache meteo persistita.
  - **Vault cifrato AES-256-GCM** (`vault.enc` + Portachiavi OS su Desktop) per chiavi API, PAT, Client ID/Secret BYO, token OAuth, MCP, Telegram, Home Assistant, Hue, MQTT e PIN peer Mesh.
  - **Cloud Sync E2EE** Google Drive (`appDataFolder`) / Microsoft OneDrive (`special/approot`) / **WebDAV / Nextcloud** con scheduler configurabile, guardia anti-wipe, continuità cross-device trasparente e **ATLAS Mesh** P2P LAN cifrata.
  - Loader sandbox di plugin utente dichiarativi JSON (`<data_dir>/plugins/*.json`).
- **Workspace, Standard Aperti, Ecosistema & MCP (`src/workspace.rs`, `src/open_standards.rs`, `src/ecosystem_connectors.rs`, `src/mcp.rs`):**
  - **Google Workspace** (Calendar, Tasks, Gmail BYO, Drive) e **Microsoft Graph** (Outlook Calendar, To Do, Mail, OneDrive + estrazione `.docx`/`.pdf`).
  - **Standard Aperti** puri (`CalDAV/.ics`, `CardDAV/.vcf`, `RSS/Atom`, `IMAP`/`SMTP`), **Obsidian** vault locale, **Paperless-ngx**, **OSRM** mobilità e **Kodi / Jellyfin** LAN.
  - **Client MCP** JSON-RPC 2.0 (`http_sse` multipiattaforma, `stdio` Desktop) con permessi `read_only`, `ask_write`, `trusted`.
- **Proattività, Routine, Produttività & Ops (`src/proactive.rs`, `src/routines.rs`, `src/productivity.rs`, `src/knowledge_comms.rs`, `src/ops_automation.rs`, `src/push_notify.rs`):**
  - Abitudini locali, Briefing 2.0 vocale, email urgenti, incrocio meteo × agenda, ore silenziose.
  - Routine multi-condizione AND/OR (`orario`, `geofence GPS`, `evento`, `meteo`, `frase vocale`, trigger domotici/energia), timer **Focus** con report 7gg e filtro notifiche (`Scudo Focus` / Digest).
  - Visione webcam/schermo, clipboard intelligente, snippet/template, memoria semantica trasversale, verbali riunioni, Telegram Bot/WhatsApp, manutenzione PC, VPN/**Tailscale**/**WireGuard**, push remoto **`ntfy.sh`/`Gotify`**, Git/script e watch web.
- **Dispositivo, Domotica, Energia & Sistema (`src/device_control.rs`, `src/smarthome.rs`, `src/smarthome_connectors/`, `src/smarthome_realtime.rs`, `src/matter.rs`, `src/energy_plus.rs`, `src/weather.rs`, `src/system.rs`, `src/notifications.rs`):**
  - Controlli volume/media/luminosità, blocco/sospensione confermati, screenshot PNG, whitelist file locali anti-traversal (con blacklist estesa in `SECURITY_AUDIT.md`).
  - **Home Assistant** REST + WebSocket (OAuth guidato), **10 connettori** (*Shelly Cloud*, *LG ThinQ*, *BTicino/Legrand*, *Tuya/SmartLife*, *SmartThings*, *Vimar*, *AVE*, *Tapo*, *SwitchBot*, *EZVIZ*), **Matter Multi-Admin** (Verhoeff/Base38), **Hue pairing**, **WLED**, **Tasmota**, **Webhook HTTP**, **MQTT v3.1.1**, **`mDNS`** e **LG webOS SSAP**.
  - Energia **kWh** & soglie contatore, fasce **ARERA F1/F2/F3** offline, **Fronius Solar / Shelly Pro 3EM**, **Open-Meteo** (+ qualità aria/pollini, fallback `wttr.in`, alba/tramonto reali e cache offline), telemetria `sysinfo` e launcher app.

### 1.2 Bridge Nativo C-ABI — `src-tauri/crates/atlas-ffi/` (`3` test)

- Espone `AtlasCore` via `extern "C"` (`atlas_ffi.h`, `libatlas_ffi.so`, `libatlas_ffi.a`) per **Android Auto (JNI)** e **Amazon Vega OS (C++17)**, inclusi `chat_json`, `suggest_cities`, `probe_local_ai`, `get_local_ai_guide`, pairing/sync ATLAS Mesh e stato proattivo.

### 1.3 Shell Nativa — `src-tauri/` (`6` test)

- **Comandi IPC Modulari (`src/commands/`):** i **`204`** comandi `#[tauri::command]` sono separati per dominio in `core_cloud.rs` (`40`), `device_smarthome.rs` (`68`), `proactive_shell.rs` (`16`) e `automation_mesh.rs` (`80`); `src/lib.rs` è a `1.322` righe (ridotto dalle `3.413` originali).

- **Desktop:** finestra borderless (`decorations: false`), fascia trascinabile, sync tema/DWM, **System Tray** con icone SDF 24×24 (`Richiamo Rapido`, `Mostra / Nascondi`, `Avvio automatico PC`, `Scorciatoia globale`, `Riavvia / Reset cache`, `Esci da ATLAS`) e sync bidirezionale via `TrayMenuState`, autostart opzionale (`--autostart`), scorciatoia globale opzionale (`CommandOrControl+Shift+Space`), notifiche OS native Windows/macOS/Linux.
- **Web Bridge HTTP/SSE (`src/web_bridge.rs`):** server locale `axum` (default `127.0.0.1:47821`) con modalità opt-in **Web Companion LAN** protetta da PIN/Token constant-time, route `/api/local-ai/*` protette da `X-Atlas-Mesh-Pin`, responder `mDNS`, header di sicurezza HTTP (`nosniff`, `DENY`, `no-referrer`) e limite body esplicito (`16 MiB` / `8 MiB` Mesh).
- **Android / Fire TV / iOS:** script post-init `patch-android-manifest.mjs` e `patch-ios-project.mjs`, `MainActivity.kt` (`WindowInsetsCompat`, `ACTION_ASSIST`, `openExternalUrl`, sensori, app launcher, `POST_NOTIFICATIONS`, ML Kit GenAI / MediaPipe), `AtlasQuickTileService.kt` e bridge Swift `AtlasIosSlmBridge.swift`.

### 1.4 Frontend HUD — `frontend/` (`77` moduli Vite, `React.lazy`)

- **Trasporti (`src/core/`):** auto-rilevamento `TauriTransport`, `VegaTransport`, `HttpTransport` e fallback lazy `BrowserPreviewTransport` (`localStorage`); `PluginRegistry`, navigazione **TV 10-foot D-pad** (`tvNavigation.ts`), `streamingTts.ts` ("Barge-in"), `localVoice.ts`, `qrScanner.ts` (`BarcodeDetector`), `reportExport.ts` (PDF A4 anti-XSS), `nativeNotifications.ts` e `appearanceUtils.ts`.
- **Interfaccia (`src/ui/`):**
  - `HudControls.tsx`: senza topbar né vecchio menu `☰` — angolo sinistro con Menu Widget a 3 livelli (`Chat`, `Strumenti` con i plugin operativi incluso `Centro Ops`, `Sistema → Info, Configurazione, Impostazioni → Aspetto, Voci, Chiavi, Backup`), Notifiche (badge ad alto contrasto in tema chiaro), pulsanti solo-icona **`Live`** e **`TV`** con tooltip e pillola **Focus**; angolo destro con selettore modello, `Rapido`/`Profondo`, controlli finestra Desktop e pillola **Meteo** (stati `Cache`/`Offline`).
  - `HoloOrb.tsx` + `fluidOrbitRenderer.ts`: nucleo Canvas 2D **Fluid Orbit 3C** adattivo a temi Scuro/Chiaro e `prefers-reduced-motion`.
  - `ChatPanel.tsx`: chat full-screen semitrasparente con badge stadio AI (`Cloud`/`Localhost`/`Ollama Mesh`/`SLM On-Device`/`Offline`).
  - `DraggableModal.tsx`: accessibilità WCAG AA (`role="dialog"`, `aria-modal`, `aria-labelledby`, focus trap e ripristino focus).
  - **10 Plugin lazy:** `annotations`, `proactive` (**Attività** + Timeline PDF), `smarthome` (**Domotica**), `system` (**Info** + tachimetri SVG + Mesh + Plugin JSON), `workspace` (**Workspace** + Documenti + Standard Aperti), `weather`, `productivity` (**Studio**), `routines` (**Routine & Focus** + multi-condizione), `knowledge` (**Hub Conoscenza** + RAG + verbali PDF), `ops` (**Centro Ops** + MCP).
  - **7 Modali lazy:** `OnboardingModal`, `QuickOverlayModal`, `StorageModal` (**Backup**), `AppearanceModal` (`Scuro`/`Chiaro`/`Auto`), `VoicesModal` (**Voce Offline**), `SavedChatsModal`, `ApiKeysModal`.

### 1.5 Integrazioni & Asset

- `integrations/android-auto/`: `AtlasCarAppService`, `AtlasCarScreen`, `AtlasCoreBridge.kt` (`minCarApiLevel=1`, TTS italiano, Briefing, Domotica, consumi `kWh`).
- `integrations/vega-os/`: `AtlasVegaTurboModule.{h,cpp}`, `manifest.toml`, kit `libatlas_ffi.a` ARM64.
- `integrations/ollama/` e `integrations/kokoro/`: script leggeri di bootstrap (`install.ps1` / `install.sh`) senza clonare sorgenti.
- `integrations/matter/` e `integrations/wearables/`: guide **Matter Multi-Admin** e **Wear OS / Amazfit / Zepp / Gadgetbridge**.
- `static/`: manifest `style.css` + **6 moduli** ordinati in `static/styles/` (`01-base-hud.css` → `06-ops-stage-design-system.css`, temi Scuro/Chiaro WCAG AA), icone trasparenti **Obsidian Orbit 3C Pro**, `manifest.json` e `sw.js`.

---

## 2. Funzionalità Attive per Dominio

- **AI & Voce:** discovery live multi-provider (**Gemini**, **Groq**, **OpenAI**, **Anthropic**, **OpenRouter OAuth PKCE**, **Mistral**, **GitHub Models**, **Ollama / LM Studio**), failover automatico cross-provider, streaming SSE/NDJSON, fallback 5 stadi con badge diagnostico, loop agentico multi-step, Wake Word `"Hey ATLAS"`, TTS streaming con Barge-in, voce 100% offline guidata 1-clic (`Whisper` STT + `Kokoro`/`Piper` TTS con download modelli/binari e script `integrations/kokoro/`).
- **Conoscenza & Produttività:** RAG locale incrementale su cartelle autorizzate, vault **`Obsidian`**, documenti **`Paperless-ngx`**, memoria semantica trasversale, Workspace Google/Microsoft (Calendar, Tasks, Mail bozze, Drive/OneDrive documenti `.docx`/`.pdf`), Standard Aperti (`CalDAV`/`CardDAV`/`RSS`/`IMAP`/`SMTP`), **Studio** (visione webcam/schermo, clipboard AI, snippet), verbali riunioni con **report PDF A4**, messaggistica Telegram/WhatsApp confermata.
- **Proattività & Automazione:** abitudini locali, Briefing 2.0 vocale + email urgenti + incrocio meteo × agenda, qualità dell'aria e pollini **Open-Meteo**, stima percorsi **OSRM**, **Timeline Giornaliera** esportabile in PDF, routine multi-condizione AND/OR (`orario`, `geofence`, `evento`, `meteo`, `frase vocale`, trigger domotici/energia), modalità **Focus** + **Scudo Focus** / Digest, Centro Ops (manutenzione PC, VPN/**Tailscale**/**WireGuard**/rete, push remoto **`ntfy.sh`/`Gotify`**, Git/script, watch web, **Tool MCP**).
- **Domotica & Controllo Dispositivo:** modalità semplice 1-clic, Home Assistant REST/WebSocket (OAuth guidato), **10 connettori** (*Shelly Cloud*, *LG ThinQ*, *BTicino/Legrand*, *Tuya/SmartLife*, *SmartThings*, *Vimar*, *AVE*, *Tapo*, *SwitchBot*, *EZVIZ*), **Matter Multi-Admin** (Verhoeff/Base38 + scanner QR), **Hue pairing**, **WLED**, **Tasmota**, **Webhook**, **MQTT v3.1.1**, **mDNS LAN**, **Kodi / Jellyfin LAN**, **LG webOS SSAP**, dashboard **kWh** con fasce **ARERA F1/F2/F3**, **Fronius Solar / Shelly Pro 3EM**, soglie contatore e alert termici, controllo volume/media/luminosità, blocco/sospensione confermati, screenshot Vision AI e file locali protetti da whitelist.
- **Continuità, Sicurezza & Onboarding:** SQLite WAL + FTS5, Vault AES-256-GCM, backup `.atlasbak` (anche periodici su NAS/cartella locale), Cloud Sync E2EE (**Google Drive**, **OneDrive**, **WebDAV / Nextcloud**) con sync protetto di PAT e Client ID/Secret BYO, persistenza `set_cloud_include_keys`, guardia anti-wipe e tombstones, **ATLAS Mesh** P2P LAN cifrata, plugin esterni JSON sandbox, **Configurazione guidata** in 4 step, audit e hardening sicurezza ([`SECURITY_AUDIT.md`](SECURITY_AUDIT.md)).
- **Multipiattaforma & OS Integration:** Desktop borderless con System Tray (icone SDF 24×24 + toggle `Avvio automatico PC`/`Scorciatoia globale`) / Autostart / Quick Overlay `Ctrl+K`, Web Companion LAN, Android (`Assist`, Quick Tile, Home Widget, `adb` verificato su Android 17), Android Auto, Fire TV / Android TV (10-foot D-pad + pulsante `TV` solo-icona), **Wearables** (Wear OS, Amazfit/Zepp, Gadgetbridge), iOS (`.ipa` unsigned + PWA) e Amazon Vega OS.

---

## 3. Ambiente, Comandi & Pipeline CI/CD

### 3.1 Prerequisiti & Configurazione

- **Node.js 22+** (`npm`) per `frontend/` e CLI Tauri.
- **Rust (`rustup`)** + Visual Studio Build Tools C++ (Windows) / toolchain di sistema (Linux/macOS) per compilazioni native locali.
- **Chiavi API & segreti:** gestiti solo tramite UI (`Sistema → Chiavi`, `Sistema → Backup`) in `atlas.db` e `vault.enc` (nessun file `.env` committato).
- **Regola sulle build:** non generare pacchetti locali in `dists/`; le distribuzioni ufficiali vengono compilate da GitHub Actions su tag SemVer (`vX.Y.Z`, pushare **un solo tag per volta**).

### 3.2 Comandi Principali

- `npm --prefix frontend install` — installa le dipendenze frontend.
- `npm run dev` / `npm run tauri:dev` — avvia Vite HMR o finestra nativa Tauri in sviluppo.
- `npm run lint` — verifica TypeScript (`tsc --noEmit`).
- `npm run build:ui:tauri` — compila il bundle React in `frontend/dist/`.
- `npm run check:android` / `npm run check:ios` — verifica dry-run Android/Fire TV/Auto e iOS.
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — analisi statica Rust zero-warning.
- `cargo test --manifest-path src-tauri/Cargo.toml --workspace` — esegue tutti i **`139` unit test Rust** (`130` `atlas-core` + `3` `atlas-ffi` + `6` `atlas-tauri-lib`).
- `npm run test:e2e` — esegue i **`14` test Playwright E2E** (`7` scenari × Desktop + Mobile Chromium).

### 3.3 Esclusioni Git Obbligatorie

`node_modules/`, `frontend/node_modules/`, `frontend/dist/`, `src-tauri/target/`, `src-tauri/gen/`, `src-tauri/android-keystore/`, `dist/`, `dists/`, `build_ipa/`, `build_vega_tmp/`, `logs/`, `.env`, `memoria_atlas.json*`, `atlas.db*`, `vault.enc`, `.atlas_device.key`, `*.atlasbak`, `*.jks`, `*.keystore`, `keystore.properties`.

### 3.4 Pipeline GitHub Actions

- **CI continua ([`tauri-check.yml`](.github/workflows/tauri-check.yml)):** 6 job su `main`/PR (`scripts-check`, `frontend-check`, `e2e-ui-check`, `tauri-check (ubuntu-latest)`, `tauri-check (windows-latest)`, `apple-check` su `macos-latest` con `aarch64-apple-ios`). Per evitare contesa con le release taggate sullo stesso pool gratuito `macos-latest` arm64, `apple-check` gira su PR, `workflow_dispatch` e verifica notturna schedulata (`04:23 UTC`).
- **Release multipiattaforma ([`release.yml`](.github/workflows/release.yml)):** gate `lint`, `test-rust` e 5 job di compilazione (incluso `build-apple` unificato) su tag `v*.*.*` o `workflow_dispatch`. La pubblicazione (`Pubblica GitHub Release`) è **disaccoppiata da `build-apple`**: pubblica subito Windows, Linux, Android/Fire TV/Auto e Vega OS appena i 6 job core sono verdi, aggiungendo una nota automatica se `.dmg`/`.ipa` non sono ancora pronti.
  - **Windows:** `Atlas-Windows-vX.Y.Z-Setup.exe` (NSIS), `Atlas-Windows-vX.Y.Z-Setup.msi` (WiX)
  - **Linux:** `Atlas-Linux-vX.Y.Z-amd64.deb`, `Atlas-Linux-vX.Y.Z-x86_64.rpm`, `Atlas-Linux-vX.Y.Z-x86_64.AppImage`
  - **macOS:** `Atlas-macOS-vX.Y.Z-arm64.dmg`
  - **Android / Fire TV / Android Auto:** `Atlas-Android-FireTV-Auto-vX.Y.Z.apk` (firmato con GitHub Secrets)
  - **Amazon Vega OS:** `Atlas-VegaOS-Kit-vX.Y.Z.tar.gz`
  - **iOS:** PWA integrata + `Atlas-iOS-unsigned-vX.Y.Z.ipa` (sideloading gratuito)
- **Backfill automatico Apple ([`release-apple.yml`](.github/workflows/release-apple.yml)):** controlla ogni 3 ore (`17 */3 * * *`) o su `workflow_dispatch` se l'ultima release pubblicata è priva di `.dmg`/`.ipa`. Quando mancano, compila solo gli artefatti assenti (`--only-macos`/`--only-ios`), li allega con `upload-assets.sh` e rimuove la nota di attesa (`update-apple-note.sh`).

---

## 4. Riepilogo Roadmap & Prossimi Passi

Tutte le milestone pianificate sono state completate (dettaglio voci in [`TODO.md`](TODO.md)):

| Blocco | Fasi | Versioni | Stato |
| :--- | :--- | :--- | :--- |
| System Agent Core | Fasi 1–5 | `v3.3.0 → v3.7.1` | Completato e rilasciato |
| Controllo Dispositivo, Cloud Docs & Domotica | Fasi 6–9 | `v3.8.0 → v3.11.0` | Completato e rilasciato |
| Restyling HUD, Voce Live, Focus, Hub & Ops | Fasi 10–14 | `v4.0.0 → v4.3.0` | Completato e rilasciato |
| AI Locale/RAG, MCP, Voce Streaming, Standard Aperti, Mesh & E2E | Fasi 15–19 | `v4.4.0 → v5.0.1` | Completato e rilasciato |
| Ollama Multipiattaforma, Vega/FFI, mDNS, SLM & Consolidamento | Livelli 1–3, Fasi 20–22 | `v5.1.0 → v5.4.5` | Completato e rilasciato |
| WCAG AA, Voce Offline, Timeline/PDF, Onboarding & Audit Sicurezza | Fasi 23–26 | `v5.5.0 → v6.0.0` | Completato e rilasciato |
| Cloud BYO, Filtri Docs, Whisper Continuo, Storico Routine, Backup NAS & Widget Android | Fasi 27–29 | `v6.1.0 → v6.3.0` | **Completato e rilasciato** |
| **Connettori Domotica ("Skill" Cloud/OAuth/LAN: Shelly, LG ThinQ, Tuya, SmartThings, BTicino/Legrand, Vimar, AVE, Tapo, SwitchBot, EZVIZ), Wearable, Dashboard Consumi kWh & Automazioni** | **Fasi 30–39** | **`v6.4.0 → v7.5.1`** | **Completato e rilasciato** |
| **Domotica 1-clic, Matter Multi-Admin & Accesso AI 1-clic (OpenRouter OAuth PKCE)** | **Fasi 40–42** | **`v7.6.0 → v7.8.2`** | **Completato e rilasciato** |
| **Aria/Pollini, Energia 2.0 (ARERA/Fronius/3EM), Push/Tailscale, WebDAV/SearXNG, OSRM/Obsidian/Paperless/Media LAN, Voce Offline 1-clic & Sync Cloud E2EE** | **Fasi 43–55 + Patch** | **`v7.9.0 → v9.1.1`** | **Completato e rilasciato** |

- **Ultima release taggata:** **`v9.1.1`** (27/12/2026) · **Ultimo commit su `main`:** `e6b96eb` (28/12/2026 — pubblicazione disaccoppiata da `build-apple` + backfill `release-apple.yml`).
- **Prossimo passo:** nessuna voce aperta in [`TODO.md`](TODO.md); monitorare il backfill automatico Apple (`release-apple.yml`) ed eventuali nuove funzionalità o verifiche su dispositivi reali.

---

## 5. Changelog Recente (`v5.5.0 → v9.1.1`)

### Post-`v9.1.1` (`e6b96eb`) — Hardening CI/CD macOS/iOS & Backfill Automatico (28/12/2026)

- **Pubblicazione disaccoppiata da `build-apple` (`.github/workflows/release.yml`, `scripts/release/publish-release.sh`, `scripts/release/update-apple-note.sh`):** il job `Pubblica GitHub Release` pubblica subito Windows, Linux, Android/Fire TV/Auto e Vega OS appena i 6 job core sono verdi, anche se `build-apple` resta cancellato in coda sui runner `macos-latest` arm64, gestendo note idempotenti in release.
- **Backfill automatico Apple (`.github/workflows/release-apple.yml`):** gira ogni 3 ore (`17 */3 * * *`) o su `workflow_dispatch`; se mancano `.dmg`/`.ipa` sull'ultima release pubblicata compila solo gli artefatti mancanti (`--only-macos`/`--only-ios`), li allega e rimuove il banner di attesa (`0` minuti macOS se già completa).
- **Riduzione contesa runner (`.github/workflows/tauri-check.yml`):** `apple-check` spostato su PR, `workflow_dispatch` e cron notturno (`04:23 UTC`), saltandolo sui push diretti su `main`.

### `v9.1.1` — Patch Cloud Sync E2EE: PAT, Client ID/Secret & Guardia Anti-Wipe (27/12/2026)

- **Export/import credenziali BYO & AI extra (`vault.rs`, `storage/mod.rs`):** aggiunte le allowlist condivise `is_syncable_smarthome_token()`, `is_syncable_extra_ai_token()` e `is_syncable_extra_token()`. Quando `include_keys == true` (passphrase E2EE ≥ 8 caratteri), il payload `chiavi` include ora anche `google_client_id`, `google_client_secret`, `microsoft_client_id` e `extra_ai_tokens` (`openrouter_api_key`, `mistral_api_key`, `github_models_api_key` PAT). `refresh_token` OAuth, `cloud_sync_passphrase` e `mesh_pin:*` restano sempre esclusi; in `merge` un account Google/Microsoft connesso localmente con Client ID built-in non viene mai sovrascritto.
- **Merge connettori domotica affidabile (`smarthome_connectors/mod.rs`, `storage/mod.rs`):** introdotto `updated_at` su `StoredConnectorMeta` (aggiornato in `configure_connector`). `merge_smarthome_backup_section` confronta ora `max(updated_at, last_sync)` e integra eventuali chiavi `values` non segrete mancanti o vuote (es. `client_id`, `access_id`, `server_uri`, `country_code`).
- **Persistenza toggle `set_cloud_include_keys` (`cloud_sync/mod.rs`, `lib.rs`, `core_cloud.rs`, `web_bridge.rs`, 5 transport, `StorageModal.tsx`):** spuntare/deselezionare l'inclusione di chiavi/PAT/Client ID&Secret aggiorna subito `cloud_sync_include_keys` in `vault.enc` preservando intatta la passphrase salvata (rollback automatico su errore).
- **Guardia anti-wipe & conteggio reale (`cloud_sync/mod.rs`, `vault.rs`):** `backup_envelope_includes_keys()` rileva in modo rapido se lo snapshot remoto contiene già segreti cifrati E2EE e li preserva durante un `sync` bidirezionale se la passphrase è disponibile; il riepilogo upload usa `count_syncable_secrets()`.
- **Test aggiunti:** `test_backup_sync_pat_client_id_secret_e_guardie` (`storage/tests.rs`) e `test_set_sync_include_keys_preserva_passphrase` (`cloud_sync/tests.rs`) → **`139/139` test Rust**, **`14/14` E2E**, `clippy` 0 warning.

### `v9.1.0` — Fase 55: Voce Offline 1-Clic, `Kokoro`/`Piper`, Menu a 3 Livelli & Etichette Uniformi (27/12/2026)

- **Voce 100% offline guidata (`local_voice.rs`, `types.rs`, `VoicesModal.tsx`, `device_smarthome.rs`, `web_bridge.rs`):** percorsi reali `voice_models_dir`/`voice_bin_dir` + `Apri cartella`, download 1-clic modelli Hugging Face (`Whisper Tiny/Base/Small`, `Piper Paola/Riccardo`) in griglia 2 colonne, installazione 1-clic binari `whisper-cli`/`piper` (via `tar.exe` + fallback PowerShell), `kokoro_voice`/`kokoro_speed` + script opzionali `integrations/kokoro/`, dropdown `Modello Piper (.onnx)` e toggle a sinistra per `URL Kokoro/Whisper HTTP esterno`.
- **Menu riorganizzato & UX (`HudControls.tsx`, `static/styles/01–06.css`):** gerarchia `Chat` / `Strumenti` (incluso `Centro Ops`) / `Sistema → Info, Configurazione, Impostazioni → Aspetto, Voci, Chiavi, Backup` a flyout cascata; contrasto badge notifiche tema chiaro (`#ffffff`); stile globale etichette form uniformato (`var(--font-body)`, `0.84rem`, `color: var(--text)`). **`137/137` test Rust**, **`14/14` E2E**.

### `v9.0.1` — Fase 54: System Tray con Toggle Desktop & Icone SDF, Pulsanti `Live`/`TV` Solo-Icona (27/12/2026)

- **System Tray desktop (`src-tauri/src/tray_icons.rs`, `src-tauri/src/lib.rs`):** spostati `Avvio automatico PC` e `Scorciatoia globale` dal sottomenu `Sistema` nel tray menu con icone SDF RGBA 24×24 pure in Rust e sync bidirezionale (`TrayMenuState`, `atlas://desktop-prefs-changed`).
- **Pulsanti HUD `Live` e `TV` (`HudControls.tsx`):** `Modalità TV` spostata nell'angolo in alto a sinistra accanto a `Live` come pulsanti quadrati solo-icona (`36×36` desktop / `34×34` mobile) con tooltip (`title`/`aria-label`). **`135/135` test Rust**, **`14/14` E2E**.

### `v9.0.0` — Fase 53: Persistenza Energia/`OSRM`/`Obsidian`, `Tailscale` & `LG webOS SSAP` (27/12/2026)

- **Persistenza `kv_meta`:** salvataggio stabile endpoint `Fronius`/`Shelly Pro 3EM`, coordinate `OSRM` Casa↔Lavoro e percorso `Obsidian` Vault con parità completa IPC/Web/5-transport.
- **Rete & Media LAN:** pannello **`Tailscale`** (`#ops-tailscale-card`, `tailscale status --json`) nel Centro Ops e builder payload **`LG webOS SSAP`**.
- **CI & Pulizia Release:** timeout `apple-check` portato a `45` min; eliminate 27 release GitHub intermedie mantenendo 12 milestone e tutti i tag Git. **`135/135` test Rust**.

### `v8.8.0` — Fase 52: Discovery `/models` `Mistral`/`GitHub Models`, `ai/web_search.rs` & Diagnostica HTTP (27/12/2026)

- **Discovery live provider extra (`models.rs`):** aggiunti `fetch_extra_openai()` e `parse_extra_openai_models()` in `sync_all()` per **`mistral`** e **`github_models`** (filtro automatico `embed`/`whisper`/`tts`, fallback sicuro al modello gratuito default), con unit test `test_parse_extra_openai_models` (`132` test Rust totali).
- **Modularizzazione `ai/web_search.rs`:** estratti `re_html_tags`, `re_ddg_title`, `re_ddg_snippet`, `decode_html_entities` e `clean_ddg_url` fuori da `ai/mod.rs`.
- **Diagnostica errori (`httpTransport.ts`):** aggiunto `console.debug` sul fallback `probeHttpBridge()`.

### `v8.7.0` — Fase 51: Mini-UI Complete per `OSRM`, `Fronius`/`3EM`, `Kodi`/`Jellyfin`, `Paperless-ngx` & `Mistral`/`GitHub Models` (27/12/2026)

- **Nuove mini-UI in `ExtraIntegrationCards.tsx` (tutte lazy):**
  - `#proactive-osrm-card` (`proactivePlugin.tsx`): stima percorso Casa↔Lavoro via `OSRM`.
  - `#smarthome-solar-3em-card` (`smarthomePlugin.tsx`): lettura locale **Fronius Solar API v1** & **Shelly Pro 3EM**.
  - `#smarthome-media-lan-card` (`smarthomePlugin.tsx`): controlli **Kodi** (`Play/Pausa`, `Stop`, `Mute`) & sessioni **Jellyfin**.
  - `#paperless-docs-card` (`knowledgePlugin.tsx`): elenco documenti recenti **Paperless-ngx**.
  - `#extra-ai-keys-card` (`ApiKeysModal.tsx`): chiavi Vault cifrate per **Mistral AI Free Tier** e **GitHub Models** (nuovi comandi `get_extra_ai_keys_status` / `save_extra_ai_key` su backend, Web Bridge e tutti i 5 transport).

### `v8.6.1` — Patch Cross-Compile iOS (`ops_automation.rs`) (27/12/2026)

- **Fix type inference iOS (`ops_automation.rs`):** esplicitato `let mut vpn_interfaces: Vec<String> = Vec::new();` così che su target `aarch64-apple-ios` (dove il loop `sysinfo::Networks` è escluso via `#[cfg]`) il compilatore non inferisca `Vec<str>` su `classify_vpn_kind(n)`.

### `v8.6.0` — Fase 50: Wiring Runtime Completo, Mock HTTP Test, `SECURITY_AUDIT §7` & Split CSS `05/06` (27/12/2026)

- **Ricerca web `SearXNG` live (`ai/mod.rs`):** `cerca_online_con_store()` interroga prima l'istanza `SearXNG` configurata e ripiega automaticamente su DuckDuckGo HTML + Wikipedia IT.
- **Backup `WebDAV` / `Nextcloud` live (`atlas-core/src/lib.rs`, `web_bridge.rs`, 4 transport, `ExtraIntegrationCards.tsx`):** esposti `upload_backup_webdav` / `restore_backup_webdav` e aggiunti i pulsanti **`Carica ora`** e **`Ripristina`** in `#storage-webdav-card`.
- **Provider AI aggiuntivi (`ai/mod.rs`):** instradamento live OpenAI-compatible per **`mistral`** e **`github_models`** dal Vault locale.
- **Nuovi endpoint live (`atlas-core/src/lib.rs`, `commands/device_smarthome.rs`):** `estimate_travel_time` (`OSRM`), `probe_solar_fronius`, `probe_shelly_3em`, `list_paperless_docs`, `control_kodi_lan`, `list_jellyfin_sessions`.
- **Qualità, Sicurezza & CSS:** aggiornata Sezione 7 di [`SECURITY_AUDIT.md`](SECURITY_AUDIT.md), aggiunti `console.debug` in `ExtraIntegrationCards.tsx`, diviso `05-smarthome-features-design.css` (`2.968` righe) in `05-smarthome-features-design.css` (`1.255`) + `06-ops-stage-design-system.css` (`1.714`) e aggiunti `2` mock HTTP TCP integration test (`test_searxng_e_webdav_http_mock`, `test_push_http_mock`).

### `v8.5.0` — Fase 49: Pannelli UI & Bridge IPC completi per `v8.1–v8.3` (27/12/2026)

- **Bridge completo (`atlas-core`, `commands/device_smarthome.rs`, `web_bridge.rs`, 4 transport):** esposti gli 8 metodi `get_push_config`, `save_push_config`, `test_push_notification`, `get_webdav_config`, `save_webdav_config`, `get_searxng_url`, `save_searxng_url` e `inspect_obsidian_vault`.
- **Nuovo componente `frontend/src/ui/components/ExtraIntegrationCards.tsx`:** montate le card compatte WCAG AA `#ops-push-notify-card` (`opsPlugin.tsx`), `#storage-webdav-card` (`StorageModal.tsx`), `#searxng-config-card` (`ApiKeysModal.tsx`) e `#obsidian-vault-card` (`knowledgePlugin.tsx`).
- **Scanner QR Matter (`smarthomePlugin.tsx`):** pulsante `QR` (`BarcodeDetector` via `qrScanner.ts`) dentro `#smarthome-matter-card` per leggere direttamente codici `MT:...` da foto o fotocamera.

### `v8.4.0` — Fase 48: Modularizzazione Finale (`ai`/`storage`/`cloud_sync`) & E2E Estesi (27/12/2026)

- **Modularizzazione test `atlas-core`:** estratti i blocchi `#[cfg(test)] mod tests` da `ai.rs`, `storage.rs` e `cloud_sync.rs` nelle rispettive cartelle modulo (`mod.rs` + `tests.rs`), snellendo sensibilmente i 3 file più grandi del core senza modificare l'API pubblica.
- **Test E2E estesi (`frontend/e2e/atlas.spec.ts`):** aggiunto test per apertura e chiusura modali **`Routine & Focus`** e **`Hub Conoscenza`** (`14/14` Playwright E2E su Desktop + Mobile Chromium).
- **Consolidamento:** completata l'intera roadmap **`v7.9.0 → v8.4.0` (Fasi 43–48)** con `clippy --workspace --all-targets -- -D warnings` a `0` warning e `129/129` test Rust verdi.

### `v8.3.0` — Fase 47: Mobilità `OSRM`, `Obsidian`, `Paperless-ngx`, Media LAN & Scanner QR (27/12/2026)

- **Nuovo modulo `atlas-core/src/ecosystem_connectors.rs`:**
  - **Mobilità (`OSRM`):** stima tempo/distanza auto tra coordinate GPS senza chiavi (`parse_osrm_route`, `estimate_travel_osrm`).
  - **Vault `Obsidian` locale & `Paperless-ngx`:** rilevamento `.obsidian/`, parsing tag frontmatter YAML e parser `/api/documents/`.
  - **Media LAN (`Kodi` / `Jellyfin`):** payload JSON-RPC `PlayPause`/`Stop`/`Mute` e parser sessioni attive `/Sessions`.
  - Aggiunti `3` unit test (`129` test Rust totali).
- **Scanner QR nativo (`frontend/src/core/qrScanner.ts`):** wrapper `BarcodeDetector` a zero dipendenze esterne con fallback sicuro per codici Matter `MT:...`, Wi-Fi e link.

### `v8.2.0` — Fase 46: `WebDAV` / `Nextcloud`, `SearXNG` & Provider AI Open/Free (27/12/2026)

- **Nuovo modulo `atlas-core/src/selfhost_integrations.rs`:**
  - **Backup Sync E2EE `WebDAV` / `Nextcloud`:** `PUT`/`GET` `.atlasbak` con controllo anti-traversal (`..`/`\\`) e password solo nel Vault AES-256-GCM (`webdav_sync_password_v1`).
  - **Ricerca web `SearXNG` self-hosted:** URL opzionale configurabile, parser JSON `parse_searxng_results()` con filtro schema `http/https`.
  - **Provider AI aggiuntivi gratuiti:** descrittori OpenAI-compatible `EXTRA_AI_PROVIDERS` (**Mistral AI Free Tier** e **GitHub Models**).
  - Aggiunti `2` unit test (`126` test Rust totali).

### `v8.1.0` — Fase 45: Notifiche Push Remoto (`ntfy.sh` / `Gotify`) & `Tailscale` / `WireGuard` (27/12/2026)

- **Nuovo modulo `atlas-core/src/push_notify.rs`:** invio push remoto gratuito e self-hostable via **`ntfy.sh`** e **`Gotify`**, validazione URL (`http://`/`https://`), token cifrato esclusivamente nel Vault AES-256-GCM (`push_notify_token_v1`), collegamento automatico agli alert freschi domotica (`critical`/`warning`) e `2` unit test (`124` Rust totali).
- **Rilevamento `Tailscale` / `WireGuard` (`ops_automation.rs`):** helper puro `classify_vpn_kind()` e avvisi espliciti in `get_network_security_snapshot()` senza subprocess esterni.

### `v8.0.0` — Fase 44: Energia 2.0 (ARERA `F1/F2/F3` Offline, **Fronius Solar** & **Shelly Pro 3EM**) (27/12/2026)

- **Nuovo modulo `atlas-core/src/energy_plus.rs`:** calcolo deterministico **offline** delle fasce orarie **ARERA (`F1`, `F2`, `F3`)** con festività nazionali italiane fisse e consigli elettrodomestici; parser locali **Fronius Solar API v1** (`GetPowerFlowRealtimeData.fcgi`) e **Shelly Pro 3EM / EM** (`EM.GetStatus` trifase), con `3` nuovi unit test (`122` test Rust totali).
- **Dashboard & Voce Casa 3.1 (`types.rs`, `smarthome.rs`, `smarthomePlugin.tsx`):** aggiunti `arera_band`, `arera_label`, `arera_tip` a `SmartHomeEnergySummary`, inclusione in `format_smarthome_prompt_block` e pillola `Fascia F1/F2/F3` in `#smarthome-energy-dashboard`.

### `v7.9.0` — Fase 43: Qualità dell'Aria & Pollini (`Open-Meteo`) & Failover AI Automatico (27/12/2026)

- **Qualità dell'Aria & Pollini (`types.rs`, `weather.rs`, `frontend/src/core/types.ts`, `weatherPlugin.tsx`):** integrazione gratuita zero-chiavi di `air-quality-api.open-meteo.com/v1/air-quality` (`european_aqi`, scala EEA, `pm2_5`, `pm10`, `ozone` e livello dominante pollini europei), arricchimento best-effort con timeout 4s in `ottieni_meteo`, nuova card `#weather-air-quality-box` in `Meteo` e unit test `test_parse_open_meteo_air_quality_json`.
- **Failover AI automatico cross-provider (`ai.rs`):** introdotto `build_cloud_failover_candidates()` tra i provider cloud gratuiti configurati (`OpenRouter openrouter/free` + `:free` fallback → `Groq` → `Gemini` → `Ollama locale` → `ATLAS Mesh`) su errori `429`/quota/timeout, con unit test `test_build_cloud_failover_candidates`.

### `v7.8.2` — Ottimizzazioni, Modularizzazione, `clippy` Workspace Verde & Nuovi Test (27/12/2026)

- **Bundle Frontend (`frontend/src/core/transport.ts`):** `browserPreviewTransport.ts` (`3.028` righe) reso **lazy** tramite `import()` dinamico → `index-*.js` ridotto da `254,64 kB` (`75,22 kB` gzip) a **`204,13 kB` (`57,47 kB` gzip, `−23,6%`)**.
- **Modularizzazione CSS (`static/style.css` + `static/styles/`):** `9.243` righe suddivise in 5 moduli ordinati (`01-base-hud.css` → `05-smarthome-features-design.css`); output Vite identico byte-per-byte (`index-DjX6V3I0.css`).
- **Modularizzazione Rust (`src-tauri/src/commands/`, `atlas-core/src/smarthome_connectors/`):**
  - `src-tauri/src/lib.rs` ridotto da `3.413` a **`1.137` righe (`−66,7%`)**, con i `175` comandi IPC organizzati in `core_cloud.rs`, `device_smarthome.rs`, `proactive_shell.rs` e `automation_mesh.rs`.
  - `smarthome_connectors.rs` (`4.143` righe) suddiviso in `mod.rs`, `cloud_extra.rs` e `tests.rs` con API `pub(crate)` invariata.
- **Sicurezza & unificazione URL esterni (`commands/core_cloud.rs`, `UserPluginModal.tsx`):** estratto `is_allowed_external_url()` (aggiunti `wa.me`, `web.whatsapp.com`, `t.me`), instradato `UserPluginModal` su `getTransport().openExternalUrl()` e aggiunto log `console.debug` sui fallback di `tauriTransport.ts`/`ApiKeysModal.tsx`.
- **Qualità Rust & CI Apple (`atlas-ffi/src/lib.rs`, `smarthome.rs`, `.github/workflows/`):** convertite/aggiunte le sezioni `/// # Safety` in italiano per tutte le `30` funzioni C-ABI, corretto `std::slice::from_ref`, rimosso l'unico `.unwrap()` non-test in `set_temperature` LG ThinQ (`0` `.unwrap()` runtime) e impostati `timeout-minutes` su `build-apple` (`45`) e `apple-check` (`30`).
- **Test aggiunti:** unit test Rust `test_is_allowed_external_url_allowlist_e_blocchi` (`117/117` Rust totali) e Playwright E2E `openrouter oauth card: avvio, link fallback e feedback inline` (`12/12` Desktop + Mobile Chromium).

### `v7.8.1` — Patch OpenRouter OAuth PKCE: Apertura Browser & Feedback Inline (27/12/2026)

- **Allowlist `open_external_url` (`src-tauri/src/lib.rs`):** estesa a `https://openrouter.ai/`, ai portali ufficiali AI (`aistudio.google.com`, `console.groq.com`, `platform.openai.com`, `console.anthropic.com`) e agli URL OAuth Home Assistant (`/auth/authorize?`, privi di spazi o caratteri di controllo); allineata la docstring di sicurezza.
- **Apertura browser nativa (`ApiKeysModal.tsx`, `smarthomePlugin.tsx`):** sostituito `window.open` diretto con `getTransport().openExternalUrl(url)` (`ShellExecuteW` su Windows / Intent su Android), evitando il blocco di WebView2 dopo chiamate `async`, con link manuale di fallback `openrouter.ai/auth ↗` nella card OpenRouter.
- **Feedback inline & resilienza PKCE (`ApiKeysModal.tsx`, `atlas-core/src/models.rs`):** aggiunti `orMsg`/`orMsgKind` visibili direttamente dentro `#openrouter-oauth-card` (senza scorrere in fondo al form), stato pulsante dedicato (`Apertura...` / `Verifica...`), taglio di eventuali frammenti `#...` da `extract_openrouter_code` e consumo di `OPENROUTER_PKCE_VERIFIER` solo dopo il salvataggio riuscito della chiave nel Vault.

### `v7.8.0` — Fase 42: Accesso AI 1-clic (**OpenRouter OAuth PKCE** & Chiavi Semplificate) (27/12/2026)

- **Provider OpenRouter (`models.rs`, `ai.rs`, `storage.rs`):** OAuth 2.0 **PKCE `S256`** gratuito senza `Client Secret`, salvataggio chiave nel Vault AES-256-GCM (`openrouter_api_key`), discovery prioritaria dei modelli `:free` e streaming SSE OpenAI-compatible.
- **UX `ApiKeysModal` semplificata:** card 1-clic **`#openrouter-oauth-card`**, rimosso badge `OBBLIGATORIA` da Gemini, **AI Locale** sempre visibile e sezione richiudibile **"Chiavi API Manuali (utenti esperti)"** con pulsante `Incolla` e link diretti ai portali ufficiali.

### `v7.0.2` — Chiarimento Tuya, Connettore **EZVIZ** & Supporto **Amazfit / Zepp** (23/12/2026)

- **SmartLife / Tuya (`smarthome_connectors.rs`):** badge aggiornato a **`Gratuito (rinnovabile) / LAN`** con nota esplicita sulla differenza tra accordi partner Alexa/Google e `iot.tuya.com` (estensione gratuita *IoT Core* rinnovabile ogni 6 mesi + opzione `local_key` LAN).
- **EZVIZ (`smarthome_connectors.rs`):** aggiunto come 10° connettore live (`open_platform` gratuita `POST /api/lapp/token/get` + `/device/list`, e modalità `rtsp_lan` locale) con unit test `test_parse_ezviz_devices` (`108` test Rust totali).
- **Amazfit / Zepp OS & Gadgetbridge (`MainActivity.kt`, `systemPlugin.tsx`, `integrations/wearables/amazfit-zepp/README.md`):** rilevamento nativo `com.huami.watch.hmwatchmanager` e `nodomain.freeyourgadget.gadgetbridge` nella diagnostica `Wearable` + guida mini-app Zepp OS v3+ via Web Bridge LAN.

### `v7.0.1` — Patch Fire TV: Tasto `BACK`, Focus D-pad & Memoria Tile GPU (23/12/2026)

- **Tasto `BACK` nativo (`MainActivity.kt`, `App.tsx`):** `onBackPressed()` interroga `window.__atlasHandleBack()` e chiude la modale in primo piano prima di uscire dall'app.
- **Navigazione D-pad (`tvNavigation.ts`):** `findNextFocusable` privilegia ora i candidati che condividono la stessa riga/colonna (`overlap > 6px`), così `DPAD_LEFT` da `Avanti` passa direttamente a `Salta`.
- **Memoria GPU TV (`style.css`):** disabilitato `backdrop-filter: blur(...)` in `body.mode-tv` / `body.tv-mode` per ridurre la pressione sui tile Chromium su Fire TV 2 GB RAM.

### `v7.0.0` — Fase 35: Dashboard Consumi, Voce Casa 2.0 & Audit Sicurezza (23/12/2026)

- **Dashboard Energetica (`smarthomePlugin.tsx`):** card `#smarthome-energy-dashboard` in `Stanze & Controlli` con conteggio dispositivi attivi, potenza istantanea totale (`W`), suddivisione top stanze, timer residui elettrodomestici `lg_thinq` e pulsante **`Chiedi in Chat`**.
- **Voce Casa 2.0 (`smarthome.rs`):** `format_smarthome_prompt_block` include ora consumo totale `W`, potenza per dispositivo e `tempo_residuo` elettrodomestici.
- **Sicurezza (`SECURITY_AUDIT.md`):** esteso l'audit con la revisione completa di `smarthome_connectors.rs`, firme HMAC pure, guardrail serrature e notifiche `WearableExtender` immutabili.

### `v6.8.0` — Fase 34: Supporto Dispositivi Wearable & Probe Health Connect (23/12/2026)

- **Notifiche Wearable (`MainActivity.kt`, `patch-android-manifest.mjs`):** aggiunti `showWearableNotification()` (`Notification.WearableExtender()` con azioni rapide `Briefing`, `Focus` e `Voce`, `PendingIntent.FLAG_IMMUTABLE`) e `getWearableStatus()` (rilevamento Wear OS / Galaxy Wearable / Health Connect).
- **Diagnostica UI (`systemPlugin.tsx`, `integrations/wearables/README.md`):** pillola live **`Wearable`** e pulsante **`Invia Test su Smartwatch`** in `Info → DIAGNOSTICA SERVIZI` + documentazione architetturale Data Layer / Health Connect / watchOS.

### `v6.7.0` — Fase 33: BTicino/Legrand OAuth, Vimar, AVE, TP-Link Tapo, SwitchBot & Deduplica LAN/Cloud (23/12/2026)

- **Connettori Italiani & Extra (`smarthome_connectors.rs`):** tutti e `9` i connettori del catalogo ora sono `live_implemented: true` (**BTicino/Legrand** OAuth 2.0 Netatmo Connect con rotazione `refresh_token`, **Vimar** By-me Plus LAN + guida HomeKit Bridge, **AVE** webserver locale, **TP-Link Tapo** LAN/Matter, **SwitchBot** v1.1 HMAC-SHA256 Base64).
- **Deduplica LAN ↔ Cloud (`smarthome.rs`):** `deduplicate_smarthome_devices` integrato in `get_state` con priorità `LAN / HA > Cloud ufficiale > BYO / Community`.
- **Test:** aggiunto `test_switchbot_netatmo_e_deduplica_lan_cloud` (`107` unit test Rust totali).

### `v6.6.0` — Fase 32: Connettori Live SmartLife / Tuya & Samsung SmartThings (23/12/2026)

- **SmartLife / Tuya (`smarthome_connectors.rs`):** helper puro RFC 2104 `hmac_sha256_bytes`, firma Tuya OpenAPI v2.0, endpoint regionali, sync/comandi live, rate-limit `2s` e campo Vault opzionale `local_keys_json`.
- **Samsung SmartThings:** REST API v1 (`GET /v1/devices`, `POST /v1/devices/{id}/commands`), `is_critical = true` automatico sulle serrature (`lock`) e avviso trasparente su HTTP `401/403`.
- **Test:** aggiunto `test_tuya_hmac_signature_e_parser_smartthings` (`106` unit test Rust totali).

### `v6.5.0` — Fase 31: Connettori Live Shelly Cloud & LG ThinQ Connect (23/12/2026)

- **Shelly Cloud (`smarthome_connectors.rs`, `smarthome.rs`):** sync reale Gen1/Gen2 con `POST /device/all_status` (relè, luci, tapparelle, sensori e potenza `W`), comandi `/v2/devices/api/set/{switch,cover}`, gestione `429` e pillola UI `API Live`.
- **LG ThinQ Connect:** risoluzione regionale automatica (`api-eic`/`api-aic`/`api-kic`), inventario `GET /devices`, stato ciclo/tempo residuo (`GET /devices/{id}/state`, fino a 12 dispositivi) e comandi `POST /devices/{id}/control`.
- **Test:** aggiunto `test_parse_shelly_cloud_e_lg_thinq` (`105` unit test Rust totali).

### `v6.4.0` — Fase 30: Architettura "Skill Domotica" & Catalogo Connettori Unificato (23/12/2026)

- **Backend (`smarthome_connectors.rs`, `types.rs`, `lib.rs`, `web_bridge.rs`):** catalogo unificato dei `9` ecosistemi (`shelly_cloud`, `lg_thinq`, `bticino_legrand`, `tuya_smartlife`, `smartthings`, `vimar`, `ave_domina`, `tplink_tapo`, `switchbot`), credenziali cifrate solo nel **Vault AES-256-GCM** (`smarthome_conn:<id>:<field>`), rate-limiter in memoria, helper condivisi `upsert_connector_devices` / `remove_connector_devices` e `2` nuovi unit test Rust (`104` totali).
- **Frontend (`smarthomePlugin.tsx`, `style.css`, 4 transport):** sezioni `Hub Home Assistant / Hue` e `Client MQTT Locale` preservate intatte; `Aggiungi Dispositivo LAN Diretto o Alias` evoluta nel catalogo a card **`CONNETTORI & INTEGRAZIONI DOMOTICA`** con badge trasparenza WCAG AA, editor guidato inline e pannello collassabile **`Avanzate: Aggiungi dispositivo LAN manuale / Webhook / Alias`**.

### `v6.3.0` — Fase 29: Widget Home Android, Efficienza RAM & CI Script Check (22/12/2026)

- **Widget Home Android (`AtlasHomeWidgetProvider.kt`, `patch-android-manifest.mjs`, `App.tsx`):** `AppWidgetProvider` nativo leggero (`updatePeriodMillis="0"`, `PendingIntent.FLAG_IMMUTABLE`) con tre azioni rapide **Briefing**, **Focus** e **Voce** collegate ai trigger `widget_briefing`, `widget_focus` e `widget_voice`.
- **Efficienza RAM Android (`MainActivity.kt`):** aggiunti `onTrimMemory`, `onLowMemory` (`clearCache(false)` preservando storage/cookie + notifica JS `window.__atlasMemoryPressure`) e `onDestroy` (`attachedWebView = null`) contro leak di contesto.
- **CI Script Check (`scripts/check/scripts.sh`, `tauri-check.yml`):** nuovo job `scripts-check` che verifica `bash -n`, `node --check` e assenza di `CRLF` (`LF` obbligatorio) su tutti gli script `.sh`/`.mjs` e i patcher mobile.

### `v6.2.0` — Fase 28: Storico Routine, Backup Locale/NAS & Stato Live Domotica (22/12/2026)

- **Storico Esecuzioni Routine (`routinesPlugin.tsx`):** registro locale persistente (`atlas_routine_history_v1`, max `20` voci) popolato da `handleRunRoutine` e `handleEvaluateContext`, con pannello collassabile `Storico esecuzioni`, badge trigger (`Manuale`/`Auto`), stato (`OK`/`Errore`) e pulsante `Pulisci`.
- **Backup Automatico Locale / NAS (`StorageModal.tsx`):** nuovo blocco sotto `ESPORTA BACKUP CIFRATO` con intervallo (`Disattivato`/`Ogni giorno`/`Ogni settimana`), supporto `showDirectoryPicker` (scrittura diretta su disco esterno/NAS con fallback download `.atlasbak`), pulsante `Esegui backup locale ora` e timestamp persistito.
- **Diagnostica Live Domotica (`smarthomePlugin.tsx`, `style.css`):** pillole stato live per **Home Assistant WebSocket** (`HA WS`) e **Broker MQTT v3.1.1** (`MQTT`), pulsanti `Riconnetti HA WS` e `Test MQTT` (ping su `<prefix>/ping`) e stile `.onboarding-pill.is-err` compatibile WCAG AA (Scuro/Chiaro).

### `v6.1.0` — Fase 27: Cloud BYO Guidato, Filtri Documenti, Whisper Continuo & Diagnostica Unificata (22/12/2026)

- **Guida Google BYO (`StorageModal.tsx`):** istruzioni passo-passo per configurare gratuitamente un Client ID OAuth Desktop (modalità *Test* su Google Cloud Console) e sbloccare `drive.readonly` (tutti i file Drive inclusi i condivisi) + Gmail senza audit CASA.
- **Filtri & Ordinamento Documenti (`workspacePlugin.tsx`):** selettori client-side per categoria (`Tutti i tipi`, `Documenti / PDF`, `Fogli`, `Presentazioni`, `Testo / Codice`) e ordinamento (`Più recenti`, `Nome A→Z`, `Più grandi`).
- **Registrazione Continua Whisper (`knowledgePlugin.tsx`):** supporto `MediaRecorder` → `transcribeWithLocalWhisper` (pulsante **`Registra (Whisper)`** quando `stt_ready` è attivo) per lunghi verbali offline.
- **Diagnostica Servizi Unificata (`systemPlugin.tsx`):** nuova card `DIAGNOSTICA SERVIZI` in `Info` con stato live di Whisper STT, TTS Offline, Google/Microsoft OAuth (+ badge `BYO attivo`), Web Bridge LAN e permesso `CAMERA` su Android.

### `v6.0.1` — Fix Mobile Android: Permessi Camera/Clipboard, Notifiche, Cloud Docs, Dettatura & Telegram/WhatsApp (22/12/2026)

- **Permessi Fotocamera, Microfono & GPS WebView (`patch-android-manifest.mjs`, `MainActivity.kt`):** aggiunti `android.permission.CAMERA` e feature opzionali `camera`/`camera.autofocus` (`required="false"` per compatibilità Fire TV); implementato `WebChromeClient` (`onPermissionRequest` per `RESOURCE_VIDEO_CAPTURE`/`RESOURCE_AUDIO_CAPTURE`, `onGeolocationPermissionsShowPrompt`) preservando `onShowFileChooser` del client precedente di Tauri (API 26+) e aggiunto `hasCameraPermission()`.
- **Clipboard OS nativa Android (`MainActivity.kt`, `productivityPlugin.tsx`, `QuickOverlayModal.tsx`):** esposti `readClipboard()` e `writeClipboard()` tramite `ClipboardManager` nativo su `window.AtlasAndroid` eliminando `Read permission denied` su Android WebView.
- **Pulsante `Svuota` Notifiche (`App.tsx`, `HudControls.tsx`):** `clearAllNotifications` ora rimuove anche tutti gli alert proattivi attivi (`dismissProactiveAlert`), chiude `briefingToast` e nasconde il briefing corrente dal menu notifiche fino al successivo `forceBriefing`.
- **Loop Infinito `Workspace → Documenti` (`workspacePlugin.tsx`):** introdotto `docsAutoLoadedRef` per eseguire il caricamento iniziale una sola volta per apertura della modale (evitando loop perpetuo con `0` risultati) + gestione errori stringa Tauri IPC.
- **Dettatura Riunioni, Errori Telegram & Nota WhatsApp (`knowledgePlugin.tsx`):** su Android nativo `startRecording()` usa ora `AtlasAndroid.startVoiceRecognition()` (salvando e ripristinando i callback chat) per trascrivere realmente nella textarea; introdotto `extractErrMsg()` per mostrare i veri errori Tauri IPC (`string`), pre-check token `@BotFather` e nota trasparente sui limiti di WhatsApp (solo invio rapido `wa.me`, nessuna API gratuita di lettura chat personali).

### `v6.0.0` — Fase 26: Onboarding Guidato, Audit Sicurezza, Commenti Integrali & Suite `scripts/` (22/12/2026)

- **Suite Script Multipiattaforma & CI Semplificata (`scripts/`, `package.json`, `release.yml`, `tauri-check.yml`):** creati `22` script modulari (`start/`, `check/`, `build/`, `release/`, `maintenance/` + `scripts/README.md`) con riduzione di `-362/+88` righe duplicate nei workflow GitHub Actions e alias npm (`start`, `check:all`, `doctor`, `clean`, `version:set`, `adb`).
- **Documentazione Integrale del Codice (`AGENTS.md`, `91` file sorgente):** aggiunto standard permanente di commenti abbondanti, chiari ed esaustivi in italiano su tutto il codice sorgente (`+11.989/-1.153` righe di soli commenti, zero modifiche eseguibili).
- **Audit Sicurezza & Hardening ([`SECURITY_AUDIT.md`](SECURITY_AUDIT.md)):**
  - `web_bridge.rs`: header HTTP di sicurezza (`nosniff`, `DENY`, `no-referrer`), `DefaultBodyLimit::max(16 MiB)`, blocco `/api/mesh/exchange` non-loopback se `!lan_enabled` (cap `8 MiB`), filtro `\\`/`\0` sugli asset statici.
  - `mcp.rs`: validatori `validate_mcp_endpoint()` e `validate_mcp_stdio_command()` su `upsert_server`, `http_exchange` e `stdio_exchange`.
  - `mesh_plugins.rs`: verifica `symlink_metadata`, `parent == dir`, limiti campi/azioni (`20`) / template (`4000`) e PIN minimo `6` caratteri.
  - `device_control.rs`: estesa blacklist credenziali (`id_ecdsa`, `id_dsa`, `credentials.json`, `.npmrc`, `.pypirc`, `.netrc`, `cookies.sqlite`, `login data`, `service-account*.json`, `.aws`, `.kube`).
- **Onboarding Guidato (`OnboardingModal.tsx`, `App.tsx`, `HudControls.tsx`, `style.css`, `atlas.spec.ts`):** wizard in 4 passaggi (Tema Scuro/Chiaro/Auto, AI Locale/Cloud, stato Whisper/Kokoro/Piper, Meteo e Backup/ATLAS Mesh) mostrato al primo avvio senza chiavi (`atlas_onboarding_done`) e riapribile da `Sistema → Guida iniziale` (`8/8` Playwright E2E superati).
- **Verifica Android reale (`adb`):** testata `v5.7.0` su **`V2550` (`10AG330GSL0021N`, Android 17 / SDK 37, `arm64-v8a`)**: aggiornamento in-place `5.6.0 → 5.7.0` (`versionCode=5007000`), cold launch `329 ms`, zero crash/errori logcat, permessi concessi (`POST_NOTIFICATIONS`, GPS, `RECORD_AUDIO`), `ACTION_ASSIST`, `AtlasQuickTileService` e `AtlasCarAppService` (`gearhead` presente) e verifica visiva HUD / `Fluid Orbit 3C`.

### `v5.7.0` — Fase 25: Timeline Giornaliera, Trigger Multi-Condizione & Report PDF Ricchi (22/12/2026)

- **Trigger Multi-Condizione (`types.rs`, `routines.rs`, `lib.rs`, `routinesPlugin.tsx`):** `weather_condition`, `voice_phrase`, `require_all_conditions` (AND/OR), `weather_matches_condition()`, `find_due_routines_multi()` con `cached_weather_if_fresh(&self.store, 3600)` e test `test_trigger_multi_condizione_meteo_e_voce` (`94` `atlas-core`, `102` totali).
- **Report PDF A4 Anti-XSS (`frontend/src/core/reportExport.ts`):** esportazione impaginata con escape HTML completo e fallback iframe nascosto per Briefing, Timeline e Verbali riunioni.
- **Timeline Giornaliera & Pulsanti PDF (`proactivePlugin.tsx`, `knowledgePlugin.tsx`, `style.css`):** sezione `#daily-timeline-section` in Briefing + pulsanti `PDF` su Briefing, Timeline e schede riunione.

### `v5.6.0` — Fase 24: Voce Locale 100% Offline (`Whisper` STT + `Piper` / `Kokoro` TTS) (22/12/2026)

- **Modulo Rust `local_voice.rs` (`atlas-core`, `types.rs`, `lib.rs`):** `LocalVoiceService` senza nuove dipendenze Cargo (config in `kv_meta`), discovery `<data_dir>/voice_bin/` e `voice_models/` (`*.bin`, `*.onnx`), `multipart/form-data` RFC 7578 puro per Whisper HTTP, CLI `whisper-cli`/`piper` (`stdin`, `CREATE_NO_WINDOW`), client Kokoro-FastAPI (`:8880`) con voci italiane (`if_sara`/`im_nicola`) e `2` nuovi unit test (`101` totali).
- **Fallback TTS & UI (`lib.rs`, `web_bridge.rs`, `localVoice.ts`, `VoicesModal.tsx`):** fallback automatico `Gemini TTS → Kokoro/Piper → Web Speech`, `Content-Type: audio/wav` dinamico su `/api/tts` e pannello `VOCE 100% OFFLINE` in `VoicesModal`.

### `v5.5.0` — Fase 23: Qualità, Accessibilità WCAG AA, Avvio Rapido & Fix `apple-check` (22/12/2026)

- **Accessibilità Modali & Contrasto (`DraggableModal.tsx`, `style.css`, `fluidOrbitRenderer.ts`):** `role="dialog"`, `aria-modal`, `aria-labelledby`, focus trap e ripristino focus; contrasti Light Mode WCAG AA corretti (`#0369a1`, `#047857`, `#4b5563`); `prefers-reduced-motion` globale e pausa live Canvas.
- **Avvio Rapido, Benchmark & CI (`frontend/index.html`, `5af37e5`):** Google Fonts asincroni non-bloccanti + `<meta name="color-scheme">`; verifica live Ollama `qwen2.5:1.5b` (`4.4s` freddo / `~0.9s` caldo); azzerati 4 warning iOS e 2 lint `clippy` (CI `5/5` verde).

---

## 6. Archivio Release Precedenti (`v1.0.0 → v5.4.5`)

### 6.1 Era `v5.0.0 → v5.4.5` (AI Locale Multipiattaforma, FFI, SLM, Consolidamento)

- **`v5.4.5` (21/12/2026):** streaming nativo Ollama `/api/chat` (`keep_alive: "20m"`, `num_ctx`/`num_predict` per Rapido/Profondo, fallback `/v1/chat/completions`), `build_compact_local_system_instruction`, fix allineamento `#btn-studio-vision-inline`, isolamento Playwright dal Web Bridge e fix `clippy` macOS (`system.rs`).
- **`v5.4.4` (18/12/2026):** fix compilazione/warning `aarch64-apple-ios` (`productivity.rs`, `device_control.rs`, `system.rs`), job CI `apple-check`, caching release + gating pubblicazione in `release.yml` e `[profile.dev]` snello in `Cargo.toml`.
- **`v5.4.3` (18/12/2026):** fix altezza `.font-sample` e `<select>` Light Mode in `style.css`, pulizia HTML5 (`frontend/index.html`), `@types/node` + `forceConsistentCasingInFileNames` e zero avvisi `markdownlint` / `cspell.json`.
- **`v5.4.2` (18/12/2026):** rimozione duplicazioni in `opsPlugin.tsx`/`weatherPlugin.tsx`, abilitazione `noUnusedLocals`/`noUnusedParameters`/`noFallthroughCasesInSwitch`, rimozione `.unwrap()` in `weather.rs` e fallback `Response.error()` in `sw.js`.
- **`v5.4.1` (18/12/2026):** fix `clippy::needless_return` cross-platform (Linux/macOS/Android) e pulizia compatibilità CSS cross-browser (`--cyan-soft`/`--cyan-border`).
- **`v5.4.0` (18/12/2026 — Fase 22):** pillola Meteo HUD cached/offline con cache SQLite (`atlas_weather_cache_v1`) e handoff verso `ProactiveService` al boot; aggiunto `test_integrazione_http_reale_web_bridge` e 3° scenario Playwright Desktop+Mobile.
- **`v5.3.0` (18/12/2026 — Fase 21):** auto-discovery `mDNS` Wi-Fi dei nodi Mesh/Ollama + responder UDP in `web_bridge.rs`, runner GGUF `embedded-slm` reale, bridge Swift `AtlasIosSlmBridge.swift` + Android ML Kit GenAI/MediaPipe e badge diagnostico stadio AI in chat (`96` test Rust).
- **`v5.2.0` (18/12/2026 — Fase 20):** rimozione asset transitori (`samples/`, `debug.log`) e CSS orfani, zero-warning `cargo clippy --all-targets -- -D warnings` con gate CI, parità `atlas-ffi` / `AtlasVegaTurboModule` / `VegaTransport` (`3` test FFI).
- **`v5.1.1` (17/12/2026):** fix `import java.io.File` in `MainActivity.kt` per build Kotlin Android.
- **`v5.1.0` (17/12/2026):** meteo resiliente (HTTP/1.1, Nominatim, `wttr.in` fallback, scheduler su timestamp) e **Roadmap AI Locale / Ollama Multipiattaforma** completa: Livello 1 Desktop (`local_ai.rs`, `install.{ps1,sh}`), Livello 2 LAN via `/api/local-ai/*` con `X-Atlas-Mesh-Pin` e Livello 3 On-Device (`embedded-slm`, `AtlasAndroid`, `AtlasIos`, fallback deterministico offline).
- **`v5.0.1` (16/12/2026):** consolidamento ambiente dev/E2E (`npm run test:e2e`, `npm run test:rust`), `.gitattributes` LF/CRLF, fix `release.yml` (pubblicazione `workflow_dispatch` e sync `vega-os/manifest.toml`) e rilascio cumulativo v5 con singolo tag.
- **`v5.0.0` (16/12/2026 — Fase 19):** **ATLAS Mesh** P2P LAN cifrata (`/api/mesh/exchange`, AES-256-GCM + PIN 8 cifre/QR), loader sicuro plugin utente JSON (`<data_dir>/plugins/*.json`), suite **Playwright E2E** (`4/4` Desktop+Mobile) e uniformazione design system HUD / ottimizzazione **Gemini 3.x TTS** (cache WAV, cooldown `429`, `tts_client` HTTP/1.1).

### 6.2 Era `v4.0.0 → v4.7.0` (Piattaforma Avanzata, Nucleo Fluid Orbit, Web Companion)

- **`v4.7.0` (16/12/2026 — Fase 18):** connettori **Standard Aperti** puri (`CalDAV/.ics`, `CardDAV/.vcf`, `RSS/Atom`, `IMAP`/`SMTP`) e domotica real-time (`WebSocket HA`, client `MQTT v3.1.1`, auto-discovery `mDNS`).
- **`v4.6.0` (16/12/2026 — Fase 17):** TTS streaming per frasi con "Barge-in" (`streamingTts.ts`), `QuickOverlayModal` contestuale (clipboard + ultimi comandi), vivavoce/Briefing/Domotica su Android Auto e modalità Cinema 10-foot Fire TV.
- **`v4.5.0` (16/12/2026 — Fase 16):** client nativo **MCP** (`http_sse`/`stdio`, permessi `read_only`/`ask_write`/`trusted`) e motore agentico multi-step `Pianifica → Esegui → Verifica`.
- **`v4.4.0` (16/12/2026 — Fase 15):** connettore **AI Locale Offline-First** (`Ollama`/`LM Studio`) e **RAG Locale** incrementale su cartelle autorizzate (SQLite FTS5 + embedding opzionali).
- **Post-`v4.3.0` (16/12/2026):** ottimizzazione CI/CD (`build-apple` unificato, cache allineata a `main`, `actionlint`), fix `Fluid Orbit 3C` in Light Mode, `.mode-grid` mobile su 2 colonne e icone *Obsidian Orbit 3C Pro* con sfera trasparente.
- **`v4.3.0` (16/12/2026):** nucleo Canvas 2D **Fluid Orbit 3C**, code-splitting `React.lazy` (`index` da `626 kB` a `198 kB`), voce `"Riavvia / Reset cache"` nella System Tray, pillola Focus anti-sovrapposizione e `README.md` pubblico.
- **`v4.2.0` (15/12/2026):** finestra Desktop borderless (`decorations: false` + fascia trascinabile + controlli finestra) e modalità tema **`Auto`** sincronizzata su alba/tramonto reali Open-Meteo.
- **`v4.1.0` – `v4.1.1` (15/12/2026):** **Web Companion HTTP/SSE** (`axum` + `HttpTransport`), sottomenu `Chat`, chat full-screen semitrasparente, nucleo gassoso, pulsante `Live` e menu dinamici.
- **`v4.0.0` – `v4.0.7` (14–15/12/2026 — Fasi 10–14):** restyling senza topbar con sottomenu `Sistema` / tachimetri SVG `Info` / continuità trasparente / fluidità mobile (Fase 10), Wake Word & **Studio** (Fase 11), **Routine & Focus** (Fase 12), **Hub Conoscenza** & Telegram/WhatsApp (Fase 13), **Centro Ops** PC/VPN/Git/Browser (Fase 14), oltre a patch UI microfono, fix CI iOS Xcode 26, `BrowserPreviewTransport` e identità/icona ATLAS nei toast multipiattaforma.

### 6.3 Era `v3.0.0 → v3.11.0` (Tauri 2 + Rust Core, System Agent, Domotica)

- **Pulizia Legacy (09/12/2026):** rimossi definitivamente server Node.js/Express, Capacitor, `templates/`, `static/app.js` e `mobile_android/`; migrata build iOS a **Tauri 2 iOS** (`Atlas-iOS-unsigned-vX.Y.Z.ipa`).
- **`v3.8.0` – `v3.11.0` (08–09/12/2026 — Fasi 6–9):** scheduler Cloud & Briefing 2.0 vocale + fix banner mobile (`v3.8.0`), controlli media/volume/luminosità/screenshot/file locali protetti (`v3.9.0`), documenti cloud Google Drive/OneDrive (`v3.10.0`) e **Domotica** Home Assistant + LAN (`v3.11.0`).
- **`v3.3.0` – `v3.7.1` (07–08/12/2026 — Fasi 1–5 System Agent):** profilo dispositivo/launcher app (`v3.3.0`), Workspace Google & Microsoft Graph + OneDrive E2EE + passphrase nel Vault (`v3.4.0`), continuità cross-device con tombstones (`v3.5.0`), motore proattivo/abitudini/notifiche OS (`v3.6.0`), Autostart/Overlay `Ctrl+K`/Assistente Android/Quick Tile/Android Auto proattivo (`v3.7.0`) e fix OAuth nel browser di sistema Android (`v3.7.1`).
- **`v3.0.0` – `v3.2.1` (02–07/12/2026):** architettura unificata **React 19 + Tauri 2 + `atlas-core` + `atlas-ffi`** + Fire TV / Android Auto / Vega OS (`v3.0.0`), fix bootstrap/GPS/cooldown (`v3.0.1`), icone adattive e bridge sensori Android (`v3.0.2`), **SQLite WAL + FTS5 + Vault AES-256-GCM + `.atlasbak` + Google Drive E2EE** (`v3.1.0`), stop TTS auto + icone outline + condivisione real-time DB (`v3.1.1`), appunti per-chat + `WindowInsetsCompat` + indicatore attesa (`v3.2.0`) e fix Tema Chiaro / altezza chat mobile (`v3.2.1`).

### 6.4 Era Storica `v1.0.0 → v2.2.1` (Prototipi Python & Node.js Legacy)

- **`v2.0.0` – `v2.2.1` (01–02/12/2026):** porting intermedio da Python/Flask a Node.js/Express TypeScript con `@google/genai`, cache CI/CD Actions, spegnimento/riavvio gestito e installer Windows (`.exe` NSIS, `.msi` WiX 5.0.2) e Linux (`.deb`, `.rpm`).
- **`v1.0.0` – `v1.5.0` (27/11–01/12/2026):** primi prototipi **ATLAS HUD** (identità, nucleo Nebulosa, chat salvate, telemetria, meteo Open-Meteo, streaming SSE, modalità Rapido/Profondo, multi-provider AI, APK Capacitor firmato persistente e prime pipeline GitHub Actions multipiattaforma).
