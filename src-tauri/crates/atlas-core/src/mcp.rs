//! ATLAS Core - Client Nativo Model Context Protocol (MCP) & Controllo Permessi (Fase 16)
//!
//! ## Ruolo architetturale
//! Collega tool esterni 100% gratuiti conformi a **Model Context Protocol (JSON-RPC 2.0)**
//! supportando due trasporti intercambiabili:
//! - **HTTP / SSE (`http_sse`):** multipiattaforma (Desktop, Android/iOS, Bridge) con supporto
//!   automatico alle risposte `application/json` e `text/event-stream` e sessione `mcp-session-id`;
//! - **Locale Stdio (`stdio`):** solo Desktop (Windows/Linux/macOS) tramite sottoprocesso
//!   figlio collegato via pipe `stdin`/`stdout`.
//!
//! ## Sicurezza, permessi e persistenza
//! - Configurazione dei server e cache dei tool scoperti salvati in SQLite (`kv_meta`, chiave
//!   `mcp_servers_v1`); eventuali Bearer Token cifrati nel Vault AES-256-GCM (`mcp_token_<id>`).
//! - Validazione rigorosa di endpoint (`http://` o `https://`, nessun carattere di controllo) e
//!   di comandi/argomenti `stdio` (nessun carattere di controllo o byte nullo `\0`).
//! - Tre profili di permesso per server:
//!   - `read_only`: blocca qualsiasi tool classificato come scrittura;
//!   - `ask_write`: richiede conferma esplicita dell'utente (`PendingAction`) prima di eseguire
//!     tool di scrittura;
//!   - `trusted`: autorizza l'esecuzione diretta senza conferma preventiva.
//! - L'output dei tool viene sempre troncato a `MAX_TOOL_OUTPUT_CHARS` per proteggere il contesto AI.

use std::time::Duration;

use chrono::Utc;
use reqwest::Client;
use serde_json::{json, Value};

use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, McpServerConfig, McpServerInput, McpToolCallResult, McpToolSpec,
    PendingAction, WorkspaceActionResult,
};

// ============================================================================
// 1. Costanti di Configurazione
// ============================================================================

/// Chiave in `kv_meta` SQLite che contiene la lista serializzata dei server MCP configurati.
const MCP_SERVERS_META_KEY: &str = "mcp_servers_v1";
/// Prefisso usato nel Vault cifrato per conservare i Bearer Token (`mcp_token_<server_id>`).
const MCP_TOKEN_VAULT_PREFIX: &str = "mcp_token_";
/// Limite massimo di caratteri dell'output di un tool MCP restituito alla UI o al modello AI.
const MAX_TOOL_OUTPUT_CHARS: usize = 8000;

// ============================================================================
// 2. Helper Puri JSON-RPC 2.0, Permessi & Estrazione Output
// ============================================================================

/// Normalizza il trasporto richiesto in `"stdio"` oppure `"http_sse"` (default sicuro multipiattaforma).
fn normalize_transport(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "stdio" | "local" | "cmd" => "stdio".to_string(),
        _ => "http_sse".to_string(),
    }
}

/// Normalizza il profilo permessi del server MCP (`"read_only"`, `"trusted"` o `"ask_write"` di default).
fn normalize_permission_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "read_only" | "readonly" | "ro" => "read_only".to_string(),
        "trusted" | "auto" => "trusted".to_string(),
        _ => "ask_write".to_string(),
    }
}

/// Classifica euristicamente se un tool MCP può alterare dati locali o stato esterno.
///
/// Ispeziona nome e descrizione in minuscolo cercando marcatori tipici di scrittura,
/// esecuzione comandi o mutazione stato (`write`, `delete`, `exec`, `shell`, `push`, ...).
pub fn infer_is_write_tool(name: &str, description: &str) -> bool {
    let hay = format!("{} {}", name, description).to_ascii_lowercase();
    let markers = [
        "write", "create", "delete", "remove", "update", "upsert", "insert", "append", "send",
        "post", "put", "patch", "exec", "run_", "shell", "command", "set_", "toggle", "move",
        "rename", "commit", "push", "deploy", "kill", "stop", "start",
    ];
    markers.iter().any(|m| hay.contains(m))
}

/// Estrae un oggetto JSON-RPC `Value` da una risposta JSON diretta o `text/event-stream` (SSE).
///
/// Strategia:
/// 1. Prova prima il parsing JSON diretto sull'intero corpo (risposta `application/json`).
/// 2. Se fallisce, scansiona le righe SSE cercando payload `data: {...}` (ignorando `[DONE]`):
///    restituisce subito il primo messaggio che contiene `"result"` o `"error"`, altrimenti
///    ripiega sull'ultimo JSON valido trovato nello stream.
pub fn parse_mcp_jsonrpc_body(raw: &str) -> AtlasResult<Value> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AtlasError::Messaggio(
            "Risposta MCP vuota dal server.".to_string(),
        ));
    }

    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        return Ok(val);
    }

    // Estrae l'ultimo messaggio JSON valido da uno stream SSE (`data: {...}`).
    let mut last_valid: Option<Value> = None;
    for line in trimmed.lines() {
        let l = line.trim();
        let payload = l
            .strip_prefix("data:")
            .map(str::trim)
            .unwrap_or("");
        if payload.is_empty() || payload == "[DONE]" {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(payload) {
            if v.get("result").is_some() || v.get("error").is_some() {
                return Ok(v);
            }
            last_valid = Some(v);
        }
    }

    last_valid.ok_or_else(|| {
        AtlasError::Messaggio("Formato JSON-RPC/SSE non riconosciuto nella risposta MCP.".into())
    })
}

/// Estrae il campo `"result"` da una risposta JSON-RPC 2.0 o traduce `"error"` in `AtlasError`.
fn extract_mcp_error_or_result(resp: &Value) -> AtlasResult<Value> {
    if let Some(err) = resp.get("error") {
        let code = err.get("code").and_then(|c| c.as_i64()).unwrap_or(-32000);
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("Errore MCP sconosciuto");
        return Err(AtlasError::Messaggio(format!("MCP [{code}] {msg}")));
    }
    Ok(resp.get("result").cloned().unwrap_or(Value::Null))
}

/// Formatta in testo leggibile il campo `result` restituito da `tools/call`.
///
/// Unisce gli elementi di `result.content` (preferendo il campo `text` se presente) e
/// applica il fallback in JSON pretty-printed se `content` è assente; tronca l'output finale
/// a `MAX_TOOL_OUTPUT_CHARS` caratteri.
fn format_mcp_call_content(result: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(arr) = result.get("content").and_then(|c| c.as_array()) {
        for item in arr {
            if let Some(txt) = item.get("text").and_then(|t| t.as_str()) {
                if !txt.trim().is_empty() {
                    parts.push(txt.trim().to_string());
                }
            } else if !item.is_null() {
                parts.push(item.to_string());
            }
        }
    }
    let joined = if parts.is_empty() {
        if result.is_null() {
            "Operazione MCP completata senza output.".to_string()
        } else {
            serde_json::to_string_pretty(result).unwrap_or_else(|_| result.to_string())
        }
    } else {
        parts.join("\n")
    };
    joined.chars().take(MAX_TOOL_OUTPUT_CHARS).collect()
}

/// Restituisce la chiave del Vault associata al Bearer Token di `server_id`.
fn vault_key_for_server(server_id: &str) -> String {
    format!("{MCP_TOKEN_VAULT_PREFIX}{server_id}")
}

/// Valida un endpoint MCP HTTP/SSE prima della connessione o del salvataggio.
///
/// Consente solo schemi `http://` e `https://` (blocca es. `file://`, `ftp://`) e rifiuta
/// caratteri di controllo (`\r`, `\n`, `\0`, ...) per prevenire HTTP header injection.
fn validate_mcp_endpoint(endpoint: &str) -> AtlasResult<()> {
    let trimmed = endpoint.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err(AtlasError::Messaggio(
            "L'endpoint MCP HTTP/SSE deve iniziare con http:// o https://".to_string(),
        ));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(AtlasError::Messaggio(
            "L'endpoint MCP contiene caratteri di controllo non validi.".to_string(),
        ));
    }
    Ok(())
}

/// Valida il comando e gli argomenti destinati all'esecuzione di un server MCP `stdio`.
///
/// Impedisce comandi vuoti, caratteri di controllo nel nome eseguibile (es. `\n`) e byte
/// nulli `\0` negli argomenti passati al processo figlio.
fn validate_mcp_stdio_command(command: &str, args: &[String]) -> AtlasResult<()> {
    let cmd = command.trim();
    if cmd.is_empty() {
        return Err(AtlasError::Messaggio(
            "Specifica il comando eseguibile per il server MCP stdio.".to_string(),
        ));
    }
    if cmd.chars().any(|c| c.is_control()) || args.iter().any(|a| a.contains('\0')) {
        return Err(AtlasError::Messaggio(
            "Il comando o gli argomenti MCP stdio contengono caratteri di controllo non validi."
                .to_string(),
        ));
    }
    Ok(())
}

/// Restituisce l'ID esplicito del server oppure genera uno slug univoco dal suo nome.
fn sanitize_server_id(raw_id: Option<&str>, name: &str) -> String {
    let base = raw_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let slug: String = name
                .to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            let clean = slug.trim_matches('-').to_string();
            if clean.is_empty() {
                format!("mcp-{}", &uuid::Uuid::new_v4().to_string()[..8])
            } else {
                format!("{clean}-{}", &uuid::Uuid::new_v4().to_string()[..6])
            }
        });
    base
}

// ============================================================================
// 3. Servizio McpService
// ============================================================================

/// Gestore nativo dei server Model Context Protocol e dei relativi tool.
///
/// Riutilizza il client HTTP condiviso di ATLAS per il trasporto `http_sse` e gestisce
/// il ciclo di vita di configurazione, discovery e chiamata protetta da permessi.
pub struct McpService {
    client: Client,
}

impl McpService {
    /// Crea una nuova istanza del servizio `McpService`.
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// Carica la lista di server MCP configurati da SQLite (`kv_meta`) allineando il flag `has_token`.
    ///
    /// Il valore segreto del Bearer Token resta confinato nel Vault e non viene mai restituito.
    pub fn list_servers(&self, store: &MemoriaStore) -> Vec<McpServerConfig> {
        let mut servers: Vec<McpServerConfig> = store
            .get_meta_value(MCP_SERVERS_META_KEY)
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();

        for srv in &mut servers {
            srv.has_token = store
                .get_secret(&vault_key_for_server(&srv.id))
                .map(|t| !t.trim().is_empty())
                .unwrap_or(false);
        }
        servers
    }

    /// Salva la configurazione aggiornata dei server MCP in SQLite (`kv_meta`).
    fn save_servers(&self, store: &MemoriaStore, servers: &[McpServerConfig]) -> AtlasResult<()> {
        let json_str = serde_json::to_string(servers)?;
        store.set_meta_value(MCP_SERVERS_META_KEY, &json_str)
    }

    /// Crea o aggiorna un server MCP, cifrando l'eventuale Bearer Token nel Vault.
    ///
    /// Valida endpoint (`http_sse`) oppure comando/argomenti (`stdio`) prima della persistenza.
    /// Se `input.bearer_token` è `Some("")`, rimuove il token esistente; se è `None`, lo conserva.
    pub fn upsert_server(
        &self,
        store: &MemoriaStore,
        input: McpServerInput,
    ) -> AtlasResult<Vec<McpServerConfig>> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AtlasError::Messaggio(
                "Specifica un nome per il server MCP.".to_string(),
            ));
        }

        let transport = normalize_transport(&input.transport);
        let endpoint = input.endpoint.trim().to_string();
        let command = input.command.trim().to_string();
        if transport == "http_sse" {
            validate_mcp_endpoint(&endpoint)?;
        } else {
            validate_mcp_stdio_command(&command, &input.args)?;
        }

        let mut servers = self.list_servers(store);
        let id = sanitize_server_id(input.id.as_deref(), &name);

        if let Some(tok) = input.bearer_token.as_deref() {
            let trimmed = tok.trim();
            if trimmed.is_empty() {
                let _ = store.delete_secret(&vault_key_for_server(&id));
            } else {
                store.save_secret(&vault_key_for_server(&id), trimmed)?;
            }
        }

        let has_token = store
            .get_secret(&vault_key_for_server(&id))
            .map(|t| !t.trim().is_empty())
            .unwrap_or(false);

        let args: Vec<String> = input
            .args
            .into_iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect();

        if let Some(existing) = servers.iter_mut().find(|s| s.id == id) {
            existing.name = name;
            existing.transport = transport;
            existing.endpoint = endpoint;
            existing.command = command;
            existing.args = args;
            existing.enabled = input.enabled;
            existing.permission_mode = normalize_permission_mode(&input.permission_mode);
            existing.has_token = has_token;
        } else {
            servers.push(McpServerConfig {
                id,
                name,
                transport,
                endpoint,
                command,
                args,
                enabled: input.enabled,
                permission_mode: normalize_permission_mode(&input.permission_mode),
                has_token,
                discovered_tools: Vec::new(),
                last_sync: None,
                last_error: None,
            });
        }

        self.save_servers(store, &servers)?;
        Ok(self.list_servers(store))
    }

    /// Elimina un server MCP da SQLite e cancella l'eventuale Bearer Token dal Vault.
    pub fn delete_server(
        &self,
        store: &MemoriaStore,
        server_id: &str,
    ) -> AtlasResult<Vec<McpServerConfig>> {
        let mut servers = self.list_servers(store);
        servers.retain(|s| s.id != server_id.trim());
        let _ = store.delete_secret(&vault_key_for_server(server_id.trim()));
        self.save_servers(store, &servers)?;
        Ok(self.list_servers(store))
    }

    /// Esegue il discovery `tools/list` su un server MCP configurato e aggiorna la cache locale.
    ///
    /// Classifica automaticamente ogni tool come lettura o scrittura tramite `infer_is_write_tool`
    /// e registra `last_sync` (RFC 3339) oppure `last_error` in SQLite.
    pub async fn sync_server_tools(
        &self,
        store: &MemoriaStore,
        server_id: &str,
    ) -> AtlasResult<McpServerConfig> {
        let servers = self.list_servers(store);
        let srv = servers
            .iter()
            .find(|s| s.id == server_id.trim())
            .cloned()
            .ok_or_else(|| AtlasError::Messaggio("Server MCP non trovato.".to_string()))?;

        let token = store.get_secret(&vault_key_for_server(&srv.id));
        let rpc_res = if srv.transport == "stdio" {
            self.stdio_exchange(
                &srv.command,
                &srv.args,
                "tools/list",
                json!({}),
            )
            .await
        } else {
            self.http_exchange(&srv.endpoint, token.as_deref(), "tools/list", json!({}))
                .await
        };

        let mut updated_all = self.list_servers(store);
        let target = updated_all
            .iter_mut()
            .find(|s| s.id == srv.id)
            .ok_or_else(|| AtlasError::Messaggio("Server MCP rimosso durante sync.".to_string()))?;

        match rpc_res {
            Ok(result) => {
                let raw_tools = result
                    .get("tools")
                    .and_then(|t| t.as_array())
                    .cloned()
                    .unwrap_or_default();
                let mut specs = Vec::new();
                for t in raw_tools {
                    let name = t
                        .get("name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if name.is_empty() {
                        continue;
                    }
                    let desc = t
                        .get("description")
                        .and_then(|d| d.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let schema = t.get("inputSchema").cloned().unwrap_or_else(|| json!({}));
                    let is_write_hint = infer_is_write_tool(&name, &desc);
                    specs.push(McpToolSpec {
                        server_id: srv.id.clone(),
                        server_name: srv.name.clone(),
                        name,
                        description: desc,
                        input_schema: schema,
                        is_write_hint,
                    });
                }
                target.discovered_tools = specs;
                target.last_sync = Some(Utc::now().to_rfc3339());
                target.last_error = None;
                let snapshot = target.clone();
                self.save_servers(store, &updated_all)?;
                Ok(snapshot)
            }
            Err(e) => {
                target.last_error = Some(e.to_string());
                let _ = self.save_servers(store, &updated_all);
                Err(e)
            }
        }
    }

    /// Valuta permessi ed esegue `tools/call` su un server MCP abilitato.
    ///
    /// Comportamento di sicurezza:
    /// - se `read_only` e il tool è di scrittura: nega l'esecuzione (`ok = false`);
    /// - se `ask_write`, il tool è di scrittura e `confirmed == false`: non chiama il server e
    ///   restituisce `requires_confirmation = true`;
    /// - accetta sia `id` sia `name` case-insensitive per risolvere il server.
    pub async fn call_tool(
        &self,
        store: &MemoriaStore,
        server_id: &str,
        tool_name: &str,
        arguments: Value,
        confirmed: bool,
    ) -> McpToolCallResult {
        let servers = self.list_servers(store);
        let Some(srv) = servers
            .iter()
            .find(|s| s.id == server_id.trim() || s.name.eq_ignore_ascii_case(server_id.trim()))
            .cloned()
        else {
            return McpToolCallResult {
                ok: false,
                server_id: server_id.to_string(),
                tool_name: tool_name.to_string(),
                requires_confirmation: false,
                content: String::new(),
                error: Some(format!("Server MCP '{server_id}' non trovato.")),
            };
        };

        if !srv.enabled {
            return McpToolCallResult {
                ok: false,
                server_id: srv.id,
                tool_name: tool_name.to_string(),
                requires_confirmation: false,
                content: String::new(),
                error: Some(format!("Il server MCP '{}' è disabilitato.", srv.name)),
            };
        }

        let spec = srv.discovered_tools.iter().find(|t| t.name == tool_name.trim());
        let is_write = spec
            .map(|t| t.is_write_hint)
            .unwrap_or_else(|| infer_is_write_tool(tool_name, ""));

        if srv.permission_mode == "read_only" && is_write {
            return McpToolCallResult {
                ok: false,
                server_id: srv.id,
                tool_name: tool_name.to_string(),
                requires_confirmation: false,
                content: String::new(),
                error: Some(format!(
                    "Permesso MCP negato: il server '{}' è configurato in sola lettura.",
                    srv.name
                )),
            };
        }

        if srv.permission_mode == "ask_write" && is_write && !confirmed {
            return McpToolCallResult {
                ok: false,
                server_id: srv.id,
                tool_name: tool_name.to_string(),
                requires_confirmation: true,
                content: String::new(),
                error: Some("Richiesta conferma utente esplicita per tool MCP di scrittura.".into()),
            };
        }

        let token = store.get_secret(&vault_key_for_server(&srv.id));
        let params = json!({
            "name": tool_name.trim(),
            "arguments": if arguments.is_object() { arguments } else { json!({}) }
        });

        let res = if srv.transport == "stdio" {
            self.stdio_exchange(&srv.command, &srv.args, "tools/call", params)
                .await
        } else {
            self.http_exchange(&srv.endpoint, token.as_deref(), "tools/call", params)
                .await
        };

        match res {
            Ok(val) => {
                let is_err = val.get("isError").and_then(|b| b.as_bool()).unwrap_or(false);
                let content = format_mcp_call_content(&val);
                McpToolCallResult {
                    ok: !is_err,
                    server_id: srv.id,
                    tool_name: tool_name.to_string(),
                    requires_confirmation: false,
                    content: content.clone(),
                    error: if is_err { Some(content) } else { None },
                }
            }
            Err(e) => McpToolCallResult {
                ok: false,
                server_id: srv.id,
                tool_name: tool_name.to_string(),
                requires_confirmation: false,
                content: String::new(),
                error: Some(e.to_string()),
            },
        }
    }

    /// Esegue un `PendingAction` già confermato dall'utente con `kind == "mcp_call"`.
    pub async fn execute_confirmed_action(
        &self,
        store: &MemoriaStore,
        action: &PendingAction,
    ) -> AtlasResult<WorkspaceActionResult> {
        let server_id = action
            .payload
            .get("server_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let tool_name = action
            .payload
            .get("tool")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let args = action
            .payload
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));

        let res = self.call_tool(store, server_id, tool_name, args, true).await;
        Ok(WorkspaceActionResult {
            ok: res.ok,
            kind: action.kind.clone(),
            message: if res.ok {
                if res.content.is_empty() {
                    format!("Tool MCP '{tool_name}' eseguito con successo.")
                } else {
                    res.content
                }
            } else {
                res.error
                    .unwrap_or_else(|| "Errore esecuzione tool MCP.".to_string())
            },
            item_id: Some(format!("{server_id}::{tool_name}")),
            html_link: None,
        })
    }

    /// Verifica se un'invocazione MCP richiede conferma preventiva (`PendingAction`) in base ai permessi.
    ///
    /// Restituisce `Some(PendingAction)` solo quando il server è abilitato, impostato in
    /// modalità `ask_write` e il tool risulta classificato come operazione di scrittura.
    pub fn pending_action_if_needed(
        &self,
        store: &MemoriaStore,
        server_id: &str,
        tool_name: &str,
        arguments: Value,
    ) -> Option<PendingAction> {
        let servers = self.list_servers(store);
        let srv = servers.iter().find(|s| {
            s.enabled
                && (s.id == server_id.trim() || s.name.eq_ignore_ascii_case(server_id.trim()))
        })?;
        let spec = srv
            .discovered_tools
            .iter()
            .find(|t| t.name == tool_name.trim());
        let is_write = spec
            .map(|t| t.is_write_hint)
            .unwrap_or_else(|| infer_is_write_tool(tool_name, ""));

        if srv.permission_mode == "ask_write" && is_write {
            return Some(PendingAction {
                id: format!("mcp-{}", &uuid::Uuid::new_v4().to_string()[..8]),
                kind: "mcp_call".to_string(),
                title: format!("Tool MCP '{}' ({})", tool_name.trim(), srv.name),
                summary: format!(
                    "Esecuzione tool MCP di scrittura con argomenti: {}",
                    arguments
                ),
                payload: json!({
                    "server_id": srv.id,
                    "tool": tool_name.trim(),
                    "arguments": arguments,
                }),
            });
        }
        None
    }

    /// Costruisce il catalogo sintetico dei tool MCP abilitati da iniettare nel prompt di sistema AI.
    ///
    /// Limita l'elenco ai primi 18 tool per server e tronca ogni descrizione a 120 caratteri
    /// per contenere il consumo di token nel contesto conversazionale.
    pub fn build_prompt_context(&self, store: &MemoriaStore) -> String {
        let servers = self.list_servers(store);
        let mut lines = Vec::new();
        for srv in servers.iter().filter(|s| s.enabled) {
            if srv.discovered_tools.is_empty() {
                continue;
            }
            lines.push(format!(
                "Server MCP '{}' (id='{}', permessi={}):",
                srv.name, srv.id, srv.permission_mode
            ));
            for tool in srv.discovered_tools.iter().take(18) {
                let kind_tag = if tool.is_write_hint { "scrittura" } else { "lettura" };
                let desc_short: String = tool.description.chars().take(120).collect();
                lines.push(format!("  - {} [{}]: {}", tool.name, kind_tag, desc_short));
            }
        }
        if lines.is_empty() {
            return String::new();
        }
        format!(
            "\n[TOOL MCP ESTERNI DISPONIBILI]\n{}\n\
Per invocarne uno usa [AZIONE:MCP_CALL:{{\"server_id\":\"id\",\"tool\":\"nome_tool\",\"arguments\":{{...}}}}].\n",
            lines.join("\n")
        )
    }

    /// Esegue uno scambio JSON-RPC 2.0 su trasporto HTTP / Streamable SSE.
    ///
    /// Sequenza operativa:
    /// 1. Valida lo schema e l'assenza di caratteri di controllo nell'endpoint;
    /// 2. Esegue un handshake `initialize` best-effort (`protocolVersion: "2024-11-05"`) per
    ///    catturare l'eventuale header `mcp-session-id`;
    /// 3. Invia la richiesta target (`tools/list` o `tools/call`) con `Bearer` token e sessione;
    /// 4. Interpreta il body come JSON diretto oppure come stream SSE (`data: {...}`).
    async fn http_exchange(
        &self,
        endpoint: &str,
        bearer_token: Option<&str>,
        method: &str,
        params: Value,
    ) -> AtlasResult<Value> {
        validate_mcp_endpoint(endpoint)?;
        let mut session_id: Option<String> = None;

        // Handshake `initialize` (best-effort se il server richiede sessione MCP esplicita).
        let init_body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "ATLAS", "version": env!("CARGO_PKG_VERSION") }
            }
        });
        let mut init_req = self
            .client
            .post(endpoint)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&init_body)
            .timeout(Duration::from_secs(10));
        if let Some(tok) = bearer_token.map(str::trim).filter(|t| !t.is_empty()) {
            init_req = init_req.bearer_auth(tok);
        }
        if let Ok(resp) = init_req.send().await {
            if let Some(sid) = resp
                .headers()
                .get("mcp-session-id")
                .and_then(|h| h.to_str().ok())
            {
                session_id = Some(sid.to_string());
            }
        }

        // Chiamata target (`tools/list` o `tools/call`).
        let rpc_body = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": method,
            "params": params,
        });
        let mut req = self
            .client
            .post(endpoint)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&rpc_body)
            .timeout(Duration::from_secs(20));
        if let Some(tok) = bearer_token.map(str::trim).filter(|t| !t.is_empty()) {
            req = req.bearer_auth(tok);
        }
        if let Some(ref sid) = session_id {
            req = req.header("mcp-session-id", sid);
        }

        let resp = req.send().await?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(AtlasError::Messaggio(format!(
                "Server MCP HTTP {}: {}",
                status.as_u16(),
                text.chars().take(240).collect::<String>()
            )));
        }

        let parsed = parse_mcp_jsonrpc_body(&text)?;
        extract_mcp_error_or_result(&parsed)
    }

    /// Stub mobile: il trasporto `stdio` (spawn di sottoprocessi locali) è disponibile solo su Desktop.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    async fn stdio_exchange(
        &self,
        _command: &str,
        _args: &[String],
        _method: &str,
        _params: Value,
    ) -> AtlasResult<Value> {
        Err(AtlasError::Messaggio(
            "Il trasporto MCP `stdio` è disponibile solo su Desktop; su mobile usa `http_sse`."
                .to_string(),
        ))
    }

    /// Esegue uno scambio JSON-RPC 2.0 con un server MCP locale su Desktop via pipe `stdin`/`stdout`.
    ///
    /// Flusso e garanzie di isolamento:
    /// - avvia il processo figlio dentro `spawn_blocking` con `stderr` scartato (`null`);
    /// - invia in sequenza `initialize` (`id: 1`), `notifications/initialized` e la chiamata
    ///   target (`id: 2`) sul canale `stdin`;
    /// - legge `stdout` su un thread ausiliario collegato tramite `mpsc::channel` così da poter
    ///   applicare un timeout rigoroso di 10s senza bloccarsi su `read_line`;
    /// - termina forzatamente (`kill` + `wait`) il processo figlio prima di uscire per evitare
    ///   processi orfani o zombie.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    async fn stdio_exchange(
        &self,
        command: &str,
        args: &[String],
        method: &str,
        params: Value,
    ) -> AtlasResult<Value> {
        use std::io::{BufRead, BufReader, Write};
        use std::process::{Command, Stdio};
        use std::sync::mpsc;

        let cmd_str = command.trim().to_string();
        let args_vec = args.to_vec();
        let method_str = method.to_string();
        validate_mcp_stdio_command(&cmd_str, &args_vec)?;

        tokio::task::spawn_blocking(move || -> AtlasResult<Value> {
            let mut child = Command::new(&cmd_str)
                .args(&args_vec)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| {
                    AtlasError::Messaggio(format!("Avvio comando MCP '{cmd_str}' fallito: {e}"))
                })?;

            let mut stdin = child
                .stdin
                .take()
                .ok_or_else(|| AtlasError::Messaggio("Pipe stdin MCP non disponibile.".into()))?;
            let stdout = child
                .stdout
                .take()
                .ok_or_else(|| AtlasError::Messaggio("Pipe stdout MCP non disponibile.".into()))?;

            let init_msg = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": { "name": "ATLAS", "version": env!("CARGO_PKG_VERSION") }
                }
            });
            let notif_msg = json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            });
            let call_msg = json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": method_str,
                "params": params
            });

            writeln!(stdin, "{init_msg}")?;
            writeln!(stdin, "{notif_msg}")?;
            writeln!(stdin, "{call_msg}")?;
            stdin.flush()?;

            // Thread lettore dedicato: permette il polling con deadline tramite `recv_timeout`.
            let (tx, rx) = mpsc::channel::<String>();
            std::thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            });

            // Attende la risposta JSON-RPC con `"id": 2` ignorando la risposta a `initialize` (`id: 1`).
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            let mut final_res: Option<AtlasResult<Value>> = None;
            while std::time::Instant::now() < deadline {
                let rem = deadline.saturating_duration_since(std::time::Instant::now());
                match rx.recv_timeout(rem.min(Duration::from_millis(500))) {
                    Ok(line) => {
                        let t = line.trim();
                        if t.is_empty() {
                            continue;
                        }
                        if let Ok(val) = serde_json::from_str::<Value>(t) {
                            if val.get("id").and_then(|v| v.as_i64()) == Some(2) {
                                final_res = Some(extract_mcp_error_or_result(&val));
                                break;
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }

            // Chiude esplicitamente il sottoprocesso MCP per non lasciare processi orfani in background.
            let _ = child.kill();
            let _ = child.wait();

            final_res.unwrap_or_else(|| {
                Err(AtlasError::Messaggio(
                    "Timeout attesa risposta JSON-RPC dal processo MCP stdio.".into(),
                ))
            })
        })
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore task MCP stdio: {e}")))?
    }
}

// ============================================================================
// 4. Unit Test MCP Offline
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Crea uno `MemoriaStore` isolato in una directory temporanea univoca per i unit test.
    fn test_store() -> MemoriaStore {
        let dir = std::env::temp_dir().join(format!("atlas_mcp_test_{}", uuid::Uuid::new_v4()));
        MemoriaStore::new(&dir)
    }

    /// Verifica CRUD server MCP e cifratura/rimozione del Bearer Token nel Vault.
    #[test]
    fn test_mcp_server_crud_e_vault_token() {
        let store = test_store();
        let svc = McpService::new(Client::new());

        let list = svc
            .upsert_server(
                &store,
                McpServerInput {
                    id: Some("fs-local".into()),
                    name: "Filesystem Locale".into(),
                    transport: "stdio".into(),
                    endpoint: String::new(),
                    command: "npx".into(),
                    args: vec!["-y".into(), "@modelcontextprotocol/server-filesystem".into()],
                    bearer_token: Some("secret-tok-123".into()),
                    enabled: true,
                    permission_mode: "ask_write".into(),
                },
            )
            .expect("upsert ok");

        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "fs-local");
        assert!(list[0].has_token);

        let after_del = svc.delete_server(&store, "fs-local").expect("delete ok");
        assert!(after_del.is_empty());
        assert!(store.get_secret(&vault_key_for_server("fs-local")).is_none());
    }

    /// Verifica parsing SSE JSON-RPC, guardrail `ask_write` e validazione sicurezza endpoint/stdio.
    #[tokio::test]
    async fn test_mcp_permessi_e_parser_jsonrpc() {
        let sse_raw = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"read_note\"}]}}\n\n";
        let parsed = parse_mcp_jsonrpc_body(sse_raw).expect("parse sse");
        assert_eq!(parsed["id"], 2);
        assert_eq!(parsed["result"]["tools"][0]["name"], "read_note");

        let store = test_store();
        let svc = McpService::new(Client::new());
        svc.upsert_server(
            &store,
            McpServerInput {
                id: Some("srv-ask".into()),
                name: "Ops Server".into(),
                transport: "http_sse".into(),
                endpoint: "http://127.0.0.1:9999/mcp".into(),
                command: String::new(),
                args: vec![],
                bearer_token: None,
                enabled: true,
                permission_mode: "ask_write".into(),
            },
        )
        .expect("upsert");

        // Un tool con hint di scrittura deve chiedere conferma preventiva.
        let pending = svc.pending_action_if_needed(&store, "srv-ask", "write_file", json!({"path": "a.txt"}));
        assert!(pending.is_some());
        assert_eq!(pending.unwrap().kind, "mcp_call");

        let res = svc
            .call_tool(&store, "srv-ask", "write_file", json!({}), false)
            .await;
        assert!(!res.ok);
        assert!(res.requires_confirmation);

        // Validazione sicurezza su caratteri di controllo e schemi URL non consentiti.
        assert!(validate_mcp_endpoint("file:///etc/passwd").is_err());
        assert!(validate_mcp_stdio_command("npx\nrm", &[]).is_err());
        assert!(validate_mcp_stdio_command("npx", &["bad\0arg".into()]).is_err());
    }
}
