//! ATLAS Core — Persistenza SQLite (`atlas.db` WAL + FTS5) & Vault Segreti
//!
//! ## Ruolo del modulo
//! Implementa il livello di persistenza principale di ATLAS Core (`MemoriaStore`),
//! responsabile di memorizzare e interrogare in modo transazionale annotazioni
//! (`fatti`), cronologia conversazionale attiva (`conversazione`), chat archiviate
//! (`chat_salvate`), preferenze applicative (`impostazioni`), metadati operativi
//! (`kv_meta`) e tabelle di supporto RAG (`rag_docs`, `rag_chunks`, `rag_chunks_fts`).
//!
//! ## Schema SQLite (`atlas.db`)
//! - `kv_meta(key, value)`: dizionario chiave/valore per flag di schema, `device_id`,
//!   `chat_attiva_id`, `active_session_id`, `active_session_updated_at`, tombstones
//!   di sincronizzazione (`sync_deleted_chats_json`, `sync_deleted_facts_json`) e
//!   candidato di continuità cross-device (`pending_handoff_json`).
//! - `impostazioni(id=1, json_data)`: riga singola sanitizzata — le chiavi API
//!   vengono sempre svuotate prima del salvataggio su SQLite.
//! - `fatti(id, data, testo)` + indice virtuale `fatti_fts(fatto_id UNINDEXED, testo)`:
//!   appunti legati alla conversazione attiva con ricerca full-text BM25.
//! - `conversazione(seq, json_data)`: sequenza ordinata dei messaggi correnti
//!   (limitata agli ultimi 60 messaggi in `registra_turno_chat_con_stadio`).
//! - `chat_salvate(id, titolo, creata_il, aggiornata_il, messaggi_json, appunti_json)`
//!   + indice virtuale `chat_fts(chat_id UNINDEXED, titolo, contenuto)`: archivio
//!     conversazioni comprensivo degli appunti di ciascuna chat.
//! - `rag_docs`, `rag_chunks`, `rag_chunks_fts`: tabelle create insieme allo schema
//!   principale per l'indicizzazione documentale locale.
//!
//! ## Architettura e flusso dati
//! - **Modalità WAL + busy timeout**: consente letture concorrenti e scrittura
//!   sicura tra più istanze di `MemoriaStore` (es. Tauri e server Express locale).
//! - **Invalidazione cache in tempo reale (`StorageStamp`)**: la cache in RAM
//!   viene validata confrontando `(mtime_ns, file_size)` di quattro file chiave:
//!   `atlas.db`, `atlas.db-wal`, `vault.enc` e `.atlas_device.key`.
//! - **Separazione segreti**: le chiavi API e i token OAuth vivono esclusivamente
//!   in `SecretVault` (`vault.enc`); `read_mem_from_db` li reinietta solo in RAM.
//! - **Migrazione legacy**: al primo avvio, se esiste `memoria_atlas.json`, viene
//!   importato in SQLite + Vault, salvata una copia sanitizzata `.json.migrated`
//!   e rimosso il file originale in chiaro.
//! - **Sync, Tombstones & Handoff**: supporta export/import `.atlasbak` in modalità
//!   `merge` o `replace`, tombstones con timestamp UTC RFC 3339 (tetto 500 voci)
//!   per propagare le cancellazioni senza far "risorgere" dati eliminati, e snapshot
//!   `active_session` per il passaggio di sessione cross-device.
//!
//! ## Dipendenze rilevanti
//! - `rusqlite` (SQLite bundled con supporto FTS5).
//! - `crate::vault` (`SecretVault`, `VaultSecrets`, `seal_backup_payload`, `open_backup_payload`).
//! - `chrono` (formati locali UI e timestamp UTC RFC 3339 per merge/ordinamento).
//! - `uuid` (identificativi stabili per `device_id` e `session_id`).
//!
//! ## Vincoli di sicurezza e piattaforma
//! - Nessuna chiave API deve mai essere scritta in chiaro dentro `atlas.db` o
//!   dentro `memoria_atlas.json.migrated`.
//! - Tutte le operazioni su DB e Vault passano sotto `db_lock` per evitare race
//!   condition e clobbering intra-processo; i lock avvelenati vengono recuperati
//!   in modo resiliente con `into_inner()` per non bloccare il runtime.

use crate::types::{
    ActiveSessionSnapshot, AtlasError, AtlasResult, BackupExportResponse, BackupImportResponse,
    ChatSalvata, ChatSalvataMeta, FattoMemoria, Impostazioni, MemoriaAtlas, MemoriaPayload,
    MemorySearchHit, MemorySearchResult, MessaggioChat, MeteoSetting, NewChatResponse,
    OpenSavedChatResponse, SavedChatsResponse, SessionHandoffCandidate, StorageStatus, VoiceItem,
    DEFAULT_CITTA_METEO, DEFAULT_GEMINI_MODEL, DEFAULT_HOTKEY_COMBO, DEFAULT_VOCE_ATLAS,
};
use crate::vault::{
    is_syncable_extra_ai_token, is_syncable_smarthome_token, open_backup_payload,
    seal_backup_payload, SecretVault, VaultSecrets,
};
use chrono::{Local, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;
use uuid::Uuid;

// ============================================================================
// 1. Catalogo Voci Gemini TTS & Costanti Schema
// ============================================================================

/// Versione corrente dello schema SQLite di `atlas.db`, salvata in `kv_meta`.
const SCHEMA_VERSION: u32 = 1;
/// Chiave `kv_meta` contenente la mappa JSON dei tombstones delle chat eliminate (`chat_id -> timestamp UTC`).
const META_DELETED_CHATS: &str = "sync_deleted_chats_json";
/// Chiave `kv_meta` contenente la mappa JSON dei tombstones degli appunti eliminati (`testo_norm -> timestamp UTC`).
const META_DELETED_FACTS: &str = "sync_deleted_facts_json";
/// Numero massimo di tombstones mantenuti per ciascuna mappa (i più vecchi vengono potati).
const MAX_TOMBSTONES: usize = 500;
/// Firma di freschezza su disco composta dalle coppie `(mtime_ns, size_bytes)` di
/// `[atlas.db, atlas.db-wal, vault.enc, .atlas_device.key]`.
type StorageStamp = [(u128, u64); 4];

/// Calcola l'impronta `(mtime_ns, byte_len)` di un file per invalidare la cache in RAM.
///
/// Restituisce `(0, 0)` se il file non esiste o non espone metadati leggibili (ad esempio
/// quando `atlas.db-wal` non è ancora stato creato o è stato appena rimosso dal checkpoint).
fn file_stamp(path: &Path) -> (u128, u64) {
    let Ok(meta) = fs::metadata(path) else {
        return (0, 0);
    };
    let nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    (nanos, meta.len())
}

/// Metadati descrittivi di una voce del catalogo Gemini TTS.
pub struct VoceMeta {
    /// Identificativo tecnico atteso dall'API Gemini TTS (es. `"Kore"`).
    pub id: &'static str,
    /// Etichetta leggibile mostrata nei selettori dell'interfaccia utente.
    pub label: &'static str,
    /// Descrizione sintetica di timbro e registro passata nel prompt di sintesi vocale.
    pub style: &'static str,
}

/// Catalogo statico delle voci italiane supportate da Gemini TTS.
pub const VOCI_GEMINI: &[VoceMeta] = &[
    VoceMeta {
        id: "Kore",
        label: "Kore — Donna (Chiara ed elegante, Gemini TTS)",
        style: "Voce italiana naturale, chiara, sicura e leggermente brillante.",
    },
    VoceMeta {
        id: "Zephyr",
        label: "Zephyr — Donna (Dolce e fluida, Gemini TTS)",
        style: "Voce italiana calda, dolce e conversazionale.",
    },
    VoceMeta {
        id: "Charon",
        label: "Charon — Uomo (Tono caldo e composto, Gemini TTS)",
        style: "Voce maschile italiana composta, profonda ed elegante in stile assistente AI.",
    },
    VoceMeta {
        id: "Fenrir",
        label: "Fenrir — Uomo (Decisa e autorevole, Gemini TTS)",
        style: "Voce maschile italiana nitida, decisa e professionale.",
    },
    VoceMeta {
        id: "Puck",
        label: "Puck — Uomo (Vivace e brillante, Gemini TTS)",
        style: "Voce italiana espressiva, agile e brillante.",
    },
];

// ============================================================================
// 2. Store Persistente SQLite + Vault Thread-Safe
// ============================================================================

/// Store centrale thread-safe che coordina SQLite (`atlas.db`), il file WAL adiacente,
/// la migrazione dal JSON legacy e il `SecretVault` cifrato.
///
/// La sincronizzazione interna usa due mutex distinti:
/// - `db_lock`: serializza gli accessi transazionali a SQLite e Vault intra-processo.
/// - `cache`: memorizza l'ultimo `MemoriaAtlas` letto associato al suo `StorageStamp`,
///   invalidandosi automaticamente se un altro processo modifica DB, WAL o Vault su disco.
pub struct MemoriaStore {
    /// Percorso del database SQLite principale (`atlas.db`).
    db_path: PathBuf,
    /// Percorso del Write-Ahead Log (`atlas.db-wal`), monitorato dallo stamp della cache.
    wal_path: PathBuf,
    /// Percorso del file storico `memoria_atlas.json` da migrare al primo avvio.
    legacy_json_path: PathBuf,
    /// Gestore del vault cifrato AES-256-GCM per chiavi API, token OAuth e segreti extra.
    vault: SecretVault,
    /// Mutex di serializzazione per tutte le operazioni su SQLite e `SecretVault`.
    db_lock: Mutex<()>,
    /// Cache in memoria `(stamp_disco, snapshot_completo)` invalidata su cambio di file.
    cache: Mutex<Option<(StorageStamp, MemoriaAtlas)>>,
}

// ============================================================================
// 3. Helper Puri di Validazione, Formattazione & Ricerca
// ============================================================================

/// Verifica che una chiave API sia valorizzata e non coincida con il segnaposto di esempio.
///
/// - **Parametri**: `val` — stringa grezza proveniente da UI, JSON legacy o vault.
/// - **Ritorno**: `true` se non vuota dopo `trim` e non inizia con `"INCOLLA_QUI"`.
pub fn chiave_valida(val: &str) -> bool {
    let trimmed = val.trim();
    !trimmed.is_empty() && !trimmed.starts_with("INCOLLA_QUI")
}

/// Normalizza l'identificativo della voce Gemini TTS mappando anche i vecchi nomi Edge TTS.
///
/// In caso di valore sconosciuto o vuoto restituisce `DEFAULT_VOCE_ATLAS`.
pub fn normalize_voice_id(voice_id: &str) -> String {
    let trimmed = voice_id.trim();
    if VOCI_GEMINI.iter().any(|v| v.id == trimmed) {
        return trimmed.to_string();
    }
    match trimmed {
        "it-IT-IsabellaNeural" => "Kore".to_string(),
        "it-IT-ElsaNeural" | "de-DE-SeraphinaMultilingualNeural" => "Zephyr".to_string(),
        "it-IT-DiegoNeural" => "Charon".to_string(),
        "it-IT-GiuseppeMultilingualNeural" => "Fenrir".to_string(),
        "de-DE-FlorianMultilingualNeural" => "Puck".to_string(),
        _ => DEFAULT_VOCE_ATLAS.to_string(),
    }
}

/// Restituisce l'elenco completo delle voci Gemini TTS disponibili per l'UI.
pub fn ottieni_voci_disponibili() -> Vec<VoiceItem> {
    VOCI_GEMINI
        .iter()
        .map(|v| VoiceItem {
            id: v.id.to_string(),
            label: v.label.to_string(),
        })
        .collect()
}

/// Restituisce la descrizione stilistica associata alla voce Gemini TTS richiesta.
pub fn stile_voce_gemini(voice_id: &str) -> &'static str {
    let norm = normalize_voice_id(voice_id);
    VOCI_GEMINI
        .iter()
        .find(|v| v.id == norm)
        .map(|v| v.style)
        .unwrap_or(VOCI_GEMINI[0].style)
}

/// Valida e normalizza la configurazione `meteo`, restituendo `None` se incoerente.
///
/// In modalità `"manuale"` esige almeno un nome di città oppure una coppia `(lat, lon)`.
pub fn valida_nodo_meteo(m: &MeteoSetting) -> Option<MeteoSetting> {
    let modo = m.modo.trim().to_lowercase();
    if modo != "auto" && modo != "manuale" {
        return None;
    }
    let citta = m.citta.trim().to_string();
    let nome = m.nome.trim().to_string();
    if modo == "manuale" && citta.is_empty() && (m.lat.is_none() || m.lon.is_none()) {
        return None;
    }
    Some(MeteoSetting {
        modo,
        citta,
        lat: m.lat,
        lon: m.lon,
        nome,
    })
}

/// Formatta data e ora correnti locali come `GG/MM/AAAA HH:MM` (usato per appunti/UI).
pub fn format_date_time_now() -> String {
    Local::now().format("%d/%m/%Y %H:%M").to_string()
}

/// Formatta data e ora correnti locali in ordine lessicografico `AAAA-MM-GG HH:MM` (usato per ordinare chat).
pub fn format_iso_date_time_now() -> String {
    Local::now().format("%Y-%m-%d %H:%M").to_string()
}

/// Formatta l'orario corrente locale come `HH:MM` (usato per i singoli messaggi in chat).
pub fn format_time_now() -> String {
    Local::now().format("%H:%M").to_string()
}

/// Restituisce il timestamp UTC corrente in formato RFC 3339 con millisecondi e suffisso `Z`.
///
/// Questo formato garantisce confronti lessicografici coerenti tra dispositivi con fusi orari diversi
/// (usato per tombstones e risoluzione conflitti handoff).
pub fn format_utc_rfc3339_now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Contenitore persistito in `kv_meta["pending_handoff_json"]` per il banner di handoff cross-device.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredPendingHandoff {
    /// Provider cloud da cui è stato scaricato lo snapshot (`"google"` o `"microsoft"`).
    provider: String,
    /// Snapshot completo della sessione attiva sul dispositivo remoto.
    snapshot: ActiveSessionSnapshot,
}

/// Genera un'anteprima compatta (max 120 caratteri) partendo dall'ultimo messaggio o appunto non vuoto.
fn build_session_preview(messaggi: &[MessaggioChat], appunti: &[FattoMemoria]) -> String {
    let raw = messaggi
        .iter()
        .rev()
        .find(|m| !m.text.trim().is_empty())
        .map(|m| m.text.as_str())
        .or_else(|| {
            appunti
                .iter()
                .rev()
                .find(|f| !f.testo.trim().is_empty())
                .map(|f| f.testo.as_str())
        })
        .unwrap_or("");
    // Collassa spazi multipli e interruzioni di riga in una singola riga leggibile.
    let compact: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = compact.chars().collect();
    if chars.len() <= 120 {
        return compact;
    }
    let slice: String = chars[..120].iter().collect();
    format!("{}...", slice.trim_end())
}

/// Compone un token univoco `session_id::updated_at` per deduplicare i banner handoff già gestiti.
fn handoff_token(session_id: &str, updated_at: &str) -> String {
    format!("{}::{}", session_id.trim(), updated_at.trim())
}

/// Ricava un titolo automatico per la chat usando il primo messaggio utente o il primo appunto.
///
/// Tronca in modo pulito a circa 45 caratteri preferendo spezzare sull'ultimo spazio disponibile.
fn titolo_fallback(messaggi: &[MessaggioChat], appunti: &[FattoMemoria]) -> String {
    for msg in messaggi {
        if msg.role == "user" && !msg.text.trim().is_empty() {
            let testo: String = msg.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if testo.chars().count() <= 45 {
                return testo;
            }
            let slice: String = testo.chars().take(45).collect();
            if let Some(last_space) = slice.rfind(' ') {
                if last_space > 10 {
                    return format!("{}...", slice[..last_space].trim());
                }
            }
            return format!("{slice}...");
        }
    }
    if let Some(first) = appunti.iter().find(|f| !f.testo.trim().is_empty()) {
        let testo: String = first.testo.split_whitespace().collect::<Vec<_>>().join(" ");
        if testo.chars().count() <= 45 {
            return testo;
        }
        let slice: String = testo.chars().take(45).collect();
        return format!("{slice}...");
    }
    "Nuova conversazione".to_string()
}

/// Converte una `ChatSalvata` nei suoi metadati `ChatSalvataMeta`, includendo opzionalmente i corpi completi.
fn riassunto_chat(chat: &ChatSalvata, includi_messaggi: bool) -> ChatSalvataMeta {
    ChatSalvataMeta {
        id: chat.id.clone(),
        titolo: if chat.titolo.trim().is_empty() {
            "Conversazione".to_string()
        } else {
            chat.titolo.clone()
        },
        creata_il: chat.creata_il.clone(),
        aggiornata_il: chat.aggiornata_il.clone(),
        count: chat.messaggi.len(),
        appunti_count: chat.appunti.len(),
        messaggi: if includi_messaggi {
            Some(chat.messaggi.clone())
        } else {
            None
        },
        appunti: if includi_messaggi {
            Some(chat.appunti.clone())
        } else {
            None
        },
    }
}

/// Restituisce una copia di `Impostazioni` priva di tutte le chiavi API AI.
///
/// Indispensabile prima di scrivere su SQLite, nei backup non cifrati o nel file `.json.migrated`.
fn sanitize_impostazioni_for_db(imp: &Impostazioni) -> Impostazioni {
    let mut clean = imp.clone();
    clean.gemini_api_key.clear();
    clean.groq_api_key.clear();
    clean.openai_api_key.clear();
    clean.anthropic_api_key.clear();
    clean
}

/// Trasforma una query utente libera in un'espressione FTS5 sicura con matching per prefisso.
///
/// Separa la stringa sui caratteri non alfanumerici (evitando errori di sintassi FTS5 con
/// apostrofi, trattini o operatori riservati) e racchiude ogni token tra doppi apici con `*`.
fn build_fts_query(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("\"{}\"*", s.replace('"', "")))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

/// Estrae un estratto (`snippet`) di lunghezza `max_chars` centrato sulla prima occorrenza della query.
///
/// Lavora su indici di carattere (`Vec<char>`) per non tagliare mai a metà un carattere UTF-8 multibyte.
fn make_snippet(text: &str, query: &str, max_chars: usize) -> String {
    let compact: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = compact.chars().collect();
    if chars.len() <= max_chars {
        return compact;
    }
    let low = compact.to_lowercase();
    let q_low = query.trim().to_lowercase();
    if let Some(byte_idx) = low.find(&q_low) {
        let char_idx = compact[..byte_idx].chars().count();
        let start = char_idx.saturating_sub(max_chars / 3);
        let end = (start + max_chars).min(chars.len());
        let slice: String = chars[start..end].iter().collect();
        return if start > 0 {
            format!("...{slice}...")
        } else {
            format!("{slice}...")
        };
    }
    let slice: String = chars[..max_chars].iter().collect();
    format!("{slice}...")
}

/// Concatena in testo semplice tutti i messaggi e gli appunti di una chat per l'indicizzazione FTS5.
fn chat_plain_content(messaggi: &[MessaggioChat], appunti: &[FattoMemoria]) -> String {
    let mut parts: Vec<&str> = messaggi
        .iter()
        .map(|m| m.text.trim())
        .filter(|t| !t.is_empty())
        .collect();
    for f in appunti {
        let t = f.testo.trim();
        if !t.is_empty() {
            parts.push(t);
        }
    }
    parts.join("\n")
}

// ============================================================================
// 4. Schema SQLite, Connessione & Migrazione Legacy
// ============================================================================

/// Apre una connessione a `atlas.db`, applica i PRAGMA WAL/timeout e assicura
/// in modo idempotente l'esistenza di tutte le tabelle, degli indici FTS5 e delle migrazioni.
///
/// - `PRAGMA busy_timeout = 5000`: attende fino a 5 s in caso di contesa tra processi.
/// - `PRAGMA journal_mode = WAL`: consente letture concorrenti durante una scrittura.
/// - `PRAGMA synchronous = NORMAL`: compromesso raccomandato per durabilità e velocità in WAL.
/// - `PRAGMA foreign_keys = ON`: abilita l'integrità referenziale SQLite.
fn open_connection(db_path: &Path) -> AtlasResult<Connection> {
    let conn = Connection::open(db_path)
        .map_err(|e| AtlasError::Messaggio(format!("Errore apertura SQLite: {e}")))?;
    conn.execute_batch(
        "
        PRAGMA busy_timeout = 5000;
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS kv_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS impostazioni (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            json_data TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS fatti (
            id INTEGER PRIMARY KEY,
            data TEXT NOT NULL,
            testo TEXT NOT NULL
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS fatti_fts USING fts5(
            fatto_id UNINDEXED,
            testo
        );
        CREATE TABLE IF NOT EXISTS conversazione (
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            json_data TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS chat_salvate (
            id TEXT PRIMARY KEY,
            titolo TEXT NOT NULL,
            creata_il TEXT NOT NULL,
            aggiornata_il TEXT NOT NULL,
            messaggi_json TEXT NOT NULL,
            appunti_json TEXT NOT NULL DEFAULT '[]'
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS chat_fts USING fts5(
            chat_id UNINDEXED,
            titolo,
            contenuto
        );
        CREATE TABLE IF NOT EXISTS rag_docs (
            path TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            ext TEXT NOT NULL,
            modified_ns TEXT NOT NULL,
            size_bytes INTEGER NOT NULL,
            chunk_count INTEGER NOT NULL,
            page_count INTEGER NOT NULL,
            indexed_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS rag_chunks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            doc_path TEXT NOT NULL,
            chunk_index INTEGER NOT NULL,
            page_label TEXT NOT NULL,
            content TEXT NOT NULL,
            embedding_json TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_rag_chunks_doc ON rag_chunks(doc_path);
        CREATE VIRTUAL TABLE IF NOT EXISTS rag_chunks_fts USING fts5(
            chunk_id UNINDEXED,
            doc_name,
            page_label,
            content
        );
        ",
    )
    .map_err(|e| AtlasError::Messaggio(format!("Errore inizializzazione schema SQLite: {e}")))?;

    // Migrazione incrementale sicura per DB esistenti creati prima dell'introduzione
    // degli appunti associati a ciascuna chat (`chat_salvate.appunti_json`).
    let has_appunti_col = conn
        .prepare("PRAGMA table_info(chat_salvate)")
        .ok()
        .and_then(|mut stmt| {
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(1))
                .ok()?;
            Some(rows.flatten().any(|name| name == "appunti_json"))
        })
        .unwrap_or(false);
    if !has_appunti_col {
        let _ = conn.execute(
            "ALTER TABLE chat_salvate ADD COLUMN appunti_json TEXT NOT NULL DEFAULT '[]'",
            [],
        );
    }
    Ok(conn)
}

/// Legge un valore testuale opzionale dalla tabella `kv_meta` data una connessione aperta.
fn read_meta_flag(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM kv_meta WHERE key = ?1", params![key], |row| {
        row.get::<_, String>(0)
    })
    .optional()
    .ok()
    .flatten()
}

/// Inserisce o aggiorna una coppia `(key, value)` dentro `kv_meta` all'interno di una transazione.
fn set_meta_flag(tx: &rusqlite::Transaction<'_>, key: &str, value: &str) -> AtlasResult<()> {
    tx.execute(
        "INSERT OR REPLACE INTO kv_meta (key, value) VALUES (?1, ?2)",
        params![key, value],
    )
    .map_err(|e| AtlasError::Messaggio(format!("Errore aggiornamento metadati SQLite: {e}")))?;
    Ok(())
}

/// Decodifica un vecchio file `memoria_atlas.json` supportando sia lo schema strutturato
/// sia il formato primordiale costituito da un semplice array di appunti/stringhe.
fn parse_legacy_json(raw: &str) -> Option<MemoriaAtlas> {
    if let Ok(parsed) = serde_json::from_str::<MemoriaAtlas>(raw) {
        return Some(parsed);
    }
    // Retrocompatibilità con il primissimo formato JSON (array semplice di note).
    if let Ok(arr) = serde_json::from_str::<Vec<Value>>(raw) {
        let fatti = arr
            .into_iter()
            .enumerate()
            .map(|(idx, item)| FattoMemoria {
                id: (idx + 1) as u64,
                data: String::new(),
                testo: item.as_str().map(str::to_string).unwrap_or_else(|| item.to_string()),
            })
            .collect();
        return Some(MemoriaAtlas {
            fatti,
            ..MemoriaAtlas::default()
        });
    }
    None
}

// ============================================================================
// 5. Metodi MemoriaStore
// ============================================================================

impl MemoriaStore {
    /// Crea lo store SQLite + Vault nella directory dati e migra l'eventuale JSON legacy.
    ///
    /// - **Parametri**: `data_dir` — directory persistente condivisa (creata se assente).
    /// - **Effetti collaterali**: apre/crea `atlas.db`, esegue le migrazioni schema e può
    ///   convertire e rimuovere `memoria_atlas.json`.
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        let dir = data_dir.as_ref();
        let _ = fs::create_dir_all(dir);
        let store = Self {
            db_path: dir.join("atlas.db"),
            wal_path: dir.join("atlas.db-wal"),
            legacy_json_path: dir.join("memoria_atlas.json"),
            vault: SecretVault::new(dir),
            db_lock: Mutex::new(()),
            cache: Mutex::new(None),
        };
        store.ensure_initialized_and_migrated();
        store
    }

    /// Restituisce il percorso completo su disco del database SQLite `atlas.db`.
    pub fn file_path(&self) -> &Path {
        &self.db_path
    }

    /// Normalizza campi mancanti o legacy della struttura `MemoriaAtlas` in memoria.
    ///
    /// Garantisce valori di default coerenti per voce TTS, hotkey, modello AI, provider,
    /// città meteo, `session_id` e `session_updated_at`.
    fn normalize(mut mem: MemoriaAtlas) -> MemoriaAtlas {
        let voce_raw = if !mem.impostazioni.voce.trim().is_empty() {
            mem.impostazioni.voce.clone()
        } else {
            mem.voce.clone().unwrap_or_else(|| DEFAULT_VOCE_ATLAS.to_string())
        };
        mem.impostazioni.voce = normalize_voice_id(&voce_raw);
        if mem.impostazioni.hotkey_combo.trim().is_empty() {
            mem.impostazioni.hotkey_combo = DEFAULT_HOTKEY_COMBO.to_string();
        }
        if mem.impostazioni.gemini_model.trim().is_empty() {
            mem.impostazioni.gemini_model = DEFAULT_GEMINI_MODEL.to_string();
        }
        if mem.impostazioni.ai_model.trim().is_empty() {
            mem.impostazioni.ai_model = mem.impostazioni.gemini_model.clone();
        }
        if mem.impostazioni.ai_provider.trim().is_empty() {
            mem.impostazioni.ai_provider = "gemini".to_string();
        }
        if mem.impostazioni.citta_default.trim().is_empty() {
            mem.impostazioni.citta_default = DEFAULT_CITTA_METEO.to_string();
        }
        if mem.session_id.trim().is_empty() {
            mem.session_id = mem
                .chat_attiva_id
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
        }
        if mem.session_updated_at.trim().is_empty()
            && (!mem.conversazione.is_empty() || !mem.fatti.is_empty())
        {
            mem.session_updated_at = format_utc_rfc3339_now();
        }
        mem
    }

    /// Scrive atomicamente l'intero stato `mem` dentro `atlas.db` e rigenera gli indici FTS5.
    ///
    /// - **Sicurezza**: sanitizza `impostazioni` con `sanitize_impostazioni_for_db` prima del
    ///   salvataggio, garantendo che nessuna chiave API finisca mai in SQLite.
    /// - **Transazionalità**: esegue cancellazioni, inserimenti in tabelle principali, indici
    ///   virtuali `fatti_fts`/`chat_fts` e flag in `kv_meta` dentro un'unica transazione SQLite.
    fn write_mem_to_db(conn: &mut Connection, mem: &MemoriaAtlas, migrated: Option<bool>) -> AtlasResult<()> {
        let tx = conn
            .transaction()
            .map_err(|e| AtlasError::Messaggio(format!("Errore transazione SQLite: {e}")))?;

        let clean_imp = sanitize_impostazioni_for_db(&mem.impostazioni);
        let imp_json = serde_json::to_string(&clean_imp)?;
        tx.execute(
            "INSERT OR REPLACE INTO impostazioni (id, json_data) VALUES (1, ?1)",
            params![imp_json],
        )
        .map_err(|e| AtlasError::Messaggio(format!("Errore salvataggio impostazioni SQLite: {e}")))?;

        tx.execute("DELETE FROM fatti", [])
            .and_then(|_| tx.execute("DELETE FROM fatti_fts", []))
            .map_err(|e| AtlasError::Messaggio(format!("Errore pulizia fatti SQLite: {e}")))?;
        for fatto in &mem.fatti {
            tx.execute(
                "INSERT INTO fatti (id, data, testo) VALUES (?1, ?2, ?3)",
                params![fatto.id as i64, fatto.data, fatto.testo],
            )
            .map_err(|e| AtlasError::Messaggio(format!("Errore inserimento fatto SQLite: {e}")))?;
            tx.execute(
                "INSERT INTO fatti_fts (fatto_id, testo) VALUES (?1, ?2)",
                params![fatto.id.to_string(), fatto.testo],
            )
            .map_err(|e| AtlasError::Messaggio(format!("Errore indicizzazione fatto FTS5: {e}")))?;
        }

        tx.execute("DELETE FROM conversazione", [])
            .map_err(|e| AtlasError::Messaggio(format!("Errore pulizia conversazione SQLite: {e}")))?;
        for msg in &mem.conversazione {
            let msg_json = serde_json::to_string(msg)?;
            tx.execute(
                "INSERT INTO conversazione (json_data) VALUES (?1)",
                params![msg_json],
            )
            .map_err(|e| AtlasError::Messaggio(format!("Errore inserimento messaggio SQLite: {e}")))?;
        }

        tx.execute("DELETE FROM chat_salvate", [])
            .and_then(|_| tx.execute("DELETE FROM chat_fts", []))
            .map_err(|e| AtlasError::Messaggio(format!("Errore pulizia chat SQLite: {e}")))?;
        for chat in &mem.chat_salvate {
            let msg_json = serde_json::to_string(&chat.messaggi)?;
            let appunti_json = serde_json::to_string(&chat.appunti)?;
            tx.execute(
                "INSERT INTO chat_salvate (id, titolo, creata_il, aggiornata_il, messaggi_json, appunti_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![chat.id, chat.titolo, chat.creata_il, chat.aggiornata_il, msg_json, appunti_json],
            )
            .map_err(|e| AtlasError::Messaggio(format!("Errore salvataggio chat SQLite: {e}")))?;
            let content = chat_plain_content(&chat.messaggi, &chat.appunti);
            tx.execute(
                "INSERT INTO chat_fts (chat_id, titolo, contenuto) VALUES (?1, ?2, ?3)",
                params![chat.id, chat.titolo, content],
            )
            .map_err(|e| AtlasError::Messaggio(format!("Errore indicizzazione chat FTS5: {e}")))?;
        }

        if let Some(active_id) = mem.chat_attiva_id.as_deref() {
            set_meta_flag(&tx, "chat_attiva_id", active_id)?;
        } else {
            tx.execute("DELETE FROM kv_meta WHERE key = 'chat_attiva_id'", [])
                .map_err(|e| AtlasError::Messaggio(format!("Errore pulizia chat_attiva_id: {e}")))?;
        }
        if !mem.session_id.trim().is_empty() {
            set_meta_flag(&tx, "active_session_id", mem.session_id.trim())?;
        }
        if !mem.session_updated_at.trim().is_empty() {
            set_meta_flag(&tx, "active_session_updated_at", mem.session_updated_at.trim())?;
        } else {
            tx.execute(
                "DELETE FROM kv_meta WHERE key = 'active_session_updated_at'",
                [],
            )
            .map_err(|e| {
                AtlasError::Messaggio(format!("Errore pulizia active_session_updated_at: {e}"))
            })?;
        }
        set_meta_flag(&tx, "initialized", "1")?;
        set_meta_flag(&tx, "schema_version", &SCHEMA_VERSION.to_string())?;
        if let Some(m_flag) = migrated {
            set_meta_flag(&tx, "migrated_from_json", if m_flag { "1" } else { "0" })?;
        }

        tx.commit()
            .map_err(|e| AtlasError::Messaggio(format!("Errore commit SQLite: {e}")))?;
        Ok(())
    }

    /// Ricostruisce `MemoriaAtlas` leggendo le tabelle SQLite e reiniettando i segreti dal Vault.
    ///
    /// Le chiavi API non risiedono mai nel DB: vengono lette da `self.vault.load_secrets()` e
    /// applicate in memoria tramite `apply_to_impostazioni`.
    fn read_mem_from_db(&self, conn: &Connection) -> MemoriaAtlas {
        let mut imp = conn
            .query_row("SELECT json_data FROM impostazioni WHERE id = 1", [], |row| {
                row.get::<_, String>(0)
            })
            .optional()
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<Impostazioni>(&s).ok())
            .unwrap_or_default();

        // Applica sempre le chiavi dal Vault cifrato (mai dal DB SQLite)
        let secrets = self.vault.load_secrets();
        secrets.apply_to_impostazioni(&mut imp);

        let mut fatti = Vec::new();
        if let Ok(mut stmt) = conn.prepare("SELECT id, data, testo FROM fatti ORDER BY id ASC") {
            if let Ok(rows) = stmt.query_map([], |row| {
                Ok(FattoMemoria {
                    id: row.get::<_, i64>(0)?.max(0) as u64,
                    data: row.get(1)?,
                    testo: row.get(2)?,
                })
            }) {
                for r in rows.flatten() {
                    fatti.push(r);
                }
            }
        }

        let mut conversazione = Vec::new();
        if let Ok(mut stmt) = conn.prepare("SELECT json_data FROM conversazione ORDER BY seq ASC") {
            if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
                for raw_msg in rows.flatten() {
                    if let Ok(msg) = serde_json::from_str::<MessaggioChat>(&raw_msg) {
                        conversazione.push(msg);
                    }
                }
            }
        }

        let mut chat_salvate = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT id, titolo, creata_il, aggiornata_il, messaggi_json, appunti_json FROM chat_salvate ORDER BY aggiornata_il DESC",
        ) {
            if let Ok(rows) = stmt.query_map([], |row| {
                let id: String = row.get(0)?;
                let titolo: String = row.get(1)?;
                let creata_il: String = row.get(2)?;
                let aggiornata_il: String = row.get(3)?;
                let msg_json: String = row.get(4)?;
                let appunti_json: String = row.get(5)?;
                let messaggi = serde_json::from_str::<Vec<MessaggioChat>>(&msg_json).unwrap_or_default();
                let appunti = serde_json::from_str::<Vec<FattoMemoria>>(&appunti_json).unwrap_or_default();
                Ok(ChatSalvata {
                    id,
                    titolo,
                    creata_il,
                    aggiornata_il,
                    messaggi,
                    appunti,
                })
            }) {
                for c in rows.flatten() {
                    chat_salvate.push(c);
                }
            }
        }

        let chat_attiva_id = read_meta_flag(conn, "chat_attiva_id").filter(|s| !s.is_empty());
        let session_id = read_meta_flag(conn, "active_session_id")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_default();
        let session_updated_at = read_meta_flag(conn, "active_session_updated_at")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_default();
        let voce = Some(imp.voce.clone());

        Self::normalize(MemoriaAtlas {
            fatti,
            conversazione,
            chat_salvate,
            chat_attiva_id,
            session_id,
            session_updated_at,
            voce,
            impostazioni: imp,
        })
    }

    /// Salva le 4 chiavi API AI nel Vault preservando intatti i token OAuth, la passphrase
    /// E2EE, i segreti domotici, Telegram ed `extra_tokens` già presenti.
    fn save_secrets_preserving_oauth(&self, imp: &Impostazioni) {
        let mut secrets = self.vault.load_secrets();
        secrets.gemini_api_key = imp.gemini_api_key.trim().to_string();
        secrets.groq_api_key = imp.groq_api_key.trim().to_string();
        secrets.openai_api_key = imp.openai_api_key.trim().to_string();
        secrets.anthropic_api_key = imp.anthropic_api_key.trim().to_string();
        let _ = self.vault.save_secrets(&secrets);
    }

    /// Inizializza `atlas.db` al primo avvio ed esegue l'eventuale migrazione da `memoria_atlas.json`.
    ///
    /// - Se il DB è già inizializzato (`kv_meta.initialized == "1"`), si limita ad assicurare
    ///   che `device_id` e `active_session_id` siano valorizzati (upgrade da versioni precedenti).
    /// - Se il DB è nuovo ed esiste `memoria_atlas.json`, salva le chiavi nel Vault cifrato,
    ///   scrive i dati sanitizzati in SQLite, lascia una copia di sicurezza `.json.migrated`
    ///   priva di chiavi e rimuove il file JSON legacy in chiaro.
    fn ensure_initialized_and_migrated(&self) {
        let _guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let Ok(mut conn) = open_connection(&self.db_path) else {
            return;
        };
        let initialized = read_meta_flag(&conn, "initialized").as_deref() == Some("1");
        if initialized {
            // Backfill idempotente per installazioni create prima dell'introduzione del sync cross-device.
            if read_meta_flag(&conn, "device_id")
                .filter(|s| !s.trim().is_empty())
                .is_none()
            {
                let _ = conn.execute(
                    "INSERT OR REPLACE INTO kv_meta (key, value) VALUES ('device_id', ?1)",
                    params![Uuid::new_v4().to_string()],
                );
            }
            if read_meta_flag(&conn, "active_session_id")
                .filter(|s| !s.trim().is_empty())
                .is_none()
            {
                let seed_sid = read_meta_flag(&conn, "chat_attiva_id")
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| Uuid::new_v4().to_string());
                let _ = conn.execute(
                    "INSERT OR REPLACE INTO kv_meta (key, value) VALUES ('active_session_id', ?1)",
                    params![seed_sid],
                );
            }
            return;
        }

        let _ = conn.execute(
            "INSERT OR IGNORE INTO kv_meta (key, value) VALUES ('device_id', ?1)",
            params![Uuid::new_v4().to_string()],
        );

        if self.legacy_json_path.exists() {
            if let Ok(raw) = fs::read_to_string(&self.legacy_json_path) {
                if let Some(parsed) = parse_legacy_json(&raw) {
                    let norm = Self::normalize(parsed);
                    self.save_secrets_preserving_oauth(&norm.impostazioni);
                    if Self::write_mem_to_db(&mut conn, &norm, Some(true)).is_ok() {
                        // Scrive copia sanitizzata senza chiavi API e rimuove il JSON legacy in chiaro
                        let mut sanitized = norm.clone();
                        sanitized.impostazioni = sanitize_impostazioni_for_db(&sanitized.impostazioni);
                        if let Ok(clean_json) = serde_json::to_string_pretty(&sanitized) {
                            let backup_path = self.legacy_json_path.with_extension("json.migrated");
                            let _ = fs::write(backup_path, clean_json);
                        }
                        let _ = fs::remove_file(&self.legacy_json_path);
                        return;
                    }
                }
            }
        }

        let def = Self::normalize(MemoriaAtlas::default());
        let _ = Self::write_mem_to_db(&mut conn, &def, Some(false));
    }

    /// Costruisce l'impronta composita dei 4 file osservati per invalidare la cache in RAM.
    ///
    /// Includere anche `atlas.db-wal` è essenziale perché in modalità WAL le nuove transazioni
    /// possono aggiornare il file WAL prima che vengano riversate in `atlas.db` da un checkpoint.
    fn storage_stamp(&self) -> StorageStamp {
        [
            file_stamp(&self.db_path),
            file_stamp(&self.wal_path),
            file_stamp(self.vault.vault_path()),
            file_stamp(self.vault.device_key_path()),
        ]
    }

    /// Carica la memoria completa unendo SQLite e segreti dal Vault cifrato.
    ///
    /// Sfrutta la cache in memoria solo se `storage_stamp()` coincide esattamente con quello
    /// registrato all'ultima lettura/scrittura; qualsiasi modifica esterna su DB, WAL, `vault.enc`
    /// o `.atlas_device.key` forza automaticamente un ricaricamento pulito dal disco.
    pub fn carica(&self) -> MemoriaAtlas {
        let current_stamp = self.storage_stamp();
        {
            let cache_guard = match self.cache.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Some((cached_stamp, mem)) = cache_guard.as_ref() {
                if *cached_stamp == current_stamp {
                    return mem.clone();
                }
            }
        }

        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let mem = match open_connection(&self.db_path) {
            Ok(conn) => self.read_mem_from_db(&conn),
            Err(_) => MemoriaAtlas::default(),
        };
        let fresh_stamp = self.storage_stamp();
        let mut cache_guard = match self.cache.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *cache_guard = Some((fresh_stamp, mem.clone()));
        mem
    }

    /// Persiste le chiavi nel Vault cifrato, i dati in SQLite e aggiorna la cache con il nuovo stamp.
    ///
    /// - **Effetti collaterali**: acquisisce `db_lock`, scrive `vault.enc` (preservando i token
    ///   OAuth), esegue commit su `atlas.db` e ricalcola `storage_stamp()` dopo la scrittura.
    pub fn salva(&self, mem: MemoriaAtlas) {
        let norm = Self::normalize(mem);

        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        self.save_secrets_preserving_oauth(&norm.impostazioni);
        if let Ok(mut conn) = open_connection(&self.db_path) {
            let _ = Self::write_mem_to_db(&mut conn, &norm, None);
        }
        let stamp = self.storage_stamp();
        let mut cache_guard = match self.cache.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *cache_guard = Some((stamp, norm));
    }

    /// Restituisce le impostazioni correnti comprensive delle chiavi decifrate dal Vault.
    pub fn impostazioni(&self) -> Impostazioni {
        self.carica().impostazioni
    }

    /// Verifica se è configurata almeno una chiave AI cloud oppure un endpoint AI locale attivo.
    pub fn has_any_ai_backend(&self) -> bool {
        let imp = self.impostazioni();
        self.has_any_provider_key() || (imp.local_ai_enabled && !imp.local_ai_url.trim().is_empty())
    }

    /// Esegue una closure transazionale arbitraria su `atlas.db` mantenendo acquisito `db_lock`.
    ///
    /// Utile per i moduli esterni (es. indice documentale RAG) che condividono lo stesso file SQLite.
    pub fn with_db<F, T>(&self, f: F) -> AtlasResult<T>
    where
        F: FnOnce(&mut Connection) -> AtlasResult<T>,
    {
        let _guard = self.db_lock.lock().expect("db_lock");
        let mut conn = open_connection(&self.db_path)?;
        f(&mut conn)
    }

    /// Restituisce `true` se almeno uno dei provider AI cloud ha una chiave API valida.
    pub fn has_any_provider_key(&self) -> bool {
        let imp = self.impostazioni();
        let has_or = self
            .get_secret("openrouter_api_key")
            .is_some_and(|k| chiave_valida(&k));
        chiave_valida(&imp.gemini_api_key)
            || chiave_valida(&imp.groq_api_key)
            || chiave_valida(&imp.openai_api_key)
            || chiave_valida(&imp.anthropic_api_key)
            || has_or
    }

    /// Risolve la città meteo predefinita dando precedenza alla posizione manuale validata.
    pub fn citta_default(&self) -> String {
        let imp = self.impostazioni();
        if let Some(m) = valida_nodo_meteo(&imp.meteo) {
            if m.modo == "manuale" {
                if !m.nome.is_empty() {
                    return m.nome;
                }
                if !m.citta.is_empty() {
                    return m.citta;
                }
            }
        }
        if imp.citta_default.trim().is_empty() {
            DEFAULT_CITTA_METEO.to_string()
        } else {
            imp.citta_default
        }
    }

    /// Applica una patch JSON parziale alle impostazioni e la persiste su SQLite/Vault.
    ///
    /// - **Parametri**: `patch` — oggetto JSON contenente solo i campi da aggiornare.
    /// - **Ritorno**: `(impostazioni_aggiornate, keys_changed)`, dove `keys_changed` è `true`
    ///   quando cambiano chiavi API oppure configurazione del provider AI locale.
    pub fn aggiorna_impostazioni(&self, patch: &Value) -> (Impostazioni, bool) {
        let mut mem = self.carica();
        let imp = &mut mem.impostazioni;
        let mut keys_changed = false;

        if let Some(obj) = patch.as_object() {
            if let Some(v) = obj.get("voce").and_then(|v| v.as_str()) {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    imp.voce = normalize_voice_id(trimmed);
                    mem.voce = Some(imp.voce.clone());
                }
            }
            if let Some(v) = obj.get("voce_attiva").and_then(|v| v.as_bool()) {
                imp.voce_attiva = v;
            }
            if let Some(v) = obj.get("ragionamento_rapido").and_then(|v| v.as_bool()) {
                imp.ragionamento_rapido = v;
            }
            if let Some(v) = obj.get("hotkey_attiva").and_then(|v| v.as_bool()) {
                imp.hotkey_attiva = v;
            }
            if let Some(v) = obj.get("hotkey_combo").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() {
                    imp.hotkey_combo = v.trim().to_string();
                }
            }
            if let Some(v) = obj.get("modo_tema").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() {
                    imp.modo_tema = v.trim().to_string();
                }
            }
            if let Some(v) = obj.get("layout").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() {
                    imp.layout = v.trim().to_string();
                }
            }
            if let Some(v) = obj.get("colore").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() {
                    imp.colore = v.trim().to_string();
                }
            }
            if let Some(v) = obj.get("font").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() {
                    imp.font = v.trim().to_string();
                }
            }

            if let Some(v) = obj.get("ai_provider").and_then(|v| v.as_str()) {
                imp.ai_provider = v.trim().to_string();
            }
            if let Some(v) = obj.get("ai_model").and_then(|v| v.as_str()) {
                imp.ai_model = v.trim().to_string();
            }
            if let Some(v) = obj.get("gemini_model").and_then(|v| v.as_str()) {
                imp.gemini_model = v.trim().to_string();
            }
            if let Some(v) = obj.get("gemini_api_key").and_then(|v| v.as_str()) {
                imp.gemini_api_key = v.trim().to_string();
                keys_changed = true;
            }
            if let Some(v) = obj.get("groq_api_key").and_then(|v| v.as_str()) {
                imp.groq_api_key = v.trim().to_string();
                keys_changed = true;
            }
            if let Some(v) = obj.get("openai_api_key").and_then(|v| v.as_str()) {
                imp.openai_api_key = v.trim().to_string();
                keys_changed = true;
            }
            if let Some(v) = obj.get("anthropic_api_key").and_then(|v| v.as_str()) {
                imp.anthropic_api_key = v.trim().to_string();
                keys_changed = true;
            }
            if let Some(v) = obj.get("local_ai_enabled").and_then(|v| v.as_bool()) {
                if imp.local_ai_enabled != v {
                    imp.local_ai_enabled = v;
                    keys_changed = true;
                }
            }
            if let Some(v) = obj.get("local_ai_url").and_then(|v| v.as_str()) {
                let clean = v.trim().trim_end_matches('/').to_string();
                if imp.local_ai_url != clean {
                    imp.local_ai_url = clean;
                    keys_changed = true;
                }
            }
            if let Some(v) = obj.get("rag_auto_inject").and_then(|v| v.as_bool()) {
                imp.rag_auto_inject = v;
            }
            if let Some(v) = obj.get("nome_utente").and_then(|v| v.as_str()) {
                imp.nome_utente = v.trim().to_string();
            }
            if let Some(v) = obj.get("citta_default").and_then(|v| v.as_str()) {
                imp.citta_default = v.trim().to_string();
            }

            // Mantiene sincronizzati `ai_model` e il campo storico `gemini_model` per compatibilità UI.
            if obj.contains_key("ai_model") && (imp.ai_provider.is_empty() || imp.ai_provider == "gemini") {
                imp.gemini_model = imp.ai_model.clone();
            } else if obj.contains_key("gemini_model") && !obj.contains_key("ai_model") {
                imp.ai_provider = "gemini".to_string();
                imp.ai_model = imp.gemini_model.clone();
            }

            if let Some(meteo_obj) = obj.get("meteo").and_then(|v| v.as_object()) {
                if let Some(m) = meteo_obj.get("modo").and_then(|v| v.as_str()) {
                    imp.meteo.modo = if m == "manuale" {
                        "manuale".to_string()
                    } else {
                        "auto".to_string()
                    };
                }
                if let Some(c) = meteo_obj.get("citta").and_then(|v| v.as_str()) {
                    imp.meteo.citta = c.to_string();
                }
                if let Some(n) = meteo_obj.get("nome").and_then(|v| v.as_str()) {
                    imp.meteo.nome = n.to_string();
                }
                if let Some(lat_val) = meteo_obj.get("lat") {
                    imp.meteo.lat = lat_val.as_f64();
                }
                if let Some(lon_val) = meteo_obj.get("lon") {
                    imp.meteo.lon = lon_val.as_f64();
                }
            }
        }

        let res = imp.clone();
        self.salva(mem);
        (res, keys_changed)
    }

    // --- Annotazioni & Memoria ---

    /// Costruisce il payload leggero `MemoriaPayload` per l'UI (chat archiviate senza corpi completi).
    pub fn get_memory_payload(&self) -> MemoriaPayload {
        let mem = self.carica();
        let chats = mem
            .chat_salvate
            .iter()
            .map(|c| riassunto_chat(c, false))
            .collect();
        MemoriaPayload {
            fatti: mem.fatti,
            conversazione: mem.conversazione,
            chat_salvate: chats,
            chat_attiva_id: mem.chat_attiva_id,
            session_id: mem.session_id,
            session_updated_at: mem.session_updated_at,
        }
    }

    /// Aggiunge un nuovo appunto alla chat attiva e rimuove l'eventuale tombstone omonimo.
    ///
    /// Rimuovere il tombstone garantisce che un appunto reinserito intenzionalmente dall'utente
    /// non venga successivamente cancellato da un merge cloud con vecchi timestamp.
    pub fn aggiungi_fatto(&self, testo: &str) -> FattoMemoria {
        self.clear_deleted_fact(testo);
        let mut mem = self.carica();
        let max_id = mem.fatti.iter().map(|f| f.id).max().unwrap_or(0);
        let voce = FattoMemoria {
            id: max_id + 1,
            data: format_date_time_now(),
            testo: testo.trim().to_string(),
        };
        mem.fatti.push(voce.clone());
        Self::touch_active_session(&mut mem);
        Self::sync_attiva_se_presente(&mut mem);
        self.salva(mem);
        voce
    }

    /// Elimina un appunto per `fatto_id` e registra un tombstone per propagare la cancellazione nel sync.
    ///
    /// Restituisce `true` se l'appunto è stato trovato e rimosso, `false` altrimenti.
    pub fn elimina_fatto(&self, fatto_id: u64) -> bool {
        let mut mem = self.carica();
        let deleted_text = mem
            .fatti
            .iter()
            .find(|f| f.id == fatto_id)
            .map(|f| f.testo.clone());
        let prima = mem.fatti.len();
        mem.fatti.retain(|f| f.id != fatto_id);
        if mem.fatti.len() < prima {
            // Registra il testo normalizzato tra i tombstones così che vecchi snapshot cloud non lo resuscitino.
            if let Some(txt) = deleted_text {
                self.record_deleted_fact(&txt);
            }
            Self::touch_active_session(&mut mem);
            Self::sync_attiva_se_presente(&mut mem);
            self.salva(mem);
            true
        } else {
            false
        }
    }

    // --- Conversazione & Chat Salvate ---

    /// Aggiorna `session_updated_at` (e genera `session_id` se mancante) dopo una modifica alla sessione attiva.
    fn touch_active_session(mem: &mut MemoriaAtlas) {
        if mem.session_id.trim().is_empty() {
            mem.session_id = Uuid::new_v4().to_string();
        }
        mem.session_updated_at = format_utc_rfc3339_now();
    }

    /// Mantiene allineata in-place la voce corrispondente in `chat_salvate` se la chat attiva è già archiviata.
    fn sync_attiva_se_presente(mem: &mut MemoriaAtlas) {
        let Some(attiva_id) = mem.chat_attiva_id.as_deref() else {
            return;
        };
        if let Some(existing) = mem.chat_salvate.iter_mut().find(|c| c.id == attiva_id) {
            existing.messaggi = mem.conversazione.clone();
            existing.appunti = mem.fatti.clone();
            existing.aggiornata_il = format_iso_date_time_now();
        }
    }

    /// Svuota i messaggi della conversazione corrente e ruota `session_id` senza eliminare le chat archiviate.
    pub fn cancella_conversazione(&self) {
        let mut mem = self.carica();
        mem.conversazione.clear();
        mem.chat_attiva_id = None;
        mem.session_id = Uuid::new_v4().to_string();
        mem.session_updated_at.clear();
        self.salva(mem);
    }

    /// Tronca la conversazione attiva mantenendo solo i primi `keep_count` messaggi.
    pub fn tronca_conversazione(&self, keep_count: usize) {
        let mut mem = self.carica();
        mem.conversazione.truncate(keep_count);
        Self::touch_active_session(&mut mem);
        Self::sync_attiva_se_presente(&mut mem);
        self.salva(mem);
    }

    /// Archivia la conversazione corrente (con i suoi appunti) aggiornando la chat attiva se esiste
    /// oppure creando un nuovo record in testa a `chat_salvate`.
    fn salva_chat_corrente(mem: &mut MemoriaAtlas) -> Option<ChatSalvata> {
        if mem.conversazione.is_empty() && mem.fatti.is_empty() {
            return None;
        }
        let ora_str = format_iso_date_time_now();
        let copia = mem.conversazione.clone();
        let appunti_copia = mem.fatti.clone();
        if let Some(attiva_id) = mem.chat_attiva_id.clone() {
            if let Some(existing) = mem.chat_salvate.iter_mut().find(|c| c.id == attiva_id) {
                existing.messaggi = copia.clone();
                existing.appunti = appunti_copia.clone();
                existing.aggiornata_il = ora_str;
                if existing.titolo.trim().is_empty() {
                    existing.titolo = titolo_fallback(&copia, &appunti_copia);
                }
                return Some(existing.clone());
            }
        }

        // Riutilizza il `session_id` come ID chat quando non collisiona, facilitando il matching cross-device.
        let sid = mem.session_id.trim();
        let new_id = if !sid.is_empty() && !mem.chat_salvate.iter().any(|c| c.id == sid) {
            sid.to_string()
        } else {
            Uuid::new_v4().simple().to_string().chars().take(12).collect()
        };

        let nuova = ChatSalvata {
            id: new_id,
            titolo: titolo_fallback(&copia, &appunti_copia),
            creata_il: ora_str.clone(),
            aggiornata_il: ora_str,
            messaggi: copia,
            appunti: appunti_copia,
        };
        mem.chat_salvate.insert(0, nuova.clone());
        Some(nuova)
    }

    /// Salva o aggiorna la chat attiva su SQLite solo se contiene novità rispetto all'ultimo salvataggio.
    ///
    /// È idempotente: se la chat attiva ha già stesso titolo, messaggi e appunti restituisce `false`
    /// senza effettuare alcuna scrittura su disco.
    pub fn salva_chat_attiva(&self) -> bool {
        let mut mem = self.carica();
        if mem.conversazione.is_empty() && mem.fatti.is_empty() {
            return false;
        }
        // Confronto di uguaglianza strutturale per evitare scritture e timestamp ridondanti.
        if let Some(attiva_id) = mem.chat_attiva_id.as_deref() {
            if let Some(existing) = mem.chat_salvate.iter().find(|c| c.id == attiva_id) {
                if !existing.titolo.trim().is_empty()
                    && existing.messaggi.len() == mem.conversazione.len()
                    && existing.appunti.len() == mem.fatti.len()
                    && existing
                        .messaggi
                        .iter()
                        .zip(mem.conversazione.iter())
                        .all(|(a, b)| a.role == b.role && a.text == b.text)
                    && existing
                        .appunti
                        .iter()
                        .zip(mem.fatti.iter())
                        .all(|(a, b)| a.id == b.id && a.testo == b.testo)
                {
                    return false;
                }
            }
        }

        let Some(saved) = Self::salva_chat_corrente(&mut mem) else {
            return false;
        };
        mem.chat_attiva_id = Some(saved.id);
        self.salva(mem);
        true
    }

    /// Archivia lo stato corrente e crea una diramazione indipendente troncata ai primi `keep_count` messaggi.
    pub fn biforca_chat(&self, keep_count: usize) {
        let mut mem = self.carica();
        let conv = mem.conversazione.clone();
        Self::salva_chat_corrente(&mut mem);
        mem.conversazione = conv.into_iter().take(keep_count).collect();
        mem.chat_attiva_id = None;
        mem.session_id = Uuid::new_v4().to_string();
        mem.session_updated_at = if mem.conversazione.is_empty() && mem.fatti.is_empty() {
            String::new()
        } else {
            format_utc_rfc3339_now()
        };
        self.salva(mem);
    }

    /// Salva l'eventuale chat corrente (con relativi appunti) e azzera la sessione attiva per iniziarne una nuova.
    pub fn nuova_chat(&self) -> NewChatResponse {
        let mut mem = self.carica();
        let salvata = Self::salva_chat_corrente(&mut mem);
        if salvata.is_none()
            && mem.conversazione.is_empty()
            && mem.fatti.is_empty()
            && mem.chat_attiva_id.is_none()
        {
            return NewChatResponse {
                ok: true,
                salvata: None,
            };
        }
        mem.conversazione.clear();
        mem.fatti.clear();
        mem.chat_attiva_id = None;
        mem.session_id = Uuid::new_v4().to_string();
        mem.session_updated_at.clear();
        self.salva(mem);
        NewChatResponse {
            ok: true,
            salvata: salvata.map(|c| riassunto_chat(&c, false)),
        }
    }

    /// Restituisce la lista ordinata (dalla più recente) delle chat archiviate senza i corpi messaggi.
    pub fn ottieni_chat_salvate(&self) -> SavedChatsResponse {
        let mem = self.carica();
        let mut chats = mem.chat_salvate.clone();
        chats.sort_by(|a, b| b.aggiornata_il.cmp(&a.aggiornata_il));
        SavedChatsResponse {
            chats: chats.iter().map(|c| riassunto_chat(c, false)).collect(),
            active_id: mem.chat_attiva_id,
        }
    }

    /// Apre una chat archiviata salvando prima l'eventuale chat attiva precedente e ripristinando messaggi e appunti.
    pub fn apri_chat_salvata(&self, chat_id: &str) -> OpenSavedChatResponse {
        let mut mem = self.carica();
        let target = mem.chat_salvate.iter().find(|c| c.id == chat_id).cloned();
        let Some(chat) = target else {
            return OpenSavedChatResponse {
                ok: false,
                chat: None,
            };
        };

        if mem.chat_attiva_id.as_deref() != Some(chat_id) {
            Self::salva_chat_corrente(&mut mem);
            mem.conversazione = chat.messaggi.clone();
            mem.fatti = chat.appunti.clone();
            mem.chat_attiva_id = Some(chat.id.clone());
            mem.session_id = chat.id.clone();
            mem.session_updated_at = format_utc_rfc3339_now();
            self.salva(mem);
        }

        OpenSavedChatResponse {
            ok: true,
            chat: Some(riassunto_chat(&chat, true)),
        }
    }

    /// Elimina una chat dall'archivio e registra il relativo tombstone in `kv_meta`.
    ///
    /// Se era la chat attiva, azzera `chat_attiva_id` lasciando intatta la vista in memoria.
    pub fn elimina_chat_salvata(&self, chat_id: &str) -> bool {
        let mut mem = self.carica();
        let prima = mem.chat_salvate.len();
        mem.chat_salvate.retain(|c| c.id != chat_id);
        if mem.chat_salvate.len() < prima {
            // Il tombstone evita che un successivo sync cloud ripristini la chat eliminata.
            self.record_deleted_chat(chat_id);
            if mem.chat_attiva_id.as_deref() == Some(chat_id) {
                mem.chat_attiva_id = None;
            }
            self.salva(mem);
            true
        } else {
            false
        }
    }

    /// Appende un turno utente/modello alla conversazione attiva (tetto massimo di 60 messaggi).
    pub fn registra_turno_chat(&self, user_msg: &str, model_reply: &str) {
        self.registra_turno_chat_con_stadio(user_msg, model_reply, None, None);
    }

    /// Appende un turno utente/modello registrando opzionalmente lo stadio/provider AI utilizzato (Fase 21).
    ///
    /// Mantiene una finestra scorrevole di al più 60 messaggi per contenere dimensione DB e contesto LLM.
    pub fn registra_turno_chat_con_stadio(
        &self,
        user_msg: &str,
        model_reply: &str,
        ai_stage: Option<String>,
        ai_provider_label: Option<String>,
    ) {
        let mut mem = self.carica();
        let ora = format_time_now();
        mem.conversazione.push(MessaggioChat {
            id: None,
            role: "user".to_string(),
            text: user_msg.to_string(),
            time: ora.clone(),
            fonti: None,
            is_system: None,
            ai_stage: None,
            ai_provider_label: None,
        });
        mem.conversazione.push(MessaggioChat {
            id: None,
            role: "model".to_string(),
            text: model_reply.to_string(),
            time: ora,
            fonti: None,
            is_system: None,
            ai_stage,
            ai_provider_label,
        });
        // Finestra scorrevole: scarta i messaggi più vecchi oltre la soglia di 60 elementi.
        if mem.conversazione.len() > 60 {
            let drain_len = mem.conversazione.len() - 60;
            mem.conversazione.drain(0..drain_len);
        }
        Self::touch_active_session(&mut mem);
        Self::sync_attiva_se_presente(&mut mem);
        self.salva(mem);
    }

    // --- Diagnostica Storage, Ricerca FTS5 & Backup Cifrato ---

    /// Restituisce lo stato diagnostico dell'archivio SQLite, del Vault cifrato e della migrazione legacy.
    pub fn storage_status(&self) -> StorageStatus {
        let mem = self.carica();
        let secrets = self.vault.load_secrets();
        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let migrated = open_connection(&self.db_path)
            .ok()
            .and_then(|conn| read_meta_flag(&conn, "migrated_from_json"))
            .as_deref()
            == Some("1");

        StorageStatus {
            engine: "SQLite (WAL + FTS5)".to_string(),
            db_file: self
                .db_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("atlas.db")
                .to_string(),
            vault_backend: self.vault.backend_label(),
            encrypted_vault: self.vault.exists() || secrets.count_configured_keys() > 0,
            migrated_from_json: migrated,
            facts_count: mem.fatti.len(),
            saved_chats_count: mem.chat_salvate.len(),
            protected_keys_count: secrets.count_configured_keys(),
            schema_version: SCHEMA_VERSION,
        }
    }

    /// Esegue ricerca full-text FTS5 (ordinata per rilevanza `bm25`) su annotazioni e chat salvate.
    ///
    /// Se FTS5 non restituisce risultati (es. sottostringa parziale interna a una parola o caratteri
    /// speciali), ricade automaticamente su una query SQL `LIKE` con escaping di `%` e `_`.
    /// Il limite viene vincolato nell'intervallo `[1, 50]`.
    pub fn search_memory(&self, query: &str, limit: usize) -> MemorySearchResult {
        let clean_q = query.trim().to_string();
        let max_hits = limit.clamp(1, 50);
        if clean_q.is_empty() {
            return MemorySearchResult {
                query: clean_q,
                hits: Vec::new(),
            };
        }

        let _ = self.carica();
        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let Ok(conn) = open_connection(&self.db_path) else {
            return MemorySearchResult {
                query: clean_q,
                hits: Vec::new(),
            };
        };

        let mut hits = Vec::new();
        let fts_expr = build_fts_query(&clean_q);

        // 1. Ricerca annotazioni attive tramite indice virtuale `fatti_fts` (ranking BM25).
        let mut fact_found = false;
        if let Some(ref expr) = fts_expr {
            if let Ok(mut stmt) = conn.prepare(
                "SELECT f.id, f.data, f.testo FROM fatti_fts JOIN fatti f ON f.id = CAST(fatti_fts.fatto_id AS INTEGER) WHERE fatti_fts MATCH ?1 ORDER BY bm25(fatti_fts) LIMIT ?2",
            ) {
                if let Ok(rows) = stmt.query_map(params![expr, max_hits as i64], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                }) {
                    for (id, data, testo) in rows.flatten() {
                        fact_found = true;
                        hits.push(MemorySearchHit {
                            kind: "fact".to_string(),
                            id: id.to_string(),
                            title: "Appunto".to_string(),
                            snippet: make_snippet(&testo, &clean_q, 140),
                            date: data,
                        });
                    }
                }
            }
        }
        // Fallback LIKE per sottostringhe interne non coperte dal matching per prefisso FTS5.
        if !fact_found {
            let like_pat = format!("%{}%", clean_q.replace('%', "\\%").replace('_', "\\_"));
            if let Ok(mut stmt) = conn.prepare(
                "SELECT id, data, testo FROM fatti WHERE testo LIKE ?1 ESCAPE '\\' ORDER BY id DESC LIMIT ?2",
            ) {
                if let Ok(rows) = stmt.query_map(params![like_pat, max_hits as i64], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                }) {
                    for (id, data, testo) in rows.flatten() {
                        hits.push(MemorySearchHit {
                            kind: "fact".to_string(),
                            id: id.to_string(),
                            title: "Appunto".to_string(),
                            snippet: make_snippet(&testo, &clean_q, 140),
                            date: data,
                        });
                    }
                }
            }
        }

        // 2. Ricerca chat salvate (titolo, messaggi e appunti archiviati) tramite `chat_fts`.
        let remaining = max_hits.saturating_sub(hits.len());
        if remaining > 0 {
            let mut chat_found = false;
            if let Some(ref expr) = fts_expr {
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT c.id, c.titolo, c.aggiornata_il, chat_fts.contenuto FROM chat_fts JOIN chat_salvate c ON c.id = chat_fts.chat_id WHERE chat_fts MATCH ?1 ORDER BY bm25(chat_fts) LIMIT ?2",
                ) {
                    if let Ok(rows) = stmt.query_map(params![expr, remaining as i64], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                        ))
                    }) {
                        for (id, titolo, data, contenuto) in rows.flatten() {
                            chat_found = true;
                            hits.push(MemorySearchHit {
                                kind: "chat".to_string(),
                                id,
                                title: titolo,
                                snippet: make_snippet(&contenuto, &clean_q, 140),
                                date: data,
                            });
                        }
                    }
                }
            }
            // Fallback LIKE sull'intero contenuto testuale e JSON di chat archiviate.
            if !chat_found {
                let like_pat = format!("%{}%", clean_q.replace('%', "\\%").replace('_', "\\_"));
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT id, titolo, aggiornata_il, messaggi_json, appunti_json FROM chat_salvate WHERE titolo LIKE ?1 ESCAPE '\\' OR messaggi_json LIKE ?1 ESCAPE '\\' OR appunti_json LIKE ?1 ESCAPE '\\' ORDER BY aggiornata_il DESC LIMIT ?2",
                ) {
                    if let Ok(rows) = stmt.query_map(params![like_pat, remaining as i64], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, String>(4)?,
                        ))
                    }) {
                        for (id, titolo, data, msg_json, appunti_json) in rows.flatten() {
                            let msgs = serde_json::from_str::<Vec<MessaggioChat>>(&msg_json).unwrap_or_default();
                            let appunti = serde_json::from_str::<Vec<FattoMemoria>>(&appunti_json).unwrap_or_default();
                            let plain = chat_plain_content(&msgs, &appunti);
                            hits.push(MemorySearchHit {
                                kind: "chat".to_string(),
                                id,
                                title: titolo,
                                snippet: make_snippet(&plain, &clean_q, 140),
                                date: data,
                            });
                        }
                    }
                }
            }
        }

        hits.truncate(max_hits);
        MemorySearchResult {
            query: clean_q,
            hits,
        }
    }

    /// Esporta annotazioni, chat salvate, preferenze sanitizzate (e chiavi se cifrato) in `.atlasbak`.
    pub fn export_backup(
        &self,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<BackupExportResponse> {
        let active_session = self.build_local_active_session("desktop", "");
        self.export_backup_with_session(passphrase, include_keys, active_session.as_ref())
    }

    /// Esporta `.atlasbak` includendo uno snapshot `active_session` esplicito (anti-clobbering).
    ///
    /// - **Parametri**:
    ///   - `passphrase`: se valorizzata abilita cifratura E2EE PBKDF2-HMAC-SHA256 + AES-256-GCM.
    ///   - `include_keys`: se `true` inserisce in `payload["chiavi"]` le 4 chiavi AI principali,
    ///     i token hub HA/Hue, le credenziali app OAuth BYO (`google_client_id`, `google_client_secret`,
    ///     `microsoft_client_id`), i token connettori domotica/MQTT (`smarthome_extra_tokens`) e le
    ///     chiavi AI extra (`extra_ai_tokens`: OpenRouter, Mistral, GitHub Models PAT).
    ///     I `refresh_token` OAuth, la `cloud_sync_passphrase` e i PIN Mesh (`mesh_pin:*`) restano
    ///     **sempre** esclusi per motivi di sicurezza.
    ///   - `active_session`: snapshot esplicito scelto dal chiamante (es. quello remoto se più recente).
    /// - **Contenuto tombstones**: allega sempre `deleted_chats` e `deleted_facts` per propagare le cancellazioni.
    /// - **Contenuto domotica**: allega sempre la sezione non sensibile `smarthome` (config, dispositivi,
    ///   scene, alias, `connectors_meta` con `updated_at` e `mqtt_config`).
    pub fn export_backup_with_session(
        &self,
        passphrase: Option<&str>,
        include_keys: bool,
        active_session: Option<&ActiveSessionSnapshot>,
    ) -> AtlasResult<BackupExportResponse> {
        let mem = self.carica();
        let clean_imp = sanitize_impostazioni_for_db(&mem.impostazioni);
        let mut payload = json!({
            "version": 1,
            "exported_at": Local::now().to_rfc3339(),
            "fatti": mem.fatti,
            "chat_salvate": mem.chat_salvate,
            "impostazioni": clean_imp,
            "deleted_chats": self.load_tombstone_map(META_DELETED_CHATS),
            "deleted_facts": self.load_tombstone_map(META_DELETED_FACTS),
        });

        // Include tutti i dati non sensibili di domotica/connettori/alias per sync multipiattaforma
        // (Google Drive E2EE, OneDrive E2EE, ATLAS Mesh LAN e backup locale `.atlasbak`).
        let mut sh_obj = serde_json::Map::new();
        for (field, key) in [
            ("config", "smarthome_config_v1"),
            ("devices", "smarthome_custom_devices_v1"),
            ("scenes", "smarthome_scenes_v1"),
            ("aliases", "smarthome_device_aliases_v1"),
            ("connectors_meta", "smarthome_connectors_meta_v1"),
            ("mqtt_config", "mqtt_config_v1"),
        ] {
            if let Some(raw) = self.get_meta_value(key) {
                if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                    sh_obj.insert(field.to_string(), val);
                }
            }
        }
        if !sh_obj.is_empty() {
            payload["smarthome"] = Value::Object(sh_obj);
        }

        if let Some(sess) = active_session {
            payload["active_session"] = serde_json::to_value(sess)?;
        }

        if include_keys {
            let secrets = self.vault.load_secrets();
            // Esporta i soli segreti domotici (connettori + MQTT) e le chiavi AI extra
            // (OpenRouter, Mistral, GitHub Models PAT) esclusivamente con `include_keys == true`
            // (protetto da passphrase E2EE >= 8 caratteri). I refresh token OAuth, i PIN Mesh
            // e la passphrase cloud restano SEMPRE strettamente locali al dispositivo.
            let mut sh_extra = serde_json::Map::new();
            let mut ai_extra = serde_json::Map::new();
            for (k, v) in &secrets.extra_tokens {
                if v.trim().is_empty() {
                    continue;
                }
                if is_syncable_smarthome_token(k) {
                    sh_extra.insert(k.clone(), Value::String(v.clone()));
                } else if is_syncable_extra_ai_token(k) {
                    ai_extra.insert(k.clone(), Value::String(v.clone()));
                }
            }
            payload["chiavi"] = json!({
                "gemini_api_key": secrets.gemini_api_key,
                "groq_api_key": secrets.groq_api_key,
                "openai_api_key": secrets.openai_api_key,
                "anthropic_api_key": secrets.anthropic_api_key,
                "home_assistant_token": secrets.home_assistant_token,
                "hue_api_key": secrets.hue_api_key,
                "google_client_id": secrets.google_client_id,
                "google_client_secret": secrets.google_client_secret,
                "microsoft_client_id": secrets.microsoft_client_id,
                "smarthome_extra_tokens": sh_extra,
                "extra_ai_tokens": ai_extra,
            });
        }

        let content = seal_backup_payload(&payload, passphrase, include_keys)?;
        let encrypted = passphrase.map(str::trim).map(|s| !s.is_empty()).unwrap_or(false);
        let date_tag = Local::now().format("%Y-%m-%d").to_string();

        Ok(BackupExportResponse {
            ok: true,
            filename: format!("atlas-backup-{date_tag}.atlasbak"),
            content,
            encrypted,
            includes_keys: include_keys,
        })
    }

    /// Ripristina un backup `.atlasbak` in modalità `merge` (predefinita) o `replace`.
    pub fn import_backup(
        &self,
        raw_content: &str,
        passphrase: Option<&str>,
        mode: &str,
    ) -> AtlasResult<BackupImportResponse> {
        let (res, _) = self.import_backup_with_session(raw_content, passphrase, mode, false)?;
        Ok(res)
    }

    /// Ripristina `.atlasbak` gestendo merge/replace, tombstones ed estrazione di `active_session` per handoff.
    ///
    /// - **Modalità `"replace"`**: sostituisce interamente appunti e chat salvate, azzera la
    ///   conversazione corrente e preserva le vecchie chiavi AI se il pacchetto non ne include di nuove.
    /// - **Modalità `"merge"`**:
    ///   1. Unisce le mappe tombstones `deleted_chats` e `deleted_facts` mantenendo il timestamp UTC più recente.
    ///   2. Rimuove immediatamente le chat e gli appunti colpiti da tombstone.
    ///   3. In caso di cloud sync (`from_cloud_sync == true`), unisce gli appunti remoti nella sessione
    ///      attiva solo se provengono da un altro dispositivo sulla stessa `session_id` (evita fughe tra chat).
    ///   4. Per ogni chat salvata non eliminata, inserisce se nuova o sostituisce se ha `aggiornata_il` più recente.
    /// - **Ritorno**: `(statistiche_importazione, active_session_remota_opzionale)`.
    pub fn import_backup_with_session(
        &self,
        raw_content: &str,
        passphrase: Option<&str>,
        mode: &str,
        from_cloud_sync: bool,
    ) -> AtlasResult<(BackupImportResponse, Option<ActiveSessionSnapshot>)> {
        let (payload, _envelope_has_keys) = open_backup_payload(raw_content, passphrase)?;
        let norm_mode = if mode.trim().eq_ignore_ascii_case("replace") {
            "replace"
        } else {
            "merge"
        };

        let incoming_facts: Vec<FattoMemoria> = payload
            .get("fatti")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let incoming_chats: Vec<ChatSalvata> = payload
            .get("chat_salvate")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let incoming_imp: Option<Impostazioni> = payload
            .get("impostazioni")
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        let incoming_keys = payload.get("chiavi").and_then(|v| v.as_object());
        let incoming_session: Option<ActiveSessionSnapshot> = payload
            .get("active_session")
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        let incoming_deleted_chats: HashMap<String, String> = payload
            .get("deleted_chats")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let incoming_deleted_facts: HashMap<String, String> = payload
            .get("deleted_facts")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();

        let mut mem = self.carica();
        let mut facts_imported = 0usize;
        let mut chats_imported = 0usize;
        let mut keys_imported = 0usize;

        if norm_mode == "replace" {
            // Sostituzione integrale dell'archivio locale rinumerando gli ID degli appunti da 1.
            mem.fatti = incoming_facts
                .into_iter()
                .enumerate()
                .map(|(idx, mut f)| {
                    f.id = (idx + 1) as u64;
                    f
                })
                .collect();
            facts_imported = mem.fatti.len();

            mem.chat_salvate = incoming_chats;
            chats_imported = mem.chat_salvate.len();
            mem.conversazione.clear();
            mem.chat_attiva_id = None;

            if let Some(imp_new) = incoming_imp {
                // Non azzera mai le chiavi AI locali se il backup in modalità replace ne è privo.
                let old_keys = VaultSecrets::from_impostazioni(&mem.impostazioni);
                mem.impostazioni = imp_new;
                old_keys.apply_to_impostazioni(&mut mem.impostazioni);
            }
        } else {
            // 1. Merge dei tombstones delle chat salvate (vince il timestamp UTC più recente).
            let mut merged_deleted_chats = self.load_tombstone_map(META_DELETED_CHATS);
            for (cid, ts) in &incoming_deleted_chats {
                let clean_cid = cid.trim();
                if clean_cid.is_empty() {
                    continue;
                }
                let replace_ts = merged_deleted_chats
                    .get(clean_cid)
                    .map(|cur| ts.trim() > cur.trim())
                    .unwrap_or(true);
                if replace_ts {
                    merged_deleted_chats.insert(clean_cid.to_string(), ts.trim().to_string());
                }
            }
            if !merged_deleted_chats.is_empty() {
                self.save_tombstone_map(META_DELETED_CHATS, &merged_deleted_chats);
                mem.chat_salvate
                    .retain(|c| !merged_deleted_chats.contains_key(c.id.trim()));
                if let Some(attiva_id) = mem.chat_attiva_id.as_deref() {
                    if merged_deleted_chats.contains_key(attiva_id.trim()) {
                        mem.chat_attiva_id = None;
                    }
                }
            }

            // 2. Merge dei tombstones degli appunti (chiave normalizzata lowercase per evitare duplicati).
            let mut merged_deleted_facts = self.load_tombstone_map(META_DELETED_FACTS);
            for (ftext, ts) in &incoming_deleted_facts {
                let norm_ftext = ftext.trim().to_lowercase();
                if norm_ftext.is_empty() {
                    continue;
                }
                let replace_ts = merged_deleted_facts
                    .get(&norm_ftext)
                    .map(|cur| ts.trim() > cur.trim())
                    .unwrap_or(true);
                if replace_ts {
                    merged_deleted_facts.insert(norm_ftext, ts.trim().to_string());
                }
            }
            if !merged_deleted_facts.is_empty() {
                self.save_tombstone_map(META_DELETED_FACTS, &merged_deleted_facts);
            }
            if !incoming_deleted_facts.is_empty() {
                mem.fatti.retain(|f| {
                    let norm = f.testo.trim().to_lowercase();
                    !incoming_deleted_facts.keys().any(|k| k.trim().eq_ignore_ascii_case(&norm))
                });
            }

            // 3. Guardia anti-contaminazione degli appunti attivi durante il sync cloud:
            //    evita che appunti di una vecchia sessione (stesso device o altra chat) rientrino nella chat corrente.
            let local_device_id = self.get_or_create_device_id();
            let should_merge_active_facts = if !from_cloud_sync {
                true
            } else {
                match &incoming_session {
                    None => true,
                    Some(rem) => {
                        rem.device_id.trim() != local_device_id.trim()
                            && rem.session_id.trim() == mem.session_id.trim()
                    }
                }
            };

            if should_merge_active_facts {
                let mut existing_texts: HashSet<String> =
                    mem.fatti.iter().map(|f| f.testo.trim().to_lowercase()).collect();
                let mut next_id = mem.fatti.iter().map(|f| f.id).max().unwrap_or(0);
                for mut f in incoming_facts {
                    let clean = f.testo.trim().to_string();
                    let low = clean.to_lowercase();
                    if clean.is_empty()
                        || merged_deleted_facts.contains_key(&low)
                        || !existing_texts.insert(low)
                    {
                        continue;
                    }
                    next_id += 1;
                    f.id = next_id;
                    f.testo = clean;
                    mem.fatti.push(f);
                    facts_imported += 1;
                }
            }

            // 4. Merge delle chat salvate saltando quelle presenti nei tombstones (vince `aggiornata_il` più recente).
            for chat in incoming_chats {
                if merged_deleted_chats.contains_key(chat.id.trim()) {
                    continue;
                }
                if let Some(pos) = mem.chat_salvate.iter().position(|c| c.id == chat.id) {
                    if chat.aggiornata_il > mem.chat_salvate[pos].aggiornata_il {
                        mem.chat_salvate[pos] = chat;
                        chats_imported += 1;
                    }
                } else {
                    mem.chat_salvate.push(chat);
                    chats_imported += 1;
                }
            }
            mem.chat_salvate
                .sort_by(|a, b| b.aggiornata_il.cmp(&a.aggiornata_il));
        }

        // Applicazione selettiva delle chiavi API e dei segreti domotici cifrati nello snapshot.
        if let Some(kobj) = incoming_keys {
            let apply_key = |field: &str, target: &mut String, count: &mut usize| {
                if let Some(val) = kobj.get(field).and_then(|v| v.as_str()) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() && (norm_mode == "replace" || target.trim() != trimmed) {
                        *target = trimmed.to_string();
                        *count += 1;
                    }
                }
            };
            apply_key("gemini_api_key", &mut mem.impostazioni.gemini_api_key, &mut keys_imported);
            apply_key("groq_api_key", &mut mem.impostazioni.groq_api_key, &mut keys_imported);
            apply_key("openai_api_key", &mut mem.impostazioni.openai_api_key, &mut keys_imported);
            apply_key("anthropic_api_key", &mut mem.impostazioni.anthropic_api_key, &mut keys_imported);

            // Ripristina/fonde i token domotici (Home Assistant, Hue, MQTT e connettori `smarthome_conn:*`),
            // le chiavi AI extra (OpenRouter, Mistral, GitHub Models PAT) e le credenziali app OAuth BYO.
            let mut secrets = self.vault.load_secrets();
            let mut vault_changed = false;
            for (field, dest) in [
                ("home_assistant_token", &mut secrets.home_assistant_token),
                ("hue_api_key", &mut secrets.hue_api_key),
            ] {
                if let Some(val) = kobj.get(field).and_then(|v| v.as_str()) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() && (norm_mode == "replace" || dest.trim() != trimmed) {
                        *dest = trimmed.to_string();
                        keys_imported += 1;
                        vault_changed = true;
                    }
                }
            }

            // Credenziali OAuth BYO Google (Client ID + Secret): in modalità `merge` non
            // sovrascriviamo mai il Client ID built-in di un account Google già collegato
            // localmente (il refresh_token è legato al client_id che lo ha emesso).
            let inc_g_id = kobj
                .get("google_client_id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            let inc_g_sec = kobj
                .get("google_client_secret")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            let local_g_id = secrets.google_client_id.trim().to_string();
            let can_apply_google_oauth = norm_mode == "replace"
                || (!inc_g_id.is_empty()
                    && (local_g_id == inc_g_id
                        || (local_g_id.is_empty()
                            && secrets.google_refresh_token.trim().is_empty())));
            if can_apply_google_oauth {
                if !inc_g_id.is_empty() && (norm_mode == "replace" || local_g_id != inc_g_id) {
                    secrets.google_client_id = inc_g_id.to_string();
                    keys_imported += 1;
                    vault_changed = true;
                }
                if !inc_g_sec.is_empty()
                    && (norm_mode == "replace" || secrets.google_client_secret.trim() != inc_g_sec)
                {
                    secrets.google_client_secret = inc_g_sec.to_string();
                    keys_imported += 1;
                    vault_changed = true;
                }
            }

            // Application (Client) ID OAuth BYO Microsoft: stessa guardia anti-rottura del refresh token.
            let inc_ms_id = kobj
                .get("microsoft_client_id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            let local_ms_id = secrets.microsoft_client_id.trim().to_string();
            let can_apply_ms_oauth = norm_mode == "replace"
                || (!inc_ms_id.is_empty()
                    && (local_ms_id == inc_ms_id
                        || (local_ms_id.is_empty()
                            && secrets.microsoft_refresh_token.trim().is_empty())));
            if can_apply_ms_oauth
                && !inc_ms_id.is_empty()
                && (norm_mode == "replace" || local_ms_id != inc_ms_id)
            {
                secrets.microsoft_client_id = inc_ms_id.to_string();
                keys_imported += 1;
                vault_changed = true;
            }

            // Token domotici (`smarthome_conn:*` + `mqtt_password`) — compatibile con vecchi backup.
            if let Some(extra_obj) = kobj.get("smarthome_extra_tokens").and_then(|v| v.as_object()) {
                for (k, v) in extra_obj {
                    if !is_syncable_smarthome_token(k) {
                        continue;
                    }
                    if let Some(raw_val) = v.as_str() {
                        let trimmed = raw_val.trim();
                        if !trimmed.is_empty() {
                            let same = secrets.extra_tokens.get(k).map(|s| s.trim()) == Some(trimmed);
                            if norm_mode == "replace" || !same {
                                secrets.extra_tokens.insert(k.clone(), trimmed.to_string());
                                keys_imported += 1;
                                vault_changed = true;
                            }
                        }
                    }
                }
            }

            // Chiavi AI extra (`openrouter_api_key`, `mistral_api_key`, `github_models_api_key` PAT).
            if let Some(extra_ai) = kobj.get("extra_ai_tokens").and_then(|v| v.as_object()) {
                for (k, v) in extra_ai {
                    if !is_syncable_extra_ai_token(k) {
                        continue;
                    }
                    if let Some(raw_val) = v.as_str() {
                        let trimmed = raw_val.trim();
                        if !trimmed.is_empty() {
                            let same = secrets.extra_tokens.get(k).map(|s| s.trim()) == Some(trimmed);
                            if norm_mode == "replace" || !same {
                                secrets.extra_tokens.insert(k.clone(), trimmed.to_string());
                                keys_imported += 1;
                                vault_changed = true;
                            }
                        }
                    }
                }
            }

            if vault_changed {
                let _ = self.vault.save_secrets(&secrets);
            }
        }

        // Ripristina/fonde tutti i dispositivi domotici gestiti, scene, alias e metadati connettori.
        if let Some(sh_obj) = payload.get("smarthome").and_then(|v| v.as_object()) {
            self.merge_smarthome_backup_section(sh_obj, norm_mode);
        }

        self.salva(mem);

        Ok((
            BackupImportResponse {
                ok: true,
                mode: norm_mode.to_string(),
                facts_imported,
                chats_imported,
                keys_imported,
            },
            incoming_session,
        ))
    }

    /// Ripristina o esegue il merge della sezione `smarthome` proveniente da backup `.atlasbak`,
    /// Cloud Sync E2EE (Google Drive / OneDrive) oppure ATLAS Mesh P2P LAN.
    ///
    /// - **`replace`:** sovrascrive integralmente configurazioni, dispositivi, scene, alias e connettori.
    /// - **`merge`:** fonde dispositivi e scene per `id` (vince `updated_at` più recente), unisce
    ///   gli alias personalizzati (nome/stanza), aggiorna `connectors_meta` scegliendo l'elemento più
    ///   recente (`last_sync`) e applica `config` / `mqtt_config` se assenti o vuoti localmente.
    fn merge_smarthome_backup_section(
        &self,
        sh_obj: &serde_json::Map<String, Value>,
        norm_mode: &str,
    ) {
        if norm_mode == "replace" {
            for (field, key) in [
                ("config", "smarthome_config_v1"),
                ("devices", "smarthome_custom_devices_v1"),
                ("scenes", "smarthome_scenes_v1"),
                ("aliases", "smarthome_device_aliases_v1"),
                ("connectors_meta", "smarthome_connectors_meta_v1"),
                ("mqtt_config", "mqtt_config_v1"),
            ] {
                if let Some(val) = sh_obj.get(field) {
                    if let Ok(raw) = serde_json::to_string(val) {
                        let _ = self.set_meta_value(key, &raw);
                    }
                }
            }
            return;
        }

        // 1. Dispositivi: merge per `id` privilegiando `updated_at` più recente.
        if let Some(inc_arr) = sh_obj.get("devices").and_then(|v| v.as_array()) {
            let mut local: Vec<Value> = self
                .get_meta_value("smarthome_custom_devices_v1")
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default();
            for inc in inc_arr {
                let Some(id) = inc.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
                else {
                    continue;
                };
                if let Some(pos) = local
                    .iter()
                    .position(|x| x.get("id").and_then(|v| v.as_str()) == Some(id))
                {
                    let inc_ts = inc.get("updated_at").and_then(|v| v.as_str()).unwrap_or("");
                    let loc_ts = local[pos]
                        .get("updated_at")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if inc_ts >= loc_ts {
                        local[pos] = inc.clone();
                    }
                } else {
                    local.push(inc.clone());
                }
            }
            if let Ok(raw) = serde_json::to_string(&local) {
                let _ = self.set_meta_value("smarthome_custom_devices_v1", &raw);
            }
        }

        // 2. Scene multi-step: merge per `id` privilegiando `updated_at` più recente.
        if let Some(inc_arr) = sh_obj.get("scenes").and_then(|v| v.as_array()) {
            let mut local: Vec<Value> = self
                .get_meta_value("smarthome_scenes_v1")
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default();
            for inc in inc_arr {
                let Some(id) = inc.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
                else {
                    continue;
                };
                if let Some(pos) = local
                    .iter()
                    .position(|x| x.get("id").and_then(|v| v.as_str()) == Some(id))
                {
                    let inc_ts = inc.get("updated_at").and_then(|v| v.as_str()).unwrap_or("");
                    let loc_ts = local[pos]
                        .get("updated_at")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if inc_ts >= loc_ts {
                        local[pos] = inc.clone();
                    }
                } else {
                    local.push(inc.clone());
                }
            }
            if let Ok(raw) = serde_json::to_string(&local) {
                let _ = self.set_meta_value("smarthome_scenes_v1", &raw);
            }
        }

        // 3. Alias (nome e stanza personalizzati): merge per `device_id`.
        if let Some(inc_map) = sh_obj.get("aliases").and_then(|v| v.as_object()) {
            let mut local: serde_json::Map<String, Value> = self
                .get_meta_value("smarthome_device_aliases_v1")
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default();
            for (k, v) in inc_map {
                local.insert(k.clone(), v.clone());
            }
            if let Ok(raw) = serde_json::to_string(&local) {
                let _ = self.set_meta_value("smarthome_device_aliases_v1", &raw);
            }
        }

        // 4. Metadati connettori (non segreti): merge per `connector_id` privilegiando la modifica
        //    più recente (`max(updated_at, last_sync)`) e riempiendo eventuali chiavi `values` mancanti
        //    o vuote (es. `client_id`, `access_id`, `server_uri`, `country_code`).
        if let Some(inc_map) = sh_obj.get("connectors_meta").and_then(|v| v.as_object()) {
            let mut local: serde_json::Map<String, Value> = self
                .get_meta_value("smarthome_connectors_meta_v1")
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default();
            let meta_version = |v: &Value| -> String {
                let upd = v.get("updated_at").and_then(|s| s.as_str()).unwrap_or("");
                let syn = v.get("last_sync").and_then(|s| s.as_str()).unwrap_or("");
                if upd >= syn {
                    upd.to_string()
                } else {
                    syn.to_string()
                }
            };
            for (cid, inc_val) in inc_map {
                match local.get_mut(cid) {
                    None => {
                        local.insert(cid.clone(), inc_val.clone());
                    }
                    Some(loc_val) => {
                        let inc_ver = meta_version(inc_val);
                        let loc_ver = meta_version(loc_val);
                        let loc_enabled = loc_val
                            .get("enabled")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        let inc_enabled = inc_val
                            .get("enabled")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        if inc_ver > loc_ver || (inc_ver == loc_ver && !loc_enabled && inc_enabled) {
                            let mut merged = inc_val.clone();
                            // Preserva eventuali campi non segreti già compilati localmente ma assenti in remoto.
                            if let (Some(loc_vals), Some(merged_vals)) = (
                                loc_val.get("values").and_then(|v| v.as_object()),
                                merged
                                    .as_object_mut()
                                    .and_then(|o| o.get_mut("values"))
                                    .and_then(|v| v.as_object_mut()),
                            ) {
                                for (k, v) in loc_vals {
                                    let missing_or_empty = merged_vals
                                        .get(k)
                                        .and_then(|x| x.as_str())
                                        .map(|s| s.trim().is_empty())
                                        .unwrap_or(true);
                                    if missing_or_empty {
                                        merged_vals.insert(k.clone(), v.clone());
                                    }
                                }
                            }
                            *loc_val = merged;
                        } else if let (Some(inc_vals), Some(loc_obj)) = (
                            inc_val.get("values").and_then(|v| v.as_object()),
                            loc_val.as_object_mut(),
                        ) {
                            // Anche se lo stato locale è più recente o privo di timestamp,
                            // integra i campi `values` non segreti che risultano mancanti o vuoti localmente.
                            let loc_vals = loc_obj
                                .entry("values".to_string())
                                .or_insert_with(|| json!({}));
                            if let Some(loc_vals_map) = loc_vals.as_object_mut() {
                                for (k, v) in inc_vals {
                                    let inc_str = v.as_str().map(str::trim).unwrap_or("");
                                    let loc_empty = loc_vals_map
                                        .get(k)
                                        .and_then(|x| x.as_str())
                                        .map(|s| s.trim().is_empty())
                                        .unwrap_or(true);
                                    if !inc_str.is_empty() && loc_empty {
                                        loc_vals_map.insert(k.clone(), v.clone());
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Ok(raw) = serde_json::to_string(&local) {
                let _ = self.set_meta_value("smarthome_connectors_meta_v1", &raw);
            }
        }

        // 5. Configurazione hub HA/Hue e MQTT locale: applica se localmente assenti.
        for (field, key) in [
            ("config", "smarthome_config_v1"),
            ("mqtt_config", "mqtt_config_v1"),
        ] {
            if let Some(inc_val) = sh_obj.get(field) {
                if self.get_meta_value(key).is_none() {
                    if let Ok(raw) = serde_json::to_string(inc_val) {
                        let _ = self.set_meta_value(key, &raw);
                    }
                }
            }
        }
    }

    /// Restituisce l'UUID persistente univoco di questo dispositivo (`kv_meta["device_id"]`),
    /// generandolo e salvandolo alla prima invocazione.
    pub fn get_or_create_device_id(&self) -> String {
        if let Some(existing) = self
            .get_meta_value("device_id")
            .filter(|s| !s.trim().is_empty())
        {
            return existing;
        }
        let fresh = Uuid::new_v4().to_string();
        let _ = self.set_meta_value("device_id", &fresh);
        fresh
    }

    /// Costruisce lo snapshot completo della sessione attiva locale, oppure `None` se è vuota.
    pub fn build_local_active_session(
        &self,
        device_kind: &str,
        device_label: &str,
    ) -> Option<ActiveSessionSnapshot> {
        let mem = self.carica();
        if mem.conversazione.is_empty() && mem.fatti.is_empty() {
            return None;
        }
        let title = mem
            .chat_attiva_id
            .as_deref()
            .and_then(|id| mem.chat_salvate.iter().find(|c| c.id == id))
            .map(|c| c.titolo.clone())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| titolo_fallback(&mem.conversazione, &mem.fatti));
        let updated_at = if !mem.session_updated_at.trim().is_empty() {
            mem.session_updated_at.clone()
        } else {
            format_utc_rfc3339_now()
        };
        let label = if device_label.trim().is_empty() {
            "Questo dispositivo".to_string()
        } else {
            device_label.trim().to_string()
        };
        let kind = if device_kind.trim().is_empty() {
            "desktop".to_string()
        } else {
            device_kind.trim().to_string()
        };
        Some(ActiveSessionSnapshot {
            session_id: mem.session_id.clone(),
            chat_id: mem.chat_attiva_id.clone(),
            title,
            updated_at,
            device_id: self.get_or_create_device_id(),
            device_kind: kind,
            device_label: label,
            preview: build_session_preview(&mem.conversazione, &mem.fatti),
            messages_count: mem.conversazione.len(),
            notes_count: mem.fatti.len(),
            conversazione: mem.conversazione,
            appunti: mem.fatti,
        })
    }

    /// Valuta se uno snapshot `active_session` remoto debba essere proposto all'utente come handoff.
    ///
    /// Scarta il candidato se:
    /// - è vuoto o privo di `session_id` / `device_id`;
    /// - proviene dallo stesso dispositivo locale;
    /// - la sua chat/sessione risulta eliminata nei tombstones;
    /// - il token `(session_id, updated_at)` è già stato accettato o ignorato dall'utente;
    /// - è la stessa sessione locale ma non ha un timestamp più recente;
    /// - esiste già in attesa un candidato handoff ancora più recente.
    pub fn evaluate_and_store_handoff(
        &self,
        remote: &ActiveSessionSnapshot,
        provider: &str,
    ) -> bool {
        if remote.session_id.trim().is_empty()
            || remote.device_id.trim().is_empty()
            || (remote.conversazione.is_empty() && remote.appunti.is_empty())
        {
            return false;
        }
        let local_device_id = self.get_or_create_device_id();
        if remote.device_id.trim() == local_device_id.trim() {
            return false;
        }

        let deleted_chats = self.load_tombstone_map(META_DELETED_CHATS);
        if deleted_chats.contains_key(remote.session_id.trim())
            || remote
                .chat_id
                .as_deref()
                .map(|cid| deleted_chats.contains_key(cid.trim()))
                .unwrap_or(false)
        {
            return false;
        }

        let token = handoff_token(&remote.session_id, &remote.updated_at);
        if self
            .get_meta_value("handoff_handled_token")
            .as_deref()
            == Some(token.as_str())
        {
            return false;
        }

        let mem = self.carica();
        let has_local_content = !mem.conversazione.is_empty() || !mem.fatti.is_empty();
        if has_local_content
            && remote.session_id.trim() == mem.session_id.trim()
            && remote.updated_at.trim() <= mem.session_updated_at.trim()
        {
            return false;
        }

        if let Some(existing_raw) = self.get_meta_value("pending_handoff_json") {
            if let Ok(existing) = serde_json::from_str::<StoredPendingHandoff>(&existing_raw) {
                if existing.snapshot.updated_at.trim() > remote.updated_at.trim() {
                    return false;
                }
            }
        }

        let stored = StoredPendingHandoff {
            provider: provider.to_string(),
            snapshot: remote.clone(),
        };
        if let Ok(raw) = serde_json::to_string(&stored) {
            let _ = self.set_meta_value("pending_handoff_json", &raw);
            return true;
        }
        false
    }

    /// Restituisce i metadati leggeri dell'eventuale candidato handoff pendente per il banner UI.
    ///
    /// Se rileva un candidato obsoleto (stesso dispositivo o token già gestito), lo ripulisce automaticamente.
    pub fn get_pending_handoff_candidate(&self) -> Option<SessionHandoffCandidate> {
        let raw = self.get_meta_value("pending_handoff_json")?;
        let stored = serde_json::from_str::<StoredPendingHandoff>(&raw).ok()?;
        let snap = stored.snapshot;
        let local_device_id = self.get_or_create_device_id();
        if snap.device_id.trim() == local_device_id.trim() {
            let _ = self.delete_meta_value("pending_handoff_json");
            return None;
        }
        let token = handoff_token(&snap.session_id, &snap.updated_at);
        if self
            .get_meta_value("handoff_handled_token")
            .as_deref()
            == Some(token.as_str())
        {
            let _ = self.delete_meta_value("pending_handoff_json");
            return None;
        }
        Some(SessionHandoffCandidate {
            session_id: snap.session_id,
            chat_id: snap.chat_id,
            title: snap.title,
            updated_at: snap.updated_at,
            device_id: snap.device_id,
            device_kind: snap.device_kind,
            device_label: snap.device_label,
            provider: stored.provider,
            preview: if snap.preview.trim().is_empty() {
                build_session_preview(&snap.conversazione, &snap.appunti)
            } else {
                snap.preview
            },
            messages_count: snap.conversazione.len().max(snap.messages_count),
            notes_count: snap.appunti.len().max(snap.notes_count),
        })
    }

    /// Accetta l'handoff pendente archiviando prima l'eventuale sessione locale per evitare perdita dati.
    ///
    /// Registra infine `handoff_handled_token` e rimuove `pending_handoff_json` così da chiudere il banner.
    pub fn accept_pending_handoff(&self) -> AtlasResult<(bool, String, MemoriaPayload)> {
        let Some(raw) = self.get_meta_value("pending_handoff_json") else {
            return Ok((
                false,
                "Nessuna sessione remota in attesa di handoff.".to_string(),
                self.get_memory_payload(),
            ));
        };
        let stored = serde_json::from_str::<StoredPendingHandoff>(&raw).map_err(|e| {
            AtlasError::Messaggio(format!("Dati handoff non validi: {e}"))
        })?;
        let snap = stored.snapshot;
        let mut mem = self.carica();

        if (!mem.conversazione.is_empty() || !mem.fatti.is_empty())
            && mem.session_id.trim() != snap.session_id.trim()
        {
            Self::salva_chat_corrente(&mut mem);
        }

        mem.conversazione = snap.conversazione.clone();
        mem.fatti = snap.appunti.clone();
        mem.session_id = if snap.session_id.trim().is_empty() {
            Uuid::new_v4().to_string()
        } else {
            snap.session_id.clone()
        };
        mem.session_updated_at = if snap.updated_at.trim().is_empty() {
            format_utc_rfc3339_now()
        } else {
            snap.updated_at.clone()
        };

        let target_chat_id = snap
            .chat_id
            .clone()
            .filter(|cid| mem.chat_salvate.iter().any(|c| c.id == *cid))
            .or_else(|| {
                mem.chat_salvate
                    .iter()
                    .find(|c| c.id == mem.session_id)
                    .map(|c| c.id.clone())
            });
        mem.chat_attiva_id = target_chat_id;
        Self::sync_attiva_se_presente(&mut mem);

        self.salva(mem);
        let token = handoff_token(&snap.session_id, &snap.updated_at);
        let _ = self.set_meta_value("handoff_handled_token", &token);
        let _ = self.delete_meta_value("pending_handoff_json");

        let label = if snap.device_label.trim().is_empty() {
            "altro dispositivo"
        } else {
            snap.device_label.trim()
        };
        Ok((
            true,
            format!("Sessione ripresa da {label}."),
            self.get_memory_payload(),
        ))
    }

    /// Ignora l'attuale banner di handoff marcando il relativo token come già gestito.
    pub fn dismiss_pending_handoff(&self) -> bool {
        let Some(raw) = self.get_meta_value("pending_handoff_json") else {
            return false;
        };
        if let Ok(stored) = serde_json::from_str::<StoredPendingHandoff>(&raw) {
            let token = handoff_token(&stored.snapshot.session_id, &stored.snapshot.updated_at);
            let _ = self.set_meta_value("handoff_handled_token", &token);
        }
        let _ = self.delete_meta_value("pending_handoff_json");
        true
    }

    /// Restituisce una copia dei segreti correnti decifrati dal Vault sotto `db_lock`.
    pub fn get_vault_secrets(&self) -> VaultSecrets {
        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        self.vault.load_secrets()
    }

    /// Aggiorna atomicamente i segreti nel Vault cifrato e invalida la cache in RAM.
    ///
    /// - **Parametri**: `mutator` — closure che riceve `&mut VaultSecrets` già decifrato.
    /// - **Effetti collaterali**: riscrive `vault.enc` e svuota `self.cache` per garantire
    ///   coerenza immediata alla lettura successiva.
    pub fn update_vault_secrets<F>(&self, mutator: F) -> AtlasResult<VaultSecrets>
    where
        F: FnOnce(&mut VaultSecrets),
    {
        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let mut secrets = self.vault.load_secrets();
        mutator(&mut secrets);
        self.vault.save_secrets(&secrets)?;
        if let Ok(mut cache_guard) = self.cache.lock() {
            *cache_guard = None;
        }
        Ok(secrets)
    }

    /// Conta tutti i segreti sincronizzabili nei backup E2EE (AI + extra AI + HA/Hue + OAuth BYO + Domotica/MQTT).
    pub fn count_syncable_secrets(&self) -> usize {
        self.vault.load_secrets().count_syncable_secrets()
    }

    /// Legge un segreto arbitrario non vuoto dalla mappa cifrata `extra_tokens` del Vault.
    pub fn get_secret(&self, key: &str) -> Option<String> {
        self.get_vault_secrets()
            .extra_tokens
            .get(key)
            .cloned()
            .filter(|v| !v.trim().is_empty())
    }

    /// Salva o rimuove (se vuoto) un segreto arbitrario nella mappa cifrata `extra_tokens` del Vault.
    pub fn save_secret(&self, key: &str, value: &str) -> AtlasResult<()> {
        let k = key.trim().to_string();
        let v = value.trim().to_string();
        self.update_vault_secrets(|s| {
            if v.is_empty() {
                s.extra_tokens.remove(&k);
            } else {
                s.extra_tokens.insert(k, v);
            }
        })?;
        Ok(())
    }

    /// Rimuove un segreto arbitrario dalla mappa cifrata `extra_tokens` del Vault.
    pub fn delete_secret(&self, key: &str) -> AtlasResult<()> {
        let k = key.trim().to_string();
        self.update_vault_secrets(|s| {
            s.extra_tokens.remove(&k);
        })?;
        Ok(())
    }

    /// Legge un valore testuale dalla tabella `kv_meta` di SQLite sotto `db_lock`.
    pub fn get_meta_value(&self, key: &str) -> Option<String> {
        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let conn = open_connection(&self.db_path).ok()?;
        read_meta_flag(&conn, key)
    }

    /// Inserisce o aggiorna (`UPSERT`) un valore testuale nella tabella `kv_meta` di SQLite.
    pub fn set_meta_value(&self, key: &str, value: &str) -> AtlasResult<()> {
        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let conn = open_connection(&self.db_path)?;
        conn.execute(
            "INSERT INTO kv_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| AtlasError::Messaggio(format!("Errore salvataggio metadato {key}: {e}")))?;
        Ok(())
    }

    /// Rimuove una chiave dalla tabella `kv_meta` di SQLite.
    pub fn delete_meta_value(&self, key: &str) -> AtlasResult<()> {
        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let conn = open_connection(&self.db_path)?;
        conn.execute("DELETE FROM kv_meta WHERE key = ?1", params![key])
            .map_err(|e| AtlasError::Messaggio(format!("Errore rimozione metadato {key}: {e}")))?;
        Ok(())
    }

    /// Carica una mappa di tombstones (`id_o_testo -> timestamp UTC RFC 3339`) da `kv_meta`.
    fn load_tombstone_map(&self, key: &str) -> HashMap<String, String> {
        self.get_meta_value(key)
            .and_then(|raw| serde_json::from_str::<HashMap<String, String>>(&raw).ok())
            .unwrap_or_default()
    }

    /// Persiste una mappa di tombstones in `kv_meta` limitandola alle `MAX_TOMBSTONES` voci più recenti.
    fn save_tombstone_map(&self, key: &str, map: &HashMap<String, String>) {
        let mut entries: Vec<(&String, &String)> = map.iter().collect();
        if entries.len() > MAX_TOMBSTONES {
            entries.sort_by(|a, b| b.1.cmp(a.1));
            entries.truncate(MAX_TOMBSTONES);
        }
        let capped: HashMap<&str, &str> = entries
            .into_iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        if let Ok(raw) = serde_json::to_string(&capped) {
            let _ = self.set_meta_value(key, &raw);
        }
    }

    /// Registra un tombstone UTC per `chat_id` quando una chat salvata viene eliminata.
    fn record_deleted_chat(&self, chat_id: &str) {
        let clean = chat_id.trim();
        if clean.is_empty() {
            return;
        }
        let mut map = self.load_tombstone_map(META_DELETED_CHATS);
        map.insert(clean.to_string(), format_utc_rfc3339_now());
        self.save_tombstone_map(META_DELETED_CHATS, &map);
    }

    /// Registra un tombstone UTC per un appunto eliminato (normalizzato lowercase per matching case-insensitive).
    fn record_deleted_fact(&self, text: &str) {
        let clean = text.trim().to_lowercase();
        if clean.is_empty() {
            return;
        }
        let mut map = self.load_tombstone_map(META_DELETED_FACTS);
        map.insert(clean, format_utc_rfc3339_now());
        self.save_tombstone_map(META_DELETED_FACTS, &map);
    }

    /// Cancella l'eventuale tombstone di un appunto quando l'utente lo reinserisce esplicitamente.
    fn clear_deleted_fact(&self, text: &str) {
        let clean = text.trim().to_lowercase();
        if clean.is_empty() {
            return;
        }
        let mut map = self.load_tombstone_map(META_DELETED_FACTS);
        if map.remove(&clean).is_some() {
            self.save_tombstone_map(META_DELETED_FACTS, &map);
        }
    }
}

// ============================================================================
// 6. Unit Test Storage SQLite, Ricerca FTS5 & Backup
// ============================================================================

#[cfg(test)]
mod tests;
