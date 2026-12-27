//! ATLAS Core - Discovery Live Modelli AI Multi-Provider e Cache di Sessione
//!
//! # Ruolo del modulo
//! Questo file costituisce il catalogo centralizzato dei modelli generativi di chat
//! disponibili per ATLAS. Interroga in parallelo gli endpoint ufficiali dei provider
//! remoti configurati (`Google Gemini`, `Groq`, `OpenAI`, `Anthropic`) e, se abilitato
//! dall'utente, l'eventuale server locale compatibile (`Ollama`, `LM Studio`, `llama.cpp`,
//! `vLLM`, `LocalAI`).
//!
//! # Architettura e flusso dati
//! 1. **Configurazione & firma cache (`sync_all`)**: legge chiavi API e stato AI locale
//!    da `MemoriaStore`, calcola una firma testuale (`sig`) della configurazione e verifica
//!    la validità della cache in memoria protetta da `AsyncMutex` (evita tempeste HTTP
//!    durante remount ravvicinati o StrictMode React grazie a `FORCE_REFRESH_COOLDOWN`).
//! 2. **Interrogazione parallela (`tokio::join!`)**: chiama in concorrenza solo i provider
//!    con chiave valida (`chiave_valida`) o endpoint locale attivo, senza alcuna lista
//!    hardcoded di modelli di fallback quando il provider è offline.
//! 3. **Filtraggio rigoroso**: esclude modelli non-chat (audio, TTS, immagini, embedding,
//!    video, safety guard) e modelli deprecati tramite ispezione sia dei metadati JSON
//!    restituiti dalle API sia di regole statiche per provider (prefissi, ID esatti, regex).
//! 4. **Normalizzazione & ordinamento**: deduplica per `uid` (`<provider>::<id>`), elimina
//!    varianti `-preview` di Gemini se esiste lo stabile equivalente e ordina per versione
//!    decrescente dando priorità a `DEFAULT_GEMINI_MODEL`.
//! 5. **Risoluzione modello attivo (`modello_attivo`)**: applica una catena di fallback
//!    deterministica per selezionare sempre la coppia `(provider, model)` utilizzabile.
//!
//! # Dipendenze rilevanti e sicurezza
//! - `MemoriaStore`: lettura di chiavi API, URL locale e preferenze utente.
//! - `RegistroNotifiche`: tracciamento errori per provider e stato globale `ai_online`.
//! - `reqwest::Client`: chiamate HTTP con timeout brevi (1.6s locale, 8-10s cloud)
//!   per non bloccare l'interfaccia utente.
//! - Le chiavi API non vengono mai loggate nei messaggi di errore o nelle notifiche.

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

/// Parole chiave presenti negli ID dei modelli Gemini/generici non adatti alla chat testuale
/// (sintesi vocale, generazione immagini/video/musica, trascrizione, embedding, agenti speciali).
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

/// Prefissi delle generazioni Gemini e Gemma ritenute deprecate o sostituite dalle release correnti.
const GEMINI_DEPRECATED_PREFIXES: &[&str] = &[
    "gemini-1.",
    "gemini-2.0-",
    "gemini-2.5-",
    "gemma-1",
    "gemma-2",
];

/// Identificativi legacy esatti di Google Gemini da nascondere dal catalogo chat.
const GEMINI_DEPRECATED_EXACT: &[&str] = &["gemini-pro", "gemini-pro-vision"];

/// Parole chiave per scartare su Groq i modelli audio (ASR/TTS) e i classificatori di sicurezza.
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

/// Prefissi dei modelli Groq ritirati o di generazioni precedenti non più consigliate.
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

/// Parole chiave OpenAI per escludere endpoint non conversazionali o modelli completamento legacy.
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

/// Prefissi di famiglie OpenAI precedenti o sostituite (serie GPT-3.5, GPT-4/4o/4.1, o1/o3/o4-mini).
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

/// Prefissi Anthropic delle versioni Claude dismesse o precedenti alle release attuali.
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

/// Identificativi Anthropic esatti di vecchie versioni base Claude 4 da escludere.
const ANTHROPIC_DEPRECATED_EXACT: &[&str] = &["claude-opus-4", "claude-sonnet-4", "claude-haiku-4"];

/// Restituisce l'etichetta leggibile per l'interfaccia utente dato il codice interno del provider.
///
/// # Parametri
/// - `provider`: identificativo normalizzato (`"gemini"`, `"groq"`, `"openai"`, `"anthropic"`,
///   `"local"`, `"mesh_local"`).
///
/// # Valore restituito
/// Stringa statica descrittiva in italiano/inglese; per valori sconosciuti ripiega su
/// `"Google Gemini"` come etichetta predefinita di sistema.
pub fn provider_label(provider: &str) -> &'static str {
    match provider {
        "gemini" => "Google Gemini",
        "groq" => "Groq (Gratuito)",
        "openrouter" => "OpenRouter (Free/Multi)",
        "openai" => "ChatGPT (OpenAI)",
        "anthropic" => "Claude (Anthropic)",
        "local" => "AI Locale (Ollama / LM Studio)",
        "mesh_local" => "Ollama Mesh (LAN)",
        _ => "Google Gemini",
    }
}

/// Normalizza l'URL base di un server AI locale garantendo schema HTTP/HTTPS e rimuovendo slash finali.
///
/// # Parametri
/// - `raw`: indirizzo inserito dall'utente (es. `"127.0.0.1:11434/"`, `"http://localhost:1234/v1/"`).
///
/// # Valore restituito
/// URL normalizzato senza slash finale; se la stringa è vuota restituisce
/// `DEFAULT_LOCAL_AI_URL` (`http://127.0.0.1:11434`). Se manca lo schema, antepone `http://`.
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

/// Determina se un identificativo modello locale appartiene alla categoria solo-embedding.
///
/// Usato durante la discovery locale per separare i modelli utilizzabili per la chat
/// da quelli destinati alla vettorizzazione RAG (`nomic-embed-*`, `mxbai-*`, `bge-*`, ecc.).
///
/// # Parametri
/// - `id`: nome o tag del modello restituito da Ollama o da `/v1/models`.
///
/// # Valore restituito
/// `true` se il modello è riconosciuto come embedding-only, `false` se trattabile come chat.
fn is_embedding_only_model(id: &str) -> bool {
    let low = id.to_lowercase();
    low.contains("embed")
        || low.starts_with("nomic-")
        || low.starts_with("mxbai-")
        || low.starts_with("bge-")
        || low.starts_with("all-minilm")
        || low.starts_with("snowflake-arctic")
}

/// Esegue la discovery live dei modelli su un server AI locale con doppio protocollo automatico.
///
/// # Flusso di discovery
/// 1. **Protocollo nativo Ollama (`/api/tags`)**: tenta prima la radice priva di `/v1`
///    con timeout rapido di `1600 ms`. Se risponde con HTTP 2xx, separa modelli chat
///    ed embedding leggendo l'array `models[].name` (o `model`).
/// 2. **Fallback OpenAI-compatible (`/v1/models`)**: se Ollama nativo non risponde o
///    restituisce errore HTTP, interroga l'endpoint standard usato da LM Studio, llama.cpp,
///    vLLM e LocalAI leggendo `data[].id`.
///
/// # Parametri
/// - `client`: client HTTP `reqwest` condiviso.
/// - `raw_url`: URL grezzo del server locale (verrà normalizzato via `normalize_local_api_base`).
///
/// # Valore restituito e casi di errore
/// Restituisce `Ok((modelli_chat, modelli_embedding, backend_kind))` dove `backend_kind` è
/// `"ollama"` oppure `"openai-compatible"`. Restituisce `Err(String)` in caso di server
/// irraggiungibile, HTTP non 2xx o JSON malformato.
pub async fn discover_local_models(
    client: &reqwest::Client,
    raw_url: &str,
) -> Result<(Vec<ModelloAi>, Vec<String>, String), String> {
    let base = normalize_local_api_base(raw_url);
    // Rimuove `/v1` finale per puntare alla radice dell'API nativa di Ollama
    let root = base.trim_end_matches("/v1");

    // 1. Tentativo nativo Ollama (`/api/tags`) con timeout breve per non rallentare il sync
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
                    // Alcune versioni espongono `name`, altre `model`: gestiamo entrambi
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

/// Cooldown minimo (15 secondi) per evitare chiamate ripetute verso Gemini/provider remoti
/// durante doppi mount in React StrictMode, aperture rapide del menu o refresh concorrenti.
const FORCE_REFRESH_COOLDOWN: Duration = Duration::from_secs(15);

/// Stato interno della cache in memoria per il catalogo modelli.
///
/// La cache è valida finché la firma `sig` (combinazione di chiavi API, flag e URL locale)
/// coincide con la configurazione corrente salvata in `MemoriaStore`.
struct CacheCatalogo {
    /// Firma serializzata di chiavi API e impostazioni AI locale associate ai dati in cache.
    sig: String,
    /// Istante dell'ultima sincronizzazione completata con successo (usato per il cooldown).
    updated_at: Option<Instant>,
    /// Snapshot del catalogo modelli restituito dall'ultima discovery.
    data: Option<CatalogoModelliAi>,
}

/// Servizio thread-safe per la discovery e la selezione del modello AI attivo.
///
/// Utilizza un `tokio::sync::Mutex` asincrono per serializzare le richieste simultanee
/// (`coalescing`): se più chiamanti invocano `sync_all` nello stesso istante, il secondo
/// trova la cache già popolata dal primo ed evita richieste HTTP duplicate.
pub struct ModelliService {
    /// Client HTTP riutilizzabile con pool di connessioni condiviso verso tutti i provider.
    client: reqwest::Client,
    /// Cache di sessione protetta da mutex asincrono per consentire `.await` durante il fetch.
    cache: AsyncMutex<CacheCatalogo>,
}

// ============================================================================
// 3. Helper Puri di Filtro & Ordinamento
// ============================================================================

/// Compila e memorizza (`OnceLock`) la regex che rileva avvisi di deprecazione nelle descrizioni.
fn deprecated_meta_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(deprecated|discontinued|retired|decommissioned|shut\s*down|no longer supported|end[- ]of[- ]life)\b")
            .expect("regex metadati deprecazione valida")
    })
}

/// Compila e memorizza la regex per escludere gli alias OpenAI legacy/superati (`gpt-4`, `gpt-5-*`).
fn openai_deprecated_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:gpt-4|gpt-5(?:$|-(?:mini|nano|pro|\d{4}-\d{2}-\d{2})))$")
            .expect("regex openai deprecati valida")
    })
}

/// Compila e memorizza la regex che riconosce i modelli di ragionamento OpenAI serie `o<numero>`.
fn openai_o_series_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^o\d").expect("regex serie o valida"))
}

/// Compila e memorizza la regex per estrarre il numero di versione semantica da `gemini-*` o `gemma-*`.
fn gemini_version_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:gemini|gemma)-(\d+(?:\.\d+)*)").expect("regex versione gemini valida")
    })
}

/// Verifica se un ID modello è idoneo alla conversazione testuale generale.
///
/// Scarta stringhe vuote e ID contenenti una qualsiasi keyword in `MODELLI_NON_CHAT_KEYWORDS`
/// (es. TTS, generazione immagini/video, embedding o endpoint audio realtime).
fn modello_chat_valido(model_id: &str) -> bool {
    let mid = model_id.trim().to_lowercase();
    if mid.is_empty() {
        return false;
    }
    !MODELLI_NON_CHAT_KEYWORDS.iter().any(|k| mid.contains(k))
}

/// Ispeziona il JSON grezzo restituito da un provider per rilevare flag o date di deprecazione.
///
/// Supporta gli schemi eterogenei di Google, OpenAI, Groq e Anthropic controllando:
/// - booleani espliciti (`active == false`, `deprecated == true`, `is_deprecated == true`);
/// - stati testuali (`state` / `status` pari a `deprecated`, `retired`, `sunset`, ecc.);
/// - campi data di dismissione non vuoti;
/// - testo descrittivo (`description`) tramite `deprecated_meta_regex`.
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

/// Stabilisce se un modello va nascosto perché deprecato via metadati o regole per provider.
///
/// # Parametri
/// - `provider`: chiave del provider (`"gemini"`, `"groq"`, `"openai"`, `"anthropic"`).
/// - `model_id`: identificativo del modello da valutare.
/// - `raw`: oggetto JSON originale restituito dall'API del provider.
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

/// Estrae i componenti numerici di versione di un modello Gemini/Gemma (es. `"gemini-3.1-flash"` → `[3, 1]`).
///
/// Restituisce un vettore vuoto se l'identificativo non espone una versione numerica riconoscibile.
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

/// Comparatore deterministico per ordinare i modelli Google Gemini dal più consigliato al più vecchio.
///
/// Criteri di precedenza applicati in ordine:
/// 1. `DEFAULT_GEMINI_MODEL` sempre in cima;
/// 2. famiglia `gemini-*` prima di `gemma-*` o alias;
/// 3. versione numerica decrescente (`4.2` prima di `4`, `3.1` prima di `3`);
/// 4. ordine lessicografico ascendente dell'ID a parità di versione.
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

/// Estrae un messaggio di errore leggibile da una risposta HTTP fallita.
///
/// Privilegia `error.message` nel corpo JSON; in assenza, usa i primi 240 caratteri
/// del testo grezzo oppure la stringa sintetica `"HTTP <status>"`.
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
    /// Crea una nuova istanza del servizio con cache vuota condividendo il client HTTP fornito.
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

    /// Azzera la cache locale per imporre una nuova interrogazione ai provider alla prossima `sync_all`.
    ///
    /// Utile dopo il salvataggio di una nuova chiave API o il cambio dell'endpoint AI locale.
    pub async fn reset_cache(&self) {
        let mut guard = self.cache.lock().await;
        guard.sig.clear();
        guard.updated_at = None;
        guard.data = None;
    }

    /// Recupera e filtra i modelli Google Gemini paginati tramite `generativelanguage.googleapis.com`.
    ///
    /// Gestisce fino a 10 pagine (`pageSize=100`), mantiene solo i modelli che supportano
    /// `generateContent`, scarta modelli non-chat/deprecati e rimuove eventuali varianti
    /// `-preview` quando nel catalogo compare già l'equivalente stabile.
    ///
    /// # Valore restituito
    /// Tupla `(modelli_ordinati, errore_opzionale)`.
    async fn fetch_gemini(&self, api_key: &str) -> (Vec<ModelloAi>, Option<String>) {
        let mut modelli = Vec::new();
        let mut seen = HashSet::new();
        let mut page_token = String::new();

        // Limite di sicurezza a 10 pagine per evitare loop infiniti in caso di `nextPageToken` anomalo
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
                    // Solo modelli invocabili per generazione contenuti testuali/multimodali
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

    /// Recupera e filtra i modelli chat attivi da Groq (`/openai/v1/models`) con autenticazione Bearer.
    ///
    /// Scarta duplicati, modelli ASR/TTS/guard (`GROQ_SKIP_KEYWORDS`) e varianti deprecate.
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

    /// Recupera e ordina i modelli **OpenRouter** (`/api/v1/models`), dando priorità assoluta
    /// ai modelli **gratuiti (`:free`)** così gli utenti non esperti possano iniziare a costo zero.
    async fn fetch_openrouter(&self, api_key: &str) -> (Vec<ModelloAi>, Option<String>) {
        let resp = match self
            .client
            .get("https://openrouter.ai/api/v1/models")
            .bearer_auth(api_key)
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
        (parse_openrouter_models(&data), None)
    }

    /// Recupera i modelli chat da un provider OpenAI-compatible extra (`mistral` / `github_models`).
    /// Se `/models` non è supportato o non restituisce modelli validi, ripiega sul modello gratuito default.
    async fn fetch_extra_openai(
        &self,
        def: &crate::selfhost_integrations::ExtraAiProviderDef,
        api_key: &str,
    ) -> (Vec<ModelloAi>, Option<String>) {
        let url = format!("{}/models", def.api_base.trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .bearer_auth(api_key)
            .timeout(Duration::from_secs(8))
            .send()
            .await;
        match resp {
            Ok(r) if r.status().is_success() => {
                let text = r.text().await.unwrap_or_default();
                let data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                let parsed = parse_extra_openai_models(def.id, def.label, &data);
                if !parsed.is_empty() {
                    return (parsed, None);
                }
            }
            Ok(r) if r.status().as_u16() == 401 || r.status().as_u16() == 403 => {
                return (
                    Vec::new(),
                    Some(format!("{} ha rifiutato la chiave (HTTP {}).", def.label, r.status())),
                );
            }
            _ => {}
        }
        // Fallback sicuro al modello gratuito dichiarato nel descrittore.
        (
            vec![ModelloAi {
                uid: format!("{}:{}", def.id, def.default_free_model),
                id: def.default_free_model.to_string(),
                label: format!("{} ({})", def.default_free_model, def.id),
                provider: def.id.to_string(),
                provider_label: def.label.to_string(),
            }],
            None,
        )
    }

    /// Recupera e filtra i modelli chat attivi da OpenAI (`/v1/models`) con autenticazione Bearer.
    ///
    /// Accetta solo le famiglie conversazionali `gpt-*`, `chatgpt-*` e serie ragionamento `o<N>`,
    /// scartando keyword multimodali/legacy e versioni deprecate.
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
                // Whitelist delle famiglie chat/reasoning supportate da `/v1/chat/completions`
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

    /// Recupera e filtra i modelli Claude attivi da Anthropic (`/v1/models`) con paginazione `after_id`.
    ///
    /// Invia gli header richiesti `x-api-key` e `anthropic-version: 2023-06-01`, itera fino a 10
    /// pagine e ordina in ordine lessicografico decrescente per mostrare prima le release recenti.
    async fn fetch_anthropic(&self, api_key: &str) -> (Vec<ModelloAi>, Option<String>) {
        let mut seen = HashSet::new();
        let mut modelli = Vec::new();
        let mut after_id = String::new();

        // Limite di sicurezza a 10 pagine contro eventuali loop di paginazione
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

        // Ordinamento decrescente per far comparire in alto le versioni Claude più recenti
        modelli.sort_by(|a, b| b.id.cmp(&a.id));
        (modelli, None)
    }

    /// Sincronizza in parallelo i modelli attivi da tutti i provider configurati e dall'AI locale.
    ///
    /// # Flusso e politica di cache
    /// - Costruisce la firma `sig` dalle chiavi API e dai parametri locali correnti.
    /// - Se `force_refresh` è `false` (o se è attivo `FORCE_REFRESH_COOLDOWN` su un catalogo
    ///   già online), restituisce lo snapshot in cache senza effettuare nuove richieste di rete.
    /// - Interroga concorrentemente Gemini, Groq, OpenAI, Anthropic e l'endpoint locale tramite
    ///   `tokio::join!`, deduplicando i risultati per `uid`.
    /// - Aggiorna `RegistroNotifiche` con eventuali errori per provider e lo stato globale `ai_online`.
    ///
    /// # Parametri
    /// - `store`: sorgente delle chiavi API e delle impostazioni locali.
    /// - `notifiche`: registro condiviso per segnalare errori HTTP o offline/online.
    /// - `force_refresh`: se `true`, invalida la cache (rispettando il cooldown anti-burst se online).
    ///
    /// # Effetti collaterali
    /// Esegue chiamate HTTP esterne/locali, aggiorna `self.cache` e registra eventi in `notifiche`.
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
        let or_key = store
            .get_secret("openrouter_api_key")
            .unwrap_or_default()
            .trim()
            .to_string();
        let mistral_key = store
            .get_secret("mistral_api_key")
            .unwrap_or_default()
            .trim()
            .to_string();
        let gh_key = store
            .get_secret("github_models_api_key")
            .unwrap_or_default()
            .trim()
            .to_string();
        let local_enabled = imp.local_ai_enabled;
        let local_url = imp.local_ai_url.trim().to_string();
        // Firma univoca della configurazione: qualsiasi cambio di chiave o URL invalida la cache
        let sig = format!("{g_key}|{gr_key}|{oa_key}|{an_key}|{or_key}|{mistral_key}|{gh_key}|{local_enabled}|{local_url}");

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

        // Interrogazione parallela di tutti i backend configurati per minimizzare la latenza totale

        let (gem_res, groq_res, oa_res, an_res, or_res, mistral_res, gh_res, local_res) = tokio::join!(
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
                if chiave_valida(&or_key) {
                    Some(self.fetch_openrouter(&or_key).await)
                } else {
                    None
                }
            },
            async {
                if chiave_valida(&mistral_key) {
                    let def = crate::selfhost_integrations::EXTRA_AI_PROVIDERS
                        .iter()
                        .find(|p| p.id == "mistral");
                    match def {
                        Some(d) => Some(self.fetch_extra_openai(d, &mistral_key).await),
                        None => None,
                    }
                } else {
                    None
                }
            },
            async {
                if chiave_valida(&gh_key) {
                    let def = crate::selfhost_integrations::EXTRA_AI_PROVIDERS
                        .iter()
                        .find(|p| p.id == "github_models");
                    match def {
                        Some(d) => Some(self.fetch_extra_openai(d, &gh_key).await),
                        None => None,
                    }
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

        // Helper locale per consolidare esito, deduplica per `uid` e stato diagnostico di ciascun provider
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
        integra("openrouter", or_res);
        integra("mistral", mistral_res);
        integra("github_models", gh_res);
        integra("local", local_res);

        let has_api_key = store.has_any_ai_backend();
        // Il sistema è considerato online se almeno un backend configurato ha risposto senza errori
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

        // Salva lo snapshot in cache insieme alla firma e al timestamp corrente
        guard.sig = sig;
        guard.updated_at = Some(Instant::now());
        guard.data = Some(catalogo.clone());
        catalogo
    }

    /// Seleziona la coppia `(provider, model)` attiva rispettando la preferenza utente se disponibile.
    ///
    /// # Ordine di fallback deterministico
    /// 1. Preferenza esatta `<provider>::<model>` salvata dall'utente se presente nel catalogo;
    /// 2. Primo modello disponibile dello stesso provider selezionato;
    /// 3. `gemini::<DEFAULT_GEMINI_MODEL>` se presente nel catalogo live;
    /// 4. Primo modello disponibile in assoluto tra tutti i provider online;
    /// 5. Ripiego nominale `("gemini", DEFAULT_GEMINI_MODEL)` a catalogo vuoto.
    ///
    /// # Parametri
    /// - `store`: impostazioni persistenti con `ai_provider`, `ai_model` e `gemini_model`.
    /// - `notifiche`: usato se occorre invocare `sync_all` per ottenere il catalogo live.
    /// - `override_models`: elenco già caricato dal chiamante per evitare una seconda lettura.
    pub async fn modello_attivo(
        &self,
        store: &MemoriaStore,
        notifiche: &Arc<RegistroNotifiche>,
        override_models: Option<&[ModelloAi]>,
    ) -> (String, String) {
        let imp = store.impostazioni();
        let mut provider = imp.ai_provider.trim().to_lowercase();
        // Normalizza eventuali valori obsoleti o non supportati sul provider predefinito Gemini
        if !matches!(
            provider.as_str(),
            "gemini" | "groq" | "openai" | "anthropic" | "openrouter" | "local" | "mesh_local"
        ) {
            provider = "gemini".to_string();
        }
        let mut model = imp.ai_model.trim().to_string();
        // Compatibilità con la chiave legacy `gemini_model` se `ai_model` non è stato impostato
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

    /// Verifica che `modello_chat_valido` accetti i modelli chat correnti e scarti audio/immagini/embedding.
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

    /// Verifica il rilevamento di deprecazione tramite metadati JSON e regole statiche per tutti i provider.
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

    /// Verifica che `DEFAULT_GEMINI_MODEL` abbia priorità massima seguito da `gemini-*` decrescenti e `gemma-*`.
    #[test]
    fn test_ordinamento_modelli_gemini() {
        let mk = |id: &str| ModelloAi {
            uid: format!("gemini::{id}"),
            provider: "gemini".to_string(),
            provider_label: provider_label("gemini").to_string(),
            id: id.to_string(),
            label: id.to_string(),
        };

        let mut list = [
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

    /// Verifica la normalizzazione dell'URL AI locale e la classificazione dei modelli solo-embedding.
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

    #[test]
    fn test_openrouter_oauth_url_e_model_parser() {
        let start = openrouter_start_oauth(Some("http://127.0.0.1:47821/openrouter/callback"));
        assert!(start.auth_url.starts_with("https://openrouter.ai/auth?"));
        assert!(start.auth_url.contains("code_challenge_method=S256"));
        assert_eq!(
            extract_openrouter_code("http://127.0.0.1:47821/openrouter/callback?code=or_abc123&x=1")
                .as_deref(),
            Some("or_abc123")
        );
        assert_eq!(
            extract_openrouter_code("http://127.0.0.1:47821/?code=or_frag99#top").as_deref(),
            Some("or_frag99")
        );

        let sample = serde_json::json!({
            "data": [
                { "id": "openai/gpt-4o-mini", "name": "GPT-4o mini" },
                { "id": "deepseek/deepseek-r1:free", "name": "DeepSeek R1 (free)" },
                { "id": "meta-llama/llama-3.3-70b-instruct:free", "name": "Llama 3.3 70B (free)" }
            ]
        });
        let parsed = parse_openrouter_models(&sample);
        assert_eq!(parsed.len(), 3);
        assert!(parsed[0].id.ends_with(":free"), "i modelli gratuiti :free devono apparire per primi");
        assert!(parsed[1].id.ends_with(":free"));
        assert_eq!(parsed[0].provider, "openrouter");
    }

    #[test]
    fn test_parse_extra_openai_models() {
        let sample = serde_json::json!({
            "data": [
                { "id": "mistral-small-latest" },
                { "id": "mistral-embed" },
                { "id": "open-mistral-nemo" }
            ]
        });
        let parsed = parse_extra_openai_models("mistral", "Mistral AI", &sample);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].provider, "mistral");
        assert!(parsed.iter().all(|m| !m.id.contains("embed")));
    }
}

// ============================================================================
// 8. OpenRouter OAuth 2.0 PKCE S256 & Parser Modelli (Fase 42, v7.8.0)
// ============================================================================

/// Chiave nel Vault cifrato AES-256-GCM per la API key OpenRouter ottenuta via OAuth PKCE.
pub const OPENROUTER_VAULT_KEY: &str = "openrouter_api_key";

/// Verifier PKCE temporaneo custodito solo in RAM (nessuna scrittura su disco).
static OPENROUTER_PKCE_VERIFIER: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
    std::sync::OnceLock::new();

/// Risultato dell'avvio del login browser OAuth PKCE OpenRouter.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OpenRouterAuthStart {
    pub auth_url: String,
    pub callback_url: String,
}

/// Stato pubblico della connessione OpenRouter (la chiave completa non lascia mai il backend).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OpenRouterStatus {
    pub connected: bool,
    pub key_masked: String,
}

/// Genera la coppia PKCE `S256` (riutilizzando `cloud_sync::generate_pkce_pair`) e
/// restituisce l'URL ufficiale OpenRouter da aprire nel browser di sistema.
pub fn openrouter_start_oauth(callback_url: Option<&str>) -> OpenRouterAuthStart {
    let (verifier, challenge) = crate::cloud_sync::generate_pkce_pair();
    let lock = OPENROUTER_PKCE_VERIFIER.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(verifier);
    }
    let cb = callback_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("http://127.0.0.1:47821/")
        .to_string();
    let enc_cb: String = cb
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    let auth_url = format!(
        "https://openrouter.ai/auth?callback_url={enc_cb}&code_challenge={challenge}&code_challenge_method=S256"
    );
    OpenRouterAuthStart {
        auth_url,
        callback_url: cb,
    }
}

/// Estrae il parametro `code` dall'URL di redirect OpenRouter oppure accetta il codice nudo.
pub(crate) fn extract_openrouter_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(idx) = trimmed.find("code=") {
        let rest = &trimmed[idx + 5..];
        // Estrae il valore del solo parametro `code`, troncando eventuali
        // parametri successivi (`&...`) o frammenti di navigazione (`#...`).
        let val = rest
            .split(['&', '#'])
            .next()
            .unwrap_or("")
            .trim();
        if !val.is_empty() {
            return Some(val.to_string());
        }
        return None;
    }
    if !trimmed.contains(' ') && !trimmed.contains('/') && !trimmed.contains('?') {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Scambia il codice OAuth PKCE con una chiave personale OpenRouter (`POST /api/v1/auth/keys`)
/// e la salva esclusivamente nel Vault cifrato AES-256-GCM.
pub async fn openrouter_finish_oauth(
    client: &reqwest::Client,
    store: &MemoriaStore,
    code_or_url: &str,
) -> Result<OpenRouterStatus, String> {
    let code = extract_openrouter_code(code_or_url)
        .ok_or_else(|| "Codice OAuth OpenRouter non valido: incolla l'URL di ritorno o il parametro code.".to_string())?;
    // Clona il `code_verifier` invece di rimuoverlo subito dalla RAM: se la chiamata
    // HTTP fallisce per timeout/rete o l'utente incolla un URL troncato, può ritentare
    // senza perdere la sessione PKCE già autorizzata nel browser.
    let verifier = OPENROUTER_PKCE_VERIFIER
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .ok_or_else(|| "Sessione di accesso OpenRouter scaduta o app riavviata: premi prima 'Accedi con OpenRouter ↗'.".to_string())?;

    let resp = client
        .post("https://openrouter.ai/api/v1/auth/keys")
        .timeout(Duration::from_secs(12))
        .json(&serde_json::json!({
            "code": code,
            "code_verifier": verifier,
            "code_challenge_method": "S256"
        }))
        .send()
        .await
        .map_err(|e| format!("Errore rete scambio chiave OpenRouter: {e}"))?;
    let status = resp.status();
    let json: Value = resp
        .json()
        .await
        .map_err(|e| format!("Risposta JSON OpenRouter non valida: {e}"))?;
    if !status.is_success() {
        let msg = json
            .pointer("/error/message")
            .or_else(|| json.get("message"))
            .and_then(|v| v.as_str())
            .unwrap_or("autorizzazione scaduta o rifiutata");
        return Err(format!("OpenRouter ha rifiutato il login (HTTP {status}: {msg})."));
    }
    let key = json
        .get("key")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Chiave API mancante nella risposta di OpenRouter.".to_string())?;

    store
        .save_secret(OPENROUTER_VAULT_KEY, key)
        .map_err(|e| e.to_string())?;
    // Consuma il verifier PKCE solo dopo il salvataggio riuscito della chiave nel Vault
    // cifrato, garantendo che non resti in memoria un segreto monouso già utilizzato.
    if let Some(lock) = OPENROUTER_PKCE_VERIFIER.get() {
        if let Ok(mut g) = lock.lock() {
            *g = None;
        }
    }
    Ok(openrouter_status(store))
}

/// Restituisce lo stato mascherato della connessione OpenRouter salvata nel Vault.
pub fn openrouter_status(store: &MemoriaStore) -> OpenRouterStatus {
    match store.get_secret(OPENROUTER_VAULT_KEY) {
        Some(k) if chiave_valida(&k) => {
            let tail: String = k.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
            OpenRouterStatus {
                connected: true,
                key_masked: format!("sk-or-••••{tail}"),
            }
        }
        _ => OpenRouterStatus {
            connected: false,
            key_masked: String::new(),
        },
    }
}

/// Disconnette OpenRouter eliminando la chiave dal Vault cifrato locale.
pub fn openrouter_disconnect(store: &MemoriaStore) -> OpenRouterStatus {
    let _ = store.delete_secret(OPENROUTER_VAULT_KEY);
    OpenRouterStatus {
        connected: false,
        key_masked: String::new(),
    }
}

/// Estrae modelli chat da un endpoint `/models` OpenAI-compatible generico (`mistral`, `github_models`).
pub(crate) fn parse_extra_openai_models(
    provider_id: &str,
    provider_label_str: &str,
    data: &Value,
) -> Vec<ModelloAi> {
    let Some(arr) = data
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| data.as_array())
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in arr {
        let mid = item
            .get("id")
            .or_else(|| item.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let low = mid.to_ascii_lowercase();
        if mid.is_empty()
            || low.contains("embed")
            || low.contains("whisper")
            || low.contains("tts")
            || !seen.insert(mid.to_string())
        {
            continue;
        }
        out.push(ModelloAi {
            uid: format!("{provider_id}:{mid}"),
            id: mid.to_string(),
            label: mid.to_string(),
            provider: provider_id.to_string(),
            provider_label: provider_label_str.to_string(),
        });
        if out.len() >= 25 {
            break;
        }
    }
    out
}

/// Converte il catalogo JSON `/api/v1/models` di OpenRouter dando priorità ai modelli gratuiti (`:free`).
pub(crate) fn parse_openrouter_models(data: &Value) -> Vec<ModelloAi> {
    let Some(arr) = data.get("data").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut free = Vec::new();
    let mut paid = Vec::new();
    let mut seen = HashSet::new();
    for m in arr {
        let mid = m.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
        if mid.is_empty() || !seen.insert(mid.to_string()) {
            continue;
        }
        let raw_name = m
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(mid);
        let is_free = mid.ends_with(":free");
        let label = if is_free && !raw_name.to_ascii_lowercase().contains("free") {
            format!("{raw_name} (Free)")
        } else {
            raw_name.to_string()
        };
        let item = ModelloAi {
            uid: format!("openrouter::{mid}"),
            provider: "openrouter".to_string(),
            provider_label: provider_label("openrouter").to_string(),
            id: mid.to_string(),
            label,
        };
        if is_free {
            if free.len() < 25 {
                free.push(item);
            }
        } else if paid.len() < 15 {
            paid.push(item);
        }
    }
    free.extend(paid);
    free
}
