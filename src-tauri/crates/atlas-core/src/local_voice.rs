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
use crate::types::{AtlasError, AtlasResult, LocalSttResult, LocalVoiceConfig, LocalVoiceStatus};
use serde_json::{json, Value};
use std::fs;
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

/// Sanitizza la configurazione ricevuta dalla UI prima del salvataggio o dell'uso.
///
/// Applica trim agli endpoint/percorsi, normalizza il selettore motore TTS e
/// imposta valori di default sicuri per modello Whisper (`"base"`) e porta
/// locale standard di `Kokoro-FastAPI` (`http://127.0.0.1:8880`).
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

/// Cerca il primo eseguibile esistente tra `bin_names` in una cartella locale specifica.
fn find_binary_in_dir(dir: &Path, bin_names: &[&str]) -> Option<PathBuf> {
    for name in bin_names {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Rileva l'eventuale eseguibile locale `whisper-cli` / `whisper-cpp`.
///
/// Ordine di risoluzione su Desktop:
/// 1. Override esplicito tramite variabile d'ambiente `ATLAS_WHISPER_BIN`;
/// 2. Cartella dedicata `<data_dir>/voice_bin/`;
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
    find_binary_in_dir(&bin_dir, names).or_else(|| find_binary_in_path(names))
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
    find_binary_in_dir(&bin_dir, names).or_else(|| find_binary_in_path(names))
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

        let mut notes = Vec::new();
        if !stt_ready {
            notes.push(
                "Whisper locale non pronto: installa `whisper-cli` + modello `.bin` in `<data_dir>/voice_models/` oppure indica un server Whisper HTTP."
                    .to_string(),
            );
        }
        if !tts_ready && config.local_tts_engine != "off" {
            notes.push(
                "TTS locale non pronto: avvia Kokoro-FastAPI su `:8880` oppure installa `piper` + modello italiano `.onnx`."
                    .to_string(),
            );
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
            notes,
        }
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
                "kokoro" => match self.call_kokoro_tts(&cfg.kokoro_endpoint, clean_text, voice_id).await {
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
    /// Mappa la voce ATLAS verso una voce italiana Kokoro (`if_sara` / `im_nicola`) e
    /// richiede formato WAV; rifiuta risposte vuote o prive di payload oltre i 44 byte dell'header.
    async fn call_kokoro_tts(
        &self,
        endpoint: &str,
        text: &str,
        voice_id: &str,
    ) -> AtlasResult<Vec<u8>> {
        let root = normalize_voice_http_root(endpoint);
        if root.is_empty() {
            return Err(AtlasError::Messaggio("Endpoint Kokoro non configurato.".to_string()));
        }
        let url = format!("{root}/v1/audio/speech");
        let payload = json!({
            "model": "kokoro",
            "input": text,
            "voice": map_voice_id_to_kokoro(voice_id),
            "response_format": "wav",
            "speed": 1.0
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
                },
            )
            .expect("salvataggio config voce locale");

        assert_eq!(saved.local_tts_engine, "kokoro");
        assert_eq!(saved.kokoro_endpoint, "http://127.0.0.1:8880");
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
}
