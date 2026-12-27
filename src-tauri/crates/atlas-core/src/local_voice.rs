//! ATLAS Core - Voce Locale 100% Offline (Whisper STT + Piper / Kokoro TTS, Fase 24)
//!
//! ## Ruolo architetturale
//! Gestisce il rilevamento automatico (discovery), la configurazione persistente e
//! l'inferenza vocale completamente locale e gratuita (nessun costo API, nessuna
//! nuova dipendenza Cargo) per dare voce e ascolto ad ATLAS anche offline:
//! - **STT locale (`Whisper`):** supporto server HTTP compatibile OpenAI
//!   `/v1/audio/transcriptions` o `whisper.cpp` server `/inference`, con fallback
//!   silenzioso su CLI locale (`whisper-cli` / `whisper-cpp` / `whisper`);
//! - **TTS locale (`Kokoro` / `Piper`):** supporto server HTTP OpenAI-compatibile
//!   `/v1/audio/speech` (`Kokoro-FastAPI`) oppure CLI `piper` con modello `.onnx`.
//!
//! ## Flussi I/O, sicurezza e fallback
//! - Configurazione salvata come JSON sanitizzato in SQLite (`kv_meta`, chiave
//!   `atlas_local_voice_config_v1`).
//! - Multipart `RFC 7578` costruito manualmente in memoria per `Whisper` HTTP, con
//!   sanitizzazione del nome file per prevenire header injection o path traversal.
//! - Esecuzione `piper` e `whisper-cli` su Desktop con `spawn_blocking`, flag
//!   Windows `CREATE_NO_WINDOW` per evitare finestre console lampeggianti, testo
//!   TTS passato su `stdin` (nessuna interpolazione su shell) e pulizia garantita
//!   dei file temporanei nella directory temp di sistema.
//! - Su Android/iOS i backend CLI risultano disabilitati a compile-time tramite
//!   `#[cfg(...)]`: restano operativi gli endpoint HTTP locali o LAN.
//! - Catena di fallback STT: `whisper_http` → `whisper_cli` (se presente binario).
//! - Catena di fallback TTS in modalità `auto`: `kokoro` → `piper`.

use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, LocalSttResult, LocalVoiceCatalogItem, LocalVoiceConfig,
    LocalVoiceStatus,
};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use uuid::Uuid;

// ============================================================================
// 1. Costanti & Helper Normalizzazione
// ============================================================================

/// Chiave nella tabella SQLite `kv_meta` che custodisce la configurazione JSON `LocalVoiceConfig`.
const META_LOCAL_VOICE_CONFIG: &str = "atlas_local_voice_config_v1";
/// Timeout rapido (in millisecondi) per i probe HTTP di raggiungibilità di Whisper/Kokoro.
const PROBE_TIMEOUT_MS: u64 = 1_800;
/// Timeout massimo (in secondi) per la sintesi vocale HTTP su Kokoro-FastAPI.
const SYNTH_TIMEOUT_SECS: u64 = 25;
/// Timeout massimo (in secondi) per la trascrizione audio HTTP su server Whisper.
const STT_TIMEOUT_SECS: u64 = 60;
/// Limite massimo di sicurezza (25 MB) per i buffer audio inviati al motore STT locale.
const MAX_STT_AUDIO_BYTES: usize = 25 * 1024 * 1024;

/// Limite massimo di sicurezza (700 MB) per il download di un singolo modello vocale locale.
const MAX_VOICE_MODEL_DOWNLOAD_BYTES: u64 = 700 * 1024 * 1024;
/// Timeout massimo (in secondi) per il download di un modello vocale da Hugging Face.
const VOICE_DOWNLOAD_TIMEOUT_SECS: u64 = 300;

/// Specifica statica allowlisted di un modello vocale gratuito verificato (HTTP 200).
struct VoiceModelSpec {
    id: &'static str,
    engine: &'static str,
    label: &'static str,
    size_mb: u32,
    filename: &'static str,
    url: &'static str,
    /// Eventuale file compagno obbligatorio (es. `.onnx.json` per Piper TTS).
    companion_filename: Option<&'static str>,
    companion_url: Option<&'static str>,
    description: &'static str,
}

/// Catalogo ufficiale di modelli gratuiti `whisper.cpp` e `Piper` italiano (v9.1.0).
///
/// Tutti i URL puntano ai repository ufficiali su Hugging Face e sono stati verificati
/// con risposta `HTTP 200`. Nessun URL arbitrario viene accettato dal frontend.
const VOICE_MODEL_CATALOG: &[VoiceModelSpec] = &[
    VoiceModelSpec {
        id: "whisper_tiny",
        engine: "whisper",
        label: "Whisper Tiny",
        size_mb: 74,
        filename: "ggml-tiny.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin",
        companion_filename: None,
        companion_url: None,
        description: "Ultra-leggero e rapido, multilingua (IT incluso).",
    },
    VoiceModelSpec {
        id: "whisper_base",
        engine: "whisper",
        label: "Whisper Base (Consigliato)",
        size_mb: 141,
        filename: "ggml-base.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
        companion_filename: None,
        companion_url: None,
        description: "Miglior equilibrio tra velocità e precisione in italiano.",
    },
    VoiceModelSpec {
        id: "whisper_small",
        engine: "whisper",
        label: "Whisper Small",
        size_mb: 465,
        filename: "ggml-small.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
        companion_filename: None,
        companion_url: None,
        description: "Alta accuratezza in italiano (richiede più spazio/CPU).",
    },
    VoiceModelSpec {
        id: "piper_it_paola",
        engine: "piper",
        label: "Piper Paola (IT Donna)",
        size_mb: 60,
        filename: "it_IT-paola-medium.onnx",
        url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/it/it_IT/paola/medium/it_IT-paola-medium.onnx",
        companion_filename: Some("it_IT-paola-medium.onnx.json"),
        companion_url: Some("https://huggingface.co/rhasspy/piper-voices/resolve/main/it/it_IT/paola/medium/it_IT-paola-medium.onnx.json"),
        description: "Voce femminile italiana naturale (medium + config JSON).",
    },
    VoiceModelSpec {
        id: "piper_it_riccardo",
        engine: "piper",
        label: "Piper Riccardo (IT Uomo)",
        size_mb: 27,
        filename: "it_IT-riccardo-x_low.onnx",
        url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/it/it_IT/riccardo/x_low/it_IT-riccardo-x_low.onnx",
        companion_filename: Some("it_IT-riccardo-x_low.onnx.json"),
        companion_url: Some("https://huggingface.co/rhasspy/piper-voices/resolve/main/it/it_IT/riccardo/x_low/it_IT-riccardo-x_low.onnx.json"),
        description: "Voce maschile italiana ultra-leggera (+ config JSON).",
    },
];

/// Restituisce il percorso reale risolto della cartella `voice_models/`.
pub fn voice_models_dir(store: &MemoriaStore) -> PathBuf {
    data_dir_from_store(store).join("voice_models")
}

/// Restituisce il percorso reale risolto della cartella `voice_bin/`.
pub fn voice_bin_dir(store: &MemoriaStore) -> PathBuf {
    data_dir_from_store(store).join("voice_bin")
}

/// Crea (se mancanti) le cartelle `voice_models/` e `voice_bin/` e restituisce `voice_models/`.
pub fn ensure_voice_dirs(store: &MemoriaStore) -> AtlasResult<PathBuf> {
    let models = voice_models_dir(store);
    let bins = voice_bin_dir(store);
    fs::create_dir_all(&models)
        .map_err(|e| AtlasError::Messaggio(format!("Impossibile creare {}: {e}", models.display())))?;
    let _ = fs::create_dir_all(&bins);
    Ok(models)
}

/// Costruisce il catalogo modelli marcando `downloaded` in base ai file presenti in `voice_models/`.
pub fn build_voice_model_catalog(store: &MemoriaStore) -> Vec<LocalVoiceCatalogItem> {
    let dir = voice_models_dir(store);
    VOICE_MODEL_CATALOG
        .iter()
        .map(|spec| {
            let main_ok = dir.join(spec.filename).is_file();
            let comp_ok = spec
                .companion_filename
                .map(|name| dir.join(name).is_file())
                .unwrap_or(true);
            LocalVoiceCatalogItem {
                id: spec.id.to_string(),
                engine: spec.engine.to_string(),
                label: spec.label.to_string(),
                size_mb: spec.size_mb,
                filename: spec.filename.to_string(),
                description: spec.description.to_string(),
                downloaded: main_ok && comp_ok,
            }
        })
        .collect()
}

/// Cerca una voce allowlisted del catalogo per identificativo esatto.
fn find_voice_model_spec(model_id: &str) -> Option<&'static VoiceModelSpec> {
    let clean = model_id.trim();
    VOICE_MODEL_CATALOG.iter().find(|s| s.id == clean)
}

/// Flag Win32 (`CREATE_NO_WINDOW`) usato su Windows per lanciare `piper`/`whisper-cli` senza console visibile.
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Normalizza un URL HTTP locale rimuovendo spazi, slash finali e suffisso `/v1`.
///
/// Consente di configurare indifferentemente `http://127.0.0.1:8880` oppure
/// `http://127.0.0.1:8880/v1/` e di concatenare in modo deterministico percorsi
/// come `/health`, `/v1/audio/speech` o `/inference`.
pub fn normalize_voice_http_root(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/v1")
        .unwrap_or(trimmed)
        .trim_end_matches('/')
        .to_string()
}

/// Normalizza la scelta del motore TTS locale in uno dei quattro valori canonici.
///
/// Valori restituiti: `"kokoro"`, `"piper"`, `"off"` oppure `"auto"` per qualsiasi
/// stringa non riconosciuta o vuota.
pub fn normalize_local_tts_engine(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "kokoro" => "kokoro".to_string(),
        "piper" => "piper".to_string(),
        "off" | "disabled" | "none" => "off".to_string(),
        _ => "auto".to_string(),
    }
}

/// Mappa l'identificativo voce ATLAS (`Kore`, `Zephyr`, `Charon`, ...) alla voce italiana `Kokoro`.
///
/// Le voci maschili (`Charon`, `Fenrir`, `Puck`) vengono associate a `im_nicola`;
/// le restanti (incluso il default) usano `if_sara`.
pub fn map_voice_id_to_kokoro(voice_id: &str) -> &'static str {
    match voice_id.trim().to_ascii_lowercase().as_str() {
        "zephyr" => "if_sara",
        "charon" => "im_nicola",
        "fenrir" => "im_nicola",
        "puck" => "im_nicola",
        _ => "if_sara",
    }
}

/// Sanitizza la voce Kokoro consentendo solo identificativi alfanumerici con `_`/`-`.
pub fn normalize_kokoro_voice(raw: &str) -> String {
    let clean = raw.trim().to_ascii_lowercase();
    if clean.is_empty()
        || clean == "auto"
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        "auto".to_string()
    } else {
        clean
    }
}

/// Normalizza la velocità Kokoro nell'intervallo sicuro `[0.5, 2.0]` (default `1.0`).
pub fn normalize_kokoro_speed(raw: f32) -> f32 {
    if !raw.is_finite() {
        1.0
    } else {
        raw.clamp(0.5, 2.0)
    }
}

/// Risolve la voce effettiva inviata a Kokoro-FastAPI (esplicita oppure mappata da `voice_id`).
pub fn resolve_kokoro_voice<'a>(cfg_voice: &'a str, fallback_voice_id: &str) -> &'a str {
    let clean = cfg_voice.trim();
    if clean.is_empty() || clean.eq_ignore_ascii_case("auto") {
        map_voice_id_to_kokoro(fallback_voice_id)
    } else {
        clean
    }
}

/// Sanitizza la configurazione ricevuta dalla UI prima del salvataggio o dell'uso.
///
/// Applica trim agli endpoint/percorsi, normalizza il selettore motore TTS e
/// imposta valori di default sicuri per modello Whisper (`"base"`), voce/velocità
/// Kokoro e porta locale standard di `Kokoro-FastAPI` (`http://127.0.0.1:8880`).
fn sanitize_config(mut cfg: LocalVoiceConfig) -> LocalVoiceConfig {
    cfg.whisper_endpoint = cfg.whisper_endpoint.trim().to_string();
    cfg.whisper_model = if cfg.whisper_model.trim().is_empty() {
        "base".to_string()
    } else {
        cfg.whisper_model.trim().to_string()
    };
    cfg.local_tts_engine = normalize_local_tts_engine(&cfg.local_tts_engine);
    cfg.piper_model_path = cfg.piper_model_path.trim().to_string();
    cfg.kokoro_endpoint = if cfg.kokoro_endpoint.trim().is_empty() {
        "http://127.0.0.1:8880".to_string()
    } else {
        normalize_voice_http_root(&cfg.kokoro_endpoint)
    };
    cfg.kokoro_voice = normalize_kokoro_voice(&cfg.kokoro_voice);
    cfg.kokoro_speed = normalize_kokoro_speed(cfg.kokoro_speed);
    cfg
}

/// Verifica se un buffer contiene un file audio WAV RIFF/WAVE plausibile.
///
/// Controlla che la lunghezza superi l'header canonico PCM da 44 byte e che i
/// magic bytes ai byte `0..4` (`"RIFF"`) e `8..12` (`"WAVE"`) coincidano.
pub fn is_valid_wav_bytes(bytes: &[u8]) -> bool {
    bytes.len() > 44 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE"
}

/// Costruisce un payload `multipart/form-data` conforme a RFC 7578 senza dipendenze aggiuntive.
///
/// Parametri:
/// - `boundary`: separatore univoco (senza `--` iniziale);
/// - `filename`: nome logico del file audio (sanitizzato in whitelist ASCII);
/// - `content_type`: MIME type della parte file (es. `audio/wav`, `audio/webm`);
/// - `audio_bytes`: byte grezzi della registrazione audio;
/// - `model` / `language`: parametri opzionali omessi se vuoti.
///
/// Invia sempre `response_format=json` per compatibilità uniforme tra API OpenAI
/// e `whisper.cpp` server.
pub fn build_whisper_multipart(
    boundary: &str,
    filename: &str,
    content_type: &str,
    audio_bytes: &[u8],
    model: &str,
    language: &str,
) -> Vec<u8> {
    // Mantiene solo caratteri alfanumerici, punto, underscore e trattino per evitare
    // injection di virgolette, CRLF o separatori di percorso nell'header Content-Disposition.
    let safe_name: String = filename
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_' || *c == '-')
        .collect();
    let final_name = if safe_name.is_empty() {
        "audio.wav".to_string()
    } else {
        safe_name
    };

    // Prealloca buffer sufficiente per audio + header testuali minimizzando riallocazioni.
    let mut body = Vec::with_capacity(audio_bytes.len() + 512);
    // Closure helper che accoda un campo form testuale nel formato RFC 7578 (`\r\n` obbligatorio).
    let push_field = |buf: &mut Vec<u8>, name: &str, val: &str| {
        buf.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        buf.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{val}\r\n").as_bytes(),
        );
    };

    if !model.trim().is_empty() {
        push_field(&mut body, "model", model.trim());
    }
    if !language.trim().is_empty() {
        push_field(&mut body, "language", language.trim());
    }
    push_field(&mut body, "response_format", "json");

    // Accoda la parte binaria `file` e chiude il payload multipart con il boundary terminale `--`.
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{final_name}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(audio_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// Normalizza l'output testuale restituito da `whisper-cli` o da API JSON.
///
/// Se la risposta è JSON valida con campo `"text"`, lo estrae direttamente; altrimenti
/// filtra le righe di diagnostica generate da `whisper.cpp` (prefisso `whisper_`) e
/// ricompone il trascritto su una singola riga pulita.
fn parse_whisper_text_response(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        if let Some(t) = val.get("text").and_then(|v| v.as_str()) {
            return t.trim().to_string();
        }
    }
    trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("whisper_"))
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

/// Costruisce la lista di argomenti CLI sicuri per `whisper-cli` / `whisper-cpp`.
///
/// Passa i percorsi come elementi distinti di `Vec<String>` (mai concatenati in una
/// shell), forza la lingua `"it"` se omessa e disabilita i timestamp (`--no-timestamps`,
/// `-nt`) per ottenere testo direttamente pronto per la chat o i comandi vocali.
pub fn build_whisper_cli_args(model_path: &str, audio_path: &str, language: &str) -> Vec<String> {
    let lang = if language.trim().is_empty() {
        "it"
    } else {
        language.trim()
    };
    vec![
        "-m".to_string(),
        model_path.to_string(),
        "-f".to_string(),
        audio_path.to_string(),
        "-l".to_string(),
        lang.to_string(),
        "--no-timestamps".to_string(),
        "-nt".to_string(),
    ]
}

// ============================================================================
// 2. Discovery Binari & Modelli Locali
// ============================================================================

/// Ricava la directory dati principale dell'app dal percorso del database `atlas.db`.
fn data_dir_from_store(store: &MemoriaStore) -> PathBuf {
    store
        .file_path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

/// Cerca il primo eseguibile esistente tra `bin_names` all'interno delle directory in `PATH`.
fn find_binary_in_path(bin_names: &[&str]) -> Option<PathBuf> {
    let path_env = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_env) {
        for name in bin_names {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// Cerca ricorsivamente (fino a `max_depth`) il primo eseguibile in `bin_names`.
///
/// Consente di trovare binari estratti da archivi ufficiali (`whisper/Release/whisper-cli.exe`,
/// `piper/piper/piper.exe`) mantenendo intatte DLL e cartelle dati (`espeak-ng-data/`) accanto all'`.exe`.
fn find_binary_recursive(dir: &Path, bin_names: &[&str], max_depth: usize) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    for name in bin_names {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    if max_depth == 0 {
        return None;
    }
    if let Ok(entries) = fs::read_dir(dir) {
        let mut subdirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        subdirs.sort();
        for sub in subdirs {
            if let Some(found) = find_binary_recursive(&sub, bin_names, max_depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Rileva l'eventuale eseguibile locale `whisper-cli` / `whisper-cpp`.
///
/// Ordine di risoluzione su Desktop:
/// 1. Override esplicito tramite variabile d'ambiente `ATLAS_WHISPER_BIN`;
/// 2. Cartella dedicata `<data_dir>/voice_bin/` (anche sottocartelle archivi ufficiali);
/// 3. Directory di sistema elencate in `PATH`.
///
/// Su Android/iOS restituisce sempre `None`.
pub fn detect_whisper_binary(store: &MemoriaStore) -> Option<PathBuf> {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return None;
    }
    if let Ok(custom) = std::env::var("ATLAS_WHISPER_BIN") {
        let p = PathBuf::from(custom.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    let names: &[&str] = if cfg!(target_os = "windows") {
        &["whisper-cli.exe", "whisper-cpp.exe", "whisper.exe"]
    } else {
        &["whisper-cli", "whisper-cpp", "whisper"]
    };
    let bin_dir = data_dir_from_store(store).join("voice_bin");
    find_binary_recursive(&bin_dir, names, 3).or_else(|| find_binary_in_path(names))
}

/// Rileva l'eventuale eseguibile locale `piper` (con la stessa priorità di Whisper:
/// `ATLAS_PIPER_BIN` → `<data_dir>/voice_bin/` → `PATH`). Restituisce `None` su mobile.
pub fn detect_piper_binary(store: &MemoriaStore) -> Option<PathBuf> {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return None;
    }
    if let Ok(custom) = std::env::var("ATLAS_PIPER_BIN") {
        let p = PathBuf::from(custom.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    let names: &[&str] = if cfg!(target_os = "windows") {
        &["piper.exe"]
    } else {
        &["piper"]
    };
    let bin_dir = data_dir_from_store(store).join("voice_bin");
    find_binary_recursive(&bin_dir, names, 3).or_else(|| find_binary_in_path(names))
}

/// Scansiona `<data_dir>/voice_models/` separando modelli Whisper (`.bin`) e Piper (`.onnx`).
///
/// Restituisce la tupla `(whisper_models, piper_models)` ordinata alfabeticamente per
/// garantire una selezione deterministica in interfaccia e nel fallback automatico.
pub fn list_local_voice_models(store: &MemoriaStore) -> (Vec<String>, Vec<String>) {
    let dir = data_dir_from_store(store).join("voice_models");
    let mut whisper_models = Vec::new();
    let mut piper_models = Vec::new();

    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let path_str = path.to_string_lossy().to_string();
            match ext.as_str() {
                "bin" => whisper_models.push(path_str),
                "onnx" => piper_models.push(path_str),
                _ => {}
            }
        }
    }

    whisper_models.sort();
    piper_models.sort();
    (whisper_models, piper_models)
}

/// Risolve il percorso modello Piper da usare (percorso esplicito → primo `.onnx` in `voice_models/`).
fn resolve_piper_model_path(store: &MemoriaStore, cfg: &LocalVoiceConfig) -> Option<PathBuf> {
    if !cfg.piper_model_path.trim().is_empty() {
        let p = PathBuf::from(cfg.piper_model_path.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    let (_, piper_models) = list_local_voice_models(store);
    piper_models.into_iter().next().map(PathBuf::from)
}

/// Risolve il percorso modello Whisper GGML `.bin` da usare con `whisper-cli`.
///
/// Prova in sequenza: percorso diretto se `cfg.whisper_model` punta a un file esistente,
/// corrispondenza case-insensitive sul nome (es. `"small"` → `ggml-small.bin`), e infine
/// il primo file `.bin` presente in `<data_dir>/voice_models/`.
fn resolve_whisper_model_path(store: &MemoriaStore, cfg: &LocalVoiceConfig) -> Option<PathBuf> {
    let configured = cfg.whisper_model.trim();
    if !configured.is_empty() {
        let as_path = PathBuf::from(configured);
        if as_path.is_file() {
            return Some(as_path);
        }
    }
    let (whisper_models, _) = list_local_voice_models(store);
    if !configured.is_empty() {
        let needle = configured.to_ascii_lowercase();
        if let Some(matched) = whisper_models
            .iter()
            .find(|p| p.to_ascii_lowercase().contains(&needle))
        {
            return Some(PathBuf::from(matched));
        }
    }
    whisper_models.into_iter().next().map(PathBuf::from)
}

// ============================================================================
// 3. Servizio LocalVoiceService (Config, Probe, TTS & STT Offline)
// ============================================================================

/// Servizio condiviso per configurazione, diagnostica e inferenza vocale locale offline.
///
/// Riutilizza il client HTTP asincrono di ATLAS per le chiamate verso `Kokoro-FastAPI` e
/// server `Whisper`, delegando i backend CLI (`piper`, `whisper-cli`) a `spawn_blocking`.
pub struct LocalVoiceService {
    client: reqwest::Client,
}

impl LocalVoiceService {
    /// Crea una nuova istanza condivisa del servizio voce locale offline.
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }

    /// Carica la configurazione voce locale salvata in SQLite (`kv_meta`).
    ///
    /// In caso di assenza o JSON corrotto restituisce i valori di default sanitizzati.
    pub fn get_config(&self, store: &MemoriaStore) -> LocalVoiceConfig {
        store
            .get_meta_value(META_LOCAL_VOICE_CONFIG)
            .and_then(|raw| serde_json::from_str::<LocalVoiceConfig>(&raw).ok())
            .map(sanitize_config)
            .unwrap_or_default()
    }

    /// Valida, sanitizza e salva la configurazione voce locale in SQLite (`kv_meta`).
    pub fn save_config(
        &self,
        store: &MemoriaStore,
        cfg: LocalVoiceConfig,
    ) -> AtlasResult<LocalVoiceConfig> {
        let clean = sanitize_config(cfg);
        let serialized = serde_json::to_string(&clean)
            .map_err(|e| AtlasError::Messaggio(format!("Serializzazione config voce: {e}")))?;
        store.set_meta_value(META_LOCAL_VOICE_CONFIG, &serialized)?;
        Ok(clean)
    }

    /// Verifica rapidamente se un server HTTP locale (Whisper o Kokoro) è in ascolto.
    ///
    /// Accetta solo schemi `http://` o `https://` e interroga `/health`, `/v1/models` e `/`
    /// con timeout breve (`PROBE_TIMEOUT_MS`); uno status `405 Method Not Allowed` è comunque
    /// considerato segnale positivo di servizio attivo che accetta solo `POST`.
    async fn probe_http_endpoint(&self, url: &str) -> bool {
        let clean = normalize_voice_http_root(url);
        if clean.is_empty() || (!clean.starts_with("http://") && !clean.starts_with("https://")) {
            return false;
        }
        let timeout = Duration::from_millis(PROBE_TIMEOUT_MS);
        for suffix in ["/health", "/v1/models", "/"] {
            let target = format!("{clean}{suffix}");
            if let Ok(resp) = self.client.get(&target).timeout(timeout).send().await {
                if resp.status().is_success() || resp.status().as_u16() == 405 {
                    return true;
                }
            }
        }
        false
    }

    /// Verifica la disponibilità reale di `Whisper` STT, `Piper` CLI e `Kokoro` HTTP.
    ///
    /// Compone uno snapshot diagnostico (`LocalVoiceStatus`) completo di percorsi binari,
    /// modelli rilevati, motore TTS attivo in base a `local_tts_engine` e suggerimenti in italiano.
    pub async fn probe_status(&self, store: &MemoriaStore) -> LocalVoiceStatus {
        let config = self.get_config(store);
        let whisper_bin = detect_whisper_binary(store);
        let piper_bin = detect_piper_binary(store);
        let (whisper_models, piper_models) = list_local_voice_models(store);

        let whisper_server_online = if !config.whisper_endpoint.is_empty() {
            self.probe_http_endpoint(&config.whisper_endpoint).await
        } else {
            false
        };
        let kokoro_online = if !config.kokoro_endpoint.is_empty() {
            self.probe_http_endpoint(&config.kokoro_endpoint).await
        } else {
            false
        };

        let whisper_cli_ready =
            whisper_bin.is_some() && resolve_whisper_model_path(store, &config).is_some();
        let piper_ready = piper_bin.is_some() && resolve_piper_model_path(store, &config).is_some();

        let stt_ready = whisper_server_online || whisper_cli_ready;
        let active_tts_engine = match config.local_tts_engine.as_str() {
            "off" => "none".to_string(),
            "kokoro" if kokoro_online => "kokoro".to_string(),
            "piper" if piper_ready => "piper".to_string(),
            "auto" => {
                if kokoro_online {
                    "kokoro".to_string()
                } else if piper_ready {
                    "piper".to_string()
                } else {
                    "none".to_string()
                }
            }
            _ => "none".to_string(),
        };
        let tts_ready = config.local_tts_enabled && active_tts_engine != "none";

        let models_dir_path = voice_models_dir(store);
        let bin_dir_path = voice_bin_dir(store);
        let models_dir_str = models_dir_path.to_string_lossy().to_string();
        let bin_dir_str = bin_dir_path.to_string_lossy().to_string();
        let model_catalog = build_voice_model_catalog(store);

        let mut notes = Vec::new();
        if !stt_ready {
            if whisper_bin.is_none() && !whisper_models.is_empty() {
                notes.push(format!(
                    "Modelli Whisper presenti ({}), ma manca l'eseguibile `whisper-cli`. Premi \"Installa whisper-cli\" oppure copialo in `{bin_dir_str}`.",
                    whisper_models.len()
                ));
            } else {
                notes.push(format!(
                    "Whisper locale non pronto: scarica un modello `.bin` qui sotto e premi \"Installa whisper-cli\" (oppure copialo in `{bin_dir_str}` / PATH, o indica un server Whisper HTTP)."
                ));
            }
        }
        if !tts_ready && config.local_tts_engine != "off" {
            if piper_bin.is_none() && !piper_models.is_empty() {
                notes.push(format!(
                    "Modelli Piper presenti ({}), ma manca l'eseguibile `piper`. Premi \"Installa piper\" oppure copialo in `{bin_dir_str}`.",
                    piper_models.len()
                ));
            } else {
                notes.push(
                    "TTS locale non pronto: avvia Kokoro-FastAPI su `:8880` oppure scarica una voce italiana `.onnx` qui sotto e premi \"Installa piper\"."
                        .to_string(),
                );
            }
        }

        LocalVoiceStatus {
            config,
            whisper_binary: whisper_bin.map(|p| p.to_string_lossy().to_string()),
            whisper_server_online,
            whisper_models,
            piper_binary: piper_bin.map(|p| p.to_string_lossy().to_string()),
            piper_models,
            kokoro_online,
            active_tts_engine,
            stt_ready,
            tts_ready,
            voice_models_dir: models_dir_str,
            voice_bin_dir: bin_dir_str,
            model_catalog,
            notes,
        }
    }

    /// Scarica in streaming (atomico `.part` → rename) un modello allowlisted da Hugging Face.
    ///
    /// - Rifiuta qualunque `model_id` non presente in `VOICE_MODEL_CATALOG`.
    /// - Impone un tetto di sicurezza (`MAX_VOICE_MODEL_DOWNLOAD_BYTES`) e timeout di 300 s.
    /// - Per i modelli Piper scarica anche il file obbligatorio `.onnx.json`.
    pub async fn download_model(
        &self,
        store: &MemoriaStore,
        model_id: &str,
    ) -> AtlasResult<LocalVoiceStatus> {
        let spec = find_voice_model_spec(model_id).ok_or_else(|| {
            AtlasError::Messaggio(format!("Modello vocale non riconosciuto: '{model_id}'."))
        })?;
        let target_dir = ensure_voice_dirs(store)?;

        self.stream_file_to_dir(spec.url, &target_dir, spec.filename)
            .await?;
        if let (Some(comp_url), Some(comp_name)) = (spec.companion_url, spec.companion_filename) {
            self.stream_file_to_dir(comp_url, &target_dir, comp_name)
                .await?;
        }

        Ok(self.probe_status(store).await)
    }

    /// Risolve l'archivio ufficiale allowlisted del motore binario (`whisper` o `piper`) per OS/arch.
    fn resolve_engine_archive(engine: &str) -> AtlasResult<(&'static str, &'static str)> {
        let clean = engine.trim().to_ascii_lowercase();
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        {
            match clean.as_str() {
                "whisper" => Ok((
                    "whisper-bin-x64.zip",
                    "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip",
                )),
                "piper" => Ok((
                    "piper_windows_amd64.zip",
                    "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip",
                )),
                _ => Err(AtlasError::Messaggio(format!("Motore vocale non valido: '{engine}'."))),
            }
        }
        #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
        {
            let _ = clean;
            Err(AtlasError::Messaggio(
                "Installazione automatica dei binari vocali disponibile al momento su Windows x64; su Linux/macOS installa `whisper-cli` o `piper` dal package manager o copiali in `voice_bin/`.".to_string(),
            ))
        }
    }

    /// Scarica ed estrae in `<data_dir>/voice_bin/<engine>/` l'eseguibile gratuito ufficiale.
    ///
    /// - Accetta solo `"whisper"` o `"piper"` tramite allowlist statica HTTPS-only.
    /// - Su Windows estrae con `Expand-Archive` passando percorsi via variabili d'ambiente
    ///   (zero interpolazione shell, `CREATE_NO_WINDOW`) e rimuove lo ZIP temporaneo al termine.
    pub async fn install_engine(
        &self,
        store: &MemoriaStore,
        engine: &str,
    ) -> AtlasResult<LocalVoiceStatus> {
        let clean = engine.trim().to_ascii_lowercase();
        let (archive_name, url) = Self::resolve_engine_archive(&clean)?;
        let _ = ensure_voice_dirs(store)?;
        let dest_dir = voice_bin_dir(store).join(&clean);
        fs::create_dir_all(&dest_dir)
            .map_err(|e| AtlasError::Messaggio(format!("Creazione cartella {clean}: {e}")))?;

        let tmp_dir = std::env::temp_dir();
        self.stream_file_to_dir(url, &tmp_dir, archive_name).await?;
        let zip_path = tmp_dir.join(archive_name);

        #[cfg(target_os = "windows")]
        let extract_res = {
            let zip_clone = zip_path.to_string_lossy().to_string();
            let dest_clone = dest_dir.to_string_lossy().to_string();
            tokio::task::spawn_blocking(move || -> AtlasResult<()> {
                use std::os::windows::process::CommandExt;
                // 1) Preferisce `tar.exe` nativo (bsdtar Windows 10/11): rapido, affidabile
                // anche in processi GUI senza console e privo di progress bar bloccanti.
                let tar_out = Command::new("tar.exe")
                    .args(["-xf", &zip_clone, "-C", &dest_clone])
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
                if let Ok(out) = tar_out {
                    if out.status.success() {
                        return Ok(());
                    }
                }
                // 2) Fallback PowerShell con ProgressPreference disattivata e stderr esplicito.
                let out = Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-WindowStyle",
                        "Hidden",
                        "-Command",
                        "$ProgressPreference = 'SilentlyContinue'; $ErrorActionPreference = 'Stop'; Expand-Archive -LiteralPath $env:ATLAS_ZIP -DestinationPath $env:ATLAS_DEST -Force",
                    ])
                    .env("ATLAS_ZIP", &zip_clone)
                    .env("ATLAS_DEST", &dest_clone)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .map_err(|e| AtlasError::Messaggio(format!("Estrazione ZIP fallita: {e}")))?;
                if !out.status.success() {
                    let err_txt = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    let detail = if err_txt.is_empty() {
                        format!("codice {:?}", out.status.code())
                    } else {
                        err_txt
                    };
                    return Err(AtlasError::Messaggio(format!(
                        "Estrazione archivio motore vocale non riuscita ({detail})."
                    )));
                }
                Ok(())
            })
            .await
            .map_err(|e| AtlasError::Messaggio(format!("Task estrazione interrotto: {e}")))?
        };
        #[cfg(not(target_os = "windows"))]
        let extract_res: AtlasResult<()> = Ok(());

        let _ = fs::remove_file(&zip_path);
        extract_res?;

        // Controllo esplicito post-estrazione: evita falsi successi se l'archivio non contiene l'eseguibile.
        let found = if clean == "whisper" {
            detect_whisper_binary(store)
        } else {
            detect_piper_binary(store)
        };
        if found.is_none() {
            return Err(AtlasError::Messaggio(format!(
                "Archivio estratto in {}, ma l'eseguibile '{clean}' non è stato trovato.",
                dest_dir.display()
            )));
        }

        Ok(self.probe_status(store).await)
    }

    /// Esegue il download HTTP streaming HTTPS-only su file `.part` con rename atomico finale.
    async fn stream_file_to_dir(
        &self,
        url: &str,
        target_dir: &Path,
        filename: &str,
    ) -> AtlasResult<()> {
        if !url.starts_with("https://") {
            return Err(AtlasError::Messaggio(
                "Schema URL non consentito per il download dei modelli vocali.".to_string(),
            ));
        }
        if filename.contains('/') || filename.contains('\\') || filename.contains("..") {
            return Err(AtlasError::Messaggio(
                "Nome file modello non valido.".to_string(),
            ));
        }

        let resp = self
            .client
            .get(url)
            .header("User-Agent", "ATLAS-Assistant/9.1")
            .timeout(Duration::from_secs(VOICE_DOWNLOAD_TIMEOUT_SECS))
            .send()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("Download '{filename}' fallito: {e}")))?;
        if !resp.status().is_success() {
            return Err(AtlasError::Messaggio(format!(
                "Server download '{filename}' ha risposto HTTP {}.",
                resp.status()
            )));
        }
        if let Some(len) = resp.content_length() {
            if len > MAX_VOICE_MODEL_DOWNLOAD_BYTES {
                return Err(AtlasError::Messaggio(format!(
                    "File '{filename}' supera il limite di sicurezza consentito."
                )));
            }
        }

        let final_path = target_dir.join(filename);
        let part_path = target_dir.join(format!("{filename}.part"));
        let mut file = fs::File::create(&part_path)
            .map_err(|e| AtlasError::Messaggio(format!("Creazione file temporaneo: {e}")))?;

        let mut downloaded: u64 = 0;
        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            let chunk = match chunk_res {
                Ok(b) => b,
                Err(e) => {
                    let _ = fs::remove_file(&part_path);
                    return Err(AtlasError::Messaggio(format!(
                        "Lettura stream '{filename}' interrotta: {e}"
                    )));
                }
            };
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > MAX_VOICE_MODEL_DOWNLOAD_BYTES {
                let _ = fs::remove_file(&part_path);
                return Err(AtlasError::Messaggio(format!(
                    "Download '{filename}' bloccato: dimensione oltre il limite massimo."
                )));
            }
            if let Err(e) = file.write_all(&chunk) {
                let _ = fs::remove_file(&part_path);
                return Err(AtlasError::Messaggio(format!(
                    "Scrittura '{filename}' fallita: {e}"
                )));
            }
        }

        if let Err(e) = file.flush() {
            let _ = fs::remove_file(&part_path);
            return Err(AtlasError::Messaggio(format!("Flush '{filename}' fallito: {e}")));
        }
        drop(file);

        // Su Windows `fs::rename` può fallire se la destinazione esiste già: rimozione preventiva.
        if final_path.exists() {
            let _ = fs::remove_file(&final_path);
        }
        fs::rename(&part_path, &final_path).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            AtlasError::Messaggio(format!("Salvataggio finale '{filename}' fallito: {e}"))
        })?;
        Ok(())
    }

    /// Sintetizza audio WAV usando `Kokoro` HTTP o `Piper` CLI in base alla configurazione.
    ///
    /// In modalità `"auto"` tenta prima `Kokoro` (qualità naturale) e, in caso di errore o
    /// server spento, esegue il fallback automatico su `Piper` CLI offline. Restituisce i
    /// byte grezzi del file WAV generato.
    pub async fn synthesize_local_tts(
        &self,
        store: &MemoriaStore,
        text: &str,
        voice_id: &str,
    ) -> AtlasResult<Vec<u8>> {
        let cfg = self.get_config(store);
        if !cfg.local_tts_enabled || cfg.local_tts_engine == "off" {
            return Err(AtlasError::Messaggio(
                "TTS locale offline disattivato nelle impostazioni.".to_string(),
            ));
        }

        let clean_text = text.trim();
        if clean_text.is_empty() {
            return Err(AtlasError::Messaggio("Testo TTS vuoto.".to_string()));
        }

        let order: Vec<&str> = match cfg.local_tts_engine.as_str() {
            "kokoro" => vec!["kokoro"],
            "piper" => vec!["piper"],
            _ => vec!["kokoro", "piper"],
        };

        let mut last_err = String::from("Nessun motore TTS locale disponibile.");
        for engine in order {
            match engine {
                "kokoro" => match self.call_kokoro_tts(&cfg, clean_text, voice_id).await {
                    Ok(wav) => return Ok(wav),
                    Err(e) => last_err = e.to_string(),
                },
                "piper" => match self.call_piper_tts(store, &cfg, clean_text).await {
                    Ok(wav) => return Ok(wav),
                    Err(e) => last_err = e.to_string(),
                },
                _ => {}
            }
        }
        Err(AtlasError::Messaggio(last_err))
    }

    /// Invoca l'endpoint OpenAI-compatibile `POST /v1/audio/speech` di `Kokoro-FastAPI`.
    ///
    /// Usa la voce e la velocità configurate (con fallback automatico `if_sara`/`im_nicola`)
    /// e richiede formato WAV; rifiuta risposte vuote o prive di payload oltre i 44 byte dell'header.
    async fn call_kokoro_tts(
        &self,
        cfg: &LocalVoiceConfig,
        text: &str,
        voice_id: &str,
    ) -> AtlasResult<Vec<u8>> {
        let root = normalize_voice_http_root(&cfg.kokoro_endpoint);
        if root.is_empty() {
            return Err(AtlasError::Messaggio("Endpoint Kokoro non configurato.".to_string()));
        }
        let selected_voice = resolve_kokoro_voice(&cfg.kokoro_voice, voice_id);
        let speed = normalize_kokoro_speed(cfg.kokoro_speed);
        let url = format!("{root}/v1/audio/speech");
        let payload = json!({
            "model": "kokoro",
            "input": text,
            "voice": selected_voice,
            "response_format": "wav",
            "speed": speed
        });
        let resp = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(SYNTH_TIMEOUT_SECS))
            .json(&payload)
            .send()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("Kokoro non raggiungibile: {e}")))?;

        if !resp.status().is_success() {
            return Err(AtlasError::Messaggio(format!(
                "Kokoro HTTP {}",
                resp.status().as_u16()
            )));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("Lettura audio Kokoro: {e}")))?
            .to_vec();
        if bytes.len() <= 44 {
            return Err(AtlasError::Messaggio("Risposta audio Kokoro vuota.".to_string()));
        }
        Ok(bytes)
    }

    /// Stub mobile: `piper` CLI non è eseguibile dentro i sandbox Android/iOS.
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    async fn call_piper_tts(
        &self,
        _store: &MemoriaStore,
        _cfg: &LocalVoiceConfig,
        _text: &str,
    ) -> AtlasResult<Vec<u8>> {
        Err(AtlasError::Messaggio(
            "Piper CLI è supportato su PC Desktop.".to_string(),
        ))
    }

    /// Esegue la sintesi vocale locale tramite CLI `piper` e modello neurale `.onnx`.
    ///
    /// Effetti collaterali e sicurezza:
    /// - crea un file WAV temporaneo univoco (`Uuid::new_v4()`) in `temp_dir()`;
    /// - passa il testo da leggere via `stdin` per evitare limiti da riga di comando e
    ///   rischi di injection;
    /// - su Windows sopprime la finestra console tramite `CREATE_NO_WINDOW`;
    /// - valida l'header RIFF/WAVE prima di restituire i byte e cancella sempre il file temp.
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    async fn call_piper_tts(
        &self,
        store: &MemoriaStore,
        cfg: &LocalVoiceConfig,
        text: &str,
    ) -> AtlasResult<Vec<u8>> {
        use std::io::Write;

        let bin = detect_piper_binary(store).ok_or_else(|| {
            AtlasError::Messaggio("Binario `piper` non trovato.".to_string())
        })?;
        let model = resolve_piper_model_path(store, cfg).ok_or_else(|| {
            AtlasError::Messaggio("Nessun modello Piper `.onnx` configurato o trovato.".to_string())
        })?;

        let tmp_wav = std::env::temp_dir().join(format!("atlas-piper-{}.wav", Uuid::new_v4()));
        let text_owned = text.to_string();
        let tmp_out = tmp_wav.clone();

        let run_res = tokio::task::spawn_blocking(move || -> AtlasResult<Vec<u8>> {
            let mut cmd = Command::new(&bin);
            cmd.args([
                "--model",
                &model.to_string_lossy(),
                "--output_file",
                &tmp_out.to_string_lossy(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

            // Sopprime l'apertura di una console cmd lampeggiante durante la sintesi vocale.
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }

            let mut child = cmd
                .spawn()
                .map_err(|e| AtlasError::Messaggio(format!("Avvio Piper fallito: {e}")))?;
            // Scrivere il testo su stdin e droppare subito l'handle segnala EOF a Piper.
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text_owned.as_bytes());
            }
            let output = child
                .wait_with_output()
                .map_err(|e| AtlasError::Messaggio(format!("Attesa Piper fallita: {e}")))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err(AtlasError::Messaggio(format!("Piper errore: {stderr}")));
            }
            let wav = fs::read(&tmp_out)
                .map_err(|e| AtlasError::Messaggio(format!("Lettura WAV Piper: {e}")))?;
            if !is_valid_wav_bytes(&wav) {
                return Err(AtlasError::Messaggio("Output WAV Piper non valido.".to_string()));
            }
            Ok(wav)
        })
        .await;

        // Rimozione best-effort del file WAV temporaneo sia in caso di successo sia di errore.
        let _ = fs::remove_file(&tmp_wav);
        run_res.map_err(|e| AtlasError::Messaggio(format!("Task Piper interrotto: {e}")))?
    }

    /// Trascrive un buffer audio locale tramite server `Whisper` HTTP o CLI `whisper-cli`.
    ///
    /// Applica limiti di sicurezza (non vuoto, max `MAX_STT_AUDIO_BYTES` = 25 MB), assume
    /// `"it"` se la lingua non è specificata e misura la latenza totale in millisecondi.
    /// Se `whisper_endpoint` è configurato ma fallisce e esiste un binario locale, tenta
    /// silenziosamente il fallback su `whisper_cli`.
    pub async fn transcribe_audio_bytes(
        &self,
        store: &MemoriaStore,
        audio_bytes: &[u8],
        filename: &str,
        language: &str,
    ) -> LocalSttResult {
        let started = Instant::now();
        let cfg = self.get_config(store);
        let lang = if language.trim().is_empty() {
            "it".to_string()
        } else {
            language.trim().to_string()
        };

        if audio_bytes.is_empty() {
            return LocalSttResult {
                ok: false,
                language: lang,
                error: Some("Buffer audio vuoto.".to_string()),
                ..Default::default()
            };
        }
        if audio_bytes.len() > MAX_STT_AUDIO_BYTES {
            return LocalSttResult {
                ok: false,
                language: lang,
                error: Some("File audio troppo grande (max 25 MB).".to_string()),
                ..Default::default()
            };
        }

        if !cfg.whisper_endpoint.is_empty() {
            match self
                .call_whisper_http(&cfg.whisper_endpoint, audio_bytes, filename, &cfg.whisper_model, &lang)
                .await
            {
                Ok(text) => {
                    return LocalSttResult {
                        ok: true,
                        text,
                        engine: "whisper_http".to_string(),
                        language: lang,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        error: None,
                    };
                }
                Err(e) => {
                    // Se esiste CLI locale prova il fallback silenzioso prima di restituire errore
                    if detect_whisper_binary(store).is_none() {
                        return LocalSttResult {
                            ok: false,
                            engine: "whisper_http".to_string(),
                            language: lang,
                            elapsed_ms: started.elapsed().as_millis() as u64,
                            error: Some(e.to_string()),
                            ..Default::default()
                        };
                    }
                }
            }
        }

        match self.call_whisper_cli(store, &cfg, audio_bytes, filename, &lang).await {
            Ok(text) => LocalSttResult {
                ok: true,
                text,
                engine: "whisper_cli".to_string(),
                language: lang,
                elapsed_ms: started.elapsed().as_millis() as u64,
                error: None,
            },
            Err(e) => LocalSttResult {
                ok: false,
                engine: "whisper_cli".to_string(),
                language: lang,
                elapsed_ms: started.elapsed().as_millis() as u64,
                error: Some(e.to_string()),
                ..Default::default()
            },
        }
    }

    /// Invia l'audio come `multipart/form-data` RFC 7578 a un server `Whisper` HTTP locale.
    ///
    /// Tenta in sequenza i due endpoint standard più diffusi:
    /// 1. `/v1/audio/transcriptions` (compatibile OpenAI / faster-whisper-server);
    /// 2. `/inference` (server HTTP nativo di `whisper.cpp`).
    async fn call_whisper_http(
        &self,
        endpoint: &str,
        audio_bytes: &[u8],
        filename: &str,
        model: &str,
        language: &str,
    ) -> AtlasResult<String> {
        let root = normalize_voice_http_root(endpoint);
        // Boundary casuale basato su UUID simple (solo hex, privo di trattini o caratteri speciali).
        let boundary = format!("----AtlasWhisper{}", Uuid::new_v4().simple());
        // Deduce il MIME type dall'estensione del file sorgente; fallback `audio/wav`.
        let mime = if filename.to_ascii_lowercase().ends_with(".webm") {
            "audio/webm"
        } else if filename.to_ascii_lowercase().ends_with(".mp3") {
            "audio/mpeg"
        } else if filename.to_ascii_lowercase().ends_with(".ogg") {
            "audio/ogg"
        } else {
            "audio/wav"
        };
        let body = build_whisper_multipart(&boundary, filename, mime, audio_bytes, model, language);
        let content_type = format!("multipart/form-data; boundary={boundary}");

        let mut last_err = String::from("Server Whisper HTTP non raggiungibile.");
        for path in ["/v1/audio/transcriptions", "/inference"] {
            let url = format!("{root}{path}");
            match self
                .client
                .post(&url)
                .timeout(Duration::from_secs(STT_TIMEOUT_SECS))
                .header(reqwest::header::CONTENT_TYPE, &content_type)
                .body(body.clone())
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => {
                    let raw = resp.text().await.unwrap_or_default();
                    return Ok(parse_whisper_text_response(&raw));
                }
                Ok(resp) => {
                    last_err = format!("Whisper HTTP {} su {}", resp.status().as_u16(), path);
                }
                Err(e) => {
                    last_err = format!("Whisper HTTP errore: {e}");
                }
            }
        }
        Err(AtlasError::Messaggio(last_err))
    }

    /// Stub mobile: `whisper-cli` non è disponibile sui sistemi Android/iOS sandboxed.
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    async fn call_whisper_cli(
        &self,
        _store: &MemoriaStore,
        _cfg: &LocalVoiceConfig,
        _audio_bytes: &[u8],
        _filename: &str,
        _language: &str,
    ) -> AtlasResult<String> {
        Err(AtlasError::Messaggio(
            "Whisper CLI è supportato su PC Desktop.".to_string(),
        ))
    }

    /// Trascrive l'audio invocando il binario locale `whisper-cli` / `whisper-cpp`.
    ///
    /// Salva temporaneamente il buffer audio in `temp_dir()` con estensione sanitizzata
    /// (solo caratteri ASCII alfanumerici per prevenire path traversal), esegue il binario
    /// su thread bloccante senza finestra console su Windows e rimuove il file temporaneo
    /// prima di restituire il testo ripulito dalle righe diagnostiche.
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    async fn call_whisper_cli(
        &self,
        store: &MemoriaStore,
        cfg: &LocalVoiceConfig,
        audio_bytes: &[u8],
        filename: &str,
        language: &str,
    ) -> AtlasResult<String> {
        let bin = detect_whisper_binary(store).ok_or_else(|| {
            AtlasError::Messaggio("Binario `whisper-cli` non trovato.".to_string())
        })?;
        let model = resolve_whisper_model_path(store, cfg).ok_or_else(|| {
            AtlasError::Messaggio(
                "Nessun modello Whisper `.bin` trovato in `<data_dir>/voice_models/`.".to_string(),
            )
        })?;

        // Mantiene l'estensione originale solo se strettamente alfanumerica (difesa path traversal).
        let ext = Path::new(filename)
            .extension()
            .and_then(|s| s.to_str())
            .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or("wav");
        let tmp_audio =
            std::env::temp_dir().join(format!("atlas-whisper-{}.{}", Uuid::new_v4(), ext));
        fs::write(&tmp_audio, audio_bytes)
            .map_err(|e| AtlasError::Messaggio(format!("Scrittura audio temporaneo: {e}")))?;

        let args = build_whisper_cli_args(
            &model.to_string_lossy(),
            &tmp_audio.to_string_lossy(),
            language,
        );
        let run_res = tokio::task::spawn_blocking(move || -> AtlasResult<String> {
            let mut cmd = Command::new(&bin);
            cmd.args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            // Su Windows impedisce l'apertura della finestra console durante la trascrizione locale.
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }

            let output = cmd
                .output()
                .map_err(|e| AtlasError::Messaggio(format!("Avvio whisper-cli fallito: {e}")))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err(AtlasError::Messaggio(format!("whisper-cli errore: {stderr}")));
            }
            Ok(parse_whisper_text_response(&String::from_utf8_lossy(
                &output.stdout,
            )))
        })
        .await;

        // Garantisce la pulizia dell'audio temporaneo su disco al termine del task.
        let _ = fs::remove_file(&tmp_audio);
        run_res.map_err(|e| AtlasError::Messaggio(format!("Task whisper-cli interrotto: {e}")))?
    }
}

// ============================================================================
// 4. Unit Test Offline
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Crea una directory temporanea univoca per isolare SQLite e `voice_models/` nei test.
    fn temp_voice_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("atlas-local-voice-{}", Uuid::new_v4()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    /// Verifica CRUD su SQLite, sanitizzazione degli URL/motori e mapping delle voci Kokoro.
    #[test]
    fn test_local_voice_config_crud_e_normalizzazione() {
        let dir = temp_voice_dir();
        let store = MemoriaStore::new(&dir);
        let svc = LocalVoiceService::new(reqwest::Client::new());

        let def = svc.get_config(&store);
        assert!(def.local_tts_enabled);
        assert_eq!(def.local_tts_engine, "auto");
        assert_eq!(def.kokoro_endpoint, "http://127.0.0.1:8880");

        let saved = svc
            .save_config(
                &store,
                LocalVoiceConfig {
                    whisper_enabled: true,
                    whisper_endpoint: " http://127.0.0.1:8080/v1/ ".to_string(),
                    whisper_model: "small".to_string(),
                    local_tts_enabled: true,
                    local_tts_engine: "KOKORO".to_string(),
                    piper_model_path: "C:/models/it_IT-paola.onnx".to_string(),
                    kokoro_endpoint: "http://127.0.0.1:8880/v1/".to_string(),
                    kokoro_voice: "IM_NICOLA".to_string(),
                    kokoro_speed: 3.5,
                },
            )
            .expect("salvataggio config voce locale");

        assert_eq!(saved.local_tts_engine, "kokoro");
        assert_eq!(saved.kokoro_endpoint, "http://127.0.0.1:8880");
        assert_eq!(saved.kokoro_voice, "im_nicola");
        assert!((saved.kokoro_speed - 2.0).abs() < 1e-4);
        assert_eq!(resolve_kokoro_voice("auto", "Kore"), "if_sara");
        assert_eq!(resolve_kokoro_voice("im_nicola", "Kore"), "im_nicola");
        assert_eq!(normalize_kokoro_voice("bad voice!"), "auto");
        assert!((normalize_kokoro_speed(f32::NAN) - 1.0).abs() < 1e-4);
        assert_eq!(svc.get_config(&store).whisper_model, "small");

        assert_eq!(normalize_local_tts_engine("unknown"), "auto");
        assert_eq!(normalize_local_tts_engine("OFF"), "off");
        assert_eq!(map_voice_id_to_kokoro("Charon"), "im_nicola");
        assert_eq!(map_voice_id_to_kokoro("Kore"), "if_sara");

        let _ = fs::remove_dir_all(&dir);
    }

    /// Verifica costruzione multipart RFC 7578, sanitizzazione filename, args CLI e discovery modelli.
    #[test]
    fn test_whisper_multipart_cli_args_e_models_discovery() {
        let body = build_whisper_multipart(
            "BOUND123",
            "nota../audio.wav",
            "audio/wav",
            b"RIFF1234WAVEfmt ",
            "base",
            "it",
        );
        let as_txt = String::from_utf8_lossy(&body);
        assert!(as_txt.contains("--BOUND123\r\n"));
        assert!(as_txt.contains("filename=\"nota..audio.wav\""));
        assert!(as_txt.contains("name=\"language\"\r\n\r\nit"));
        assert!(as_txt.ends_with("--BOUND123--\r\n"));

        let args = build_whisper_cli_args("ggml-base.bin", "sample.wav", "it");
        assert_eq!(
            args,
            vec!["-m", "ggml-base.bin", "-f", "sample.wav", "-l", "it", "--no-timestamps", "-nt"]
        );
        assert_eq!(
            parse_whisper_text_response(r#"{"text":"Ciao mondo"}"#),
            "Ciao mondo"
        );
        assert_eq!(
            parse_whisper_text_response("whisper_init: ok\n  Buongiorno ATLAS  \n"),
            "Buongiorno ATLAS"
        );

        let dir = temp_voice_dir();
        let store = MemoriaStore::new(&dir);
        let models_dir = dir.join("voice_models");
        fs::create_dir_all(&models_dir).expect("mkdir voice_models");
        fs::write(models_dir.join("ggml-base.bin"), b"fake").expect("write bin");
        fs::write(models_dir.join("it_IT-paola.onnx"), b"fake").expect("write onnx");
        let (wm, pm) = list_local_voice_models(&store);
        assert_eq!(wm.len(), 1);
        assert_eq!(pm.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Verifica catalogo modelli vocali allowlisted, rilevamento `downloaded` e rifiuto ID sconosciuti.
    #[test]
    fn test_voice_model_catalog_e_validazione_id() {
        let dir = temp_voice_dir();
        let store = MemoriaStore::new(&dir);
        let models_dir = ensure_voice_dirs(&store).expect("mkdir voice_models");

        let cat = build_voice_model_catalog(&store);
        assert_eq!(cat.len(), 5);
        assert!(cat.iter().all(|c| !c.downloaded));

        // Un modello Piper è marcato `downloaded` solo se esistono sia `.onnx` sia `.onnx.json`.
        fs::write(models_dir.join("it_IT-paola-medium.onnx"), b"onnx").expect("write onnx");
        let cat_partial = build_voice_model_catalog(&store);
        assert!(!cat_partial.iter().find(|c| c.id == "piper_it_paola").unwrap().downloaded);
        fs::write(models_dir.join("it_IT-paola-medium.onnx.json"), b"{}").expect("write json");
        let cat_ready = build_voice_model_catalog(&store);
        assert!(cat_ready.iter().find(|c| c.id == "piper_it_paola").unwrap().downloaded);

        assert!(find_voice_model_spec("whisper_base").is_some());
        assert!(find_voice_model_spec("../evil").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Verifica rilevamento ricorsivo dei binari estratti in sottocartelle (`Release/`, `piper/`).
    #[test]
    fn test_find_binary_recursive_in_sottocartelle() {
        let dir = temp_voice_dir();
        let nested = dir.join("whisper").join("Release");
        fs::create_dir_all(&nested).expect("mkdir nested");
        let exe = nested.join("whisper-cli.exe");
        fs::write(&exe, b"bin").expect("write exe");

        let found = find_binary_recursive(&dir, &["whisper-cli.exe"], 3);
        assert_eq!(found, Some(exe));
        assert!(find_binary_recursive(&dir, &["piper.exe"], 3).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
