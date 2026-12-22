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
