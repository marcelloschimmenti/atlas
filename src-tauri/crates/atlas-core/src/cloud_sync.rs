//! ATLAS Core — OAuth 2.0 Multi-Provider (Google + Microsoft) & Sync Cloud E2EE
//!
//! ## Ruolo del modulo
//! Gestisce l'intero ciclo di autenticazione OAuth 2.0 (Google e Microsoft Entra ID)
//! e la sincronizzazione cifrata end-to-end (`.atlasbak`) tra dispositivi su
//! **Google Drive (`appDataFolder`)** e **Microsoft OneDrive (`AppFolder`)**,
//! includendo continuità di sessione (handoff cross-device), scheduler automatico
//! sensibile a batteria/contesto e registro storico degli ultimi sync.
//!
//! ## Architettura e flussi supportati
//! 1. **Risoluzione credenziali OAuth**:
//!    - Priorità alle credenziali BYO (Bring Your Own) salvate nel Vault cifrato.
//!    - Fallback alle credenziali built-in risolte in ordine: variabile ambiente
//!      runtime → `option_env!` iniettato a build-time (CI) → `.env` locale (non nei test).
//!    - Modalità Google **Strada A** (built-in senza CASA audit: Drive AppData/File,
//!      Calendar, Tasks, Email) vs modalità **BYO** (aggiunge Gmail readonly/compose e
//!      Drive readonly).
//! 2. **Flussi OAuth 2.0**:
//!    - **PKCE loopback (`pkce`)**: RFC 7636 con `S256`, parametro `state` anti-CSRF,
//!      listener TCP effimero su `127.0.0.1:0` (timeout 180 s) e pagina HTML di cortesia.
//!    - **Device Flow (`device`)**: pensato per Smart TV / Fire TV / dispositivi senza
//!      browser comodo; mostra `verification_url` + `user_code` e esegue polling
//!      rispettando `authorization_pending`, `slow_down` e cancellazione cooperativa.
//! 3. **Sincronizzazione E2EE (`.atlasbak`)**:
//!    - Scarica lo snapshot remoto (se `sync`/`pull`), esegue merge con tombstones
//!      e valuta se la sessione attiva remota è un candidato handoff di un altro device.
//!    - **Anti-clobbering**: prima dell'upload verifica se la sessione remota appartiene
//!      a un altro dispositivo ed è più recente di quella locale, preservandola per non
//!      sovrascrivere il lavoro altrui.
//!    - Rotazione trasparente del `refresh_token` Microsoft quando restituito dal server.
//! 4. **Scheduler auto-sync**:
//!    - Guardia atomica `sync_in_flight` con RAII `SyncInFlightGuard` contro sync paralleli.
//!    - Pausa opzionale con batteria scarica (<= 20%), intervallo configurabile e
//!      backup giornaliero completo (`sync`) una volta al giorno dopo l'ora impostata.
//!
//! ## Dipendenze rilevanti
//! - `reqwest` (client HTTP asincrono condiviso, timeout 30 s per chiamata).
//! - `sha2` + `base64` + `rand` (generazione verifier/challenge PKCE e boundary multipart).
//! - `crate::storage::MemoriaStore` (persistenza metadata `kv_meta`, vault e merge backup).
//!
//! ## Vincoli di sicurezza
//! - I `refresh_token` e la `cloud_sync_passphrase` restano esclusivamente in `vault.enc`.
//! - L'inclusione delle chiavi API negli snapshot cloud richiede una passphrase >= 8 caratteri.
//! - Il parametro `state` casuale da 16 byte previene attacchi CSRF sul callback loopback.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::Local;
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::storage::MemoriaStore;
use crate::types::{
    ActiveSessionSnapshot, AtlasError, AtlasResult, AutoSyncResponse, CloudSyncActionResponse,
    CloudSyncStatus, ContinuityState, GoogleAuthStartResponse, SyncHistoryEntry,
};
use crate::vault::VaultSecrets;

// ============================================================================
// 1. Costanti Endpoint OAuth / Drive / OneDrive & Risoluzione Built-in
// ============================================================================

/// Endpoint Google OAuth 2.0 per autorizzazione interattiva browser (PKCE).
const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Endpoint Google OAuth 2.0 per avviare il Device Authorization Grant (TV/input limitato).
const GOOGLE_DEVICE_CODE_URL: &str = "https://oauth2.googleapis.com/device/code";
/// Endpoint Google OAuth 2.0 per scambio `authorization_code`, polling device e refresh token.
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Endpoint Google UserInfo per recuperare l'email dell'account collegato.
const GOOGLE_USERINFO_URL: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
/// Endpoint Google Drive v3 per ricerca e download file in `appDataFolder`.
const GOOGLE_DRIVE_FILES_URL: &str = "https://www.googleapis.com/drive/v3/files";
/// Endpoint Google Drive v3 upload `multipart/related` (POST nuovo / PATCH aggiornamento).
const GOOGLE_DRIVE_UPLOAD_URL: &str = "https://www.googleapis.com/upload/drive/v3/files";

/// Scope Google Strada A (gratuiti senza CASA audit): Drive AppData, Drive File, Email, Calendar, Tasks.
const GOOGLE_SCOPES_PKCE_STANDARD: &str =
    "https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/drive.file https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/tasks";
/// Scope Google completi per Client ID BYO personale (include Gmail readonly/compose e Drive readonly).
const GOOGLE_SCOPES_PKCE_BYO: &str =
    "https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/drive.readonly https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/tasks https://www.googleapis.com/auth/gmail.readonly https://www.googleapis.com/auth/gmail.compose";
/// Scope ridotti usati nel Google Device Flow (consentiti sui client TV/limited input).
const GOOGLE_SCOPES_DEVICE: &str =
    "https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/userinfo.email";

/// Endpoint Microsoft Entra ID multi-tenant (`/common`) per autorizzazione PKCE.
const MS_AUTH_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/authorize";
/// Endpoint Microsoft Entra ID per l'avvio del Device Flow.
const MS_DEVICE_CODE_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/devicecode";
/// Endpoint Microsoft Entra ID per scambio e rinnovo token (con eventuale rotazione refresh token).
const MS_TOKEN_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";
/// Endpoint Microsoft Graph per leggere email/UPN del profilo utente collegato.
const MS_ME_URL: &str = "https://graph.microsoft.com/v1.0/me";
/// Percorso univoco dello snapshot `.atlasbak` nello spazio riservato `AppFolder` di OneDrive.
const MS_ONEDRIVE_SYNC_URL: &str =
    "https://graph.microsoft.com/v1.0/me/drive/special/approot:/atlas-sync-v1.atlasbak:/content";
/// Scope Microsoft Graph richiesti per sync OneDrive, profilo, calendario, attività e posta.
const MS_SCOPES: &str =
    "openid profile email offline_access User.Read Files.Read Files.ReadWrite.AppFolder Calendars.ReadWrite Tasks.ReadWrite Mail.Read Mail.ReadWrite";

/// Nome fisso del file snapshot sincronizzato dentro `appDataFolder` di Google Drive.
const DRIVE_SYNC_FILENAME: &str = "atlas-sync-v1.atlasbak";

// Chiavi `kv_meta` usate per persistere stato sync, preferenze scheduler e cronologia su SQLite
const META_LAST_SYNC_AT: &str = "cloud_last_sync_at";
const META_LAST_SYNC_SUMMARY: &str = "cloud_last_sync_summary";
const META_ACTIVE_PROVIDER: &str = "cloud_active_provider";
const META_MS_LAST_SYNC_AT: &str = "cloud_ms_last_sync_at";
const META_MS_LAST_SYNC_SUMMARY: &str = "cloud_ms_last_sync_summary";
const META_AUTO_SYNC_ENABLED: &str = "cloud_auto_sync_enabled";
const META_AUTO_SYNC_PROVIDER: &str = "cloud_auto_sync_provider";
const META_AUTO_SYNC_INTERVAL_MIN: &str = "cloud_auto_sync_interval_min";
const META_AUTO_SYNC_PAUSE_LOW_BATT: &str = "cloud_auto_sync_pause_low_batt";
const META_AUTO_SYNC_ALLOW_BG: &str = "cloud_auto_sync_allow_bg";
const META_AUTO_SYNC_DAILY_HOUR: &str = "cloud_auto_sync_daily_hour";
const META_AUTO_SYNC_DAILY_LAST_DATE: &str = "cloud_auto_sync_daily_last_date";
const META_SYNC_HISTORY: &str = "cloud_sync_history_json";
const META_LAST_AUTO_SYNC_AT: &str = "cloud_last_auto_sync_at";
const META_LAST_AUTO_SYNC_ERROR: &str = "cloud_last_auto_sync_error";

/// Intervallo predefinito (in minuti) tra controlli automatici di auto-sync.
const DEFAULT_AUTO_SYNC_INTERVAL_MIN: u32 = 5;
/// Numero massimo di voci mantenute nella cronologia locale degli ultimi eventi sync.
const MAX_SYNC_HISTORY_ENTRIES: usize = 10;

/// Tempo massimo (in secondi) di attesa sul socket loopback per il redirect OAuth PKCE.
const OAUTH_LOOPBACK_TIMEOUT_SECS: u64 = 180;
/// Timeout (in secondi) per ogni singola richiesta HTTP verso OAuth, Drive o Graph.
const HTTP_TIMEOUT_SECS: u64 = 30;

// ============================================================================
// 2. Tipi Interni & Servizio CloudSync
// ============================================================================

/// Stato condiviso dell'eventuale flusso OAuth in esecuzione (consultato in polling dalla UI).
#[derive(Debug, Default, Clone)]
struct AuthProgress {
    /// `true` mentre è attivo il listener loopback PKCE o il polling Device Flow.
    in_progress: bool,
    /// Provider corrente (`"google"` o `"microsoft"`).
    provider: String,
    /// Tipologia di flusso attivo (`"pkce"` o `"device"`).
    flow: String,
    /// URL di autorizzazione/verifica da aprire nel browser o mostrare sul dispositivo.
    verification_url: String,
    /// Codice breve mostrato all'utente nel Device Flow (vuoto nel flusso PKCE).
    user_code: String,
    /// Ultimo messaggio di errore OAuth visualizzato in UI.
    error: String,
    /// Flag atomico cooperativo usato da `cancel_auth()` per interrompere il task asincrono.
    cancel_flag: Option<Arc<AtomicBool>>,
}

/// Risposta JSON standard degli endpoint `/token` OAuth 2.0 (Google e Microsoft).
#[derive(Debug, Deserialize)]
struct OAuthTokenResponse {
    /// Token Bearer di breve durata per chiamare Drive / Graph / UserInfo.
    access_token: Option<String>,
    /// Token persistente da cifrare nel Vault (Microsoft può ruotarlo a ogni refresh).
    refresh_token: Option<String>,
    /// Codice errore OAuth (es. `"authorization_pending"`, `"slow_down"`, `"invalid_grant"`).
    error: Option<String>,
    /// Descrizione testuale estesa fornita dal provider OAuth.
    error_description: Option<String>,
}

/// Risposta JSON degli endpoint Device Authorization Grant (Google / Microsoft).
///
/// L'attributo `alias = "verification_uri"` gestisce la differenza di naming tra Google
/// (`verification_url`) e Microsoft/RFC 8628 (`verification_uri`).
#[derive(Debug, Deserialize)]
struct DeviceCodeResponse {
    /// Codice segreto usato dal backend durante il polling dell'endpoint token.
    device_code: String,
    /// Codice breve leggibile dall'utente da digitare nella pagina di verifica.
    user_code: String,
    /// URL della pagina di verifica su cui autorizzare il dispositivo.
    #[serde(alias = "verification_uri")]
    verification_url: String,
    /// Validità del `device_code` in secondi (default 600 s se omesso).
    expires_in: Option<u64>,
    /// Intervallo minimo consigliato tra tentativi di polling in secondi (minimo forzato 3 s).
    interval: Option<u64>,
    /// Eventuale errore di rifiuto in fase di avvio del Device Flow.
    error: Option<String>,
    /// Descrizione dettagliata dell'errore restituita dal provider.
    error_description: Option<String>,
}

/// Envelope della risposta `files.list` di Google Drive v3.
#[derive(Debug, Deserialize)]
struct GoogleDriveFileList {
    files: Option<Vec<GoogleDriveFileItem>>,
}

/// Singolo file restituito dalla ricerca in `appDataFolder` su Google Drive.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleDriveFileItem {
    /// Identificativo univoco Google Drive usato per download (`alt=media`) e `PATCH`.
    id: String,
    #[allow(dead_code)]
    name: Option<String>,
    #[allow(dead_code)]
    modified_time: Option<String>,
}

/// Servizio asincrono thread-safe per autenticazione OAuth 2.0 (Google / Microsoft) e sync E2EE.
///
/// Può essere clonato liberamente perché condivide `reqwest::Client`, `auth_state` e
/// il semaforo atomico `sync_in_flight` tramite `Arc`.
#[derive(Clone)]
pub struct CloudSyncService {
    /// Client HTTP condiviso con connection pooling gestito da `reqwest`.
    http: reqwest::Client,
    /// Stato dell'autenticazione OAuth corrente, protetto da `Mutex`.
    auth_state: Arc<Mutex<AuthProgress>>,
    /// Guardia atomica che impedisce l'esecuzione contemporanea di più cicli di auto-sync.
    sync_in_flight: Arc<AtomicBool>,
}

/// Guardia RAII che rilascia automaticamente `sync_in_flight` a fine scope (anche in caso di errore/panic).
struct SyncInFlightGuard<'a>(&'a AtomicBool);

impl Drop for SyncInFlightGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

// ============================================================================
// 3. Helper Puri PKCE, Credenziali Built-in, URL OAuth & Costruzione Multipart
// ============================================================================

/// Esegue il parsing minimalista di un file `.env` ignorando commenti, righe vuote e malformate.
///
/// Supporta prefisso opzionale `export ` e valori racchiusi tra apici singoli o doppi.
/// Non sovrascrive chiavi già inserite (`entry().or_insert_with(...)`).
fn parse_dotenv_content(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((raw_key, raw_val)) = trimmed.split_once('=') else {
            continue;
        };
        let key = raw_key
            .trim()
            .strip_prefix("export ")
            .unwrap_or(raw_key.trim())
            .trim();
        if key.is_empty() {
            continue;
        }
        let mut val = raw_val.trim();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = &val[1..val.len() - 1];
        }
        map.entry(key.to_string())
            .or_insert_with(|| val.to_string());
    }
    map
}

/// Carica e memorizza in cache (`OnceLock`) eventuali credenziali OAuth da `.env` locali in sviluppo.
///
/// Nei test unitari (`#[cfg(test)]`) restituisce sempre una mappa vuota per garantire determinismo
/// ed evitare che un `.env` presente sulla macchina di sviluppo alteri le asserzioni.
fn local_dotenv_map() -> &'static HashMap<String, String> {
    static DOTENV_CACHE: OnceLock<HashMap<String, String>> = OnceLock::new();
    DOTENV_CACHE.get_or_init(|| {
        #[cfg(test)]
        {
            HashMap::new()
        }
        #[cfg(not(test))]
        {
            let mut candidates: Vec<std::path::PathBuf> = Vec::new();
            if let Ok(cwd) = std::env::current_dir() {
                candidates.push(cwd.join(".env"));
                if let Some(parent) = cwd.parent() {
                    candidates.push(parent.join(".env"));
                }
            }
            #[cfg(debug_assertions)]
            {
                candidates.push(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("..")
                        .join("..")
                        .join("..")
                        .join(".env"),
                );
            }

            let mut combined = HashMap::new();
            for path in candidates {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    for (k, v) in parse_dotenv_content(&content) {
                        combined.entry(k).or_insert(v);
                    }
                }
            }
            combined
        }
    })
}

/// Risolve una variabile OAuth con priorità: env runtime → valore `option_env!` build-time → `.env` locale.
fn resolve_env_or_compile(key: &str, compile_val: Option<&'static str>) -> String {
    if let Ok(v) = std::env::var(key) {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(compiled) = compile_val.map(str::trim).filter(|s| !s.is_empty()) {
        return compiled.to_string();
    }
    local_dotenv_map()
        .get(key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string()
}

/// Restituisce le credenziali Google Desktop predefinite `(client_id, client_secret)`.
pub fn builtin_google_desktop_creds() -> (String, String) {
    (
        resolve_env_or_compile("ATLAS_GOOGLE_CLIENT_ID", option_env!("ATLAS_GOOGLE_CLIENT_ID")),
        resolve_env_or_compile(
            "ATLAS_GOOGLE_CLIENT_SECRET",
            option_env!("ATLAS_GOOGLE_CLIENT_SECRET"),
        ),
    )
}

/// Restituisce le credenziali opzionali Google TV / Limited Input usate dal Device Flow su Smart TV / Fire TV.
pub fn builtin_google_tv_creds() -> (String, String) {
    (
        resolve_env_or_compile(
            "ATLAS_GOOGLE_TV_CLIENT_ID",
            option_env!("ATLAS_GOOGLE_TV_CLIENT_ID"),
        ),
        resolve_env_or_compile(
            "ATLAS_GOOGLE_TV_CLIENT_SECRET",
            option_env!("ATLAS_GOOGLE_TV_CLIENT_SECRET"),
        ),
    )
}

/// Restituisce l'Application (client) ID Microsoft Entra predefinito (public client PKCE senza secret).
pub fn builtin_microsoft_client_id() -> String {
    resolve_env_or_compile(
        "ATLAS_MICROSOFT_CLIENT_ID",
        option_env!("ATLAS_MICROSOFT_CLIENT_ID"),
    )
}

/// Risolve la coppia `(client_id, client_secret, is_custom_byo)` attiva per Google OAuth.
///
/// Ordine di precedenza: credenziali BYO nel Vault → credenziali TV (solo per `flow == "device"`) → built-in Desktop.
pub fn resolve_google_creds(secrets: &VaultSecrets, flow: &str) -> (String, String, bool) {
    let custom_id = secrets.google_client_id.trim();
    if !custom_id.is_empty() {
        return (
            custom_id.to_string(),
            secrets.google_client_secret.trim().to_string(),
            true,
        );
    }
    if flow.trim().eq_ignore_ascii_case("device") {
        let (tv_id, tv_sec) = builtin_google_tv_creds();
        if !tv_id.is_empty() {
            return (tv_id, tv_sec, false);
        }
    }
    let (desk_id, desk_sec) = builtin_google_desktop_creds();
    (desk_id, desk_sec, false)
}

/// Risolve `(client_id, is_custom_byo)` attivo per Microsoft Entra ID (BYO nel Vault oppure built-in).
pub fn resolve_microsoft_client_id(secrets: &VaultSecrets) -> (String, bool) {
    let custom_id = secrets.microsoft_client_id.trim();
    if !custom_id.is_empty() {
        return (custom_id.to_string(), true);
    }
    (builtin_microsoft_client_id(), false)
}

/// Restituisce la stringa degli scope Google PKCE adeguata al tipo di client (Strada A built-in vs BYO).
pub fn google_pkce_scopes(is_custom_client: bool) -> &'static str {
    if is_custom_client {
        GOOGLE_SCOPES_PKCE_BYO
    } else {
        GOOGLE_SCOPES_PKCE_STANDARD
    }
}

/// Normalizza gli alias dei provider cloud supportati nei soli valori canonici `"google"` o `"microsoft"`.
fn normalize_cloud_provider(provider: &str) -> AtlasResult<&'static str> {
    match provider.trim().to_lowercase().as_str() {
        "google" | "google_drive" | "gdrive" | "" => Ok("google"),
        "microsoft" | "onedrive" | "ms" | "outlook" => Ok("microsoft"),
        other => Err(AtlasError::Messaggio(format!(
            "Provider cloud non supportato: {other}. Usa 'google' o 'microsoft'."
        ))),
    }
}

/// Normalizza la preferenza di destinazione auto-sync in `"auto"`, `"google"`, `"microsoft"` o `"both"`.
fn normalize_auto_sync_provider(raw: &str) -> AtlasResult<&'static str> {
    match raw.trim().to_lowercase().as_str() {
        "" | "auto" => Ok("auto"),
        "google" | "google_drive" | "gdrive" => Ok("google"),
        "microsoft" | "onedrive" | "ms" => Ok("microsoft"),
        "both" | "all" | "entrambi" => Ok("both"),
        other => Err(AtlasError::Messaggio(format!(
            "Provider auto-sync non valido: {other}. Usa 'auto', 'google', 'microsoft' o 'both'."
        ))),
    }
}

/// Legge da `kv_meta` lo stato di attivazione (default `true`) e la preferenza provider dell'auto-sync.
fn read_auto_sync_prefs(store: &MemoriaStore) -> (bool, &'static str) {
    let enabled = !matches!(
        store
            .get_meta_value(META_AUTO_SYNC_ENABLED)
            .map(|s| s.trim().to_lowercase())
            .as_deref(),
        Some("0" | "false" | "off" | "no")
    );
    let pref = store
        .get_meta_value(META_AUTO_SYNC_PROVIDER)
        .and_then(|s| normalize_auto_sync_provider(&s).ok())
        .unwrap_or("auto");
    (enabled, pref)
}

/// Calcola l'elenco ordinato dei provider effettivi da sincronizzare in base a preferenza e stato connessione.
///
/// In modalità `"auto"` antepone `active_provider` seguito dall'eventuale secondo provider connesso.
fn resolve_auto_sync_targets(
    pref: &str,
    active_provider: &str,
    google_connected: bool,
    microsoft_connected: bool,
) -> Vec<&'static str> {
    match pref {
        "both" => {
            let mut out = Vec::new();
            if google_connected {
                out.push("google");
            }
            if microsoft_connected {
                out.push("microsoft");
            }
            out
        }
        "google" => {
            if google_connected {
                vec!["google"]
            } else {
                Vec::new()
            }
        }
        "microsoft" => {
            if microsoft_connected {
                vec!["microsoft"]
            } else {
                Vec::new()
            }
        }
        _ => {
            let mut out = Vec::new();
            if active_provider == "microsoft" {
                if microsoft_connected {
                    out.push("microsoft");
                }
                if google_connected {
                    out.push("google");
                }
            } else {
                if google_connected {
                    out.push("google");
                }
                if microsoft_connected {
                    out.push("microsoft");
                }
            }
            out
        }
    }
}

/// Genera una coppia `(code_verifier, code_challenge)` conforme a RFC 7636 con metodo `S256`.
///
/// Il verifier deriva da 32 byte casuali codificati in Base64URL senza padding (43 caratteri).
pub fn generate_pkce_pair() -> (String, String) {
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    let verifier = URL_SAFE_NO_PAD.encode(raw);
    let challenge = pkce_challenge_s256(&verifier);
    (verifier, challenge)
}

/// Calcola `BASE64URL-ENCODE(SHA256(ASCII(verifier)))` senza padding (RFC 7636 S256).
pub fn pkce_challenge_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// Genera un token casuale codificato in Base64URL senza padding (usato per `state` OAuth e boundary multipart).
fn generate_random_token(byte_len: usize) -> String {
    let mut buf = vec![0u8; byte_len];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

/// Offusca un Client ID per l'anteprima in UI conservando solo testa e coda (`"12345678...1234567890"`).
fn mask_client_id(client_id: &str) -> String {
    let clean = client_id.trim();
    if clean.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = clean.chars().collect();
    if chars.len() <= 16 {
        return "***".to_string();
    }
    let head: String = chars[..8].iter().collect();
    let tail: String = chars[chars.len() - 10..].iter().collect();
    format!("{head}...{tail}")
}

/// Codifica coppie chiave-valore nel formato `application/x-www-form-urlencoded`.
fn encode_form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Costruisce l'URL di autorizzazione Google OAuth 2.0 con PKCE `S256` e scope personalizzati.
///
/// Forza `access_type=offline` e `prompt=consent` per assicurare il rilascio del `refresh_token`.
pub fn build_google_pkce_auth_url_with_scopes(
    client_id: &str,
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
    scopes: &str,
) -> String {
    let qs = encode_form(&[
        ("client_id", client_id.trim()),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("scope", scopes),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("state", state),
    ]);
    format!("{GOOGLE_AUTH_URL}?{qs}")
}

/// Costruisce l'URL di autorizzazione Google OAuth 2.0 con PKCE e scope Strada A predefiniti.
pub fn build_pkce_auth_url(
    client_id: &str,
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
) -> String {
    build_google_pkce_auth_url_with_scopes(
        client_id,
        redirect_uri,
        code_challenge,
        state,
        GOOGLE_SCOPES_PKCE_STANDARD,
    )
}

/// Costruisce l'URL di autorizzazione Microsoft Entra ID (Graph + OneDrive) con PKCE `S256`.
///
/// Usa `prompt=select_account` per consentire la scelta dell'account Microsoft desiderato.
pub fn build_microsoft_pkce_auth_url(
    client_id: &str,
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
) -> String {
    let qs = encode_form(&[
        ("client_id", client_id.trim()),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("response_mode", "query"),
        ("scope", MS_SCOPES),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
        ("prompt", "select_account"),
        ("state", state),
    ]);
    format!("{MS_AUTH_URL}?{qs}")
}

/// Estrae e decodifica percent-encoding di un parametro `target_key` da una query string URL.
///
/// Normalizza anche `+` in spazio secondo la convenzione form-urlencoded.
fn extract_query_param(query: &str, target_key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = match pair.split_once('=') {
            Some(parts) => parts,
            None => continue,
        };
        if k == target_key {
            let plus_normalized = v.replace('+', " ");
            return urlencoding::decode(&plus_normalized)
                .ok()
                .map(|c| c.into_owned());
        }
    }
    None
}

/// Assembla un payload `multipart/related` conforme alle API Google Drive v3 (metadata JSON + contenuto `.atlasbak`).
pub fn build_drive_multipart_body(boundary: &str, metadata_json: &str, content: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata_json}\r\n"
        )
        .as_bytes(),
    );
    out.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{content}\r\n"
        )
        .as_bytes(),
    );
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    out
}

/// Genera la pagina HTML restituita dal listener loopback locale al termine del redirect OAuth.
///
/// Su Android mostra un pulsante con `intent://` per riportare automaticamente in primo piano ATLAS.
fn callback_html_page(ok: bool, provider_label: &str, message: &str) -> String {
    let color = if ok { "#00e5ff" } else { "#ff5252" };
    let title = if ok {
        format!("Accesso {provider_label} completato")
    } else {
        "Autenticazione non riuscita".to_string()
    };
    format!(
        "<!doctype html><html lang=\"it\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>ATLAS OAuth</title>\
         <style>body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;\
         background:#050a14;color:#e6f4ff;font-family:system-ui,-apple-system,sans-serif;padding:20px}}\
         .card{{max-width:460px;width:100%;background:#0a1526;border:1px solid {color};border-radius:14px;\
         padding:24px 24px;text-align:center;box-shadow:0 0 28px rgba(0,229,255,.15)}}\
         h1{{margin:0 0 10px;font-size:20px;color:{color}}}p{{margin:0;line-height:1.5;font-size:14px;color:#b8d4ea}}\
         .btn{{display:none;margin:18px auto 0;padding:11px 20px;border-radius:10px;background:#00e5ff;color:#02101a;\
         font-weight:700;font-size:14px;text-decoration:none;max-width:220px}}</style></head>\
         <body><div class=\"card\"><h1>{title}</h1><p>{message}</p>\
         <a id=\"back-atlas\" class=\"btn\" href=\"intent://#Intent;action=android.intent.action.MAIN;category=android.intent.category.LAUNCHER;package=com.atlas.assistant;end\">Torna su ATLAS</a></div>\
         <script>if(/Android/i.test(navigator.userAgent)){{document.getElementById('back-atlas').style.display='inline-block';}}</script>\
         </body></html>"
    )
}

/// Invia una risposta HTTP/1.1 minimale con chiusura connessione sul socket loopback OAuth.
fn send_http_response(stream: &mut std::net::TcpStream, status: &str, body: &str) {
    let payload = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(payload.as_bytes());
    let _ = stream.flush();
}

// ============================================================================
// 4. Implementazione CloudSyncService (OAuth PKCE / Device + Drive Sync)
// ============================================================================

impl CloudSyncService {
    /// Crea una nuova istanza del servizio cloud riutilizzando il client HTTP condiviso.
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            auth_state: Arc::new(Mutex::new(AuthProgress::default())),
            sync_in_flight: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Restituisce lo stato aggregato di configurazione OAuth, connessione e auto-sync multi-provider.
    ///
    /// Determina `active_provider` dando precedenza al valore salvato se ancora connesso,
    /// altrimenti ripiegando sull'unico provider disponibile. Espone solo anteprime mascherate
    /// dei Client ID, mai segreti o refresh token.
    pub fn get_status(&self, store: &MemoriaStore) -> CloudSyncStatus {
        let secrets = store.get_vault_secrets();
        let last_sync_at = store.get_meta_value(META_LAST_SYNC_AT).unwrap_or_default();
        let last_sync_summary = store
            .get_meta_value(META_LAST_SYNC_SUMMARY)
            .unwrap_or_default();
        let ms_last_sync_at = store.get_meta_value(META_MS_LAST_SYNC_AT).unwrap_or_default();
        let ms_last_sync_summary = store
            .get_meta_value(META_MS_LAST_SYNC_SUMMARY)
            .unwrap_or_default();
        let stored_active = store.get_meta_value(META_ACTIVE_PROVIDER).unwrap_or_default();

        let progress = match self.auth_state.lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        };

        let (builtin_g_id, builtin_g_sec) = builtin_google_desktop_creds();
        let (builtin_tv_id, _) = builtin_google_tv_creds();
        let google_builtin_available = !builtin_g_id.is_empty() || !builtin_tv_id.is_empty();
        let google_using_custom_client = !secrets.google_client_id.trim().is_empty();
        let (eff_g_id, eff_g_sec, _) = resolve_google_creds(&secrets, &secrets.google_token_flow);
        let configured = !eff_g_id.is_empty();
        let connected = configured && !secrets.google_refresh_token.trim().is_empty();
        let google_gmail_enabled = connected && google_using_custom_client;

        let builtin_ms_id = builtin_microsoft_client_id();
        let microsoft_builtin_available = !builtin_ms_id.is_empty();
        let (eff_ms_id, microsoft_using_custom_client) = resolve_microsoft_client_id(&secrets);
        let microsoft_configured = !eff_ms_id.is_empty();
        let microsoft_connected =
            microsoft_configured && !secrets.microsoft_refresh_token.trim().is_empty();

        let active_provider = match stored_active.trim() {
            "microsoft" if microsoft_connected => "microsoft".to_string(),
            "google" if connected => "google".to_string(),
            _ if connected => "google".to_string(),
            _ if microsoft_connected => "microsoft".to_string(),
            _ => String::new(),
        };

        let has_saved_passphrase = !secrets.cloud_sync_passphrase.trim().is_empty();
        let saved_include_keys = has_saved_passphrase && secrets.cloud_sync_include_keys;
        let (auto_sync_enabled, auto_sync_pref) = read_auto_sync_prefs(store);
        let targets =
            resolve_auto_sync_targets(auto_sync_pref, &active_provider, connected, microsoft_connected);
        let auto_sync_ready = auto_sync_enabled && has_saved_passphrase && !targets.is_empty();
        let device_id = store.get_or_create_device_id();
        let session_id = store.get_memory_payload().session_id;

        CloudSyncStatus {
            provider: if active_provider == "microsoft" {
                "onedrive".to_string()
            } else {
                "google_drive".to_string()
            },
            active_provider,
            configured,
            has_client_secret: !eff_g_sec.is_empty() || !builtin_g_sec.is_empty(),
            client_id_preview: mask_client_id(&eff_g_id),
            connected,
            google_email: secrets.google_email,
            google_builtin_available,
            google_using_custom_client,
            google_gmail_enabled,
            microsoft_builtin_available,
            microsoft_using_custom_client,
            microsoft_configured,
            microsoft_client_id_preview: mask_client_id(&eff_ms_id),
            microsoft_connected,
            microsoft_email: secrets.microsoft_email,
            microsoft_last_sync_at: ms_last_sync_at,
            microsoft_last_sync_summary: ms_last_sync_summary,
            auth_in_progress: progress.in_progress,
            auth_provider: progress.provider,
            auth_flow: progress.flow,
            verification_url: progress.verification_url,
            user_code: progress.user_code,
            auth_error: progress.error,
            last_sync_at,
            last_sync_summary,
            has_saved_passphrase,
            saved_include_keys,
            auto_sync_enabled,
            auto_sync_provider: auto_sync_pref.to_string(),
            auto_sync_ready,
            device_id,
            session_id,
        }
    }

/// Legge da `kv_meta` la cronologia degli ultimi eventi di sincronizzazione cloud.
fn load_sync_history(store: &MemoriaStore) -> Vec<SyncHistoryEntry> {
    store
        .get_meta_value(META_SYNC_HISTORY)
        .and_then(|raw| serde_json::from_str::<Vec<SyncHistoryEntry>>(&raw).ok())
        .unwrap_or_default()
}

/// Inserisce in testa alla cronologia un nuovo evento sync (troncando a `MAX_SYNC_HISTORY_ENTRIES` voci).
///
/// Il riepilogo viene limitato a 160 caratteri per contenere la dimensione del record JSON in `kv_meta`.
fn append_sync_history(
    store: &MemoriaStore,
    provider: &str,
    action: &str,
    ok: bool,
    summary: &str,
) {
    let mut history = Self::load_sync_history(store);
    history.insert(
        0,
        SyncHistoryEntry {
            timestamp: Local::now().format("%d/%m %H:%M").to_string(),
            provider: provider.to_string(),
            action: action.to_string(),
            ok,
            summary: summary.chars().take(160).collect(),
        },
    );
    if history.len() > MAX_SYNC_HISTORY_ENTRIES {
        history.truncate(MAX_SYNC_HISTORY_ENTRIES);
    }
    if let Ok(json) = serde_json::to_string(&history) {
        let _ = store.set_meta_value(META_SYNC_HISTORY, &json);
    }
}

/// Legge l'intervallo di polling auto-sync in minuti (`0` = disabilitato; valori positivi limitati a `1..=1440`).
fn read_auto_sync_interval_min(store: &MemoriaStore) -> u32 {
    match store.get_meta_value(META_AUTO_SYNC_INTERVAL_MIN) {
        Some(raw) => match raw.trim().parse::<u32>() {
            Ok(0) => 0,
            Ok(v) => v.clamp(1, 1440),
            Err(_) => DEFAULT_AUTO_SYNC_INTERVAL_MIN,
        },
        None => DEFAULT_AUTO_SYNC_INTERVAL_MIN,
    }
}

/// Legge un flag booleano da `kv_meta` assumendo `true` quando la chiave non è impostata o è sconosciuta.
fn read_meta_bool_default_true(store: &MemoriaStore, key: &str) -> bool {
    let raw = store
        .get_meta_value(key)
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    !matches!(raw.as_str(), "0" | "false" | "off" | "no")
}

/// Legge l'eventuale ora giornaliera (`0..=23`) programmata per il backup completo automatico.
fn read_daily_backup_hour(store: &MemoriaStore) -> Option<u8> {
    store
        .get_meta_value(META_AUTO_SYNC_DAILY_HOUR)
        .and_then(|s| s.trim().parse::<i32>().ok())
        .filter(|&h| (0..=23).contains(&h))
        .map(|h| h as u8)
}

    /// Restituisce lo stato completo di continuità cross-device, preferenze scheduler e handoff pendente.
    pub fn get_continuity_state(
        &self,
        store: &MemoriaStore,
        device_kind: &str,
        device_label: &str,
    ) -> ContinuityState {
        let status = self.get_status(store);
        let mem = store.get_memory_payload();
        ContinuityState {
            device_id: status.device_id,
            device_kind: if device_kind.trim().is_empty() {
                "desktop".to_string()
            } else {
                device_kind.trim().to_string()
            },
            device_label: if device_label.trim().is_empty() {
                "Questo dispositivo".to_string()
            } else {
                device_label.trim().to_string()
            },
            session_id: mem.session_id,
            session_updated_at: mem.session_updated_at,
            auto_sync_enabled: status.auto_sync_enabled,
            auto_sync_provider: status.auto_sync_provider,
            auto_sync_ready: status.auto_sync_ready,
            auto_sync_interval_minutes: Self::read_auto_sync_interval_min(store),
            auto_sync_pause_on_low_battery: Self::read_meta_bool_default_true(
                store,
                META_AUTO_SYNC_PAUSE_LOW_BATT,
            ),
            auto_sync_allow_background: Self::read_meta_bool_default_true(store, META_AUTO_SYNC_ALLOW_BG),
            auto_sync_daily_backup_hour: Self::read_daily_backup_hour(store),
            sync_history: Self::load_sync_history(store),
            last_auto_sync_at: store.get_meta_value(META_LAST_AUTO_SYNC_AT).unwrap_or_default(),
            last_auto_sync_error: store
                .get_meta_value(META_LAST_AUTO_SYNC_ERROR)
                .unwrap_or_default(),
            pending_handoff: store.get_pending_handoff_candidate(),
        }
    }

    /// Configura preferenze e scheduler di auto-sync E2EE (`auto`, `google`, `microsoft`, `both`).
    ///
    /// - `interval_minutes`: `0` disattiva il polling periodico; valori positivi vengono vincolati a `1..=1440`.
    /// - `daily_backup_hour`: `0..=23` attiva il backup completo giornaliero; qualsiasi altro valore lo azzera.
    /// - Azzera `last_auto_sync_error` così che l'UI rifletta subito la nuova configurazione.
    #[allow(clippy::too_many_arguments)]
    pub fn configure_auto_sync(
        &self,
        store: &MemoriaStore,
        enabled: bool,
        provider: Option<&str>,
        interval_minutes: Option<u32>,
        pause_on_low_battery: Option<bool>,
        allow_background: Option<bool>,
        daily_backup_hour: Option<i32>,
        device_kind: &str,
        device_label: &str,
    ) -> AtlasResult<ContinuityState> {
        store.set_meta_value(META_AUTO_SYNC_ENABLED, if enabled { "1" } else { "0" })?;
        if let Some(raw_prov) = provider {
            let norm = normalize_auto_sync_provider(raw_prov)?;
            store.set_meta_value(META_AUTO_SYNC_PROVIDER, norm)?;
        }
        if let Some(mins) = interval_minutes {
            let norm_mins = if mins == 0 { 0 } else { mins.clamp(1, 1440) };
            store.set_meta_value(META_AUTO_SYNC_INTERVAL_MIN, &norm_mins.to_string())?;
        }
        if let Some(pause) = pause_on_low_battery {
            store.set_meta_value(META_AUTO_SYNC_PAUSE_LOW_BATT, if pause { "1" } else { "0" })?;
        }
        if let Some(allow_bg) = allow_background {
            store.set_meta_value(META_AUTO_SYNC_ALLOW_BG, if allow_bg { "1" } else { "0" })?;
        }
        if let Some(hour) = daily_backup_hour {
            if (0..=23).contains(&hour) {
                store.set_meta_value(META_AUTO_SYNC_DAILY_HOUR, &hour.to_string())?;
            } else {
                let _ = store.delete_meta_value(META_AUTO_SYNC_DAILY_HOUR);
            }
        }
        let _ = store.delete_meta_value(META_LAST_AUTO_SYNC_ERROR);
        Ok(self.get_continuity_state(store, device_kind, device_label))
    }

    /// Salva o dimentica (se vuota) nel Vault cifrato locale la passphrase E2EE per l'auto-sync cloud.
    ///
    /// La passphrase non viene mai inclusa nei pacchetti `.atlasbak` caricati sul cloud.
    pub fn save_sync_passphrase(
        &self,
        store: &MemoriaStore,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<CloudSyncStatus> {
        let trimmed = passphrase.map(str::trim).unwrap_or("");
        if trimmed.is_empty() {
            store.update_vault_secrets(|s| {
                s.cloud_sync_passphrase.clear();
                s.cloud_sync_include_keys = false;
            })?;
            return Ok(self.get_status(store));
        }

        if trimmed.chars().count() < 8 {
            return Err(AtlasError::Messaggio(
                "La passphrase E2EE da salvare deve avere almeno 8 caratteri.".to_string(),
            ));
        }

        let clean = trimmed.to_string();
        store.update_vault_secrets(|s| {
            s.cloud_sync_passphrase = clean;
            s.cloud_sync_include_keys = include_keys;
        })?;
        Ok(self.get_status(store))
    }

    /// Restituisce un access token Google valido rinnovando il refresh token custodito nel Vault.
    pub async fn get_access_token(&self, store: &MemoriaStore) -> AtlasResult<String> {
        let secrets = store.get_vault_secrets();
        self.exchange_refresh_token(&secrets).await
    }

    /// Restituisce un access token Microsoft Graph valido rinnovando il refresh token dal Vault.
    ///
    /// Se Entra ID ruota e restituisce un nuovo `refresh_token`, aggiorna automaticamente `vault.enc`.
    pub async fn get_microsoft_access_token(&self, store: &MemoriaStore) -> AtlasResult<String> {
        let secrets = store.get_vault_secrets();
        let (access_token, rotated_refresh) = self.exchange_microsoft_refresh_token(&secrets).await?;
        if let Some(next_rt) = rotated_refresh {
            let _ = store.update_vault_secrets(|s| {
                s.microsoft_refresh_token = next_rt;
            });
        }
        Ok(access_token)
    }

    /// Configura (o ripristina ai built-in se `client_id` è vuoto) le credenziali OAuth BYO per Google o Microsoft.
    ///
    /// Se il `client_id` cambia, revoca i token ed email precedentemente salvati per quel provider
    /// così da evitare di inviare un `refresh_token` legato a un'altra app OAuth.
    pub fn configure_provider_oauth(
        &self,
        store: &MemoriaStore,
        provider: &str,
        client_id: &str,
        client_secret: Option<&str>,
    ) -> AtlasResult<CloudSyncStatus> {
        let norm_prov = normalize_cloud_provider(provider)?;
        let trimmed_id = client_id.trim().to_string();
        let _ = self.cancel_auth();

        if norm_prov == "microsoft" {
            if trimmed_id.is_empty() && builtin_microsoft_client_id().is_empty() {
                return Err(AtlasError::Messaggio(
                    "Inserisci un Microsoft Application (Client) ID valido.".to_string(),
                ));
            }
            store.update_vault_secrets(|s| {
                let changed = s.microsoft_client_id.trim() != trimmed_id;
                s.microsoft_client_id = trimmed_id;
                if changed {
                    s.microsoft_refresh_token.clear();
                    s.microsoft_email.clear();
                }
            })?;
        } else {
            let (desk_id, _) = builtin_google_desktop_creds();
            let (tv_id, _) = builtin_google_tv_creds();
            if trimmed_id.is_empty() && desk_id.is_empty() && tv_id.is_empty() {
                return Err(AtlasError::Messaggio(
                    "Inserisci un Google OAuth Client ID valido.".to_string(),
                ));
            }
            store.update_vault_secrets(|s| {
                let client_changed = s.google_client_id.trim() != trimmed_id;
                s.google_client_id = trimmed_id.clone();
                if trimmed_id.is_empty() {
                    s.google_client_secret.clear();
                } else if let Some(secret) = client_secret {
                    let trimmed_sec = secret.trim();
                    if !trimmed_sec.is_empty() {
                        s.google_client_secret = trimmed_sec.to_string();
                    } else if client_changed {
                        s.google_client_secret.clear();
                    }
                }
                if client_changed {
                    s.google_refresh_token.clear();
                    s.google_email.clear();
                    s.google_token_flow.clear();
                }
            })?;
        }

        if let Ok(mut guard) = self.auth_state.lock() {
            guard.error.clear();
        }

        Ok(self.get_status(store))
    }

    /// Compatibilità legacy: salva nel Vault cifrato Client ID/Secret Google BYO.
    pub fn configure_oauth(
        &self,
        store: &MemoriaStore,
        client_id: &str,
        client_secret: Option<&str>,
    ) -> AtlasResult<CloudSyncStatus> {
        if client_id.trim().is_empty() {
            return Err(AtlasError::Messaggio(
                "Inserisci un Google OAuth Client ID valido.".to_string(),
            ));
        }
        self.configure_provider_oauth(store, "google", client_id, client_secret)
    }

    /// Annulla cooperativamente l'eventuale flusso OAuth PKCE o Device in corso tramite `cancel_flag`.
    ///
    /// Restituisce `true` se esisteva un'autenticazione attiva al momento della richiesta.
    pub fn cancel_auth(&self) -> bool {
        let mut guard = match self.auth_state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let was_active = guard.in_progress;
        if let Some(flag) = guard.cancel_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        guard.in_progress = false;
        guard.provider.clear();
        guard.flow.clear();
        guard.verification_url.clear();
        guard.user_code.clear();
        if was_active {
            guard.error = "Autenticazione annullata dall'utente.".to_string();
        }
        was_active
    }

    /// Disconnette Google o Microsoft rimuovendo refresh token ed email dal Vault.
    ///
    /// Se il provider rimosso era `active_provider`, promuove automaticamente l'altro provider
    /// qualora risulti ancora connesso.
    pub fn disconnect_provider(
        &self,
        store: &MemoriaStore,
        provider: &str,
    ) -> AtlasResult<CloudSyncStatus> {
        let norm_prov = normalize_cloud_provider(provider)?;
        let _ = self.cancel_auth();
        store.update_vault_secrets(|s| {
            if norm_prov == "microsoft" {
                s.microsoft_refresh_token.clear();
                s.microsoft_email.clear();
            } else {
                s.google_refresh_token.clear();
                s.google_email.clear();
                s.google_token_flow.clear();
            }
        })?;

        let current_active = store.get_meta_value(META_ACTIVE_PROVIDER).unwrap_or_default();
        if current_active.trim() == norm_prov {
            let secrets = store.get_vault_secrets();
            let next_active = if norm_prov == "google"
                && !secrets.microsoft_refresh_token.trim().is_empty()
            {
                "microsoft"
            } else if norm_prov == "microsoft" && !secrets.google_refresh_token.trim().is_empty() {
                "google"
            } else {
                ""
            };
            let _ = store.set_meta_value(META_ACTIVE_PROVIDER, next_active);
        }

        if let Ok(mut guard) = self.auth_state.lock() {
            guard.error.clear();
        }
        Ok(self.get_status(store))
    }

    /// Compatibilità legacy: disconnette l'account Google.
    pub fn disconnect(&self, store: &MemoriaStore) -> AtlasResult<CloudSyncStatus> {
        self.disconnect_provider(store, "google")
    }

    /// Avvia il login OAuth per `provider` (`"google"` | `"microsoft"`) con `flow` (`"pkce"` | `"device"`).
    ///
    /// Annulla prima qualsiasi flusso OAuth pendente e istanzia un nuovo `cancel_flag` condiviso
    /// con il task asincrono in background.
    pub async fn start_provider_auth(
        &self,
        store: Arc<MemoriaStore>,
        provider: &str,
        flow: &str,
    ) -> AtlasResult<GoogleAuthStartResponse> {
        let norm_prov = normalize_cloud_provider(provider)?;
        let norm_flow = if flow.trim().eq_ignore_ascii_case("device") {
            "device"
        } else {
            "pkce"
        };
        let secrets = store.get_vault_secrets();
        let _ = self.cancel_auth();
        let cancel_flag = Arc::new(AtomicBool::new(false));

        if norm_prov == "microsoft" {
            let (client_id, _) = resolve_microsoft_client_id(&secrets);
            if client_id.is_empty() {
                return Err(AtlasError::Messaggio(
                    "Client ID Microsoft non configurato. Inseriscilo in Avanzate nella sezione Cloud."
                        .to_string(),
                ));
            }
            if norm_flow == "device" {
                return self
                    .start_microsoft_device_flow(store, client_id, cancel_flag)
                    .await;
            }
            return self.start_microsoft_pkce_flow(store, client_id, cancel_flag);
        }

        let (client_id, client_secret, is_custom) = resolve_google_creds(&secrets, norm_flow);
        if client_id.is_empty() {
            return Err(AtlasError::Messaggio(
                "Client ID Google non configurato. Inseriscilo in Avanzate nella sezione Cloud."
                    .to_string(),
            ));
        }

        if norm_flow == "device" {
            return self
                .start_device_flow(store, client_id, client_secret, cancel_flag)
                .await;
        }

        self.start_pkce_flow(
            store,
            client_id,
            client_secret,
            google_pkce_scopes(is_custom).to_string(),
            cancel_flag,
        )
    }

    /// Compatibilità legacy: avvia il login Google OAuth (`"pkce"` o `"device"`).
    pub async fn start_auth(
        &self,
        store: Arc<MemoriaStore>,
        flow: &str,
    ) -> AtlasResult<GoogleAuthStartResponse> {
        self.start_provider_auth(store, "google", flow).await
    }

    /// Avvia il flusso Google OAuth 2.0 PKCE su porta loopback effimera `127.0.0.1:0`.
    ///
    /// Prepara verifier/challenge `S256` e token `state` anti-CSRF, pubblica lo stato in `auth_state`,
    /// e avvia un task `tokio::spawn` che attende il callback del browser e scambia il codice per i token.
    fn start_pkce_flow(
        &self,
        store: Arc<MemoriaStore>,
        client_id: String,
        client_secret: String,
        scopes: String,
        cancel_flag: Arc<AtomicBool>,
    ) -> AtlasResult<GoogleAuthStartResponse> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| {
            AtlasError::Messaggio(format!("Impossibile aprire porta loopback OAuth: {e}"))
        })?;
        listener.set_nonblocking(true).map_err(|e| {
            AtlasError::Messaggio(format!("Errore configurazione listener OAuth: {e}"))
        })?;
        let port = listener
            .local_addr()
            .map_err(|e| AtlasError::Messaggio(format!("Errore lettura porta OAuth: {e}")))?
            .port();

        let redirect_uri = format!("http://127.0.0.1:{port}/callback");
        let (verifier, challenge) = generate_pkce_pair();
        let expected_state = generate_random_token(16);
        let auth_url = build_google_pkce_auth_url_with_scopes(
            &client_id,
            &redirect_uri,
            &challenge,
            &expected_state,
            &scopes,
        );

        {
            let mut guard = match self.auth_state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard.in_progress = true;
            guard.provider = "google".to_string();
            guard.flow = "pkce".to_string();
            guard.verification_url = auth_url.clone();
            guard.user_code.clear();
            guard.error.clear();
            guard.cancel_flag = Some(Arc::clone(&cancel_flag));
        }

        let svc = self.clone();
        tokio::spawn(async move {
            let outcome = svc
                .complete_pkce_flow(
                    listener,
                    store,
                    client_id,
                    client_secret,
                    redirect_uri,
                    verifier,
                    expected_state,
                    cancel_flag.clone(),
                )
                .await;

            let mut guard = match svc.auth_state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard.in_progress = false;
            guard.cancel_flag = None;
            if let Err(err) = outcome {
                if !cancel_flag.load(Ordering::Relaxed) {
                    guard.error = err.to_string();
                }
            } else {
                guard.provider.clear();
                guard.flow.clear();
                guard.verification_url.clear();
                guard.user_code.clear();
                guard.error.clear();
            }
        });

        Ok(GoogleAuthStartResponse {
            ok: true,
            flow: "pkce".to_string(),
            auth_url,
            verification_url: String::new(),
            user_code: String::new(),
            expires_in: OAUTH_LOOPBACK_TIMEOUT_SECS,
        })
    }

    /// Attende il codice di autorizzazione Google sul listener loopback e lo scambia con `access_token` e `refresh_token`.
    ///
    /// Verifica `state` dentro `wait_for_oauth_callback`, include `code_verifier` (PKCE) e `client_secret`
    /// se presente, recupera l'email utente e salva tutto nel Vault cifrato.
    #[allow(clippy::too_many_arguments)]
    async fn complete_pkce_flow(
        &self,
        listener: TcpListener,
        store: Arc<MemoriaStore>,
        client_id: String,
        client_secret: String,
        redirect_uri: String,
        verifier: String,
        expected_state: String,
        cancel_flag: Arc<AtomicBool>,
    ) -> AtlasResult<()> {
        let code = wait_for_oauth_callback(
            listener,
            "Google",
            &expected_state,
            &cancel_flag,
            Duration::from_secs(OAUTH_LOOPBACK_TIMEOUT_SECS),
        )
        .await?;

        let mut form: Vec<(&str, &str)> = vec![
            ("client_id", &client_id),
            ("code", &code),
            ("code_verifier", &verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", &redirect_uri),
        ];
        if !client_secret.is_empty() {
            form.push(("client_secret", &client_secret));
        }

        let token_res = self
            .http
            .post(GOOGLE_TOKEN_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(encode_form(&form))
            .send()
            .await?;

        let token_data: OAuthTokenResponse = token_res.json().await?;
        if let Some(err) = token_data.error {
            let desc = token_data.error_description.unwrap_or(err);
            return Err(AtlasError::Messaggio(format!(
                "Scambio token Google fallito: {desc}"
            )));
        }

        let access_token = token_data
            .access_token
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                AtlasError::Messaggio("Google non ha restituito access_token.".to_string())
            })?;
        let refresh_token = token_data
            .refresh_token
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                AtlasError::Messaggio(
                    "Google non ha restituito refresh_token. Riprova concedendo tutti i permessi."
                        .to_string(),
                )
            })?;

        let email = self.fetch_google_email(&access_token).await.unwrap_or_default();
        store.update_vault_secrets(|s| {
            s.google_refresh_token = refresh_token;
            s.google_email = email;
            s.google_token_flow = "pkce".to_string();
        })?;
        if store
            .get_meta_value(META_ACTIVE_PROVIDER)
            .unwrap_or_default()
            .trim()
            .is_empty()
        {
            let _ = store.set_meta_value(META_ACTIVE_PROVIDER, "google");
        }

        Ok(())
    }

    /// Avvia il flusso Microsoft Entra ID PKCE su loopback `http://localhost:{port}` (public client senza secret).
    fn start_microsoft_pkce_flow(
        &self,
        store: Arc<MemoriaStore>,
        client_id: String,
        cancel_flag: Arc<AtomicBool>,
    ) -> AtlasResult<GoogleAuthStartResponse> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| {
            AtlasError::Messaggio(format!("Impossibile aprire porta loopback OAuth: {e}"))
        })?;
        listener.set_nonblocking(true).map_err(|e| {
            AtlasError::Messaggio(format!("Errore configurazione listener OAuth: {e}"))
        })?;
        let port = listener
            .local_addr()
            .map_err(|e| AtlasError::Messaggio(format!("Errore lettura porta OAuth: {e}")))?
            .port();

        let redirect_uri = format!("http://localhost:{port}");
        let (verifier, challenge) = generate_pkce_pair();
        let expected_state = generate_random_token(16);
        let auth_url =
            build_microsoft_pkce_auth_url(&client_id, &redirect_uri, &challenge, &expected_state);

        {
            let mut guard = match self.auth_state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard.in_progress = true;
            guard.provider = "microsoft".to_string();
            guard.flow = "pkce".to_string();
            guard.verification_url = auth_url.clone();
            guard.user_code.clear();
            guard.error.clear();
            guard.cancel_flag = Some(Arc::clone(&cancel_flag));
        }

        let svc = self.clone();
        tokio::spawn(async move {
            let outcome = svc
                .complete_microsoft_pkce_flow(
                    listener,
                    store,
                    client_id,
                    redirect_uri,
                    verifier,
                    expected_state,
                    cancel_flag.clone(),
                )
                .await;

            let mut guard = match svc.auth_state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard.in_progress = false;
            guard.cancel_flag = None;
            if let Err(err) = outcome {
                if !cancel_flag.load(Ordering::Relaxed) {
                    guard.error = err.to_string();
                }
            } else {
                guard.provider.clear();
                guard.flow.clear();
                guard.verification_url.clear();
                guard.user_code.clear();
                guard.error.clear();
            }
        });

        Ok(GoogleAuthStartResponse {
            ok: true,
            flow: "pkce".to_string(),
            auth_url,
            verification_url: String::new(),
            user_code: String::new(),
            expires_in: OAUTH_LOOPBACK_TIMEOUT_SECS,
        })
    }

    /// Attende il callback Microsoft loopback, scambia il codice PKCE con i token e salva email + `refresh_token` nel Vault.
    #[allow(clippy::too_many_arguments)]
    async fn complete_microsoft_pkce_flow(
        &self,
        listener: TcpListener,
        store: Arc<MemoriaStore>,
        client_id: String,
        redirect_uri: String,
        verifier: String,
        expected_state: String,
        cancel_flag: Arc<AtomicBool>,
    ) -> AtlasResult<()> {
        let code = wait_for_oauth_callback(
            listener,
            "Microsoft",
            &expected_state,
            &cancel_flag,
            Duration::from_secs(OAUTH_LOOPBACK_TIMEOUT_SECS),
        )
        .await?;

        let form: Vec<(&str, &str)> = vec![
            ("client_id", &client_id),
            ("code", &code),
            ("code_verifier", &verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", &redirect_uri),
            ("scope", MS_SCOPES),
        ];

        let token_res = self
            .http
            .post(MS_TOKEN_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(encode_form(&form))
            .send()
            .await?;

        let token_data: OAuthTokenResponse = token_res.json().await?;
        if let Some(err) = token_data.error {
            let desc = token_data.error_description.unwrap_or(err);
            return Err(AtlasError::Messaggio(format!(
                "Scambio token Microsoft fallito: {desc}"
            )));
        }

        let access_token = token_data
            .access_token
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                AtlasError::Messaggio("Microsoft non ha restituito access_token.".to_string())
            })?;
        let refresh_token = token_data
            .refresh_token
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                AtlasError::Messaggio(
                    "Microsoft non ha restituito refresh_token (verifica permesso offline_access)."
                        .to_string(),
                )
            })?;

        let email = self
            .fetch_microsoft_email(&access_token)
            .await
            .unwrap_or_default();
        store.update_vault_secrets(|s| {
            s.microsoft_refresh_token = refresh_token;
            s.microsoft_email = email;
        })?;
        if store
            .get_meta_value(META_ACTIVE_PROVIDER)
            .unwrap_or_default()
            .trim()
            .is_empty()
        {
            let _ = store.set_meta_value(META_ACTIVE_PROVIDER, "microsoft");
        }

        Ok(())
    }

    /// Avvia il Device Authorization Grant Google (pensato per Smart TV / Fire TV / input limitato).
    async fn start_device_flow(
        &self,
        store: Arc<MemoriaStore>,
        client_id: String,
        client_secret: String,
        cancel_flag: Arc<AtomicBool>,
    ) -> AtlasResult<GoogleAuthStartResponse> {
        let body = encode_form(&[("client_id", &client_id), ("scope", GOOGLE_SCOPES_DEVICE)]);
        let res = self
            .http
            .post(GOOGLE_DEVICE_CODE_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await?;

        let status_code = res.status();
        let data: DeviceCodeResponse = res.json().await.map_err(|e| {
            AtlasError::Messaggio(format!(
                "Risposta non valida dal servizio Google Device Flow ({status_code}): {e}"
            ))
        })?;

        if let Some(err) = data.error {
            let desc = data.error_description.unwrap_or(err);
            return Err(AtlasError::Messaggio(format!(
                "Avvio Device Flow Google rifiutato: {desc}"
            )));
        }

        self.spawn_device_flow_polling(
            store,
            "google",
            GOOGLE_TOKEN_URL,
            client_id,
            client_secret,
            data,
            cancel_flag,
        )
    }

    /// Avvia il Device Authorization Grant Microsoft Entra ID per dispositivi a input limitato.
    async fn start_microsoft_device_flow(
        &self,
        store: Arc<MemoriaStore>,
        client_id: String,
        cancel_flag: Arc<AtomicBool>,
    ) -> AtlasResult<GoogleAuthStartResponse> {
        let body = encode_form(&[("client_id", &client_id), ("scope", MS_SCOPES)]);
        let res = self
            .http
            .post(MS_DEVICE_CODE_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await?;

        let status_code = res.status();
        let data: DeviceCodeResponse = res.json().await.map_err(|e| {
            AtlasError::Messaggio(format!(
                "Risposta non valida dal servizio Microsoft Device Flow ({status_code}): {e}"
            ))
        })?;

        if let Some(err) = data.error {
            let desc = data.error_description.unwrap_or(err);
            return Err(AtlasError::Messaggio(format!(
                "Avvio Device Flow Microsoft rifiutato: {desc}"
            )));
        }

        self.spawn_device_flow_polling(
            store,
            "microsoft",
            MS_TOKEN_URL,
            client_id,
            String::new(),
            data,
            cancel_flag,
        )
    }

    /// Aggiorna `auth_state` con `verification_url` / `user_code` e lancia il polling del token in background.
    ///
    /// Impone un intervallo minimo di 3 secondi tra tentativi anche qualora il server restituisca un valore inferiore.
    #[allow(clippy::too_many_arguments)]
    fn spawn_device_flow_polling(
        &self,
        store: Arc<MemoriaStore>,
        provider: &'static str,
        token_url: &'static str,
        client_id: String,
        client_secret: String,
        data: DeviceCodeResponse,
        cancel_flag: Arc<AtomicBool>,
    ) -> AtlasResult<GoogleAuthStartResponse> {
        let expires_in = data.expires_in.unwrap_or(600);
        let interval_secs = data.interval.unwrap_or(5).max(3);
        let verification_url = data.verification_url.clone();
        let user_code = data.user_code.clone();
        let device_code = data.device_code.clone();

        {
            let mut guard = match self.auth_state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard.in_progress = true;
            guard.provider = provider.to_string();
            guard.flow = "device".to_string();
            guard.verification_url = verification_url.clone();
            guard.user_code = user_code.clone();
            guard.error.clear();
            guard.cancel_flag = Some(Arc::clone(&cancel_flag));
        }

        let svc = self.clone();
        tokio::spawn(async move {
            let outcome = svc
                .poll_device_token(
                    store,
                    provider,
                    token_url,
                    client_id,
                    client_secret,
                    device_code,
                    expires_in,
                    interval_secs,
                    cancel_flag.clone(),
                )
                .await;

            let mut guard = match svc.auth_state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard.in_progress = false;
            guard.cancel_flag = None;
            if let Err(err) = outcome {
                if !cancel_flag.load(Ordering::Relaxed) {
                    guard.error = err.to_string();
                }
            } else {
                guard.provider.clear();
                guard.flow.clear();
                guard.verification_url.clear();
                guard.user_code.clear();
                guard.error.clear();
            }
        });

        Ok(GoogleAuthStartResponse {
            ok: true,
            flow: "device".to_string(),
            auth_url: verification_url.clone(),
            verification_url,
            user_code,
            expires_in,
        })
    }

    /// Esegue il polling RFC 8628 dell'endpoint token fino a concessione, rifiuto, scadenza o annullamento.
    ///
    /// - Divide l'attesa in step da 250 ms per reagire prontamente a `cancel_flag`.
    /// - Su `"authorization_pending"` continua senza errori; su `"slow_down"` incrementa l'intervallo di +5 s (max 30 s).
    #[allow(clippy::too_many_arguments)]
    async fn poll_device_token(
        &self,
        store: Arc<MemoriaStore>,
        provider: &str,
        token_url: &str,
        client_id: String,
        client_secret: String,
        device_code: String,
        expires_in: u64,
        mut interval_secs: u64,
        cancel_flag: Arc<AtomicBool>,
    ) -> AtlasResult<()> {
        let deadline = Instant::now() + Duration::from_secs(expires_in);
        let grant = "urn:ietf:params:oauth:grant-type:device_code";
        let provider_label = if provider == "microsoft" {
            "Microsoft"
        } else {
            "Google"
        };

        while Instant::now() < deadline {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(AtlasError::Messaggio(
                    "Autenticazione annullata dall'utente.".to_string(),
                ));
            }

            // Attesa spezzata in tick da 250 ms per rendere reattivo l'annullamento utente.
            let wait = Duration::from_secs(interval_secs);
            let step = Duration::from_millis(250);
            let mut elapsed = Duration::ZERO;
            while elapsed < wait {
                if cancel_flag.load(Ordering::Relaxed) {
                    return Err(AtlasError::Messaggio(
                        "Autenticazione annullata dall'utente.".to_string(),
                    ));
                }
                tokio::time::sleep(step).await;
                elapsed += step;
            }

            let mut form: Vec<(&str, &str)> = vec![
                ("client_id", &client_id),
                ("device_code", &device_code),
                ("grant_type", grant),
            ];
            if !client_secret.is_empty() {
                form.push(("client_secret", &client_secret));
            }

            let res = self
                .http
                .post(token_url)
                .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(encode_form(&form))
                .send()
                .await?;

            let data: OAuthTokenResponse = res.json().await?;
            match data.error.as_deref() {
                None => {
                    let access_token = data
                        .access_token
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| {
                            AtlasError::Messaggio(format!(
                                "{provider_label} non ha restituito access_token."
                            ))
                        })?;
                    let refresh_token = data
                        .refresh_token
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| {
                            AtlasError::Messaggio(format!(
                                "{provider_label} non ha restituito refresh_token."
                            ))
                        })?;

                    if provider == "microsoft" {
                        let email = self
                            .fetch_microsoft_email(&access_token)
                            .await
                            .unwrap_or_default();
                        store.update_vault_secrets(|s| {
                            s.microsoft_refresh_token = refresh_token;
                            s.microsoft_email = email;
                        })?;
                    } else {
                        let email = self.fetch_google_email(&access_token).await.unwrap_or_default();
                        store.update_vault_secrets(|s| {
                            s.google_refresh_token = refresh_token;
                            s.google_email = email;
                            s.google_token_flow = "device".to_string();
                        })?;
                    }
                    if store
                        .get_meta_value(META_ACTIVE_PROVIDER)
                        .unwrap_or_default()
                        .trim()
                        .is_empty()
                    {
                        let _ = store.set_meta_value(META_ACTIVE_PROVIDER, provider);
                    }
                    return Ok(());
                }
                Some("authorization_pending") => continue,
                Some("slow_down") => {
                    // Backoff richiesto da RFC 8628: +5 secondi con tetto massimo a 30 s.
                    interval_secs = (interval_secs + 5).min(30);
                    continue;
                }
                Some("access_denied") | Some("declined") => {
                    return Err(AtlasError::Messaggio(format!(
                        "Autorizzazione rifiutata sull'account {provider_label}."
                    )));
                }
                Some("expired_token") => {
                    return Err(AtlasError::Messaggio(
                        "Codice scaduto: avvia nuovamente il collegamento.".to_string(),
                    ));
                }
                Some(other) => {
                    let desc = data.error_description.unwrap_or_else(|| other.to_string());
                    return Err(AtlasError::Messaggio(format!(
                        "Errore {provider_label} OAuth: {desc}"
                    )));
                }
            }
        }

        Err(AtlasError::Messaggio(format!(
            "Tempo scaduto per completare il codice dispositivo {provider_label}."
        )))
    }

    /// Recupera l'indirizzo email dell'account Google tramite endpoint UserInfo v2.
    async fn fetch_google_email(&self, access_token: &str) -> AtlasResult<String> {
        let res = self
            .http
            .get(GOOGLE_USERINFO_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .bearer_auth(access_token)
            .send()
            .await?;
        let val: Value = res.json().await?;
        Ok(val
            .get("email")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim()
            .to_string())
    }

    /// Recupera email (`mail`) o UPN (`userPrincipalName`) del profilo Microsoft Graph `/me`.
    async fn fetch_microsoft_email(&self, access_token: &str) -> AtlasResult<String> {
        let res = self
            .http
            .get(MS_ME_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .bearer_auth(access_token)
            .send()
            .await?;
        let val: Value = res.json().await?;
        let mail = val
            .get("mail")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                val.get("userPrincipalName")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_default();
        Ok(mail.to_string())
    }

    /// Scambia il `refresh_token` Google del Vault con un nuovo `access_token` a breve durata.
    ///
    /// Traduce `invalid_grant` in un messaggio azionabile per l'utente (sessione revocata o scaduta).
    async fn exchange_refresh_token(&self, secrets: &VaultSecrets) -> AtlasResult<String> {
        let (client_id, client_secret, _) = resolve_google_creds(secrets, &secrets.google_token_flow);
        let refresh_token = secrets.google_refresh_token.trim();
        if client_id.is_empty() || refresh_token.is_empty() {
            return Err(AtlasError::Messaggio(
                "Account Google non collegato. Esegui prima Accedi con Google.".to_string(),
            ));
        }

        let mut form: Vec<(&str, &str)> = vec![
            ("client_id", &client_id),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ];
        if !client_secret.trim().is_empty() {
            form.push(("client_secret", client_secret.trim()));
        }

        let res = self
            .http
            .post(GOOGLE_TOKEN_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(encode_form(&form))
            .send()
            .await?;

        let data: OAuthTokenResponse = res.json().await?;
        if let Some(err) = data.error {
            let desc = data.error_description.unwrap_or(err.clone());
            if err == "invalid_grant" {
                return Err(AtlasError::Messaggio(
                    "Sessione Google revocata o scaduta: disconnetti e ricollega Google."
                        .to_string(),
                ));
            }
            return Err(AtlasError::Messaggio(format!(
                "Rinnovo token Google fallito: {desc}"
            )));
        }

        data.access_token
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| AtlasError::Messaggio("Token di accesso Google mancante.".to_string()))
    }

    /// Scambia il `refresh_token` Microsoft con un nuovo `access_token` e l'eventuale `refresh_token` ruotato.
    async fn exchange_microsoft_refresh_token(
        &self,
        secrets: &VaultSecrets,
    ) -> AtlasResult<(String, Option<String>)> {
        let (client_id, _) = resolve_microsoft_client_id(secrets);
        let refresh_token = secrets.microsoft_refresh_token.trim();
        if client_id.is_empty() || refresh_token.is_empty() {
            return Err(AtlasError::Messaggio(
                "Account Microsoft non collegato. Esegui prima Accedi con Microsoft.".to_string(),
            ));
        }

        let form: Vec<(&str, &str)> = vec![
            ("client_id", &client_id),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
            ("scope", MS_SCOPES),
        ];

        let res = self
            .http
            .post(MS_TOKEN_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(encode_form(&form))
            .send()
            .await?;

        let data: OAuthTokenResponse = res.json().await?;
        if let Some(err) = data.error {
            let desc = data.error_description.unwrap_or(err.clone());
            if err == "invalid_grant" {
                return Err(AtlasError::Messaggio(
                    "Sessione Microsoft revocata o scaduta: disconnetti e ricollega Microsoft."
                        .to_string(),
                ));
            }
            return Err(AtlasError::Messaggio(format!(
                "Rinnovo token Microsoft fallito: {desc}"
            )));
        }

        let access = data
            .access_token
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                AtlasError::Messaggio("Token di accesso Microsoft mancante.".to_string())
            })?;
        let rotated = data.refresh_token.filter(|s| !s.trim().is_empty());
        Ok((access, rotated))
    }

    /// Converte gli errori HTTP di Google Drive v3 (401/403/API message) in diagnostica italiana chiara per l'UI.
    fn format_google_drive_error(
        &self,
        status: reqwest::StatusCode,
        body: &str,
        operazione: &str,
    ) -> String {
        let low = body.to_lowercase();
        let api_msg = serde_json::from_str::<Value>(body)
            .ok()
            .and_then(|v| v.get("error")?.get("message")?.as_str().map(str::to_string))
            .unwrap_or_default();
        if status.as_u16() == 401 || low.contains("invalid_grant") {
            return format!(
                "Sessione Google scaduta ({operazione}): disconnetti e ricollega Google."
            );
        }
        if status.as_u16() == 403 && (low.contains("accessnotconfigured") || low.contains("has not been used in project")) {
            return "Google Drive API non abilitata sul progetto Google Cloud Console.".to_string();
        }
        if status.as_u16() == 403 && (low.contains("insufficient") || low.contains("scope") || low.contains("permission")) {
            return "Permesso Google Drive appDataFolder mancante: disconnetti e ricollega Google spuntando tutte le caselle nella schermata di consenso.".to_string();
        }
        if !api_msg.is_empty() {
            return format!("Errore Google Drive ({operazione}, HTTP {}): {api_msg}", status.as_u16());
        }
        format!("Errore Google Drive ({operazione}, HTTP {}).", status.as_u16())
    }

    /// Cerca il file snapshot `atlas-sync-v1.atlasbak` nello spazio riservato `appDataFolder` di Google Drive.
    async fn find_drive_backup_file(&self, access_token: &str) -> AtlasResult<Option<String>> {
        let q = format!("name='{DRIVE_SYNC_FILENAME}' and trashed=false");
        let url = format!(
            "{GOOGLE_DRIVE_FILES_URL}?spaces=appDataFolder&q={}&fields=files(id,name,modifiedTime)&pageSize=1",
            urlencoding::encode(&q)
        );
        let res = self
            .http
            .get(&url)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .bearer_auth(access_token)
            .send()
            .await?;

        if !res.status().is_success() {
            let code = res.status();
            let text = res.text().await.unwrap_or_default();
            return Err(AtlasError::Messaggio(
                self.format_google_drive_error(code, &text, "lettura appDataFolder"),
            ));
        }

        let list: GoogleDriveFileList = res.json().await?;
        Ok(list
            .files
            .unwrap_or_default()
            .into_iter()
            .next()
            .map(|f| f.id))
    }

    /// Scarica il contenuto testuale (`.atlasbak`) di un file Google Drive tramite `alt=media`.
    async fn download_drive_file(&self, access_token: &str, file_id: &str) -> AtlasResult<String> {
        let url = format!("{GOOGLE_DRIVE_FILES_URL}/{file_id}?alt=media");
        let res = self
            .http
            .get(&url)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .bearer_auth(access_token)
            .send()
            .await?;

        if !res.status().is_success() {
            let code = res.status();
            let text = res.text().await.unwrap_or_default();
            return Err(AtlasError::Messaggio(
                self.format_google_drive_error(code, &text, "download snapshot"),
            ));
        }
        Ok(res.text().await?)
    }

    /// Crea (`POST`) o aggiorna (`PATCH`) lo snapshot `atlas-sync-v1.atlasbak` in `appDataFolder` via `multipart/related`.
    async fn upload_drive_file(
        &self,
        access_token: &str,
        existing_file_id: Option<&str>,
        content: &str,
    ) -> AtlasResult<()> {
        let boundary = format!("atlas_sync_{}", generate_random_token(12));
        let (url, is_patch, metadata) = match existing_file_id {
            Some(id) => (
                format!("{GOOGLE_DRIVE_UPLOAD_URL}/{id}?uploadType=multipart&fields=id"),
                true,
                json!({ "name": DRIVE_SYNC_FILENAME }).to_string(),
            ),
            None => (
                format!("{GOOGLE_DRIVE_UPLOAD_URL}?uploadType=multipart&fields=id"),
                false,
                json!({ "name": DRIVE_SYNC_FILENAME, "parents": ["appDataFolder"] }).to_string(),
            ),
        };

        let body = build_drive_multipart_body(&boundary, &metadata, content);
        let content_type = format!("multipart/related; boundary={boundary}");
        let req = if is_patch {
            self.http.patch(&url)
        } else {
            self.http.post(&url)
        };

        let res = req
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .bearer_auth(access_token)
            .header("Content-Type", content_type)
            .body(body)
            .send()
            .await?;

        if !res.status().is_success() {
            let code = res.status();
            let text = res.text().await.unwrap_or_default();
            return Err(AtlasError::Messaggio(
                self.format_google_drive_error(code, &text, "caricamento snapshot"),
            ));
        }
        Ok(())
    }

    /// Scarica `atlas-sync-v1.atlasbak` da OneDrive `AppFolder`; restituisce `Ok(None)` in caso di HTTP 404.
    async fn download_onedrive_file(&self, access_token: &str) -> AtlasResult<Option<String>> {
        let res = self
            .http
            .get(MS_ONEDRIVE_SYNC_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .bearer_auth(access_token)
            .send()
            .await?;

        if res.status().as_u16() == 404 {
            return Ok(None);
        }
        if !res.status().is_success() {
            let code = res.status();
            let text = res.text().await.unwrap_or_default();
            return Err(AtlasError::Messaggio(format!(
                "Errore lettura OneDrive AppFolder ({code}): {text}"
            )));
        }
        Ok(Some(res.text().await?))
    }

    /// Carica o sovrascrive (`PUT`) lo snapshot `.atlasbak` nello spazio riservato `AppFolder` di OneDrive.
    async fn upload_onedrive_file(&self, access_token: &str, content: &str) -> AtlasResult<()> {
        let res = self
            .http
            .put(MS_ONEDRIVE_SYNC_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .bearer_auth(access_token)
            .header("Content-Type", "application/json; charset=UTF-8")
            .body(content.to_string())
            .send()
            .await?;

        if !res.status().is_success() {
            let code = res.status();
            let text = res.text().await.unwrap_or_default();
            return Err(AtlasError::Messaggio(format!(
                "Errore caricamento snapshot su OneDrive ({code}): {text}"
            )));
        }
        Ok(())
    }

    /// Esegue `sync`, `push` o `pull` sul provider scelto (`"google"` o `"microsoft"`) con contesto desktop predefinito.
    pub async fn sync_provider(
        &self,
        store: &MemoriaStore,
        provider: &str,
        action: &str,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<CloudSyncActionResponse> {
        let (res, _) = self
            .sync_provider_with_context(
                store,
                provider,
                action,
                passphrase,
                include_keys,
                "desktop",
                "",
            )
            .await?;
        Ok(res)
    }

    /// Esegue `sync`, `push` o `pull` includendo il profilo dispositivo per continuità e handoff cross-device.
    ///
    /// - **Risoluzione passphrase**: usa il parametro esplicito se fornito, altrimenti la
    ///   `cloud_sync_passphrase` salvata nel Vault locale. Se `include_keys == true`, esige >= 8 caratteri.
    /// - **Merge & Handoff**: per `"pull"` e `"sync"`, importa lo snapshot remoto in modalità `merge`
    ///   (con tombstones) e valuta se la sua `active_session` va proposta come banner handoff.
    /// - **Anti-clobbering**: prima dell'upload (`"sync"` o `"push"`), se la sessione attiva remota
    ///   appartiene a un altro dispositivo ed è più recente (o quella locale è vuota), conserva la
    ///   `active_session` remota nel pacchetto caricato anziché sovrascriverla.
    /// - **Ritorno**: `(CloudSyncActionResponse, handoff_detected)`.
    #[allow(clippy::too_many_arguments)]
    pub async fn sync_provider_with_context(
        &self,
        store: &MemoriaStore,
        provider: &str,
        action: &str,
        passphrase: Option<&str>,
        include_keys: bool,
        device_kind: &str,
        device_label: &str,
    ) -> AtlasResult<(CloudSyncActionResponse, bool)> {
        let norm_prov = normalize_cloud_provider(provider)?;
        let norm_action = match action.trim().to_lowercase().as_str() {
            "push" => "push",
            "pull" => "pull",
            _ => "sync",
        };
        let is_ms = norm_prov == "microsoft";
        let cloud_label = if is_ms { "OneDrive" } else { "Google Drive" };

        let secrets = store.get_vault_secrets();
        let saved_pass = secrets.cloud_sync_passphrase.trim().to_string();
        let clean_pass_owned: Option<String> = passphrase
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| (!saved_pass.is_empty()).then_some(saved_pass));
        let clean_pass = clean_pass_owned.as_deref();
        if include_keys && clean_pass.map(|p| p.chars().count()).unwrap_or(0) < 8 {
            return Err(AtlasError::Messaggio(format!(
                "Per sincronizzare le chiavi API su {cloud_label} inserisci una passphrase E2EE di almeno 8 caratteri."
            )));
        }

        let access_token = if is_ms {
            self.get_microsoft_access_token(store).await?
        } else {
            self.get_access_token(store).await?
        };

        let drive_remote_id = if is_ms {
            None
        } else {
            self.find_drive_backup_file(&access_token).await?
        };

        let mut facts_imported = 0usize;
        let mut chats_imported = 0usize;
        let mut keys_imported = 0usize;

        let remote_raw: Option<String> = match norm_action {
            "pull" => {
                let raw = if is_ms {
                    self.download_onedrive_file(&access_token).await?
                } else if let Some(id) = drive_remote_id.as_deref() {
                    Some(self.download_drive_file(&access_token, id).await?)
                } else {
                    None
                };
                if raw.is_none() {
                    return Err(AtlasError::Messaggio(format!(
                        "Nessun backup trovato su {cloud_label} (AppFolder)."
                    )));
                }
                raw
            }
            "sync" => {
                if is_ms {
                    self.download_onedrive_file(&access_token).await?
                } else if let Some(id) = drive_remote_id.as_deref() {
                    Some(self.download_drive_file(&access_token, id).await?)
                } else {
                    None
                }
            }
            _ => None,
        };

        let had_remote = remote_raw.is_some();
        let mut remote_session: Option<ActiveSessionSnapshot> = None;
        let mut handoff_detected = false;
        if let Some(raw) = remote_raw {
            let (imp, maybe_sess) =
                store.import_backup_with_session(&raw, clean_pass, "merge", true)?;
            facts_imported = imp.facts_imported;
            chats_imported = imp.chats_imported;
            keys_imported = imp.keys_imported;
            if let Some(ref rem_sess) = maybe_sess {
                if store.evaluate_and_store_handoff(rem_sess, norm_prov) {
                    handoff_detected = true;
                }
            }
            remote_session = maybe_sess;
        }

        let summary = match norm_action {
            "pull" => {
                if facts_imported == 0 && chats_imported == 0 && keys_imported == 0 {
                    format!(
                        "Scaricato da {cloud_label}: nessuna novità (archivio locale già allineato)."
                    )
                } else {
                    format!(
                        "Scaricato da {cloud_label}: +{facts_imported} appunti, +{chats_imported} chat, +{keys_imported} chiavi."
                    )
                }
            }
            _ => {
                // Guardia anti-clobbering: preserva `active_session` remota se proviene da un altro
                // dispositivo ed è più recente della sessione locale (o se quella locale è vuota).
                let local_session = store.build_local_active_session(device_kind, device_label);
                let local_dev = store.get_or_create_device_id();
                let preserve_remote = match (&remote_session, &local_session) {
                    (Some(rem), None) => rem.device_id.trim() != local_dev.trim(),
                    (Some(rem), Some(loc)) => {
                        rem.device_id.trim() != loc.device_id.trim()
                            && rem.updated_at.trim() > loc.updated_at.trim()
                    }
                    _ => false,
                };
                let session_to_upload = if preserve_remote {
                    remote_session.as_ref()
                } else {
                    local_session.as_ref()
                };
                let exported =
                    store.export_backup_with_session(clean_pass, include_keys, session_to_upload)?;
                if is_ms {
                    self.upload_onedrive_file(&access_token, &exported.content)
                        .await?;
                } else {
                    self.upload_drive_file(
                        &access_token,
                        drive_remote_id.as_deref(),
                        &exported.content,
                    )
                    .await?;
                }

                let mem_after = store.carica();
                let cloud_chats = mem_after.chat_salvate.len();
                let cloud_facts = mem_after.fatti.len();
                let cloud_active_msgs = session_to_upload.map(|s| s.conversazione.len()).unwrap_or(0);
                let cloud_keys = if exported.includes_keys {
                    store.storage_status().protected_keys_count
                } else {
                    0
                };
                let kb = (exported.content.len() as f64) / 1024.0;
                let enc = if exported.encrypted { "E2EE" } else { "non cifrato" };
                let inventory = format!(
                    "Sul cloud: {cloud_chats} chat, {cloud_facts} appunti, {cloud_active_msgs} msg attivi, {cloud_keys} chiavi"
                );

                if norm_action == "push" {
                    format!("Caricato su {cloud_label} ({enc}, {kb:.1} KB) · {inventory}.")
                } else if !had_remote {
                    format!("Primo snapshot su {cloud_label} ({enc}, {kb:.1} KB) · {inventory}.")
                } else if facts_imported > 0 || chats_imported > 0 || keys_imported > 0 {
                    format!(
                        "Sync {cloud_label} ({enc}, {kb:.1} KB) · Uniti dal cloud: +{facts_imported} appunti, +{chats_imported} chat, +{keys_imported} chiavi · {inventory}."
                    )
                } else {
                    format!(
                        "Sync {cloud_label} ({enc}, {kb:.1} KB) · Già allineato · {inventory}."
                    )
                }
            }
        };

        let synced_at = Local::now().format("%d/%m/%Y %H:%M").to_string();
        if is_ms {
            store.set_meta_value(META_MS_LAST_SYNC_AT, &synced_at)?;
            store.set_meta_value(META_MS_LAST_SYNC_SUMMARY, &summary)?;
            store.set_meta_value(META_ACTIVE_PROVIDER, "microsoft")?;
        } else {
            store.set_meta_value(META_LAST_SYNC_AT, &synced_at)?;
            store.set_meta_value(META_LAST_SYNC_SUMMARY, &summary)?;
            store.set_meta_value(META_ACTIVE_PROVIDER, "google")?;
        }
        Self::append_sync_history(store, cloud_label, norm_action, true, &summary);

        Ok((
            CloudSyncActionResponse {
                ok: true,
                action: norm_action.to_string(),
                message: summary,
                synced_at,
                facts_imported,
                chats_imported,
                keys_imported,
            },
            handoff_detected,
        ))
    }

    /// Esegue un ciclo sicuro di auto-sync E2EE (`startup`, `check`, `push` o `shutdown`).
    ///
    /// - **Guardie preliminari**: salta in sicurezza (restituendo `skipped: true`) se la batteria
    ///   è scarica (<= 20%, tranne `startup`/`push`), se c'è un login OAuth in corso, se l'auto-sync
    ///   è disattivato, se manca la passphrase E2EE nel Vault, se nessun provider è connesso o se
    ///   un'altra sincronizzazione detiene già il lock atomico `sync_in_flight`.
    /// - **Backup giornaliero**: se è configurata `daily_backup_hour`, l'ora corrente l'ha raggiunta
    ///   e non risulta già eseguito oggi (`META_AUTO_SYNC_DAILY_LAST_DATE`), promuove `"pull"` a `"sync"`.
    pub async fn run_auto_sync(
        &self,
        store: &MemoriaStore,
        reason: &str,
        device_kind: &str,
        device_label: &str,
        low_battery: bool,
    ) -> AutoSyncResponse {
        let trimmed = reason.trim().to_ascii_lowercase();
        let norm_reason = if matches!(trimmed.as_str(), "push" | "shutdown") {
            "push"
        } else {
            "check"
        };
        let pause_low_batt = Self::read_meta_bool_default_true(store, META_AUTO_SYNC_PAUSE_LOW_BATT);
        if pause_low_batt && low_battery && norm_reason == "check" && trimmed != "startup" {
            return AutoSyncResponse {
                ok: true,
                skipped: true,
                reason: "In pausa per batteria scarica (<= 20%)".to_string(),
                providers_synced: Vec::new(),
                facts_imported: 0,
                chats_imported: 0,
                keys_imported: 0,
                handoff_detected: false,
                continuity: self.get_continuity_state(store, device_kind, device_label),
            };
        }

        let status = self.get_status(store);
        if status.auth_in_progress {
            return AutoSyncResponse {
                ok: true,
                skipped: true,
                reason: "Autenticazione OAuth in corso".to_string(),
                providers_synced: Vec::new(),
                facts_imported: 0,
                chats_imported: 0,
                keys_imported: 0,
                handoff_detected: false,
                continuity: self.get_continuity_state(store, device_kind, device_label),
            };
        }
        if !status.auto_sync_enabled {
            return AutoSyncResponse {
                ok: true,
                skipped: true,
                reason: "Auto-sync disattivato nelle impostazioni".to_string(),
                providers_synced: Vec::new(),
                facts_imported: 0,
                chats_imported: 0,
                keys_imported: 0,
                handoff_detected: false,
                continuity: self.get_continuity_state(store, device_kind, device_label),
            };
        }
        if !status.has_saved_passphrase {
            return AutoSyncResponse {
                ok: true,
                skipped: true,
                reason: "Passphrase E2EE non salvata nel Vault locale".to_string(),
                providers_synced: Vec::new(),
                facts_imported: 0,
                chats_imported: 0,
                keys_imported: 0,
                handoff_detected: false,
                continuity: self.get_continuity_state(store, device_kind, device_label),
            };
        }

        let targets = resolve_auto_sync_targets(
            &status.auto_sync_provider,
            &status.active_provider,
            status.connected,
            status.microsoft_connected,
        );
        if targets.is_empty() {
            return AutoSyncResponse {
                ok: true,
                skipped: true,
                reason: "Nessun provider cloud connesso".to_string(),
                providers_synced: Vec::new(),
                facts_imported: 0,
                chats_imported: 0,
                keys_imported: 0,
                handoff_detected: false,
                continuity: self.get_continuity_state(store, device_kind, device_label),
            };
        }

        // Semaforo atomico anti-sovrapposizione: rilascio garantito all'uscita via `SyncInFlightGuard`.
        if self
            .sync_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return AutoSyncResponse {
                ok: true,
                skipped: true,
                reason: "Sincronizzazione già in corso".to_string(),
                providers_synced: Vec::new(),
                facts_imported: 0,
                chats_imported: 0,
                keys_imported: 0,
                handoff_detected: false,
                continuity: self.get_continuity_state(store, device_kind, device_label),
            };
        }
        let _guard = SyncInFlightGuard(&self.sync_in_flight);

        // Calcola se il backup giornaliero completo (bidirezionale `"sync"`) è scaduto per la data odierna.
        let daily_hour = Self::read_daily_backup_hour(store);
        let today_iso = Local::now().format("%Y-%m-%d").to_string();
        let current_hour = Local::now().format("%H").to_string().parse::<u8>().unwrap_or(0);
        let daily_due = daily_hour
            .map(|h| {
                current_hour >= h
                    && store
                        .get_meta_value(META_AUTO_SYNC_DAILY_LAST_DATE)
                        .unwrap_or_default()
                        != today_iso
            })
            .unwrap_or(false);

        let action = if norm_reason == "push" || daily_due {
            "sync"
        } else {
            "pull"
        };
        let include_keys = status.saved_include_keys;
        let mut providers_synced = Vec::new();
        let mut facts_imported = 0usize;
        let mut chats_imported = 0usize;
        let mut keys_imported = 0usize;
        let mut handoff_detected = false;
        let mut errors: Vec<String> = Vec::new();

        for prov in targets {
            match self
                .sync_provider_with_context(
                    store,
                    prov,
                    action,
                    None,
                    include_keys,
                    device_kind,
                    device_label,
                )
                .await
            {
                Ok((res, handoff)) => {
                    providers_synced.push(prov.to_string());
                    facts_imported += res.facts_imported;
                    chats_imported += res.chats_imported;
                    keys_imported += res.keys_imported;
                    if handoff {
                        handoff_detected = true;
                    }
                }
                Err(err) => {
                    let msg = err.to_string();
                    if norm_reason == "check" && msg.contains("Nessun backup trovato su") {
                        providers_synced.push(prov.to_string());
                    } else {
                        Self::append_sync_history(
                            store,
                            if prov == "microsoft" { "OneDrive" } else { "Google Drive" },
                            action,
                            false,
                            &msg,
                        );
                        errors.push(format!("{prov}: {msg}"));
                    }
                }
            }
        }

        let now_str = Local::now().format("%d/%m/%Y %H:%M").to_string();
        if !providers_synced.is_empty() {
            let _ = store.set_meta_value(META_LAST_AUTO_SYNC_AT, &now_str);
            if daily_due && errors.is_empty() {
                let _ = store.set_meta_value(META_AUTO_SYNC_DAILY_LAST_DATE, &today_iso);
            }
        }
        if errors.is_empty() {
            let _ = store.delete_meta_value(META_LAST_AUTO_SYNC_ERROR);
        } else {
            let _ = store.set_meta_value(META_LAST_AUTO_SYNC_ERROR, &errors.join(" | "));
        }

        let continuity = self.get_continuity_state(store, device_kind, device_label);
        AutoSyncResponse {
            ok: errors.is_empty(),
            skipped: false,
            reason: if errors.is_empty() {
                norm_reason.to_string()
            } else {
                errors.join(" | ")
            },
            providers_synced,
            facts_imported,
            chats_imported,
            keys_imported,
            handoff_detected,
            continuity,
        }
    }

    /// Compatibilità legacy: esegue `sync`, `push` o `pull` su Google Drive (`appDataFolder`).
    pub async fn sync_drive(
        &self,
        store: &MemoriaStore,
        action: &str,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<CloudSyncActionResponse> {
        self.sync_provider(store, "google", action, passphrase, include_keys)
            .await
    }
}

/// Attende in modo non bloccante la richiesta HTTP di redirect OAuth sul listener loopback locale.
///
/// - Ignora richieste accessorie a `/favicon.ico` rispondendo `404`.
/// - Verifica rigorosamente che `state` nella query corrisponda a `expected_state` (protezione CSRF).
/// - Controlla `cancel_flag` e la scadenza `timeout` facendo polling ogni 120 ms su `WouldBlock`.
/// - Restituisce il parametro `code` da scambiare con i token OAuth.
async fn wait_for_oauth_callback(
    listener: TcpListener,
    provider_label: &str,
    expected_state: &str,
    cancel_flag: &AtomicBool,
    timeout: Duration,
) -> AtlasResult<String> {
    let deadline = Instant::now() + timeout;

    while Instant::now() < deadline {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(AtlasError::Messaggio(
                "Autenticazione annullata dall'utente.".to_string(),
            ));
        }

        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let target = first_line.split_whitespace().nth(1).unwrap_or("/");

                if target.starts_with("/favicon.ico") {
                    send_http_response(&mut stream, "404 Not Found", "");
                    continue;
                }

                let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
                if let Some(err) = extract_query_param(query, "error") {
                    let msg = format!(
                        "Accesso {provider_label} negato ({err}). Puoi chiudere questa scheda."
                    );
                    send_http_response(
                        &mut stream,
                        "400 Bad Request",
                        &callback_html_page(false, provider_label, &msg),
                    );
                    return Err(AtlasError::Messaggio(format!(
                        "{provider_label} OAuth negato: {err}"
                    )));
                }

                let state = extract_query_param(query, "state").unwrap_or_default();
                let code = extract_query_param(query, "code").unwrap_or_default();
                if code.is_empty() || state != expected_state {
                    let msg = "Parametri OAuth mancanti o state non valido.";
                    send_http_response(
                        &mut stream,
                        "400 Bad Request",
                        &callback_html_page(false, provider_label, msg),
                    );
                    return Err(AtlasError::Messaggio(msg.to_string()));
                }

                let ok_html = callback_html_page(
                    true,
                    provider_label,
                    &format!(
                        "Collegamento con {provider_label} completato! Puoi chiudere questa finestra e tornare su ATLAS."
                    ),
                );
                send_http_response(&mut stream, "200 OK", &ok_html);
                return Ok(code);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                tokio::time::sleep(Duration::from_millis(120)).await;
            }
            Err(err) => {
                return Err(AtlasError::Messaggio(format!(
                    "Errore socket loopback OAuth: {err}"
                )));
            }
        }
    }

    Err(AtlasError::Messaggio(format!(
        "Tempo scaduto in attesa del login {provider_label} dal browser."
    )))
}

// ============================================================================
// 5. Unit Test CloudSync (PKCE, Multipart Drive, Strada A / Microsoft & Vault)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use uuid::Uuid;

    /// Crea una directory temporanea univoca per isolare ogni test `CloudSyncService`.
    fn temp_cloud_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_cloud_test_{}", Uuid::new_v4()))
    }

    /// Verifica la conformità di `pkce_challenge_s256` al vettore ufficiale RFC 7636 Appendice B.
    #[test]
    fn test_pkce_s256_rfc7636_vector() {
        // Vettore ufficiale RFC 7636 Appendice B
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(pkce_challenge_s256(verifier), expected);

        let (gen_v, gen_c) = generate_pkce_pair();
        assert_eq!(gen_v.len(), 43);
        assert_eq!(pkce_challenge_s256(&gen_v), gen_c);
    }

    /// Verifica costruzione URL PKCE Google (Strada A) e payload `multipart/related` per Drive v3.
    #[test]
    fn test_build_google_auth_url_e_multipart_drive() {
        let url = build_pkce_auth_url(
            "12345-test.apps.googleusercontent.com",
            "http://127.0.0.1:49152/callback",
            "CHALLENGE_XYZ",
            "STATE_123",
        );
        assert!(url.starts_with(GOOGLE_AUTH_URL));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("access_type=offline"));
        assert!(url.contains("drive.appdata"));
        assert!(url.contains("calendar.events"));
        assert!(url.contains("tasks"));
        assert!(!url.contains("gmail."));
        assert!(url.contains("state=STATE_123"));

        let body_bytes = build_drive_multipart_body(
            "b123",
            r#"{"name":"atlas-sync-v1.atlasbak","parents":["appDataFolder"]}"#,
            r#"{"version":1}"#,
        );
        let body = String::from_utf8(body_bytes).expect("utf8 valido");
        assert!(body.contains("--b123\r\nContent-Type: application/json; charset=UTF-8"));
        assert!(body.contains("appDataFolder"));
        assert!(body.contains(r#"{"version":1}"#));
        assert!(body.ends_with("--b123--\r\n"));
    }

    /// Verifica la differenza tra scope Google Strada A vs BYO e l'URL PKCE di Microsoft Entra ID.
    #[test]
    fn test_google_strada_a_vs_byo_scopes_e_microsoft_pkce_url() {
        let std_scopes = google_pkce_scopes(false);
        assert!(std_scopes.contains("drive.appdata"));
        assert!(std_scopes.contains("drive.file"));
        assert!(std_scopes.contains("calendar.events"));
        assert!(std_scopes.contains("tasks"));
        assert!(!std_scopes.contains("gmail."));

        let byo_scopes = google_pkce_scopes(true);
        assert!(byo_scopes.contains("drive.readonly"));
        assert!(byo_scopes.contains("gmail.readonly"));
        assert!(byo_scopes.contains("gmail.compose"));

        let ms_url = build_microsoft_pkce_auth_url(
            "11111111-2222-3333-4444-555555555555",
            "http://localhost:52100",
            "MS_CHALLENGE",
            "MS_STATE",
        );
        assert!(ms_url.starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize"));
        assert!(ms_url.contains("Files.Read"));
        assert!(ms_url.contains("Files.ReadWrite.AppFolder"));
        assert!(ms_url.contains("Calendars.ReadWrite"));
        assert!(ms_url.contains("Tasks.ReadWrite"));
        assert!(ms_url.contains("Mail.ReadWrite"));
        assert!(!ms_url.contains("Mail.Send"));
        assert!(ms_url.contains("state=MS_STATE"));
    }

    /// Verifica configurazione BYO, stato connesso multi-provider e disconnessione selettiva Google/Microsoft.
    #[test]
    fn test_configure_e_disconnect_google_status() {
        let dir = temp_cloud_dir();
        let store = MemoriaStore::new(&dir);
        let svc = CloudSyncService::new(reqwest::Client::new());

        let initial = svc.get_status(&store);
        assert!(!initial.google_using_custom_client);
        assert!(!initial.connected);
        if !initial.google_builtin_available {
            assert!(!initial.configured);
        }

        let configured = svc
            .configure_oauth(
                &store,
                "998877665544-abcdef123456.apps.googleusercontent.com",
                Some("GOCSPX-secret-test"),
            )
            .expect("configurazione valida");
        assert!(configured.configured);
        assert!(configured.google_using_custom_client);
        assert!(configured.has_client_secret);
        assert!(!configured.connected);
        assert!(configured.client_id_preview.contains("99887766"));

        store
            .update_vault_secrets(|s| {
                s.google_refresh_token = "1//refresh-demo-token".to_string();
                s.google_email = "utente@gmail.com".to_string();
                s.microsoft_client_id = "11111111-2222-3333-4444-555555555555".to_string();
                s.microsoft_refresh_token = "ms-refresh-demo".to_string();
                s.microsoft_email = "utente@outlook.com".to_string();
            })
            .expect("salvataggio token simulato");

        let connected = svc.get_status(&store);
        assert!(connected.connected);
        assert!(connected.google_gmail_enabled);
        assert_eq!(connected.google_email, "utente@gmail.com");
        assert!(connected.microsoft_connected);
        assert_eq!(connected.microsoft_email, "utente@outlook.com");

        let disconnected = svc.disconnect(&store).expect("disconnect ok");
        assert!(disconnected.configured);
        assert!(!disconnected.connected);
        assert!(disconnected.google_email.is_empty());
        assert!(disconnected.microsoft_connected);

        let disconnected_ms = svc
            .disconnect_provider(&store, "microsoft")
            .expect("disconnect ms ok");
        assert!(!disconnected_ms.microsoft_connected);
        assert!(disconnected_ms.microsoft_email.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Verifica validazione lunghezza minima, salvataggio cifrato e rimozione della passphrase cloud E2EE.
    #[test]
    fn test_save_e_forget_cloud_passphrase() {
        let dir = temp_cloud_dir();
        let store = MemoriaStore::new(&dir);
        let svc = CloudSyncService::new(reqwest::Client::new());

        assert!(!svc.get_status(&store).has_saved_passphrase);
        assert!(svc.save_sync_passphrase(&store, Some("corta"), true).is_err());

        let saved = svc
            .save_sync_passphrase(&store, Some("PassphraseCloud99"), true)
            .expect("salvataggio passphrase valido");
        assert!(saved.has_saved_passphrase);
        assert!(saved.saved_include_keys);
        assert_eq!(
            store.get_vault_secrets().cloud_sync_passphrase,
            "PassphraseCloud99"
        );

        let cleared = svc
            .save_sync_passphrase(&store, None, false)
            .expect("dimentica passphrase ok");
        assert!(!cleared.has_saved_passphrase);
        assert!(!cleared.saved_include_keys);
        assert!(store.get_vault_secrets().cloud_sync_passphrase.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Verifica il parser `.env` con commenti, prefisso `export `, apici e valori contenenti `=`.
    #[test]
    fn test_parse_dotenv_content() {
        let raw = "\
# Commento iniziale
ATLAS_GOOGLE_CLIENT_ID=\"123456-abc.apps.googleusercontent.com\"
export ATLAS_GOOGLE_CLIENT_SECRET='sec=with=equals'
ATLAS_MICROSOFT_CLIENT_ID=11111111-2222-3333-4444-555555555555
MALFORMED_LINE_WITHOUT_EQUALS
";
        let map = parse_dotenv_content(raw);
        assert_eq!(
            map.get("ATLAS_GOOGLE_CLIENT_ID").map(String::as_str),
            Some("123456-abc.apps.googleusercontent.com")
        );
        assert_eq!(
            map.get("ATLAS_GOOGLE_CLIENT_SECRET").map(String::as_str),
            Some("sec=with=equals")
        );
        assert_eq!(
            map.get("ATLAS_MICROSOFT_CLIENT_ID").map(String::as_str),
            Some("11111111-2222-3333-4444-555555555555")
        );
        assert!(!map.contains_key("MALFORMED_LINE_WITHOUT_EQUALS"));
    }

    /// Verifica configurazione auto-sync, calcolo di `auto_sync_ready` e priorità target in modalità `"auto"`.
    #[test]
    fn test_auto_sync_config_e_ready_state() {
        let dir = temp_cloud_dir();
        let store = MemoriaStore::new(&dir);
        let svc = CloudSyncService::new(reqwest::Client::new());

        let initial = svc.get_continuity_state(&store, "desktop", "PC Test");
        assert!(initial.auto_sync_enabled);
        assert_eq!(initial.auto_sync_provider, "auto");
        assert!(!initial.auto_sync_ready);
        assert!(!initial.device_id.is_empty());
        assert!(!initial.session_id.is_empty());

        store
            .update_vault_secrets(|s| {
                s.google_client_id = "99887766-test.apps.googleusercontent.com".to_string();
                s.google_refresh_token = "1//rt-test".to_string();
            })
            .expect("salva token google");
        svc.save_sync_passphrase(&store, Some("PassphraseAutoSync1"), true)
            .expect("salva passphrase");

        let ready = svc.get_continuity_state(&store, "desktop", "PC Test");
        assert!(ready.auto_sync_ready);

        let updated = svc
            .configure_auto_sync(
                &store,
                false,
                Some("google"),
                None,
                None,
                None,
                None,
                "desktop",
                "PC Test",
            )
            .expect("disattiva auto-sync");
        assert!(!updated.auto_sync_enabled);
        assert_eq!(updated.auto_sync_provider, "google");
        assert!(!updated.auto_sync_ready);

        assert_eq!(
            resolve_auto_sync_targets("auto", "microsoft", true, true),
            vec!["microsoft", "google"]
        );
        assert_eq!(
            resolve_auto_sync_targets("auto", "google", true, true),
            vec!["google", "microsoft"]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Verifica impostazioni avanzate scheduler (intervallo, batteria, ora giornaliera) e ordine LIFO della sync history.
    #[test]
    fn test_scheduler_config_e_sync_history() {
        let dir = temp_cloud_dir();
        let store = MemoriaStore::new(&dir);
        let svc = CloudSyncService::new(reqwest::Client::new());

        let state = svc
            .configure_auto_sync(
                &store,
                true,
                Some("both"),
                Some(30),
                Some(true),
                Some(false),
                Some(21),
                "desktop",
                "PC Scheduler",
            )
            .expect("configura scheduler");
        assert_eq!(state.auto_sync_interval_minutes, 30);
        assert!(state.auto_sync_pause_on_low_battery);
        assert!(!state.auto_sync_allow_background);
        assert_eq!(state.auto_sync_daily_backup_hour, Some(21));

        CloudSyncService::append_sync_history(&store, "OneDrive", "sync", true, "Allineato 42.0 KB");
        CloudSyncService::append_sync_history(&store, "Google Drive", "pull", false, "Timeout rete");
        let after = svc.get_continuity_state(&store, "desktop", "PC Scheduler");
        assert_eq!(after.sync_history.len(), 2);
        assert_eq!(after.sync_history[0].provider, "Google Drive");
        assert!(!after.sync_history[0].ok);
        assert_eq!(after.sync_history[1].provider, "OneDrive");
        assert!(after.sync_history[1].ok);

        let cleared_hour = svc
            .configure_auto_sync(&store, true, None, Some(0), None, None, Some(-1), "desktop", "PC Scheduler")
            .expect("azzera ora backup giornaliero");
        assert_eq!(cleared_hour.auto_sync_interval_minutes, 0);
        assert_eq!(cleared_hour.auto_sync_daily_backup_hour, None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
