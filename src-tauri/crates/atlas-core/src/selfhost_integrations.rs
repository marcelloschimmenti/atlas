//! ATLAS Core — Cloud Sync WebDAV/Nextcloud, Ricerca SearXNG & Provider AI Open/Free (Fase 46)
//!
//! ## Ruolo del modulo
//! Estende l'ecosistema **100% gratuito e privacy-first** di ATLAS con tre integrazioni
//! self-hosted/aperte:
//! 1. **Backup Sync E2EE `WebDAV` / `Nextcloud`**: legge/scrive pacchetti cifrati
//!    `.atlasbak` via `GET`/`PUT` HTTP(S) Basic Auth senza account Big Tech.
//! 2. **Ricerca web `SearXNG` opzionale**: affianca DuckDuckGo HTML e Wikipedia IT
//!    usando un'istanza SearXNG personale (`format=json`).
//! 3. **Provider AI Open/Free aggiuntivi (`Mistral`, `GitHub Models`)**: descrittori
//!    OpenAI-compatible con API key custodita esclusivamente nel Vault AES-256-GCM.

use crate::storage::MemoriaStore;
use crate::types::{AtlasError, AtlasResult};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

// ============================================================================
// 1. Sync E2EE WebDAV / Nextcloud
// ============================================================================

const META_WEBDAV_KEY: &str = "webdav_sync_config_v1";
pub const WEBDAV_PASS_VAULT_KEY: &str = "webdav_sync_password_v1";
const META_SEARXNG_KEY: &str = "searxng_base_url_v1";

/// Configurazione WebDAV/Nextcloud esposta alla UI (password mai restituita in chiaro).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct WebDavConfig {
    pub enabled: bool,
    pub base_url: String,
    pub remote_path: String,
    pub username: String,
    pub password_saved: bool,
}

/// Struttura interna persistita in `kv_meta` (priva di password).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredWebDavMeta {
    enabled: bool,
    base_url: String,
    remote_path: String,
    username: String,
}

/// Input per aggiornare configurazione WebDAV/Nextcloud.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebDavConfigInput {
    pub enabled: bool,
    pub base_url: String,
    pub remote_path: String,
    pub username: String,
    pub password: Option<String>,
}

/// Normalizza e valida un URL HTTP/HTTPS privo di spazi o caratteri di controllo.
pub fn validate_http_url(raw: &str) -> AtlasResult<String> {
    let clean = raw.trim().trim_end_matches('/').to_string();
    if clean.is_empty()
        || (!clean.starts_with("http://") && !clean.starts_with("https://"))
        || clean.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(AtlasError::Messaggio(
            "URL non valido: usa http:// o https:// senza spazi.".to_string(),
        ));
    }
    Ok(clean)
}

/// Compone l'URL completo del file backup remoto bloccando path traversal (`..`).
pub fn build_webdav_file_url(base_url: &str, remote_path: &str) -> AtlasResult<String> {
    let base = validate_http_url(base_url)?;
    let path_clean = remote_path.trim().trim_matches('/');
    if path_clean.is_empty() || path_clean.contains("..") || path_clean.contains('\\') {
        return Err(AtlasError::Messaggio(
            "Percorso remoto WebDAV non valido (vietato '..' o '\\').".to_string(),
        ));
    }
    Ok(format!("{base}/{path_clean}"))
}

/// Legge la configurazione WebDAV mascherando la password salvata nel Vault.
pub fn get_webdav_config(store: &MemoriaStore) -> WebDavConfig {
    let meta = store
        .get_meta_value(META_WEBDAV_KEY)
        .and_then(|s| serde_json::from_str::<StoredWebDavMeta>(&s).ok())
        .unwrap_or_default();
    let password_saved = store
        .get_secret(WEBDAV_PASS_VAULT_KEY)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    WebDavConfig {
        enabled: meta.enabled,
        base_url: meta.base_url,
        remote_path: if meta.remote_path.is_empty() {
            "atlas/atlas_backup.atlasbak".to_string()
        } else {
            meta.remote_path
        },
        username: meta.username,
        password_saved,
    }
}

/// Salva la configurazione WebDAV separando metadati (`kv_meta`) e password (`vault.enc`).
pub fn save_webdav_config(
    store: &MemoriaStore,
    input: WebDavConfigInput,
) -> AtlasResult<WebDavConfig> {
    let _ = build_webdav_file_url(&input.base_url, &input.remote_path)?;
    let meta = StoredWebDavMeta {
        enabled: input.enabled,
        base_url: input.base_url.trim().trim_end_matches('/').to_string(),
        remote_path: input.remote_path.trim().trim_matches('/').to_string(),
        username: input.username.trim().to_string(),
    };
    let json = serde_json::to_string(&meta)
        .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione WebDAV: {e}")))?;
    store.set_meta_value(META_WEBDAV_KEY, &json)?;
    if let Some(pw) = input.password {
        if !pw.is_empty() {
            store.save_secret(WEBDAV_PASS_VAULT_KEY, &pw)?;
        }
    }
    Ok(get_webdav_config(store))
}

/// Carica un pacchetto backup E2EE `.atlasbak` su server WebDAV/Nextcloud (`PUT`).
pub async fn webdav_put_backup(
    client: &Client,
    store: &MemoriaStore,
    payload: Vec<u8>,
) -> AtlasResult<()> {
    let cfg = get_webdav_config(store);
    let url = build_webdav_file_url(&cfg.base_url, &cfg.remote_path)?;
    let pw = store.get_secret(WEBDAV_PASS_VAULT_KEY);
    let resp = client
        .put(&url)
        .timeout(Duration::from_secs(20))
        .basic_auth(&cfg.username, pw.as_deref())
        .body(payload)
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore upload WebDAV: {e}")))?;
    if !resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "WebDAV ha rifiutato l'upload (HTTP {}).",
            resp.status()
        )));
    }
    Ok(())
}

/// Scarica un pacchetto backup E2EE `.atlasbak` da server WebDAV/Nextcloud (`GET`).
pub async fn webdav_get_backup(client: &Client, store: &MemoriaStore) -> AtlasResult<Vec<u8>> {
    let cfg = get_webdav_config(store);
    let url = build_webdav_file_url(&cfg.base_url, &cfg.remote_path)?;
    let pw = store.get_secret(WEBDAV_PASS_VAULT_KEY);
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(20))
        .basic_auth(&cfg.username, pw.as_deref())
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore download WebDAV: {e}")))?;
    if !resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "WebDAV ha risposto HTTP {} al download.",
            resp.status()
        )));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore lettura risposta WebDAV: {e}")))?;
    Ok(bytes.to_vec())
}

// ============================================================================
// 2. Ricerca Web SearXNG Self-Hosted Opzionale
// ============================================================================

/// Risultato normalizzato restituito da un'istanza SearXNG personale.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearxngHit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

/// Restituisce l'URL base dell'istanza SearXNG configurata (vuoto se disattivata).
pub fn get_searxng_url(store: &MemoriaStore) -> String {
    store.get_meta_value(META_SEARXNG_KEY).unwrap_or_default()
}

/// Salva o rimuove l'URL base SearXNG.
pub fn save_searxng_url(store: &MemoriaStore, raw_url: &str) -> AtlasResult<String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        store.set_meta_value(META_SEARXNG_KEY, "")?;
        return Ok(String::new());
    }
    let valid = validate_http_url(trimmed)?;
    store.set_meta_value(META_SEARXNG_KEY, &valid)?;
    Ok(valid)
}

/// Estrae i primi `max_results` risultati utili dal JSON `/search?format=json` di SearXNG.
pub fn parse_searxng_results(payload: &Value, max_results: usize) -> Vec<SearxngHit> {
    let Some(arr) = payload.get("results").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let url = item.get("url").and_then(|v| v.as_str())?.trim();
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return None;
            }
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or(url)
                .trim();
            let snippet = item
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            Some(SearxngHit {
                title: title.to_string(),
                url: url.to_string(),
                snippet: snippet.to_string(),
            })
        })
        .take(max_results)
        .collect()
}

/// Esegue una query `GET /search?q=...&format=json` verso l'istanza SearXNG personale.
pub async fn search_searxng(
    client: &Client,
    base_url: &str,
    query: &str,
    max_results: usize,
) -> AtlasResult<Vec<SearxngHit>> {
    let base = validate_http_url(base_url)?;
    let enc_q = urlencoding::encode(query.trim());
    let url = format!("{base}/search?q={enc_q}&format=json&language=it");
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore rete SearXNG: {e}")))?;
    if !resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "SearXNG ha risposto HTTP {}.",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("JSON SearXNG non valido: {e}")))?;
    Ok(parse_searxng_results(&json, max_results))
}

// ============================================================================
// 3. Descrittori Provider AI Open/Free Aggiuntivi (OpenAI-compatible)
// ============================================================================

/// Descrittore statico di un provider OpenAI-compatible gratuito/freemium.
#[derive(Debug, Clone, Serialize)]
pub struct ExtraAiProviderDef {
    pub id: &'static str,
    pub label: &'static str,
    pub api_base: &'static str,
    pub portal_url: &'static str,
    pub vault_key: &'static str,
    pub default_free_model: &'static str,
}

/// Provider OpenAI-compatible aggiuntivi integrabili senza costi fissi.
pub const EXTRA_AI_PROVIDERS: &[ExtraAiProviderDef] = &[
    ExtraAiProviderDef {
        id: "mistral",
        label: "Mistral AI (Free Tier)",
        api_base: "https://api.mistral.ai/v1",
        portal_url: "https://console.mistral.ai/api-keys",
        vault_key: "mistral_api_key",
        default_free_model: "mistral-small-latest",
    },
    ExtraAiProviderDef {
        id: "github_models",
        label: "GitHub Models (Free con account GitHub)",
        api_base: "https://models.inference.ai.azure.com",
        portal_url: "https://github.com/settings/tokens",
        vault_key: "github_models_api_key",
        default_free_model: "gpt-4o-mini",
    },
];

// ============================================================================
// 4. Unit Test
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_webdav_url_e_anti_traversal() {
        assert_eq!(
            build_webdav_file_url("https://cloud.example.it/remote.php/dav/files/user/", "/atlas/b.atlasbak").unwrap(),
            "https://cloud.example.it/remote.php/dav/files/user/atlas/b.atlasbak"
        );
        assert!(build_webdav_file_url("https://cloud.example.it", "../secret.txt").is_err());
        assert!(build_webdav_file_url("ftp://cloud.example.it", "a.atlasbak").is_err());
    }

    #[test]
    fn test_webdav_config_vault_e_searxng_parser() {
        let dir: PathBuf = std::env::temp_dir().join(format!(
            "atlas_selfhost_test_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let store = MemoriaStore::new(dir.clone());
        let saved = save_webdav_config(
            &store,
            WebDavConfigInput {
                enabled: true,
                base_url: "https://nc.local/dav".into(),
                remote_path: "atlas/backup.atlasbak".into(),
                username: "marco".into(),
                password: Some("app-pw-123".into()),
            },
        )
        .unwrap();
        assert!(saved.enabled);
        assert!(saved.password_saved);
        assert_eq!(store.get_secret(WEBDAV_PASS_VAULT_KEY).as_deref(), Some("app-pw-123"));

        let sample = serde_json::json!({
            "results": [
                { "title": "ATLAS", "url": "https://example.org/atlas", "content": "Assistente locale" },
                { "title": "Bad", "url": "javascript:alert(1)", "content": "ignorato" }
            ]
        });
        let hits = parse_searxng_results(&sample, 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "ATLAS");
        assert_eq!(EXTRA_AI_PROVIDERS.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_searxng_e_webdav_http_mock() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let resp = if req.starts_with("GET /search?") {
                    let body = r#"{"results":[{"title":"MockHit","url":"https://example.org/ok","content":"Snippet"}]}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                } else if req.starts_with("PUT /atlas/b.atlasbak") {
                    "HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                } else {
                    let body = "{\"ok\":true}";
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                };
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let client = Client::new();
        let base = format!("http://127.0.0.1:{port}");
        let hits = search_searxng(&client, &base, "atlas rust", 3).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "MockHit");

        let dir: PathBuf = std::env::temp_dir().join(format!(
            "atlas_webdav_mock_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let store = MemoriaStore::new(dir.clone());
        save_webdav_config(
            &store,
            WebDavConfigInput {
                enabled: true,
                base_url: base,
                remote_path: "atlas/b.atlasbak".into(),
                username: "u".into(),
                password: Some("p".into()),
            },
        )
        .unwrap();
        webdav_put_backup(&client, &store, b"{\"ok\":true}".to_vec()).await.unwrap();
        let got = webdav_get_backup(&client, &store).await.unwrap();
        assert_eq!(got, b"{\"ok\":true}");

        server.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
