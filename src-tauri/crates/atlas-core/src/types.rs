//! ATLAS Core — Tipi, Modelli Dati ed Errori di Dominio
//!
//! ## Ruolo del modulo
//! Definisce il contratto dati condiviso dell'intero backend `atlas-core`, mantenendo parità
//! 1:1 con `frontend/src/core/types.ts` e con lo schema di persistenza SQLite / JSON legacy
//! (`memoria_atlas.json`).
//!
//! ## Convenzioni architetturali di serializzazione (`serde`)
//! - Quasi tutte le struct applicano `#[serde(default)]` così che payload parziali o backup
//!   generati da versioni precedenti vengano deserializzati senza errori di campo mancante.
//! - I campi opzionali di sola presentazione usano `#[serde(skip_serializing_if = "Option::is_none")]`
//!   per ridurre il peso del JSON trasmesso via Tauri IPC, Web Bridge ed FFI.
//! - `ValoreMetrico` usa `#[serde(untagged)]` per rappresentare in modo trasparente valori
//!   numerici reali o il segnaposto testuale `"--"` quando un dato meteo non è disponibile.
//!
//! ## Dipendenze rilevanti
//! - `serde`: serializzazione/deserializzazione JSON cross-layer.
//! - `thiserror`: definizione ergonomica di `AtlasError`.
//! - `std::collections::HashMap`: mappa stato dei provider AI.
//!
//! ## Vincoli di compatibilità
//! Modificare nomi di campi o varianti enum implica aggiornare in sincrono il frontend
//! TypeScript (`frontend/src/core/types.ts`) e gli eventuali wrapper FFI.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

// ============================================================================
// 1. Costanti Predefinite ed Errori di Dominio
// ============================================================================

/// Modello Gemini predefinito usato quando l'utente non ha selezionato un altro ID.
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-4-hydrogen";
/// Endpoint locale predefinito di Ollama per l'esecuzione AI offline-first.
pub const DEFAULT_LOCAL_AI_URL: &str = "http://localhost:11434";
/// Località meteo di ripiego utilizzata in assenza di coordinate GPS o città configurata.
pub const DEFAULT_CITTA_METEO: &str = "Palermo";
/// Voce TTS predefinita per la sintesi vocale dell'assistente.
pub const DEFAULT_VOCE_ATLAS: &str = "Kore";
/// Scorciatoia globale predefinita multipiattaforma per richiamare rapidamente ATLAS.
pub const DEFAULT_HOTKEY_COMBO: &str = "CommandOrControl+Shift+Space";
/// Messaggio di stato mostrato nel centro notifiche quando nessuna chiave AI risulta operativa.
pub const MSG_CHIAVI_API_OFFLINE: &str =
    "Chiavi API mancanti o non valide: inserire o verificare le chiavi API salvate nel sistema";

/// Errore di dominio unificato restituito dai servizi e dalla facciata `AtlasCore`.
#[derive(Debug, Error)]
pub enum AtlasError {
    /// Errore di lettura/scrittura su filesystem o storage locale.
    #[error("Errore I/O memoria: {0}")]
    Io(#[from] std::io::Error),
    /// Errore di serializzazione o parsing JSON.
    #[error("Errore serializzazione JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// Errore di trasporto o risposta HTTP da `reqwest`.
    #[error("Errore rete HTTP: {0}")]
    Http(#[from] reqwest::Error),
    /// Errore applicativo leggibile destinato direttamente alla UI o al chiamante.
    #[error("{0}")]
    Messaggio(String),
}

/// Alias standard per i risultati restituiti dalle API di `atlas-core`.
pub type AtlasResult<T> = Result<T, AtlasError>;

/// Valore meteo numerico (intero/decimale) oppure segnaposto testuale (es. `"--"`).
///
/// L'attributo `#[serde(untagged)]` evita l'incapsulamento JSON a oggetto,
/// producendo direttamente numeri o stringhe compatibili con il frontend TS.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ValoreMetrico {
    /// Misura arrotondata a numero intero (es. temperatura in °C o umidità %).
    Intero(i64),
    /// Misura in virgola mobile per grandezze non arrotondate.
    Decimale(f64),
    /// Valore testuale alternativo o segnaposto `"--"` in caso di dato mancante.
    Testo(String),
}

// ============================================================================
// 2. Tipi Conversazione, Memoria e Impostazioni
// ============================================================================

/// Riferimento a una sorgente web allegata a una risposta dell'assistente.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FonteWeb {
    /// Titolo leggibile della pagina o dell'articolo.
    pub title: String,
    /// URL completo della fonte.
    pub url: String,
}

/// Singolo messaggio scambiato nella conversazione attiva o archiviato in una chat salvata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessaggioChat {
    /// Identificativo opzionale univoco del messaggio per operazioni di UI/diff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Ruolo mittente (tipicamente `"user"`, `"assistant"` o `"system"`).
    pub role: String,
    /// Contenuto testuale (Markdown supportato lato frontend).
    pub text: String,
    /// Orario formattato per la visualizzazione nella bolla chat.
    pub time: String,
    /// Eventuali fonti web usate per grounding della risposta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fonti: Option<Vec<FonteWeb>>,
    /// Indica se il messaggio è un avviso di sistema (rinominato in camelCase `isSystem` in JSON).
    #[serde(rename = "isSystem", default, skip_serializing_if = "Option::is_none")]
    pub is_system: Option<bool>,
    /// Etichetta dello stadio di esecuzione AI (es. fallback locale/cloud).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_stage: Option<String>,
    /// Nome leggibile del provider/modello che ha generato la risposta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_provider_label: Option<String>,
}

/// Conversazione completa archiviata nello storico SQLite insieme ai relativi appunti.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatSalvata {
    /// Identificativo univoco della chat archiviata.
    pub id: String,
    /// Titolo sintetico mostrato nella cronologia.
    pub titolo: String,
    /// Timestamp ISO/formattato di creazione.
    #[serde(default)]
    pub creata_il: String,
    /// Timestamp dell'ultimo aggiornamento o salvataggio.
    #[serde(default)]
    pub aggiornata_il: String,
    /// Elenco ordinato dei messaggi appartenenti alla chat.
    #[serde(default)]
    pub messaggi: Vec<MessaggioChat>,
    /// Appunti locali contestuali associati a questa conversazione.
    #[serde(default)]
    pub appunti: Vec<FattoMemoria>,
}

/// Metadati leggeri di una chat salvata per il rendering veloce della lista laterale.
///
/// I campi `messaggi` e `appunti` vengono popolati solo quando il chiamante richiede
/// esplicitamente l'apertura della singola chat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatSalvataMeta {
    pub id: String,
    pub titolo: String,
    #[serde(default)]
    pub creata_il: String,
    #[serde(default)]
    pub aggiornata_il: String,
    #[serde(default)]
    pub count: usize,
    #[serde(default)]
    pub appunti_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messaggi: Option<Vec<MessaggioChat>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appunti: Option<Vec<FattoMemoria>>,
}

/// Singolo appunto o fatto memorizzato esplicitamente dall'utente.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FattoMemoria {
    /// Identificativo numerico progressivo dell'appunto.
    pub id: u64,
    /// Data leggibile di inserimento.
    pub data: String,
    /// Contenuto testuale dell'appunto.
    pub testo: String,
}

/// Preferenze di localizzazione meteo salvate dall'utente.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MeteoSetting {
    /// Modalità di risoluzione: `"auto"` (GPS/default) oppure `"manuale"`.
    pub modo: String,
    /// Nome città scelto manualmente dall'utente.
    pub citta: String,
    /// Latitudine opzionale associata alla scelta manuale.
    pub lat: Option<f64>,
    /// Longitudine opzionale associata alla scelta manuale.
    pub lon: Option<f64>,
    /// Etichetta visualizzata della località selezionata.
    pub nome: String,
}

impl Default for MeteoSetting {
    fn default() -> Self {
        Self {
            modo: "auto".to_string(),
            citta: String::new(),
            lat: None,
            lon: None,
            nome: String::new(),
        }
    }
}

/// Configurazione utente completa persistita localmente tra SQLite e Vault cifrato.
///
/// Nota sicurezza: le chiavi API non devono mai essere committate né esportate in chiaro;
/// in runtime vengono hydrate dal Vault cifrato AES-256-GCM.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Impostazioni {
    pub voce: String,
    pub voce_attiva: bool,
    pub ragionamento_rapido: bool,
    pub hotkey_attiva: bool,
    pub hotkey_combo: String,
    pub modo_tema: String,
    pub layout: String,
    pub colore: String,
    pub font: String,
    pub ai_provider: String,
    pub ai_model: String,
    pub gemini_model: String,
    pub gemini_api_key: String,
    pub groq_api_key: String,
    pub openai_api_key: String,
    pub anthropic_api_key: String,
    pub local_ai_enabled: bool,
    pub local_ai_url: String,
    pub rag_auto_inject: bool,
    pub nome_utente: String,
    pub citta_default: String,
    pub meteo: MeteoSetting,
}

impl Default for Impostazioni {
    fn default() -> Self {
        Self {
            voce: DEFAULT_VOCE_ATLAS.to_string(),
            voce_attiva: true,
            ragionamento_rapido: true,
            hotkey_attiva: false,
            hotkey_combo: DEFAULT_HOTKEY_COMBO.to_string(),
            modo_tema: "scuro".to_string(),
            layout: "classic".to_string(),
            colore: "holo-cyan".to_string(),
            font: "holo-hud".to_string(),
            ai_provider: "gemini".to_string(),
            ai_model: DEFAULT_GEMINI_MODEL.to_string(),
            gemini_model: DEFAULT_GEMINI_MODEL.to_string(),
            gemini_api_key: String::new(),
            groq_api_key: String::new(),
            openai_api_key: String::new(),
            anthropic_api_key: String::new(),
            local_ai_enabled: false,
            local_ai_url: DEFAULT_LOCAL_AI_URL.to_string(),
            rag_auto_inject: true,
            nome_utente: String::new(),
            citta_default: DEFAULT_CITTA_METEO.to_string(),
            meteo: MeteoSetting::default(),
        }
    }
}

/// Snapshot radice della memoria utente (usato anche per migrazione da `memoria_atlas.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoriaAtlas {
    pub fatti: Vec<FattoMemoria>,
    pub conversazione: Vec<MessaggioChat>,
    pub chat_salvate: Vec<ChatSalvata>,
    pub chat_attiva_id: Option<String>,
    pub session_id: String,
    pub session_updated_at: String,
    pub voce: Option<String>,
    pub impostazioni: Impostazioni,
}

impl Default for MemoriaAtlas {
    fn default() -> Self {
        Self {
            fatti: Vec::new(),
            conversazione: Vec::new(),
            chat_salvate: Vec::new(),
            chat_attiva_id: None,
            session_id: String::new(),
            session_updated_at: String::new(),
            voce: Some(DEFAULT_VOCE_ATLAS.to_string()),
            impostazioni: Impostazioni::default(),
        }
    }
}

/// Payload compatto della memoria attiva esposto al frontend ad ogni aggiornamento chat/note.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoriaPayload {
    pub fatti: Vec<FattoMemoria>,
    pub conversazione: Vec<MessaggioChat>,
    pub chat_salvate: Vec<ChatSalvataMeta>,
    pub chat_attiva_id: Option<String>,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub session_updated_at: String,
}

// ============================================================================
// 3. Tipi Modelli AI e Streaming
// ============================================================================

/// Descrizione normalizzata di un singolo modello AI disponibile (cloud, locale o Mesh LAN).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelloAi {
    /// Identificativo univoco composito `"{provider}::{id}"`.
    pub uid: String,
    /// Codice provider (`"gemini"`, `"groq"`, `"openai"`, `"anthropic"`, `"local"`, ecc.).
    pub provider: String,
    /// Nome leggibile del provider per la UI.
    pub provider_label: String,
    /// Identificativo nativo del modello lato API provider.
    pub id: String,
    /// Etichetta leggibile mostrata nel selettore modelli.
    pub label: String,
}

/// Stato diagnostico di un singolo provider AI durante la sincronizzazione modelli.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderStato {
    pub configured: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub count: usize,
    pub error: Option<String>,
}

/// Catalogo aggregato dei modelli utilizzabili e stato globale di raggiungibilità AI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogoModelliAi {
    pub models: Vec<ModelloAi>,
    pub providers_status: HashMap<String, ProviderStato>,
    pub source: String,
    pub has_api_key: bool,
    pub ai_online: bool,
}

/// Evento incrementale emesso durante lo streaming SSE di `AtlasCore::stream_chat`.
///
/// Il campo `event_type` (serializzato come `"type"`) discrimina la fase:
/// `"delta"`, `"done"`, `"error"`, `"status"` o eventuale richiesta di `pending_action`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamEvent {
    #[serde(rename = "type")]
    pub event_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub risposta: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fonti: Option<Vec<FonteWeb>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub azione: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_action: Option<PendingAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_steps: Option<Vec<AgentPlanStep>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nome_utente: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_stage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slm_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_provider_label: Option<String>,
}

/// Flag booleani rapidi che indicano quali provider AI risultano configurati.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProvidersFlag {
    pub gemini: bool,
    pub groq: bool,
    pub openai: bool,
    pub anthropic: bool,
    pub local: bool,
}

/// Stato derivato e risolto a runtime a partire dalle impostazioni salvate e dal catalogo modelli.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImpostazioniRisolte {
    pub nome_utente: String,
    pub nome_sistema: String,
    pub nome_richiesto: bool,
    pub ai_provider: String,
    pub ai_model: String,
    pub ai_uid: String,
    pub gemini_model: String,
    pub citta_default: String,
    pub meteo_valido: bool,
    pub has_api_key: bool,
    pub ai_online: bool,
    pub models_catalog: CatalogoModelliAi,
    pub providers: ProvidersFlag,
}

/// Risposta completa impostazioni che unisce in JSON piatto (`flatten`) le preferenze base
/// al sotto-oggetto `resolved` calcolato a runtime.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImpostazioniComplete {
    #[serde(flatten)]
    pub base: Impostazioni,
    pub resolved: ImpostazioniRisolte,
}

// ============================================================================
// 4. Tipi Meteo, Sistema, Voci e Notifiche
// ============================================================================

/// Previsione giornaliera sintetica normalizzata da Open-Meteo o dal fallback `wttr.in`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherForecastDay {
    /// Data ISO (`YYYY-MM-DD`).
    pub date: String,
    /// Temperatura minima prevista (°C o `"--"`).
    pub min_c: ValoreMetrico,
    /// Temperatura massima prevista (°C o `"--"`).
    pub max_c: ValoreMetrico,
    /// Descrizione sintetica in italiano (es. `"Sereno"`, `"Pioggia"`).
    pub desc: String,
    /// Codice icona compatibile WWO usato dal frontend.
    pub weather_code: String,
    /// Probabilità massima di precipitazione in percentuale (0..=100).
    pub rain_chance: i64,
    /// Velocità massima del vento in km/h (o `"--"`).
    pub wind_kmph: ValoreMetrico,
}

/// Dati di qualità dell'aria e pollini restituiti da Open-Meteo Air Quality API (100% gratuito, zero chiavi).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AirQualityData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub european_aqi: Option<i64>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pm2_5: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pm10: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ozone: Option<f64>,
    pub pollen_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alder_pollen: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub birch_pollen: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grass_pollen: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub olive_pollen: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ragweed_pollen: Option<f64>,
}

/// Snapshot meteo completo (condizioni attuali, astronomia giornaliera e 3 giorni di previsioni).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherData {
    pub citta: String,
    pub temp_c: ValoreMetrico,
    pub feels_like_c: ValoreMetrico,
    pub humidity: ValoreMetrico,
    pub wind_kmph: ValoreMetrico,
    pub desc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weather_code: Option<String>,
    pub gps: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sunrise: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sunset: Option<String>,
    #[serde(default)]
    pub forecast: Vec<WeatherForecastDay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub air_quality: Option<AirQualityData>,
    pub ok: bool,
    #[serde(default)]
    pub cached: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_at: Option<String>,
}

/// Voce di autocompletamento località restituita da Open-Meteo Geocoding o Nominatim.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherSuggestion {
    pub name: String,
    pub admin1: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

/// Metriche istantanee di telemetria hardware e stato di esecuzione del backend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemStats {
    pub cpu: f64,
    pub ram_percent: f64,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub disk_percent: f64,
    pub disk_used_gb: f64,
    pub disk_total_gb: f64,
    pub battery_percent: Option<f64>,
    pub battery_plugged: Option<bool>,
    pub uptime_seconds: u64,
}

/// Applicazione di sistema o installata rilevata localmente oppure inviata dal client nativo.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub target: String,
    pub category: String,
}

/// Profilo hardware, OS e runtime del dispositivo corrente (incluso il catalogo app).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeviceProfile {
    pub device_kind: String,
    pub device_label: String,
    pub os_name: String,
    pub os_version: String,
    pub arch: String,
    pub host_name: String,
    pub manufacturer: String,
    pub cpu_brand: String,
    pub cpu_cores: usize,
    pub ram_total_gb: f64,
    pub ram_available_gb: f64,
    pub disk_total_gb: f64,
    pub disk_free_gb: f64,
    pub installed_apps_count: usize,
    pub installed_apps: Vec<InstalledApp>,
    pub runtime: String,
}

/// Patch parziale inviata da WebView o client nativi (Android/Fire TV/iOS) per aggiornare
/// il profilo hardware reale e il catalogo app quando Rust non può accedervi direttamente.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeviceContextOverride {
    pub device_kind: Option<String>,
    pub device_label: Option<String>,
    pub os_name: Option<String>,
    pub os_version: Option<String>,
    pub arch: Option<String>,
    pub host_name: Option<String>,
    pub manufacturer: Option<String>,
    pub cpu_brand: Option<String>,
    pub cpu_cores: Option<usize>,
    pub ram_total_gb: Option<f64>,
    pub ram_available_gb: Option<f64>,
    pub disk_total_gb: Option<f64>,
    pub disk_free_gb: Option<f64>,
    pub installed_apps: Option<Vec<InstalledApp>>,
    pub runtime: Option<String>,
}

/// Esito della richiesta di avvio applicazione (`delegated_to_client = true` su Android).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchAppResponse {
    pub ok: bool,
    pub app_name: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub delegated_to_client: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceItem {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoicesPayload {
    pub voices: Vec<VoiceItem>,
    pub current: String,
}

/// Singola notifica gestita dal ring-buffer di `RegistroNotifiche`.
///
/// Nota: `id == 0` identifica la notifica sintetica di chiavi API offline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificaSistema {
    pub id: u64,
    pub livello: String,
    pub sorgente: String,
    pub messaggio: String,
    pub timestamp: i64,
    pub ora: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConteggioNotifiche {
    pub error: usize,
    pub warning: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotifichePayload {
    pub items: Vec<NotificaSistema>,
    pub counts: ConteggioNotifiche,
    pub level: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedChatsResponse {
    pub chats: Vec<ChatSalvataMeta>,
    pub active_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewChatResponse {
    pub ok: bool,
    pub salvata: Option<ChatSalvataMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenSavedChatResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<ChatSalvataMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteChatResponse {
    pub eliminata: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectVoiceResponse {
    pub ok: bool,
    pub current: String,
}

// ============================================================================
// 5. Tipi Android Auto, Vega OS & FFI Rapida
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickAskResponse {
    pub ok: bool,
    pub risposta: String,
    #[serde(default)]
    pub fonti: Vec<FonteWeb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub azione: Option<String>,
    pub nome_utente: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarCardItem {
    pub id: String,
    pub titolo: String,
    pub sottotitolo: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarCardsPayload {
    pub ai_online: bool,
    pub has_api_key: bool,
    pub citta_default: String,
    pub cards: Vec<CarCardItem>,
}

// ============================================================================
// 6. Tipi Storage SQLite, Ricerca FTS5 & Backup Cifrato
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageStatus {
    pub engine: String,
    pub db_file: String,
    pub vault_backend: String,
    pub encrypted_vault: bool,
    pub migrated_from_json: bool,
    pub facts_count: usize,
    pub saved_chats_count: usize,
    pub protected_keys_count: usize,
    pub schema_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemorySearchHit {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemorySearchResult {
    pub query: String,
    pub hits: Vec<MemorySearchHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupExportResponse {
    pub ok: bool,
    pub filename: String,
    pub content: String,
    pub encrypted: bool,
    pub includes_keys: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupImportResponse {
    pub ok: bool,
    pub mode: String,
    pub facts_imported: usize,
    pub chats_imported: usize,
    pub keys_imported: usize,
}

/// Stato della sincronizzazione cloud multi-provider (Google Drive / Microsoft OneDrive).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CloudSyncStatus {
    pub provider: String,
    pub active_provider: String,
    pub configured: bool,
    pub has_client_secret: bool,
    pub client_id_preview: String,
    pub connected: bool,
    pub google_email: String,
    pub google_builtin_available: bool,
    pub google_using_custom_client: bool,
    pub google_gmail_enabled: bool,
    pub microsoft_builtin_available: bool,
    pub microsoft_using_custom_client: bool,
    pub microsoft_configured: bool,
    pub microsoft_client_id_preview: String,
    pub microsoft_connected: bool,
    pub microsoft_email: String,
    pub microsoft_last_sync_at: String,
    pub microsoft_last_sync_summary: String,
    pub auth_in_progress: bool,
    pub auth_provider: String,
    pub auth_flow: String,
    pub verification_url: String,
    pub user_code: String,
    pub auth_error: String,
    pub last_sync_at: String,
    pub last_sync_summary: String,
    pub has_saved_passphrase: bool,
    pub saved_include_keys: bool,
    pub auto_sync_enabled: bool,
    pub auto_sync_provider: String,
    pub auto_sync_ready: bool,
    pub device_id: String,
    pub session_id: String,
}

// ============================================================================
// 7. Tipi Continuità Cross-Device & Handoff
// ============================================================================

/// Snapshot completo della sessione attiva incluso nei pacchetti `.atlasbak` per il sync.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ActiveSessionSnapshot {
    pub session_id: String,
    pub chat_id: Option<String>,
    pub title: String,
    pub updated_at: String,
    pub device_id: String,
    pub device_kind: String,
    pub device_label: String,
    pub preview: String,
    pub messages_count: usize,
    pub notes_count: usize,
    pub conversazione: Vec<MessaggioChat>,
    pub appunti: Vec<FattoMemoria>,
}

/// Metadati leggeri di una sessione rilevata su un altro dispositivo pronta per l'handoff.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SessionHandoffCandidate {
    pub session_id: String,
    pub chat_id: Option<String>,
    pub title: String,
    pub updated_at: String,
    pub device_id: String,
    pub device_kind: String,
    pub device_label: String,
    pub provider: String,
    pub preview: String,
    pub messages_count: usize,
    pub notes_count: usize,
}

/// Voce compatta dello storico sincronizzazioni cloud per monitorare gli ultimi sync.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SyncHistoryEntry {
    pub timestamp: String,
    pub provider: String,
    pub action: String,
    pub ok: bool,
    pub summary: String,
}

/// Stato completo della continuità cross-device e dell'auto-sync E2EE.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ContinuityState {
    pub device_id: String,
    pub device_kind: String,
    pub device_label: String,
    pub session_id: String,
    pub session_updated_at: String,
    pub auto_sync_enabled: bool,
    pub auto_sync_provider: String,
    pub auto_sync_ready: bool,
    pub auto_sync_interval_minutes: u32,
    pub auto_sync_pause_on_low_battery: bool,
    pub auto_sync_allow_background: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_sync_daily_backup_hour: Option<u8>,
    #[serde(default)]
    pub sync_history: Vec<SyncHistoryEntry>,
    pub last_auto_sync_at: String,
    pub last_auto_sync_error: String,
    pub pending_handoff: Option<SessionHandoffCandidate>,
}

/// Esito di un ciclo automatico di verifica o sincronizzazione cross-device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoSyncResponse {
    pub ok: bool,
    pub skipped: bool,
    pub reason: String,
    pub providers_synced: Vec<String>,
    pub facts_imported: usize,
    pub chats_imported: usize,
    pub keys_imported: usize,
    pub handoff_detected: bool,
    pub continuity: ContinuityState,
}

/// Risposta a un'azione di accettazione o rifiuto del banner di handoff cross-device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffActionResponse {
    pub ok: bool,
    pub applied: bool,
    pub message: String,
    pub memory: MemoriaPayload,
    pub continuity: ContinuityState,
}

/// Risposta di avvio flusso Google OAuth (PKCE loopback o Device Flow).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleAuthStartResponse {
    pub ok: bool,
    pub flow: String,
    pub auth_url: String,
    pub verification_url: String,
    pub user_code: String,
    pub expires_in: u64,
}

/// Esito di una sincronizzazione o azione Google Drive (`sync`, `push`, `pull`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudSyncActionResponse {
    pub ok: bool,
    pub action: String,
    pub message: String,
    pub synced_at: String,
    pub facts_imported: usize,
    pub chats_imported: usize,
    pub keys_imported: usize,
}

// ============================================================================
// 8. Tipi Workspace (Google + Microsoft Graph) & Guardrail Azioni
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CalendarEvent {
    pub id: String,
    pub provider: String,
    pub summary: String,
    pub start: String,
    pub end: String,
    pub location: String,
    pub description: String,
    pub html_link: String,
    pub all_day: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GoogleTaskItem {
    pub id: String,
    pub provider: String,
    pub list_id: String,
    pub title: String,
    pub notes: String,
    pub due: String,
    pub completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GmailSummary {
    pub id: String,
    pub provider: String,
    pub thread_id: String,
    pub from: String,
    pub subject: String,
    pub date: String,
    pub snippet: String,
    pub unread: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WorkspaceOverview {
    pub connected: bool,
    pub google_email: String,
    pub microsoft_connected: bool,
    pub microsoft_email: String,
    pub gmail_available: bool,
    pub calendar_events: Vec<CalendarEvent>,
    pub tasks: Vec<GoogleTaskItem>,
    pub recent_emails: Vec<GmailSummary>,
    pub calendar_error: Option<String>,
    pub tasks_error: Option<String>,
    pub gmail_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingAction {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceActionResult {
    pub ok: bool,
    pub kind: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub html_link: Option<String>,
}

// ============================================================================
// 9. Tipi Motore Proattivo, Abitudini & Briefing
// ============================================================================

/// Preferenze configurabili dell'utente per il motore proattivo e le notifiche OS.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProactivePreferences {
    pub enabled: bool,
    pub native_notifications: bool,
    pub morning_briefing_enabled: bool,
    pub morning_briefing_hour: u8,
    pub calendar_weather_alerts: bool,
    pub calendar_lead_minutes: u32,
    pub quiet_hours_start: u8,
    pub quiet_hours_end: u8,
    pub battery_alerts: bool,
    pub urgent_email_alerts: bool,
    pub priority_senders: String,
    pub briefing_refresh_minutes: u32,
}

impl Default for ProactivePreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            native_notifications: true,
            morning_briefing_enabled: true,
            morning_briefing_hour: 8,
            calendar_weather_alerts: true,
            calendar_lead_minutes: 45,
            quiet_hours_start: 22,
            quiet_hours_end: 7,
            battery_alerts: true,
            urgent_email_alerts: true,
            priority_senders: String::new(),
            briefing_refresh_minutes: 30,
        }
    }
}

/// Email classificata localmente come urgente o proveniente da mittente prioritario.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UrgentEmailItem {
    pub id: String,
    pub provider: String,
    pub from: String,
    pub subject: String,
    pub reason: String,
}

/// Riepilogo delle abitudini e del contesto d'uso appresi localmente (100% privato).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UserHabitsSummary {
    pub total_interactions: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_hour: Option<u8>,
    pub typical_active_window: String,
    pub top_topics: Vec<String>,
    pub favorite_cities: Vec<String>,
    pub last_interaction_at: String,
}

/// Singolo alert proattivo generato dal motore contestuale.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProactiveAlert {
    pub id: String,
    pub kind: String,
    pub severity: String,
    pub title: String,
    pub body: String,
    pub created_at: String,
    pub action_prompt: String,
    pub dismissed: bool,
}

/// Snapshot strutturato del Briefing Mattutino giornaliero.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MorningBriefingSnapshot {
    pub date: String,
    pub generated_at: String,
    pub greeting: String,
    pub weather_summary: String,
    pub events_count: usize,
    pub events_summary: Vec<String>,
    pub tasks_count: usize,
    pub tasks_summary: Vec<String>,
    pub unread_emails_count: usize,
    #[serde(default)]
    pub urgent_emails_count: usize,
    #[serde(default)]
    pub urgent_emails: Vec<UrgentEmailItem>,
    #[serde(default)]
    pub weather_agenda_advice: Vec<String>,
    #[serde(default)]
    pub spoken_script: String,
    pub notes_count: usize,
    pub highlights: Vec<String>,
    pub chat_prompt: String,
}

/// Stato completo esposto a UI, Tauri IPC e bridge FFI per la Fase 4.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProactiveState {
    pub prefs: ProactivePreferences,
    pub habits: UserHabitsSummary,
    pub alerts: Vec<ProactiveAlert>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub briefing: Option<MorningBriefingSnapshot>,
    pub quiet_hours_active: bool,
    pub last_evaluated_at: String,
}

/// Risposta del ciclo di valutazione proattiva con gli alert appena emessi.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProactiveEvaluateResponse {
    pub state: ProactiveState,
    pub new_alerts: Vec<ProactiveAlert>,
}

// ============================================================================
// 10. Tipi Controllo Multimediale, Sistema Avanzato, Screenshot & File Locali (Fase 7)
// ============================================================================

/// Capacità di controllo locale disponibili sulla piattaforma corrente.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeviceControlCapabilities {
    pub media: bool,
    pub brightness: bool,
    pub power: bool,
    pub screenshot: bool,
    pub files: bool,
}

/// Stato completo dei controlli avanzati, luminosità e cartelle locali autorizzate.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeviceControlState {
    pub capabilities: DeviceControlCapabilities,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness_percent: Option<u8>,
    pub allowed_dirs: Vec<String>,
    pub screenshots_dir: String,
    pub platform: String,
}

/// Esito di un comando multimediale, luminosità o alimentazione.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeviceControlResult {
    pub ok: bool,
    pub action: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness_percent: Option<u8>,
}

/// Esito cattura screenshot con eventuale anteprima e analisi AI Vision.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ScreenshotResult {
    pub ok: bool,
    pub path: String,
    pub filename: String,
    pub size_kb: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_url_preview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub analysis: Option<String>,
    pub message: String,
}

/// Metadati di un file trovato nella whitelist locale.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocalFileEntry {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub size_bytes: u64,
    pub modified_at: String,
    pub parent_dir: String,
    pub readable_text: bool,
}

/// Risultato della ricerca nelle cartelle locali autorizzate.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocalFileSearchResult {
    pub query: String,
    pub total: usize,
    pub files: Vec<LocalFileEntry>,
    pub allowed_dirs: Vec<String>,
}

/// Risultato lettura sicura di un file testuale locale.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocalFileReadResult {
    pub ok: bool,
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub truncated: bool,
    pub content: String,
    pub message: String,
}

// ============================================================================
// 11. Tipi Documenti Cloud (Google Drive & Microsoft OneDrive — Fase 8)
// ============================================================================

/// Documento o file rilevato su Google Drive o Microsoft OneDrive.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CloudDocumentItem {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub modified_at: String,
    pub web_url: String,
    pub is_google_workspace: bool,
}

/// Risultato della ricerca documenti tra Google Drive e Microsoft OneDrive.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CloudDocumentSearchResult {
    pub query: String,
    pub total: usize,
    pub documents: Vec<CloudDocumentItem>,
    pub google_error: Option<String>,
    pub microsoft_error: Option<String>,
}

/// Risultato lettura / estrazione testo (ed eventuale riassunto AI) di un documento cloud.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CloudDocumentReadResult {
    pub ok: bool,
    pub provider: String,
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub web_url: String,
    pub truncated: bool,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub message: String,
}

// ============================================================================
// 12. Tipi Domotica & Smart Home (Fase 9)
// ============================================================================

/// Dispositivo domotico normalizzato (Home Assistant o connettore LAN diretto).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeDevice {
    pub id: String,
    pub name: String,
    /// Categoria: light | switch | plug | climate | cover | fan | lock | alarm | sensor | scene | media
    pub kind: String,
    /// Origine/protocollo: home_assistant | shelly | hue | wled | tasmota | webhook
    pub protocol: String,
    pub room: String,
    /// Stato normalizzato: on | off | open | closed | locked | unlocked | armed | disarmed | unavailable | active
    pub state: String,
    pub online: bool,
    pub controllable: bool,
    pub is_critical: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u8>,
    /// Temperatura ambientale (sensore dedicato / termostato) in °C.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// Temperatura interna del dispositivo/chip (es. termistore PCB Shelly, protezione a 95°C) in °C.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power_watts: Option<f64>,
    /// Contatore cumulativo energia in Watt-ora (`Wh`) se esposto dal dispositivo (es. Shelly `aenergy.total`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub energy_wh: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webhook_on_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webhook_off_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Marca e modello leggibili del dispositivo rilevati dal connettore (es. `"Shelly 1PM Gen3"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub updated_at: String,
}

/// Singolo passo di una scena/routine domotica.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeSceneStep {
    pub device_id: String,
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
}

/// Scena o routine domotica locale salvata dall'utente.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeScene {
    pub id: String,
    pub name: String,
    pub description: String,
    pub steps: Vec<SmartHomeSceneStep>,
    pub updated_at: String,
}

/// Configurazione domotica esposta alla UI (i segreti restano cifrati nel Vault).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeConfig {
    pub enabled: bool,
    pub ha_url: String,
    pub ha_token_saved: bool,
    pub hue_bridge_ip: String,
    pub hue_key_saved: bool,
    pub require_confirm_critical: bool,
    pub auto_refresh_sec: u32,
    /// Soglia contatore domestico in Watt per alert carico eccessivo (`0` = disabilitata).
    pub power_limit_watts: u32,
    /// Tariffa energia elettrica in `€/kWh` per la stima giornaliera dei consumi.
    pub energy_price_eur_kwh: f64,
    /// Soglia temperatura interna chip (`device_temperature`, °C) per avviso surriscaldamento.
    pub device_temp_warn_c: f64,
}

/// Patch parziale per aggiornare la configurazione domotica e salvare eventuali segreti nel Vault.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeConfigPatch {
    pub enabled: Option<bool>,
    pub ha_url: Option<String>,
    pub ha_token: Option<String>,
    pub hue_bridge_ip: Option<String>,
    pub hue_api_key: Option<String>,
    pub require_confirm_critical: Option<bool>,
    pub auto_refresh_sec: Option<u32>,
    pub power_limit_watts: Option<u32>,
    pub energy_price_eur_kwh: Option<f64>,
    pub device_temp_warn_c: Option<f64>,
}

/// Singolo punto giornaliero nello storico consumi domotici.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeEnergyPoint {
    /// Data ISO breve `YYYY-MM-DD`.
    pub date: String,
    /// Energia consumata nella giornata in Watt-ora (`Wh`).
    pub wh: f64,
    /// Picco di potenza istantanea registrato nella giornata in Watt (`W`).
    pub peak_watts: f64,
}

/// Contributo energetico giornaliero di un singolo dispositivo.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeDeviceEnergy {
    pub device_id: String,
    pub name: String,
    pub wh_today: f64,
    pub current_watts: f64,
}

/// Alert proattivo di carico elettrico o temperatura hardware del dispositivo.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeEnergyAlert {
    /// Identificativo stabile per deduplicazione e cooldown (es. `meter_limit`, `temp_<id>`).
    pub id: String,
    /// Severità: `"warning"` oppure `"critical"`.
    pub level: String,
    /// Testo esplicativo mostrato in UI e nel prompt AI.
    pub message: String,
    /// Timestamp ISO-8601 della rilevazione.
    pub triggered_at: String,
}

/// Riepilogo energetico aggregato e storico ultimi 7 giorni esposto in `SmartHomeState`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeEnergySummary {
    pub current_total_watts: f64,
    pub today_kwh: f64,
    pub week_kwh: f64,
    pub estimated_today_eur: f64,
    pub power_limit_watts: u32,
    pub energy_price_eur_kwh: f64,
    pub device_temp_warn_c: f64,
    pub daily: Vec<SmartHomeEnergyPoint>,
    pub top_devices: Vec<SmartHomeDeviceEnergy>,
    pub active_alerts: Vec<SmartHomeEnergyAlert>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arera_band: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arera_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arera_tip: Option<String>,
}

/// Stato completo della domotica per il widget e per il contesto AI.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeState {
    pub config: SmartHomeConfig,
    pub devices: Vec<SmartHomeDevice>,
    pub scenes: Vec<SmartHomeScene>,
    pub rooms: Vec<String>,
    pub ha_connected: bool,
    pub ha_error: Option<String>,
    pub last_sync: Option<String>,
    pub energy: SmartHomeEnergySummary,
}

/// Risultato dell'esecuzione di un comando o di una scena domotica.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeCommandResult {
    pub ok: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<SmartHomeDevice>,
    pub executed_steps: usize,
}

// ============================================================================
// 13. Tipi Produttività, Visione Webcam/Schermo, Clipboard e Snippet (Fase 11)
// ============================================================================

/// Esito dell'analisi visiva di un fotogramma webcam, immagine caricata o contesto schermo.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ImageAnalysisResult {
    pub ok: bool,
    pub mode: String,
    pub mime_type: String,
    pub analysis: String,
    pub saved_as_note: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screenshot_preview: Option<String>,
    pub message: String,
}

/// Esito della lettura nativa degli appunti di sistema (clipboard).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ClipboardTextResult {
    pub ok: bool,
    pub supported: bool,
    pub text: String,
    pub chars: usize,
    pub message: String,
}

/// Esito dell'elaborazione rapida del testo negli appunti (riassunto, traduzione, correzione, codice).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ClipboardProcessResult {
    pub ok: bool,
    pub action: String,
    pub source_chars: usize,
    pub output: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_note_id: Option<u64>,
    pub message: String,
}

/// Modello o snippet di risposta riutilizzabile salvato in SQLite.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SnippetTemplate {
    pub id: String,
    pub title: String,
    pub category: String,
    pub trigger: String,
    pub body: String,
    pub is_builtin: bool,
    pub updated_at: String,
}

/// Risultato della compilazione (deterministica o con rifinitura AI) di uno snippet/template.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SnippetGenerateResult {
    pub ok: bool,
    pub template_id: String,
    pub template_title: String,
    pub rendered: String,
    pub used_ai: bool,
    pub message: String,
}

// ============================================================================
// 14. Tipi Routine Contestuali, Modalità Focus e Notifiche Intelligenti (Fase 12)
// ============================================================================

/// Condizione di attivazione per una routine contestuale automatica.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RoutineTrigger {
    /// Tipo trigger: `manual` | `schedule` | `geofence` | `event`
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_hhmm: Option<String>,
    /// Giorni settimana 0=Lunedì .. 6=Domenica (vuoto = tutti i giorni).
    #[serde(default)]
    pub days_of_week: Vec<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geo_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geo_lat: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geo_lon: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geo_radius_m: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_kind: Option<String>,
    /// Condizione meteo aggiuntiva opzionale: `rain` | `clear` | `cold` | `hot` (Fase 25).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weather_condition: Option<String>,
    /// Frase vocale opzionale per trigger vocale/contestuale personalizzato (Fase 25).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_phrase: Option<String>,
    /// Se `true`, tutte le condizioni valorizzate devono risultare vere (AND); altrimenti OR.
    #[serde(default)]
    pub require_all_conditions: bool,
    /// Condizione domotica opzionale (Fase 38): `power_gt` | `temp_amb_gt` | `temp_amb_lt` | `temp_disp_gt` | `cycle_done`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smarthome_metric: Option<String>,
    /// Soglia numerica associata a `smarthome_metric` (W oppure °C).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smarthome_threshold: Option<f64>,
    /// ID dispositivo opzionale cui applicare la condizione domotica (`None` = qualsiasi / totale).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smarthome_device_id: Option<String>,
}

/// Singola azione eseguita in sequenza da una routine contestuale.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RoutineAction {
    /// Azione: `launch_app` | `set_focus` | `set_notif_mode` | `smarthome_scene` | `chat_prompt` | `set_brightness`
    pub kind: String,
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// Regola completa di una routine contestuale salvata in SQLite.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RoutineRule {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub trigger: RoutineTrigger,
    pub actions: Vec<RoutineAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_triggered_at: Option<String>,
    pub run_count: u32,
    pub is_builtin: bool,
}

/// Risultato dell'esecuzione di una routine contestuale.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RoutineRunResult {
    pub ok: bool,
    pub routine_id: String,
    pub routine_name: String,
    #[serde(default)]
    pub executed_steps: Vec<String>,
    #[serde(default)]
    pub pending_prompts: Vec<String>,
    #[serde(default)]
    pub delegated_apps: Vec<String>,
    pub message: String,
}

/// Stato live della sessione Focus attiva o dell'ultimo timer.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FocusSessionState {
    pub active: bool,
    pub mode: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<String>,
    pub duration_minutes: u32,
    pub remaining_seconds: u64,
    pub silence_notifications: bool,
}

/// Storico persistito di una sessione Focus conclusa.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FocusSessionRecord {
    pub id: String,
    pub date: String,
    pub hour: u8,
    pub mode: String,
    pub label: String,
    pub planned_minutes: u32,
    pub completed_minutes: u32,
    pub completed: bool,
}

/// Statistica giornaliera per il grafico settimanale delle sessioni Focus.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DailyFocusStat {
    pub date: String,
    pub day_label: String,
    pub minutes: u32,
    pub sessions: usize,
}

/// Report settimanale delle abitudini Focus (100% locale).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WeeklyHabitsReport {
    pub week_start: String,
    pub week_end: String,
    pub total_focus_minutes: u32,
    pub sessions_completed: usize,
    pub sessions_total: usize,
    pub active_days: usize,
    pub current_streak_days: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_hour: Option<u8>,
    #[serde(default)]
    pub daily_minutes: Vec<DailyFocusStat>,
    #[serde(default)]
    pub top_topics: Vec<String>,
    pub summary_text: String,
}

/// Configurazione del filtro notifiche intelligenti e raggruppamento Digest.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NotificationFilterConfig {
    /// Modalità: `all` | `urgent_only` | `focus_shield`
    pub mode: String,
    pub auto_shield_in_focus: bool,
    #[serde(default)]
    pub urgent_keywords: Vec<String>,
    #[serde(default)]
    pub muted_sources: Vec<String>,
    pub digest_enabled: bool,
}

/// Gruppo compatto di notifiche filtrate raggruppate per sorgente.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NotificationDigestGroup {
    pub source: String,
    pub count: usize,
    pub latest_ora: String,
    pub latest_message: String,
    pub level: String,
}

/// Riepilogo notifiche filtrate e urgenti calcolato in tempo reale.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NotificationDigestSummary {
    pub effective_mode: String,
    pub shield_active: bool,
    pub urgent_count: usize,
    pub filtered_count: usize,
    #[serde(default)]
    pub urgent_items: Vec<NotificaSistema>,
    #[serde(default)]
    pub digest_groups: Vec<NotificationDigestGroup>,
}

/// Snapshot unificato esposto a UI e trasporto per Routine, Focus e Notifiche.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RoutinesFocusOverview {
    #[serde(default)]
    pub routines: Vec<RoutineRule>,
    pub focus: FocusSessionState,
    pub weekly_report: WeeklyHabitsReport,
    pub notif_filter: NotificationFilterConfig,
    pub notif_digest: NotificationDigestSummary,
}

// ============================================================================
// 15. Tipi Memoria Semantica, Riunioni e Messaggistica Istantanea (Fase 13)
// ============================================================================

/// Singola corrispondenza trovata dalla ricerca semantica trasversale sulle fonti di ATLAS.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SemanticMemoryHit {
    /// Sorgente: `note` | `chat` | `local_file` | `email` | `meeting`
    pub source_kind: String,
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub date: String,
    pub score: f64,
    pub origin_detail: String,
}

/// Esito completo della query semantica trasversale (con eventuale sintesi AI).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SemanticQueryResult {
    pub ok: bool,
    pub query: String,
    #[serde(default)]
    pub hits: Vec<SemanticMemoryHit>,
    #[serde(default)]
    pub sources_scanned: Vec<String>,
    pub synthesized_answer: String,
    pub used_ai: bool,
    pub message: String,
}

/// Punto d'azione estratto da una riunione o nota vocale.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MeetingActionItem {
    pub id: String,
    pub text: String,
    pub owner: String,
    pub due_hint: String,
    pub exported_to_task: bool,
    pub saved_as_note: bool,
}

/// Verbale persistito di una riunione o nota vocale trascritta e sintetizzata.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MeetingRecord {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub duration_sec: u64,
    pub transcript: String,
    pub summary: String,
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub action_items: Vec<MeetingActionItem>,
}

/// Risultato dell'esportazione di un punto d'azione verso Appunti o Task Workspace.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MeetingExportResult {
    pub ok: bool,
    pub meeting_id: String,
    pub action_id: String,
    pub target: String,
    pub message: String,
}

/// Configurazione pubblica dei canali di messaggistica Telegram/WhatsApp (token cifrato nel Vault).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MessagingConfig {
    pub telegram_enabled: bool,
    pub telegram_token_saved: bool,
    pub telegram_default_chat_id: String,
    pub whatsapp_default_country_code: String,
    pub require_confirm_send: bool,
}

/// Patch parziale per configurazione messaggistica e token Telegram.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MessagingConfigPatch {
    pub telegram_enabled: Option<bool>,
    pub telegram_bot_token: Option<String>,
    pub telegram_default_chat_id: Option<String>,
    pub whatsapp_default_country_code: Option<String>,
    pub require_confirm_send: Option<bool>,
}

/// Contatto rapido Telegram o WhatsApp salvato localmente.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MessagingContact {
    pub id: String,
    pub name: String,
    /// Canale: `telegram` | `whatsapp`
    pub channel: String,
    pub handle: String,
    pub notes: String,
}

/// Messaggio in ingresso sincronizzato da Telegram Bot API.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct IncomingMessageItem {
    pub id: String,
    pub channel: String,
    pub sender_name: String,
    pub chat_id: String,
    pub text: String,
    pub timestamp: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_draft: Option<String>,
}

/// Stato completo messaggistica per la UI Hub Conoscenza.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MessagingState {
    pub config: MessagingConfig,
    #[serde(default)]
    pub contacts: Vec<MessagingContact>,
    #[serde(default)]
    pub inbox: Vec<IncomingMessageItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_sync: Option<String>,
    pub status_message: String,
}

/// Esito dell'invio di un messaggio rapido (con guardrail di conferma).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SendMessageResult {
    pub ok: bool,
    pub requires_confirmation: bool,
    pub channel: String,
    pub recipient: String,
    pub preview_text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_url: Option<String>,
    pub message: String,
}

// ============================================================================
// 16. Tipi Manutenzione PC, Rete/VPN, Script/Git e Automazione Browser (Fase 14)
// ============================================================================

/// Singolo file di grandi dimensioni individuato nelle cartelle monitorate.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LargeFileItem {
    pub path: String,
    pub name: String,
    pub size_mb: f64,
    pub modified_at: String,
}

/// Gruppo di file identici per dimensione e hash SHA-256 nelle cartelle monitorate.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DuplicateFileGroup {
    pub hash_short: String,
    pub size_mb: f64,
    pub reclaimable_mb: f64,
    #[serde(default)]
    pub files: Vec<String>,
}

/// Report completo della scansione proattiva di manutenzione e pulizia del PC.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PcMaintenanceReport {
    pub ok: bool,
    #[serde(default)]
    pub scanned_dirs: Vec<String>,
    pub scanned_files: usize,
    #[serde(default)]
    pub large_files: Vec<LargeFileItem>,
    #[serde(default)]
    pub duplicate_groups: Vec<DuplicateFileGroup>,
    pub total_reclaimable_mb: f64,
    #[serde(default)]
    pub suggestions: Vec<String>,
    pub scanned_at: String,
}

/// Esito dell'eliminazione controllata di un file (con conferma esplicita obbligatoria).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MaintenanceDeleteResult {
    pub ok: bool,
    pub requires_confirmation: bool,
    pub path: String,
    pub freed_mb: f64,
    pub message: String,
}

/// Configurazione delle soglie per monitoraggio processi, banda e disconnessione VPN.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkMonitorConfig {
    pub vpn_watch_enabled: bool,
    pub cpu_alert_pct: f32,
    pub ram_alert_mb: u64,
}

impl Default for NetworkMonitorConfig {
    fn default() -> Self {
        Self {
            vpn_watch_enabled: true,
            cpu_alert_pct: 65.0,
            ram_alert_mb: 1536,
        }
    }
}

/// Traffico cumulativo di un'interfaccia di rete locale o tunnel VPN.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NetworkInterfaceInfo {
    pub name: String,
    pub rx_mb: f64,
    pub tx_mb: f64,
    pub is_vpn: bool,
}

/// Consumo CPU e RAM di un processo locale monitorato.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProcessResourceInfo {
    pub pid: u32,
    pub name: String,
    pub cpu_pct: f32,
    pub ram_mb: u64,
    pub high_usage: bool,
}

/// Istantanea completa della sicurezza locale, stato VPN, interfacce e processi pesanti.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NetworkSecuritySnapshot {
    pub ok: bool,
    pub vpn_detected: bool,
    #[serde(default)]
    pub vpn_interfaces: Vec<String>,
    pub vpn_disconnected_alert: bool,
    #[serde(default)]
    pub interfaces: Vec<NetworkInterfaceInfo>,
    #[serde(default)]
    pub top_processes: Vec<ProcessResourceInfo>,
    #[serde(default)]
    pub alerts: Vec<String>,
    pub config: NetworkMonitorConfig,
    pub checked_at: String,
}

/// Target monitorato tra repository Git locali o script di utilità.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DevWatchTarget {
    pub id: String,
    pub name: String,
    /// Tipo: `git_repo` | `script`
    pub kind: String,
    pub path: String,
    pub last_status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_checked_at: Option<String>,
}

/// Esito del controllo Git o dell'esecuzione sicura di uno script monitorato.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DevWatchCheckResult {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub dirty_files: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_commit: Option<String>,
    pub output: String,
    pub checked_at: String,
}

/// Pagina web pubblica monitorata per rilevare variazioni di contenuto.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WebPageWatch {
    pub id: String,
    pub name: String,
    pub url: String,
    pub last_hash: String,
    pub last_excerpt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_checked_at: Option<String>,
    pub changed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Coppia chiave-valore per compilazione automatica di moduli ripetitivi nel browser.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FormFieldEntry {
    pub key: String,
    pub value: String,
}

/// Profilo salvato per autocompilazione sicura tramite Bookmarklet nel browser utente.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FormAutofillProfile {
    pub id: String,
    pub name: String,
    pub url_hint: String,
    #[serde(default)]
    pub fields: Vec<FormFieldEntry>,
    pub updated_at: String,
}

/// Panoramica unificata di target Git/script, pagine monitorate e profili moduli browser.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AutomationOverview {
    #[serde(default)]
    pub dev_targets: Vec<DevWatchTarget>,
    #[serde(default)]
    pub web_watches: Vec<WebPageWatch>,
    #[serde(default)]
    pub form_profiles: Vec<FormAutofillProfile>,
}

// ============================================================================
// 17. Tipi AI Locale Offline-First e RAG Documenti Locali (Fase 15)
// ============================================================================

/// Esito della verifica connettività verso un runtime AI locale (`Ollama` / `LM Studio`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocalAiProbeResult {
    pub ok: bool,
    pub endpoint: String,
    pub backend_kind: String,
    #[serde(default)]
    pub models: Vec<ModelloAi>,
    #[serde(default)]
    pub embedding_models: Vec<String>,
    pub message: String,
}

/// Nodo Ollama Desktop esposto ai peer ATLAS Mesh / LAN tramite Web Bridge autenticato.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MeshLocalAiNode {
    pub peer_id: String,
    pub peer_name: String,
    pub endpoint_url: String,
    pub ok: bool,
    #[serde(default)]
    pub models: Vec<ModelloAi>,
    #[serde(default)]
    pub embedding_models: Vec<String>,
    pub message: String,
}

/// Voce di catalogo per modello SLM compatto `Q4_K_M` (`1B–1.5B`) on-device.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OnDeviceSlmCatalogItem {
    pub id: String,
    pub name: String,
    pub size_mb: u64,
    pub min_ram_gb: f64,
    pub file_name: String,
    pub download_url: String,
    pub description: String,
    pub downloaded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

/// Stato e capacità del motore SLM 100% On-Device Offline (Livello 3).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OnDeviceSlmStatus {
    pub supported: bool,
    pub embedded_feature_enabled: bool,
    pub backend: String,
    pub device_ram_gb: f64,
    pub eligible_for_slm: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_model_id: Option<String>,
    pub model_ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_path: Option<String>,
    pub status_message: String,
    #[serde(default)]
    pub catalog: Vec<OnDeviceSlmCatalogItem>,
}

/// Diagnostica hardware-aware e guida operativa Ollama Multipiattaforma (Livelli 1, 2 e 3).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocalAiGuide {
    pub platform: String,
    pub is_desktop: bool,
    pub ram_total_gb: f64,
    pub ram_tier_label: String,
    pub recommended_model: String,
    pub recommended_label: String,
    pub recommended_embed_model: String,
    pub recommendation_notes: String,
    pub ollama_binary_installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ollama_binary_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_script_path: Option<String>,
    pub server_running: bool,
    pub endpoint: String,
    pub backend_kind: String,
    #[serde(default)]
    pub installed_models: Vec<ModelloAi>,
    #[serde(default)]
    pub installed_embedding_models: Vec<String>,
    #[serde(default)]
    pub mesh_nodes: Vec<MeshLocalAiNode>,
    pub slm_status: OnDeviceSlmStatus,
}

/// Esito di un'azione operativa su Ollama / SLM locale (install, start, pull, download, delete).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocalAiActionResult {
    pub ok: bool,
    pub action: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Metadati di un documento locale indicizzato nella base RAG SQLite.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RagDocumentInfo {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub size_bytes: u64,
    pub chunk_count: usize,
    pub page_count: usize,
    pub indexed_at: String,
}

/// Frammento estratto da una ricerca ibrida locale sui documenti indicizzati.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RagChunkHit {
    pub doc_path: String,
    pub doc_name: String,
    pub page_label: String,
    pub chunk_index: usize,
    pub score: f64,
    pub match_kind: String,
    pub snippet: String,
    pub content: String,
}

/// Stato corrente dell'indice RAG locale.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RagIndexStatus {
    pub total_docs: usize,
    pub total_chunks: usize,
    pub total_vectors: usize,
    #[serde(default)]
    pub allowed_dirs: Vec<String>,
    pub auto_inject: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embedding_model: Option<String>,
    #[serde(default)]
    pub docs: Vec<RagDocumentInfo>,
}

/// Esito dell'operazione di indicizzazione incrementale delle cartelle autorizzate.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RagIndexResult {
    pub ok: bool,
    pub indexed_docs: usize,
    pub skipped_docs: usize,
    pub removed_docs: usize,
    pub total_chunks: usize,
    pub used_embeddings: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embedding_model: Option<String>,
    pub message: String,
}

/// Risultato di una query di ricerca locale sui chunk RAG indicizzati.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RagSearchResult {
    pub ok: bool,
    pub query: String,
    #[serde(default)]
    pub hits: Vec<RagChunkHit>,
    pub total_indexed_docs: usize,
    pub used_vectors: bool,
    pub message: String,
}

// ============================================================================
// 18. Tipi Motore Agentico Multi-Step e Client MCP (Fase 16)
// ============================================================================

/// Singolo tool esposto da un server Model Context Protocol (`MCP`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct McpToolSpec {
    pub server_id: String,
    pub server_name: String,
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub is_write_hint: bool,
}

/// Configurazione persistita di un server MCP (`stdio` locale o `http_sse` remoto/LAN).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    /// Trasporto: `http_sse` | `stdio`
    pub transport: String,
    pub endpoint: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub enabled: bool,
    /// Modalità permessi: `read_only` | `ask_write` | `trusted`
    pub permission_mode: String,
    pub has_token: bool,
    #[serde(default)]
    pub discovered_tools: Vec<McpToolSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_sync: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Input per creare o aggiornare un server MCP dalla UI o RPC.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct McpServerInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub transport: String,
    pub endpoint: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bearer_token: Option<String>,
    pub enabled: bool,
    pub permission_mode: String,
}

/// Esito dell'invocazione di un tool MCP esterno.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct McpToolCallResult {
    pub ok: bool,
    pub server_id: String,
    pub tool_name: String,
    pub requires_confirmation: bool,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Passaggio tracciato dal motore agentico multi-step (`Pianifica → Esegui → Verifica`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AgentPlanStep {
    pub step_index: usize,
    /// Fase corrente: `Pianifica` | `Esegui` | `Verifica`
    pub phase: String,
    pub action_tag: String,
    pub description: String,
    /// Stato: `completed` | `awaiting_approval` | `error`
    pub status: String,
    pub result_excerpt: String,
}

// ============================================================================
// 19. Tipi Standard Aperti: CalDAV/CardDAV, IMAP/SMTP, RSS/iCal (Fase 18)
// ============================================================================

/// Configurazione di un account/sorgente basato su standard aperti e gratuiti.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenAccountConfig {
    pub id: String,
    pub name: String,
    /// Tipo: `caldav_ics` | `carddav` | `rss_atom` | `imap_smtp`
    pub kind: String,
    pub endpoint: String,
    pub smtp_endpoint: String,
    pub username: String,
    pub enabled: bool,
    pub has_password: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_sync: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Input creazione o aggiornamento configurazione sorgente standard aperti.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenAccountInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub kind: String,
    pub endpoint: String,
    pub smtp_endpoint: String,
    pub username: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub enabled: bool,
}

/// Evento letto da feed iCalendar (`.ics`) o server `CalDAV`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenCalendarEvent {
    pub account_name: String,
    pub uid: String,
    pub summary: String,
    pub start: String,
    pub end: String,
    pub location: String,
}

/// Contatto vCard letto da sorgente `CardDAV` / `.vcf`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenContactEntry {
    pub account_name: String,
    pub full_name: String,
    pub email: String,
    pub phone: String,
    pub org: String,
}

/// Articolo estratto da un feed `RSS 2.0` o `Atom`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenFeedItem {
    pub account_name: String,
    pub title: String,
    pub link: String,
    pub published: String,
    pub summary: String,
}

/// Intestazione messaggio email letta via `IMAP` (o Proton Bridge locale).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenEmailItem {
    pub account_name: String,
    pub uid: String,
    pub from: String,
    pub subject: String,
    pub date: String,
    pub unseen: bool,
}

/// Panoramica unificata delle sorgenti aperte sincronizzate localmente.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenStandardsOverview {
    #[serde(default)]
    pub accounts: Vec<OpenAccountConfig>,
    #[serde(default)]
    pub events: Vec<OpenCalendarEvent>,
    #[serde(default)]
    pub contacts: Vec<OpenContactEntry>,
    #[serde(default)]
    pub feed_items: Vec<OpenFeedItem>,
    #[serde(default)]
    pub emails: Vec<OpenEmailItem>,
    pub status_message: String,
}

/// Esito invio email via `SMTP` protetto da conferma esplicita utente.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenSmtpSendResult {
    pub ok: bool,
    pub requires_confirmation: bool,
    pub message: String,
}

// ============================================================================
// 20. Tipi Domotica Real-Time: WebSocket HA, MQTT e Auto-Discovery mDNS (Fase 18)
// ============================================================================

/// Configurazione persistita del client MQTT locale leggero (v3.1.1).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MqttConfig {
    pub enabled: bool,
    pub broker_host: String,
    pub broker_port: u16,
    pub username: String,
    pub has_password: bool,
    pub topic_prefix: String,
    pub default_topic: String,
}

/// Input configurazione MQTT dalla UI.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MqttConfigInput {
    pub enabled: bool,
    pub broker_host: String,
    pub broker_port: u16,
    pub username: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub topic_prefix: String,
    pub default_topic: String,
}

/// Esito pubblicazione di un messaggio MQTT verso il broker LAN.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MqttPublishResult {
    pub ok: bool,
    pub topic: String,
    pub message: String,
}

/// Dispositivo domotico individuato in rete locale tramite mDNS o probe rapido.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DiscoveredLanDevice {
    pub ip: String,
    pub name: String,
    pub protocol: String,
    pub endpoint_url: String,
    pub detail: String,
}

/// Risultato scansione mDNS / LAN domotica senza configurazione manuale.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LanDiscoveryResult {
    pub ok: bool,
    #[serde(default)]
    pub devices: Vec<DiscoveredLanDevice>,
    pub mdns_packets: usize,
    pub message: String,
}

/// Esito sincronizzazione stato real-time verso Home Assistant (`WebSocket` o fallback REST).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HaRealtimeSyncResult {
    pub ok: bool,
    pub transport_used: String,
    pub devices_count: usize,
    pub message: String,
}

// ============================================================================
// 20b. Tipi Connettori & Integrazioni Domotica ("Skill" Cloud/OAuth/LAN, Fase 30)
// ============================================================================

/// Definizione dichiarativa di un singolo campo nel modulo di configurazione di un connettore.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeConnectorField {
    /// Chiave interna del parametro (es. `auth_key`, `server_uri`, `pat_token`).
    pub key: String,
    /// Etichetta leggibile mostrata in UI.
    pub label: String,
    /// Testo segnaposto guida per l'utente.
    pub placeholder: String,
    /// Tipo controllo UI: `"text"`, `"password"`, `"url"` o `"select"`.
    pub kind: String,
    /// Indica se il campo è obbligatorio per attivare il connettore.
    pub required: bool,
    /// Indica se il valore è sensibile e va custodito esclusivamente nel Vault cifrato.
    pub secret: bool,
    /// Spiegazione breve su dove reperire il valore.
    pub help: String,
    /// Opzioni ammesse quando `kind == "select"`.
    #[serde(default)]
    pub options: Vec<String>,
    /// Valore corrente **solo per campi non segreti** (i campi `secret` arrivano sempre vuoti).
    #[serde(default)]
    pub value: String,
    /// `true` quando il valore segreto risulta già salvato nel Vault cifrato locale.
    #[serde(default)]
    pub saved: bool,
}

/// Scheda pubblica completa di un connettore domotico nel catalogo "Skill" di ATLAS.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeConnectorInfo {
    /// Identificativo univoco stabile (es. `shelly_cloud`, `lg_thinq`, `bticino_legrand`).
    pub id: String,
    /// Nome commerciale leggibile.
    pub name: String,
    /// Produttore / ecosistema di riferimento.
    pub vendor: String,
    /// Etichetta sintetica del badge sorgente (es. `"API Ufficiale Cloud"`, `"LAN Locale"`).
    pub badge: String,
    /// Categoria semantica badge: `official_cloud`, `official_oauth`, `lan_local`,
    /// `trial_cloud`, `byo_token` o `community_optin`.
    pub badge_kind: String,
    /// Descrizione concisa dei dispositivi supportati.
    pub description: String,
    /// URL della documentazione ufficiale o portale credenziali.
    pub docs_url: String,
    /// Passaggi sintetici guidati per ottenere le credenziali.
    #[serde(default)]
    pub setup_steps: Vec<String>,
    /// Nota trasparente su gratuità, quote o vincoli di partnership.
    pub free_note: String,
    /// Intervallo minimo tra chiamate di sincronizzazione (millisecondi).
    pub rate_limit_ms: u64,
    /// Schema e stato pubblico dei campi richiesti.
    #[serde(default)]
    pub fields: Vec<SmartHomeConnectorField>,
    /// Indica se il connettore è abilitato dall'utente.
    pub enabled: bool,
    /// Indica se tutti i campi obbligatori risultano valorizzati/salvati nel Vault.
    pub configured: bool,
    /// Stato sintetico: `"disconnected"`, `"ready"`, `"connected"` o `"error"`.
    pub status: String,
    /// Timestamp ISO-8601 dell'ultima sincronizzazione tentata.
    pub last_sync: Option<String>,
    /// Ultimo messaggio informativo o di errore prodotto dal connettore.
    pub last_message: String,
    /// Numero di dispositivi attualmente importati e gestiti da questo connettore.
    pub device_count: usize,
    /// `true` quando l'integrazione di rete live del connettore è già attiva in questa versione.
    pub live_implemented: bool,
}

/// Payload inviato dal frontend per salvare credenziali e stato di un connettore.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeConnectorConfigInput {
    pub connector_id: String,
    pub enabled: bool,
    /// Mappa chiave → valore (i campi segreti lasciati vuoti preservano il segreto nel Vault).
    #[serde(default)]
    pub values: std::collections::HashMap<String, String>,
}

/// Esito di una sincronizzazione manuale o programmata su un singolo connettore.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartHomeConnectorSyncResult {
    pub ok: bool,
    pub connector_id: String,
    pub message: String,
    pub imported_count: usize,
    pub updated_count: usize,
    #[serde(default)]
    pub devices: Vec<SmartHomeDevice>,
    pub synced_at: String,
}

// ============================================================================
// 21. Tipi ATLAS Mesh P2P LAN e Plugin Utente Esterni (Fase 19)
// ============================================================================

/// Configurazione di un nodo peer sulla stessa rete LAN per **ATLAS Mesh**.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MeshPeerConfig {
    pub id: String,
    pub name: String,
    pub endpoint_url: String,
    pub has_pin: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_sync: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_status: Option<String>,
}

/// Input per registrare o aggiornare un peer P2P LAN.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MeshPeerInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub endpoint_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pairing_pin: Option<String>,
}

/// Stato locale di pairing ATLAS Mesh (PIN cifratura E2EE LAN, QR payload e lista peer).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MeshPairingInfo {
    pub pairing_pin: String,
    pub qr_payload: String,
    pub device_name: String,
    #[serde(default)]
    pub peers: Vec<MeshPeerConfig>,
    pub last_sync_message: String,
}

/// Nodo ATLAS Mesh o Ollama LAN rilevato tramite auto-discovery mDNS Wi-Fi (Fase 21).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MeshLanDiscoveryCandidate {
    pub name: String,
    /// `atlas_mesh` | `ollama_lan`
    pub kind: String,
    pub endpoint_url: String,
    pub ip: String,
    pub port: u16,
    pub detail: String,
}

/// Esito di una sincronizzazione bidirezionale P2P cifrata tra nodi ATLAS sulla LAN.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MeshSyncResult {
    pub ok: bool,
    pub peer_id: String,
    pub peer_name: String,
    pub imported_facts: usize,
    pub imported_chats: usize,
    pub message: String,
}

/// Campo input dichiarativo di un plugin utente esterno da cartella locale.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UserPluginField {
    pub key: String,
    pub label: String,
    pub placeholder: String,
    pub default_value: String,
}

/// Azione dichiarativa sicura eseguibile da un plugin utente esterno (senza `eval`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UserPluginAction {
    pub label: String,
    /// Tipo: `prompt` | `url`
    pub kind: String,
    pub template: String,
}

/// Manifest JSON sicuro di un plugin utente caricato dinamicamente da `<data_dir>/plugins/`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UserPluginManifest {
    pub id: String,
    pub title: String,
    pub description: String,
    pub icon_emoji: String,
    pub version: String,
    #[serde(default)]
    pub fields: Vec<UserPluginField>,
    #[serde(default)]
    pub actions: Vec<UserPluginAction>,
    #[serde(default)]
    pub source_file: String,
}

// ============================================================================
// 22. Tipi Voce Locale 100% Offline (Whisper STT / Piper e Kokoro TTS — Fase 24)
// ============================================================================

/// Configurazione dei motori vocali locali gratuiti per STT (`Whisper`) e TTS (`Piper` / `Kokoro`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalVoiceConfig {
    pub whisper_enabled: bool,
    pub whisper_endpoint: String,
    pub whisper_model: String,
    pub local_tts_enabled: bool,
    /// `auto` | `kokoro` | `piper` | `off`
    pub local_tts_engine: String,
    pub piper_model_path: String,
    pub kokoro_endpoint: String,
    /// Voce Kokoro esplicita (`auto` | `if_sara` | `im_nicola` | `af_heart` | `am_adam`).
    pub kokoro_voice: String,
    /// Velocità di lettura Kokoro (`0.5`..=`2.0`, default `1.0`).
    pub kokoro_speed: f32,
}

impl Default for LocalVoiceConfig {
    fn default() -> Self {
        Self {
            whisper_enabled: false,
            whisper_endpoint: String::new(),
            whisper_model: "base".to_string(),
            local_tts_enabled: true,
            local_tts_engine: "auto".to_string(),
            piper_model_path: String::new(),
            kokoro_endpoint: "http://127.0.0.1:8880".to_string(),
            kokoro_voice: "auto".to_string(),
            kokoro_speed: 1.0,
        }
    }
}

/// Singolo modello vocale gratuito scaricabile in 1 clic da Hugging Face (v9.1.0).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocalVoiceCatalogItem {
    /// Identificativo univoco allowlisted (es. `"whisper_base"`, `"piper_it_paola"`).
    pub id: String,
    /// Motore di destinazione: `"whisper"` (STT) o `"piper"` (TTS).
    pub engine: String,
    /// Etichetta leggibile mostrata nella UI.
    pub label: String,
    /// Dimensione approssimativa del download in MB.
    pub size_mb: u32,
    /// Nome file principale salvato dentro `<data_dir>/voice_models/`.
    pub filename: String,
    /// Descrizione sintetica (qualità, lingua, peso).
    pub description: String,
    /// Vero se il file principale (ed eventuale `.onnx.json`) è già presente su disco.
    pub downloaded: bool,
}

/// Stato live dei runtime vocali locali rilevati su Desktop/LAN.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocalVoiceStatus {
    pub config: LocalVoiceConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whisper_binary: Option<String>,
    pub whisper_server_online: bool,
    #[serde(default)]
    pub whisper_models: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piper_binary: Option<String>,
    #[serde(default)]
    pub piper_models: Vec<String>,
    pub kokoro_online: bool,
    /// Motore TTS effettivamente pronto: `kokoro` | `piper` | `none`
    pub active_tts_engine: String,
    pub stt_ready: bool,
    pub tts_ready: bool,
    /// Percorso reale risolto della cartella modelli (`<data_dir>/voice_models`).
    #[serde(default)]
    pub voice_models_dir: String,
    /// Percorso reale risolto della cartella binari locali (`<data_dir>/voice_bin`).
    #[serde(default)]
    pub voice_bin_dir: String,
    /// Catalogo dei modelli gratuiti ufficiali scaricabili in 1 clic.
    #[serde(default)]
    pub model_catalog: Vec<LocalVoiceCatalogItem>,
    #[serde(default)]
    pub notes: Vec<String>,
}

/// Esito di una trascrizione audio locale eseguita tramite `Whisper`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocalSttResult {
    pub ok: bool,
    pub text: String,
    pub engine: String,
    pub language: String,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
