//! ATLAS Core — Notifiche Push Remoto Self-Hosted (`ntfy.sh` / `Gotify`, Fase 45)
//!
//! ## Ruolo del modulo
//! Permette di ricevere alert critici (es. `Temp. disp. ≥ 85°C`, superamento soglia
//! contatore, fine ciclo elettrodomestico, disconnessione VPN) sul telefono fuori LAN
//! usando servizi **100% gratuiti e open-source**, senza dipendere da Telegram:
//! - **`ntfy.sh`** (pubblico gratuito o istanza self-hosted Docker/NAS).
//! - **`Gotify`** (server push self-hosted leggero con application token).
//!
//! ## Sicurezza
//! - Eventuali Bearer Token / App Token sono salvati **esclusivamente** nel Vault
//!   cifrato AES-256-GCM (`push_notify_token_v1`), mai esposti in chiaro al frontend.
//! - Gli URL server sono validati (`http://` o `https://`, privi di spazi o caratteri
//!   di controllo).

use crate::storage::MemoriaStore;
use crate::types::{AtlasError, AtlasResult};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

// ============================================================================
// 1. Costanti & Strutture Dati
// ============================================================================

/// Chiave `kv_meta` per configurazione non sensibile push remoto.
const META_PUSH_CONFIG_KEY: &str = "push_notify_config_v1";
/// Chiave Vault AES-256-GCM per token Bearer ntfy o App Token Gotify.
pub const PUSH_NOTIFY_VAULT_KEY: &str = "push_notify_token_v1";

/// Configurazione esposta al frontend (il segreto viene rappresentato solo da `token_saved`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PushNotifyConfig {
    pub enabled: bool,
    /// `"ntfy"` oppure `"gotify"`.
    pub provider: String,
    /// Es. `"https://ntfy.sh"` oppure `"http://192.168.1.10:8080"`.
    pub server_url: String,
    /// Topic ntfy (es. `"atlas-casa-miohash"`). Ignorato da Gotify.
    pub topic: String,
    pub token_saved: bool,
}

impl Default for PushNotifyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: "ntfy".to_string(),
            server_url: "https://ntfy.sh".to_string(),
            topic: String::new(),
            token_saved: false,
        }
    }
}

/// Payload interno persistito in `kv_meta` (senza token).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredPushConfig {
    enabled: bool,
    provider: String,
    server_url: String,
    topic: String,
}

/// Input proveniente dalla UI per salvare la configurazione push.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushNotifyConfigInput {
    pub enabled: bool,
    pub provider: String,
    pub server_url: String,
    pub topic: String,
    /// Se `Some("")` non modifica il segreto; se `Some(val)` aggiorna il Vault.
    pub token: Option<String>,
}

// ============================================================================
// 2. Helper Puri di Validazione & Costruzione Richieste
// ============================================================================

/// Valida che l'URL del server push usi HTTP/HTTPS e non contenga spazi o caratteri di controllo.
pub fn validate_push_server_url(raw: &str) -> AtlasResult<String> {
    let clean = raw.trim().trim_end_matches('/').to_string();
    if clean.is_empty()
        || (!clean.starts_with("http://") && !clean.starts_with("https://"))
        || clean.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(AtlasError::Messaggio(
            "URL server push non valido: usa http:// o https:// senza spazi.".to_string(),
        ));
    }
    Ok(clean)
}

/// Costruisce URL di invio e formato payload per `ntfy` o `gotify`.
pub fn build_push_endpoint(cfg: &PushNotifyConfig) -> AtlasResult<String> {
    let base = validate_push_server_url(&cfg.server_url)?;
    match cfg.provider.as_str() {
        "gotify" => Ok(format!("{base}/message")),
        _ => {
            let topic = cfg.topic.trim().trim_matches('/');
            if topic.is_empty()
                || topic.chars().any(|c| c.is_control() || c.is_whitespace() || c == '?' || c == '#')
            {
                return Err(AtlasError::Messaggio(
                    "Inserisci un nome topic ntfy valido (senza spazi).".to_string(),
                ));
            }
            Ok(format!("{base}/{topic}"))
        }
    }
}

// ============================================================================
// 3. Persistenza & Invio Asincrono
// ============================================================================

/// Carica la configurazione push remota mascherando l'eventuale token nel Vault.
pub fn get_push_config(store: &MemoriaStore) -> PushNotifyConfig {
    let stored = store
        .get_meta_value(META_PUSH_CONFIG_KEY)
        .and_then(|raw| serde_json::from_str::<StoredPushConfig>(&raw).ok())
        .unwrap_or_else(|| StoredPushConfig {
            enabled: false,
            provider: "ntfy".to_string(),
            server_url: "https://ntfy.sh".to_string(),
            topic: String::new(),
        });
    let provider = if stored.provider.eq_ignore_ascii_case("gotify") {
        "gotify".to_string()
    } else {
        "ntfy".to_string()
    };
    let token_saved = store
        .get_secret(PUSH_NOTIFY_VAULT_KEY)
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    PushNotifyConfig {
        enabled: stored.enabled,
        provider,
        server_url: if stored.server_url.trim().is_empty() {
            "https://ntfy.sh".to_string()
        } else {
            stored.server_url
        },
        topic: stored.topic,
        token_saved,
    }
}

/// Salva la configurazione push remota separando metadati (`kv_meta`) e token (`vault.enc`).
pub fn save_push_config(
    store: &MemoriaStore,
    input: PushNotifyConfigInput,
) -> AtlasResult<PushNotifyConfig> {
    let server_url = validate_push_server_url(&input.server_url)?;
    let provider = if input.provider.eq_ignore_ascii_case("gotify") {
        "gotify".to_string()
    } else {
        "ntfy".to_string()
    };
    let stored = StoredPushConfig {
        enabled: input.enabled,
        provider,
        server_url,
        topic: input.topic.trim().to_string(),
    };
    let json = serde_json::to_string(&stored)
        .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione push config: {e}")))?;
    store.set_meta_value(META_PUSH_CONFIG_KEY, &json)?;
    if let Some(tok) = input.token {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            store.save_secret(PUSH_NOTIFY_VAULT_KEY, trimmed)?;
        }
    }
    Ok(get_push_config(store))
}

/// Invia una notifica push via `ntfy.sh` o `Gotify` se il servizio è abilitato (o su test esplicito).
pub async fn send_push_notification(
    client: &Client,
    store: &MemoriaStore,
    title: &str,
    message: &str,
    priority: u8,
    force_even_disabled: bool,
) -> AtlasResult<bool> {
    let cfg = get_push_config(store);
    if !cfg.enabled && !force_even_disabled {
        return Ok(false);
    }
    let endpoint = build_push_endpoint(&cfg)?;
    let token = store
        .get_secret(PUSH_NOTIFY_VAULT_KEY)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let req = if cfg.provider == "gotify" {
        let mut r = client
            .post(&endpoint)
            .timeout(Duration::from_secs(8))
            .json(&serde_json::json!({
                "title": title,
                "message": message,
                "priority": priority.clamp(1, 10),
            }));
        if let Some(tok) = token {
            r = r.header("X-Gotify-Key", tok);
        }
        r
    } else {
        let mut r = client
            .post(&endpoint)
            .timeout(Duration::from_secs(8))
            .header("Title", title)
            .header("Priority", priority.clamp(1, 5).to_string())
            .body(message.to_string());
        if let Some(tok) = token {
            r = r.bearer_auth(tok);
        }
        r
    };

    let resp = req
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore rete push remoto: {e}")))?;
    if !resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "Server push ha risposto HTTP {}.",
            resp.status()
        )));
    }
    Ok(true)
}

// ============================================================================
// 4. Unit Test
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_validate_push_url_e_endpoint() {
        assert!(validate_push_server_url("https://ntfy.sh/").is_ok());
        assert!(validate_push_server_url("http://192.168.1.20:8080").is_ok());
        assert!(validate_push_server_url("javascript:alert(1)").is_err());
        assert!(validate_push_server_url("https://ntfy.sh bad").is_err());

        let ntfy = PushNotifyConfig {
            enabled: true,
            provider: "ntfy".into(),
            server_url: "https://ntfy.sh/".into(),
            topic: "atlas-test-123".into(),
            token_saved: false,
        };
        assert_eq!(build_push_endpoint(&ntfy).unwrap(), "https://ntfy.sh/atlas-test-123");

        let gotify = PushNotifyConfig {
            provider: "gotify".into(),
            server_url: "http://192.168.1.10:8080/".into(),
            ..ntfy
        };
        assert_eq!(build_push_endpoint(&gotify).unwrap(), "http://192.168.1.10:8080/message");
    }

    #[test]
    fn test_push_config_crud_e_vault_token() {
        let dir: PathBuf = std::env::temp_dir().join(format!(
            "atlas_push_test_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let store = MemoriaStore::new(dir.clone());
        let saved = save_push_config(
            &store,
            PushNotifyConfigInput {
                enabled: true,
                provider: "ntfy".into(),
                server_url: "https://ntfy.sh".into(),
                topic: "atlas-home-demo".into(),
                token: Some("tk_secret_123".into()),
            },
        )
        .unwrap();
        assert!(saved.enabled);
        assert!(saved.token_saved);
        assert_eq!(store.get_secret(PUSH_NOTIFY_VAULT_KEY).as_deref(), Some("tk_secret_123"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_push_http_mock() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = vec![0u8; 2048];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                    .await;
            }
        });

        let dir: PathBuf = std::env::temp_dir().join(format!(
            "atlas_push_mock_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let store = MemoriaStore::new(dir.clone());
        save_push_config(
            &store,
            PushNotifyConfigInput {
                enabled: true,
                provider: "ntfy".into(),
                server_url: format!("http://127.0.0.1:{port}"),
                topic: "atlas-mock".into(),
                token: Some("tok".into()),
            },
        )
        .unwrap();
        let ok = send_push_notification(&Client::new(), &store, "Test", "Body", 4, false)
            .await
            .unwrap();
        assert!(ok);
        server.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
