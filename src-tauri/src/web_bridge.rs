//! ATLAS Bridge HTTP/SSE Desktop & Web Companion LAN
//!
//! ## Ruolo e architettura
//! Questo modulo espone l'istanza condivisa di `AtlasCore` su un server HTTP e
//! Server-Sent Events (SSE) basato su `axum`, avviato direttamente dal runtime
//! desktop di Tauri (`127.0.0.1:47821` di default). Permette di utilizzare la
//! Web UI reale di ATLAS da browser (sviluppo Vite su `localhost:5173`, Web
//! Companion locale o dispositivi sulla rete LAN in modalità opt-in), fungere
//! da nodo di sincronizzazione cifrata **ATLAS Mesh P2P**, e condividere
//! l'endpoint locale Ollama con altri dispositivi fidati sulla LAN.
//!
//! ## Flusso dati principale
//! - `/api/health`: stato sintetico del bridge e indicazione `is_loopback`.
//! - `/api/auth/verify`: verifica del PIN/Token per i client non loopback.
//! - `/api/rpc/{method}`: dispatcher unificato che mappa le chiamate JSON sui
//!   metodi di `AtlasCore` (con le stesse convenzioni camelCase/snake_case).
//! - `/api/chat/stream`: streaming SSE degli eventi di generazione chat.
//! - `/api/tts`: sintesi vocale con rilevamento automatico `audio/wav`/`audio/mpeg`.
//! - `/api/mesh/exchange`: scambio bidirezionale di pacchetti Mesh cifrati.
//! - `/api/local-ai/*`: proxy protetto verso il server Ollama locale (`/v1` e `/api/embed`).
//! - `/` e `/{*path}`: erogazione degli asset statici embedded della Web UI con
//!   fallback SPA verso `index.html`.
//!
//! ## Sicurezza e vincoli di rete
//! - Accesso loopback diretto (`127.0.0.1`/`::1`) consentito senza token SOLO
//!   se mancano header di forwarding (`X-Forwarded-For`, `Forwarded`), per
//!   impedire bypass tramite reverse proxy locali.
//! - Confronto del token/PIN eseguito in tempo costante (XOR cumulativo) per
//!   mitigare attacchi timing side-channel.
//! - Limiti espliciti sui body HTTP (`DefaultBodyLimit` 16 MiB) e sui pacchetti
//!   Mesh (8 MiB), più header di sicurezza standard (`nosniff`, `DENY`,
//!   `no-referrer`) su tutte le risposte.
//! - Operazioni ad alto impatto (`run_power_action`, `restart_app`) bloccate
//!   da client LAN; `access_token` oscurato fuori dal loopback.
//! - Responder mDNS best-effort su `224.0.0.251:5353` attivo solo quando la
//!   modalità LAN è abilitata.

use atlas_core::smarthome_realtime::{build_mdns_service_announcement, extract_mdns_ascii_tokens};
use atlas_core::types::{
    CloudDocumentReadResult, CloudDocumentSearchResult, DeviceContextOverride, PendingAction,
    ProactivePreferences, SmartHomeConfigPatch, SmartHomeDevice, SmartHomeScene, WeatherData,
};
use atlas_core::AtlasCore;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{stream, StreamExt};
use rand::Rng;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use tauri::AppHandle;
use tokio::sync::{mpsc, oneshot};

// ============================================================================
// 1. Costanti di Configurazione
// ============================================================================

/// Porta TCP predefinita su cui ascolta il Bridge HTTP/SSE locale.
pub const DEFAULT_WEB_BRIDGE_PORT: u16 = 47821;
/// Chiave di persistenza nella tabella SQLite `kv_meta` per la configurazione del bridge.
const META_KEY_WEB_BRIDGE: &str = "web_bridge_config";
/// Alfabeto leggibile per il PIN/Token LAN (esclude caratteri ambigui come `0`, `O`, `1`, `I`).
const TOKEN_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
/// Limite massimo del body HTTP accettato dal router `axum` (16 MiB) per upload immagini/audio.
const MAX_BRIDGE_BODY_BYTES: usize = 16 * 1024 * 1024;
/// Limite massimo ammesso per un pacchetto cifrato in ingresso su `/api/mesh/exchange` (8 MiB).
const MAX_MESH_PACKET_BYTES: usize = 8 * 1024 * 1024;

// ============================================================================
// 2. Tipi Configurazione, Stato & Errori HTTP
// ============================================================================

/// Configurazione persistente del Bridge HTTP/SSE salvata in SQLite (`kv_meta`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebBridgeConfig {
    /// Indica se il server HTTP/SSE deve avviarsi automaticamente con la shell desktop.
    pub enabled: bool,
    /// Se `true`, effettua il bind su `0.0.0.0` (LAN opt-in) e avvia il responder mDNS.
    pub lan_enabled: bool,
    /// Porta TCP di ascolto (sempre `>= 1024` per evitare porte privilegiate OS).
    pub port: u16,
    /// PIN/Token condiviso (`XXXX-XXXX`) richiesto ai client non loopback.
    pub access_token: String,
}

/// Fotografia dello stato operativo del Bridge HTTP/SSE restituita a UI e IPC.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebBridgeStatus {
    /// Sempre `true` su target desktop (la variante mobile restituisce `false`).
    pub supported: bool,
    /// Indica se il listener TCP `axum` è attualmente attivo.
    pub running: bool,
    /// Valore persistito di abilitazione bridge.
    pub enabled: bool,
    /// Indica se l'esposizione su rete LAN (`0.0.0.0`) è abilitata.
    pub lan_enabled: bool,
    /// Porta TCP configurata.
    pub port: u16,
    /// Indirizzo completo di bind (`127.0.0.1:PORT` o `0.0.0.0:PORT`).
    pub bind_addr: String,
    /// URL locale garantito raggiungibile dalla stessa macchina.
    pub local_url: String,
    /// Elenco degli URL IPv4 raggiungibili dai dispositivi in LAN quando attivo.
    pub lan_urls: Vec<String>,
    /// Token di accesso corrente (azzerato nelle risposte RPC verso client LAN).
    pub access_token: String,
    /// Eventuale ultimo errore di bind o interruzione del server HTTP.
    pub last_error: Option<String>,
}

/// Stato runtime volatile protetto da `Mutex` all'interno di `WebBridgeManager`.
struct BridgeRuntime {
    /// Canale one-shot usato per innescare lo shutdown ordinato di `axum` e del responder mDNS.
    shutdown_tx: Option<oneshot::Sender<()>>,
    /// Vero finché il task del server HTTP è in esecuzione.
    running: bool,
    /// Ultimo messaggio di errore diagnostico registrato durante avvio o esecuzione.
    last_error: Option<String>,
}

/// Stato condiviso (`Arc`) iniettato in tutti gli handler e middleware del router `axum`.
struct BridgeHttpState {
    /// Riferimento condiviso al motore di dominio `AtlasCore`.
    core: Arc<AtlasCore>,
    /// Handle dell'app Tauri per risolvere gli asset embedded (assente nei test HTTP isolati).
    app: Option<AppHandle>,
    /// Riferimento al manager per leggere configurazione, stato e token aggiornati.
    manager: Arc<WebBridgeManager>,
}

/// Errore HTTP strutturato convertito in risposta JSON uniformata per tutti i client.
#[derive(Debug)]
struct RpcError {
    /// Codice di stato HTTP da restituire al client.
    status: StatusCode,
    /// Messaggio diagnostico leggibile dall'utente o dal frontend.
    message: String,
    /// Segnala alla UI Web Companion se deve richiedere l'inserimento del PIN/Token.
    auth_required: bool,
}

impl RpcError {
    /// Costruisce un errore `400 Bad Request` (parametri mancanti, non validi o troppo grandi).
    fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: msg.into(),
            auth_required: false,
        }
    }

    /// Costruisce un errore `500 Internal Server Error` per guasti interni o upstream.
    fn internal(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: msg.into(),
            auth_required: false,
        }
    }

    /// Costruisce un errore `401 Unauthorized` marcando `auth_required = true`.
    fn unauthorized(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: msg.into(),
            auth_required: true,
        }
    }

    /// Costruisce un errore `403 Forbidden` per operazioni bloccate da policy di sicurezza.
    fn forbidden(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            message: msg.into(),
            auth_required: false,
        }
    }
}

/// Serializza `RpcError` nel formato JSON standard `{ ok: false, error, auth_required }`.
impl IntoResponse for RpcError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({
                "ok": false,
                "error": self.message,
                "auth_required": self.auth_required,
            })),
        )
            .into_response()
    }
}

// ============================================================================
// 3. Helper Puri: Token, Rete, Autenticazione & Parsing Argomenti JSON
// ============================================================================

/// Genera un PIN/Token leggibile (formato `XXXX-XXXX`) per autenticare i client LAN.
///
/// Usa un generatore crittograficamente sicuro (`rand::thread_rng`) sull'alfabeto
/// privo di caratteri visivamente ambigui e inserisce il trattino separatore a metà.
fn generate_access_token() -> String {
    let mut rng = rand::thread_rng();
    let mut chars = Vec::with_capacity(9);
    for idx in 0..8 {
        if idx == 4 {
            chars.push(b'-');
        }
        let pick = rng.gen_range(0..TOKEN_ALPHABET.len());
        chars.push(TOKEN_ALPHABET[pick]);
    }
    String::from_utf8(chars).unwrap_or_else(|_| "ATLS-2026".to_string())
}

/// Risolve la porta TCP del bridge leggendo la variabile `ATLAS_WEB_BRIDGE_PORT`.
///
/// Accetta solo porte non privilegiate (`>= 1024`) e ripiega su
/// `DEFAULT_WEB_BRIDGE_PORT` se la variabile è assente o non valida.
fn default_bridge_port() -> u16 {
    std::env::var("ATLAS_WEB_BRIDGE_PORT")
        .ok()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&p| p >= 1024)
        .unwrap_or(DEFAULT_WEB_BRIDGE_PORT)
}

/// Confronta due token in tempo costante normalizzando spazi e maiuscole/minuscole.
///
/// ### Sicurezza
/// Dopo aver verificato che le lunghezze coincidano e che il token atteso non sia
/// vuoto, accumula le differenze bit a bit tramite XOR (`diff |= x ^ y`) senza
/// uscite anticipate sul primo byte diverso, riducendo l'esposizione a timing attack.
fn verify_token_constant_time(expected: &str, provided: &str) -> bool {
    let a = expected.trim().to_ascii_uppercase();
    let b = provided.trim().to_ascii_uppercase();
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Estrae il token dall'header `X-Atlas-Token` o, in alternativa, da `Authorization: Bearer ...`.
///
/// Restituisce `None` se nessuno degli header è presente o se il valore risulta vuoto.
fn extract_token_from_headers(headers: &HeaderMap) -> Option<String> {
    if let Some(v) = headers.get("x-atlas-token").and_then(|h| h.to_str().ok()) {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(v) = headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()) {
        let trimmed = v.trim();
        if let Some(rest) = trimmed
            .strip_prefix("Bearer ")
            .or_else(|| trimmed.strip_prefix("bearer "))
        {
            let tok = rest.trim();
            if !tok.is_empty() {
                return Some(tok.to_string());
            }
        }
    }
    None
}

/// Determina se la richiesta proviene direttamente da loopback senza header proxy forward.
///
/// Controlla sia l'indirizzo IP sorgente TCP (`addr.ip().is_loopback()`) sia
/// l'assenza di header `X-Forwarded-For` / `Forwarded`.
fn is_direct_loopback(addr: SocketAddr, headers: &HeaderMap) -> bool {
    if !addr.ip().is_loopback() {
        return false;
    }
    // Se un reverse proxy locale inoltra traffico esterno, richiede comunque autenticazione.
    !headers.contains_key("x-forwarded-for") && !headers.contains_key("forwarded")
}

/// Verifica l'autorizzazione di una richiesta HTTP verso `WebBridgeManager`.
///
/// Restituisce `Ok(true)` per traffico loopback diretto, `Ok(false)` per client LAN
/// autenticati correttamente con `expected_token`, oppure `Err(RpcError::unauthorized)`.
fn check_peer_auth(
    addr: SocketAddr,
    headers: &HeaderMap,
    expected_token: &str,
) -> Result<bool, RpcError> {
    let loopback = is_direct_loopback(addr, headers);
    if loopback {
        return Ok(true);
    }
    let provided = extract_token_from_headers(headers)
        .ok_or_else(|| RpcError::unauthorized("Token di accesso richiesto per client LAN."))?;
    if !verify_token_constant_time(expected_token, &provided) {
        return Err(RpcError::unauthorized("Token di accesso non valido."));
    }
    Ok(false)
}

/// Autorizza richieste peer LAN verso il proxy Ollama (`/api/local-ai/...`) tramite Web Token o PIN ATLAS Mesh.
///
/// Accetta nell'ordine:
/// 1. Connessione loopback diretta (`Ok(true)`).
/// 2. Header `X-Atlas-Mesh-Pin` validato da `AtlasCore::verify_mesh_pin` (`Ok(false)`),
///    utile quando un telefono o secondo PC accoppiato via Mesh interroga Ollama Desktop.
/// 3. Header `X-Atlas-Token` / `Authorization: Bearer` verificato in tempo costante (`Ok(false)`).
fn check_local_ai_peer_auth(
    addr: SocketAddr,
    headers: &HeaderMap,
    expected_token: &str,
    core: &AtlasCore,
) -> Result<bool, RpcError> {
    if is_direct_loopback(addr, headers) {
        return Ok(true);
    }
    // Consente l'accesso ai nodi accoppiati nella rete P2P Mesh tramite PIN dedicato.
    if let Some(pin) = headers.get("x-atlas-mesh-pin").and_then(|h| h.to_str().ok()) {
        if core.verify_mesh_pin(pin) {
            return Ok(false);
        }
    }
    if let Some(tok) = extract_token_from_headers(headers) {
        if verify_token_constant_time(expected_token, &tok) {
            return Ok(false);
        }
    }
    Err(RpcError::unauthorized(
        "Autorizzazione Mesh PIN o Web Token richiesta per AI Locale LAN.",
    ))
}

/// Rileva gli URL IPv4 LAN raggiungibili sulla rete locale senza dipendenze esterne.
///
/// Apre un socket UDP e invoca `connect` verso un indirizzo instradabile (`1.1.1.1:80`):
/// sui socket UDP questa operazione non invia pacchetti in rete, ma interroga la tabella
/// di routing del sistema operativo per scoprire l'IP locale dell'interfaccia predefinita.
fn detect_lan_urls(port: u16, lan_enabled: bool) -> Vec<String> {
    if !lan_enabled {
        return Vec::new();
    }
    let mut urls = Vec::new();
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("1.1.1.1:80").is_ok() {
            if let Ok(local_addr) = sock.local_addr() {
                let ip = local_addr.ip();
                if !ip.is_loopback() && !ip.is_unspecified() && ip.is_ipv4() {
                    urls.push(format!("http://{ip}:{port}"));
                }
            }
        }
    }
    urls
}

/// Cerca il primo valore non `null` tra una lista di alias di chiave (es. `camelCase` e `snake_case`).
fn find_arg<'a>(params: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let obj = params.as_object()?;
    for key in keys {
        if let Some(v) = obj.get(*key) {
            if !v.is_null() {
                return Some(v);
            }
        }
    }
    None
}

/// Estrae una stringa obbligatoria da `params`, restituendo `400 Bad Request` se assente.
fn arg_str(params: &Value, keys: &[&str]) -> Result<String, RpcError> {
    find_arg(params, keys)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| RpcError::bad_request(format!("Parametro mancante: {}", keys.join(" / "))))
}

/// Estrae una stringa opzionale da `params` accettando alias multipli.
fn arg_opt_str(params: &Value, keys: &[&str]) -> Option<String> {
    find_arg(params, keys)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

/// Estrae un booleano opzionale da `params`.
fn arg_bool(params: &Value, keys: &[&str]) -> Option<bool> {
    find_arg(params, keys).and_then(|v| v.as_bool())
}

/// Estrae un intero senza segno (`usize`) opzionale da `params`.
fn arg_usize(params: &Value, keys: &[&str]) -> Option<usize> {
    find_arg(params, keys).and_then(|v| v.as_u64()).map(|n| n as usize)
}

/// Estrae un intero `u64` opzionale da `params`.
fn arg_u64(params: &Value, keys: &[&str]) -> Option<u64> {
    find_arg(params, keys).and_then(|v| v.as_u64())
}

/// Estrae un intero `u32` opzionale da `params` verificando assenza di overflow.
fn arg_u32(params: &Value, keys: &[&str]) -> Option<u32> {
    find_arg(params, keys)
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok())
}

/// Estrae un intero con segno `i32` opzionale da `params` verificando assenza di overflow.
fn arg_i32(params: &Value, keys: &[&str]) -> Option<i32> {
    find_arg(params, keys)
        .and_then(|v| v.as_i64())
        .and_then(|n| i32::try_from(n).ok())
}

/// Estrae un byte (`u8`) opzionale da `params` (es. livello luminosità/volume 0..=100).
fn arg_u8(params: &Value, keys: &[&str]) -> Option<u8> {
    find_arg(params, keys)
        .and_then(|v| v.as_u64())
        .and_then(|n| u8::try_from(n).ok())
}

/// Estrae un numero in virgola mobile (`f64`) opzionale da `params` (es. coordinate GPS).
fn arg_f64(params: &Value, keys: &[&str]) -> Option<f64> {
    find_arg(params, keys).and_then(|v| v.as_f64())
}

/// Deserializza un parametro JSON complesso nel tipo `T`, segnalando errori con `400 Bad Request`.
fn arg_json<T: DeserializeOwned>(params: &Value, keys: &[&str]) -> Result<T, RpcError> {
    let v = find_arg(params, keys)
        .ok_or_else(|| RpcError::bad_request(format!("Parametro JSON mancante: {}", keys.join(" / "))))?;
    serde_json::from_value(v.clone())
        .map_err(|e| RpcError::bad_request(format!("Formato JSON non valido per {}: {e}", keys[0])))
}

// ============================================================================
// 4. Manager Ciclo di Vita & Persistenza Bridge
// ============================================================================

/// Gestisce avvio, configurazione, PIN LAN e graceful shutdown del server HTTP/SSE locale.
pub struct WebBridgeManager {
    /// Riferimento condiviso a `AtlasCore` per persistenza `kv_meta` ed esecuzione comandi.
    core: Arc<AtlasCore>,
    /// Configurazione corrente protetta da `Mutex`.
    config: Mutex<WebBridgeConfig>,
    /// Stato volatile del server `axum` e canale di arresto.
    runtime: Mutex<BridgeRuntime>,
}

impl WebBridgeManager {
    /// Inizializza `WebBridgeManager` caricando la configurazione da SQLite (`kv_meta`).
    ///
    /// Se non esiste ancora una configurazione valida, genera un nuovo token LAN,
    /// mantiene disattivata l'esposizione di rete (`lan_enabled: false`) per sicurezza
    /// e salva subito i valori normalizzati su database.
    pub fn new(core: Arc<AtlasCore>) -> Self {
        let mut cfg = core
            .get_meta_value(META_KEY_WEB_BRIDGE)
            .and_then(|raw| serde_json::from_str::<WebBridgeConfig>(&raw).ok())
            .unwrap_or_else(|| WebBridgeConfig {
                enabled: true,
                lan_enabled: false,
                port: default_bridge_port(),
                access_token: generate_access_token(),
            });

        // Ripristina parametri corrotti o vuoti prima di persisterli.
        if cfg.port < 1024 {
            cfg.port = default_bridge_port();
        }
        if cfg.access_token.trim().is_empty() {
            cfg.access_token = generate_access_token();
        }
        if let Ok(raw) = serde_json::to_string(&cfg) {
            let _ = core.set_meta_value(META_KEY_WEB_BRIDGE, &raw);
        }

        Self {
            core,
            config: Mutex::new(cfg),
            runtime: Mutex::new(BridgeRuntime {
                shutdown_tx: None,
                running: false,
                last_error: None,
            }),
        }
    }

    /// Restituisce una copia della configurazione recuperando anche eventuali `Mutex` poisoned.
    fn current_config(&self) -> WebBridgeConfig {
        match self.config.lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    /// Aggiorna la configurazione in memoria e la persiste in SQLite (`kv_meta`).
    fn save_config(&self, cfg: &WebBridgeConfig) {
        if let Ok(mut g) = self.config.lock() {
            *g = cfg.clone();
        }
        if let Ok(raw) = serde_json::to_string(cfg) {
            let _ = self.core.set_meta_value(META_KEY_WEB_BRIDGE, &raw);
        }
    }

    /// Restituisce lo stato attuale del Bridge HTTP/SSE (incluso URL LAN e token per la UI locale).
    pub fn status(&self) -> WebBridgeStatus {
        let cfg = self.current_config();
        let (running, last_error) = match self.runtime.lock() {
            Ok(g) => (g.running, g.last_error.clone()),
            Err(p) => {
                let g = p.into_inner();
                (g.running, g.last_error.clone())
            }
        };
        let bind_ip = if cfg.lan_enabled { "0.0.0.0" } else { "127.0.0.1" };
        WebBridgeStatus {
            supported: true,
            running,
            enabled: cfg.enabled,
            lan_enabled: cfg.lan_enabled,
            port: cfg.port,
            bind_addr: format!("{bind_ip}:{}", cfg.port),
            local_url: format!("http://127.0.0.1:{}", cfg.port),
            lan_urls: detect_lan_urls(cfg.port, cfg.lan_enabled && running),
            access_token: cfg.access_token,
            last_error,
        }
    }

    /// Avvia o riavvia il server `axum` in base alla configurazione attiva.
    ///
    /// ### Ciclo di vita
    /// 1. Invia il segnale sul canale `shutdown_tx` dell'eventuale server precedente
    ///    e attende 80 ms affinché il SO rilasci la porta TCP prima del nuovo `bind`.
    /// 2. Se il bridge è disabilitato (`enabled: false`), si ferma qui.
    /// 3. Esegue il `TcpListener::bind` su `127.0.0.1` o `0.0.0.0` (LAN opt-in).
    /// 4. Avvia in background il server `axum` con `ConnectInfo<SocketAddr>` e,
    ///    se in modalità LAN, il responder mDNS (`run_mesh_mdns_responder`), usando
    ///    `Arc::downgrade` per evitare cicli di riferimento in memoria.
    pub async fn start_or_restart(self: &Arc<Self>, app: AppHandle) -> WebBridgeStatus {
        let prev_shutdown = {
            let mut rt = match self.runtime.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            rt.running = false;
            rt.last_error = None;
            rt.shutdown_tx.take()
        };
        if let Some(tx) = prev_shutdown {
            let _ = tx.send(());
            // Breve pausa tecnica per lasciare al kernel il rilascio della porta TCP.
            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        }

        let cfg = self.current_config();
        if !cfg.enabled {
            return self.status();
        }

        let bind_ip: IpAddr = if cfg.lan_enabled {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        };
        let bind_addr = SocketAddr::new(bind_ip, cfg.port);

        let listener = match tokio::net::TcpListener::bind(bind_addr).await {
            Ok(l) => l,
            Err(err) => {
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.running = false;
                    rt.last_error = Some(format!("Porta {} non disponibile: {err}", cfg.port));
                }
                return self.status();
            }
        };

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        {
            if let Ok(mut rt) = self.runtime.lock() {
                rt.shutdown_tx = Some(shutdown_tx);
                rt.running = true;
                rt.last_error = None;
            }
        }

        let state = Arc::new(BridgeHttpState {
            core: self.core.clone(),
            app: Some(app),
            manager: self.clone(),
        });
        let router = build_router(state);
        // Riferimento debole per non trattenere il manager se l'app sta chiudendo.
        let manager_weak = Arc::downgrade(self);
        let lan_enabled_flag = cfg.lan_enabled;
        let bridge_port = cfg.port;
        let core_for_mdns = self.core.clone();

        tauri::async_runtime::spawn(async move {
            let (mdns_stop_tx, mdns_stop_rx) = oneshot::channel::<()>();
            if lan_enabled_flag {
                tauri::async_runtime::spawn(run_mesh_mdns_responder(
                    core_for_mdns,
                    bridge_port,
                    mdns_stop_rx,
                ));
            }
            // Espone l'IP del client a ogni handler tramite `ConnectInfo<SocketAddr>`.
            let svc = router.into_make_service_with_connect_info::<SocketAddr>();
            let res = axum::serve(listener, svc)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
            // Termina sempre il responder mDNS insieme al server HTTP.
            let _ = mdns_stop_tx.send(());
            if let Some(mgr) = manager_weak.upgrade() {
                if let Ok(mut rt) = mgr.runtime.lock() {
                    rt.running = false;
                    if let Err(err) = res {
                        rt.last_error = Some(format!("Bridge HTTP interrotto: {err}"));
                    }
                }
            }
        });

        self.status()
    }

    /// Aggiorna abilitazione, accesso LAN o porta del bridge e applica il riavvio.
    pub async fn configure(
        self: &Arc<Self>,
        app: AppHandle,
        enabled: bool,
        lan_enabled: bool,
        port: Option<u16>,
    ) -> WebBridgeStatus {
        let mut cfg = self.current_config();
        cfg.enabled = enabled;
        cfg.lan_enabled = lan_enabled;
        if let Some(p) = port {
            if p >= 1024 {
                cfg.port = p;
            }
        }
        self.save_config(&cfg);
        self.start_or_restart(app).await
    }

    /// Genera un nuovo PIN/Token di accesso LAN invalidando immediatamente il precedente.
    pub fn regenerate_token(&self) -> WebBridgeStatus {
        let mut cfg = self.current_config();
        cfg.access_token = generate_access_token();
        self.save_config(&cfg);
        self.status()
    }
}

// ============================================================================
// 5. Router Axum, SSE Chat, TTS & Asset Statici
// ============================================================================

/// Applica header di sicurezza HTTP standard su tutte le risposte del bridge locale/LAN.
///
/// Usa `entry(...).or_insert(...)` per non sovrascrivere eventuali header già
/// impostati da un handler specifico:
/// - `X-Content-Type-Options: nosniff` impedisce il MIME sniffing del browser;
/// - `X-Frame-Options: DENY` blocca l'inclusione in `<iframe>` (anti-clickjacking);
/// - `Referrer-Policy: no-referrer` evita la fuga di URL locali verso terzi.
async fn apply_security_headers(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.entry(header::X_CONTENT_TYPE_OPTIONS).or_insert(HeaderValue::from_static("nosniff"));
    headers.entry(header::X_FRAME_OPTIONS).or_insert(HeaderValue::from_static("DENY"));
    headers.entry(header::REFERRER_POLICY).or_insert(HeaderValue::from_static("no-referrer"));
    resp
}

/// Costruisce il router `axum` completo con endpoint API, asset statici e layer di sicurezza.
///
/// Applica globalmente `DefaultBodyLimit::max(MAX_BRIDGE_BODY_BYTES)` (16 MiB) per
/// consentire caricamenti di immagini/audio proteggendo la memoria da payload anomali,
/// e il middleware `apply_security_headers` su ogni risposta.
fn build_router(state: Arc<BridgeHttpState>) -> Router {
    Router::new()
        .route("/api/health", get(handle_health))
        .route("/api/auth/verify", post(handle_auth_verify))
        .route("/api/rpc/{method}", post(handle_rpc))
        .route("/api/chat/stream", post(handle_chat_stream))
        .route("/api/tts", post(handle_tts))
        .route("/api/mesh/exchange", post(handle_mesh_exchange))
        .route("/api/local-ai/status", get(handle_local_ai_status))
        .route("/api/local-ai/chat", post(handle_local_ai_chat))
        .route("/api/local-ai/chat/stream", post(handle_local_ai_chat_stream))
        .route("/api/local-ai/embeddings", post(handle_local_ai_embeddings))
        .route("/", get(handle_index_asset))
        .route("/{*path}", get(handle_static_asset))
        .layer(DefaultBodyLimit::max(MAX_BRIDGE_BODY_BYTES))
        .layer(middleware::from_fn(apply_security_headers))
        .with_state(state)
}

/// Handler `GET /api/health` per probe di raggiungibilità e stato autenticazione.
///
/// Restituisce versione crate, stato LAN e `auth_required = !is_loopback` così
/// che la Web UI sappia se mostrare la schermata di inserimento PIN/Token.
async fn handle_health(
    State(state): State<Arc<BridgeHttpState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Json<Value> {
    let status = state.manager.status();
    let is_loopback = is_direct_loopback(addr, &headers);
    Json(json!({
        "ok": status.running,
        "app": "ATLAS",
        "version": env!("CARGO_PKG_VERSION"),
        "lan_enabled": status.lan_enabled,
        "is_loopback": is_loopback,
        "auth_required": !is_loopback,
    }))
}

/// Handler `POST /api/mesh/exchange` per la sincronizzazione P2P cifrata tra nodi ATLAS.
///
/// Verifica che la modalità LAN sia attiva per richieste non loopback, controlla
/// la dimensione del pacchetto (`MAX_MESH_PACKET_BYTES`), importa i dati cifrati
/// validando il PIN Mesh e restituisce il pacchetto di risposta del nodo corrente.
async fn handle_mesh_exchange(
    State(state): State<Arc<BridgeHttpState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, RpcError> {
    let is_loopback = is_direct_loopback(addr, &headers);
    if !is_loopback && !state.manager.current_config().lan_enabled {
        return Err(RpcError::forbidden("Scambio Mesh LAN disabilitato su questo nodo."));
    }
    let incoming = body
        .get("packet")
        .and_then(|v| v.as_str())
        .ok_or_else(|| RpcError::bad_request("Pacchetto Mesh cifrato mancante."))?;
    // Difesa aggiuntiva rispetto al DefaultBodyLimit globale per payload Mesh eccessivi.
    if incoming.len() > MAX_MESH_PACKET_BYTES {
        return Err(RpcError::bad_request("Pacchetto Mesh troppo grande."));
    }
    let (imp_facts, imp_chats) = state
        .core
        .import_mesh_packet(incoming, None)
        .map_err(|e| RpcError::unauthorized(format!("Verifica PIN Mesh fallita: {e}")))?;
    let reply_packet = state
        .core
        .export_mesh_packet(None)
        .map_err(|e| RpcError::internal(e.to_string()))?;
    Ok(Json(json!({
        "ok": true,
        "imported_facts": imp_facts,
        "imported_chats": imp_chats,
        "packet": reply_packet,
    })))
}

/// Handler `POST /api/auth/verify` per convalidare il PIN/Token da un client LAN.
///
/// Accetta il token sia da header (`X-Atlas-Token` / `Authorization: Bearer`) sia
/// nel campo JSON `token`, confrontandolo in tempo costante.
async fn handle_auth_verify(
    State(state): State<Arc<BridgeHttpState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    payload: Option<Json<Value>>,
) -> Result<Json<Value>, RpcError> {
    if is_direct_loopback(addr, &headers) {
        return Ok(Json(json!({ "ok": true, "loopback": true })));
    }
    let body_token = payload
        .as_ref()
        .and_then(|Json(v)| v.get("token"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let provided = extract_token_from_headers(&headers)
        .or(body_token)
        .ok_or_else(|| RpcError::unauthorized("Inserisci il PIN/Token di accesso ATLAS."))?;

    let expected = state.manager.current_config().access_token;
    if !verify_token_constant_time(&expected, &provided) {
        return Err(RpcError::unauthorized("PIN o Token non valido."));
    }
    Ok(Json(json!({ "ok": true, "loopback": false })))
}

/// Handler `POST /api/chat/stream` che inoltra gli eventi di `AtlasCore::stream_chat` via SSE.
///
/// Usa un canale `mpsc::unbounded_channel` tra il task asincrono che genera la risposta
/// e lo stream `futures_util::stream::unfold` consumato da `axum::response::Sse`,
/// mantenendo attiva la connessione con `KeepAlive::default()`.
async fn handle_chat_stream(
    State(state): State<Arc<BridgeHttpState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(params): Json<Value>,
) -> Result<Response, RpcError> {
    let expected = state.manager.current_config().access_token;
    check_peer_auth(addr, &headers, &expected)?;

    let message = arg_str(&params, &["message"])?;
    let weather_context: Option<WeatherData> = match find_arg(&params, &["weatherContext", "weather_context"]) {
        Some(v) => serde_json::from_value(v.clone()).ok(),
        None => None,
    };

    let (tx, rx) = mpsc::unbounded_channel::<String>();
    let core = state.core.clone();
    // Esegue lo streaming su un task separato così l'handler restituisce subito gli header SSE.
    tauri::async_runtime::spawn(async move {
        core.stream_chat(&message, weather_context, |evt| {
            if let Ok(raw) = serde_json::to_string(&evt) {
                let _ = tx.send(raw);
            }
        })
        .await;
    });

    let evt_stream = stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|payload| {
            let item: Result<Event, Infallible> = Ok(Event::default().data(payload));
            (item, rx)
        })
    });

    Ok(Sse::new(evt_stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}

/// Handler `POST /api/tts` per sintetizzare testo in audio binario (`audio/wav` o `audio/mpeg`).
///
/// Rileva il formato dai magic byte `RIFF....WAVE` nei primi 12 byte del buffer
/// restituito da `AtlasCore::synthesize_tts` (tipicamente WAV per Piper/SAPI locale,
/// MP3 per motori cloud o Edge TTS).
async fn handle_tts(
    State(state): State<Arc<BridgeHttpState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(params): Json<Value>,
) -> Result<Response, RpcError> {
    let expected = state.manager.current_config().access_token;
    check_peer_auth(addr, &headers, &expected)?;

    let text = arg_str(&params, &["text"])?;
    let voice_id = arg_opt_str(&params, &["voiceId", "voice_id"]);
    let bytes = state
        .core
        .synthesize_tts(&text, voice_id.as_deref())
        .await
        .map_err(|e| RpcError::internal(e.to_string()))?;

    // Rilevamento del formato tramite intestazione RIFF/WAVE.
    let content_type = if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        "audio/wav"
    } else {
        "audio/mpeg"
    };
    let mut resp = Response::new(axum::body::Body::from(bytes));
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    Ok(resp)
}

/// Handler `GET /api/local-ai/status` per sondare la disponibilità di Ollama sul nodo Desktop.
///
/// Protetto da `check_local_ai_peer_auth` (loopback, `X-Atlas-Mesh-Pin` o Web Token).
async fn handle_local_ai_status(
    State(state): State<Arc<BridgeHttpState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<Value>, RpcError> {
    let expected = state.manager.current_config().access_token;
    check_local_ai_peer_auth(addr, &headers, &expected, &state.core)?;
    let probe = state.core.probe_local_ai(None).await;
    Ok(Json(serde_json::to_value(probe).map_err(|e| {
        RpcError::internal(e.to_string())
    })?))
}

/// Handler `POST /api/local-ai/chat` che fa da proxy non-streaming verso Ollama `/v1/chat/completions`.
///
/// Forza `stream: false` nel payload per garantire una risposta JSON unica e normalizza
/// il suffisso `/v1` sull'URL di destinazione configurato in `AtlasCore`.
async fn handle_local_ai_chat(
    State(state): State<Arc<BridgeHttpState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(mut body): Json<Value>,
) -> Result<Json<Value>, RpcError> {
    let expected = state.manager.current_config().access_token;
    check_local_ai_peer_auth(addr, &headers, &expected, &state.core)?;
    let base = state
        .core
        .local_ai_proxy_target()
        .ok_or_else(|| RpcError::bad_request("AI Locale non configurata su questo nodo Desktop."))?;
    let v1_base = if base.ends_with("/v1") {
        base
    } else {
        format!("{base}/v1")
    };
    if let Some(obj) = body.as_object_mut() {
        obj.insert("stream".to_string(), json!(false));
    }
    let upstream_url = format!("{v1_base}/chat/completions");
    let resp = state
        .core
        .shared_http_client()
        .post(&upstream_url)
        .json(&body)
        .send()
        .await
        .map_err(|e| RpcError::internal(format!("Errore proxy Ollama LAN: {e}")))?;
    let status = resp.status();
    let payload: Value = resp
        .json()
        .await
        .unwrap_or_else(|_| json!({ "error": "Risposta non JSON dal nodo Ollama" }));
    if !status.is_success() {
        return Err(RpcError::internal(format!(
            "Ollama Desktop HTTP {}: {}",
            status.as_u16(),
            payload
        )));
    }
    Ok(Json(payload))
}

/// Handler `POST /api/local-ai/chat/stream` per inoltrare token Ollama come `text/event-stream`.
///
/// Forza `stream: true` e collega direttamente il `bytes_stream()` di `reqwest` al
/// body della risposta HTTP evitando buffering intermedio in memoria.
async fn handle_local_ai_chat_stream(
    State(state): State<Arc<BridgeHttpState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(mut body): Json<Value>,
) -> Result<Response, RpcError> {
    let expected = state.manager.current_config().access_token;
    check_local_ai_peer_auth(addr, &headers, &expected, &state.core)?;
    let base = state
        .core
        .local_ai_proxy_target()
        .ok_or_else(|| RpcError::bad_request("AI Locale non configurata su questo nodo Desktop."))?;
    let v1_base = if base.ends_with("/v1") {
        base
    } else {
        format!("{base}/v1")
    };
    if let Some(obj) = body.as_object_mut() {
        obj.insert("stream".to_string(), json!(true));
    }
    let upstream_url = format!("{v1_base}/chat/completions");
    let resp = state
        .core
        .shared_http_client()
        .post(&upstream_url)
        .json(&body)
        .send()
        .await
        .map_err(|e| RpcError::internal(format!("Errore stream proxy Ollama LAN: {e}")))?;

    if !resp.status().is_success() {
        let st = resp.status().as_u16();
        let txt = resp.text().await.unwrap_or_default();
        return Err(RpcError::internal(format!("Ollama Desktop HTTP {st}: {txt}")));
    }

    let upstream_stream = resp
        .bytes_stream()
        .map(|item| item.map_err(|e| std::io::Error::other(e.to_string())));
    let mut out = Response::new(axum::body::Body::from_stream(upstream_stream));
    out.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    Ok(out)
}

/// Handler `POST /api/local-ai/embeddings` che inoltra richieste di embedding a Ollama `/api/embed`.
///
/// Rimuove l'eventuale suffisso `/v1` perché `/api/embed` è esposto sulla radice
/// nativa dell'API Ollama.
async fn handle_local_ai_embeddings(
    State(state): State<Arc<BridgeHttpState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, RpcError> {
    let expected = state.manager.current_config().access_token;
    check_local_ai_peer_auth(addr, &headers, &expected, &state.core)?;
    let base = state
        .core
        .local_ai_proxy_target()
        .ok_or_else(|| RpcError::bad_request("AI Locale non configurata su questo nodo Desktop."))?;
    let root = base.trim_end_matches("/v1");
    let upstream_url = format!("{root}/api/embed");
    let resp = state
        .core
        .shared_http_client()
        .post(&upstream_url)
        .json(&body)
        .send()
        .await
        .map_err(|e| RpcError::internal(format!("Errore embedding proxy LAN: {e}")))?;
    let status = resp.status();
    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        return Err(RpcError::internal(format!(
            "Ollama embed HTTP {}: {}",
            status.as_u16(),
            payload
        )));
    }
    Ok(Json(payload))
}

/// Handler `GET /` che serve il documento principale `index.html` dagli asset embedded Tauri.
async fn handle_index_asset(State(state): State<Arc<BridgeHttpState>>) -> Response {
    match state.app.as_ref() {
        Some(app) => serve_embedded_asset(app, "index.html"),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Handler `GET /{*path}` che serve JS, CSS, icone e manifest dagli asset embedded Tauri.
async fn handle_static_asset(
    State(state): State<Arc<BridgeHttpState>>,
    Path(path): Path<String>,
) -> Response {
    match state.app.as_ref() {
        Some(app) => serve_embedded_asset(app, &path),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Normalizza il Content-Type per icone, manifest e asset statici serviti dal bridge.
///
/// Necessario perché alcune build di `asset_resolver` restituiscono
/// `application/octet-stream` o `text/plain` per file SVG, manifest PWA o script.
fn resolve_asset_mime<'a>(path: &str, fallback: &'a str) -> &'a str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".ico") {
        "image/x-icon"
    } else if lower.ends_with("manifest.json") {
        "application/manifest+json; charset=utf-8"
    } else if lower.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if lower.ends_with(".js") || lower.ends_with(".mjs") {
        "application/javascript; charset=utf-8"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".html") {
        "text/html; charset=utf-8"
    } else {
        fallback
    }
}

/// Risolve un asset statico dal bundle Tauri con protezione anti path-traversal e fallback SPA.
///
/// Rifiuta con `403 Forbidden` qualunque percorso contenente `..`, `\` o byte nulli.
/// Per le rotte senza estensione (navigazione SPA client-side) ripiega su `index.html`.
fn serve_embedded_asset(app: &AppHandle, req_path: &str) -> Response {
    let clean = req_path.trim_start_matches('/').split('?').next().unwrap_or("");
    let target = if clean.is_empty() { "index.html" } else { clean };
    // Blocca tentativi di path traversal o caratteri di controllo nel percorso richiesto.
    if target.contains("..") || target.contains('\\') || target.contains('\0') {
        return StatusCode::FORBIDDEN.into_response();
    }

    let resolver = app.asset_resolver();
    let (resolved_path, asset) = match resolver.get(target.to_string()) {
        Some(a) => (target, a),
        // Fallback SPA verso index.html solo per percorsi privi di estensione file.
        None if !target.contains('.') => match resolver.get("index.html".to_string()) {
            Some(a) => ("index.html", a),
            None => {
                return (
                    StatusCode::NOT_FOUND,
                    "Asset Web UI non presente (in sviluppo aprire http://localhost:5173).",
                )
                    .into_response();
            }
        },
        None => {
            return (
                StatusCode::NOT_FOUND,
                "Asset Web UI non presente (in sviluppo aprire http://localhost:5173).",
            )
                .into_response();
        }
    };

    let mime_str = resolve_asset_mime(resolved_path, &asset.mime_type);
    let mut resp = Response::new(axum::body::Body::from(asset.bytes));
    if let Ok(mime) = HeaderValue::from_str(mime_str) {
        resp.headers_mut().insert(header::CONTENT_TYPE, mime);
    }
    resp
}

// ============================================================================
// 6. Dispatcher RPC Unificato su AtlasCore
// ============================================================================

/// Dispatcher unificato `POST /api/rpc/{method}` verso i metodi di `AtlasCore`.
///
/// Autentica ogni chiamata con `check_peer_auth`, accetta un body JSON opzionale
/// (sia `camelCase` sia `snake_case`) e applica restrizioni specifiche ai client
/// non loopback (`run_power_action`, `restart_app` e oscuramento `access_token`).
async fn handle_rpc(
    State(state): State<Arc<BridgeHttpState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(method): Path<String>,
    payload: Option<Json<Value>>,
) -> Result<Json<Value>, RpcError> {
    let expected = state.manager.current_config().access_token;
    let is_loopback = check_peer_auth(addr, &headers, &expected)?;
    let params = payload.map(|Json(v)| v).unwrap_or_else(|| json!({}));
    let core = &state.core;

    let result: Value = match method.as_str() {
        // --- Impostazioni, Modelli & Chat ---
        "get_settings" => {
            let force_refresh = arg_bool(&params, &["forceRefresh", "force_refresh"]).unwrap_or(false);
            serde_json::to_value(core.get_settings(force_refresh).await)
                .map_err(|e| RpcError::internal(e.to_string()))?
        }
        "save_settings" => {
            let patch = find_arg(&params, &["patch"]).cloned().unwrap_or_else(|| params.clone());
            serde_json::to_value(core.save_settings(patch).await)
                .map_err(|e| RpcError::internal(e.to_string()))?
        }
        "sync_models" => {
            let force_refresh = arg_bool(&params, &["forceRefresh", "force_refresh"]).unwrap_or(false);
            serde_json::to_value(core.sync_models(force_refresh).await)
                .map_err(|e| RpcError::internal(e.to_string()))?
        }
        "clear_chat" => {
            core.clear_chat();
            Value::Null
        }
        "truncate_chat" => {
            let keep = arg_usize(&params, &["keepCount", "keep_count"])
                .ok_or_else(|| RpcError::bad_request("Parametro mancante: keepCount"))?;
            core.truncate_chat(keep);
            Value::Null
        }
        "fork_chat" => {
            let keep = arg_usize(&params, &["keepCount", "keep_count"])
                .ok_or_else(|| RpcError::bad_request("Parametro mancante: keepCount"))?;
            core.fork_chat(keep);
            Value::Null
        }
        "get_saved_chats" => to_val(core.get_saved_chats())?,
        "save_current_chat" => to_val(core.save_current_chat())?,
        "new_chat" => to_val(core.new_chat())?,
        "open_saved_chat" => {
            let id = arg_str(&params, &["chatId", "chat_id"])?;
            to_val(core.open_saved_chat(&id))?
        }
        "delete_saved_chat" => {
            let id = arg_str(&params, &["chatId", "chat_id"])?;
            to_val(core.delete_saved_chat(&id))?
        }

        // --- Memoria, Ricerca FTS5 & Backup ---
        "get_memory" => to_val(core.get_memory())?,
        "add_memory" => {
            let testo = arg_str(&params, &["testo"])?;
            to_val(core.add_memory(&testo))?
        }
        "delete_memory" => {
            let id = arg_u64(&params, &["fattoId", "fatto_id"])
                .ok_or_else(|| RpcError::bad_request("Parametro mancante: fattoId"))?;
            core.delete_memory(id);
            Value::Null
        }
        "get_storage_status" => to_val(core.get_storage_status())?,
        "search_memory" => {
            let q = arg_str(&params, &["query"])?;
            let limit = arg_usize(&params, &["limit"]).unwrap_or(20);
            to_val(core.search_memory(&q, limit))?
        }
        "export_backup" => {
            let pass = arg_opt_str(&params, &["passphrase"]);
            let include_keys = arg_bool(&params, &["includeKeys", "include_keys"]).unwrap_or(false);
            to_val(
                core.export_backup(pass.as_deref(), include_keys)
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "import_backup" => {
            let content = arg_str(&params, &["content"])?;
            let pass = arg_opt_str(&params, &["passphrase"]);
            let mode = arg_opt_str(&params, &["mode"]).unwrap_or_else(|| "merge".to_string());
            to_val(
                core.import_backup(&content, pass.as_deref(), &mode)
                    .await
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }

        // --- Cloud Sync & Continuità ---
        "get_cloud_sync_status" => to_val(core.get_cloud_sync_status())?,
        "configure_google_oauth" => {
            let client_id = arg_str(&params, &["clientId", "client_id"])?;
            let secret = arg_opt_str(&params, &["clientSecret", "client_secret"]);
            to_val(
                core.configure_google_oauth(&client_id, secret.as_deref())
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "configure_cloud_oauth" => {
            let provider = arg_str(&params, &["provider"])?;
            let client_id = arg_str(&params, &["clientId", "client_id"])?;
            let secret = arg_opt_str(&params, &["clientSecret", "client_secret"]);
            to_val(
                core.configure_cloud_oauth(&provider, &client_id, secret.as_deref())
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "start_google_auth" => {
            let flow = arg_opt_str(&params, &["flow"]).unwrap_or_else(|| "pkce".to_string());
            to_val(
                core.start_google_auth(&flow)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "start_cloud_auth" => {
            let provider = arg_str(&params, &["provider"])?;
            let flow = arg_opt_str(&params, &["flow"]).unwrap_or_else(|| "pkce".to_string());
            to_val(
                core.start_cloud_auth(&provider, &flow)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "cancel_google_auth" | "cancel_cloud_auth" => to_val(core.cancel_google_auth())?,
        "disconnect_google" => to_val(
            core.disconnect_google()
                .map_err(|e| RpcError::internal(e.to_string()))?,
        )?,
        "disconnect_cloud" => {
            let provider = arg_str(&params, &["provider"])?;
            to_val(
                core.disconnect_cloud(&provider)
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "sync_google_drive" => {
            let action = arg_opt_str(&params, &["action"]).unwrap_or_else(|| "sync".to_string());
            let pass = arg_opt_str(&params, &["passphrase"]);
            let keys = arg_bool(&params, &["includeKeys", "include_keys"]).unwrap_or(false);
            to_val(
                core.sync_google_drive(&action, pass.as_deref(), keys)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "sync_cloud" => {
            let provider = arg_str(&params, &["provider"])?;
            let action = arg_opt_str(&params, &["action"]).unwrap_or_else(|| "sync".to_string());
            let pass = arg_opt_str(&params, &["passphrase"]);
            let keys = arg_bool(&params, &["includeKeys", "include_keys"]).unwrap_or(false);
            to_val(
                core.sync_cloud(&provider, &action, pass.as_deref(), keys)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "save_cloud_passphrase" => {
            let pass = arg_opt_str(&params, &["passphrase"]);
            let keys = arg_bool(&params, &["includeKeys", "include_keys"]).unwrap_or(false);
            to_val(
                core.save_cloud_passphrase(pass.as_deref(), keys)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "set_cloud_include_keys" => {
            let keys = arg_bool(&params, &["includeKeys", "include_keys"]).unwrap_or(false);
            to_val(
                core.set_cloud_include_keys(keys)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "get_continuity_state" => to_val(core.get_continuity_state())?,
        "configure_auto_sync" => {
            let enabled = arg_bool(&params, &["enabled"]).unwrap_or(false);
            let provider = arg_opt_str(&params, &["provider"]);
            let interval = arg_u32(&params, &["intervalMinutes", "interval_minutes"]);
            let pause_batt = arg_bool(&params, &["pauseOnLowBattery", "pause_on_low_battery"]);
            let allow_bg = arg_bool(&params, &["allowBackground", "allow_background"]);
            let daily_hour = arg_i32(&params, &["dailyBackupHour", "daily_backup_hour"]);
            to_val(
                core.configure_auto_sync(
                    enabled,
                    provider.as_deref(),
                    interval,
                    pause_batt,
                    allow_bg,
                    daily_hour,
                )
                .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "run_auto_sync" => {
            let reason = arg_opt_str(&params, &["reason"]).unwrap_or_else(|| "check".to_string());
            to_val(core.run_auto_sync(&reason).await)?
        }
        "accept_session_handoff" => to_val(
            core.accept_session_handoff()
                .map_err(|e| RpcError::internal(e.to_string()))?,
        )?,
        "dismiss_session_handoff" => to_val(core.dismiss_session_handoff())?,

        // --- Workspace & Documenti Cloud ---
        "get_workspace_overview" => to_val(core.get_workspace_overview().await)?,
        "execute_workspace_action" => {
            let action: PendingAction = arg_json(&params, &["action"])?;
            to_val(
                core.execute_workspace_action(&action)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "search_cloud_documents" => {
            let query = arg_opt_str(&params, &["query"]).unwrap_or_default();
            let provider = arg_opt_str(&params, &["provider"]);
            let limit = arg_usize(&params, &["limit"]).unwrap_or(20);
            let res: CloudDocumentSearchResult =
                core.search_cloud_documents(&query, provider.as_deref(), limit).await;
            to_val(res)?
        }
        "read_cloud_document" => {
            let provider = arg_str(&params, &["provider"])?;
            let file_id = arg_str(&params, &["fileId", "file_id"])?;
            let name = arg_opt_str(&params, &["name"]).unwrap_or_default();
            let mime = arg_opt_str(&params, &["mimeType", "mime_type"]).unwrap_or_default();
            let summarize = arg_bool(&params, &["summarize"]).unwrap_or(false);
            let res: CloudDocumentReadResult = core
                .read_cloud_document(&provider, &file_id, &name, &mime, summarize)
                .await
                .map_err(|e| RpcError::internal(e.to_string()))?;
            to_val(res)?
        }

        // --- Sistema, Dispositivo, Controlli & File Locali ---
        "get_stats" => to_val(core.get_stats())?,
        "get_device_profile" => {
            let force = arg_bool(&params, &["forceRefresh", "force_refresh"]).unwrap_or(false);
            to_val(core.get_device_profile(force))?
        }
        "sync_device_context" => {
            let ctx: DeviceContextOverride = arg_json(&params, &["context"])?;
            to_val(core.sync_device_context(ctx))?
        }
        "launch_app" => {
            let q = arg_str(&params, &["query"])?;
            to_val(core.launch_app(&q))?
        }
        "get_device_control_state" => to_val(core.get_device_control_state())?,
        "run_media_control" => {
            let action = arg_str(&params, &["action"])?;
            let value = arg_u8(&params, &["value"]);
            to_val(
                core.run_media_control(&action, value)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "set_screen_brightness" => {
            let level = arg_u8(&params, &["level"])
                .ok_or_else(|| RpcError::bad_request("Parametro mancante: level"))?;
            to_val(
                core.set_screen_brightness(level)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "run_power_action" => {
            // Azioni di spegnimento/riavvio/blocco consentite solo dalla sessione locale.
            if !is_loopback {
                return Err(RpcError::forbidden("Azioni energetiche disabilitate da client LAN."));
            }
            let action = arg_str(&params, &["action"])?;
            to_val(
                core.run_power_action(&action)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "capture_screenshot" => {
            let analyze = arg_bool(&params, &["analyze"]).unwrap_or(false);
            let prompt = arg_opt_str(&params, &["prompt"]);
            to_val(
                core.capture_screenshot(analyze, prompt.as_deref())
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "save_allowed_file_dirs" => {
            let dirs: Vec<String> = arg_json(&params, &["dirs"])?;
            to_val(
                core.save_allowed_file_dirs(&dirs)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "search_local_files" => {
            let query = arg_opt_str(&params, &["query"]).unwrap_or_default();
            let limit = arg_usize(&params, &["limit"]).unwrap_or(40);
            to_val(core.search_local_files(&query, limit))?
        }
        "read_local_file" => {
            let path = arg_str(&params, &["path"])?;
            let max_chars = arg_usize(&params, &["maxChars", "max_chars"]);
            to_val(
                core.read_local_file(&path, max_chars)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }

        // --- Meteo, Voci, Notifiche & Motore Proattivo ---
        "get_weather" => {
            let p = arg_opt_str(&params, &["params"]).unwrap_or_default();
            to_val(core.get_weather(&p).await)?
        }
        "suggest_cities" => {
            let q = arg_str(&params, &["query"])?;
            to_val(core.suggest_cities(&q).await)?
        }
        "get_voices" => to_val(core.get_voices())?,
        "select_voice" => {
            let id = arg_str(&params, &["voiceId", "voice_id"])?;
            to_val(core.select_voice(&id))?
        }
        "get_notifications" => to_val(core.get_notifications())?,
        "clear_notifications" => to_val(core.clear_notifications())?,
        "get_proactive_state" => to_val(core.get_proactive_state())?,
        "save_proactive_prefs" => {
            let prefs: ProactivePreferences = arg_json(&params, &["prefs"])?;
            to_val(core.save_proactive_prefs(prefs))?
        }
        "evaluate_proactive" => {
            let weather: Option<WeatherData> = match find_arg(&params, &["weatherContext", "weather_context"]) {
                Some(v) => serde_json::from_value(v.clone()).ok(),
                None => None,
            };
            let force = arg_bool(&params, &["forceBriefing", "force_briefing"]).unwrap_or(false);
            to_val(core.evaluate_proactive(weather, force).await)?
        }
        "dismiss_proactive_alert" => {
            let id = arg_str(&params, &["alertId", "alert_id"])?;
            to_val(core.dismiss_proactive_alert(&id))?
        }
        "reset_proactive_habits" => to_val(core.reset_proactive_habits())?,

        // --- Domotica / Smart Home ---
        "get_smarthome_state" => to_val(core.get_smarthome_state().await)?,
        "save_smarthome_config" => {
            let patch: SmartHomeConfigPatch = arg_json(&params, &["patch"])?;
            to_val(
                core.save_smarthome_config(&patch)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "pair_hue_bridge" => {
            let bridge_ip = arg_str(&params, &["bridgeIp", "bridge_ip"])?;
            to_val(
                core.pair_hue_bridge(&bridge_ip)
                    .await
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "exchange_ha_oauth_code" => {
            let ha_url = arg_str(&params, &["haUrl", "ha_url"])?;
            let client_id = arg_opt_str(&params, &["clientId", "client_id"]).unwrap_or_default();
            let code_or_url = arg_str(&params, &["codeOrUrl", "code_or_url", "code"])?;
            to_val(
                core.exchange_ha_oauth_code(&ha_url, &client_id, &code_or_url)
                    .await
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "save_matter_entry" => {
            let label = arg_opt_str(&params, &["label"]).unwrap_or_default();
            let room = arg_opt_str(&params, &["room"]).unwrap_or_default();
            let payload = arg_str(&params, &["payload"])?;
            let status_override = arg_opt_str(&params, &["statusOverride", "status_override"]);
            to_val(
                core.save_matter_entry(&label, &room, &payload, status_override.as_deref())
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "list_matter_entries" => to_val(core.list_matter_entries())?,
        "remove_matter_entry" => {
            let entry_id = arg_str(&params, &["entryId", "entry_id", "id"])?;
            to_val(
                core.remove_matter_entry(&entry_id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "openrouter_start_oauth" => {
            let cb = arg_opt_str(&params, &["callbackUrl", "callback_url"]);
            to_val(core.openrouter_start_oauth(cb.as_deref()))?
        }
        "openrouter_finish_oauth" => {
            let code = arg_str(&params, &["codeOrUrl", "code_or_url", "code"])?;
            to_val(
                core.openrouter_finish_oauth(&code)
                    .await
                    .map_err(RpcError::bad_request)?,
            )?
        }
        "openrouter_status" => to_val(core.openrouter_status())?,
        "openrouter_disconnect" => to_val(core.openrouter_disconnect())?,
        "get_push_config" => to_val(core.get_push_config())?,
        "save_push_config" => {
            let input: atlas_core::push_notify::PushNotifyConfigInput = arg_json(&params, &["input"])?;
            to_val(core.save_push_config(input).map_err(|e| RpcError::bad_request(e.to_string()))?)?
        }
        "test_push_notification" => to_val(
            core.test_push_notification()
                .await
                .map_err(|e| RpcError::bad_request(e.to_string()))?,
        )?,
        "get_webdav_config" => to_val(core.get_webdav_config())?,
        "save_webdav_config" => {
            let input: atlas_core::selfhost_integrations::WebDavConfigInput = arg_json(&params, &["input"])?;
            to_val(core.save_webdav_config(input).map_err(|e| RpcError::bad_request(e.to_string()))?)?
        }
        "upload_backup_webdav" => {
            let pass = arg_opt_str(&params, &["passphrase"]);
            let include_keys = arg_bool(&params, &["includeKeys", "include_keys"]).unwrap_or(false);
            to_val(
                core.upload_backup_webdav(pass.as_deref(), include_keys)
                    .await
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "restore_backup_webdav" => {
            let pass = arg_opt_str(&params, &["passphrase"]);
            let mode = arg_opt_str(&params, &["mode"]).unwrap_or_else(|| "merge".to_string());
            to_val(
                core.restore_backup_webdav(pass.as_deref(), &mode)
                    .await
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "get_searxng_url" => to_val(core.get_searxng_url())?,
        "get_extra_ai_keys_status" => to_val(core.get_extra_ai_keys_status())?,
        "save_extra_ai_key" => {
            let pid = arg_str(&params, &["providerId", "provider_id"])?;
            let key = arg_opt_str(&params, &["apiKey", "api_key"]).unwrap_or_default();
            to_val(core.save_extra_ai_key(&pid, &key).map_err(|e| RpcError::bad_request(e.to_string()))?)?
        }
        "get_energy_lan_endpoints" => to_val(core.get_energy_lan_endpoints())?,
        "save_energy_lan_endpoints" => {
            let input: atlas_core::energy_plus::EnergyLanEndpoints = arg_json(&params, &["input"])?;
            to_val(core.save_energy_lan_endpoints(input).map_err(|e| RpcError::bad_request(e.to_string()))?)?
        }
        "get_commute_coords" => to_val(core.get_commute_coords())?,
        "save_commute_coords" => {
            let coords: atlas_core::ecosystem_connectors::CommuteCoords = arg_json(&params, &["coords"])?;
            to_val(core.save_commute_coords(coords).map_err(|e| RpcError::bad_request(e.to_string()))?)?
        }
        "get_obsidian_vault_path" => to_val(core.get_obsidian_vault_path())?,
        "save_obsidian_vault_path" => {
            let path = arg_opt_str(&params, &["path"]).unwrap_or_default();
            core.save_obsidian_vault_path(&path)
                .map_err(|e| RpcError::bad_request(e.to_string()))?;
            to_val(true)?
        }
        "get_tailscale_status" => to_val(core.get_tailscale_status())?,
        "save_searxng_url" => {
            let url = arg_opt_str(&params, &["url"]).unwrap_or_default();
            to_val(core.save_searxng_url(&url).map_err(|e| RpcError::bad_request(e.to_string()))?)?
        }
        "inspect_obsidian_vault" => {
            let path = arg_str(&params, &["path"])?;
            to_val(core.inspect_obsidian_vault(&path))?
        }
        "upsert_smarthome_device" => {
            let device: SmartHomeDevice = arg_json(&params, &["device"])?;
            to_val(
                core.upsert_smarthome_device(device)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "remove_smarthome_device" => {
            let id = arg_str(&params, &["deviceId", "device_id"])?;
            to_val(
                core.remove_smarthome_device(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "upsert_smarthome_scene" => {
            let scene: SmartHomeScene = arg_json(&params, &["scene"])?;
            to_val(
                core.upsert_smarthome_scene(scene)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "remove_smarthome_scene" => {
            let id = arg_str(&params, &["sceneId", "scene_id"])?;
            to_val(
                core.remove_smarthome_scene(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "run_smarthome_command" => {
            let id = arg_str(&params, &["deviceId", "device_id"])?;
            let command = arg_str(&params, &["command"])?;
            let value = find_arg(&params, &["value"]).cloned();
            let confirmed = arg_bool(&params, &["confirmed"]).unwrap_or(false);
            to_val(
                core.run_smarthome_command(&id, &command, value, confirmed)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "run_smarthome_scene" => {
            let id = arg_str(&params, &["sceneId", "scene_id"])?;
            let confirmed = arg_bool(&params, &["confirmed"]).unwrap_or(false);
            to_val(
                core.run_smarthome_scene(&id, confirmed)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }

        // --- Produttività, Visione, Clipboard & Snippet ---
        "analyze_image" => {
            let image_b64 = arg_str(&params, &["imageB64", "image_b64"])?;
            let mime = arg_str(&params, &["mimeType", "mime_type"])?;
            let mode = arg_opt_str(&params, &["mode"]).unwrap_or_else(|| "general".to_string());
            let prompt = arg_opt_str(&params, &["prompt"]);
            let save = arg_bool(&params, &["saveAsNote", "save_as_note"]).unwrap_or(false);
            to_val(
                core.analyze_image(&image_b64, &mime, &mode, prompt.as_deref(), save)
                    .await,
            )?
        }
        "analyze_screen_context" => {
            let mode = arg_opt_str(&params, &["mode"]).unwrap_or_else(|| "error_debug".to_string());
            let prompt = arg_opt_str(&params, &["prompt"]);
            let save = arg_bool(&params, &["saveAsNote", "save_as_note"]).unwrap_or(false);
            to_val(core.analyze_screen_context(&mode, prompt.as_deref(), save).await)?
        }
        "read_clipboard" => to_val(core.read_clipboard())?,
        "process_clipboard" => {
            let text = arg_str(&params, &["text"])?;
            let action = arg_str(&params, &["action"])?;
            let prompt = arg_opt_str(&params, &["customPrompt", "custom_prompt"]);
            let save = arg_bool(&params, &["saveAsNote", "save_as_note"]).unwrap_or(false);
            to_val(
                core.process_clipboard(&text, &action, prompt.as_deref(), save)
                    .await,
            )?
        }
        "list_snippets" => to_val(core.list_snippets())?,
        "upsert_snippet" => {
            let id = arg_opt_str(&params, &["id"]);
            let title = arg_str(&params, &["title"])?;
            let category = arg_str(&params, &["category"])?;
            let trigger = arg_str(&params, &["trigger"])?;
            let body = arg_str(&params, &["body"])?;
            to_val(
                core.upsert_snippet(id.as_deref(), &title, &category, &trigger, &body)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "delete_snippet" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.delete_snippet(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "generate_snippet" => {
            let template_id = arg_str(&params, &["templateId", "template_id"])?;
            let notes = arg_str(&params, &["notes"])?;
            let subject = arg_opt_str(&params, &["subject"]);
            let use_ai = arg_bool(&params, &["useAi", "use_ai"]).unwrap_or(false);
            to_val(
                core.generate_snippet(&template_id, &notes, subject.as_deref(), use_ai)
                    .await,
            )?
        }

        // --- Routine, Focus & Filtro Notifiche ---
        "get_routines_focus_overview" => to_val(core.get_routines_focus_overview())?,
        "upsert_routine" => {
            let rule = arg_json(&params, &["rule"])?;
            to_val(
                core.upsert_routine(rule)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "delete_routine" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.delete_routine(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "run_routine" => {
            let id = arg_str(&params, &["id"])?;
            to_val(core.run_routine(&id).await)?
        }
        "evaluate_context_routines" => {
            let lat = arg_f64(&params, &["lat"]);
            let lon = arg_f64(&params, &["lon"]);
            let event_kind = arg_opt_str(&params, &["eventKind", "event_kind"]);
            to_val(
                core.evaluate_context_routines(lat, lon, event_kind.as_deref())
                    .await,
            )?
        }
        "start_focus_session" => {
            let mode = arg_str(&params, &["mode"])?;
            let label = arg_str(&params, &["label"])?;
            let duration = arg_u32(&params, &["durationMinutes", "duration_minutes"])
                .ok_or_else(|| RpcError::bad_request("Parametro mancante: durationMinutes"))?;
            let silence = arg_bool(&params, &["silenceNotifications", "silence_notifications"]).unwrap_or(true);
            to_val(
                core.start_focus_session(&mode, &label, duration, silence)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "stop_focus_session" => {
            let completed = arg_bool(&params, &["completed"]).unwrap_or(false);
            to_val(
                core.stop_focus_session(completed)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "save_notification_filter" => {
            let config = arg_json(&params, &["config"])?;
            to_val(
                core.save_notification_filter(config)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }

        // --- Memoria Semantica, Riunioni & Messaggistica ---
        "query_semantic_memory" => {
            let query = arg_str(&params, &["query"])?;
            let include_ws = arg_bool(&params, &["includeWorkspace", "include_workspace"]).unwrap_or(false);
            let use_ai = arg_bool(&params, &["useAi", "use_ai"]).unwrap_or(true);
            to_val(core.query_semantic_memory(&query, include_ws, use_ai).await)?
        }
        "list_meetings" => to_val(core.list_meetings())?,
        "analyze_meeting_transcript" => {
            let title = arg_str(&params, &["title"])?;
            let transcript = arg_str(&params, &["transcript"])?;
            let duration_sec = arg_u64(&params, &["durationSec", "duration_sec"]).unwrap_or(0);
            let use_ai = arg_bool(&params, &["useAi", "use_ai"]).unwrap_or(true);
            to_val(
                core.analyze_meeting_transcript(&title, &transcript, duration_sec, use_ai)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "delete_meeting" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.delete_meeting(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "export_meeting_action" => {
            let meeting_id = arg_str(&params, &["meetingId", "meeting_id"])?;
            let action_id = arg_str(&params, &["actionId", "action_id"])?;
            let target = arg_str(&params, &["target"])?;
            to_val(core.export_meeting_action(&meeting_id, &action_id, &target).await)?
        }
        "get_messaging_state" => to_val(core.get_messaging_state())?,
        "save_messaging_config" => {
            let patch = arg_json(&params, &["patch"])?;
            to_val(
                core.save_messaging_config(patch)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "upsert_messaging_contact" => {
            let contact = arg_json(&params, &["contact"])?;
            to_val(
                core.upsert_messaging_contact(contact)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "delete_messaging_contact" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.delete_messaging_contact(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "sync_telegram_inbox" => to_val(
            core.sync_telegram_inbox()
                .await
                .map_err(|e| RpcError::internal(e.to_string()))?,
        )?,
        "send_quick_message" => {
            let channel = arg_str(&params, &["channel"])?;
            let recipient = arg_str(&params, &["recipient"])?;
            let text = arg_str(&params, &["text"])?;
            let confirmed = arg_bool(&params, &["confirmed"]).unwrap_or(false);
            to_val(
                core.send_quick_message(&channel, &recipient, &text, confirmed)
                    .await,
            )?
        }

        // --- Centro Ops, Rete/VPN, Dev & Automazione Browser ---
        "scan_pc_maintenance" => {
            let min_mb = arg_u64(&params, &["minSizeMb", "min_size_mb"]);
            to_val(core.scan_pc_maintenance(min_mb))?
        }
        "delete_maintenance_file" => {
            let path = arg_str(&params, &["path"])?;
            let confirmed = arg_bool(&params, &["confirmed"]).unwrap_or(false);
            to_val(core.delete_maintenance_file(&path, confirmed))?
        }
        "get_network_security_snapshot" => to_val(core.get_network_security_snapshot())?,
        "save_network_monitor_config" => {
            let config = arg_json(&params, &["config"])?;
            to_val(
                core.save_network_monitor_config(config)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "get_automation_overview" => to_val(core.get_automation_overview())?,
        "upsert_dev_target" => {
            let target = arg_json(&params, &["target"])?;
            to_val(
                core.upsert_dev_target(target)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "delete_dev_target" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.delete_dev_target(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "check_dev_target" => {
            let id = arg_str(&params, &["id"])?;
            let run_script = arg_bool(&params, &["runScript", "run_script"]).unwrap_or(false);
            to_val(core.check_dev_target(&id, run_script))?
        }
        "upsert_web_watch" => {
            let watch = arg_json(&params, &["watch"])?;
            to_val(
                core.upsert_web_watch(watch)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "delete_web_watch" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.delete_web_watch(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "check_web_watch" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.check_web_watch(&id)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "upsert_form_profile" => {
            let profile = arg_json(&params, &["profile"])?;
            to_val(
                core.upsert_form_profile(profile)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "delete_form_profile" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.delete_form_profile(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }

        // --- AI Locale & RAG Documenti (Fase 15 + Roadmap Ollama v5.1) ---
        "probe_local_ai" => {
            let url = arg_opt_str(&params, &["url"]);
            to_val(core.probe_local_ai(url.as_deref()).await)?
        }
        "get_local_ai_guide" => to_val(core.get_local_ai_guide().await)?,
        "install_local_ollama" => to_val(core.install_local_ollama())?,
        "start_local_ollama" => to_val(core.start_local_ollama().await)?,
        "pull_local_ollama_model" => {
            let model = arg_str(&params, &["model"])?;
            to_val(core.pull_local_ollama_model(&model).await)?
        }
        "get_on_device_slm_status" => to_val(core.get_on_device_slm_status())?,
        "get_local_voice_status" => to_val(core.get_local_voice_status().await)?,
        "save_local_voice_config" => {
            let config = arg_json(&params, &["config"])?;
            to_val(
                core.save_local_voice_config(config)
                    .await
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "download_local_voice_model" => {
            let model_id = arg_str(&params, &["modelId", "model_id"])?;
            to_val(
                core.download_local_voice_model(&model_id)
                    .await
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "install_local_voice_engine" => {
            let engine = arg_str(&params, &["engine"])?;
            to_val(
                core.install_local_voice_engine(&engine)
                    .await
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "transcribe_local_audio" => {
            let audio_base64 = arg_str(&params, &["audioBase64", "audio_base64"])?;
            let filename = arg_opt_str(&params, &["filename"]);
            let language = arg_opt_str(&params, &["language"]);
            to_val(
                core.transcribe_local_audio(
                    &audio_base64,
                    filename.as_deref(),
                    language.as_deref(),
                )
                .await,
            )?
        }
        "download_on_device_slm_model" => {
            let model_id = arg_str(&params, &["modelId", "model_id"])?;
            to_val(core.download_on_device_slm_model(&model_id).await)?
        }
        "delete_on_device_slm_model" => {
            let model_id = arg_str(&params, &["modelId", "model_id"])?;
            to_val(core.delete_on_device_slm_model(&model_id))?
        }
        "get_rag_status" => to_val(
            core.get_rag_status()
                .map_err(|e| RpcError::internal(e.to_string()))?,
        )?,
        "index_rag_documents" => {
            let force = arg_bool(&params, &["force"]).unwrap_or(false);
            to_val(
                core.index_rag_documents(force)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "search_rag_documents" => {
            let query = arg_str(&params, &["query"])?;
            let limit = arg_usize(&params, &["limit"]);
            to_val(
                core.search_rag_documents(&query, limit)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "clear_rag_index" => to_val(
            core.clear_rag_index()
                .map_err(|e| RpcError::internal(e.to_string()))?,
        )?,

        // --- Client MCP Esterni (Fase 16) ---
        "list_mcp_servers" => to_val(core.list_mcp_servers())?,
        "upsert_mcp_server" => {
            let input = arg_json(&params, &["input"])?;
            to_val(
                core.upsert_mcp_server(input)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "delete_mcp_server" => {
            let server_id = arg_str(&params, &["serverId", "server_id"])?;
            to_val(
                core.delete_mcp_server(&server_id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "sync_mcp_server_tools" => {
            let server_id = arg_str(&params, &["serverId", "server_id"])?;
            to_val(
                core.sync_mcp_server_tools(&server_id)
                    .await
                    .map_err(|e| RpcError::internal(e.to_string()))?,
            )?
        }
        "call_mcp_tool" => {
            let server_id = arg_str(&params, &["serverId", "server_id"])?;
            let tool_name = arg_str(&params, &["toolName", "tool_name"])?;
            let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let confirmed = arg_bool(&params, &["confirmed"]).unwrap_or(false);
            to_val(
                core.call_mcp_tool(&server_id, &tool_name, arguments, confirmed)
                    .await,
            )?
        }

        // --- Standard Aperti & Domotica Real-Time (Fase 18) ---
        "list_open_accounts" => to_val(core.list_open_accounts())?,
        "upsert_open_account" => {
            let input = arg_json(&params, &["input"])?;
            to_val(
                core.upsert_open_account(input)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "delete_open_account" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.delete_open_account(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "sync_open_standards" => to_val(core.sync_open_standards().await)?,
        "send_open_smtp_email" => {
            let account_id = arg_str(&params, &["accountId", "account_id"])?;
            let to = arg_str(&params, &["to"])?;
            let subject = arg_str(&params, &["subject"])?;
            let body = arg_opt_str(&params, &["body"]).unwrap_or_default();
            let confirmed = arg_bool(&params, &["confirmed"]).unwrap_or(false);
            to_val(
                core.send_open_smtp_email(&account_id, &to, &subject, &body, confirmed)
                    .await,
            )?
        }
        "get_mqtt_config" => to_val(core.get_mqtt_config())?,
        "save_mqtt_config" => {
            let input = arg_json(&params, &["input"])?;
            to_val(
                core.save_mqtt_config(input)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "publish_mqtt_message" => {
            let topic = arg_opt_str(&params, &["topic"]).unwrap_or_default();
            let payload = arg_opt_str(&params, &["payload"]).unwrap_or_default();
            to_val(core.publish_mqtt_message(&topic, &payload).await)?
        }
        "discover_lan_devices" => to_val(core.discover_lan_devices().await)?,
        "list_smarthome_connectors" => to_val(core.list_smarthome_connectors())?,
        "configure_smarthome_connector" => {
            let input: atlas_core::types::SmartHomeConnectorConfigInput =
                arg_json(&params, &["input"])?;
            to_val(
                core.configure_smarthome_connector(input)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "sync_smarthome_connector" => {
            let id = arg_str(&params, &["connector_id", "connectorId"])?;
            to_val(
                core.sync_smarthome_connector(&id)
                    .await
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "disconnect_smarthome_connector" => {
            let id = arg_str(&params, &["connector_id", "connectorId"])?;
            to_val(
                core.disconnect_smarthome_connector(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "sync_home_assistant_realtime" => to_val(core.sync_home_assistant_realtime().await)?,

        // --- ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19) ---
        "get_mesh_info" => {
            let st = state.manager.status();
            let url = st.lan_urls.first().cloned().unwrap_or(st.local_url);
            to_val(core.get_mesh_info(&url))?
        }
        "regenerate_mesh_pin" => to_val(core.regenerate_mesh_pin())?,
        "discover_mesh_lan_candidates" => to_val(core.discover_mesh_lan_candidates().await)?,
        "upsert_mesh_peer" => {
            let input = arg_json(&params, &["input"])?;
            to_val(
                core.upsert_mesh_peer(input)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "delete_mesh_peer" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.delete_mesh_peer(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "sync_mesh_peer" => {
            let peer_id = arg_str(&params, &["peerId", "peer_id"])?;
            to_val(core.sync_mesh_peer(&peer_id).await)?
        }
        "list_user_plugins" => to_val(core.list_user_plugins())?,
        "save_user_plugin" => {
            let manifest = arg_json(&params, &["manifest"])?;
            to_val(
                core.save_user_plugin(manifest)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }
        "delete_user_plugin" => {
            let id = arg_str(&params, &["id"])?;
            to_val(
                core.delete_user_plugin(&id)
                    .map_err(|e| RpcError::bad_request(e.to_string()))?,
            )?
        }

        // --- Manutenzione Server & Stato Bridge ---
        "restart_app" => {
            // Impedisce ai client LAN di invalidare le cache interne del server desktop.
            if !is_loopback {
                return Err(RpcError::forbidden("Riavvio cache riservato alla sessione locale."));
            }
            core.reset_caches().await;
            Value::Null
        }
        "get_web_bridge_status" => {
            let mut st = state.manager.status();
            // Non espone mai il PIN/Token condiviso verso chiamate non loopback.
            if !is_loopback {
                st.access_token = String::new();
            }
            to_val(st)?
        }

        _ => {
            return Err(RpcError::bad_request(format!("Metodo RPC sconosciuto: {method}")));
        }
    };

    Ok(Json(result))
}

/// Helper generico che serializza il valore di ritorno di `AtlasCore` in `serde_json::Value`.
fn to_val<T: Serialize>(value: T) -> Result<Value, RpcError> {
    serde_json::to_value(value).map_err(|e| RpcError::internal(e.to_string()))
}

/// Responder mDNS best-effort su `224.0.0.251:5353` per annunciare ATLAS Mesh + Ollama LAN in Wi-Fi.
///
/// ### Funzionamento
/// - Effettua il bind sulla porta UDP `5353` e si unisce al gruppo multicast mDNS IPv4
///   `224.0.0.251`. Se un altro demone occupa la porta (es. Avahi/Bonjour) esce
///   silenziosamente senza bloccare il bridge HTTP.
/// - Ascolta le query DNS-SD estraendo i token ASCII (`extract_mdns_ascii_tokens`) e
///   risponde sia in unicast al mittente sia in multicast al gruppo quando la query
///   richiede `_atlas-mesh`, `_http` o `_ollama` (quest'ultimo solo se AI Locale attiva).
/// - Si arresta immediatamente quando `stop_rx` viene notificato alla chiusura del bridge.
async fn run_mesh_mdns_responder(
    core: Arc<AtlasCore>,
    bridge_port: u16,
    mut stop_rx: oneshot::Receiver<()>,
) {
    let Ok(sock) = tokio::net::UdpSocket::bind("0.0.0.0:5353").await else {
        return;
    };
    let _ = sock.join_multicast_v4(Ipv4Addr::new(224, 0, 0, 251), Ipv4Addr::UNSPECIFIED);

    let mut buf = [0u8; 1500];
    loop {
        tokio::select! {
            _ = &mut stop_rx => break,
            recv_res = sock.recv_from(&mut buf) => {
                let Ok((n, src)) = recv_res else { break; };
                let tokens = extract_mdns_ascii_tokens(&buf[..n]);
                let joined = tokens.join(" ").to_ascii_lowercase();
                let wants_mesh = joined.contains("_atlas-mesh") || joined.contains("_http");
                let wants_ollama = joined.contains("_ollama");
                if !wants_mesh && !wants_ollama {
                    continue;
                }
                if wants_mesh {
                    let pkt = build_mdns_service_announcement(
                        "_atlas-mesh._tcp.local",
                        "atlas-peer._atlas-mesh._tcp.local",
                        bridge_port,
                        &["kind=atlas_mesh", "proto=atlas-v1"],
                    );
                    // Risposta doppia (unicast + multicast) per compatibilità con resolver mobili e desktop.
                    let _ = sock.send_to(&pkt, src).await;
                    let _ = sock.send_to(&pkt, "224.0.0.251:5353").await;
                }
                if wants_ollama && core.is_local_ai_enabled() {
                    let pkt = build_mdns_service_announcement(
                        "_ollama._tcp.local",
                        "atlas-ollama._ollama._tcp.local",
                        11434,
                        &["kind=ollama_lan"],
                    );
                    let _ = sock.send_to(&pkt, src).await;
                }
            }
        }
    }
}

// ============================================================================
// 7. Unit Test (Auth, Token & Parsing RPC)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifica lunghezza, separatore e confronto case-insensitive constant-time del token.
    #[test]
    fn test_token_format_e_constant_time() {
        let tok = generate_access_token();
        assert_eq!(tok.len(), 9);
        assert_eq!(tok.as_bytes()[4], b'-');
        assert!(verify_token_constant_time(&tok, &tok.to_lowercase()));
        assert!(verify_token_constant_time(&tok, &format!("  {tok}  ")));
        assert!(!verify_token_constant_time(&tok, "WRONG-PIN"));
        assert!(!verify_token_constant_time("", ""));
    }

    /// Verifica che gli helper di estrazione JSON accettino sia `camelCase` sia `snake_case`.
    #[test]
    fn test_arg_helpers_camel_e_snake() {
        let payload = json!({
            "forceRefresh": true,
            "keep_count": 7,
            "chatId": "abc-123",
            "durationMinutes": 25
        });
        assert_eq!(arg_bool(&payload, &["forceRefresh", "force_refresh"]), Some(true));
        assert_eq!(arg_usize(&payload, &["keepCount", "keep_count"]), Some(7));
        assert_eq!(arg_str(&payload, &["chatId", "chat_id"]).unwrap(), "abc-123");
        assert_eq!(arg_u32(&payload, &["durationMinutes", "duration_minutes"]), Some(25));
    }

    /// Verifica l'esenzione loopback e la validazione `X-Atlas-Token` / `Bearer` per la LAN.
    #[test]
    fn test_auth_loopback_e_lan() {
        let loop_addr: SocketAddr = "127.0.0.1:55555".parse().unwrap();
        let lan_addr: SocketAddr = "192.168.1.42:55555".parse().unwrap();
        let empty = HeaderMap::new();

        assert!(check_peer_auth(loop_addr, &empty, "ATLS-1234").unwrap());

        let err_missing = check_peer_auth(lan_addr, &empty, "ATLS-1234").unwrap_err();
        assert_eq!(err_missing.status, StatusCode::UNAUTHORIZED);

        let mut bad_headers = HeaderMap::new();
        bad_headers.insert("x-atlas-token", HeaderValue::from_static("NOPE-0000"));
        assert_eq!(
            check_peer_auth(lan_addr, &bad_headers, "ATLS-1234").unwrap_err().status,
            StatusCode::UNAUTHORIZED
        );

        let mut ok_headers = HeaderMap::new();
        ok_headers.insert("x-atlas-token", HeaderValue::from_static("atls-1234"));
        assert!(!check_peer_auth(lan_addr, &ok_headers, "ATLS-1234").unwrap());

        let mut bearer_headers = HeaderMap::new();
        bearer_headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer ATLS-1234"));
        assert!(!check_peer_auth(lan_addr, &bearer_headers, "ATLS-1234").unwrap());
    }

    /// Verifica la normalizzazione MIME di SVG, PNG, ICO, manifest PWA, JS e fallback font.
    #[test]
    fn test_resolve_asset_mime_icone() {
        assert_eq!(resolve_asset_mime("static/icon.svg", "application/octet-stream"), "image/svg+xml");
        assert_eq!(resolve_asset_mime("static/icon-192.png", "application/octet-stream"), "image/png");
        assert_eq!(resolve_asset_mime("favicon.ico", "application/octet-stream"), "image/x-icon");
        assert_eq!(resolve_asset_mime("manifest.json", "application/octet-stream"), "application/manifest+json; charset=utf-8");
        assert_eq!(resolve_asset_mime("sw.js", "text/plain"), "application/javascript; charset=utf-8");
        assert_eq!(resolve_asset_mime("assets/font.woff2", "font/woff2"), "font/woff2");
    }

    /// Invia una richiesta HTTP/1.1 grezza su socket TCP loopback e restituisce `(status, body)`.
    async fn send_raw_http_request(addr: SocketAddr, req_raw: &str) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr)
            .await
            .expect("connessione TCP web_bridge");
        stream
            .write_all(req_raw.as_bytes())
            .await
            .expect("scrittura HTTP request");
        stream.flush().await.ok();

        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.expect("lettura HTTP response");
        let full = String::from_utf8_lossy(&buf).into_owned();
        let (head, body) = full.split_once("\r\n\r\n").unwrap_or((full.as_str(), ""));
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse::<u16>().ok())
            .unwrap_or(0);
        (status, body.to_string())
    }

    /// Test di integrazione end-to-end del router `axum` su porta effimera `127.0.0.1:0`.
    ///
    /// Copre `GET /api/health`, `POST /api/rpc/get_stats` e l'autenticazione tramite
    /// `X-Atlas-Mesh-Pin` su `GET /api/local-ai/status` con header proxy `X-Forwarded-For`.
    #[tokio::test]
    async fn test_integrazione_http_reale_web_bridge() {
        let dir = std::env::temp_dir().join(format!("atlas_web_bridge_http_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let core = Arc::new(AtlasCore::new(&dir));
        let manager = Arc::new(WebBridgeManager::new(core.clone()));
        let state = Arc::new(BridgeHttpState {
            core: core.clone(),
            app: None,
            manager,
        });
        let router = build_router(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind porta HTTP libera");
        let addr = listener.local_addr().expect("local_addr");
        let (tx, rx) = oneshot::channel::<()>();

        let srv = tokio::spawn(async move {
            let svc = router.into_make_service_with_connect_info::<SocketAddr>();
            let _ = axum::serve(listener, svc)
                .with_graceful_shutdown(async move {
                    let _ = rx.await;
                })
                .await;
        });

        // 1. Verifica GET /api/health
        let req_health = format!(
            "GET /api/health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
        );
        let (st_health, body_health) = send_raw_http_request(addr, &req_health).await;
        assert_eq!(st_health, 200);
        let v_health: Value = serde_json::from_str(&body_health).expect("JSON health");
        assert_eq!(v_health["app"], "ATLAS");
        assert_eq!(v_health["is_loopback"], true);

        // 2. Verifica POST /api/rpc/get_stats e discover_mesh_lan_candidates
        let rpc_body = "{}";
        let req_rpc = format!(
            "POST /api/rpc/get_stats HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            rpc_body.len(),
            rpc_body
        );
        let (st_rpc, body_rpc) = send_raw_http_request(addr, &req_rpc).await;
        assert_eq!(st_rpc, 200);
        let v_rpc: Value = serde_json::from_str(&body_rpc).expect("JSON stats RPC");
        assert!(v_rpc["cpu"].as_f64().is_some());

        // 3. Verifica auth PIN ATLAS Mesh su GET /api/local-ai/status (401 con proxy non-loopback senza PIN, 200 con PIN valido)
        let req_unauth = format!(
            "GET /api/local-ai/status HTTP/1.1\r\nHost: {addr}\r\nX-Forwarded-For: 192.168.1.99\r\nConnection: close\r\n\r\n"
        );
        let (st_unauth, _) = send_raw_http_request(addr, &req_unauth).await;
        assert_eq!(st_unauth, 401);

        let mesh_pin = core.get_mesh_info("http://127.0.0.1").pairing_pin;
        let req_mesh = format!(
            "GET /api/local-ai/status HTTP/1.1\r\nHost: {addr}\r\nX-Forwarded-For: 192.168.1.99\r\nX-Atlas-Mesh-Pin: {mesh_pin}\r\nConnection: close\r\n\r\n"
        );
        let (st_mesh, body_mesh) = send_raw_http_request(addr, &req_mesh).await;
        assert_eq!(st_mesh, 200);
        let v_mesh: Value = serde_json::from_str(&body_mesh).expect("JSON local-ai status");
        assert!(v_mesh["endpoint"].as_str().is_some());

        let _ = tx.send(());
        let _ = srv.await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
