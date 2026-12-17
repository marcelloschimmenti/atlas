//! ATLAS Core - Discovery Live Modelli AI Multi-Provider
//!
//! Interroga in parallelo Gemini, Groq, OpenAI e Anthropic filtrando modelli
//! non chat e varianti deprecate senza alcuna lista hardcoded di fallback.

use crate::notifications::RegistroNotifiche;
use crate::storage::{chiave_valida, MemoriaStore};
use crate::types::{CatalogoModelliAi, ModelloAi, ProviderStato, DEFAULT_GEMINI_MODEL};
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;

// ============================================================================
// 1. Costanti Regole Filtro & Etichette Provider
// ============================================================================

const MODELLI_NON_CHAT_KEYWORDS: &[&str] = &[
    "tts",
    "image",
    "imagen",
    "veo",
    "lyria",
    "robotics",
    "computer-use",
    "nano-banana",
    "transcribe",
    "embedding",
    "aqa",
    "live",
    "native-audio",
    "antigravity",
    "deep-research",
    "omni",
    "customtools",
    "decision",
];

const GEMINI_DEPRECATED_PREFIXES: &[&str] = &[
    "gemini-1.",
    "gemini-2.0-",
    "gemini-2.5-",
    "gemma-1",
    "gemma-2",
];

const GEMINI_DEPRECATED_EXACT: &[&str] = &["gemini-pro", "gemini-pro-vision"];

const GROQ_SKIP_KEYWORDS: &[&str] = &[
    "whisper",
    "distil-whisper",
    "tts",
    "orpheus",
    "playai",
    "prompt-guard",
    "llama-guard",
    "safeguard",
];

const GROQ_DEPRECATED_PREFIXES: &[&str] = &[
    "groq/compound",
    "llama3-",
    "llama-3.1-",
    "llama-3.2-",
    "llama-3.3-",
    "qwen/qwen3.6-",
    "qwen/qwen3-32b",
    "qwen-2.5-",
    "qwen-qwq",
    "mixtral-8x7b",
    "mistral-saba-",
    "gemma-7b",
    "gemma2-9b",
    "deepseek-r1-distill-",
];

const OPENAI_SKIP_KEYWORDS: &[&str] = &[
    "audio",
    "realtime",
    "transcribe",
    "tts",
    "image",
    "dall-e",
    "whisper",
    "embedding",
    "moderation",
    "sora",
    "search-api",
    "instruct",
    "codex",
    "babbage",
    "davinci",
];

const OPENAI_DEPRECATED_PREFIXES: &[&str] = &[
    "gpt-3.5",
    "gpt-4-",
    "gpt-4o",
    "gpt-4.1",
    "chatgpt-4o",
    "o1",
    "o3",
    "o4-mini",
];

const ANTHROPIC_DEPRECATED_PREFIXES: &[&str] = &[
    "claude-instant",
    "claude-2",
    "claude-3-",
    "claude-opus-4-0",
    "claude-opus-4-1",
    "claude-opus-4-2025",
    "claude-opus-4-5",
    "claude-sonnet-4-0",
    "claude-sonnet-4-2025",
    "claude-sonnet-4-5",
    "claude-haiku-4-0",
    "claude-haiku-4-2025",
];

const ANTHROPIC_DEPRECATED_EXACT: &[&str] = &["claude-opus-4", "claude-sonnet-4", "claude-haiku-4"];

pub fn provider_label(provider: &str) -> &'static str {
    match provider {
        "gemini" => "Google Gemini",
        "groq" => "Groq (Gratuito)",
        "openai" => "ChatGPT (OpenAI)",
        "anthropic" => "Claude (Anthropic)",
        "local" => "AI Locale (Ollama / LM Studio)",
        "mesh_local" => "Ollama Mesh (LAN)",
        _ => "Google Gemini",
    }
}

/** Normalizza la base URL dell'endpoint AI locale garantendo schema HTTP/HTTPS e rimuovendo slash finali. */
pub fn normalize_local_api_base(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return crate::types::DEFAULT_LOCAL_AI_URL.to_string();
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    }
}

fn is_embedding_only_model(id: &str) -> bool {
    let low = id.to_lowercase();
    low.contains("embed")
        || low.starts_with("nomic-")
        || low.starts_with("mxbai-")
        || low.starts_with("bge-")
        || low.starts_with("all-minilm")
        || low.starts_with("snowflake-arctic")
}

/** Esegue discovery live di un server AI locale (`Ollama` `/api/tags` o OpenAI-compatible `/v1/models`). */
pub async fn discover_local_models(
    client: &reqwest::Client,
    raw_url: &str,
) -> Result<(Vec<ModelloAi>, Vec<String>, String), String> {
    let base = normalize_local_api_base(raw_url);
    let root = base.trim_end_matches("/v1");

    // 1. Tentativo nativo Ollama (`/api/tags`)
    if let Ok(resp) = client
        .get(format!("{root}/api/tags"))
        .timeout(Duration::from_millis(1600))
        .send()
        .await
    {
        if resp.status().is_success() {
            let body: Value = resp
                .json()
                .await
                .map_err(|e| format!("Risposta Ollama non valida: {e}"))?;
            let mut chat_models = Vec::new();
            let mut embed_models = Vec::new();
            if let Some(arr) = body.get("models").and_then(|v| v.as_array()) {
                for item in arr {
                    let id = item
                        .get("name")
                        .or_else(|| item.get("model"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if id.is_empty() {
                        continue;
                    }
                    if is_embedding_only_model(id) {
                        embed_models.push(id.to_string());
                    } else {
                        chat_models.push(ModelloAi {
                            uid: format!("local::{id}"),
                            provider: "local".to_string(),
                            provider_label: provider_label("local").to_string(),
                            id: id.to_string(),
                            label: format!("{id} (Locale)"),
                        });
                    }
                }
            }
            return Ok((chat_models, embed_models, "ollama".to_string()));
        }
    }

    // 2. Fallback standard OpenAI-compatible (`/v1/models`: LM Studio, llama.cpp, vLLM, LocalAI)
    let v1_url = if base.ends_with("/v1") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    };
    let resp = client
        .get(&v1_url)
        .timeout(Duration::from_millis(1600))
        .send()
        .await
        .map_err(|e| format!("Server locale non raggiungibile su {base}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Endpoint locale HTTP {}", resp.status().as_u16()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("JSON /v1/models non valido: {e}"))?;
    let mut chat_models = Vec::new();
    let mut embed_models = Vec::new();
    if let Some(arr) = body.get("data").and_then(|v| v.as_array()) {
        for item in arr {
            let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
            if id.is_empty() {
                continue;
            }
            if is_embedding_only_model(id) {
                embed_models.push(id.to_string());
            } else {
                chat_models.push(ModelloAi {
                    uid: format!("local::{id}"),
                    provider: "local".to_string(),
                    provider_label: provider_label("local").to_string(),
                    id: id.to_string(),
                    label: format!("{id} (Locale)"),
                });
            }
        }
    }
    Ok((chat_models, embed_models, "openai-compatible".to_string()))
}

// ============================================================================
// 2. Cache di Sessione & Mutex Coalescing
// ============================================================================

// Cooldown minimo per evitare chiamate ripetute a Gemini in React StrictMode o remount ravvicinati
const FORCE_REFRESH_COOLDOWN: Duration = Duration::from_secs(15);

struct CacheCatalogo {
    sig: String,
    updated_at: Option<Instant>,
    data: Option<CatalogoModelliAi>,
}

pub struct ModelliService {
    client: reqwest::Client,
    cache: AsyncMutex<CacheCatalogo>,
}

// ============================================================================
// 3. Helper Puri di Filtro & Ordinamento
// ============================================================================

fn deprecated_meta_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(deprecated|discontinued|retired|decommissioned|shut\s*down|no longer supported|end[- ]of[- ]life)\b")
            .expect("regex metadati deprecazione valida")
    })
}

fn openai_deprecated_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:gpt-4|gpt-5(?:$|-(?:mini|nano|pro|\d{4}-\d{2}-\d{2})))$")
            .expect("regex openai deprecati valida")
    })
}

fn openai_o_series_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^o\d").expect("regex serie o valida"))
}

fn gemini_version_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:gemini|gemma)-(\d+(?:\.\d+)*)").expect("regex versione gemini valida")
    })
}

fn modello_chat_valido(model_id: &str) -> bool {
    let mid = model_id.trim().to_lowercase();
    if mid.is_empty() {
        return false;
    }
    !MODELLI_NON_CHAT_KEYWORDS.iter().any(|k| mid.contains(k))
}

fn ha_metadati_deprecazione(raw: &Value) -> bool {
    let Some(obj) = raw.as_object() else {
        return false;
    };
    if obj.get("active").and_then(|v| v.as_bool()) == Some(false)
        || obj.get("deprecated").and_then(|v| v.as_bool()) == Some(true)
        || obj.get("is_deprecated").and_then(|v| v.as_bool()) == Some(true)
    {
        return true;
    }
    let state = obj
        .get("state")
        .or_else(|| obj.get("status"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if matches!(
        state.as_str(),
        "deprecated" | "retired" | "decommissioned" | "sunset" | "inactive"
    ) {
        return true;
    }
    for key in [
        "deprecation_date",
        "deprecationTime",
        "deprecated_at",
        "retirement_date",
        "shutdown_date",
        "sunset_date",
    ] {
        if let Some(val) = obj.get(key) {
            if let Some(s) = val.as_str() {
                if !s.trim().is_empty() {
                    return true;
                }
            } else if !val.is_null() && val.as_bool() != Some(false) {
                return true;
            }
        }
    }
    if let Some(desc) = obj.get("description").and_then(|v| v.as_str()) {
        if deprecated_meta_regex().is_match(desc) {
            return true;
        }
    }
    false
}

fn modello_deprecato(provider: &str, model_id: &str, raw: &Value) -> bool {
    if ha_metadati_deprecazione(raw) {
        return true;
    }
    let low = model_id.trim().to_lowercase();
    if low.is_empty() {
        return true;
    }
    match provider {
        "gemini" => {
            GEMINI_DEPRECATED_EXACT.contains(&low.as_str())
                || GEMINI_DEPRECATED_PREFIXES.iter().any(|p| low.starts_with(p))
        }
        "groq" => GROQ_DEPRECATED_PREFIXES.iter().any(|p| low.starts_with(p)),
        "openai" => {
            openai_deprecated_regex().is_match(&low)
                || OPENAI_DEPRECATED_PREFIXES.iter().any(|p| low.starts_with(p))
        }
        "anthropic" => {
            ANTHROPIC_DEPRECATED_EXACT.contains(&low.as_str())
                || ANTHROPIC_DEPRECATED_PREFIXES.iter().any(|p| low.starts_with(p))
        }
        _ => false,
    }
}

fn estrai_versione_modello(model_id: &str) -> Vec<u32> {
    let low = model_id.to_lowercase();
    if let Some(caps) = gemini_version_regex().captures(&low) {
        if let Some(ver) = caps.get(1) {
            return ver
                .as_str()
                .split('.')
                .map(|part| part.parse::<u32>().unwrap_or(0))
                .collect();
        }
    }
    Vec::new()
}

fn confronta_modelli_gemini(a: &ModelloAi, b: &ModelloAi) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a.id == DEFAULT_GEMINI_MODEL && b.id != DEFAULT_GEMINI_MODEL {
        return Ordering::Less;
    }
    if b.id == DEFAULT_GEMINI_MODEL && a.id != DEFAULT_GEMINI_MODEL {
        return Ordering::Greater;
    }
    let a_gem = a.id.to_lowercase().starts_with("gemini-");
    let b_gem = b.id.to_lowercase().starts_with("gemini-");
    if a_gem != b_gem {
        return if a_gem { Ordering::Less } else { Ordering::Greater };
    }
    let va = estrai_versione_modello(&a.id);
    let vb = estrai_versione_modello(&b.id);
    if !va.is_empty() && vb.is_empty() {
        return Ordering::Less;
    }
    if !vb.is_empty() && va.is_empty() {
        return Ordering::Greater;
    }
    let max_len = va.len().max(vb.len());
    for i in 0..max_len {
        let da = *va.get(i).unwrap_or(&0);
        let db = *vb.get(i).unwrap_or(&0);
        if db != da {
            return db.cmp(&da);
        }
    }
    a.id.cmp(&b.id)
}

fn estrai_errore_http(status: u16, body: &Value, text: &str) -> String {
    if let Some(msg) = body
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
    {
        if !msg.trim().is_empty() {
            return msg.trim().to_string();
        }
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        format!("HTTP {status}")
    } else {
        trimmed.chars().take(240).collect()
    }
}

// ============================================================================
// 4. Implementazione ModelliService
// ============================================================================

impl ModelliService {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client,
            cache: AsyncMutex::new(CacheCatalogo {
                sig: String::new(),
                updated_at: None,
                data: None,
            }),
        }
    }

    /** Azzera la cache locale per imporre una nuova interrogazione ai provider. */
    pub async fn reset_cache(&self) {
        let mut guard = self.cache.lock().await;
        guard.sig.clear();
        guard.updated_at = None;
        guard.data = None;
    }

    async fn fetch_gemini(&self, api_key: &str) -> (Vec<ModelloAi>, Option<String>) {
        let mut modelli = Vec::new();
        let mut seen = HashSet::new();
        let mut page_token = String::new();

        for _ in 0..10 {
            let mut url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models?key={}&pageSize=100",
                urlencoding::encode(api_key)
            );
            if !page_token.is_empty() {
                url.push_str("&pageToken=");
                url.push_str(&urlencoding::encode(&page_token));
            }

            let resp = match self
                .client
                .get(&url)
                .timeout(Duration::from_secs(10))
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => return (Vec::new(), Some(e.to_string())),
            };

            let status = resp.status().as_u16();
            let ok = resp.status().is_success();
            let text = resp.text().await.unwrap_or_default();
            let data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);

            if !ok {
                return (Vec::new(), Some(estrai_errore_http(status, &data, &text)));
            }

            if let Some(arr) = data.get("models").and_then(|v| v.as_array()) {
                for m in arr {
                    let methods = m
                        .get("supportedGenerationMethods")
                        .and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>())
                        .unwrap_or_default();
                    if !methods.contains(&"generateContent") {
                        continue;
                    }
                    let raw_name = m.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let model_id = raw_name.trim_start_matches("models/").trim().to_string();
                    if !modello_chat_valido(&model_id)
                        || modello_deprecato("gemini", &model_id, m)
                        || seen.contains(&model_id)
                    {
                        continue;
                    }
                    seen.insert(model_id.clone());
                    let label = m
                        .get("displayName")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&model_id)
                        .trim()
                        .to_string();
                    modelli.push(ModelloAi {
                        uid: format!("gemini::{model_id}"),
                        provider: "gemini".to_string(),
                        provider_label: provider_label("gemini").to_string(),
                        id: model_id,
                        label,
                    });
                }
            }

            page_token = data
                .get("nextPageToken")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if page_token.is_empty() {
                break;
            }
        }

        // Rimuove varianti `-preview` se esiste già il modello stabile equivalente
        let mut filtrati: Vec<ModelloAi> = modelli
            .into_iter()
            .filter(|m| {
                if let Some(stable) = m.id.strip_suffix("-preview") {
                    !seen.contains(stable)
                } else {
                    true
                }
            })
            .collect();
        filtrati.sort_by(confronta_modelli_gemini);
        (filtrati, None)
    }

    async fn fetch_groq(&self, api_key: &str) -> (Vec<ModelloAi>, Option<String>) {
        let resp = match self
            .client
            .get("https://api.groq.com/openai/v1/models")
            .bearer_auth(api_key)
            .timeout(Duration::from_secs(8))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => return (Vec::new(), Some(e.to_string())),
        };

        let status = resp.status().as_u16();
        let ok = resp.status().is_success();
        let text = resp.text().await.unwrap_or_default();
        let data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if !ok {
            return (Vec::new(), Some(estrai_errore_http(status, &data, &text)));
        }

        let mut seen = HashSet::new();
        let mut modelli = Vec::new();
        if let Some(arr) = data.get("data").and_then(|v| v.as_array()) {
            for m in arr {
                let mid = m.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
                let low = mid.to_lowercase();
                if mid.is_empty()
                    || seen.contains(mid)
                    || GROQ_SKIP_KEYWORDS.iter().any(|k| low.contains(k))
                    || modello_deprecato("groq", mid, m)
                {
                    continue;
                }
                seen.insert(mid.to_string());
                modelli.push(ModelloAi {
                    uid: format!("groq::{mid}"),
                    provider: "groq".to_string(),
                    provider_label: provider_label("groq").to_string(),
                    id: mid.to_string(),
                    label: mid.to_string(),
                });
            }
        }
        modelli.sort_by(|a, b| a.id.cmp(&b.id));
        (modelli, None)
    }

    async fn fetch_openai(&self, api_key: &str) -> (Vec<ModelloAi>, Option<String>) {
        let resp = match self
            .client
            .get("https://api.openai.com/v1/models")
            .bearer_auth(api_key)
            .timeout(Duration::from_secs(8))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => return (Vec::new(), Some(e.to_string())),
        };

        let status = resp.status().as_u16();
        let ok = resp.status().is_success();
        let text = resp.text().await.unwrap_or_default();
        let data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if !ok {
            return (Vec::new(), Some(estrai_errore_http(status, &data, &text)));
        }

        let mut seen = HashSet::new();
        let mut modelli = Vec::new();
        if let Some(arr) = data.get("data").and_then(|v| v.as_array()) {
            for m in arr {
                let mid = m.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
                let low = mid.to_lowercase();
                if mid.is_empty()
                    || seen.contains(mid)
                    || OPENAI_SKIP_KEYWORDS.iter().any(|k| low.contains(k))
                {
                    continue;
                }
                if !low.starts_with("gpt-")
                    && !low.starts_with("chatgpt-")
                    && !openai_o_series_regex().is_match(&low)
                {
                    continue;
                }
                if modello_deprecato("openai", mid, m) {
                    continue;
                }
                seen.insert(mid.to_string());
                modelli.push(ModelloAi {
                    uid: format!("openai::{mid}"),
                    provider: "openai".to_string(),
                    provider_label: provider_label("openai").to_string(),
                    id: mid.to_string(),
                    label: mid.to_string(),
                });
            }
        }
        modelli.sort_by(|a, b| a.id.cmp(&b.id));
        (modelli, None)
    }

    async fn fetch_anthropic(&self, api_key: &str) -> (Vec<ModelloAi>, Option<String>) {
        let mut seen = HashSet::new();
        let mut modelli = Vec::new();
        let mut after_id = String::new();

        for _ in 0..10 {
            let mut url = "https://api.anthropic.com/v1/models?limit=100".to_string();
            if !after_id.is_empty() {
                url.push_str("&after_id=");
                url.push_str(&urlencoding::encode(&after_id));
            }
            let resp = match self
                .client
                .get(&url)
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
                .timeout(Duration::from_secs(8))
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => return (Vec::new(), Some(e.to_string())),
            };

            let status = resp.status().as_u16();
            let ok = resp.status().is_success();
            let text = resp.text().await.unwrap_or_default();
            let data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            if !ok {
                return (Vec::new(), Some(estrai_errore_http(status, &data, &text)));
            }

            if let Some(arr) = data.get("data").and_then(|v| v.as_array()) {
                for m in arr {
                    let mid = m.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
                    if mid.is_empty()
                        || seen.contains(mid)
                        || modello_deprecato("anthropic", mid, m)
                    {
                        continue;
                    }
                    seen.insert(mid.to_string());
                    let label = m
                        .get("display_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(mid)
                        .trim()
                        .to_string();
                    modelli.push(ModelloAi {
                        uid: format!("anthropic::{mid}"),
                        provider: "anthropic".to_string(),
                        provider_label: provider_label("anthropic").to_string(),
                        id: mid.to_string(),
                        label,
                    });
                }
            }

            let has_more = data
                .get("has_more")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let last_id = data
                .get("last_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if !has_more || last_id.is_empty() {
                break;
            }
            after_id = last_id;
        }

        modelli.sort_by(|a, b| b.id.cmp(&a.id));
        (modelli, None)
    }

    /** Sincronizza in parallelo i modelli attivi dai provider con chiavi configurate. */
    pub async fn sync_all(
        &self,
        store: &MemoriaStore,
        notifiche: &Arc<RegistroNotifiche>,
        force_refresh: bool,
    ) -> CatalogoModelliAi {
        let imp = store.impostazioni();
        let g_key = imp.gemini_api_key.trim().to_string();
        let gr_key = imp.groq_api_key.trim().to_string();
        let oa_key = imp.openai_api_key.trim().to_string();
        let an_key = imp.anthropic_api_key.trim().to_string();
        let local_enabled = imp.local_ai_enabled;
        let local_url = imp.local_ai_url.trim().to_string();
        let sig = format!("{g_key}|{gr_key}|{oa_key}|{an_key}|{local_enabled}|{local_url}");

        let mut guard = self.cache.lock().await;
        if guard.sig == sig {
            if let Some(cached) = guard.data.clone() {
                let within_cooldown = cached.ai_online
                    && guard
                        .updated_at
                        .map(|ts| ts.elapsed() < FORCE_REFRESH_COOLDOWN)
                        .unwrap_or(false);
                if !force_refresh || within_cooldown {
                    return cached;
                }
            }
        }
        if force_refresh {
            guard.sig.clear();
            guard.updated_at = None;
            guard.data = None;
        }

        let (gem_res, groq_res, oa_res, an_res, local_res) = tokio::join!(
            async {
                if chiave_valida(&g_key) {
                    Some(self.fetch_gemini(&g_key).await)
                } else {
                    None
                }
            },
            async {
                if chiave_valida(&gr_key) {
                    Some(self.fetch_groq(&gr_key).await)
                } else {
                    None
                }
            },
            async {
                if chiave_valida(&oa_key) {
                    Some(self.fetch_openai(&oa_key).await)
                } else {
                    None
                }
            },
            async {
                if chiave_valida(&an_key) {
                    Some(self.fetch_anthropic(&an_key).await)
                } else {
                    None
                }
            },
            async {
                if local_enabled && !local_url.is_empty() {
                    match discover_local_models(&self.client, &local_url).await {
                        Ok((models, _embeds, _kind)) => {
                            let err = if models.is_empty() {
                                Some("Nessun modello chat locale trovato".to_string())
                            } else {
                                None
                            };
                            Some((models, err))
                        }
                        Err(err) => Some((Vec::new(), Some(err))),
                    }
                } else {
                    None
                }
            },
        );

        let mut tutti = Vec::new();
        let mut seen_uids = HashSet::new();
        let mut providers_status = HashMap::new();

        let mut integra = |prov_key: &str, res: Option<(Vec<ModelloAi>, Option<String>)>| {
            if let Some((lista, err)) = res {
                let count = lista.len();
                for m in lista {
                    if seen_uids.insert(m.uid.clone()) {
                        tutti.push(m);
                    }
                }
                if let Some(ref e) = err {
                    notifiche.registra("error", provider_label(prov_key), e);
                }
                providers_status.insert(
                    prov_key.to_string(),
                    ProviderStato {
                        configured: true,
                        source: Some(if err.is_some() { "error" } else { "api" }.to_string()),
                        count,
                        error: err,
                    },
                );
            } else {
                providers_status.insert(
                    prov_key.to_string(),
                    ProviderStato {
                        configured: false,
                        source: None,
                        count: 0,
                        error: Some("Chiave non configurata".to_string()),
                    },
                );
            }
        };

        integra("gemini", gem_res);
        integra("groq", groq_res);
        integra("openai", oa_res);
        integra("anthropic", an_res);
        integra("local", local_res);

        let has_api_key = store.has_any_ai_backend();
        let ai_online = providers_status
            .values()
            .any(|p| p.configured && p.source.as_deref() == Some("api") && p.error.is_none());

        notifiche.aggiorna_stato_ai(ai_online);

        let source = if !has_api_key {
            "none"
        } else if ai_online {
            "api"
        } else {
            "error"
        };

        let catalogo = CatalogoModelliAi {
            models: tutti,
            providers_status,
            source: source.to_string(),
            has_api_key,
            ai_online,
        };

        guard.sig = sig;
        guard.updated_at = Some(Instant::now());
        guard.data = Some(catalogo.clone());
        catalogo
    }

    /** Seleziona la coppia `(provider, model)` attiva rispettando la preferenza utente se disponibile. */
    pub async fn modello_attivo(
        &self,
        store: &MemoriaStore,
        notifiche: &Arc<RegistroNotifiche>,
        override_models: Option<&[ModelloAi]>,
    ) -> (String, String) {
        let imp = store.impostazioni();
        let mut provider = imp.ai_provider.trim().to_lowercase();
        if !matches!(
            provider.as_str(),
            "gemini" | "groq" | "openai" | "anthropic" | "local" | "mesh_local"
        ) {
            provider = "gemini".to_string();
        }
        let mut model = imp.ai_model.trim().to_string();
        if model.is_empty() && provider == "gemini" {
            model = imp.gemini_model.trim().to_string();
        }

        let catalog_vec;
        let tutti: &[ModelloAi] = if let Some(slice) = override_models {
            slice
        } else {
            catalog_vec = self.sync_all(store, notifiche, false).await.models;
            &catalog_vec
        };

        if !model.is_empty() {
            let expected_uid = format!("{provider}::{model}");
            if tutti.iter().any(|m| m.uid == expected_uid) {
                return (provider, model);
            }
        }
        if let Some(same_prov) = tutti.iter().find(|m| m.provider == provider) {
            return (same_prov.provider.clone(), same_prov.id.clone());
        }
        let def_uid = format!("gemini::{DEFAULT_GEMINI_MODEL}");
        if tutti.iter().any(|m| m.uid == def_uid) {
            return ("gemini".to_string(), DEFAULT_GEMINI_MODEL.to_string());
        }
        if let Some(first) = tutti.first() {
            return (first.provider.clone(), first.id.clone());
        }
        ("gemini".to_string(), DEFAULT_GEMINI_MODEL.to_string())
    }
}

// ============================================================================
// 5. Unit Test Discovery & Filtri Deprecazione
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_filtro_modelli_non_chat() {
        assert!(modello_chat_valido("gemini-4-hydrogen"));
        assert!(modello_chat_valido("gemini-3.1-flash-lite"));

        assert!(!modello_chat_valido("gemini-2.5-flash-preview-tts"));
        assert!(!modello_chat_valido("gemini-3.8-flash-lite-tts"));
        assert!(!modello_chat_valido("imagen-3.0-generate-002"));
        assert!(!modello_chat_valido("veo-2.0-generate-001"));
        assert!(!modello_chat_valido("text-embedding-004"));
        assert!(!modello_chat_valido("gemini-2.5-flash-native-audio"));
    }

    #[test]
    fn test_filtro_deprecazione_metadati_e_provider() {
        assert!(ha_metadati_deprecazione(&json!({ "active": false })));
        assert!(ha_metadati_deprecazione(&json!({ "deprecated": true })));
        assert!(ha_metadati_deprecazione(&json!({ "status": "retired" })));
        assert!(ha_metadati_deprecazione(&json!({ "deprecation_date": "2025-11-01" })));
        assert!(ha_metadati_deprecazione(&json!({
            "description": "This model is deprecated and will shut down soon"
        })));
        assert!(!ha_metadati_deprecazione(&json!({ "active": true })));

        let empty = json!({});

        // Gemini
        assert!(modello_deprecato("gemini", "gemini-1.5-pro", &empty));
        assert!(modello_deprecato("gemini", "gemini-2.0-flash", &empty));
        assert!(modello_deprecato("gemini", "gemini-2.5-pro", &empty));
        assert!(modello_deprecato("gemini", "gemini-pro", &empty));
        assert!(!modello_deprecato("gemini", "gemini-4-hydrogen", &empty));
        assert!(!modello_deprecato("gemini", "gemini-3.1-flash-lite", &empty));

        // Groq
        assert!(modello_deprecato("groq", "llama-3.3-70b-versatile", &empty));
        assert!(modello_deprecato("groq", "mixtral-8x7b-32768", &empty));
        assert!(modello_deprecato("groq", "gemma2-9b-it", &empty));
        assert!(!modello_deprecato(
            "groq",
            "meta-llama/llama-4-scout-17b-16e-instruct",
            &empty
        ));

        // OpenAI
        assert!(modello_deprecato("openai", "gpt-3.5-turbo", &empty));
        assert!(modello_deprecato("openai", "gpt-4o", &empty));
        assert!(modello_deprecato("openai", "gpt-4.1-mini", &empty));
        assert!(modello_deprecato("openai", "gpt-5-mini", &empty));
        assert!(modello_deprecato("openai", "o1", &empty));
        assert!(modello_deprecato("openai", "o3", &empty));
        assert!(!modello_deprecato("openai", "gpt-5.2", &empty));

        // Anthropic
        assert!(modello_deprecato("anthropic", "claude-3-5-sonnet-20241022", &empty));
        assert!(modello_deprecato("anthropic", "claude-sonnet-4-20250514", &empty));
        assert!(modello_deprecato("anthropic", "claude-opus-4", &empty));
        assert!(!modello_deprecato("anthropic", "claude-sonnet-4-6", &empty));
    }

    #[test]
    fn test_ordinamento_modelli_gemini() {
        let mk = |id: &str| ModelloAi {
            uid: format!("gemini::{id}"),
            provider: "gemini".to_string(),
            provider_label: provider_label("gemini").to_string(),
            id: id.to_string(),
            label: id.to_string(),
        };

        let mut list = vec![
            mk("gemma-3-27b-it"),
            mk("gemini-3.1-flash-lite"),
            mk("gemini-4-hydrogen"),
            mk("gemini-4.2-pro"),
        ];
        list.sort_by(confronta_modelli_gemini);

        let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "gemini-4-hydrogen",
                "gemini-4.2-pro",
                "gemini-3.1-flash-lite",
                "gemma-3-27b-it"
            ]
        );
    }

    #[test]
    fn test_local_ai_url_normalization_e_filtro_embedding() {
        assert_eq!(
            normalize_local_api_base(""),
            crate::types::DEFAULT_LOCAL_AI_URL
        );
        assert_eq!(
            normalize_local_api_base("127.0.0.1:11434/"),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            normalize_local_api_base("http://localhost:1234/v1/"),
            "http://localhost:1234/v1"
        );
        assert!(is_embedding_only_model("nomic-embed-text:latest"));
        assert!(is_embedding_only_model("mxbai-embed-large"));
        assert!(!is_embedding_only_model("qwen3:8b"));
        assert!(!is_embedding_only_model("llama3.2:3b"));
    }
}
