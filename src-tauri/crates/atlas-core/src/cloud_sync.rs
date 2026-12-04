//! ATLAS Core - Google OAuth 2.0 & Sincronizzazione End-to-End su Google Drive
//!
//! Gestisce configurazione OAuth (Client ID + eventuale Client Secret), flussi
//! `pkce` (loopback desktop) e `device` (OAuth 2.0 for TV/Limited Input Devices),
//! e sincronizzazione cifrata `.atlasbak` nella cartella privata `appDataFolder`
//! di Google Drive (`atlas-sync-v1.atlasbak`).

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::Local;
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, CloudSyncActionResponse, CloudSyncStatus, GoogleAuthStartResponse,
};
use crate::vault::VaultSecrets;

// ============================================================================
// 1. Costanti Endpoint Google OAuth / Drive & Metadati
// ============================================================================

const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_DEVICE_CODE_URL: &str = "https://oauth2.googleapis.com/device/code";
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_USERINFO_URL: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
const GOOGLE_DRIVE_FILES_URL: &str = "https://www.googleapis.com/drive/v3/files";
const GOOGLE_DRIVE_UPLOAD_URL: &str = "https://www.googleapis.com/upload/drive/v3/files";

const GOOGLE_SCOPES: &str =
    "https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/userinfo.email";
const DRIVE_SYNC_FILENAME: &str = "atlas-sync-v1.atlasbak";

const META_LAST_SYNC_AT: &str = "cloud_last_sync_at";
const META_LAST_SYNC_SUMMARY: &str = "cloud_last_sync_summary";

const OAUTH_LOOPBACK_TIMEOUT_SECS: u64 = 180;
const HTTP_TIMEOUT_SECS: u64 = 30;

// ============================================================================
// 2. Tipi Interni & Servizio CloudSync
// ============================================================================

#[derive(Debug, Default, Clone)]
struct AuthProgress {
    in_progress: bool,
    flow: String,
    verification_url: String,
    user_code: String,
    error: String,
    cancel_flag: Option<Arc<AtomicBool>>,
}

#[derive(Debug, Deserialize)]
struct GoogleTokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GoogleDeviceCodeResponse {
    device_code: String,
    user_code: String,
    verification_url: String,
    expires_in: Option<u64>,
    interval: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GoogleDriveFileList {
    files: Option<Vec<GoogleDriveFileItem>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleDriveFileItem {
    id: String,
    #[allow(dead_code)]
    name: Option<String>,
    #[allow(dead_code)]
    modified_time: Option<String>,
}

/// Servizio asincrono per autenticazione Google OAuth 2.0 e sync cifrata su Drive.
#[derive(Clone)]
pub struct CloudSyncService {
    http: reqwest::Client,
    auth_state: Arc<Mutex<AuthProgress>>,
}

// ============================================================================
// 3. Helper Puri PKCE, URL OAuth & Costruzione Multipart
// ============================================================================

/** Genera coppia `(code_verifier, code_challenge)` conforme a RFC 7636 (S256). */
pub fn generate_pkce_pair() -> (String, String) {
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    let verifier = URL_SAFE_NO_PAD.encode(raw);
    let challenge = pkce_challenge_s256(&verifier);
    (verifier, challenge)
}

/** Calcola `BASE64URL-ENCODE(SHA256(ASCII(verifier)))` senza padding. */
pub fn pkce_challenge_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

fn generate_random_token(byte_len: usize) -> String {
    let mut buf = vec![0u8; byte_len];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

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

fn encode_form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/** Costruisce l'URL di autorizzazione Google OAuth 2.0 con PKCE e accesso offline. */
pub fn build_pkce_auth_url(
    client_id: &str,
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
) -> String {
    let qs = encode_form(&[
        ("client_id", client_id.trim()),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("scope", GOOGLE_SCOPES),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("state", state),
    ]);
    format!("{GOOGLE_AUTH_URL}?{qs}")
}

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

/** Assembla un payload `multipart/related` per upload/update su Google Drive v3. */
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

fn callback_html_page(ok: bool, message: &str) -> String {
    let color = if ok { "#00e5ff" } else { "#ff5252" };
    let title = if ok {
        "Accesso Google completato"
    } else {
        "Autenticazione non riuscita"
    };
    format!(
        "<!doctype html><html lang=\"it\"><head><meta charset=\"utf-8\">\
         <title>ATLAS OAuth</title>\
         <style>body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;\
         background:#050a14;color:#e6f4ff;font-family:system-ui,-apple-system,sans-serif;padding:24px}}\
         .card{{max-width:460px;background:#0a1526;border:1px solid {color};border-radius:14px;\
         padding:24px 28px;text-align:center;box-shadow:0 0 28px rgba(0,229,255,.15)}}\
         h1{{margin:0 0 10px;font-size:20px;color:{color}}}p{{margin:0;line-height:1.5;font-size:14px;color:#b8d4ea}}\
         </style></head><body><div class=\"card\"><h1>{title}</h1><p>{message}</p></div></body></html>"
    )
}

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
    /** Crea una nuova istanza del servizio cloud riutilizzando il client HTTP condiviso. */
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            auth_state: Arc::new(Mutex::new(AuthProgress::default())),
        }
    }

    /** Restituisce lo stato attuale della configurazione e sincronizzazione Google Drive. */
    pub fn get_status(&self, store: &MemoriaStore) -> CloudSyncStatus {
        let secrets = store.get_vault_secrets();
        let last_sync_at = store.get_meta_value(META_LAST_SYNC_AT).unwrap_or_default();
        let last_sync_summary = store
            .get_meta_value(META_LAST_SYNC_SUMMARY)
            .unwrap_or_default();

        let progress = match self.auth_state.lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        };

        let configured = !secrets.google_client_id.trim().is_empty();
        let connected = configured && !secrets.google_refresh_token.trim().is_empty();

        CloudSyncStatus {
            provider: "google_drive".to_string(),
            configured,
            has_client_secret: !secrets.google_client_secret.trim().is_empty(),
            client_id_preview: mask_client_id(&secrets.google_client_id),
            connected,
            google_email: secrets.google_email,
            auth_in_progress: progress.in_progress,
            auth_flow: progress.flow,
            verification_url: progress.verification_url,
            user_code: progress.user_code,
            auth_error: progress.error,
            last_sync_at,
            last_sync_summary,
        }
    }

    /** Salva nel Vault cifrato il Client ID e l'eventuale Client Secret Google OAuth. */
    pub fn configure_oauth(
        &self,
        store: &MemoriaStore,
        client_id: &str,
        client_secret: Option<&str>,
    ) -> AtlasResult<CloudSyncStatus> {
        let trimmed_id = client_id.trim().to_string();
        if trimmed_id.is_empty() {
            return Err(AtlasError::Messaggio(
                "Inserisci un Google OAuth Client ID valido.".to_string(),
            ));
        }

        let _ = self.cancel_auth();

        store.update_vault_secrets(|s| {
            let client_changed = s.google_client_id.trim() != trimmed_id;
            s.google_client_id = trimmed_id;
            if let Some(secret) = client_secret {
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
            }
        })?;

        if let Ok(mut guard) = self.auth_state.lock() {
            guard.error.clear();
        }

        Ok(self.get_status(store))
    }

    /** Annulla l'eventuale flusso OAuth in corso. */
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
        guard.flow.clear();
        guard.verification_url.clear();
        guard.user_code.clear();
        if was_active {
            guard.error = "Autenticazione annullata dall'utente.".to_string();
        }
        was_active
    }

    /** Disconnette l'account Google rimuovendo refresh token ed email dal Vault. */
    pub fn disconnect(&self, store: &MemoriaStore) -> AtlasResult<CloudSyncStatus> {
        let _ = self.cancel_auth();
        store.update_vault_secrets(|s| {
            s.google_refresh_token.clear();
            s.google_email.clear();
        })?;
        if let Ok(mut guard) = self.auth_state.lock() {
            guard.error.clear();
        }
        Ok(self.get_status(store))
    }

    /** Avvia il login Google OAuth (`"pkce"` su loopback locale oppure `"device"` per TV/mobile). */
    pub async fn start_auth(
        &self,
        store: Arc<MemoriaStore>,
        flow: &str,
    ) -> AtlasResult<GoogleAuthStartResponse> {
        let secrets = store.get_vault_secrets();
        let client_id = secrets.google_client_id.trim().to_string();
        let client_secret = secrets.google_client_secret.trim().to_string();
        if client_id.is_empty() {
            return Err(AtlasError::Messaggio(
                "Configura prima il Google OAuth Client ID nella sezione Cloud.".to_string(),
            ));
        }

        let _ = self.cancel_auth();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let norm_flow = if flow.trim().eq_ignore_ascii_case("device") {
            "device"
        } else {
            "pkce"
        };

        if norm_flow == "device" {
            return self
                .start_device_flow(store, client_id, client_secret, cancel_flag)
                .await;
        }

        self.start_pkce_flow(store, client_id, client_secret, cancel_flag)
    }

    fn start_pkce_flow(
        &self,
        store: Arc<MemoriaStore>,
        client_id: String,
        client_secret: String,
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
        let auth_url = build_pkce_auth_url(&client_id, &redirect_uri, &challenge, &expected_state);

        {
            let mut guard = match self.auth_state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard.in_progress = true;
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

        let token_data: GoogleTokenResponse = token_res.json().await?;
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
        })?;

        Ok(())
    }

    async fn start_device_flow(
        &self,
        store: Arc<MemoriaStore>,
        client_id: String,
        client_secret: String,
        cancel_flag: Arc<AtomicBool>,
    ) -> AtlasResult<GoogleAuthStartResponse> {
        let body = encode_form(&[("client_id", &client_id), ("scope", GOOGLE_SCOPES)]);
        let res = self
            .http
            .post(GOOGLE_DEVICE_CODE_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await?;

        let status_code = res.status();
        let data: GoogleDeviceCodeResponse = res.json().await.map_err(|e| {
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

    #[allow(clippy::too_many_arguments)]
    async fn poll_device_token(
        &self,
        store: Arc<MemoriaStore>,
        client_id: String,
        client_secret: String,
        device_code: String,
        expires_in: u64,
        mut interval_secs: u64,
        cancel_flag: Arc<AtomicBool>,
    ) -> AtlasResult<()> {
        let deadline = Instant::now() + Duration::from_secs(expires_in);
        let grant = "urn:ietf:params:oauth:grant-type:device_code";

        while Instant::now() < deadline {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(AtlasError::Messaggio(
                    "Autenticazione annullata dall'utente.".to_string(),
                ));
            }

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
                .post(GOOGLE_TOKEN_URL)
                .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(encode_form(&form))
                .send()
                .await?;

            let data: GoogleTokenResponse = res.json().await?;
            match data.error.as_deref() {
                None => {
                    let access_token = data
                        .access_token
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| {
                            AtlasError::Messaggio("Google non ha restituito access_token.".into())
                        })?;
                    let refresh_token = data
                        .refresh_token
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| {
                            AtlasError::Messaggio(
                                "Google non ha restituito refresh_token.".to_string(),
                            )
                        })?;
                    let email = self.fetch_google_email(&access_token).await.unwrap_or_default();
                    store.update_vault_secrets(|s| {
                        s.google_refresh_token = refresh_token;
                        s.google_email = email;
                    })?;
                    return Ok(());
                }
                Some("authorization_pending") => continue,
                Some("slow_down") => {
                    interval_secs = (interval_secs + 5).min(30);
                    continue;
                }
                Some("access_denied") => {
                    return Err(AtlasError::Messaggio(
                        "Autorizzazione rifiutata sull'account Google.".to_string(),
                    ));
                }
                Some("expired_token") => {
                    return Err(AtlasError::Messaggio(
                        "Codice scaduto: avvia nuovamente il collegamento.".to_string(),
                    ));
                }
                Some(other) => {
                    let desc = data.error_description.unwrap_or_else(|| other.to_string());
                    return Err(AtlasError::Messaggio(format!("Errore Google OAuth: {desc}")));
                }
            }
        }

        Err(AtlasError::Messaggio(
            "Tempo scaduto per completare il codice dispositivo Google.".to_string(),
        ))
    }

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

    async fn exchange_refresh_token(&self, secrets: &VaultSecrets) -> AtlasResult<String> {
        let client_id = secrets.google_client_id.trim();
        let refresh_token = secrets.google_refresh_token.trim();
        if client_id.is_empty() || refresh_token.is_empty() {
            return Err(AtlasError::Messaggio(
                "Account Google non collegato. Esegui prima l'accesso OAuth.".to_string(),
            ));
        }

        let mut form: Vec<(&str, &str)> = vec![
            ("client_id", client_id),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ];
        if !secrets.google_client_secret.trim().is_empty() {
            form.push(("client_secret", secrets.google_client_secret.trim()));
        }

        let res = self
            .http
            .post(GOOGLE_TOKEN_URL)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(encode_form(&form))
            .send()
            .await?;

        let data: GoogleTokenResponse = res.json().await?;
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
            return Err(AtlasError::Messaggio(format!(
                "Errore lettura Google Drive appDataFolder ({code}): {text}"
            )));
        }

        let list: GoogleDriveFileList = res.json().await?;
        Ok(list
            .files
            .unwrap_or_default()
            .into_iter()
            .next()
            .map(|f| f.id))
    }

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
            return Err(AtlasError::Messaggio(format!(
                "Errore download snapshot da Google Drive ({code})."
            )));
        }
        Ok(res.text().await?)
    }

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
            return Err(AtlasError::Messaggio(format!(
                "Errore caricamento snapshot su Google Drive ({code}): {text}"
            )));
        }
        Ok(())
    }

    /** Esegue `sync` (merge + upload), `push` (solo upload) o `pull` (merge da Drive). */
    pub async fn sync_drive(
        &self,
        store: &MemoriaStore,
        action: &str,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<CloudSyncActionResponse> {
        let norm_action = match action.trim().to_lowercase().as_str() {
            "push" => "push",
            "pull" => "pull",
            _ => "sync",
        };

        let clean_pass = passphrase.map(str::trim).filter(|s| !s.is_empty());
        if include_keys && clean_pass.map(|p| p.chars().count()).unwrap_or(0) < 8 {
            return Err(AtlasError::Messaggio(
                "Per sincronizzare le chiavi API su Drive inserisci una passphrase E2EE di almeno 8 caratteri.".to_string(),
            ));
        }

        let secrets = store.get_vault_secrets();
        let access_token = self.exchange_refresh_token(&secrets).await?;
        let remote_id = self.find_drive_backup_file(&access_token).await?;

        let mut facts_imported = 0usize;
        let mut chats_imported = 0usize;
        let mut keys_imported = 0usize;

        let summary = match norm_action {
            "pull" => {
                let id = remote_id.ok_or_else(|| {
                    AtlasError::Messaggio(
                        "Nessun backup trovato su Google Drive (appDataFolder).".to_string(),
                    )
                })?;
                let remote_raw = self.download_drive_file(&access_token, &id).await?;
                let imp = store.import_backup(&remote_raw, clean_pass, "merge")?;
                facts_imported = imp.facts_imported;
                chats_imported = imp.chats_imported;
                keys_imported = imp.keys_imported;
                format!(
                    "Scaricati da Drive: {facts_imported} annotazioni, {chats_imported} chat, {keys_imported} chiavi."
                )
            }
            "push" => {
                let exported = store.export_backup(clean_pass, include_keys)?;
                self.upload_drive_file(&access_token, remote_id.as_deref(), &exported.content)
                    .await?;
                if exported.encrypted {
                    "Snapshot cifrato E2EE caricato su Google Drive.".to_string()
                } else {
                    "Snapshot caricato su Google Drive.".to_string()
                }
            }
            _ => {
                if let Some(id) = remote_id.as_deref() {
                    let remote_raw = self.download_drive_file(&access_token, id).await?;
                    let imp = store.import_backup(&remote_raw, clean_pass, "merge")?;
                    facts_imported = imp.facts_imported;
                    chats_imported = imp.chats_imported;
                    keys_imported = imp.keys_imported;
                }
                let exported = store.export_backup(clean_pass, include_keys)?;
                self.upload_drive_file(&access_token, remote_id.as_deref(), &exported.content)
                    .await?;
                if remote_id.is_some() {
                    format!(
                        "Sync completata: uniti {facts_imported} fatti, {chats_imported} chat, {keys_imported} chiavi."
                    )
                } else {
                    "Primo snapshot caricato su Google Drive.".to_string()
                }
            }
        };

        let synced_at = Local::now().format("%d/%m/%Y %H:%M").to_string();
        store.set_meta_value(META_LAST_SYNC_AT, &synced_at)?;
        store.set_meta_value(META_LAST_SYNC_SUMMARY, &summary)?;

        Ok(CloudSyncActionResponse {
            ok: true,
            action: norm_action.to_string(),
            message: summary,
            synced_at,
            facts_imported,
            chats_imported,
            keys_imported,
        })
    }
}

async fn wait_for_oauth_callback(
    listener: TcpListener,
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
                    let msg = format!("Accesso Google negato ({err}). Puoi chiudere questa scheda.");
                    send_http_response(&mut stream, "400 Bad Request", &callback_html_page(false, &msg));
                    return Err(AtlasError::Messaggio(format!("Google OAuth negato: {err}")));
                }

                let state = extract_query_param(query, "state").unwrap_or_default();
                let code = extract_query_param(query, "code").unwrap_or_default();
                if code.is_empty() || state != expected_state {
                    let msg = "Parametri OAuth mancanti o state non valido.";
                    send_http_response(&mut stream, "400 Bad Request", &callback_html_page(false, msg));
                    return Err(AtlasError::Messaggio(msg.to_string()));
                }

                let ok_html = callback_html_page(
                    true,
                    "Collegamento con Google completato! Puoi chiudere questa finestra e tornare su ATLAS.",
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

    Err(AtlasError::Messaggio(
        "Tempo scaduto in attesa del login Google dal browser.".to_string(),
    ))
}

// ============================================================================
// 5. Unit Test CloudSync (PKCE, Multipart Drive & Configurazione Offline)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn temp_cloud_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_cloud_test_{}", Uuid::new_v4()))
    }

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

    #[test]
    fn test_configure_e_disconnect_google_status() {
        let dir = temp_cloud_dir();
        let store = MemoriaStore::new(&dir);
        let svc = CloudSyncService::new(reqwest::Client::new());

        let initial = svc.get_status(&store);
        assert!(!initial.configured);
        assert!(!initial.connected);

        let configured = svc
            .configure_oauth(
                &store,
                "998877665544-abcdef123456.apps.googleusercontent.com",
                Some("GOCSPX-secret-test"),
            )
            .expect("configurazione valida");
        assert!(configured.configured);
        assert!(configured.has_client_secret);
        assert!(!configured.connected);
        assert!(configured.client_id_preview.contains("99887766"));

        store
            .update_vault_secrets(|s| {
                s.google_refresh_token = "1//refresh-demo-token".to_string();
                s.google_email = "utente@gmail.com".to_string();
            })
            .expect("salvataggio token simulato");

        let connected = svc.get_status(&store);
        assert!(connected.connected);
        assert_eq!(connected.google_email, "utente@gmail.com");

        let disconnected = svc.disconnect(&store).expect("disconnect ok");
        assert!(disconnected.configured);
        assert!(!disconnected.connected);
        assert!(disconnected.google_email.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
