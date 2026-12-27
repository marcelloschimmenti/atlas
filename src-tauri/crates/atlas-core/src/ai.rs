//! ATLAS Core - Motore AI Streaming SSE/NDJSON, Ricerca Web, Azioni e Gemini TTS
//!
//! # Ruolo del modulo
//! Questo file implementa il cuore conversazionale, agentico e vocale di ATLAS.
//! Coordina lo streaming nativo server-side (zero limiti CORS) verso provider cloud
//! (`Google Gemini`, `Groq`, `OpenAI`, `Anthropic`), endpoint locali (`Ollama` nativo
//! `/api/chat` con fallback `/v1/chat/completions`, LM Studio, vLLM) e nodi remoti
//! **ATLAS Mesh** in rete locale.
//!
//! # Architettura e flusso dati
//! 1. **Costruzione contesto & prompt**: assembla un prompt di sistema completo per i
//!    modelli cloud (`build_system_instruction`) oppure compatto per i modelli locali
//!    (`build_compact_local_system_instruction`) con data/ora, hardware, meteo, memoria,
//!    abitudini proattive, domotica, RAG e tool MCP.
//! 2. **Catena di fallback a 5 stadi (`stream_with_fallback` + `ragiona_e_rispondi_stream`)**:
//!    - *Stadio 1*: provider/modello attivo scelto dall'utente (più modelli Gemini di ripiego);
//!    - *Stadio 2*: server locale `Ollama` / OpenAI-compatible su localhost;
//!    - *Stadio 3*: nodi Ollama Desktop esposti da peer **ATLAS Mesh** autenticati via PIN;
//!    - *Stadio 4*: modello SLM on-device `Q4_K_M` tramite feature `embedded-slm` / runner locale;
//!    - *Stadio 5*: risposta deterministica 100% offline da SQLite/FTS5/RAG/telemetria.
//! 3. **Motore agentico multi-step (`MAX_AGENT_ROUNDS = 3`)**: intercetta in streaming i tag
//!    `[RICERCA:...]` (DuckDuckGo HTML + fallback Wikipedia IT) e `[AZIONE:...]` (lettura/scrittura
//!    locale, Workspace Google/Microsoft, Domotica, RAG, MCP). Le azioni sensibili di scrittura o
//!    sicurezza vengono sempre sospese come `PendingAction` per conferma esplicita in chat.
//! 4. **Sintesi vocale Gemini TTS (`genera_audio`)**: converte testo in audio WAV RIFF gestendo
//!    cache in memoria LRU-semplificata, cooldown su HTTP `429`, discovery automatica modelli
//!    TTS attivi su `404` / `limit: 0` e incapsulamento PCM 16-bit mono → WAV.
//!
//! # Vincoli di sicurezza e affidabilità
//! - `safe_visible_len` evita di emettere in chat frammenti parziali di tag `[AZIONE:...]` o
//!   `[RICERCA:...]` rispettando rigorosamente i confini UTF-8 (`is_char_boundary`).
//! - Le operazioni sensibili (blocco/sospensione OS, rinomina/spostamento file, modifiche
//!   calendario/task/mail, unlock/disarm domotica, tool MCP mutanti) richiedono approvazione utente.
//! - Nessun segreto o API key viene mai incluso nei prompt o nei messaggi di errore utente.

use crate::cloud_sync::CloudSyncService;
use crate::device_control::{parse_pending_device_action, DeviceControlService};
use crate::local_ai::{
    build_deterministic_offline_reply, discover_mesh_nodes, try_generate_embedded_slm_for_chat,
};
use crate::mcp::McpService;
use crate::mesh_plugins::MeshService;
use crate::models::{discover_local_models, normalize_local_api_base, ModelliService};
use crate::notifications::RegistroNotifiche;
use crate::proactive::ProactiveService;
use crate::rag::RagService;
use crate::smarthome::{parse_pending_smarthome_action, SmartHomeService};
use crate::storage::{chiave_valida, format_date_time_now, normalize_voice_id, MemoriaStore};
use crate::system::SistemaService;
use crate::types::{
    AgentPlanStep, AtlasError, AtlasResult, CloudSyncStatus, DeviceProfile, FonteWeb,
    MemoriaAtlas, MessaggioChat, PendingAction, StreamEvent, SystemStats, ValoreMetrico,
    WeatherData,
};
use crate::weather::MeteoService;
use crate::workspace::{parse_pending_workspace_action, WorkspaceService};
use base64::Engine;
use futures_util::StreamExt;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

// ============================================================================
// 1. Costanti & Regex di Dominio
// ============================================================================

/// User-Agent browser realistico richiesto dagli endpoint HTML gratuiti (DuckDuckGo / Wikipedia).
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

/// Durata di mantenimento in RAM del modello Ollama tra un turno e l'altro per evitare cold start.
const OLLAMA_KEEP_ALIVE: &str = "20m";
/// Finestra di contesto ridotta per Ollama in modalità rapida (riduce RAM e prompt-eval su CPU).
const OLLAMA_CTX_FAST: u32 = 2048;
/// Finestra di contesto estesa per Ollama in modalità approfondita.
const OLLAMA_CTX_DEEP: u32 = 4096;
/// Limite massimo di token generati da Ollama in modalità rapida.
const OLLAMA_PREDICT_FAST: u32 = 512;
/// Limite massimo di token generati da Ollama in modalità approfondita.
const OLLAMA_PREDICT_DEEP: u32 = 1024;
/// Numero massimo di turni recenti inviati a Ollama/Mesh in modalità rapida per contenere la latenza.
const OLLAMA_LOCAL_TURNS_FAST: usize = 6;

/// Compila e memorizza la regex che cattura la query dentro un tag `[RICERCA:query]`.
fn re_ricerca() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\[RICERCA:([^\]]+)\]").expect("regex ricerca valida"))
}

/// Compila e memorizza la regex che rimuove qualsiasi occorrenza di `[RICERCA:...]` dal testo visibile.
fn re_ricerca_all() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\[RICERCA:[^\]]*\]").expect("regex ricerca all valida"))
}

/// Compila e memorizza la regex che estrae il corpo completo di ogni tag `[AZIONE:...]`.
fn re_azione() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\[AZIONE:([^\]]+)\]").expect("regex azione valida"))
}

/// Compila e memorizza la regex che ripulisce tutti i tag `[AZIONE:...]` dallo stream utente.
fn re_azione_all() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\[AZIONE:[^\]]*\]").expect("regex azione all valida"))
}

/// Compila e memorizza la regex generica per rimuovere markup HTML negli snippet di ricerca web.
fn re_html_tags() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<[^>]+>").expect("regex html tags valida"))
}

/// Compila e memorizza la regex che estrae `href` e titolo dai risultati HTML di DuckDuckGo.
fn re_ddg_title() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)class="result__a"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#)
            .expect("regex ddg title valida")
    })
}

/// Compila e memorizza la regex che estrae lo snippet descrittivo dai risultati HTML di DuckDuckGo.
fn re_ddg_snippet() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)class="result__snippet"[^>]*>(.*?)</(?:a|div|span)>"#)
            .expect("regex ddg snippet valida")
    })
}

// ============================================================================
// 2. Strutture Risposta & Servizio AI
// ============================================================================

/// Singolo risultato normalizzato restituito dalla ricerca web gratuita (`DuckDuckGo` / `Wikipedia`).
#[derive(Debug, Clone)]
pub struct RisultatoRicercaWeb {
    /// Titolo della pagina web già ripulito da tag HTML ed entità.
    pub title: String,
    /// Estratto testuale sintetico usato come grounding per la risposta AI.
    pub snippet: String,
    /// URL finale di destinazione (con redirect DuckDuckGo `uddg=` già decodificato).
    pub url: String,
}

/// Rappresentazione interna neutra di un turno di conversazione prima della serializzazione provider.
#[derive(Debug, Clone)]
struct TurnoAi {
    /// Ruolo del turno: `"user"` oppure `"model"` (convertito in `"assistant"` dove richiesto).
    role: String,
    /// Contenuto testuale del messaggio.
    text: String,
}

/// Servizio principale di orchestrazione AI conversazionale, ricerca web e sintesi vocale TTS.
///
/// Mantiene due client HTTP distinti (predefinito con HTTP/2 per chat e dedicato HTTP/1.1 per TTS
/// più tollerante verso VPN/proxy) e quattro cache/stati sincronizzati via `Mutex` per evitare
/// richieste inutili verso modelli non supportati o temporaneamente in quota esaurita.
pub struct AiService {
    /// Client HTTP condiviso per streaming SSE/NDJSON, ricerca web e Vision.
    client: reqwest::Client,
    /// Client HTTP/1.1 dedicato a Gemini TTS per evitare stalli HTTP/2 su reti/VPN restrittive.
    tts_client: reqwest::Client,
    /// Insieme di modelli Gemini che hanno rifiutato `thinkingConfig` con HTTP `400`.
    no_thinking_models: Mutex<HashSet<String>>,
    /// Insieme di modelli Gemini TTS marcati non disponibili (`404` o quota `limit: 0`).
    unavailable_tts_models: Mutex<HashSet<String>>,
    /// Mappa `modello -> (scadenza, api_key, messaggio_errore)` per rispettare i cooldown `429`.
    tts_cooldowns: Mutex<HashMap<String, (Instant, String, String)>>,
    /// Cache in memoria `(voice_id, testo) -> wav_bytes` per risposte vocali brevi ripetute.
    tts_cache: Mutex<HashMap<(String, String), Vec<u8>>>,
}

// ============================================================================
// 3. Helper Formattazione Prompt, HTML, Stream & WAV
// ============================================================================

/// Converte un `ValoreMetrico` numerico o testuale in stringa leggibile (decimali a 1 cifra).
fn format_metrico(v: &ValoreMetrico) -> String {
    match v {
        ValoreMetrico::Intero(n) => n.to_string(),
        ValoreMetrico::Decimale(f) => format!("{f:.1}"),
        ValoreMetrico::Testo(s) => s.clone(),
    }
}

/// Formatta il blocco meteo locale (condizioni attuali + fino a 3 giorni di previsione) per il prompt di sistema.
///
/// Se il meteo è assente, fallito o privo sia di GPS sia di scelta manuale, restituisce una nota
/// esplicita così che il modello eviti di inventare temperature o località.
fn formatta_contesto_meteo(weather_opt: Option<&WeatherData>) -> String {
    let Some(w) = weather_opt else {
        return "Località GPS non disponibile al momento.".to_string();
    };
    if !w.ok {
        return "Località GPS non disponibile al momento.".to_string();
    }
    if !w.gps && !w.manual.unwrap_or(false) {
        return "Località GPS non ancora rilevata.".to_string();
    }
    let citta = if w.citta.trim().is_empty() {
        "Località attuale"
    } else {
        w.citta.as_str()
    };
    let origine = if w.gps {
        "GPS"
    } else {
        "impostazione manuale"
    };
    let mut righe = vec![
        format!("Località attuale ({origine}): {citta}."),
        format!(
            "Meteo attuale: {}°C (percepita {}°C), {}, umidità {}%, vento {} km/h.",
            format_metrico(&w.temp_c),
            format_metrico(&w.feels_like_c),
            w.desc,
            format_metrico(&w.humidity),
            format_metrico(&w.wind_kmph)
        ),
    ];
    if !w.forecast.is_empty() {
        let prev: Vec<String> = w
            .forecast
            .iter()
            .take(3)
            .map(|d| {
                format!(
                    "{}: {} ({}°/{}°C, pioggia {}%, vento {} km/h)",
                    d.date,
                    d.desc,
                    format_metrico(&d.min_c),
                    format_metrico(&d.max_c),
                    d.rain_chance,
                    format_metrico(&d.wind_kmph)
                )
            })
            .collect();
        righe.push(format!("Previsioni prossimi giorni: {}", prev.join("; ")));
    }
    righe.join("\n")
}

/// Formatta profilo hardware, OS, telemetria istantanea e fino a 45 app installate per il prompt AI.
fn formatta_contesto_dispositivo(device: &DeviceProfile, stats: &SystemStats) -> String {
    let os_desc = if device.os_version.is_empty() {
        device.os_name.clone()
    } else {
        format!("{} ({})", device.os_name, device.os_version)
    };
    let mut righe = vec![
        format!("Dispositivo in uso: {} [tipo: {}].", device.device_label, device.device_kind),
        format!("Sistema Operativo: {} · Architettura: {}.", os_desc, device.arch),
        format!(
            "Hardware: CPU {} ({} core) · CPU uso {:.1}% · RAM {:.1}/{:.1} GB ({:.1}%) · Disco libero {:.1}/{:.1} GB.",
            device.cpu_brand,
            device.cpu_cores,
            stats.cpu,
            stats.ram_used_gb,
            device.ram_total_gb.max(stats.ram_total_gb),
            stats.ram_percent,
            device.disk_free_gb,
            device.disk_total_gb.max(stats.disk_total_gb)
        ),
    ];
    if !device.manufacturer.is_empty() || !device.host_name.is_empty() {
        let model_info = [device.manufacturer.as_str(), device.host_name.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !model_info.is_empty() {
            righe.push(format!("Modello / Host: {model_info}."));
        }
    }
    if device.installed_apps.is_empty() {
        righe.push("Applicazioni rilevate: elenco non ancora disponibile sul dispositivo.".to_string());
    } else {
        let preview: Vec<&str> = device
            .installed_apps
            .iter()
            .take(45)
            .map(|a| a.name.as_str())
            .collect();
        let extra = if device.installed_apps_count > preview.len() {
            format!(" (e altre {})", device.installed_apps_count - preview.len())
        } else {
            String::new()
        };
        righe.push(format!(
            "Applicazioni di sistema e installate ({} totali): {}{}.",
            device.installed_apps_count,
            preview.join(", "),
            extra
        ));
    }
    righe.join("\n")
}

/// Restituisce le istruzioni di stile e lunghezza ottimizzate per il form-factor corrente
/// (Android Auto alla guida, Smart TV/Fire TV, mobile o desktop).
fn stile_per_dispositivo(device_kind: &str) -> &'static str {
    match device_kind {
        "car" => "Sei su Android Auto alla guida: rispondi in 1-2 frasi brevi, chiare e sicure, senza elenchi lunghi né markdown.",
        "fire_tv" | "smart_tv" => "Sei su Smart TV / Fire TV: rispondi in modo chiaro, sintetico e leggibile a distanza sullo schermo TV.",
        "smartphone" | "tablet" => "Sei su dispositivo mobile: rispondi in modo diretto, pratico e ben formattato per schermo compatto.",
        _ => "Rispondi in modo chiaro e naturale (2-4 frasi per risposte vocali, senza markdown pesante come ** o #).",
    }
}

/// Numero massimo di iterazioni consecutive nel ciclo agentico `Pianifica -> Esegui -> Verifica`.
const MAX_AGENT_ROUNDS: usize = 3;

/// Metadati diagnostici che identificano quale stadio/provider ha prodotto effettivamente la risposta.
#[derive(Debug, Clone)]
struct AiExecutionMeta {
    /// Identificativo dello stadio (`"cloud"`, `"localhost"`, `"ollama_mesh"`).
    stage: String,
    /// Etichetta leggibile esposta in UI (es. `"Google Gemini · gemini-4-hydrogen"`).
    provider_label: String,
}

/// Costruisce un evento SSE/IPC conclusivo `done` includendo eventuali metadati di fallback/SLM.
#[allow(clippy::too_many_arguments)]
fn stream_event_done_with_stage(
    risposta: String,
    fonti: Vec<FonteWeb>,
    azione: Option<String>,
    pending_action: Option<PendingAction>,
    agent_steps: Vec<AgentPlanStep>,
    nome_utente: String,
    fallback_stage: Option<String>,
    slm_prompt: Option<String>,
    ai_stage: Option<String>,
    ai_provider_label: Option<String>,
) -> StreamEvent {
    StreamEvent {
        event_type: "done".to_string(),
        text: None,
        risposta: Some(risposta),
        fonti: Some(fonti),
        azione,
        pending_action,
        agent_steps: if agent_steps.is_empty() {
            None
        } else {
            Some(agent_steps)
        },
        nome_utente: Some(nome_utente),
        message: None,
        fallback_stage,
        slm_prompt,
        ai_stage,
        ai_provider_label,
    }
}

/// Wrapper abbreviato per emettere un evento `done` senza campi `fallback_stage`/`slm_prompt`.
#[allow(clippy::too_many_arguments)]
fn stream_event_done(
    risposta: String,
    fonti: Vec<FonteWeb>,
    azione: Option<String>,
    pending_action: Option<PendingAction>,
    agent_steps: Vec<AgentPlanStep>,
    nome_utente: String,
    ai_stage: Option<String>,
    ai_provider_label: Option<String>,
) -> StreamEvent {
    stream_event_done_with_stage(
        risposta,
        fonti,
        azione,
        pending_action,
        agent_steps,
        nome_utente,
        None,
        None,
        ai_stage,
        ai_provider_label,
    )
}

/// Costruisce un evento incrementale `delta` contenente un frammento di testo sicuro per la UI.
fn stream_event_delta(text: String) -> StreamEvent {
    StreamEvent {
        event_type: "delta".to_string(),
        text: Some(text),
        risposta: None,
        fonti: None,
        azione: None,
        pending_action: None,
        agent_steps: None,
        nome_utente: None,
        message: None,
        fallback_stage: None,
        slm_prompt: None,
        ai_stage: None,
        ai_provider_label: None,
    }
}

/// Costruisce un evento `meta` per aggiornare fonti web o avanzamento dei passaggi agentici in UI.
fn stream_event_meta(fonti: Option<Vec<FonteWeb>>, agent_steps: Vec<AgentPlanStep>) -> StreamEvent {
    StreamEvent {
        event_type: "meta".to_string(),
        text: None,
        risposta: None,
        fonti,
        azione: None,
        pending_action: None,
        agent_steps: if agent_steps.is_empty() {
            None
        } else {
            Some(agent_steps)
        },
        nome_utente: None,
        message: None,
        fallback_stage: None,
        slm_prompt: None,
        ai_stage: None,
        ai_provider_label: None,
    }
}

/// Classifica i tag `[AZIONE:...]` di sola lettura il cui output può essere restituito al modello
/// in un nuovo round del loop agentico (`Pianifica -> Esegui -> Verifica`) per produrre la sintesi finale.
fn is_agentic_read_action(tipo: &str) -> bool {
    matches!(
        tipo,
        "STATO_PC"
            | "INFO_SISTEMA"
            | "METEO"
            | "FILE_CERCA"
            | "FILE_LEGGI"
            | "RAG_CERCA"
            | "CALENDARIO_LISTA"
            | "ATTIVITA_LISTA"
            | "MAIL_LISTA"
            | "GMAIL_LISTA"
            | "CLOUD_CERCA"
            | "CLOUD_LEGGI"
            | "MCP_CALL"
    )
}

/// Interpreta il payload JSON di un tag `[AZIONE:MCP_CALL:...]` e verifica se richiede approvazione
/// esplicita dell'utente prima dell'esecuzione tramite `McpService::pending_action_if_needed`.
fn parse_pending_mcp_action(
    store: &MemoriaStore,
    mcp: &McpService,
    arg: &str,
) -> Option<PendingAction> {
    let val: Value = serde_json::from_str(arg).ok()?;
    let server_id = val
        .get("server_id")
        .or_else(|| val.get("server"))
        .and_then(|v| v.as_str())?
        .trim();
    let tool = val
        .get("tool")
        .or_else(|| val.get("name"))
        .and_then(|v| v.as_str())?
        .trim();
    let args = val.get("arguments").cloned().unwrap_or_else(|| json!({}));
    mcp.pending_action_if_needed(store, server_id, tool, args)
}

/// Assembla il system prompt completo destinato ai provider cloud (`Gemini`, `Groq`, `OpenAI`, `Anthropic`).
///
/// Include identità ATLAS, regole sul nome utente (memorizzarlo ma non ripeterlo spontaneamente),
/// telemetria dispositivo/app, cartelle locali autorizzate, meteo, stato Google/Microsoft Workspace,
/// sezioni dinamiche opzionali (domotica, RAG, MCP, abitudini proattive), ultimi 20 fatti in memoria
/// e la specifica formale dei tag `[RICERCA:...]` e `[AZIONE:...]` supportati dal motore agentico.
#[allow(clippy::too_many_arguments)]
fn build_system_instruction(
    mem: &MemoriaAtlas,
    weather_opt: Option<&WeatherData>,
    device: &DeviceProfile,
    stats: &SystemStats,
    cloud_status: &CloudSyncStatus,
    habits_block: &str,
    allowed_dirs: &[String],
    smarthome_block: &str,
    rag_block: &str,
    mcp_block: &str,
) -> String {
    let nome_utente = mem.impostazioni.nome_utente.trim();
    let ora_attuale = format_date_time_now();
    let fatti_testo = if mem.fatti.is_empty() {
        "Nessun fatto memorizzato al momento.".to_string()
    } else {
        mem.fatti
            .iter()
            .rev()
            .take(20)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|f| format!("- {}", f.testo))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let istruzione_nome = if nome_utente.is_empty() {
        "Non conosci ancora il nome dell'utente. Se l'utente si presenta o dice come chiamarlo, rispondi chiamandolo con quel nome e aggiungi alla fine della risposta: [AZIONE:IMPOSTA_NOME:NomeUtente]".to_string()
    } else {
        format!(
            "L'utente si chiama '{nome_utente}'. Conosci il suo nome, ma NON pronunciare né scrivere mai il suo nome nelle risposte (nemmeno nei saluti), a meno che non te lo chieda esplicitamente."
        )
    };

    let contesto_meteo = formatta_contesto_meteo(weather_opt);
    let contesto_dispositivo = formatta_contesto_dispositivo(device, stats);
    let regola_stile = stile_per_dispositivo(&device.device_kind);
    let mut ws_parts: Vec<String> = Vec::new();
    if cloud_status.connected {
        let email = if cloud_status.google_email.is_empty() {
            "account collegato".to_string()
        } else {
            cloud_status.google_email.clone()
        };
        let gmail_note = if cloud_status.google_gmail_enabled {
            "Calendar, Tasks, Gmail e Drive"
        } else {
            "Calendar, Tasks e Drive (Gmail disattivato su Client ID pubblico Strada A)"
        };
        ws_parts.push(format!("Google CONNESSO ({email}): {gmail_note}"));
    }
    if cloud_status.microsoft_connected {
        let email = if cloud_status.microsoft_email.is_empty() {
            "account collegato".to_string()
        } else {
            cloud_status.microsoft_email.clone()
        };
        ws_parts.push(format!(
            "Microsoft CONNESSO ({email}): Calendario Outlook, Microsoft To Do, Outlook Mail e OneDrive"
        ));
    }
    let stato_workspace = if ws_parts.is_empty() {
        "Workspace Cloud: NON CONNESSO (se l'utente chiede calendario, attività o email, invitalo ad aprire ☰ → Memoria & Backup e premere Accedi con Google o Accedi con Microsoft).".to_string()
    } else {
        ws_parts.join("\n")
    };
    let sezione_abitudini = if habits_block.trim().is_empty() {
        String::new()
    } else {
        format!(
            "ABITUDINI E CONTESTO PROATTIVO UTENTE (appresi localmente sul dispositivo):\n{}\n\n",
            habits_block.trim()
        )
    };
    let sezione_domotica = if smarthome_block.trim().is_empty() {
        String::new()
    } else {
        format!("{}\n\n", smarthome_block.trim())
    };
    let sezione_rag = if rag_block.trim().is_empty() {
        String::new()
    } else {
        format!("{}\n\n", rag_block.trim())
    };
    let sezione_mcp = if mcp_block.trim().is_empty() {
        String::new()
    } else {
        format!("{}\n\n", mcp_block.trim())
    };
    let cartelle_autorizzate = if allowed_dirs.is_empty() {
        "Nessuna cartella locale autorizzata.".to_string()
    } else {
        allowed_dirs
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    };

    format!(
        "Sei ATLAS, un assistente personale AI elegante, brillante e preciso. \
Parli sempre in italiano con tono chiaro, sicuro, leggermente ironico ma sempre utile. \
{istruzione_nome} Data e ora attuali: {ora_attuale}.\n\n\
DISPOSITIVO E SISTEMA ATTUALE:\n{contesto_dispositivo}\n\
Cartelle locali autorizzate per file/documenti: {cartelle_autorizzate}\n\n\
POSIZIONE E METEO LOCALE:\n{contesto_meteo}\n\n\
INTEGRAZIONI WORKSPACE:\n{stato_workspace}\n\n\
{sezione_domotica}\
{sezione_rag}\
{sezione_mcp}\
{sezione_abitudini}\
MEMORIA A LUNGO TERMINE (appunti della chat corrente):\n{fatti_testo}\n\n\
REGOLE DI RAGIONAMENTO:\n\
- {regola_stile}\n\
- Se l'utente chiede su che dispositivo stai girando, hardware, CPU, RAM, OS o quali app sono installate, usa direttamente i dati in DISPOSITIVO E SISTEMA ATTUALE.\n\
- Se l'utente chiede che tempo fa o le previsioni senza specificare una città: se in POSIZIONE E METEO LOCALE hai i dati della località attuale, usali direttamente per rispondere; se invece la località GPS non è disponibile, chiedi gentilmente di quale località desidera le previsioni.\n\
- Se la domanda richiede altre informazioni aggiornate, notizie, meteo di una città diversa o dati reali dal web che non conosci con certezza, rispondi SOLO con: [RICERCA:query ottimizzata per Google/DuckDuckGo]\n\
- Se l'utente ti chiede di ricordare qualcosa di personale, preferenze o appunti, aggiungi alla fine: [AZIONE:MEMORIZZA:fatto sintetico]\n\
- Se l'utente chiede di aprire un'applicazione di sistema o installata o eseguire un comando sul dispositivo, aggiungi alla fine uno di questi tag:\n\
  [AZIONE:APRI_APP:nome] (usa il nome esatto dall'elenco applicazioni se presente, es. Calcolatrice, Chrome, WhatsApp, Impostazioni)\n\
  [AZIONE:APRI_URL:https://...]\n\
  [AZIONE:STATO_PC]\n\
  [AZIONE:INFO_SISTEMA]\n\
  [AZIONE:METEO:citta]\n\
  [AZIONE:MEDIA:play_pause|next|prev|stop|mute] oppure [AZIONE:VOLUME:up|down|mute|0-100]\n\
  [AZIONE:LUMINOSITA:10-100]\n\
  [AZIONE:SCREENSHOT] (oppure [AZIONE:SCREENSHOT:analizza ...] se l'utente chiede di descrivere o analizzare lo schermo)\n\
  [AZIONE:FILE_CERCA:testo_o_nome] (cerca solo nelle cartelle locali autorizzate)\n\
  [AZIONE:FILE_LEGGI:percorso_completo_file] (legge e riassume un file di testo autorizzato)\n\
  [AZIONE:RAG_CERCA:query] (cerca nei documenti locali PDF/DOCX/MD indicizzati nel motore RAG con citazione pagina)\n\
- Azioni locali con CONFERMA ESPLICITA obbligatoria in chat (usare SOLO se richieste dall'utente):\n\
  [AZIONE:SISTEMA_BLOCCA]\n\
  [AZIONE:SISTEMA_SOSPENDI]\n\
  [AZIONE:FILE_RINOMINA:{{\"path\":\"...\",\"new_name\":\"nuovo_nome.ext\"}}]\n\
  [AZIONE:FILE_SPOSTA:{{\"path\":\"...\",\"destination_dir\":\"cartella_autorizzata\"}}]\n\
- Se l'utente chiede di consultare Calendario, Attività/To Do, Email o Documenti su Google Drive / OneDrive (sola lettura), aggiungi alla fine:\n\
  [AZIONE:CALENDARIO_LISTA]\n\
  [AZIONE:ATTIVITA_LISTA]\n\
  [AZIONE:MAIL_LISTA:query] (accetta anche [AZIONE:GMAIL_LISTA:query], es. unread oppure vuoto dopo i due punti per le ultime email)\n\
  [AZIONE:CLOUD_CERCA:query] (cerca documenti su Google Drive e OneDrive; usa query vuota per i recenti)\n\
  [AZIONE:CLOUD_LEGGI:nome_documento_o_provider|id] (legge e riassume al volo un documento su Google Drive o OneDrive)\n\
- Se l'utente chiede di CREARE/MODIFICARE un evento su Calendario, AGGIUNGERE/COMPLETARE un'attività o SCRIVERE una bozza email (richiede sempre conferma esplicita in chat; puoi includere \"provider\":\"google\"|\"microsoft\" se l'utente lo specifica), descrivi brevemente cosa stai per preparare e aggiungi alla fine uno di questi tag JSON validi:\n\
  [AZIONE:CALENDARIO_CREA:{{\"summary\":\"Titolo\",\"start\":\"YYYY-MM-DDTHH:MM:SS+01:00\",\"end\":\"YYYY-MM-DDTHH:MM:SS+01:00\",\"location\":\"\",\"description\":\"\"}}]\n\
  [AZIONE:CALENDARIO_MODIFICA:{{\"event_id\":\"id\",\"summary\":\"Titolo\",\"start\":\"...\",\"end\":\"...\",\"location\":\"\"}}]\n\
  [AZIONE:ATTIVITA_CREA:{{\"title\":\"Titolo\",\"notes\":\"\",\"due\":\"YYYY-MM-DD\"}}]\n\
  [AZIONE:ATTIVITA_COMPLETA:{{\"task_id\":\"id\",\"title\":\"Titolo\"}}]\n\
  [AZIONE:MAIL_BOZZA:{{\"to\":\"email@esempio.com\",\"subject\":\"Oggetto\",\"body\":\"Testo bozza\"}}]\n\
- Se l'utente chiede di controllare luci, prese, termostati, tapparelle, serrature, allarmi o scene di casa (per serrature/allarmi o `unlock`/`disarm` parte sempre conferma in chat), aggiungi alla fine:\n\
  [AZIONE:DOMOTICA:{{\"device_id\":\"id_o_nome\",\"command\":\"turn_on|turn_off|toggle|set_brightness|set_temperature|open|close|lock|unlock|arm|disarm\",\"value\":null}}]\n\
  [AZIONE:DOMOTICA_SCENA:nome_o_id_scena]\n\
- MOTORE AGENTICO MULTI-STEP (Pianifica -> Esegui -> Verifica): per compiti complessi che richiedono più passaggi, puoi concatenare prima i tag di sola lettura (`CALENDARIO_LISTA`, `MAIL_LISTA`, `RAG_CERCA`, `CLOUD_CERCA`, `FILE_LEGGI`, `STATO_PC`, `MCP_CALL` di lettura) e usare i dati osservati per generare la risposta finale o un'eventuale azione di scrittura soggetta a conferma.\n"
    )
}

/// Normalizza la radice HTTP di Ollama rimuovendo eventuali suffissi `/v1` e slash finali
/// per costruire correttamente gli endpoint nativi `/api/chat` e `/api/tags`.
fn ollama_native_root(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/v1")
        .unwrap_or(trimmed)
        .trim_end_matches('/')
        .to_string()
}

/// Estrae il frammento testuale (`message.content`) da una riga NDJSON di Ollama `/api/chat`,
/// oppure restituisce `Err(messaggio)` se Ollama segnala un errore inline nel JSON.
///
/// Le righe vuote o non JSON vengono ignorate restituendo `Ok(None)`.
fn extract_ollama_chat_delta(payload: &str) -> Result<Option<String>, String> {
    let trimmed = payload.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let val = match serde_json::from_str::<Value>(trimmed) {
        Ok(v) => v,
        Err(_) => return Ok(None),
    };
    if let Some(err) = val.get("error").and_then(|e| e.as_str()) {
        if !err.trim().is_empty() {
            return Err(err.trim().to_string());
        }
    }
    if let Some(txt) = val
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
    {
        if !txt.is_empty() {
            return Ok(Some(txt.to_string()));
        }
    }
    Ok(None)
}

/// Indica se lo stato HTTP (`404` Not Found / `405` Method Not Allowed) giustifica il fallback
/// dall'API nativa Ollama `/api/chat` all'endpoint standard OpenAI-compatible `/v1/chat/completions`.
fn is_ollama_native_fallback_status(status: u16) -> bool {
    matches!(status, 404 | 405)
}

/// Costruisce un prompt di sistema compatto per modelli locali (`Ollama` / `Mesh LAN`).
///
/// Riduce drasticamente i token in ingresso (abbattendo i tempi di *prompt-eval* su CPU o hardware
/// con RAM limitata) mantenendo comunque data, dispositivo, meteo sintetico, ultimi 6 fatti,
/// blocchi contestuali attivi (domotica/RAG/MCP/abitudini) e i tag `[RICERCA]`/`[AZIONE]` essenziali.
#[allow(clippy::too_many_arguments)]
fn build_compact_local_system_instruction(
    mem: &MemoriaAtlas,
    weather_opt: Option<&WeatherData>,
    device: &DeviceProfile,
    stats: &SystemStats,
    habits_block: &str,
    smarthome_block: &str,
    rag_block: &str,
    mcp_block: &str,
    fast_mode: bool,
) -> String {
    let nome_utente = mem.impostazioni.nome_utente.trim();
    let ora_attuale = format_date_time_now();
    let regola_nome = if nome_utente.is_empty() {
        "Se l'utente si presenta, aggiungi [AZIONE:IMPOSTA_NOME:Nome].".to_string()
    } else {
        format!("Conosci il nome ('{nome_utente}'), non ripeterlo se non richiesto.")
    };
    let regola_stile = if fast_mode {
        "Rispondi in italiano in modo diretto, chiaro e sintetico."
    } else {
        "Rispondi in italiano in modo chiaro, preciso e completo."
    };

    let fatti_brevi = if mem.fatti.is_empty() {
        String::new()
    } else {
        let items = mem
            .fatti
            .iter()
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|f| format!("- {}", f.testo))
            .collect::<Vec<_>>()
            .join("\n");
        format!("Memoria:\n{items}\n")
    };

    let meteo_breve = match weather_opt {
        Some(w) if !w.citta.trim().is_empty() => format!(
            "Meteo {}: {}°C, {}.\n",
            w.citta.trim(),
            format_metrico(&w.temp_c),
            w.desc
        ),
        _ => String::new(),
    };

    let extra_blocks: String = [smarthome_block, rag_block, mcp_block, habits_block]
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("{s}\n"))
        .collect();

    format!(
        "Sei ATLAS, assistente personale AI. {regola_stile} {regola_nome} Data: {ora_attuale}.\n\
Dispositivo: {} ({}), RAM {:.1}/{:.1} GB.\n\
{meteo_breve}{fatti_brevi}{extra_blocks}\
Tag opzionali a fine risposta solo se necessari:\n\
[RICERCA:query] per dati web aggiornati; [AZIONE:MEMORIZZA:fatto]; \
[AZIONE:APRI_APP:nome]; [AZIONE:STATO_PC]; [AZIONE:METEO:citta]; \
[AZIONE:VOLUME:up|down|mute|0-100]; [AZIONE:RAG_CERCA:query]; \
[AZIONE:DOMOTICA:{{\"device_id\":\"id\",\"command\":\"turn_on|turn_off|toggle\"}}].",
        device.os_name, device.device_label, stats.ram_used_gb, stats.ram_total_gb
    )
}

/// Rimuove i tag HTML, decodifica le entità più comuni e normalizza gli spazi multipli.
fn decode_html_entities(input: &str) -> String {
    let no_tags = re_html_tags().replace_all(input, "");
    let replaced = no_tags
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ");
    replaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Estrae l'URL reale di destinazione dai link di redirect DuckDuckGo contenenti `uddg=<percent-encoded>`.
fn clean_ddg_url(raw_url: &str) -> String {
    if let Some(pos) = raw_url.find("uddg=") {
        let rest = &raw_url[pos + 5..];
        let enc = rest.split('&').next().unwrap_or("");
        if let Ok(dec) = urlencoding::decode(enc) {
            if !dec.is_empty() {
                return dec.to_string();
            }
        }
    }
    raw_url.to_string()
}

/// Verifica se il modello Gemini appartiene alle famiglie che supportano `generationConfig.thinkingConfig`.
fn supports_thinking_level(model_id: &str) -> bool {
    let low = model_id.to_lowercase();
    low.starts_with("gemini-4-") || low.starts_with("gemini-3")
}

/// Calcola il prefisso visibile in streaming evitando di mostrare tag `[RICERCA:...]` o `[AZIONE:...]` incompleti.
///
/// # Sicurezza UTF-8
/// Gli indici restituiti corrispondono sempre alla posizione byte di `[` (ASCII 1 byte) oppure
/// a `buf.len()`, garantendo tagli validi sui confini carattere UTF-8.
///
/// # Comportamento
/// - Se `check_ricerca` è `true` e il testo iniziale è o potrebbe diventare `[RICERCA:...`,
///   trattiene tutto (`0`) finché il parser non conferma se è una ricerca web o testo normale.
/// - Se compare una `[` non ancora chiusa il cui suffisso è prefisso o istanza di `[AZIONE:` o
///   `[RICERCA:`, interrompe l'emissione immediatamente prima della parentesi quadra.
fn safe_visible_len(buf: &str, check_ricerca: bool) -> usize {
    let stripped = buf.trim_start();
    if check_ricerca {
        let up = stripped.to_uppercase();
        if up.len() < 10 && "[RICERCA:".starts_with(&up) {
            return 0;
        }
        if up.starts_with("[RICERCA:") {
            return 0;
        }
    }
    if let Some(idx) = buf.rfind('[') {
        if !buf[idx..].contains(']') {
            let tail = buf[idx..].to_uppercase();
            if "[AZIONE:".starts_with(&tail)
                || tail.starts_with("[AZIONE:")
                || "[RICERCA:".starts_with(&tail)
                || tail.starts_with("[RICERCA:")
            {
                return idx;
            }
        }
    }
    buf.len()
}

/// Modelli Google Gemini TTS gratuiti su endpoint `v1beta` ordinati per priorità (famiglia 3.x prima di 2.5).
const GEMINI_TTS_MODELS: &[&str] = &[
    "gemini-3.8-flash-lite-tts",
    "gemini-3.8-flash-tts",
    "gemini-3.1-flash-tts-preview",
    "gemini-2.5-flash-preview-tts",
];
/// Numero massimo di clip WAV brevi memorizzate in RAM per evitare rigenerazioni ripetute.
const MAX_TTS_CACHE_ITEMS: usize = 24;

/// Estrae i secondi di attesa dal campo `error.details[].retryDelay` delle risposte Google `429`.
///
/// Arrotonda per eccesso (`ceil`) e scarta valori non finiti o negativi.
fn extract_retry_delay_secs(raw_body: &str) -> Option<u64> {
    let parsed = serde_json::from_str::<Value>(raw_body).ok()?;
    let raw_delay = parsed
        .get("error")?
        .get("details")?
        .as_array()?
        .iter()
        .find_map(|item| item.get("retryDelay").and_then(|s| s.as_str()))?;
    let trimmed = raw_delay.trim().trim_end_matches('s').trim();
    let val: f64 = trimmed.parse().ok()?;
    if val.is_finite() && val >= 0.0 {
        Some(val.ceil() as u64)
    } else {
        None
    }
}

/// Converte una durata in secondi in formato compatto leggibile (`17h 15m`, `2m 10s`, `28s`).
fn format_retry_delay_human(secs: u64) -> String {
    if secs >= 3600 {
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        if mins > 0 {
            format!("{hours}h {mins}m")
        } else {
            format!("{hours}h")
        }
    } else if secs >= 60 {
        let mins = secs / 60;
        let rem = secs % 60;
        if rem > 0 {
            format!("{mins}m {rem}s")
        } else {
            format!("{mins}m")
        }
    } else {
        format!("{secs}s")
    }
}

/// Traduce in messaggio italiano compatto e privo di JSON grezzo gli errori HTTP di Gemini TTS.
///
/// Distingue in particolare `429` con quota `limit: 0` (modello non abilitato sul piano gratuito)
/// da `429` temporanei con `retryDelay`.
fn format_gemini_tts_http_error(model_name: &str, status: u16, raw_body: &str) -> String {
    let parsed = serde_json::from_str::<Value>(raw_body).ok();
    let msg_raw = parsed
        .as_ref()
        .and_then(|v| v.get("error"))
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
        .unwrap_or(raw_body)
        .lines()
        .next()
        .unwrap_or("")
        .trim();

    if status == 429 {
        let quota_zero = raw_body.contains("limit: 0");
        if quota_zero {
            return format!(
                "Modello TTS {model_name} non abilitato sul piano gratuito (quota limit: 0)."
            );
        }
        return match extract_retry_delay_secs(raw_body) {
            Some(secs) => format!(
                "Quota gratuita {model_name} esaurita (HTTP 429, reset tra ~{}).",
                format_retry_delay_human(secs)
            ),
            None => format!(
                "Quota Gemini TTS ({model_name}) momentaneamente raggiunta (HTTP 429)."
            ),
        };
    }

    let snippet: String = msg_raw.chars().take(160).collect();
    if snippet.is_empty() {
        format!("Errore Gemini TTS ({model_name}) HTTP {status}.")
    } else {
        format!("Errore Gemini TTS ({model_name}) HTTP {status}: {snippet}")
    }
}

/// Estrae l'eventuale frequenza di campionamento PCM (`rate=...`) dal MIME type restituito da Gemini TTS.
///
/// Accetta valori validi nell'intervallo `8000..=192000 Hz`; ripiega su `24000 Hz` (default Gemini).
fn parse_pcm_sample_rate(mime_type: Option<&str>) -> u32 {
    let Some(mime) = mime_type else {
        return 24000;
    };
    for part in mime.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed
            .strip_prefix("rate=")
            .or_else(|| trimmed.strip_prefix("RATE="))
        {
            if let Ok(rate) = val.trim().parse::<u32>() {
                if (8000..=192000).contains(&rate) {
                    return rate;
                }
            }
        }
    }
    24000
}

/// Incapsula byte PCM 16-bit mono grezzi in un header container WAV RIFF valido.
///
/// Se i dati iniziano già con i magic byte `RIFF`, li restituisce invariati evitando una doppia
/// intestazione. Altrimenti costruisce l'header canonico da 44 byte (`RIFF`/`WAVE`/`fmt `/`data`).
fn wrap_pcm_to_wav_with_rate(raw: Vec<u8>, sample_rate: u32) -> Vec<u8> {
    if raw.len() >= 4 && &raw[..4] == b"RIFF" {
        return raw;
    }
    let channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let byte_rate: u32 = sample_rate * u32::from(channels) * u32::from(bits_per_sample / 8);
    let block_align: u16 = channels * (bits_per_sample / 8);
    let data_size = raw.len() as u32;
    let riff_size = 36u32.saturating_add(data_size);

    let mut out = Vec::with_capacity(44 + raw.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());
    out.extend_from_slice(&raw);
    out
}

/// Helper di test che incapsula PCM mono 16-bit con frequenza predefinita `24000 Hz`.
#[cfg(test)]
fn wrap_pcm_to_wav_if_needed(raw: Vec<u8>) -> Vec<u8> {
    wrap_pcm_to_wav_with_rate(raw, 24000)
}

/// Estrae coppia `(base64_audio, mime_type_opzionale)` cercando in tutti i `parts` del primo candidato Gemini.
fn extract_gemini_tts_audio(data: &Value) -> Option<(&str, Option<&str>)> {
    let parts = data
        .get("candidates")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())?;

    for part in parts {
        if let Some(inline) = part.get("inlineData") {
            let b64 = inline
                .get("data")
                .and_then(|s| s.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let Some(audio_b64) = b64 {
                let mime = inline.get("mimeType").and_then(|s| s.as_str());
                return Some((audio_b64, mime));
            }
        }
    }
    None
}

// ============================================================================
// 4. Implementazione AiService (Ricerca Web, SSE Streaming & TTS)
// ============================================================================

impl AiService {
    /// Crea un'istanza di `AiService` configurando un client HTTP/1.1 dedicato per Gemini TTS.
    ///
    /// L'uso di `http1_only()` con `connect_timeout(6s)` riduce drasticamente gli errori di
    /// framing e stalli socket dietro VPN o proxy aziendali durante il download dell'audio.
    pub fn new(client: reqwest::Client) -> Self {
        let tts_client = reqwest::Client::builder()
            .http1_only()
            .connect_timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| client.clone());
        Self {
            client,
            tts_client,
            no_thinking_models: Mutex::new(HashSet::new()),
            unavailable_tts_models: Mutex::new(HashSet::new()),
            tts_cooldowns: Mutex::new(HashMap::new()),
            tts_cache: Mutex::new(HashMap::new()),
        }
    }

    /// Verifica se il modello Gemini è già stato marcato come privo di supporto `thinkingConfig`.
    ///
    /// Gestisce in modo resiliente l'eventuale poison del `Mutex` (`into_inner`).
    fn is_no_thinking(&self, model: &str) -> bool {
        let guard = match self.no_thinking_models.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard.contains(model)
    }

    /// Memorizza un modello Gemini come non compatibile con `thinkingConfig` per evitare retry HTTP `400`.
    fn mark_no_thinking(&self, model: &str) {
        let mut guard = match self.no_thinking_models.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard.insert(model.to_string());
    }

    /// Esegue una ricerca web gratuita su DuckDuckGo HTML (`kl=it-it`) con fallback automatico a Wikipedia IT.
    ///
    /// # Parametri
    /// - `query`: testo della query già ottimizzato per motore di ricerca.
    /// - `max_results`: numero massimo di risultati restituiti (da DuckDuckGo).
    ///
    /// # Fallback
    /// Se DuckDuckGo non risponde o non restituisce blocchi parsabili, interroga la REST API di
    /// riepilogo di Wikipedia Italia (`extract` limitato a 400 caratteri).
    pub async fn cerca_online(&self, query: &str, max_results: usize) -> Vec<RisultatoRicercaWeb> {
        let mut risultati = Vec::new();
        let form_body = format!("q={}&kl=it-it", urlencoding::encode(query));

        if let Ok(resp) = self
            .client
            .post("https://html.duckduckgo.com/html/")
            .header("User-Agent", BROWSER_USER_AGENT)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(form_body)
            .timeout(Duration::from_secs(9))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(html) = resp.text().await {
                    for block in html.split("class=\"result").skip(1) {
                        let Some(tm) = re_ddg_title().captures(block) else {
                            continue;
                        };
                        let Some(sm) = re_ddg_snippet().captures(block) else {
                            continue;
                        };
                        let href_raw = tm.get(1).map(|m| m.as_str()).unwrap_or("");
                        let title_raw = tm.get(2).map(|m| m.as_str()).unwrap_or("");
                        let snip_raw = sm.get(1).map(|m| m.as_str()).unwrap_or("");
                        let title = decode_html_entities(title_raw);
                        let snippet = decode_html_entities(snip_raw);
                        let url = clean_ddg_url(&decode_html_entities(href_raw));
                        if !title.is_empty() && !snippet.is_empty() {
                            risultati.push(RisultatoRicercaWeb {
                                title,
                                snippet,
                                url,
                            });
                            if risultati.len() >= max_results {
                                break;
                            }
                        }
                    }
                }
            }
        }

        if risultati.is_empty() {
            let wiki_url = format!(
                "https://it.wikipedia.org/api/rest_v1/page/summary/{}",
                urlencoding::encode(query)
            );
            if let Ok(resp) = self
                .client
                .get(&wiki_url)
                .header("User-Agent", BROWSER_USER_AGENT)
                .timeout(Duration::from_secs(6))
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(data) = resp.json::<Value>().await {
                        if let Some(extract) = data.get("extract").and_then(|v| v.as_str()) {
                            let title = data
                                .get("title")
                                .and_then(|v| v.as_str())
                                .unwrap_or(query)
                                .to_string();
                            let page_url = data
                                .get("content_urls")
                                .and_then(|c| c.get("desktop"))
                                .and_then(|d| d.get("page"))
                                .and_then(|u| u.as_str())
                                .unwrap_or("")
                                .to_string();
                            risultati.push(RisultatoRicercaWeb {
                                title,
                                snippet: extract.chars().take(400).collect(),
                                url: page_url,
                            });
                        }
                    }
                }
            }
        }

        risultati
    }

    /// Esegue il comando strutturato contenuto in un tag `[AZIONE:TIPO:ARG]`.
    ///
    /// Dispatch centralizzato verso tutti i sottosistemi di ATLAS:
    /// - Sistema e hardware (`STATO_PC`, `INFO_SISTEMA`, `APRI_APP`, `APRI_URL`, `MEDIA`, `VOLUME`,
    ///   `LUMINOSITA`, `SCREENSHOT` con analisi Vision opzionale);
    /// - File locali autorizzati (`FILE_CERCA`, `FILE_LEGGI`) e ricerca semantica/FTS5 (`RAG_CERCA`);
    /// - Memoria e profilo (`MEMORIZZA`, `IMPOSTA_NOME`) e meteo live (`METEO`);
    /// - Integrazioni Google/Microsoft Workspace (`CALENDARIO_LISTA`, `ATTIVITA_LISTA`, `MAIL_LISTA`,
    ///   `GMAIL_LISTA`, `CLOUD_CERCA`, `CLOUD_LEGGI`);
    /// - Domotica (`DOMOTICA`, `DOMOTICA_SCENA`) e tool esterni (`MCP_CALL`).
    ///
    /// # Valore restituito
    /// `Some(testo_esito)` da mostrare o restituire come osservazione nel round agentico successivo;
    /// `None` per azioni silenziose (`MEMORIZZA`, `IMPOSTA_NOME`) o delegate al client UI (`APRI_APP`).
    #[allow(clippy::too_many_arguments)]
    async fn esegui_azione(
        &self,
        tag_azione: &str,
        store: &MemoriaStore,
        modelli: &ModelliService,
        sistema: &SistemaService,
        device_control: &DeviceControlService,
        meteo: &MeteoService,
        cloud: &CloudSyncService,
        workspace: &WorkspaceService,
        smarthome: &SmartHomeService,
        rag: &RagService,
        mcp: &McpService,
        notifiche: &Arc<RegistroNotifiche>,
    ) -> Option<String> {
        let mut parts = tag_azione.splitn(2, ':');
        let tipo = parts.next().unwrap_or("").trim().to_uppercase();
        let arg = parts.next().unwrap_or("").trim();

        match tipo.as_str() {
            "STATO_PC" | "INFO_SISTEMA" => {
                let st = sistema.ottieni_stato();
                let prof = sistema.ottieni_profilo_dispositivo(false);
                Some(format!(
                    "{} ({} {}): CPU {} ({} core) al {}%, RAM {}/{} GB ({}%), disco libero {}/{} GB, {} app rilevate.",
                    prof.device_label,
                    prof.os_name,
                    prof.os_version,
                    prof.cpu_brand,
                    prof.cpu_cores,
                    st.cpu,
                    st.ram_used_gb,
                    st.ram_total_gb,
                    st.ram_percent,
                    prof.disk_free_gb,
                    prof.disk_total_gb,
                    prof.installed_apps_count
                ))
            }
            "APRI_APP" if !arg.is_empty() => {
                let res = sistema.avvia_app(arg);
                if res.delegated_to_client {
                    None
                } else {
                    Some(res.message)
                }
            }
            "CALENDARIO_LISTA" => {
                let st = cloud.get_status(store);
                if !st.connected && !st.microsoft_connected {
                    return Some("Nessun account Google o Microsoft collegato: aprilo da ☰ → Memoria & Backup.".to_string());
                }
                let ov = workspace.get_overview(store, cloud).await;
                if ov.calendar_events.is_empty() {
                    if let Some(err) = ov.calendar_error {
                        return Some(err);
                    }
                    return Some("Non hai eventi in programma nei prossimi 7 giorni.".to_string());
                }
                let both = st.connected && st.microsoft_connected;
                let list: Vec<String> = ov
                    .calendar_events
                    .iter()
                    .take(8)
                    .map(|e| {
                        let tag = if both {
                            if e.provider == "microsoft" { "[Microsoft] " } else { "[Google] " }
                        } else {
                            ""
                        };
                        format!("• {tag}{} ({})", e.summary, e.start)
                    })
                    .collect();
                Some(format!("Prossimi impegni in calendario:\n{}", list.join("\n")))
            }
            "ATTIVITA_LISTA" => {
                let st = cloud.get_status(store);
                if !st.connected && !st.microsoft_connected {
                    return Some("Nessun account Google o Microsoft collegato: aprilo da ☰ → Memoria & Backup.".to_string());
                }
                let ov = workspace.get_overview(store, cloud).await;
                if ov.tasks.is_empty() {
                    if let Some(err) = ov.tasks_error {
                        return Some(err);
                    }
                    return Some("Non ci sono attività aperte al momento.".to_string());
                }
                let both = st.connected && st.microsoft_connected;
                let list: Vec<String> = ov
                    .tasks
                    .iter()
                    .take(10)
                    .map(|t| {
                        let tag = if both {
                            if t.provider == "microsoft" { "[Microsoft] " } else { "[Google] " }
                        } else {
                            ""
                        };
                        if t.due.is_empty() {
                            format!("• {tag}{}", t.title)
                        } else {
                            format!("• {tag}{} (scadenza {})", t.title, &t.due[..t.due.len().min(10)])
                        }
                    })
                    .collect();
                Some(format!("Attività aperte:\n{}", list.join("\n")))
            }
            "GMAIL_LISTA" | "MAIL_LISTA" => {
                let st = cloud.get_status(store);
                if !st.connected && !st.microsoft_connected {
                    return Some("Nessun account Google o Microsoft collegato: aprilo da ☰ → Memoria & Backup.".to_string());
                }
                if !st.google_gmail_enabled && !st.microsoft_connected {
                    return Some("La lettura Gmail OAuth richiede un Client ID personale in Avanzate (Strada A). Collega Microsoft in ☰ → Memoria & Backup per leggere Outlook Email con 1 clic.".to_string());
                }
                let mut emails = Vec::new();
                let mut errs = Vec::new();
                if st.google_gmail_enabled {
                    match cloud.get_access_token(store).await {
                        Ok(token) => match workspace.list_emails(&token, arg, 6).await {
                            Ok(v) => emails.extend(v),
                            Err(e) => errs.push(e.to_string()),
                        },
                        Err(e) => errs.push(e.to_string()),
                    }
                }
                if st.microsoft_connected {
                    match cloud.get_microsoft_access_token(store).await {
                        Ok(ms_token) => match workspace.ms_list_emails(&ms_token, arg, 6).await {
                            Ok(v) => emails.extend(v),
                            Err(e) => errs.push(e.to_string()),
                        },
                        Err(e) => errs.push(e.to_string()),
                    }
                }
                if emails.is_empty() {
                    if !errs.is_empty() {
                        return Some(errs.join(" · "));
                    }
                    return Some("Nessuna email trovata per questa richiesta.".to_string());
                }
                let both = st.google_gmail_enabled && st.microsoft_connected;
                let list: Vec<String> = emails
                    .iter()
                    .take(6)
                    .map(|m| {
                        let prov = if both {
                            if m.provider == "microsoft" { "[Outlook] " } else { "[Gmail] " }
                        } else {
                            ""
                        };
                        let stato = if m.unread { "[Non letta] " } else { "" };
                        format!("• {prov}{stato}{} — {}", m.subject, m.from)
                    })
                    .collect();
                Some(format!("Ultime email:\n{}", list.join("\n")))
            }
            "METEO" => {
                let q = if arg.is_empty() {
                    store.citta_default()
                } else {
                    arg.to_string()
                };
                let query = format!("citta={}", urlencoding::encode(&q));
                let m = meteo.ottieni_meteo(store, notifiche, &query).await;
                if m.ok {
                    Some(format!(
                        "A {} ci sono {}°C, {}.",
                        m.citta,
                        format_metrico(&m.temp_c),
                        m.desc
                    ))
                } else {
                    Some("Servizio meteo temporaneamente non raggiungibile.".to_string())
                }
            }
            "MEMORIZZA" if !arg.is_empty() => {
                store.aggiungi_fatto(arg);
                None
            }
            "IMPOSTA_NOME" if !arg.is_empty() => {
                store.aggiorna_impostazioni(&json!({ "nome_utente": arg }));
                None
            }
            "APRI_URL" if arg.starts_with("http://") || arg.starts_with("https://") => {
                Some(format!("Puoi aprire il collegamento direttamente: {arg}"))
            }
            "MEDIA" => {
                let low = arg.to_lowercase();
                let cmd = match low.as_str() {
                    "play" | "pausa" | "pause" | "play_pause" | "play/pausa" | "" => "play_pause",
                    "next" | "avanti" | "successiva" | "next_track" => "next_track",
                    "prev" | "indietro" | "precedente" | "prev_track" => "prev_track",
                    "stop" => "stop",
                    "mute" | "muto" | "silenzia" | "volume_mute" => "volume_mute",
                    "up" | "alza" | "volume_up" => "volume_up",
                    "down" | "abbassa" | "volume_down" => "volume_down",
                    _ => low.as_str(),
                };
                match device_control.execute_media_control(cmd, None) {
                    Ok(r) => Some(r.message),
                    Err(e) => Some(e.to_string()),
                }
            }
            "VOLUME" => {
                let low = arg.to_lowercase();
                if let Ok(num) = low.trim_end_matches('%').trim().parse::<u8>() {
                    match device_control.execute_media_control("volume_set", Some(num.min(100))) {
                        Ok(r) => Some(r.message),
                        Err(e) => Some(e.to_string()),
                    }
                } else {
                    let cmd = if low.contains("mute") || low.contains("muto") || low.contains("silenz") {
                        "volume_mute"
                    } else if low.contains("down") || low.contains("abbass") || low.contains("giu") || low.contains("meno") {
                        "volume_down"
                    } else {
                        "volume_up"
                    };
                    match device_control.execute_media_control(cmd, None) {
                        Ok(r) => Some(r.message),
                        Err(e) => Some(e.to_string()),
                    }
                }
            }
            "LUMINOSITA" | "LUMINOSITÀ" => {
                let num = arg.trim_end_matches('%').trim().parse::<u8>().unwrap_or(70);
                match device_control.set_brightness(num) {
                    Ok(r) => Some(r.message),
                    Err(e) => Some(e.to_string()),
                }
            }
            "SCREENSHOT" => match device_control.capture_screenshot(store) {
                Ok((shot, b64_opt)) => {
                    let ask_vision = !arg.is_empty();
                    if ask_vision {
                        if let Some(b64) = b64_opt {
                            let prompt = if arg.eq_ignore_ascii_case("analizza") {
                                "Descrivi e analizza brevemente in italiano cosa è visibile in questo screenshot dello schermo."
                            } else {
                                arg
                            };
                            match self
                                .analizza_immagine(store, modelli, notifiche, &b64, "image/png", prompt)
                                .await
                            {
                                Ok(ans) => {
                                    return Some(format!(
                                        "{} ({})\n\nAnalisi visiva:\n{}",
                                        shot.message, shot.path, ans
                                    ));
                                }
                                Err(err) => {
                                    return Some(format!(
                                        "{} ({})\nNota analisi visiva: {}",
                                        shot.message, shot.path, err
                                    ));
                                }
                            }
                        }
                    }
                    Some(format!("{} Percorso: {}", shot.message, shot.path))
                }
                Err(e) => Some(e.to_string()),
            },
            "FILE_CERCA" => {
                let res = device_control.search_local_files(store, arg, 8);
                if res.files.is_empty() {
                    Some(format!(
                        "Nessun file trovato per '{}' nelle cartelle autorizzate ({}).",
                        arg,
                        res.allowed_dirs.join(", ")
                    ))
                } else {
                    let rows: Vec<String> = res
                        .files
                        .iter()
                        .map(|f| format!("• {} ({:.1} KB) — {}", f.name, f.size_bytes as f64 / 1024.0, f.path))
                        .collect();
                    Some(format!(
                        "File trovati nelle cartelle autorizzate:\n{}",
                        rows.join("\n")
                    ))
                }
            }
            "FILE_LEGGI" if !arg.is_empty() => {
                match device_control.read_local_file(store, arg, Some(8000)) {
                    Ok(file_res) => match self
                        .riassumi_testo_breve(store, modelli, notifiche, &file_res.name, &file_res.content)
                        .await
                    {
                        Ok(summary) => Some(format!(
                            "File: {} ({})\n{}",
                            file_res.name, file_res.path, summary
                        )),
                        Err(_) => Some(format!(
                            "Contenuto di {}:\n{}",
                            file_res.name,
                            file_res.content.chars().take(1800).collect::<String>()
                        )),
                    },
                    Err(e) => Some(e.to_string()),
                }
            }
            "CLOUD_CERCA" => {
                let st = cloud.get_status(store);
                if !st.connected && !st.microsoft_connected {
                    return Some("Nessun account Google o Microsoft collegato: aprilo da ☰ → Memoria & Backup.".to_string());
                }
                let res = workspace.search_documents(store, cloud, arg, None, 10).await;
                if res.documents.is_empty() {
                    let mut notes = Vec::new();
                    if let Some(e) = res.google_error {
                        notes.push(format!("Google: {e}"));
                    }
                    if let Some(e) = res.microsoft_error {
                        notes.push(format!("Microsoft: {e}"));
                    }
                    if !notes.is_empty() {
                        return Some(notes.join(" · "));
                    }
                    return Some(if arg.is_empty() {
                        "Nessun documento recente trovato su Google Drive / OneDrive.".to_string()
                    } else {
                        format!("Nessun documento cloud trovato per '{arg}'.")
                    });
                }
                let rows: Vec<String> = res
                    .documents
                    .iter()
                    .take(8)
                    .map(|d| {
                        let tag = if d.provider == "microsoft" { "[OneDrive]" } else { "[Drive]" };
                        let kb = if d.size_bytes > 0 {
                            format!(" ({:.1} KB)", d.size_bytes as f64 / 1024.0)
                        } else {
                            String::new()
                        };
                        format!("• {tag} {}{kb} — ID: {}|{}", d.name, d.provider, d.id)
                    })
                    .collect();
                Some(format!("Documenti cloud trovati:\n{}", rows.join("\n")))
            }
            "CLOUD_LEGGI" if !arg.is_empty() => {
                let st = cloud.get_status(store);
                if !st.connected && !st.microsoft_connected {
                    return Some("Nessun account Google o Microsoft collegato: aprilo da ☰ → Memoria & Backup.".to_string());
                }
                let (prov, fid, fname, fmime) = if let Some((p, id_part)) = arg.split_once('|') {
                    (p.trim().to_string(), id_part.trim().to_string(), String::new(), String::new())
                } else {
                    let found = workspace.search_documents(store, cloud, arg, None, 3).await;
                    let Some(first) = found.documents.into_iter().next() else {
                        return Some(format!("Nessun documento cloud trovato corrispondente a '{arg}'."));
                    };
                    (first.provider, first.id, first.name, first.mime_type)
                };
                match workspace.read_document(store, cloud, &prov, &fid, &fname, &fmime).await {
                    Ok((doc, bin_for_ai)) => {
                        let summary_res = if let Some((b64, mime)) = bin_for_ai {
                            self.analizza_immagine(
                                store,
                                modelli,
                                notifiche,
                                &b64,
                                &mime,
                                &format!("Riassumi in italiano in 4-7 punti chiari il documento '{}'.", doc.name),
                            )
                            .await
                        } else {
                            self.riassumi_testo_breve(store, modelli, notifiche, &doc.name, &doc.content)
                                .await
                        };
                        match summary_res {
                            Ok(sum) => Some(format!(
                                "Documento {} ({}):\n{}",
                                doc.name,
                                if doc.provider == "microsoft" { "OneDrive" } else { "Google Drive" },
                                sum
                            )),
                            Err(_) => Some(format!(
                                "Testo estratto da {}:\n{}",
                                doc.name,
                                doc.content.chars().take(1800).collect::<String>()
                            )),
                        }
                    }
                    Err(e) => Some(e.to_string()),
                }
            }
            "DOMOTICA" if !arg.is_empty() => {
                let Ok(parsed) = serde_json::from_str::<Value>(arg) else {
                    return Some("Formato comando domotica non valido.".to_string());
                };
                let device_id = parsed
                    .get("device_id")
                    .or_else(|| parsed.get("id"))
                    .or_else(|| parsed.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let command = parsed
                    .get("command")
                    .or_else(|| parsed.get("action"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("toggle")
                    .trim();
                let value = parsed.get("value").cloned().filter(|v| !v.is_null());
                match smarthome
                    .run_command(store, device_id, command, value, false)
                    .await
                {
                    Ok(res) => Some(res.message),
                    Err(e) => Some(e.to_string()),
                }
            }
            "DOMOTICA_SCENA" if !arg.is_empty() => {
                match smarthome.run_scene(store, arg, false).await {
                    Ok(res) => Some(res.message),
                    Err(e) => Some(e.to_string()),
                }
            }
            "RAG_CERCA" if !arg.is_empty() => {
                match rag.search(store, &store.impostazioni(), arg, 5).await {
                    Ok(res) if !res.hits.is_empty() => {
                        let rows: Vec<String> = res
                            .hits
                            .iter()
                            .map(|h| {
                                format!(
                                    "• {} ({}, ril. {:.2}): {}",
                                    h.doc_name, h.page_label, h.score, h.snippet
                                )
                            })
                            .collect();
                        Some(format!("Documenti locali RAG per '{arg}':\n{}", rows.join("\n")))
                    }
                    Ok(res) => Some(res.message),
                    Err(e) => Some(e.to_string()),
                }
            }
            "MCP_CALL" if !arg.is_empty() => {
                let Ok(val) = serde_json::from_str::<Value>(arg) else {
                    return Some("Parametri MCP_CALL non validi (atteso JSON con server_id e tool).".to_string());
                };
                let server_id = val
                    .get("server_id")
                    .or_else(|| val.get("server"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let tool = val
                    .get("tool")
                    .or_else(|| val.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let args = val.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let res = mcp.call_tool(store, server_id, tool, args, false).await;
                if res.ok {
                    Some(format!("Output tool MCP '{}':\n{}", res.tool_name, res.content))
                } else {
                    Some(res.error.unwrap_or_else(|| "Errore esecuzione tool MCP.".to_string()))
                }
            }
            _ => None,
        }
    }

    /// Esegue streaming SSE verso Google Gemini (`:streamGenerateContent?alt=sse`).
    ///
    /// # Gestione adattiva `thinkingConfig` e parti `thought`
    /// - Attiva `thinkingLevel: LOW` in modalità rapida e `HIGH` in modalità approfondita sui
    ///   modelli Gemini 3/4 che lo supportano.
    /// - Se l'endpoint risponde HTTP `400` con `thinkingConfig` attivo, memorizza il modello in
    ///   `no_thinking_models` e ritenta automaticamente la stessa chiamata senza `generationConfig`.
    /// - Durante il parsing SSE scarta eventuali frammenti interni con `thought == true` così da
    ///   emettere all'utente esclusivamente la risposta finale.
    ///
    /// # Valore restituito
    /// `Ok(true)` se è stato emesso almeno un chunk testuale non vuoto, `Ok(false)` se lo stream è
    /// terminato vuoto, `Err` su errori di rete o HTTP non 2xx.
    async fn stream_gemini(
        &self,
        api_key: &str,
        model: &str,
        system_instruction: &str,
        turns: &[TurnoAi],
        fast_mode: bool,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> AtlasResult<bool> {
        let contents: Vec<Value> = turns
            .iter()
            .map(|t| {
                json!({
                    "role": if t.role == "model" { "model" } else { "user" },
                    "parts": [{ "text": t.text }]
                })
            })
            .collect();

        let use_thinking = supports_thinking_level(model) && !self.is_no_thinking(model);
        let mut body = json!({
            "systemInstruction": { "parts": [{ "text": system_instruction }] },
            "contents": contents
        });
        // Abilita il livello di ragionamento adattivo (LOW = risposta rapida, HIGH = analisi approfondita)
        if use_thinking {
            body["generationConfig"] = json!({
                "thinkingConfig": {
                    "thinkingLevel": if fast_mode { "LOW" } else { "HIGH" }
                }
            });
        }

        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse&key={}",
            urlencoding::encode(model),
            urlencoding::encode(api_key)
        );

        let mut resp = self
            .client
            .post(&url)
            .header("User-Agent", "aistudio-build")
            .json(&body)
            .send()
            .await?;

        // Se il modello rifiuta `thinkingConfig` con HTTP 400, lo memorizziamo nella cache negativa
        // e ritentiamo subito una richiesta standard priva di `generationConfig`.
        if resp.status().as_u16() == 400 && use_thinking {
            self.mark_no_thinking(model);
            let fallback_body = json!({
                "systemInstruction": { "parts": [{ "text": system_instruction }] },
                "contents": turns.iter().map(|t| json!({
                    "role": if t.role == "model" { "model" } else { "user" },
                    "parts": [{ "text": t.text }]
                })).collect::<Vec<_>>()
            });
            resp = self
                .client
                .post(&url)
                .header("User-Agent", "aistudio-build")
                .json(&fallback_body)
                .send()
                .await?;
        }

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(AtlasError::Messaggio(format!("[{status}] {err_text}")));
        }

        // Buffer di byte per ricomporre le righe SSE complete anche quando i chunk TCP spezzano UTF-8
        let mut emitted = false;
        let mut stream = resp.bytes_stream();
        let mut line_buf: Vec<u8> = Vec::new();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res?;
            line_buf.extend_from_slice(&chunk);
            while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
                let raw_line: Vec<u8> = line_buf.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&raw_line);
                let trimmed = line.trim();
                if !trimmed.starts_with("data:") {
                    continue;
                }
                let payload = trimmed[5..].trim();
                if payload.is_empty() || payload == "[DONE]" {
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<Value>(payload) {
                    if let Some(parts) = val
                        .get("candidates")
                        .and_then(|c| c.get(0))
                        .and_then(|c| c.get("content"))
                        .and_then(|c| c.get("parts"))
                        .and_then(|p| p.as_array())
                    {
                        for p in parts {
                            // Esclude i token interni di ragionamento (`thought: true`) dallo stream visibile
                            if p.get("thought").and_then(|t| t.as_bool()) == Some(true) {
                                continue;
                            }
                            if let Some(txt) = p.get("text").and_then(|t| t.as_str()) {
                                if !txt.is_empty() {
                                    emitted = true;
                                    on_chunk(txt);
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(emitted)
    }

    /// Esegue streaming NDJSON sull'endpoint nativo Ollama (`/api/chat`) con `keep_alive`
    /// e parametri `num_ctx`/`num_predict`/`temperature` adattivi alla modalità rapida/approfondita.
    ///
    /// # Fallback trasparente
    /// Restituisce `Ok(None)` in caso di HTTP `404` o `405`, permettendo al chiamante di ripiegare
    /// automaticamente su `/v1/chat/completions` per backend OpenAI-compatible (LM Studio, vLLM, ecc.).
    #[allow(clippy::too_many_arguments)]
    async fn stream_ollama_native(
        &self,
        root_url: &str,
        model: &str,
        system_instruction: &str,
        turns: &[TurnoAi],
        fast_mode: bool,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> AtlasResult<Option<bool>> {
        let mut messages = vec![json!({ "role": "system", "content": system_instruction })];
        for t in turns {
            if t.text.is_empty() {
                continue;
            }
            messages.push(json!({
                "role": if t.role == "model" { "assistant" } else { "user" },
                "content": t.text
            }));
        }

        // Parametri adattivi Ollama: finestra e temperatura ridotte in modalità rapida per CPU/RAM limitata
        let (num_ctx, num_predict, temperature) = if fast_mode {
            (OLLAMA_CTX_FAST, OLLAMA_PREDICT_FAST, 0.4)
        } else {
            (OLLAMA_CTX_DEEP, OLLAMA_PREDICT_DEEP, 0.6)
        };

        let url = format!("{}/api/chat", root_url.trim_end_matches('/'));
        let resp = self
            .client
            .post(&url)
            .json(&json!({
                "model": model,
                "messages": messages,
                "stream": true,
                "keep_alive": OLLAMA_KEEP_ALIVE,
                "options": {
                    "num_ctx": num_ctx,
                    "num_predict": num_predict,
                    "temperature": temperature
                }
            }))
            .send()
            .await?;

        let status = resp.status().as_u16();
        // Su 404/405 il server locale non espone `/api/chat` nativo: segnala al chiamante il fallback `/v1`
        if is_ollama_native_fallback_status(status) {
            return Ok(None);
        }
        if !resp.status().is_success() {
            let err_text = resp.text().await.unwrap_or_default();
            return Err(AtlasError::Messaggio(format!("[{status}] {err_text}")));
        }

        let mut emitted = false;
        let mut stream = resp.bytes_stream();
        let mut line_buf: Vec<u8> = Vec::new();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res?;
            line_buf.extend_from_slice(&chunk);
            while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
                let raw_line: Vec<u8> = line_buf.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&raw_line);
                match extract_ollama_chat_delta(&line) {
                    Ok(Some(delta)) => {
                        emitted = true;
                        on_chunk(&delta);
                    }
                    Ok(None) => {}
                    Err(msg) => return Err(AtlasError::Messaggio(msg)),
                }
            }
        }

        // Elabora l'eventuale ultima riga NDJSON priva di newline finale
        if !line_buf.is_empty() {
            let tail = String::from_utf8_lossy(&line_buf);
            match extract_ollama_chat_delta(&tail) {
                Ok(Some(delta)) => {
                    emitted = true;
                    on_chunk(&delta);
                }
                Ok(None) => {}
                Err(msg) => return Err(AtlasError::Messaggio(msg)),
            }
        }

        Ok(Some(emitted))
    }

    /// Wrapper per lo streaming SSE verso endpoint OpenAI-compatible standard (`/chat/completions`).
    ///
    /// Usato per Groq, OpenAI e come fallback per server AI locali compatibili.
    async fn stream_openai_compatible(
        &self,
        base_url: &str,
        api_key: &str,
        model: &str,
        system_instruction: &str,
        turns: &[TurnoAi],
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> AtlasResult<bool> {
        let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
        self.stream_openai_compatible_url(
            &url,
            api_key,
            None,
            model,
            system_instruction,
            turns,
            on_chunk,
        )
        .await
    }

    /// Esegue streaming SSE generico verso un URL esplicito compatibile OpenAI Chat Completions.
    ///
    /// Supporta opzionalmente sia Bearer token (`api_key`) sia un header custom (es.
    /// `X-Atlas-Mesh-Pin` usato per autenticare i nodi **ATLAS Mesh** in rete locale).
    /// Estrae incrementalmente `choices[0].delta.content` ignorando il sentinella `[DONE]`.
    #[allow(clippy::too_many_arguments)]
    async fn stream_openai_compatible_url(
        &self,
        url: &str,
        api_key: &str,
        extra_header: Option<(&str, &str)>,
        model: &str,
        system_instruction: &str,
        turns: &[TurnoAi],
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> AtlasResult<bool> {
        let mut messages = vec![json!({ "role": "system", "content": system_instruction })];
        for t in turns {
            if t.text.is_empty() {
                continue;
            }
            messages.push(json!({
                "role": if t.role == "model" { "assistant" } else { "user" },
                "content": t.text
            }));
        }

        let mut req = self.client.post(url);
        if !api_key.trim().is_empty() {
            req = req.bearer_auth(api_key);
        }
        if let Some((k, v)) = extra_header {
            req = req.header(k, v);
        }
        let resp = req
            .json(&json!({
                "model": model,
                "messages": messages,
                "stream": true
            }))
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(AtlasError::Messaggio(format!("[{status}] {err_text}")));
        }

        let mut emitted = false;
        let mut stream = resp.bytes_stream();
        let mut line_buf: Vec<u8> = Vec::new();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res?;
            line_buf.extend_from_slice(&chunk);
            while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
                let raw_line: Vec<u8> = line_buf.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&raw_line);
                let trimmed = line.trim();
                if !trimmed.starts_with("data:") {
                    continue;
                }
                let payload = trimmed[5..].trim();
                if payload.is_empty() || payload == "[DONE]" {
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<Value>(payload) {
                    if let Some(delta) = val
                        .get("choices")
                        .and_then(|c| c.get(0))
                        .and_then(|c| c.get("delta"))
                        .and_then(|d| d.get("content"))
                        .and_then(|t| t.as_str())
                    {
                        if !delta.is_empty() {
                            emitted = true;
                            on_chunk(delta);
                        }
                    }
                }
            }
        }

        Ok(emitted)
    }

    /// Esegue streaming SSE verso l'API nativa Anthropic Messages (`/v1/messages`).
    ///
    /// Invia `x-api-key` e `anthropic-version: 2023-06-01` con `max_tokens: 2048` e propaga
    /// unicamente il testo contenuto negli eventi `content_block_delta` (`delta.text`).
    async fn stream_anthropic(
        &self,
        api_key: &str,
        model: &str,
        system_instruction: &str,
        turns: &[TurnoAi],
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> AtlasResult<bool> {
        let messages: Vec<Value> = turns
            .iter()
            .filter(|t| !t.text.is_empty())
            .map(|t| {
                json!({
                    "role": if t.role == "model" { "assistant" } else { "user" },
                    "content": t.text
                })
            })
            .collect();

        let resp = self
            .client
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&json!({
                "model": model,
                "max_tokens": 2048,
                "system": system_instruction,
                "messages": messages,
                "stream": true
            }))
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(AtlasError::Messaggio(format!("[{status}] {err_text}")));
        }

        let mut emitted = false;
        let mut stream = resp.bytes_stream();
        let mut line_buf: Vec<u8> = Vec::new();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res?;
            line_buf.extend_from_slice(&chunk);
            while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
                let raw_line: Vec<u8> = line_buf.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&raw_line);
                let trimmed = line.trim();
                if !trimmed.starts_with("data:") {
                    continue;
                }
                let payload = trimmed[5..].trim();
                if payload.is_empty() {
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<Value>(payload) {
                    if val.get("type").and_then(|v| v.as_str()) == Some("content_block_delta") {
                        if let Some(txt) = val
                            .get("delta")
                            .and_then(|d| d.get("text"))
                            .and_then(|t| t.as_str())
                        {
                            if !txt.is_empty() {
                                emitted = true;
                                on_chunk(txt);
                            }
                        }
                    }
                }
            }
        }

        Ok(emitted)
    }

    /// Esegue la generazione in streaming applicando la catena di fallback resiliente (Stadi 1–3).
    ///
    /// # Ordine dei tentativi
    /// 1. Provider/modello attivo selezionato dall'utente (se Gemini, accoda anche i fallback
    ///    `gemini-4-hydrogen`, `gemini-3.1-flash-lite` e `gemini-flash-latest`);
    /// 2. Server AI locale (`localhost`: prima `/api/chat` nativo Ollama, poi `/v1/chat/completions`);
    /// 3. Nodi **ATLAS Mesh** in LAN autenticati tramite PIN condiviso (`X-Atlas-Mesh-Pin`).
    ///
    /// Per Ollama locale e Mesh LAN usa il prompt compatto `local_system_instruction` e limita
    /// la storia recente a `OLLAMA_LOCAL_TURNS_FAST` turni quando `ragionamento_rapido` è attivo.
    ///
    /// # Valore restituito
    /// `Ok(AiExecutionMeta)` con stadio ed etichetta provider del primo backend che emette output;
    /// `Err` con l'ultimo errore riscontrato se tutti i tentativi falliscono (attiva poi Stadi 4–5).
    #[allow(clippy::too_many_arguments)]
    async fn stream_with_fallback(
        &self,
        store: &MemoriaStore,
        modelli: &ModelliService,
        mesh: Option<&MeshService>,
        notifiche: &Arc<RegistroNotifiche>,
        system_instruction: &str,
        local_system_instruction: Option<&str>,
        turns: &[TurnoAi],
        mut on_chunk: impl FnMut(&str) + Send,
    ) -> AtlasResult<AiExecutionMeta> {
        let imp = store.impostazioni();
        let (provider, model) = modelli.modello_attivo(store, notifiche, None).await;
        let fast_mode = imp.ragionamento_rapido;
        // Stadio 1: prova prima il modello attivo e, per Gemini, una scaletta di modelli di ripiego gratuiti
        let mut tentativi: Vec<(String, String)> = vec![(provider.clone(), model)];
        if provider == "gemini" {
            for fb in [
                "gemini-4-hydrogen",
                "gemini-3.1-flash-lite",
                "gemini-flash-latest",
            ] {
                if !tentativi.iter().any(|(p, m)| p == "gemini" && m == fb) {
                    tentativi.push(("gemini".to_string(), fb.to_string()));
                }
            }
        }
        // Stadio 1b (Fase 43): failover cross-provider cloud gratuito su errori 429/quota/timeout.
        let or_key_opt = store
            .get_secret(crate::models::OPENROUTER_VAULT_KEY)
            .filter(|k| chiave_valida(k));
        for (fb_prov, fb_mod) in build_cloud_failover_candidates(
            &provider,
            or_key_opt.is_some(),
            chiave_valida(&imp.groq_api_key),
            chiave_valida(&imp.gemini_api_key),
        ) {
            if !tentativi.iter().any(|(p, m)| p == &fb_prov && m == &fb_mod) {
                tentativi.push((fb_prov, fb_mod));
            }
        }
        // Stadio 2 (Livello 1): fallback automatico verso Ollama/LM Studio locale
        if provider != "local" && imp.local_ai_enabled && !imp.local_ai_url.trim().is_empty() {
            if let Ok((local_models, _, _)) = discover_local_models(&self.client, &imp.local_ai_url).await {
                if let Some(first_local) = local_models.first() {
                    tentativi.push(("local".to_string(), first_local.id.clone()));
                }
            }
        }

        // Stadio 3 (Livello 2): fallback verso nodi Ollama Desktop su rete ATLAS Mesh autenticati con PIN
        let mesh_nodes = if let Some(m_svc) = mesh {
            let nodes = discover_mesh_nodes(store, m_svc, &self.client).await;
            for node in &nodes {
                if node.ok {
                    if let Some(first_m) = node.models.first() {
                        let mesh_model_key = format!("{}::{}", node.peer_id, first_m.id);
                        if !tentativi
                            .iter()
                            .any(|(p, m)| p == "mesh_local" && m == &mesh_model_key)
                        {
                            tentativi.push(("mesh_local".to_string(), mesh_model_key));
                        }
                    }
                }
            }
            nodes
        } else {
            Vec::new()
        };

        let local_v1_base = {
            let base = normalize_local_api_base(&imp.local_ai_url);
            if base.ends_with("/v1") {
                base
            } else {
                format!("{base}/v1")
            }
        };

        let mut ultimo_errore = "Nessun provider AI disponibile".to_string();
        for (prov, mod_id) in tentativi {
            let mut mesh_node_name: Option<String> = None;
            let res = match prov.as_str() {
                "gemini" if chiave_valida(&imp.gemini_api_key) => {
                    self.stream_gemini(
                        imp.gemini_api_key.trim(),
                        &mod_id,
                        system_instruction,
                        turns,
                        fast_mode,
                        &mut on_chunk,
                    )
                    .await
                }
                "groq" if chiave_valida(&imp.groq_api_key) => {
                    self.stream_openai_compatible(
                        "https://api.groq.com/openai/v1",
                        imp.groq_api_key.trim(),
                        &mod_id,
                        system_instruction,
                        turns,
                        &mut on_chunk,
                    )
                    .await
                }
                "openrouter" => {
                    let or_key = store
                        .get_secret(crate::models::OPENROUTER_VAULT_KEY)
                        .unwrap_or_default();
                    if chiave_valida(&or_key) {
                        self.stream_openai_compatible(
                            "https://openrouter.ai/api/v1",
                            or_key.trim(),
                            &mod_id,
                            system_instruction,
                            turns,
                            &mut on_chunk,
                        )
                        .await
                    } else {
                        Err(AtlasError::Messaggio("Chiave OpenRouter non configurata.".to_string()))
                    }
                }
                "openai" if chiave_valida(&imp.openai_api_key) => {
                    self.stream_openai_compatible(
                        "https://api.openai.com/v1",
                        imp.openai_api_key.trim(),
                        &mod_id,
                        system_instruction,
                        turns,
                        &mut on_chunk,
                    )
                    .await
                }
                "anthropic" if chiave_valida(&imp.anthropic_api_key) => {
                    self.stream_anthropic(
                        imp.anthropic_api_key.trim(),
                        &mod_id,
                        system_instruction,
                        turns,
                        &mut on_chunk,
                    )
                    .await
                }
                "local" if imp.local_ai_enabled && !imp.local_ai_url.trim().is_empty() => {
                    let local_prompt = local_system_instruction.unwrap_or(system_instruction);
                    let local_turns = if fast_mode && turns.len() > OLLAMA_LOCAL_TURNS_FAST {
                        &turns[turns.len() - OLLAMA_LOCAL_TURNS_FAST..]
                    } else {
                        turns
                    };
                    let ollama_root = ollama_native_root(&local_v1_base);
                    match self
                        .stream_ollama_native(
                            &ollama_root,
                            &mod_id,
                            local_prompt,
                            local_turns,
                            fast_mode,
                            &mut on_chunk,
                        )
                        .await
                    {
                        Ok(Some(emitted)) => Ok(emitted),
                        Ok(None) => {
                            self.stream_openai_compatible(
                                &local_v1_base,
                                "",
                                &mod_id,
                                local_prompt,
                                local_turns,
                                &mut on_chunk,
                            )
                            .await
                        }
                        Err(e) => Err(e),
                    }
                }
                "mesh_local" => {
                    let Some((peer_id, remote_model)) = mod_id.split_once("::") else {
                        continue;
                    };
                    let Some(m_svc) = mesh else {
                        continue;
                    };
                    let Some(pin) = m_svc.get_peer_pin(store, peer_id) else {
                        continue;
                    };
                    let matched_node = mesh_nodes.iter().find(|n| n.peer_id == peer_id);
                    mesh_node_name = matched_node.map(|n| n.peer_name.clone());
                    let Some(node_url) = matched_node
                        .map(|n| n.endpoint_url.clone())
                        .or_else(|| {
                            m_svc
                                .list_peers(store)
                                .into_iter()
                                .find(|p| p.id == peer_id)
                                .map(|p| p.endpoint_url)
                        })
                    else {
                        continue;
                    };
                    let mesh_stream_url =
                        format!("{}/api/local-ai/chat/stream", node_url.trim_end_matches('/'));
                    let local_prompt = local_system_instruction.unwrap_or(system_instruction);
                    let local_turns = if fast_mode && turns.len() > OLLAMA_LOCAL_TURNS_FAST {
                        &turns[turns.len() - OLLAMA_LOCAL_TURNS_FAST..]
                    } else {
                        turns
                    };
                    self.stream_openai_compatible_url(
                        &mesh_stream_url,
                        "",
                        Some(("X-Atlas-Mesh-Pin", pin.as_str())),
                        remote_model,
                        local_prompt,
                        local_turns,
                        &mut on_chunk,
                    )
                    .await
                }
                _ => continue,
            };

            // Se lo stream ha restituito `Ok(false)` (nessun token) o `Err`, prosegue con il prossimo stadio
            match res {
                Ok(true) => {
                    let (stage, provider_label) = match prov.as_str() {
                        "local" => (
                            "localhost".to_string(),
                            format!("Localhost · {mod_id}"),
                        ),
                        "mesh_local" => {
                            let peer_tag = mesh_node_name.unwrap_or_else(|| "LAN".to_string());
                            let short_m = mod_id.split_once("::").map(|(_, m)| m).unwrap_or(&mod_id);
                            (
                                "ollama_mesh".to_string(),
                                format!("Ollama Mesh ({peer_tag}) · {short_m}"),
                            )
                        }
                        _ => (
                            "cloud".to_string(),
                            format!("{} · {mod_id}", crate::models::provider_label(&prov)),
                        ),
                    };
                    return Ok(AiExecutionMeta {
                        stage,
                        provider_label,
                    });
                }
                Ok(false) => {}
                Err(e) => {
                    ultimo_errore = e.to_string();
                }
            }
        }

        Err(AtlasError::Messaggio(ultimo_errore))
    }

    /// Analizza un'immagine codificata in base64 utilizzando il primo provider Vision disponibile.
    ///
    /// Catena di fallback sequenziale:
    /// 1. **Google Gemini** (`inlineData`, timeout 35s, ignora parti `thought`);
    /// 2. **OpenAI** (`image_url` data URI, fallback `gpt-4o-mini`);
    /// 3. **Anthropic** (`source.type = base64`, fallback `claude-3-5-sonnet-latest`).
    ///
    /// # Parametri
    /// - `base64_data`: contenuto binario dell'immagine senza prefisso `data:...;base64,`.
    /// - `mime_type`: tipo MIME (es. `"image/png"`, `"image/jpeg"`).
    /// - `prompt`: richiesta testuale (usa un prompt italiano predefinito se vuota).
    pub async fn analizza_immagine(
        &self,
        store: &MemoriaStore,
        modelli: &ModelliService,
        notifiche: &Arc<RegistroNotifiche>,
        base64_data: &str,
        mime_type: &str,
        prompt: &str,
    ) -> AtlasResult<String> {
        let imp = store.impostazioni();
        let (active_prov, active_model) = modelli.modello_attivo(store, notifiche, None).await;
        let prompt_text = if prompt.trim().is_empty() {
            "Descrivi in italiano in modo chiaro e sintetico cosa mostra questa immagine."
        } else {
            prompt.trim()
        };

        if chiave_valida(&imp.gemini_api_key) {
            let model = if active_prov == "gemini" && !active_model.is_empty() {
                active_model.as_str()
            } else {
                "gemini-flash-latest"
            };
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                urlencoding::encode(model),
                urlencoding::encode(imp.gemini_api_key.trim())
            );
            let body = json!({
                "contents": [{
                    "role": "user",
                    "parts": [
                        { "text": prompt_text },
                        { "inlineData": { "mimeType": mime_type, "data": base64_data } }
                    ]
                }]
            });
            if let Ok(resp) = self.client.post(&url).header("User-Agent", "aistudio-build").json(&body).timeout(Duration::from_secs(35)).send().await {
                if resp.status().is_success() {
                    if let Ok(val) = resp.json::<Value>().await {
                        if let Some(parts) = val
                            .get("candidates")
                            .and_then(|c| c.get(0))
                            .and_then(|c| c.get("content"))
                            .and_then(|c| c.get("parts"))
                            .and_then(|p| p.as_array())
                        {
                            let out: String = parts
                                .iter()
                                .filter(|p| !p.get("thought").and_then(|v| v.as_bool()).unwrap_or(false))
                                .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                                .collect::<Vec<_>>()
                                .join("");
                            if !out.trim().is_empty() {
                                return Ok(out.trim().to_string());
                            }
                        }
                    }
                }
            }
        }

        if chiave_valida(&imp.openai_api_key) {
            let model = if active_prov == "openai" && !active_model.is_empty() {
                active_model.as_str()
            } else {
                "gpt-4o-mini"
            };
            let data_uri = format!("data:{mime_type};base64,{base64_data}");
            let body = json!({
                "model": model,
                "messages": [{
                    "role": "user",
                    "content": [
                        { "type": "text", "text": prompt_text },
                        { "type": "image_url", "image_url": { "url": data_uri } }
                    ]
                }]
            });
            if let Ok(resp) = self
                .client
                .post("https://api.openai.com/v1/chat/completions")
                .bearer_auth(imp.openai_api_key.trim())
                .json(&body)
                .timeout(Duration::from_secs(35))
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(val) = resp.json::<Value>().await {
                        if let Some(txt) = val
                            .get("choices")
                            .and_then(|c| c.get(0))
                            .and_then(|c| c.get("message"))
                            .and_then(|m| m.get("content"))
                            .and_then(|t| t.as_str())
                        {
                            if !txt.trim().is_empty() {
                                return Ok(txt.trim().to_string());
                            }
                        }
                    }
                }
            }
        }

        if chiave_valida(&imp.anthropic_api_key) {
            let model = if active_prov == "anthropic" && !active_model.is_empty() {
                active_model.as_str()
            } else {
                "claude-3-5-sonnet-latest"
            };
            let body = json!({
                "model": model,
                "max_tokens": 1024,
                "messages": [{
                    "role": "user",
                    "content": [
                        {
                            "type": "image",
                            "source": { "type": "base64", "media_type": mime_type, "data": base64_data }
                        },
                        { "type": "text", "text": prompt_text }
                    ]
                }]
            });
            if let Ok(resp) = self
                .client
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", imp.anthropic_api_key.trim())
                .header("anthropic-version", "2023-06-01")
                .json(&body)
                .timeout(Duration::from_secs(35))
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(val) = resp.json::<Value>().await {
                        if let Some(txt) = val
                            .get("content")
                            .and_then(|c| c.get(0))
                            .and_then(|b| b.get("text"))
                            .and_then(|t| t.as_str())
                        {
                            if !txt.trim().is_empty() {
                                return Ok(txt.trim().to_string());
                            }
                        }
                    }
                }
            }
        }

        Err(AtlasError::Messaggio(
            "Nessun provider AI con supporto Vision disponibile (configura Gemini, OpenAI o Anthropic).".to_string(),
        ))
    }

    /// Esegue una generazione AI testuale breve e isolata senza alterare la cronologia chat attiva.
    ///
    /// Riutilizza `stream_with_fallback` accumulando i delta in memoria e scartando risposte vuote.
    pub async fn completa_prompt_breve(
        &self,
        store: &MemoriaStore,
        modelli: &ModelliService,
        notifiche: &Arc<RegistroNotifiche>,
        system_prompt: &str,
        user_prompt: &str,
    ) -> AtlasResult<String> {
        let mut acc = String::new();
        self.stream_with_fallback(
            store,
            modelli,
            None,
            notifiche,
            system_prompt,
            None,
            &[TurnoAi {
                role: "user".to_string(),
                text: user_prompt.to_string(),
            }],
            |delta| acc.push_str(delta),
        )
        .await?;
        let trimmed = acc.trim().to_string();
        if trimmed.is_empty() {
            Err(AtlasError::Messaggio("Risposta AI vuota".to_string()))
        } else {
            Ok(trimmed)
        }
    }

    /// Riassume in italiano (3–6 punti sintetici) i primi 6000 caratteri di un file locale.
    pub async fn riassumi_testo_breve(
        &self,
        store: &MemoriaStore,
        modelli: &ModelliService,
        notifiche: &Arc<RegistroNotifiche>,
        nome_file: &str,
        contenuto: &str,
    ) -> AtlasResult<String> {
        let prompt = format!(
            "Riassumi in italiano in 3-6 punti sintetici e chiari il contenuto del file locali '{nome_file}':\n\n{}",
            contenuto.chars().take(6000).collect::<String>()
        );
        self.completa_prompt_breve(
            store,
            modelli,
            notifiche,
            "Sei ATLAS: riassumi file locali in italiano in modo preciso, diretto e leggibile senza inventare dati.",
            &prompt,
        )
        .await
    }

    /// Orchestratore principale della chat in streaming multi-step (`Pianifica -> Esegui -> Verifica`).
    ///
    /// # Flusso end-to-end
    /// 1. **Verifica configurazione (Stadi 4–5 immediati)**: se mancano sia chiavi/backend locali
    ///    sia peer Mesh, tenta comunque un eventuale SLM on-device (`embedded-slm`) e in alternativa
    ///    notifica lo stato `unconfigured`.
    /// 2. **Preparazione contesto**: raccoglie profilo OS, statistiche live, stato cloud, abitudini
    ///    proattive, cartelle autorizzate, stato domotica, snippet RAG e tool MCP, costruendo sia il
    ///    prompt completo (cloud) sia quello compatto (Ollama/Mesh). Recupera gli ultimi 14 turni.
    /// 3. **Loop agentico (fino a `MAX_AGENT_ROUNDS = 3`)**:
    ///    - trasmette i delta testuali filtrando i tag `[AZIONE:...]` e trattenendo `[RICERCA:...]`
    ///      tramite `safe_visible_len`;
    ///    - su errore totale del primo round senza testo già emesso, tenta Stadio 4 (`embedded-slm`)
    ///      e poi Stadio 5 (`build_deterministic_offline_reply`);
    ///    - se rileva `[RICERCA:query]` nel round 0, esegue la ricerca web, emette evento `meta`
    ///      con le fonti trovate e rilancia un round con il grounding web;
    ///    - per ogni `[AZIONE:...]`, verifica prima se va sospesa come `PendingAction` (scritture
    ///      Workspace, azioni sensibili dispositivo, unlock/disarm domotica, tool MCP mutanti);
    ///      altrimenti la esegue e, per azioni di sola lettura (`is_agentic_read_action`), restituisce
    ///      l'esito come osservazione al round successivo.
    /// 4. **Persistenza e chiusura**: salva il turno in SQLite annotando stadio e provider effettivi
    ///    e invia l'evento finale `done`.
    #[allow(clippy::too_many_arguments)]
    pub async fn ragiona_e_rispondi_stream(
        &self,
        store: &MemoriaStore,
        modelli: &ModelliService,
        sistema: &SistemaService,
        device_control: &DeviceControlService,
        meteo: &MeteoService,
        cloud: &CloudSyncService,
        workspace: &WorkspaceService,
        smarthome: &SmartHomeService,
        rag: &RagService,
        mcp: &McpService,
        mesh: &MeshService,
        notifiche: &Arc<RegistroNotifiche>,
        messaggio_utente: &str,
        weather_context: Option<WeatherData>,
        mut emit: impl FnMut(StreamEvent) + Send,
    ) {
        let has_mesh_peers = !mesh.list_peers(store).is_empty();
        if !store.has_any_ai_backend() && !has_mesh_peers {
            if let Some((slm_reply, slm_id)) =
                try_generate_embedded_slm_for_chat(store, sistema, "Sei ATLAS, assistente personale sintetico in italiano.", messaggio_utente).await
            {
                let label = format!("SLM On-Device · {slm_id}");
                store.registra_turno_chat_con_stadio(
                    messaggio_utente,
                    &slm_reply,
                    Some("slm_on_device".to_string()),
                    Some(label.clone()),
                );
                emit(stream_event_delta(slm_reply.clone()));
                emit(stream_event_done(
                    slm_reply,
                    Vec::new(),
                    None,
                    None,
                    Vec::new(),
                    store.impostazioni().nome_utente.trim().to_string(),
                    Some("slm_on_device".to_string()),
                    Some(label),
                ));
                return;
            }
            emit(stream_event_done_with_stage(
                "Non risulta configurata nessuna API Key o AI Locale. Apri Widget → Sistema → Chiavi per inserire una chiave o abilitare Ollama/LM Studio locale.".to_string(),
                Vec::new(),
                None,
                None,
                Vec::new(),
                store.impostazioni().nome_utente.trim().to_string(),
                Some("unconfigured".to_string()),
                Some(messaggio_utente.to_string()),
                Some("offline_deterministic".to_string()),
                Some("Offline · Nessun provider".to_string()),
            ));
            return;
        }

        let mem = store.carica();
        let device_profile = sistema.ottieni_profilo_dispositivo(false);
        let sys_stats = sistema.ottieni_stato();
        let cloud_status = cloud.get_status(store);
        let habits_block = ProactiveService::new().build_habits_prompt_block(store);
        let allowed_dirs = device_control.get_allowed_dirs(store);
        let smarthome_state = smarthome.get_state(store).await;
        let smarthome_block = smarthome.build_prompt_block(&smarthome_state);
        let rag_block = rag
            .build_prompt_context(store, &mem.impostazioni, messaggio_utente, 4)
            .await;
        let mcp_block = mcp.build_prompt_context(store);
        let system_instruction = build_system_instruction(
            &mem,
            weather_context.as_ref(),
            &device_profile,
            &sys_stats,
            &cloud_status,
            &habits_block,
            &allowed_dirs,
            &smarthome_block,
            &rag_block,
            &mcp_block,
        );
        let local_system_instruction = build_compact_local_system_instruction(
            &mem,
            weather_context.as_ref(),
            &device_profile,
            &sys_stats,
            &habits_block,
            &smarthome_block,
            &rag_block,
            &mcp_block,
            mem.impostazioni.ragionamento_rapido,
        );
        let mut turns: Vec<TurnoAi> = mem
            .conversazione
            .iter()
            .rev()
            .take(14)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m: &MessaggioChat| TurnoAi {
                role: m.role.clone(),
                text: m.text.clone(),
            })
            .collect();
        turns.push(TurnoAi {
            role: "user".to_string(),
            text: messaggio_utente.to_string(),
        });

        let mut fonti: Vec<FonteWeb> = Vec::new();
        let mut agent_steps: Vec<AgentPlanStep> = Vec::new();
        let mut pending_action: Option<PendingAction> = None;
        let mut ultima_azione: Option<String> = None;
        let mut risposta_finale = String::new();
        let mut has_streamed_text = false;
        let mut exec_meta: Option<AiExecutionMeta> = None;

        for round in 0..MAX_AGENT_ROUNDS {
            let mut raw_buf = String::new();
            let mut emitted_len = 0usize;
            let mut is_search = false;
            let allow_search_gate = round == 0;
            if has_streamed_text && round > 0 {
                emit(stream_event_delta("\n\n".to_string()));
            }

            let stream_res = self
                .stream_with_fallback(
                    store,
                    modelli,
                    Some(mesh),
                    notifiche,
                    &system_instruction,
                    Some(&local_system_instruction),
                    &turns,
                    |chunk| {
                        raw_buf.push_str(chunk);
                        if allow_search_gate
                            && !is_search
                            && raw_buf.trim_start().to_uppercase().starts_with("[RICERCA:")
                        {
                            is_search = true;
                        }
                        if is_search {
                            return;
                        }
                        let clean_step = re_azione_all().replace_all(&raw_buf, "").into_owned();
                        let clean_now = if round > 0 {
                            re_ricerca_all().replace_all(&clean_step, "").into_owned()
                        } else {
                            clean_step
                        };
                        let safe_end = safe_visible_len(&clean_now, allow_search_gate);
                        if safe_end > emitted_len
                            && clean_now.is_char_boundary(emitted_len)
                            && clean_now.is_char_boundary(safe_end)
                        {
                            let delta = &clean_now[emitted_len..safe_end];
                            emitted_len = safe_end;
                            if !delta.is_empty() {
                                has_streamed_text = true;
                                emit(stream_event_delta(delta.to_string()));
                            }
                        }
                    },
                )
                .await;

            let meta_out = match stream_res {
                Ok(meta) => meta,
                Err(err) => {
                    let msg = err.to_string();
                    notifiche.registra("error", "AI Stream", &msg);
                    // Fallback Stadio 4/5: se nessun backend generativo ha risposto prima del primo byte
                    // tenta prima un eventuale SLM on-device (`embedded-slm`), altrimenti ripiega su
                    // una risposta offline deterministica basata su SQLite, RAG e telemetria locale.
                    if !has_streamed_text && round == 0 {
                        if let Some((slm_reply, slm_id)) = try_generate_embedded_slm_for_chat(
                            store,
                            sistema,
                            &system_instruction,
                            messaggio_utente,
                        )
                        .await
                        {
                            let label = format!("SLM On-Device · {slm_id}");
                            store.registra_turno_chat_con_stadio(
                                messaggio_utente,
                                &slm_reply,
                                Some("slm_on_device".to_string()),
                                Some(label.clone()),
                            );
                            emit(stream_event_delta(slm_reply.clone()));
                            emit(stream_event_done(
                                slm_reply,
                                fonti,
                                ultima_azione,
                                pending_action,
                                agent_steps,
                                store.impostazioni().nome_utente.trim().to_string(),
                                Some("slm_on_device".to_string()),
                                Some(label),
                            ));
                            return;
                        }
                        let offline_reply = build_deterministic_offline_reply(
                            store,
                            sistema,
                            rag,
                            notifiche,
                            messaggio_utente,
                            weather_context.as_ref(),
                            &msg,
                        )
                        .await;
                        emit(stream_event_done_with_stage(
                            offline_reply,
                            fonti,
                            ultima_azione,
                            pending_action,
                            agent_steps,
                            store.impostazioni().nome_utente.trim().to_string(),
                            Some("slm_or_deterministic".to_string()),
                            Some(messaggio_utente.to_string()),
                            Some("offline_deterministic".to_string()),
                            Some("Offline deterministico".to_string()),
                        ));
                        return;
                    }
                    emit(stream_event_done(
                        format!("Mi dispiace, si è verificato un errore nei sistemi: {msg}"),
                        fonti,
                        ultima_azione,
                        pending_action,
                        agent_steps,
                        store.impostazioni().nome_utente.trim().to_string(),
                        exec_meta.as_ref().map(|m| m.stage.clone()),
                        exec_meta.as_ref().map(|m| m.provider_label.clone()),
                    ));
                    return;
                }
            };
            exec_meta = Some(meta_out);

            // Nel round iniziale un tag `[RICERCA:...]` attiva la ricerca web e riapre un nuovo round con grounding
            if allow_search_gate {
                if let Some(cap) = re_ricerca().captures(&raw_buf) {
                    let query = cap.get(1).map(|m| m.as_str()).unwrap_or("").trim().to_string();
                    let risultati_web = self.cerca_online(&query, 4).await;
                    fonti = risultati_web
                        .iter()
                        .filter(|r| !r.url.is_empty())
                        .map(|r| FonteWeb {
                            title: r.title.clone(),
                            url: r.url.clone(),
                        })
                        .collect();

                    agent_steps.push(AgentPlanStep {
                        step_index: agent_steps.len() + 1,
                        phase: "Esegui".to_string(),
                        action_tag: "RICERCA".to_string(),
                        description: format!("Ricerca web: {query}"),
                        status: "completed".to_string(),
                        result_excerpt: format!("{} fonti trovate", fonti.len()),
                    });
                    emit(stream_event_meta(
                        if fonti.is_empty() { None } else { Some(fonti.clone()) },
                        agent_steps.clone(),
                    ));

                    let contesto_web = if risultati_web.is_empty() {
                        "Nessun risultato trovato online.".to_string()
                    } else {
                        risultati_web
                            .iter()
                            .map(|r| format!("- {}: {} (Fonte: {})", r.title, r.snippet, r.url))
                            .collect::<Vec<_>>()
                            .join("\n")
                    };

                    turns.push(TurnoAi {
                        role: "model".to_string(),
                        text: raw_buf,
                    });
                    turns.push(TurnoAi {
                        role: "user".to_string(),
                        text: format!(
                            "Ecco i risultati della ricerca online per '{query}':\n{contesto_web}\n\n\
Ora rispondi all'utente sintetizzando questi dati in stile ATLAS, senza usare il tag [RICERCA:...]."
                        ),
                    });
                    continue;
                }
            }

            // Estrae tutti i tag `[AZIONE:...]` emessi in questo round e ripulisce il testo visibile finale
            let raw_actions: Vec<String> = re_azione()
                .captures_iter(&raw_buf)
                .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
                .collect();

            let without_act = re_azione_all().replace_all(&raw_buf, "").into_owned();
            let step_clean = re_ricerca_all()
                .replace_all(&without_act, "")
                .trim()
                .to_string();
            if !step_clean.is_empty() {
                if risposta_finale.is_empty() {
                    risposta_finale = step_clean;
                } else {
                    risposta_finale = format!("{risposta_finale}\n\n{step_clean}");
                }
            }

            if raw_actions.is_empty() {
                if !agent_steps.is_empty() {
                    agent_steps.push(AgentPlanStep {
                        step_index: agent_steps.len() + 1,
                        phase: "Verifica".to_string(),
                        action_tag: "SINTESI".to_string(),
                        description: "Verifica finale e sintesi risposta".to_string(),
                        status: "completed".to_string(),
                        result_excerpt: "Risposta completata".to_string(),
                    });
                }
                break;
            }

            let mut observations: Vec<String> = Vec::new();
            for act in &raw_actions {
                if ultima_azione.is_none() {
                    ultima_azione = Some(act.clone());
                }
                let mut parts = act.splitn(2, ':');
                let tipo = parts.next().unwrap_or("").trim().to_uppercase();
                let arg = parts.next().unwrap_or("").trim();

                // Guardia di sicurezza: intercetta le azioni mutanti o critiche trasformandole
                // in `PendingAction` in attesa di approvazione esplicita dell'utente in chat.
                if let Some(pending) = parse_pending_workspace_action(&tipo, arg)
                    .or_else(|| parse_pending_device_action(&tipo, arg))
                    .or_else(|| {
                        if tipo == "DOMOTICA" {
                            parse_pending_smarthome_action(store, arg)
                        } else if tipo == "MCP_CALL" {
                            parse_pending_mcp_action(store, mcp, arg)
                        } else {
                            None
                        }
                    })
                {
                    agent_steps.push(AgentPlanStep {
                        step_index: agent_steps.len() + 1,
                        phase: "Verifica".to_string(),
                        action_tag: tipo.clone(),
                        description: pending.title.clone(),
                        status: "awaiting_approval".to_string(),
                        result_excerpt: pending.summary.clone(),
                    });
                    pending_action = Some(pending);
                    break;
                }

                if let Some(esito) = self
                    .esegui_azione(
                        act,
                        store,
                        modelli,
                        sistema,
                        device_control,
                        meteo,
                        cloud,
                        workspace,
                        smarthome,
                        rag,
                        mcp,
                        notifiche,
                    )
                    .await
                {
                    let excerpt: String = esito.chars().take(160).collect();
                    agent_steps.push(AgentPlanStep {
                        step_index: agent_steps.len() + 1,
                        phase: "Esegui".to_string(),
                        action_tag: tipo.clone(),
                        description: format!("Esecuzione {tipo}"),
                        status: "completed".to_string(),
                        result_excerpt: excerpt,
                    });

                    if round + 1 < MAX_AGENT_ROUNDS && is_agentic_read_action(&tipo) {
                        observations.push(format!("[{tipo}]:\n{esito}"));
                    } else if risposta_finale.is_empty() {
                        risposta_finale = esito;
                    } else {
                        risposta_finale = format!("{risposta_finale}\n{esito}");
                    }
                }
            }

            if !agent_steps.is_empty() {
                emit(stream_event_meta(None, agent_steps.clone()));
            }

            if pending_action.is_some() || observations.is_empty() || round + 1 >= MAX_AGENT_ROUNDS {
                break;
            }

            turns.push(TurnoAi {
                role: "model".to_string(),
                text: raw_buf,
            });
            turns.push(TurnoAi {
                role: "user".to_string(),
                text: format!(
                    "Ecco l'esito dei passaggi appena eseguiti:\n{}\n\n\
Completa ora la risposta verificata per l'utente in italiano (oppure emetti il tag [AZIONE:...] successivo se resta un'operazione finale richiesta).",
                    observations.join("\n\n")
                ),
            });
        }

        let final_stage = exec_meta.as_ref().map(|m| m.stage.clone());
        let final_label = exec_meta.as_ref().map(|m| m.provider_label.clone());
        store.registra_turno_chat_con_stadio(
            messaggio_utente,
            &risposta_finale,
            final_stage.clone(),
            final_label.clone(),
        );

        emit(stream_event_done(
            risposta_finale,
            fonti,
            ultima_azione,
            pending_action,
            agent_steps,
            store.impostazioni().nome_utente.trim().to_string(),
            final_stage,
            final_label,
        ));
    }

    /// Controlla se un modello Gemini TTS è già stato escluso per `404` o quota `limit: 0`.
    fn tts_model_unavailable(&self, model: &str) -> bool {
        let guard = match self.unavailable_tts_models.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard.contains(model)
    }

    /// Marca un modello Gemini TTS come permanentemente non disponibile per la sessione corrente.
    fn mark_tts_model_unavailable(&self, model: &str) {
        let mut guard = match self.unavailable_tts_models.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard.insert(model.to_string());
    }

    /// Restituisce il messaggio di cooldown `429` se ancora attivo per la stessa coppia `(modello, api_key)`.
    ///
    /// Il confronto con `api_key` garantisce che sostituendo la chiave nelle impostazioni il
    /// cooldown residuo della vecchia chiave venga immediatamente ignorato.
    fn get_tts_cooldown_msg(&self, model: &str, api_key: &str) -> Option<String> {
        let guard = match self.tts_cooldowns.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let (until, key_sig, msg) = guard.get(model)?;
        if key_sig == api_key && Instant::now() < *until {
            Some(msg.clone())
        } else {
            None
        }
    }

    /// Registra un cooldown temporaneo per un modello TTS (limitato tra `15 s` e `3600 s`).
    fn mark_tts_cooldown(&self, model: &str, api_key: &str, secs: u64, msg: String) {
        let mut guard = match self.tts_cooldowns.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let clamped = secs.clamp(15, 3600);
        guard.insert(
            model.to_string(),
            (Instant::now() + Duration::from_secs(clamped), api_key.to_string(), msg),
        );
    }

    /// Recupera dalla cache in memoria un audio WAV già sintetizzato per la coppia `(voice_id, text)`.
    fn get_cached_tts(&self, voice_id: &str, text: &str) -> Option<Vec<u8>> {
        let guard = match self.tts_cache.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard
            .get(&(voice_id.to_string(), text.to_string()))
            .cloned()
    }

    /// Memorizza in cache un audio WAV valido per testi brevi (`<= 260` caratteri) limitando la RAM
    /// a `MAX_TTS_CACHE_ITEMS` elementi con evizione del primo elemento inserito.
    fn store_cached_tts(&self, voice_id: &str, text: &str, wav: &[u8]) {
        if text.chars().count() > 260 || wav.len() < 44 {
            return;
        }
        let mut guard = match self.tts_cache.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if guard.len() >= MAX_TTS_CACHE_ITEMS {
            if let Some(first_key) = guard.keys().next().cloned() {
                guard.remove(&first_key);
            }
        }
        guard.insert((voice_id.to_string(), text.to_string()), wav.to_vec());
    }

    /// Interroga `/v1beta/models` quando tutti i modelli TTS primari falliscono per `404` o `limit: 0`.
    ///
    /// Cerca modelli `generateContent` il cui ID contiene `tts` (escludendo varianti `pro` a quota
    /// più restrittiva) non ancora marcati non disponibili, scegliendo l'ultimo in ordine alfabetico.
    async fn discover_gemini_tts_fallback_model(&self, api_key: &str) -> Option<String> {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models?key={}&pageSize=200",
            urlencoding::encode(api_key)
        );
        let resp = self
            .tts_client
            .get(&url)
            .header("Accept-Encoding", "identity")
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let payload: Value = resp.json().await.ok()?;
        let models = payload.get("models")?.as_array()?;
        let mut candidates: Vec<String> = Vec::new();
        for item in models {
            let Some(raw_name) = item.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let id = raw_name.strip_prefix("models/").unwrap_or(raw_name);
            let low = id.to_ascii_lowercase();
            if !low.contains("tts") || low.contains("pro") {
                continue;
            }
            let supports_gen = item
                .get("supportedGenerationMethods")
                .and_then(|m| m.as_array())
                .map(|arr| arr.iter().any(|x| x.as_str() == Some("generateContent")))
                .unwrap_or(false);
            if supports_gen && !self.tts_model_unavailable(id) {
                candidates.push(id.to_string());
            }
        }
        candidates.sort();
        candidates.into_iter().next_back()
    }

    /// Sintetizza audio WAV RIFF mediante Google Gemini TTS con fallback, cooldown e cache.
    ///
    /// # Flusso resiliente
    /// 1. Valida API key Gemini, normalizza `voice_id` e controlla subito `tts_cache`.
    /// 2. Prova i modelli in `GEMINI_TTS_MODELS` saltando quelli non disponibili o in cooldown `429`.
    /// 3. Usa `tts_client` (HTTP/1.1, `Accept-Encoding: identity`) con un solo fallback rapido su
    ///    `self.client` (HTTP/2) in caso di errore socket.
    /// 4. Su `404` o `429 limit: 0`, marca il modello non disponibile e tenta al massimo una volta
    ///    `discover_gemini_tts_fallback_model`. Su `429` temporaneo imposta il cooldown rispettando
    ///    `retryDelay` (o `45 s` default). Su `401/403` o altri errori permanenti interrompe subito.
    /// 5. Decodifica il payload base64, legge il sample rate dal MIME type e incapsula in container WAV.
    pub async fn genera_audio(
        &self,
        store: &MemoriaStore,
        testo: &str,
        voce: Option<&str>,
    ) -> AtlasResult<Vec<u8>> {
        let imp = store.impostazioni();
        let api_key = imp.gemini_api_key.trim();
        if !chiave_valida(api_key) {
            return Err(AtlasError::Messaggio(
                "Chiave Google Gemini non configurata: impostala da menu ☰ → Sistema → Chiavi.".to_string(),
            ));
        }

        let clean_text = testo.trim();
        if clean_text.is_empty() {
            return Err(AtlasError::Messaggio("Testo vuoto per la sintesi vocale.".to_string()));
        }

        let voice_id = normalize_voice_id(voce.unwrap_or(&imp.voce));
        if let Some(cached) = self.get_cached_tts(&voice_id, clean_text) {
            return Ok(cached);
        }

        let body = json!({
            "contents": [{
                "role": "user",
                "parts": [{
                    "text": clean_text
                }]
            }],
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": {
                    "voiceConfig": {
                        "prebuiltVoiceConfig": {
                            "voiceName": voice_id
                        }
                    }
                }
            }
        });

        let mut candidate_models: Vec<String> = GEMINI_TTS_MODELS
            .iter()
            .filter(|m| !self.tts_model_unavailable(m))
            .map(|m| (*m).to_string())
            .collect();
        if candidate_models.is_empty() {
            candidate_models.push(GEMINI_TTS_MODELS[0].to_string());
        }

        let mut tried_discovery = false;
        let mut idx = 0usize;
        let mut last_err = String::from("Nessun modello Gemini TTS disponibile.");

        while idx < candidate_models.len() {
            let model_name = candidate_models[idx].clone();
            idx += 1;

            if let Some(cached_err) = self.get_tts_cooldown_msg(&model_name, api_key) {
                last_err = cached_err;
                continue;
            }

            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                model_name,
                urlencoding::encode(api_key)
            );

            let send_fut = self
                .tts_client
                .post(&url)
                .header("User-Agent", "aistudio-build")
                .header("Accept-Encoding", "identity")
                .json(&body)
                .timeout(Duration::from_secs(16))
                .send();

            let resp = match send_fut.await {
                Ok(r) => r,
                Err(e) => {
                    // Un solo fallback rapido sul client predefinito (HTTP/2) in caso di errore socket HTTP/1.1
                    match self
                        .client
                        .post(&url)
                        .header("User-Agent", "aistudio-build")
                        .header("Accept-Encoding", "identity")
                        .json(&body)
                        .timeout(Duration::from_secs(16))
                        .send()
                        .await
                    {
                        Ok(r2) => r2,
                        Err(_) => {
                            return Err(AtlasError::Messaggio(format!(
                                "Timeout o errore rete Gemini TTS ({model_name}): {e}"
                            )));
                        }
                    }
                }
            };

            // Riceve l'intero payload audio con timeout esplicito e `Accept-Encoding: identity`
            // per evitare risposte troncate dietro VPN o proxy locali.
            let status = resp.status().as_u16();
            let raw_bytes_resp = match tokio::time::timeout(Duration::from_secs(16), resp.bytes()).await {
                Ok(Ok(b)) => b,
                Ok(Err(e)) => {
                    return Err(AtlasError::Messaggio(format!(
                        "Risposta audio interrotta da rete/VPN su {model_name}: {e}"
                    )));
                }
                Err(_) => {
                    return Err(AtlasError::Messaggio(format!(
                        "Timeout durante la ricezione audio da {model_name}."
                    )));
                }
            };

            if !(200..300).contains(&status) {
                let err_text = String::from_utf8_lossy(&raw_bytes_resp);
                last_err = format_gemini_tts_http_error(&model_name, status, &err_text);
                let is_quota_zero = status == 429 && err_text.contains("limit: 0");
                if status == 404 || is_quota_zero {
                    self.mark_tts_model_unavailable(&model_name);
                    // Un solo giro di discovery automatica quando la lista statica si è esaurita
                    if !tried_discovery && idx >= candidate_models.len() {
                        tried_discovery = true;
                        if let Some(found) = self.discover_gemini_tts_fallback_model(api_key).await {
                            if !candidate_models.contains(&found) {
                                candidate_models.push(found);
                            }
                        }
                    }
                    continue;
                }
                if status == 429 {
                    let wait_secs = extract_retry_delay_secs(&err_text).unwrap_or(45);
                    self.mark_tts_cooldown(&model_name, api_key, wait_secs, last_err.clone());
                    continue;
                }
                // Su 401/403 o errori permanenti di autenticazione si ferma subito
                return Err(AtlasError::Messaggio(last_err));
            }

            let data: Value = serde_json::from_slice(&raw_bytes_resp).map_err(|e| {
                AtlasError::Messaggio(format!(
                    "Risposta JSON TTS non valida ({} byte): {e}",
                    raw_bytes_resp.len()
                ))
            })?;
            let Some((b64, mime)) = extract_gemini_tts_audio(&data) else {
                last_err = format!("Nessun dato audio restituito dal modello TTS ({model_name}).");
                continue;
            };

            let raw_bytes = base64::engine::general_purpose::STANDARD
                .decode(b64)
                .map_err(|e| AtlasError::Messaggio(format!("Errore decodifica audio base64: {e}")))?;

            let sample_rate = parse_pcm_sample_rate(mime);
            let wav = wrap_pcm_to_wav_with_rate(raw_bytes, sample_rate);
            self.store_cached_tts(&voice_id, clean_text, &wav);
            return Ok(wav);
        }

        Err(AtlasError::Messaggio(last_err))
    }
}

/// Costruisce la coda di failover cloud gratuito su errori `429`/quota/timeout:
/// instrada verso gli altri provider gratuiti configurati (OpenRouter `:free`, Groq, Gemini)
/// senza mai interrompere la conversazione dell'utente.
pub(crate) fn build_cloud_failover_candidates(
    active_provider: &str,
    has_openrouter: bool,
    has_groq: bool,
    has_gemini: bool,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if has_openrouter {
        out.push(("openrouter".to_string(), "openrouter/free".to_string()));
        if active_provider == "openrouter" {
            out.push((
                "openrouter".to_string(),
                "meta-llama/llama-3.3-70b-instruct:free".to_string(),
            ));
        }
    }
    if active_provider != "groq" && has_groq {
        out.push(("groq".to_string(), "llama-3.3-70b-versatile".to_string()));
    }
    if active_provider != "gemini" && has_gemini {
        out.push(("gemini".to_string(), "gemini-3.1-flash-lite".to_string()));
    }
    out
}

// ============================================================================
// 5. Unit Test Streaming Safe Slice, WAV & Parsing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::FattoMemoria;

    /// Verifica che `safe_visible_len` nasconda i tag incompleti e tagli solo su confini UTF-8 validi.
    #[test]
    fn test_safe_visible_len_tag_e_utf8() {
        assert_eq!(safe_visible_len("[RICERCA:meteo roma]", true), 0);
        assert_eq!(safe_visible_len("  [RIC", true), 0);

        let s = "Città: 22°C — è sereno [AZIONE:MEM";
        let cut = safe_visible_len(s, true);
        assert!(s.is_char_boundary(cut));
        assert_eq!(&s[..cut], "Città: 22°C — è sereno ");

        let full = "Risposta completa.";
        assert_eq!(safe_visible_len(full, true), full.len());
    }

    /// Verifica che `wrap_pcm_to_wav_if_needed` non alteri WAV già validi e costruisca l'header RIFF da 44 byte per PCM grezzo.
    #[test]
    fn test_wrap_pcm_to_wav_if_needed() {
        let already_wav = b"RIFF\x24\x00\x00\x00WAVEfmt ".to_vec();
        assert_eq!(wrap_pcm_to_wav_if_needed(already_wav.clone()), already_wav);

        let pcm = vec![0xAAu8; 16];
        let wav = wrap_pcm_to_wav_if_needed(pcm);
        assert_eq!(wav.len(), 60);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]), 16);
    }

    /// Verifica la decodifica delle entità HTML e l'estrazione dell'URL pulito dai redirect DuckDuckGo `uddg=`.
    #[test]
    fn test_html_entities_e_ddg_url() {
        let decoded = decode_html_entities("<b>ATLAS &amp; Co</b> &#39;Test&#39; &quot;OK&quot;");
        assert_eq!(decoded, "ATLAS & Co 'Test' \"OK\"");

        let ddg = "//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Ftest&rut=1";
        assert_eq!(clean_ddg_url(ddg), "https://example.com/test");
    }

    /// Verifica che il prompt di sistema includa nome utente, memoria, meteo, hardware e blocco abitudini proattive.
    #[test]
    fn test_system_instruction_con_memoria_e_meteo() {
        let mut mem = MemoriaAtlas::default();
        mem.impostazioni.nome_utente = "Giulia".to_string();
        mem.fatti.push(FattoMemoria {
            id: 1,
            data: "03/12/2026 10:00".to_string(),
            testo: "Preferisce risposte concise".to_string(),
        });
        let weather = WeatherData {
            citta: "Palermo".to_string(),
            temp_c: ValoreMetrico::Intero(21),
            feels_like_c: ValoreMetrico::Intero(21),
            humidity: ValoreMetrico::Intero(60),
            wind_kmph: ValoreMetrico::Intero(12),
            desc: "Sereno".to_string(),
            weather_code: Some("113".to_string()),
            gps: true,
            manual: None,
            sunrise: None,
            sunset: None,
            forecast: Vec::new(),
            air_quality: None,
            ok: true,
            cached: false,
            cached_at: None,
        };
        let device = DeviceProfile {
            device_kind: "desktop".to_string(),
            device_label: "PC Desktop".to_string(),
            os_name: "Windows".to_string(),
            os_version: "Windows 11".to_string(),
            arch: "x86_64".to_string(),
            cpu_brand: "AMD Ryzen 7".to_string(),
            cpu_cores: 8,
            ram_total_gb: 32.0,
            disk_total_gb: 512.0,
            disk_free_gb: 200.0,
            ..Default::default()
        };
        let stats = SystemStats {
            cpu: 15.0,
            ram_percent: 40.0,
            ram_used_gb: 12.8,
            ram_total_gb: 32.0,
            disk_percent: 60.0,
            disk_used_gb: 312.0,
            disk_total_gb: 512.0,
            battery_percent: None,
            battery_plugged: None,
            uptime_seconds: 120,
        };

        let cloud_status = CloudSyncStatus {
            provider: "google_drive".to_string(),
            ..Default::default()
        };

        let prompt = build_system_instruction(
            &mem,
            Some(&weather),
            &device,
            &stats,
            &cloud_status,
            "- Temi ricorrenti dell'utente: Programmazione & Tech.",
            &[],
            "",
            "",
            "",
        );
        assert!(prompt.contains("Giulia"));
        assert!(prompt.contains("Preferisce risposte concise"));
        assert!(prompt.contains("Palermo"));
        assert!(prompt.contains("21°C"));
        assert!(prompt.contains("AMD Ryzen 7"));
        assert!(prompt.contains("PC Desktop"));
        assert!(prompt.contains("ABITUDINI E CONTESTO PROATTIVO UTENTE"));
    }

    /// Verifica che il prompt di sistema adatti lo stile mobile e riporti app installate e account cloud connesso.
    #[test]
    fn test_system_instruction_con_dispositivo_e_app() {
        let mem = MemoriaAtlas::default();
        let mut device = DeviceProfile {
            device_kind: "smartphone".to_string(),
            device_label: "Pixel 9".to_string(),
            os_name: "Android".to_string(),
            os_version: "15".to_string(),
            arch: "aarch64".to_string(),
            cpu_brand: "Tensor G4".to_string(),
            cpu_cores: 8,
            ram_total_gb: 12.0,
            installed_apps_count: 2,
            ..Default::default()
        };
        device.installed_apps.push(crate::types::InstalledApp {
            id: "com.whatsapp".to_string(),
            name: "WhatsApp".to_string(),
            target: "com.whatsapp".to_string(),
            category: "installed".to_string(),
        });
        let stats = SystemStats {
            cpu: 10.0,
            ram_percent: 50.0,
            ram_used_gb: 6.0,
            ram_total_gb: 12.0,
            disk_percent: 40.0,
            disk_used_gb: 50.0,
            disk_total_gb: 128.0,
            battery_percent: Some(80.0),
            battery_plugged: Some(false),
            uptime_seconds: 60,
        };
        let cloud_status = CloudSyncStatus {
            provider: "google_drive".to_string(),
            configured: true,
            client_id_preview: "123".to_string(),
            connected: true,
            google_email: "utente@gmail.com".to_string(),
            ..Default::default()
        };

        let prompt = build_system_instruction(&mem, None, &device, &stats, &cloud_status, "", &[], "", "", "");
        assert!(prompt.contains("Pixel 9"));
        assert!(prompt.contains("WhatsApp"));
        assert!(prompt.contains("dispositivo mobile"));
        assert!(prompt.contains("utente@gmail.com"));
    }

    /// Verifica la classificazione tra azioni agentiche di sola lettura e azioni mutanti/sensibili.
    #[test]
    fn test_agentic_read_action_classification() {
        assert!(is_agentic_read_action("RAG_CERCA"));
        assert!(is_agentic_read_action("MCP_CALL"));
        assert!(is_agentic_read_action("MAIL_LISTA"));
        assert!(!is_agentic_read_action("MAIL_BOZZA"));
        assert!(!is_agentic_read_action("SISTEMA_BLOCCA"));
    }

    /// Verifica il parsing della frequenza PCM, l'estrazione audio base64 e la formattazione compatta degli errori `429`.
    #[test]
    fn test_parse_pcm_sample_rate_e_estrazione_audio_gemini() {
        assert_eq!(parse_pcm_sample_rate(Some("audio/L16;codec=pcm;rate=24000")), 24000);
        assert_eq!(parse_pcm_sample_rate(Some("audio/pcm;RATE=16000")), 16000);
        assert_eq!(parse_pcm_sample_rate(None), 24000);

        let payload = json!({
            "candidates": [{
                "content": {
                    "parts": [
                        { "text": "" },
                        { "inlineData": { "mimeType": "audio/L16;codec=pcm;rate=24000", "data": "AQI=" } }
                    ]
                }
            }]
        });
        let extracted = extract_gemini_tts_audio(&payload);
        assert_eq!(extracted, Some(("AQI=", Some("audio/L16;codec=pcm;rate=24000"))));

        let err_429 = format_gemini_tts_http_error(
            "gemini-2.5-flash-preview-tts",
            429,
            r#"{"error":{"code":429,"message":"Too many requests","details":[{"retryDelay":"62100s"}]}}"#,
        );
        assert!(err_429.contains("429"));
        assert!(err_429.contains("17h 15m"));
        assert!(!err_429.contains("62100s"));
        assert!(!err_429.contains("details"));
        assert_eq!(format_retry_delay_human(95), "1m 35s");
        assert_eq!(format_retry_delay_human(28), "28s");
    }

    /// Verifica la normalizzazione della radice Ollama, gli status HTTP di fallback e il parsing NDJSON di `/api/chat`.
    #[test]
    fn test_ollama_native_root_e_ndjson_delta() {
        assert_eq!(
            ollama_native_root("http://127.0.0.1:11434/v1"),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            ollama_native_root("http://127.0.0.1:11434/v1/"),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            ollama_native_root("http://localhost:11434/"),
            "http://localhost:11434"
        );

        assert!(is_ollama_native_fallback_status(404));
        assert!(is_ollama_native_fallback_status(405));
        assert!(!is_ollama_native_fallback_status(500));

        assert_eq!(
            extract_ollama_chat_delta(r#"{"message":{"role":"assistant","content":"Ciao"},"done":false}"#),
            Ok(Some("Ciao".to_string()))
        );
        assert_eq!(
            extract_ollama_chat_delta(r#"{"message":{"role":"assistant","content":""},"done":true}"#),
            Ok(None)
        );
        assert_eq!(
            extract_ollama_chat_delta(r#"{"error":"model not found"}"#),
            Err("model not found".to_string())
        );
    }

    /// Verifica che il prompt compatto locale sia meno della metà di quello cloud pur preservando RAG, meteo e tag.
    #[test]
    fn test_compact_local_system_instruction_piu_snello() {
        let mut mem = MemoriaAtlas::default();
        mem.impostazioni.nome_utente = "Marco".to_string();
        let weather = WeatherData {
            citta: "Palermo".to_string(),
            temp_c: ValoreMetrico::Intero(19),
            feels_like_c: ValoreMetrico::Intero(19),
            humidity: ValoreMetrico::Intero(55),
            wind_kmph: ValoreMetrico::Intero(10),
            desc: "Sereno".to_string(),
            weather_code: Some("113".to_string()),
            gps: true,
            manual: None,
            sunrise: None,
            sunset: None,
            forecast: Vec::new(),
            air_quality: None,
            ok: true,
            cached: false,
            cached_at: None,
        };
        let device = DeviceProfile::default();
        let stats = SystemStats {
            cpu: 15.0,
            ram_percent: 50.0,
            ram_used_gb: 8.0,
            ram_total_gb: 16.0,
            disk_percent: 40.0,
            disk_used_gb: 200.0,
            disk_total_gb: 512.0,
            battery_percent: None,
            battery_plugged: None,
            uptime_seconds: 120,
        };
        let cloud = CloudSyncStatus::default();

        let full = build_system_instruction(
            &mem,
            Some(&weather),
            &device,
            &stats,
            &cloud,
            "",
            &[],
            "",
            "RAG_SNIPPET_DOC",
            "",
        );
        let compact = build_compact_local_system_instruction(
            &mem,
            Some(&weather),
            &device,
            &stats,
            "",
            "",
            "RAG_SNIPPET_DOC",
            "",
            true,
        );

        assert!(compact.len() * 2 < full.len());
        assert!(compact.contains("RAG_SNIPPET_DOC"));
        assert!(compact.contains("Palermo"));
        assert!(compact.contains("[RICERCA:"));
    }

    #[test]
    fn test_build_cloud_failover_candidates() {
        let cands = build_cloud_failover_candidates("openrouter", true, true, true);
        assert!(cands.iter().any(|(p, _)| p == "groq"));
        assert!(cands.iter().any(|(p, _)| p == "gemini"));
        assert!(cands.iter().any(|(p, m)| p == "openrouter" && m == "openrouter/free"));

        let only_or = build_cloud_failover_candidates("gemini", true, false, true);
        assert_eq!(only_or, vec![("openrouter".to_string(), "openrouter/free".to_string())]);
    }
}
