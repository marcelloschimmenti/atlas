# ATLAS — Audit Sicurezza e Permessi (Fase 26)

Data verifica: **22 dicembre 2026**  
Ambito: `web_bridge.rs`, `mcp.rs`, `mesh_plugins.rs` (plugin utente JSON e ATLAS Mesh), `device_control.rs` (whitelist file locali).

---

## 1. Riepilogo Esecutivo

Tutti e 4 i moduli ad alta sensibilità sono stati verificati e rafforzati con controlli mirati a costo zero e senza nuove dipendenze esterne. Non emergono vulnerabilità critiche di esecuzione remota non autenticata nella configurazione predefinita (`lan_enabled: false`, bind su `127.0.0.1`).

| Modulo | Superficie | Stato | Interventi applicati (Fase 26) |
| :--- | :--- | :--- | :--- |
| `src-tauri/src/web_bridge.rs` | HTTP/SSE locale & Web Companion LAN | Rafforzato | Header HTTP di sicurezza (`X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`), limite body esplicito `16 MiB` (`DefaultBodyLimit::max`), blocco `/api/mesh/exchange` se `!is_loopback && !lan_enabled`, cap `8 MiB` sul pacchetto Mesh e blocco `\\` / `\0` oltre a `..` negli asset statici. |
| `src-tauri/crates/atlas-core/src/mcp.rs` | Client MCP `http_sse` & `stdio` | Rafforzato | Validatori `validate_mcp_endpoint()` e `validate_mcp_stdio_command()` (schemi `http`/`https`, blocco caratteri di controllo e `\0` negli argomenti), ripetuti sia in `upsert_server` sia prima di `http_exchange`/`stdio_exchange`; conferma utente confermata su `ask_write` e blocco rigoroso su `read_only`. |
| `src-tauri/crates/atlas-core/src/mesh_plugins.rs` | ATLAS Mesh P2P & Plugin JSON | Rafforzato | Verifica `fs::symlink_metadata` anti-symlink in `list_plugins()`, verifica `target.parent() == Some(dir)` in `save_plugin()`, limiti massimi su numero campi/azioni (`20`) e lunghezza template (`4000` char), PIN pairing minimo `6` caratteri in `upsert_peer()` e blocco URL diversi da `http://`/`https://`. |
| `src-tauri/crates/atlas-core/src/device_control.rs` | Whitelist file locali & Screenshot | Rafforzato | Confermata validazione `fs::canonicalize` anti path traversal; estesa blacklist `is_sensitive_filename()` / `is_sensitive_path()` con `id_ecdsa`, `id_dsa`, `credentials.json`, `.npmrc`, `.pypirc`, `.netrc`, `cookies.sqlite`, `login data`, `service-account*.json`, `.aws` e `.kube`. |

---

## 2. Protezioni Preesistenti Confermate

- **Autenticazione LAN constant-time:** sia `X-Atlas-Token` / `Authorization: Bearer` sia `X-Atlas-Mesh-Pin` usano confronto in tempo costante (`verify_token_constant_time` / `verify_incoming_pin`).
- **Reverse Proxy awareness:** `is_direct_loopback()` richiede comunque token se sono presenti `X-Forwarded-For` o `Forwarded`.
- **Segreti fuori dal DB in chiaro:** chiavi API, token OAuth, token MCP, PIN peer Mesh, password MQTT e token Home Assistant risiedono nel Vault cifrato AES-256-GCM (`vault.enc` + Portachiavi OS su Desktop).
- **Guardrail azioni sensibili:** scritture Workspace, invio email SMTP, chiamate MCP di scrittura, blocco/sospensione OS, eliminazione file e comandi critici domotica (`unlock`/`disarm`/`arm`) richiedono conferma esplicita `PendingAction`.

---

## 3. Verifiche Raccomandate Post-Release

- In caso di esposizione su Wi-Fi pubbliche o condivise, mantenere **Web Companion LAN disattivato** e rigenerare il token/PIN dopo ogni pairing temporaneo.
- Non registrare server MCP `stdio` provenienti da repository non attendibili e preferire la modalità permessi `read_only` o `ask_write`.

---

## 4. Estensione Audit `v7.0.0` — Connettori Domotica & Wearable (Fasi 30–35)

Data verifica: **23 dicembre 2026**

| Area | Controlli di sicurezza verificati |
| :--- | :--- |
| `smarthome_connectors.rs` | Tutti i campi `secret: true` (Shelly `auth_key`, LG ThinQ `PAT`, BTicino `client_secret`/`refresh_token`, Tuya `access_secret`/`local_keys_json`, SmartThings `PAT`, Vimar/AVE/Tapo password, SwitchBot `token`/`secret`) sono cifrati esclusivamente in `VaultSecrets.extra_tokens` (AES-256-GCM) con prefisso `smarthome_conn:` e **non lasciano mai il backend** (`value: ""`, solo flag booleano `saved`). |
| Rate-limiting & quote | Ogni connettore applica un `rate_limit_ms` in memoria (es. `1100 ms` su Shelly Cloud, `2000 ms` su Tuya) per prevenire abusi o blocchi HTTP `429`. |
| Firma crittografica | Tuya OpenAPI v2.0 e SwitchBot v1.1 usano una implementazione pura RFC 2104 `HMAC-SHA256` basata su `sha2` senza dipendenze esterne aggiuntive. |
| Guardrail dispositivi critici | Serrature SmartThings (`lock`) e SwitchBot (`Smart Lock`) sono automaticamente marcate `is_critical = true`, imponendo conferma esplicita utente prima di ogni azione sensibile. |
| Wearable & Health Connect | Tutte le azioni delle notifiche `WearableExtender` e del Widget Home Android usano `PendingIntent.FLAG_IMMUTABLE`; nessun dato sanitario (`Health Connect`/`HealthKit`) viene inviato a server esterni. |

---

## 5. Estensione Audit `v7.5.0` — Energia, LAN-First, EZVIZ Snapshot & Wearables 2.0 (Fasi 36–39)

Data verifica: **27 dicembre 2026**

| Area | Controlli di sicurezza verificati |
| :--- | :--- |
| Ledger Energia & Alert (`smarthome.rs`) | Limiti rigidi su soglie configurate (`power_limit_watts` `0` o `100..=50000 W`, `energy_price_eur_kwh` `0.01..=5.00`, `device_temp_warn_c` `50..=92°C`); scarto reset/salti anomali `> 50 kWh`; integrazione `W → Wh` bloccata oltre `600s` di gap; ritenzione 14 giorni e cooldown notifiche `15 min` anti-spam. |
| LG ThinQ Connect (`smarthome_connectors.rs`) | `LG_THINQ_PUBLIC_API_KEY` è esclusivamente la chiave gateway pubblica dell'SDK open-source `thinq-connect/pythinqconnect` (non è un segreto utente); il PAT personale resta cifrato nel Vault AES-256-GCM e non lascia mai il backend. |
| Shelly LAN-First (`smarthome_connectors.rs`) | `record_shelly_lan_from_mdns` accetta solo identificativi esadecimali a 12 caratteri e schemi `http://`/`https://`; timeout rigido `1200ms` per ogni tentativo locale con fallback sicuro al Cloud. |
| EZVIZ Snapshot (`smarthome_connectors.rs`, `smarthomePlugin.tsx`) | `parse_ezviz_snapshot_url` rifiuta qualsiasi schema diverso da `https://` (mitigazione SSRF / mixed-content) e la preview `<img>` applica `referrerPolicy="no-referrer"`. |
| Wearables 2.0 (`MainActivity.kt`) | `showWearableSmartHomeAlert` tronca titolo/corpo (`40`/`160` char) per schermi compatti Amazfit/Zepp/Gadgetbridge e riusa esclusivamente `PendingIntent.FLAG_IMMUTABLE`. |

---

## 6. Estensione Audit `v7.7.0` — Modalità Semplice & Matter Multi-Admin (Fasi 40–41)

Data verifica: **27 dicembre 2026**

| Area | Controlli di sicurezza verificati |
| :--- | :--- |
| Pairing Philips Hue (`smarthome.rs`) | `pair_hue_bridge` salva la chiave generata esclusivamente nel Vault AES-256-GCM (`hue_api_key`), restituendo solo il booleano `hue_key_saved`; gestione pulita dell'errore fisico `101`. |
| Login OAuth Home Assistant (`smarthome.rs`) | `exchange_ha_oauth_code` verifica schema `http://`/`https://`, estrae in sicurezza `?code=...` e custodisce `access_token` nel Vault cifrato. |
| Matter Multi-Admin (`matter.rs`, `MainActivity.kt`) | Validazione check digit crittografico **Verhoeff** sui codici `11`/`21` cifre, esclusione PIN vietati CSA (`00000000`, ripetuti, `12345678`, `87654321`), validazione Base38 per QR `MT:...`, mascheramento rigoroso (`code_masked`) in UI/storage e verifica `resolveActivity` anti-crash su Fire TV / device senza GMS. |
| OpenRouter OAuth PKCE (`models.rs`, `ApiKeysModal.tsx`) | Flusso OAuth 2.0 **PKCE `S256`** puro (riusa `cloud_sync::generate_pkce_pair`), `code_verifier` custodito solo in RAM e consumato una sola volta, chiave personale salvata esclusivamente nel Vault AES-256-GCM (`openrouter_api_key`), esposta alla UI solo mascherata (`sk-or-••••XXXX`). |

---

## 7. Estensione Audit `v7.9.0 → v8.6.0` — Aria, Push Remoto, WebDAV, SearXNG, LAN & QR (Fasi 43–50)

Data verifica: **27 dicembre 2026**

| Area | Controlli di sicurezza verificati |
| :--- | :--- |
| Allowlist URL esterni (`commands/core_cloud.rs`) | Funzione pura `is_allowed_external_url()` coperta da unit test: consente solo domini ufficiali Google, Microsoft, OpenRouter, portali AI, WhatsApp/Telegram (`wa.me`, `web.whatsapp.com`, `t.me`) e Home Assistant `/auth/authorize?` privi di whitespace o caratteri di controllo. |
| Qualità dell'Aria & Pollini (`weather.rs`) | Endpoint pubblico HTTPS `air-quality-api.open-meteo.com` in sola lettura senza credenziali, timeout breve `4 s` best-effort. |
| Notifiche Push Remoto (`push_notify.rs`) | `validate_push_server_url()` accetta solo `http://`/`https://` privi di spazi/control char; topic ntfy privo di `?`/`#`; token Bearer / `X-Gotify-Key` custodito esclusivamente nel Vault AES-256-GCM (`push_notify_token_v1`). |
| Backup Sync `WebDAV` / `Nextcloud` (`selfhost_integrations.rs`) | `build_webdav_file_url()` blocca esplicitamente `..` e `\\` (anti-path-traversal); password app custodita solo nel Vault (`webdav_sync_password_v1`); upload/download espliciti via `Carica ora` / `Ripristina`. |
| `SearXNG`, `OSRM`, `Fronius`, `Shelly 3EM`, `Paperless-ngx`, `Kodi`, `Jellyfin` | Tutti gli URL base passano da `validate_http_url()`; `parse_searxng_results()` scarta qualsiasi risultato non `http://`/`https://`; eventuali token (`paperless_api_token_v1`, `jellyfin_api_key_v1`) restano nel Vault. |
| Scanner QR (`qrScanner.ts`) | Usa esclusivamente l'API nativa browser `BarcodeDetector` a zero dipendenze esterne; decodifica passiva senza esecuzione automatica di URL (solo compilazione del campo Matter `MT:...` con validazione Verhoeff/Base38 lato Rust). |
| Provider AI aggiuntivi (`Mistral`, `GitHub Models`) | Chiavi separate nel Vault (`mistral_api_key`, `github_models_api_key`) senza mai passare da file `.env`; failover automatico su `429`/quota confinato ai soli provider già configurati dall'utente. |

---

## 8. Estensione Audit `v9.1.1` — Sincronizzazione E2EE PAT & Client ID/Secret

Data verifica: **27 dicembre 2026**

| Area | Controlli di sicurezza verificati |
| :--- | :--- |
| Allowlist export `extra_tokens` (`vault.rs`, `storage/mod.rs`) | Solo chiavi approvate da `is_syncable_smarthome_token()` (`smarthome_conn:*`, `mqtt_password`) e `is_syncable_extra_ai_token()` (`openrouter_api_key`, `mistral_api_key`, `github_models_api_key`) vengono incluse in `.atlasbak` quando `include_keys == true` e protette da passphrase E2EE ≥ 8 caratteri (`PBKDF2-HMAC-SHA256` 210.000 iterazioni + `AES-256-GCM`). |
| Esclusione segreti di sessione/pairing | `google_refresh_token`, `microsoft_refresh_token`, `cloud_sync_passphrase` e `mesh_pin:*` restano strettamente locali al dispositivo e non vengono mai esportati. |
| Guardia anti-rottura OAuth built-in (`storage/mod.rs`) | In modalità `merge`, eventuali `google_client_id` / `google_client_secret` / `microsoft_client_id` remoti non sovrascrivono un account già autenticato localmente con Client ID built-in (`refresh_token` attivo e `client_id` locale vuoto). |
| Guardia anti-wipe (`cloud_sync/mod.rs`, `vault.rs`) | `backup_envelope_includes_keys()` impedisce che un secondo dispositivo con il toggle locale disattivo azzeri gli snapshot cloud E2EE già contenenti segreti durante un `sync` bidirezionale (mantenendo sempre la cifratura con passphrase ≥ 8 caratteri). |
