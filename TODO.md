# ATLAS — TODO & Roadmap

> **Stato attuale:** ultima release pubblicata **`v9.1.1`** · **Roadmap `v7.9.0 → v9.1.1` (Fasi 43–55 + Patch Cloud Sync E2EE)**: **TUTTE COMPLETATE** · **Pulizia GitHub Releases:** 27 release intermedie rimosse, 12 milestone mantenute, tutti i tag Git preservati.  
> Per architettura, changelog dettagliato e ambienti di sviluppo consultare [`STATO.md`](STATO.md) e [`SECURITY_AUDIT.md`](SECURITY_AUDIT.md).

## Indice

1. [Roadmap `v7.9.0 → v9.1.1` (Fasi 43–55: Ambiente, Energia 2.0, Self-Hosting, Voce Offline & Sync E2EE)](#1-roadmap-v790--v911-fasi-4355-ambiente-energia-20-self-hosting-voce-offline--sync-e2e)
2. [Roadmap `v7.6.0 → v7.8.0` (Fasi 40–42: Domotica & Accesso AI Semplificati)](#2-roadmap-v760--v780-fasi-4042-domotica--accesso-ai-semplificati)
3. [Roadmap `v7.2.0 → v7.5.0` (Fasi 36–39: Energia, Automazioni & E2E)](#3-roadmap-v720--v750-fasi-3639-energia-automazioni--e2e)
4. [Roadmap `v6.4.0 → v7.0.0` (Fasi 30–35: Connettori Domotica & Wearable)](#4-roadmap-v640--v700-fasi-3035-connettori-domotica--wearable)
5. [Roadmap `v6.1.0 → v6.3.0` (Fasi 27–29)](#5-roadmap-v610--v630-fasi-2729)
6. [Roadmap `v5.5.0 → v6.0.0` (Fasi 23–26)](#6-roadmap-v550--v600-fasi-2326)
7. [AI Locale, FFI & Consolidamento `v5.1.0 → v5.4.5` (Fasi 20–22)](#7-ai-locale-ffi--consolidamento-v510--v545-fasi-2022)
8. [Piattaforma Avanzata `v4.4.0 → v5.0.0` (Fasi 15–19)](#8-piattaforma-avanzata-v440--v500-fasi-1519)
9. [Funzionalità Core & Restyling `v3.8.0 → v4.3.x` (Fasi 6–14)](#9-funzionalità-core--restyling-v380--v43x-fasi-614)
10. [Bugfix Risolti](#10-bugfix-risolti)

---

## 1. Roadmap `v7.9.0 → v9.1.1` (Fasi 43–55: Ambiente, Energia 2.0, Self-Hosting, Voce Offline & Sync E2EE)

- [x] **Fase 43 (`v7.9.0`):** Qualità dell'Aria & Pollini (`Open-Meteo Air Quality`, zero chiavi) + Failover AI automatico cross-provider (`OpenRouter :free → Groq → Gemini → Ollama`).
- [x] **Fase 44 (`v8.0.0`):** Energia 2.0 — Fasce luce **ARERA F1/F2/F3** offline + consigli LG ThinQ + parser locale **Fronius Solar / Shelly Pro 3EM**.
- [x] **Fase 45 (`v8.1.0`):** Notifiche push remoto **`ntfy.sh` / `Gotify`** (alert critici domotica fuori LAN) + stato **`Tailscale` / `WireGuard`** nel Centro Ops.
- [x] **Fase 46 (`v8.2.0`):** Cloud Sync E2EE **`WebDAV` / `Nextcloud`**, ricerca **`SearXNG`** opzionale e provider AI gratuiti (**Mistral** / **GitHub Models**).
- [x] **Fase 47 (`v8.3.0`):** Mobilità (`Nominatim` + `OSRM`), connettore **`Obsidian` / `Paperless-ngx`** nel RAG locale, controlli Media LAN & Scanner QR (`BarcodeDetector`).
- [x] **Fase 48 (`v8.4.0`):** Modularizzazione finale (`ai/`, `storage/`, `cloud_sync/`) & estensione test E2E (`14/14` Playwright).
- [x] **Fase 49 (`v8.5.0`):** Pannelli UI dedicati e bridge IPC/Web/Transport completi per **`ntfy.sh`/`Gotify`**, **`WebDAV`/`Nextcloud`**, **`SearXNG`**, **`Obsidian` vault locale** e **Scanner QR Matter `BarcodeDetector`**.
- [x] **Fase 50 (`v8.6.0`):** Wiring runtime completo (`search_searxng`, `upload/restore_backup_webdav`, `mistral`/`github_models`, `OSRM`/`Fronius`/`Shelly 3EM`/`Paperless`/`Kodi`/`Jellyfin`), `SECURITY_AUDIT.md §7`, split CSS `05/06`, `console.debug` e `2` mock HTTP test (`131/131` Rust).
- [x] **Fase 51 (`v8.7.0`):** 5 mini-UI complete (`OSRM`, `Fronius`/`3EM`, `Kodi`/`Jellyfin`, `Paperless-ngx`, chiavi Vault `Mistral`/`GitHub Models`) + parità su tutti i 5 transport.
- [x] **Fase 52 (`v8.8.0`):** Pulizie opzionali — discovery live `/models` `Mistral`/`GitHub Models`, modulo `ai/web_search.rs` e diagnostica `console.debug` su `probeHttpBridge` (`132/132` Rust).
- [x] **Fase 53 (`v9.0.0`):** Persistenza `kv_meta` endpoint **`Fronius`/`Shelly Pro 3EM`**, coordinate **`OSRM`** Casa↔Lavoro e percorso **`Obsidian`** Vault; pannello **`Tailscale`** (`#ops-tailscale-card`, `tailscale status --json`); payload **`LG webOS SSAP`**; parità IPC/Web/5-transport; timeout CI **`apple-check`** `30 → 45` min; pulizia 27 release GitHub intermedie preservando tutti i tag Git (`135/135` Rust).
- [x] **Fase 54 (`v9.0.1`):** Sottomenu `Sistema` snellito (`Avvio automatico PC` e `Scorciatoia globale` spostati nel System Tray con icone SDF 24×24 su tutte le voci e sync bidirezionale); pulsanti **`Live`** e **`TV`** solo-icona (`36×36`/`34×34`) in alto a sinistra con tooltip (`135/135` Rust, `14/14` E2E).
- [x] **Fase 55 (`v9.1.0`):** Voce 100% offline guidata (`voice_models_dir`/`voice_bin_dir` + `Apri cartella`, download 1-clic modelli Whisper/Piper in griglia 2 colonne, installazione 1-clic binari `whisper-cli`/`piper` via `tar.exe` + fallback PowerShell, `kokoro_voice`/`kokoro_speed` + script `integrations/kokoro/`, dropdown `Modello Piper (.onnx)`, toggle a sinistra URL esterni `Kokoro`/`Whisper`); menu riorganizzato (`Chat` / `Strumenti` / `Sistema → Info, Configurazione, Impostazioni` a flyout cascata); contrasto badge notifiche tema chiaro; stile globale etichette form uniformato (`137/137` Rust, `14/14` E2E).
- [x] **Patch `v9.1.1`:** Sync Cloud E2EE (Google Drive / OneDrive) di PAT e Client ID/Secret (OAuth BYO + connettori domotica + chiavi AI extra), `updated_at` in `connectors_meta`, comando `set_cloud_include_keys` persistito nel Vault, guardia anti-wipe e `count_syncable_secrets()` (`139/139` Rust, `14/14` E2E).

---

## 2. Roadmap `v7.6.0 → v7.8.0` (Fasi 40–42: Domotica & Accesso AI Semplificati)

### Fase 42 (`v7.8.0` — completata e rilasciata) — Accesso AI 1-clic (**OpenRouter OAuth PKCE** & Chiavi Semplificate)

- [x] **Provider OpenRouter (OpenAI-compatible):** OAuth 2.0 **PKCE `S256`** (`openrouter_start_oauth`, `openrouter_finish_oauth`, `openrouter_status`, `openrouter_disconnect`) senza `Client Secret`, chiave salvata nel Vault AES-256-GCM (`openrouter_api_key`), discovery prioritaria dei modelli gratuiti (`:free`) e streaming SSE nativo.
- [x] **UX `ApiKeysModal` semplificata:** rimosso il badge fuorviante `OBBLIGATORIA` da Google Gemini, aggiunta card 1-clic **`#openrouter-oauth-card`**, **AI Locale** sempre visibile senza account e sezione richiudibile **"Chiavi API Manuali (utenti esperti)"** con link diretti portali e pulsante **`Incolla`** dagli appunti.

> **Obiettivo:** rendere l'abbinamento dei dispositivi accessibile anche agli utenti meno esperti senza server cloud centrali né accordi B2B a pagamento, separando la **Modalità Semplice** (1 clic, LAN locale, pairing fisico, OAuth Home Assistant e **Matter Multi-Admin**) dai moduli tecnici per sviluppatori.

### Fase 40 (`v7.6.0` — completata e rilasciata) — Modalità Semplice: "Collega Casa in 1 clic"

- [x] **Vista Semplice predefinita** in `Domotica → Dispositivi & Hub` (`#smarthome-easy-setup`) con auto-scansione LAN guidata e tasto **`Collega`** diretto (nessun IP/URL manuale per Shelly, Philips Hue, WLED, Tasmota e Home Assistant).
- [x] **Pairing automatico Philips Hue:** `pair_hue_bridge` (`POST /api`, gestione guidata errore `101` tasto fisico rotondo entro 30s) e salvataggio chiave nel Vault AES-256-GCM.
- [x] **Login OAuth guidato Home Assistant:** `exchange_ha_oauth_code` + apertura browser IndieAuth `/auth/authorize` + estrazione automatica `?code=...` dall'URL di ritorno.
- [x] **Riorganizzazione UI:** connettori tecnici (`Client ID`, `Secret`, `PAT`, `auth_key`) dentro la sezione richiudibile **"Connettori Cloud Avanzati (utenti esperti)"** (aperta in automatico se già presente almeno un connettore configurato).

### Fase 41 (`v7.7.0` — completata e rilasciata) — **Matter Multi-Admin** (Standard Aperto Google Home / Alexa / Apple Home)

- [x] **Parser Rust puro & registro Matter (`atlas-core/src/matter.rs`):** validazione **Verhoeff** (CSA Matter Core Spec) per codici `11`/`21` cifre, esclusione PIN vietati, validazione Base38 QR `MT:...`, mascheramento rigoroso (`code_masked`) e integrazione alias in `Domotica`.
- [x] **Android Commissioning API (`MainActivity.kt`):** `isMatterCommissioningSupported()` e `startMatterCommissioning(payload, label)` con fallback sicuro senza crash su Fire TV / dispositivi senza GMS.
- [x] **UI 4ª card (`#smarthome-matter-card`), guida & audit:** guida in [integrations/matter/README.md](integrations/matter/README.md) (inclusa valutazione `rs-matter` / `matter-rust` Desktop) e sezione 6 in [SECURITY_AUDIT.md](SECURITY_AUDIT.md).

---

## 3. Roadmap `v7.2.0 → v7.5.0` (Fasi 36–39: Energia, Automazioni & E2E)

### Fase 36 (`v7.2.0` — completata e rilasciata) — Energia `kWh`, Guardrail Contatore & Alert Termici

- [x] Storico consumi energetici in `atlas.db` / `kv_meta` (`energy_wh` da Shelly Gen2/Gen3 `aenergy.total` e Gen1 `meters[].total / 60` + `emeters[].total`, con fallback integrale potenza `W` e ritenzione 14 giorni).
- [x] Mini-dashboard energetica estesa (`#smarthome-energy-dashboard`): consumo giornaliero `kWh` + costo stimato (`€/kWh` configurabile), barra carico istantaneo vs soglia contatore (`3000 W` default), grafico barre **SVG 7 giorni** e banner alert attivi.
- [x] Guardrail & alert con cooldown anti-spam (`15 min`): soglia contatore domestico (`power_limit_watts`) e soglia termica chip (`device_temp_warn_c`, warning `≥ 75°C`, critico `≥ 85°C` prima dello stacco Shelly `95°C`).
- [x] **Voce Casa 3.0** (`format_smarthome_prompt_block`): consumo oggi `kWh`/costo, totale 7 giorni, soglia contatore e alert attivi.

### Fase 37 (`v7.3.0` — completata e rilasciata) — **LG ThinQ** Avanzato, **Shelly LAN-First** & **EZVIZ Snapshot**

- [x] **LG ThinQ:** temperatura target clima (`set_temperature`), refresh post-comando e alert fine ciclo (`RUNNING → END`).
- [x] **Shelly LAN-First:** abbinamento automatico dispositivi `shelly_cloud` agli IP locali scoperti via `mDNS` (fallback trasparente al Cloud).
- [x] Auto-refresh throttled best-effort esteso ai connettori live (`lg_thinq`, `tuya_smartlife`, `smartthings`, `switchbot`).
- [x] **EZVIZ Snapshot:** cattura/anteprima snapshot istantaneo tramite Open Platform o URL protetto nella card camera.

### Fase 38 (`v7.4.0` — completata e rilasciata) — Automazioni Domotiche Avanzate & Wearables 2.0

- [x] Nuovi trigger in `Routine & Focus`: `potenza > W`, `temp_amb`, `temp_disp` e fine ciclo elettrodomestico (`evaluate_smarthome_trigger` + `find_due_routines_smarthome` + UI editor).
- [x] Azioni rapide Domotica su Wearables (`showWearableSmartHomeAlert` con formattazione compatta compatibile **Amazfit/Zepp** e **Gadgetbridge**).
- [x] Riepilogo rapido consumi `kWh`/picco nella scheda **Android Auto** (`get_car_cards` sincrono) senza impatto di rete.

### Fase 39 (`v7.5.0` — completata e rilasciata) — Test E2E Domotica, Verifica Real-Device & Consolidamento

- [x] Nuovi test Playwright E2E (`frontend/e2e/atlas.spec.ts`: dashboard `kWh`, grafico SVG 7gg, barra contatore, `Shelly 1PM Gen3`, `Temp. amb.` vs `Temp. disp.`, rinomina inline, soglie energia e `#smarthome-connectors-section`, Desktop + Mobile Chromium).
- [x] Verifica presenza Fire TV (`AFTGAZL`, `192.168.1.24:5555`) via `adb` + estensione **`SECURITY_AUDIT.md`** (sezione 5: ledger energia, LG ThinQ gateway key, Shelly LAN-First, EZVIZ HTTPS-only, Wearables `FLAG_IMMUTABLE`).

---

## 4. Roadmap `v6.4.0 → v7.0.0` (Fasi 30–35: Connettori Domotica & Wearable)

> **Obiettivo in `Casa & Domotica → Dispositivi & Hub`:** mantenere invariate **`HUB HOME ASSISTANT, PHILIPS HUE & SCHEDULAZIONE`** e **`CLIENT MQTT LOCALE (v3.1.1 — LAN)`**, ed evolvere **`AGGIUNGI DISPOSITIVO LAN DIRETTO O ALIAS`** nel catalogo **`CONNETTORI & INTEGRAZIONI DOMOTICA`** (stile *Skill Alexa / Funziona con Google Nest*, credenziali nel Vault AES-256-GCM e badge trasparenti su API ufficiali, LAN locale o community opt-in), mantenendo l'inserimento manuale LAN/Webhook in una sezione avanzata collassabile.

| Ecosistema | Badge sorgente UI | Autenticazione & modalità | Costo / Note verificate |
| :--- | :--- | :--- | :--- |
| **Shelly Cloud** | `API Ufficiale Cloud` | `Server URI` + `auth_key` (Control API v2) | **100% gratuito** (`1 req/s`, preferenza LAN/mDNS) |
| **LG ThinQ** | `API Ufficiale Cloud` | `Personal Access Token` (`connect-pat.lgthinq.com`) + paese `IT` | **100% gratuito** (password LG diretta, non SSO social) |
| **BTicino / Legrand** | `API Ufficiale OAuth` | **OAuth 2.0** *Netatmo Connect / Works with Legrand* (`dev.netatmo.com`) | **100% gratuito** (*Living Now*, *Livinglight*, *Smarther*, energia) |
| **SwitchBot** | `API Ufficiale Cloud` | `Token` + `Secret` (v1.1) | **100% gratuito** |
| **SmartLife / Tuya** | `Gratuito (rinnovabile) / LAN` | `Access ID` + `Access Secret` + `local_key` opzionale | **Alexa/Google usano accordo partner**; su `iot.tuya.com` IoT Core gratuito rinnovabile ogni 6 mesi + LAN senza limiti |
| **EZVIZ** | `API Ufficiale / RTSP LAN` | `AppKey` + `AppSecret` (`open.ezvizlife.com`) o IP + codice verifica (`RTSP`) | **100% gratuito** (telecamere, videocitofoni, prese) |
| **Samsung SmartThings** | `BYO Token` | `PAT` / OAuth REST API v1 (`api.smartthings.com/v1`) | **Restrizioni Samsung**; fallback gratuito via Home Assistant |
| **TP-Link Tapo** | `LAN Locale` / `Community Cloud opt-in` | Credenziali locali app Tapo (+ Matter) o bridge cloud non ufficiale | **100% gratuito** (OAuth ufficiale riservato a partner approvati) |
| **Vimar** | `LAN Locale` / `Community Cloud opt-in` | WebSocket *By-me Plus* (`01410`/`01411`), bridge HomeKit locale o sync *View Cloud* non ufficiale | **100% gratuito** (no OAuth pubblico self-service) |
| **AVE** | `LAN Locale` | WebSocket/HTTP diretto su webserver *Domina Smart / Plus* | **100% gratuito** (no OAuth pubblico self-service) |

### Fase 30 (`v6.4.0` — completata e rilasciata) — Architettura "Skill Domotica" & Catalogo Connettori Unificato

- [x] Nuovo modulo backend `smarthome_connectors.rs` in `atlas-core`: registro dei 9 connettori (`shelly_cloud`, `lg_thinq`, `bticino_legrand`, `tuya_smartlife`, `smartthings`, `vimar`, `ave_domina`, `tplink_tapo`, `switchbot`), credenziali cifrate solo nel **Vault AES-256-GCM** (`smarthome_conn:<id>:<field>`), rate-limiter in memoria e helper `upsert_connector_devices` / `remove_connector_devices`.
- [x] Refactor della 3ª sezione in `smarthomePlugin.tsx` (`Dispositivi & Hub`): griglia card connettori con badge sorgente (`API Ufficiale Cloud`, `API Ufficiale OAuth`, `LAN Locale`, `Cloud Trial / LAN`, `BYO Token`, `Community opt-in`), editor guidato inline con link ufficiali e sezione collassabile **`Avanzate: Aggiungi dispositivo LAN manuale / Webhook / Alias`**.
- [x] Sicurezza & unit test Rust: nessun segreto esposto al frontend (solo flag booleani `saved`), 2 nuovi test (`test_catalogo_connettori_e_sicurezza_vault`, `test_sync_rate_limit_e_disconnessione`) e bridge Tauri IPC / Web Bridge / 4 transport frontend.

### Fase 31 (`v6.5.0` — completata e rilasciata) — Connettori Cloud Ufficiali Gratuiti: **Shelly Cloud** & **LG ThinQ**

- [x] **Shelly Cloud (Control API v2):** sync reale `POST /device/all_status` con parsing Gen1/Gen2 (`switch:0`, `cover:0`, `light:0`, `relays`, `em:0`, potenza `W`), comandi `/v2/devices/api/set/{switch,cover}`, gestione HTTP `429` e rate-limit `1.1s`.
- [x] **LG ThinQ Connect:** endpoint regionale automatico (`api-eic`/`api-aic`/`api-kic`), header `Authorization: Bearer` + `x-country`/`x-client-id`/`x-message-id`, sync inventario + stato ciclo/tempo residuo (`remainHour`/`remainMinute`) e comandi clima/on-off.

### Fase 32 (`v6.6.0` — completata e rilasciata) — **SmartLife / Tuya** & **Samsung SmartThings**

- [x] **SmartLife / Tuya:** firma HMAC-SHA256 RFC 2104 pura (zero nuove dipendenze Cargo), token `/v1.0/token?grant_type=1`, sync dispositivi regionale (`EU`/`US`/`CN`/`IN`), comandi `/v1.0/iot-03/devices/{id}/commands`, campo opzionale `local_keys_json` cifrato nel Vault e rate-limit `2s` anti-quota.
- [x] **Samsung SmartThings:** REST API v1 (`GET /v1/devices`, `POST /v1/devices/{id}/commands` `switch`/`switchLevel`), marcatura automatica `is_critical` sulle serrature (`lock`) e messaggi espliciti su HTTP `401/403` con alternativa gratuita Home Assistant.

### Fase 33 (`v6.7.0` — completata e rilasciata) — Brand Italiani & Extra: **BTicino/Legrand**, **Vimar**, **AVE**, **TP-Link Tapo**, **SwitchBot**

- [x] **BTicino / Legrand (Home + Control / Netatmo Connect):** **OAuth 2.0 gratuito** (`POST /oauth2/token` con rotazione `refresh_token`, `GET /api/homesdata`, mapping stanze/moduli *Living Now* / *Smarther*).
- [x] **Vimar (`View Wireless` / `By-me Plus`):** probe LAN gateway locale `01410`/`01411` + guide esplicite per HomeKit Bridge via Home Assistant e limiti OAuth.
- [x] **AVE (`Domina Smart` / `Domina Plus`):** probe/connessione LAN diretta su webserver AVE (autologin o Basic Auth) senza cloud.
- [x] **TP-Link Tapo:** modalità LAN locale/Matter + messaggio trasparente su restrizioni OAuth partner TP-Link.
- [x] **SwitchBot Open API v1.1:** firma HMAC-SHA256 Base64, sync `GET /v1.1/devices` e comandi `turnOn`/`turnOff`.
- [x] **Deduplica automatica LAN ↔ Cloud / HA** (`deduplicate_smarthome_devices` in `smarthome.rs::get_state`, priorità `LAN/HA > Cloud ufficiale > BYO/Community`).

### Fase 34 (`v6.8.0` — completata e rilasciata) — Supporto **Dispositivi Wearable** (Smartwatch & Fitness Band)

- [x] **Livello 1 — Universale (attivo):** `showWearableNotification()` con `Notification.WearableExtender()` + 3 azioni rapide (`Briefing`, `Focus`, `Voce`, `PendingIntent.FLAG_IMMUTABLE`) in `MainActivity.kt` e pulsante **`Invia Test su Smartwatch`** in `systemPlugin.tsx`.
- [x] **Rilevamento automatico & Health Connect probe:** `getWearableStatus()` (Wear OS / Galaxy Wearable / Health Connect Android 14+), pillola live `Wearable` in `Info → DIAGNOSTICA SERVIZI` e verifica automatica in `patch-android-manifest.mjs --check`.
- [x] **Documentazione estensioni Wear OS / watchOS:** guida architetturale in `integrations/wearables/README.md` (Data Layer API, Health Connect opt-in, watchOS/HealthKit).

### Fase 35 (`v7.0.0` — completata e rilasciata) — Dashboard Consumi, Voce Casa 2.0 & Audit Sicurezza Connettori / Wearable

- [x] **Mini-dashboard energetica** in `Stanze & Controlli` (`smarthomePlugin.tsx`, `#smarthome-energy-dashboard`: consumo live totale in `W`, top stanze, tempi residui `lg_thinq` e pulsante **`Chiedi in Chat`**).
- [x] **Voce Casa 2.0 (`smarthome.rs::format_smarthome_prompt_block`):** inclusione automatica di consumo totale `W`, potenza per dispositivo e tempo residuo elettrodomestici nel contesto AI.
- [x] **Audit sicurezza esteso (`SECURITY_AUDIT.md`):** verificati Vault `smarthome_conn:*`, mascheramento segreti, rate-limiter, HMAC RFC 2104, `is_critical` su serrature e `PendingIntent.FLAG_IMMUTABLE` su Widget/Wearable.
- [x] **Verifica reale `adb` su smartphone & Fire TV (`v7.0.0`):**
  - **`V2550` (`10AG330GSL0021N`, Android 17 / SDK 37, `arm64-v8a`):** aggiornamento in-place `6.3.0 → 7.0.0` (`versionCode=7000000`), cold launch `781 ms`, `TOTAL PSS 115.9 MB`, zero crash, `CAMERA: granted=true`, `AtlasHomeWidgetProvider`, `AtlasQuickTileService`, `AtlasCarAppService` e `ACTION_ASSIST` registrati.
  - **Amazon Fire TV `AFTGAZL` (`192.168.1.24:5555`, Fire OS 7 / Android 9 / SDK 28, `armeabi-v7a`, UI `1920x1080`, `1975 MB` RAM):** prima installazione OK, `LEANBACK_LAUNCHER` e `AtlasHomeWidgetProvider` registrati, cold launch `2426 ms`, `TOTAL 187.4 MB`, zero crash ATLAS, tema **`Auto` (Chiaro)** WCAG AA, **`15°C Palermo`** e anello focus D-pad verificati visivamente.
- [x] **Patch Fire TV `v7.0.1`:** intercettato `BACK` nativo Android (`onBackPressed` + `window.__atlasHandleBack`) per chiudere la modale attiva prima di uscire dall'app, migliorata la navigazione spaziale D-pad per allineamento riga/colonna (`tvNavigation.ts`) e disabilitato `backdrop-filter: blur(...)` in modalità TV (`style.css`) contro `tile memory limits exceeded` su 2 GB RAM.
- [x] **SmartLife / Tuya (verificato `v7.0.2`):** chiarita differenza tra accordo commerciale Alexa/Google e `iot.tuya.com` (*IoT Core* gratuito rinnovabile ogni 6 mesi via *Extend Trial Period* + controllo `local_key` LAN).
- [x] **EZVIZ (`v7.0.2`):** aggiunto 10° connettore nel catalogo (`open.ezvizlife.com` API ufficiale gratuita + modalità `rtsp_lan` locale con test `test_parse_ezviz_devices`).
- [x] **Amazfit / Zepp OS & Gadgetbridge (`v7.0.2`):** rilevamento nativo di `com.huami.watch.hmwatchmanager` e `nodomain.freeyourgadget.gadgetbridge` in `MainActivity.kt::getWearableStatus()`, pillola UI aggiornata in `systemPlugin.tsx` e guida in `integrations/wearables/amazfit-zepp/README.md`.
- [x] **Consolidamento Domotica Live (`v7.1.0`):**
  - Rinomina, cambio stanza e tipologia persistenti a prova di re-sync (`smarthome_device_aliases_v1`), input inline compatti in `style.css` e preservazione di tutti i 10 protocolli connettore in `normalize_protocol()`.
  - Sincronizzazione cross-platform di dispositivi, scene, alias, config e metadati connettori (`.atlasbak`, Google Drive E2EE, OneDrive E2EE, ATLAS Mesh) con segreti domotica (`ha_token`, `hue_api_key`, `mqtt_password`, `smarthome_conn:*`) opzionali e protetti da passphrase (`StorageModal.tsx`, `storage.rs`, test `test_sync_cross_platform_dispositivi_alias_e_segreti`).
  - **Shelly Cloud live:** estrazione potenza Gen1/Gen2/Gen3 (`switch:0..3`, `pm1:0`, `em1:0`, `em:0`, `cover:0`, `light:0`, `meters[]`, `emeters[]`), azzeramento immediato su spegnimento, refresh forzato post-comando rispettando `1.15s` anti-429 e secondo refresh silenzioso UI (`2.5s`).
  - **Marca/modello (`model`)** per tutti i connettori (`shelly_model_label` Gen1/Plus/Pro/Gen3/Gen4 + enrichment cached/persistito via `POST /v2/devices/api/get`).
  - **Temperatura ambientale vs interna dispositivo (`device_temperature`):** `Temp. amb.:` (`temperature`, `temp_amb=` AI) vs `Temp. disp.:` (`device_temperature`, `temp_disp=` AI, avviso ambra ≥ 75°C).
  - **LG ThinQ Connect:** header obbligatori (`x-api-key` pubblica ufficiale `pythinqconnect`, `x-service-phase: OP`, `x-client-id` UUID v4 persistito, `x-message-id` Base64URL 22 char), dettagli errore HTTP reali, fix badge `Errore` rosso (`is-err`) e visualizzazione `last_message` nella card connettore.

---

## 5. Roadmap `v6.1.0 → v6.3.0` (Fasi 27–29)

### Fase 27 (`v6.1.0` — completata e rilasciata) — Cloud BYO Guidato, Filtri Documenti, Whisper Continuo & Diagnostica Unificata

- [x] Guida in-app passo-passo in `StorageModal.tsx` per configurare gratuitamente un **Client ID Google BYO** (sblocca ricerca su **tutto Google Drive**, inclusi file condivisi, più **Gmail** senza audit CASA).
- [x] Filtri avanzati per tipo file (`Documenti & PDF`, `Fogli`, `Presentazioni`, `Testo & Codice`) e ordinamento (`Più recenti`, `Nome A→Z`, `Più grandi`) in `Workspace → Documenti`.
- [x] Registrazione audio continua per verbali lunghi (`MediaRecorder` → **Whisper STT locale offline**) in `Hub Conoscenza → Riunioni & Note Vocali`.
- [x] Pannello **`DIAGNOSTICA SERVIZI`** in `Info` (`systemPlugin.tsx`: stato live Voce Offline, Google/Microsoft OAuth + BYO, Web Bridge LAN, permesso Fotocamera Android e Plugin esterni).

### Fase 28 (`v6.2.0` — completata e rilasciata) — Storico Routine, Backup Pianificato & Diagnostica Domotica

- [x] Registro storico esecuzioni delle routine contestuali (`routinesPlugin.tsx`: ultime 20 esecuzioni in `localStorage` con trigger `Manuale`/`Auto`, timestamp, esito `OK`/`Errore`, pannello collassabile `Storico esecuzioni` e pulsante `Pulisci`).
- [x] Esportazione automatica periodica `.atlasbak` su cartella locale scelta (disco esterno / NAS) (`StorageModal.tsx`: selettore `Disattivato`/`Ogni giorno`/`Ogni settimana`, `showDirectoryPicker` con fallback download, pulsante `Esegui backup locale ora` e timestamp ultimo backup).
- [x] Indicatore live stato connessione **MQTT / WebSocket Home Assistant** con riconnessione e test manuale (`smarthomePlugin.tsx`: pillole live `HA WS` + `MQTT`, pulsanti `Riconnetti HA WS` e `Test MQTT`, classe `.onboarding-pill.is-err` WCAG AA).

### Fase 29 (`v6.3.0` — completata e rilasciata) — Mobile Widget, Efficienza RAM & CI Script Check

- [x] Widget Home Android rapido (`AtlasHomeWidgetProvider.kt` + risorse XML `atlas_home_widget*.xml` in `src-tauri/android-firetv/`, registrato da `patch-android-manifest.mjs`, trigger `widget_briefing` / `widget_focus` / `widget_voice` gestiti in `App.tsx`, `updatePeriodMillis="0"`).
- [x] Ottimizzazione impronta RAM su Android (`MainActivity.kt`: `onTrimMemory`, `onLowMemory` con `WebView.clearCache(false)` + notifica JS `window.__atlasMemoryPressure`, e `onDestroy` anti-leak).
- [x] Check automatico sintassi & `LF` di `scripts/` in CI (`scripts/check/scripts.sh` + job `scripts-check` in `.github/workflows/tauri-check.yml`).

---

## 6. Roadmap `v5.5.0 → v6.0.0` (Fasi 23–26)

### Fase 26 (`v6.0.0`) — Onboarding Guidato, Documentazione & Audit Sicurezza

- [x] Onboarding guidato al primo avvio (`OnboardingModal.tsx`, 4 passaggi: tema, AI Cloud/Locale, voce offline, meteo e backup/ATLAS Mesh, riapribile da `Sistema → Guida iniziale` con test E2E Desktop/Mobile).
- [x] Audit completo sicurezza e permessi su `web_bridge.rs`, `mcp.rs`, `mesh_plugins.rs` e `device_control.rs` con fix di hardening applicati e riepilogo in `SECURITY_AUDIT.md`.

### Fase 25 (`v5.7.0`) — Timeline Giornaliera, Trigger Multi-Condizione & Report PDF Ricchi

- [x] Dashboard/timeline giornaliera unificata in `proactivePlugin.tsx` (`#daily-timeline-section`: Briefing, Meteo, Focus attivo, Routine odierne e Alert proattivi).
- [x] Trigger vocali/domotici personalizzati multi-condizione (`find_due_routines_multi` / `weather_matches_condition` / `voice_phrase` + `require_all_conditions` AND/OR in `routines.rs`, `types.rs` e `routinesPlugin.tsx`).
- [x] Esportazione e condivisione di verbali riunioni, Timeline giornaliera e Briefing in report PDF A4 impaginati anti-XSS (`frontend/src/core/reportExport.ts`).

### Fase 24 (`v5.6.0`) — AI Locale & Voce 100% Offline (`Whisper` STT + `Piper` / `Kokoro` TTS)

- [x] Integrazione STT locale gratuito (`whisper.cpp` CLI / server HTTP compatibile `/v1/audio/transcriptions` e `/inference` in `local_voice.rs` + helper `frontend/src/core/localVoice.ts`) per trascrizione vocale 100% offline.
- [x] Integrazione TTS locale gratuito (**Kokoro** HTTP `:8880` / **Piper** CLI `.onnx`) come fallback automatico offline/zero-quota in `AtlasCore::synthesize_tts` prima di Web Speech, con pannello di stato e configurazione in `VoicesModal.tsx`.

### Fase 23 (`v5.5.0`) — Qualità, Accessibilità WCAG AA, Avvio Rapido & Verifica Live

- [x] **Audit & Fix Accessibilità WCAG AA:** corretti i contrasti in modalità Chiara (`default` `--cyan` `#0284c7` → `#0369a1`, `quantum-green` `#059669` → `#047857`, `ultron-crimson` `--text-dim` `#6b7280` → `#4b5563`), esteso `prefers-reduced-motion` a CSS globale e renderer Canvas `Fluid Orbit 3C`, potenziato `DraggableModal.tsx` (`role="dialog"`, `aria-modal`, `aria-labelledby`, focus trap `Tab` e ripristino focus).
- [x] **Avvio Rapido & Offline-First:** caricamento asincrono non-bloccante dei Google Fonts in `frontend/index.html` (+ `<meta name="color-scheme">` e fallback `<noscript>`) e verifica live con `ollama` (`qwen2.5:1.5b` freddo `4.4s` / caldo `< 1s`).
- [x] **Verifica end-to-end Android reale (`adb` su `V2550` / Android 17, `v5.7.0`):** aggiornamento in-place `5.6.0 → 5.7.0` (`versionCode=5007000`), cold launch `329ms`, zero crash/errori logcat, permessi concessi (`POST_NOTIFICATIONS`, GPS, `RECORD_AUDIO`), registrazione `ACTION_ASSIST`, `AtlasQuickTileService` e `AtlasCarAppService` (`gearhead` presente) e verifica visiva HUD / `Fluid Orbit 3C`.

---

## 7. AI Locale, FFI & Consolidamento `v5.1.0 → v5.4.5` (Fasi 20–22)

### Consolidamento & Patch Post-Release (`v5.4.1` – `v5.4.5`)

- [x] (`v5.4.1`–`v5.4.2`) Zero-warning cross-platform Rust (Linux/macOS/iOS), hardening TypeScript (`noUnusedLocals`, `noUnusedParameters`, `noFallthroughCasesInSwitch`), pulizia duplicazioni (`opsPlugin.tsx`, `weatherPlugin.tsx`), rimozione `.unwrap()` in `weather.rs` e fallback `Response.error()` in `sw.js`.
- [x] (`v5.4.3`) Fix visuali CSS (`AppearanceModal` `.font-sample` e `<select>` Light Mode chevron/padding in `style.css`), conformità HTML5 (`frontend/index.html`), `@types/node` + `forceConsistentCasingInFileNames` in `tsconfig.json` e azzeramento avvisi `markdownlint` + `cspell.json`.
- [x] (`v5.4.4` + `0c89644`) Fix build/warning `aarch64-apple-ios` (`productivity.rs`, `device_control.rs`, `system.rs`), job CI `apple-check` in `tauri-check.yml`, caching release + gating pubblicazione in `release.yml` e profilo `[profile.dev]` snello in `src-tauri/Cargo.toml`.
- [x] (`v5.4.5`) Streaming nativo Ollama `/api/chat` (`keep_alive`, `num_ctx`/`num_predict` per **Rapido / Profondo**, fallback `/v1/chat/completions`), prompt locale compatto (`ai.rs`), fix CSS pulsante fotocamera chat (`ChatPanel.tsx` + test E2E `atlas.spec.ts`), isolamento Playwright dal Web Bridge locale e fix `clippy` macOS (`system.rs`).

### Fase 22 (`v5.4.0`) — Rifiniture UX Quotidiane & Copertura E2E Completa

- [x] Pillola Meteo HUD con stato cached/offline chiaro e condivisione automatica meteo verso `ProactiveService` al boot (evitando doppie richieste di rete).
- [x] Estensione suite **Playwright E2E** (`Meteo`, `Voci`, `Notifiche`, `Studio`, `Backup`) e test di integrazione HTTP reali contro `web_bridge.rs` avviato in CI.

### Fase 21 (`v5.3.0`) — Motore SLM On-Device Reale & Auto-Discovery Mesh LAN

- [x] Auto-discovery `mDNS` in Wi-Fi dei nodi **ATLAS Mesh + Ollama LAN** riutilizzando `smarthome_realtime.rs` senza inserire manualmente l'IP locale.
- [x] Runtime SLM On-Device reale dietro feature `embedded-slm` (runner `Q4_K_M` Desktop) e bridge nativo Swift (`AtlasIos` CoreML / Foundation Models) + runtime Android ML Kit GenAI / MediaPipe.
- [x] Badge diagnostico in chat/HUD che mostra lo stadio AI effettivo usato (`Cloud`, `Localhost`, `Ollama Mesh`, `SLM On-Device`, `Offline deterministico`).

### Fase 20 (`v5.2.0`) — Pulizia Repository, Zero-Warning Rust & Parità Vega OS / FFI

- [x] Rimozione file obsoleti/transitori (`samples/`, `debug.log`), regole CSS orfane (`static/style.css`) e commenti legacy; aggiornamento `README.md`.
- [x] Azzeramento warning `cargo clippy` (`atlas-core`, `atlas-tauri`, `atlas-ffi`) e warning cross-compilazione Android (`device_control.rs`, `system.rs`), integrando `cargo clippy` in `.github/workflows/tauri-check.yml`.
- [x] Estensione `atlas-ffi` (`include/atlas_ffi.h`, `src/lib.rs`), `AtlasVegaTurboModule` (`integrations/vega-os/`) e `VegaTransport` per supportare AI Locale/Ollama Mesh LAN, `probe_local_ai`, `get_local_ai_guide`, chat JSON unificata, suggest città, pairing Mesh e stato proattivo anche su Amazon Vega OS.

### Roadmap Integrata AI Locale / Ollama Multipiattaforma (`v5.1+`)

- [x] **Livello 1 — Desktop (Gestione guidata Ollama):** script leggeri in `integrations/ollama/` (`install.ps1` / `install.sh`), rilevamento binario/`localhost:11434`, consiglio modello basato su `ram_total_gb` e avvio/download guidato (`/api/pull`) dalla UI (`Widget → Sistema → Chiavi`).
- [x] **Livello 2 — Mobile / Tablet / TV in LAN (Host Ollama via Web Bridge / ATLAS Mesh):** route autenticate con PIN in `web_bridge.rs` (`/api/local-ai/status`, `/api/local-ai/chat`, `/api/local-ai/chat/stream`, `/api/local-ai/embeddings`) abbinate a `X-Atlas-Mesh-Pin`, senza esporre la porta `:11434`.
- [x] **Livello 3 — Mobile 100% On-Device Offline:** fallback SLM (`1B–1.5B`) tramite bridge nativi OS (`AtlasAndroid` Gemini Nano/AICore/MediaPipe, `AtlasIos` CoreML/Foundation Models), feature opzionale `embedded-slm` (`Q4_K_M` solo su RAM ≥ 6 GB) e fallback deterministico offline su appunti/RAG FTS5/telemetria (`Cloud → Localhost → Nodo Ollama Mesh/LAN → SLM On-Device → Offline deterministico`).

---

## 8. Piattaforma Avanzata `v4.4.0 → v5.0.0` (Fasi 15–19)

### Fase 19 (`v5.0.0`) — ATLAS Mesh (Sync P2P LAN), Plugin Utente & Test E2E UI

- [x] **ATLAS Mesh (Sync P2P LAN Cifrata):** sincronizzazione diretta Desktop ↔ Smartphone ↔ Tablet sulla stessa Wi-Fi tramite `web_bridge.rs` (`/api/mesh/exchange`) + `mesh_plugins.rs` (AES-256-GCM + pairing QR/PIN).
- [x] Loader sicuro per **plugin utente esterni** da cartella locale (`<data_dir>/plugins/*.json`) basati su manifest JSON dichiarativi (`UserPluginModal.tsx`) senza ricompilare l'applicazione.
- [x] Suite di **test End-to-End (Playwright)** (`frontend/e2e/atlas.spec.ts`) integrata nella CI di `.github/workflows/tauri-check.yml`.

### Fase 18 (`v4.7.0`) — Standard Aperti (CalDAV/IMAP) & Domotica Real-Time (`mDNS` / `MQTT`)

- [x] Connettori aperti **IMAP/SMTP** (compatibili Proton Bridge e LAN), **CalDAV/CardDAV** (Nextcloud, iCloud App Password, `.ics`/`.vcf`) e **feed RSS / iCal** in `open_standards.rs`.
- [x] Domotica in tempo reale via **WebSocket Home Assistant** (`/api/websocket`), client **MQTT v3.1.1** locale e auto-discovery `mDNS` (`224.0.0.251:5353`) per Shelly, Hue Bridge, WLED e HA in `smarthome_realtime.rs`.

### Fase 17 (`v4.6.0`) — Voce Streaming a Bassa Latenza, TV & Android Auto Evoluto

- [x] TTS progressivo per frasi durante lo streaming SSE (`streamingTts.ts`) con interruzione immediata ("Barge-in") quando l'utente riprende a parlare in modalità **Live**.
- [x] Comandi vocali, sintesi Android `TextToSpeech` e azioni rapide Domotica/Briefing su Android Auto (`AtlasCarScreen.kt`) e modalità 10-foot Cinema su Fire TV / Vega OS (D-pad, tasto Indietro e anelli focus high-contrast).
- [x] `QuickOverlayModal` contestuale su Desktop con suggerimenti immediati da clipboard e ultimi comandi inviati.

### Fase 16 (`v4.5.0`) — Motore Agentico Multi-Step & Supporto `MCP`

- [x] Client nativo Model Context Protocol (`MCP` stdio / HTTP SSE) in Rust per collegare tool esterni gratuiti configurabili dalla UI con controllo permessi granulare.
- [x] Loop agentico `Pianifica → Esegui → Verifica` in chat per concatenare più azioni in un solo task con card interattiva di approvazione prima delle scritture o operazioni critiche.

### Fase 15 (`v4.4.0`) — AI Locale Offline-First & RAG sui Documenti

- [x] Connettore AI Locale gratuito (`Ollama` / `LM Studio` / endpoint OpenAI-compatibili locali): discovery automatica modelli (`localhost:11434`), streaming nativo Rust in `ai.rs` e fallback automatico offline.
- [x] RAG Locale su cartelle autorizzate: chunking e indicizzazione incrementale di PDF, DOCX, Markdown e codice in `storage.rs` + `rag.rs` (SQLite FTS5 + embedding locali opzionali) con citazione di file e pagina.

---

## 9. Funzionalità Core & Restyling `v3.8.0 → v4.3.x` (Fasi 6–14)

### Fase 14 — Centro Ops, Manutenzione PC & Rete

- [x] Monitoraggio di script locali e repository Git.
- [x] Automazione intelligente del browser (profili moduli ripetitivi e monitoraggio pagine web con avviso di modifiche).
- [x] Modulo di manutenzione proattiva del PC (rilevamento file duplicati o pesanti nelle cartelle monitorate e pulizia confermata).
- [x] Monitoraggio rete e sicurezza locale (processi pesanti e disconnessione VPN).

### Fase 13 — Hub Conoscenza, Riunioni & Messaggistica

- [x] Memoria semantica trasversale capace di incrociare email, file locali, chat, appunti e riunioni.
- [x] Trascrizione e sintesi automatica di note vocali o riunioni, con estrazione diretta dei punti d'azione verso attività/appunti.
- [x] Integrazione messaggistica istantanea (**Telegram Bot API** e **WhatsApp**) protetta da Vault e conferma esplicita.

### Fase 12 — Routine Contestuali, Focus & Notifiche Intelligenti

- [x] Routine automatiche contestuali multi-step basate su orario, posizione GPS (`Haversine`) o eventi, con pannello di gestione dedicato.
- [x] Modalità **Focus** con timer intelligenti (Pomodoro / Deep Work / custom) e report settimanali.
- [x] Sistema di notifiche intelligenti e filtrate (`Scudo Focus`, filtro urgenze e riepilogo raggruppato Digest).

### Fase 11 — Voce Hands-Free, Visione Live & Produttività Rapida

- [x] Interazione vocale fluida con modalità di ascolto continuo e attivazione a parola chiave (**Wake Word** `"Hey ATLAS"`).
- [x] Analisi visiva tramite webcam PC o fotocamera smartphone (documenti cartacei, oggetti) e analisi contestuale dello schermo (errori nel codice, tabelle).
- [x] Gestione intelligente degli appunti (riassunto, traduzione, estrazione dati da testo/codice copiato).
- [x] Generatore rapido di snippet e template personalizzati salvati in SQLite.

### Fase 10 — Restyling HUD, Continuità Trasparente & Fluidità Mobile

- [x] Fluidità mobile migliorata: mount condizionale modali aperte, pausa animazioni orb dietro modali, disattivazione `backdrop-filter` su mobile, `contain` + `React.memo` + debounce ricerca file.
- [x] Rimozione Topbar e toast menu `☰`: spostati **Menu Widget** e **Notifiche** negli angoli HUD, creato sottomenu **Sistema** con **Info** e azioni di sistema, rimosse voci obsolete "Riavvia server" / "Spegni ATLAS" (gestite da System Tray).
- [x] Rinominazioni uniformi: `Info` (ex Sistema), `Workspace` (ex Workspace & Account), `Domotica` (ex Casa & Domotica), `Backup` (ex Memoria & Backup), `Attività` (ex Briefing), pipeline `Release ATLAS`.
- [x] Griglia uniforme 2×2 `TelemetryGauge` a lancetta SVG nella modale **Info** (CPU, RAM, Disco, Batteria).
- [x] Continuità trasparente: rimosso `.handoff-banner` con handoff automatico silenzioso in `triggerAutoSync`, e trasformato il banner Briefing in notifica pop-up `.briefing-toast` auto-dismiss 7s persistente nel menu Notifiche.
- [x] Salvataggio automatico chat ogni `30s` e in chiusura (`visibilitychange`/`pagehide`/`flush_and_sync_before_exit`), più auto-sync E2EE automatico ad ogni avvio e chiusura dell'app.

### Fasi 6–9 & Web Companion (`v3.8.0` – `v3.11.0`)

- [x] (`v3.8.0` — Fase 6) **Briefing mattutino proattivo 2.0** (classificazione locale email urgenti, mittenti prioritari, incrocio meteo × agenda, *"Ascolta Briefing"*, refresh periodico configurabile) e **Scheduling auto-sync cloud** (frequenza configurabile, backup giornaliero, pausa batteria scarica, background/tray, multi-provider `"auto"`, storico ultimi 10 sync).
- [x] (`v3.9.0` — Fase 7) **Controllo multimediale e di sistema avanzato** (volume, luminosità, blocco/sospensione con conferma, cattura screenshot + analisi Vision AI, ricerca/lettura/riassunto/rinomina/spostamento file locali in whitelist protetta).
- [x] (`v3.10.0` — Fase 8) **Documenti Cloud al volo** su Google Drive e OneDrive (`.docx`/`.pdf`/Google Docs/Sheets, tab Documenti in Workspace, riassunto AI, salvataggio Appunti, tag `[AZIONE:CLOUD_CERCA]`/`[AZIONE:CLOUD_LEGGI]`).
- [x] (`v3.11.0` — Fase 9) **Domotica & Casa Smart** (`smarthome.rs`, Home Assistant REST API con token nel Vault, connettori LAN Shelly/Philips Hue/WLED/Tasmota/Webhook, scene multi-step, schedulazione periodica, conferma esplicita per serrature/allarmi e tag `[AZIONE:DOMOTICA]` / `[AZIONE:DOMOTICA_SCENA]`).
- [x] **Bridge HTTP/SSE locale (`axum`) + `HttpTransport`:** esecuzione reale da browser in sviluppo (`localhost:5173`) e modalità opzionale **Web Companion LAN / Self-Hosted** protetta da PIN/token, con fallback automatico su `BrowserPreviewTransport`.

---

## 10. Bugfix Risolti

- [x] (`v7.8.2`) **Ottimizzazioni, Modularizzazione & Hardening (`transport.ts`, `static/styles/`, `smarthome_connectors/`, `src-tauri/src/commands/`, `atlas-ffi`):** `browserPreviewTransport` reso lazy (`index-*.js` `−23,6%` gzip), `style.css` diviso in 5 moduli, `smarthome_connectors.rs` in 3 moduli, `src-tauri/src/lib.rs` ridotto da `3.413` a `1.137` righe (`175` comandi IPC), `cargo clippy --workspace --all-targets -- -D warnings` a `0` warning (sezioni `# Safety` su `atlas-ffi` + `std::slice::from_ref`), `is_allowed_external_url()` estratto + `UserPluginModal` unificato, `0` `.unwrap()` runtime, `117/117` test Rust, `12/12` Playwright E2E e `timeout-minutes` sui job macOS CI.
- [x] (`v7.8.1`) **Fix OpenRouter OAuth PKCE & apertura browser esterna (`lib.rs`, `models.rs`, `ApiKeysModal.tsx`, `smarthomePlugin.tsx`):** aggiunti `openrouter.ai`, portali AI manuali e Home Assistant `/auth/authorize?` alla allowlist di `open_external_url` (con docstring aggiornata); instradati i link esterni tramite `getTransport().openExternalUrl` (evitando il blocco di `window.open` in WebView2); aggiunti link di fallback `openrouter.ai/auth ↗`, feedback inline dentro `#openrouter-oauth-card`, trim di `#frammenti` sul codice OAuth e consumo del verifier PKCE solo dopo salvataggio riuscito nel Vault.
- [x] (`v7.5.1`) **Fix CSS campi `.proactive-selects-grid` in Domotica:** bloccata l'altezza compatta (`36px`, `flex: 0 0 auto !important`, `align-items: start`) per `Soglia contatore`, `Tariffa energia`, `Alert temp. chip` e il `<select>` `Aggiornamento automatico periodico`.
- [x] (`v6.0.1`) **Bugfix Mobile Android (Fotocamera, Clipboard, Notifiche, Cloud Docs, Dettatura, Telegram/WhatsApp):**
  - Aggiunti permesso `CAMERA`, feature opzionali e `WebChromeClient` (`onPermissionRequest` + `onGeolocationPermissionsShowPrompt` con delega `onShowFileChooser`) in `patch-android-manifest.mjs` e `MainActivity.kt`.
  - Aggiunto bridge nativo `ClipboardManager` (`readClipboard`/`writeClipboard`) su `window.AtlasAndroid` collegato a `productivityPlugin.tsx` e `QuickOverlayModal.tsx`.
  - `Svuota` nel Centro Notifiche ora azzera anche alert proattivi e briefing visibile nel menu.
  - Risolto il loop infinito `Workspace → Documenti` (`docsAutoLoadedRef`) con `0` file trovati.
  - Collegata la dettatura **Riunioni & Note Vocali** al microfono nativo Android (`RecognizerIntent`), aggiunto `extractErrMsg()` per errori Tauri IPC su Telegram + pre-check token `@BotFather` e nota esplicita sui limiti WhatsApp (`wa.me` solo invio).

- [x] (`v3.7.1`) **Login OAuth Google/Microsoft su Android:** risolta la pagina nera dopo le credenziali aprendo OAuth nel browser di sistema tramite `AtlasAndroid.openExternalUrl` (`Intent.ACTION_VIEW` + `BROWSABLE`) e callback mobile-friendly.
- [x] (`v3.8.0`) **Auto-sync multi-provider & layout banner mobile:** `Automatico` ora sincronizza tutti i provider connessi (non solo OneDrive) e i banner `.handoff-banner`/`.proactive-banner` rispettano `max-width`/`min-width: 0` su smartphone.
