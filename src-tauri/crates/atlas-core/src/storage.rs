//! ATLAS Core - Persistenza SQLite (`atlas.db` WAL + FTS5) & Vault Segreti
//!
//! Gestisce la persistenza transazionale su SQLite di annotazioni, chat,
//! conversazione attiva e preferenze (con ricerca full-text FTS5), la
//! migrazione automatica dal vecchio `memoria_atlas.json`, la custodia delle
//! chiavi API nel `SecretVault` cifrato e l'export/import `.atlasbak`.

use crate::types::{
    AtlasError, AtlasResult, BackupExportResponse, BackupImportResponse, ChatSalvata,
    ChatSalvataMeta, FattoMemoria, Impostazioni, MemoriaAtlas, MemoriaPayload, MemorySearchHit,
    MemorySearchResult, MessaggioChat, MeteoSetting, NewChatResponse, OpenSavedChatResponse,
    SavedChatsResponse, StorageStatus, VoiceItem, DEFAULT_CITTA_METEO, DEFAULT_GEMINI_MODEL,
    DEFAULT_HOTKEY_COMBO, DEFAULT_VOCE_ATLAS,
};
use crate::vault::{open_backup_payload, seal_backup_payload, SecretVault, VaultSecrets};
use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;
use uuid::Uuid;

// ============================================================================
// 1. Catalogo Voci Gemini TTS & Costanti Schema
// ============================================================================

const SCHEMA_VERSION: u32 = 1;
type StorageStamp = [(u128, u64); 4];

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

pub struct VoceMeta {
    pub id: &'static str,
    pub label: &'static str,
    pub style: &'static str,
}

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

pub struct MemoriaStore {
    db_path: PathBuf,
    wal_path: PathBuf,
    legacy_json_path: PathBuf,
    vault: SecretVault,
    db_lock: Mutex<()>,
    cache: Mutex<Option<(StorageStamp, MemoriaAtlas)>>,
}

// ============================================================================
// 3. Helper Puri di Validazione, Formattazione & Ricerca
// ============================================================================

/** Verifica che una chiave API sia valorizzata e non sia il segnaposto di esempio. */
pub fn chiave_valida(val: &str) -> bool {
    let trimmed = val.trim();
    !trimmed.is_empty() && !trimmed.starts_with("INCOLLA_QUI")
}

/** Normalizza l'identificativo della voce Gemini TTS gestendo anche i vecchi nomi Edge TTS. */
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

/** Restituisce l'elenco delle voci Gemini TTS disponibili per l'UI. */
pub fn ottieni_voci_disponibili() -> Vec<VoiceItem> {
    VOCI_GEMINI
        .iter()
        .map(|v| VoiceItem {
            id: v.id.to_string(),
            label: v.label.to_string(),
        })
        .collect()
}

/** Restituisce lo stile vocale associato a una voce Gemini TTS. */
pub fn stile_voce_gemini(voice_id: &str) -> &'static str {
    let norm = normalize_voice_id(voice_id);
    VOCI_GEMINI
        .iter()
        .find(|v| v.id == norm)
        .map(|v| v.style)
        .unwrap_or(VOCI_GEMINI[0].style)
}

/** Valida la sezione `meteo` delle impostazioni e restituisce `None` se incompleta. */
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

pub fn format_date_time_now() -> String {
    Local::now().format("%d/%m/%Y %H:%M").to_string()
}

pub fn format_iso_date_time_now() -> String {
    Local::now().format("%Y-%m-%d %H:%M").to_string()
}

pub fn format_time_now() -> String {
    Local::now().format("%H:%M").to_string()
}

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

fn sanitize_impostazioni_for_db(imp: &Impostazioni) -> Impostazioni {
    let mut clean = imp.clone();
    clean.gemini_api_key.clear();
    clean.groq_api_key.clear();
    clean.openai_api_key.clear();
    clean.anthropic_api_key.clear();
    clean
}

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
        ",
    )
    .map_err(|e| AtlasError::Messaggio(format!("Errore inizializzazione schema SQLite: {e}")))?;

    // Migrazione incrementale sicura per DB esistenti senza colonna `appunti_json`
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

fn read_meta_flag(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM kv_meta WHERE key = ?1", params![key], |row| {
        row.get::<_, String>(0)
    })
    .optional()
    .ok()
    .flatten()
}

fn set_meta_flag(tx: &rusqlite::Transaction<'_>, key: &str, value: &str) -> AtlasResult<()> {
    tx.execute(
        "INSERT OR REPLACE INTO kv_meta (key, value) VALUES (?1, ?2)",
        params![key, value],
    )
    .map_err(|e| AtlasError::Messaggio(format!("Errore aggiornamento metadati SQLite: {e}")))?;
    Ok(())
}

fn parse_legacy_json(raw: &str) -> Option<MemoriaAtlas> {
    if let Ok(parsed) = serde_json::from_str::<MemoriaAtlas>(raw) {
        return Some(parsed);
    }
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
    /** Crea lo store SQLite + Vault nella directory dati e migra l'eventuale JSON legacy. */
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

    /** Restituisce il percorso completo su disco del database SQLite `atlas.db`. */
    pub fn file_path(&self) -> &Path {
        &self.db_path
    }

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
        mem
    }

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
        set_meta_flag(&tx, "initialized", "1")?;
        set_meta_flag(&tx, "schema_version", &SCHEMA_VERSION.to_string())?;
        if let Some(m_flag) = migrated {
            set_meta_flag(&tx, "migrated_from_json", if m_flag { "1" } else { "0" })?;
        }

        tx.commit()
            .map_err(|e| AtlasError::Messaggio(format!("Errore commit SQLite: {e}")))?;
        Ok(())
    }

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
        let voce = Some(imp.voce.clone());

        Self::normalize(MemoriaAtlas {
            fatti,
            conversazione,
            chat_salvate,
            chat_attiva_id,
            voce,
            impostazioni: imp,
        })
    }

    fn save_secrets_preserving_oauth(&self, imp: &Impostazioni) {
        let mut secrets = self.vault.load_secrets();
        secrets.gemini_api_key = imp.gemini_api_key.trim().to_string();
        secrets.groq_api_key = imp.groq_api_key.trim().to_string();
        secrets.openai_api_key = imp.openai_api_key.trim().to_string();
        secrets.anthropic_api_key = imp.anthropic_api_key.trim().to_string();
        let _ = self.vault.save_secrets(&secrets);
    }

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
            return;
        }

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

    fn storage_stamp(&self) -> StorageStamp {
        [
            file_stamp(&self.db_path),
            file_stamp(&self.wal_path),
            file_stamp(self.vault.vault_path()),
            file_stamp(self.vault.device_key_path()),
        ]
    }

    /** Carica la memoria completa unendo SQLite e segreti dal Vault cifrato (con invalidazione real-time su disco). */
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

    /** Salva la memoria in RAM, le chiavi nel Vault cifrato e i dati in SQLite. */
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

    pub fn impostazioni(&self) -> Impostazioni {
        self.carica().impostazioni
    }

    pub fn has_any_provider_key(&self) -> bool {
        let imp = self.impostazioni();
        chiave_valida(&imp.gemini_api_key)
            || chiave_valida(&imp.groq_api_key)
            || chiave_valida(&imp.openai_api_key)
            || chiave_valida(&imp.anthropic_api_key)
    }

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

    /** Applica una patch parziale alle impostazioni e indica se le chiavi API sono cambiate. */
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
            if let Some(v) = obj.get("nome_utente").and_then(|v| v.as_str()) {
                imp.nome_utente = v.trim().to_string();
            }
            if let Some(v) = obj.get("citta_default").and_then(|v| v.as_str()) {
                imp.citta_default = v.trim().to_string();
            }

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
        }
    }

    pub fn aggiungi_fatto(&self, testo: &str) -> FattoMemoria {
        let mut mem = self.carica();
        let max_id = mem.fatti.iter().map(|f| f.id).max().unwrap_or(0);
        let voce = FattoMemoria {
            id: max_id + 1,
            data: format_date_time_now(),
            testo: testo.trim().to_string(),
        };
        mem.fatti.push(voce.clone());
        Self::sync_attiva_se_presente(&mut mem);
        self.salva(mem);
        voce
    }

    pub fn elimina_fatto(&self, fatto_id: u64) -> bool {
        let mut mem = self.carica();
        let prima = mem.fatti.len();
        mem.fatti.retain(|f| f.id != fatto_id);
        if mem.fatti.len() < prima {
            Self::sync_attiva_se_presente(&mut mem);
            self.salva(mem);
            true
        } else {
            false
        }
    }

    // --- Conversazione & Chat Salvate ---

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

    pub fn cancella_conversazione(&self) {
        let mut mem = self.carica();
        mem.conversazione.clear();
        mem.chat_attiva_id = None;
        self.salva(mem);
    }

    pub fn tronca_conversazione(&self, keep_count: usize) {
        let mut mem = self.carica();
        mem.conversazione.truncate(keep_count);
        Self::sync_attiva_se_presente(&mut mem);
        self.salva(mem);
    }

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

        let nuova = ChatSalvata {
            id: Uuid::new_v4().simple().to_string().chars().take(12).collect(),
            titolo: titolo_fallback(&copia, &appunti_copia),
            creata_il: ora_str.clone(),
            aggiornata_il: ora_str,
            messaggi: copia,
            appunti: appunti_copia,
        };
        mem.chat_salvate.insert(0, nuova.clone());
        Some(nuova)
    }

    pub fn biforca_chat(&self, keep_count: usize) {
        let mut mem = self.carica();
        let conv = mem.conversazione.clone();
        Self::salva_chat_corrente(&mut mem);
        mem.conversazione = conv.into_iter().take(keep_count).collect();
        mem.chat_attiva_id = None;
        self.salva(mem);
    }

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
        self.salva(mem);
        NewChatResponse {
            ok: true,
            salvata: salvata.map(|c| riassunto_chat(&c, false)),
        }
    }

    pub fn ottieni_chat_salvate(&self) -> SavedChatsResponse {
        let mem = self.carica();
        let mut chats = mem.chat_salvate.clone();
        chats.sort_by(|a, b| b.aggiornata_il.cmp(&a.aggiornata_il));
        SavedChatsResponse {
            chats: chats.iter().map(|c| riassunto_chat(c, false)).collect(),
            active_id: mem.chat_attiva_id,
        }
    }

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
            self.salva(mem);
        }

        OpenSavedChatResponse {
            ok: true,
            chat: Some(riassunto_chat(&chat, true)),
        }
    }

    pub fn elimina_chat_salvata(&self, chat_id: &str) -> bool {
        let mut mem = self.carica();
        let prima = mem.chat_salvate.len();
        mem.chat_salvate.retain(|c| c.id != chat_id);
        if mem.chat_salvate.len() < prima {
            if mem.chat_attiva_id.as_deref() == Some(chat_id) {
                mem.chat_attiva_id = None;
            }
            self.salva(mem);
            true
        } else {
            false
        }
    }

    /** Appende un turno utente/modello alla conversazione attiva (max 60 messaggi). */
    pub fn registra_turno_chat(&self, user_msg: &str, model_reply: &str) {
        let mut mem = self.carica();
        let ora = format_time_now();
        mem.conversazione.push(MessaggioChat {
            id: None,
            role: "user".to_string(),
            text: user_msg.to_string(),
            time: ora.clone(),
            fonti: None,
            is_system: None,
        });
        mem.conversazione.push(MessaggioChat {
            id: None,
            role: "model".to_string(),
            text: model_reply.to_string(),
            time: ora,
            fonti: None,
            is_system: None,
        });
        if mem.conversazione.len() > 60 {
            let drain_len = mem.conversazione.len() - 60;
            mem.conversazione.drain(0..drain_len);
        }
        Self::sync_attiva_se_presente(&mut mem);
        self.salva(mem);
    }

    // --- Diagnostica Storage, Ricerca FTS5 & Backup Cifrato ---

    /** Restituisce lo stato attuale dell'archivio SQLite e del Vault cifrato. */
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

    /** Esegue ricerca full-text FTS5 su annotazioni e chat salvate (con fallback LIKE). */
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

        // 1. Ricerca annotazioni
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

        // 2. Ricerca chat salvate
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

    /** Esporta annotazioni, chat salvate, preferenze (e chiavi se cifrato) in `.atlasbak`. */
    pub fn export_backup(
        &self,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<BackupExportResponse> {
        let mem = self.carica();
        let clean_imp = sanitize_impostazioni_for_db(&mem.impostazioni);
        let mut payload = json!({
            "version": 1,
            "exported_at": Local::now().to_rfc3339(),
            "fatti": mem.fatti,
            "chat_salvate": mem.chat_salvate,
            "impostazioni": clean_imp,
        });

        if include_keys {
            let secrets = self.vault.load_secrets();
            payload["chiavi"] = json!({
                "gemini_api_key": secrets.gemini_api_key,
                "groq_api_key": secrets.groq_api_key,
                "openai_api_key": secrets.openai_api_key,
                "anthropic_api_key": secrets.anthropic_api_key,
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

    /** Ripristina un backup `.atlasbak` in modalità `merge` (predefinita) o `replace`. */
    pub fn import_backup(
        &self,
        raw_content: &str,
        passphrase: Option<&str>,
        mode: &str,
    ) -> AtlasResult<BackupImportResponse> {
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

        let mut mem = self.carica();
        let mut facts_imported = 0usize;
        let mut chats_imported = 0usize;
        let mut keys_imported = 0usize;

        if norm_mode == "replace" {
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
                let old_keys = VaultSecrets::from_impostazioni(&mem.impostazioni);
                mem.impostazioni = imp_new;
                old_keys.apply_to_impostazioni(&mut mem.impostazioni);
            }
        } else {
            let mut existing_texts: HashSet<String> =
                mem.fatti.iter().map(|f| f.testo.trim().to_lowercase()).collect();
            let mut next_id = mem.fatti.iter().map(|f| f.id).max().unwrap_or(0);
            for mut f in incoming_facts {
                let clean = f.testo.trim().to_string();
                if clean.is_empty() || !existing_texts.insert(clean.to_lowercase()) {
                    continue;
                }
                next_id += 1;
                f.id = next_id;
                f.testo = clean;
                mem.fatti.push(f);
                facts_imported += 1;
            }

            for chat in incoming_chats {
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

        if let Some(kobj) = incoming_keys {
            let apply_key = |field: &str, target: &mut String, count: &mut usize| {
                if let Some(val) = kobj.get(field).and_then(|v| v.as_str()) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        *target = trimmed.to_string();
                        *count += 1;
                    }
                }
            };
            apply_key("gemini_api_key", &mut mem.impostazioni.gemini_api_key, &mut keys_imported);
            apply_key("groq_api_key", &mut mem.impostazioni.groq_api_key, &mut keys_imported);
            apply_key("openai_api_key", &mut mem.impostazioni.openai_api_key, &mut keys_imported);
            apply_key("anthropic_api_key", &mut mem.impostazioni.anthropic_api_key, &mut keys_imported);
        }

        self.salva(mem);

        Ok(BackupImportResponse {
            ok: true,
            mode: norm_mode.to_string(),
            facts_imported,
            chats_imported,
            keys_imported,
        })
    }

    /** Restituisce una copia dei segreti correnti dal Vault cifrato. */
    pub fn get_vault_secrets(&self) -> VaultSecrets {
        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        self.vault.load_secrets()
    }

    /** Aggiorna atomicamente i segreti nel Vault cifrato (inclusi token Google OAuth). */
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

    /** Legge un valore testuale dalla tabella `kv_meta` di SQLite. */
    pub fn get_meta_value(&self, key: &str) -> Option<String> {
        let _db_guard = match self.db_lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let conn = open_connection(&self.db_path).ok()?;
        read_meta_flag(&conn, key)
    }

    /** Salva un valore testuale nella tabella `kv_meta` di SQLite. */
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
}

// ============================================================================
// 6. Unit Test Storage SQLite, Ricerca FTS5 & Backup
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_test_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_storage_test_{}", Uuid::new_v4()))
    }

    #[test]
    fn test_default_e_persistenza_impostazioni() {
        let dir = temp_test_dir();
        let store = MemoriaStore::new(&dir);
        let imp_def = store.impostazioni();
        assert!(!imp_def.hotkey_attiva);
        assert_eq!(imp_def.voce, "Kore");
        assert!(imp_def.ragionamento_rapido);

        let (agg, keys_changed) = store.aggiorna_impostazioni(&json!({
            "nome_utente": "Marcello",
            "hotkey_attiva": true,
            "gemini_api_key": "AIzaTestKey1234567890",
            "meteo": { "modo": "manuale", "citta": "Palermo", "lat": 38.1157, "lon": 13.3615, "nome": "Palermo" }
        }));
        assert!(keys_changed);
        assert!(agg.hotkey_attiva);
        assert_eq!(agg.nome_utente, "Marcello");

        // Verifica che le chiavi API non siano mai scritte in chiaro dentro atlas.db
        let db_bytes = fs::read(dir.join("atlas.db")).expect("legge atlas.db");
        let needle = b"AIzaTestKey1234567890";
        assert!(
            !db_bytes.windows(needle.len()).any(|w| w == needle),
            "La chiave API non deve comparire in chiaro dentro atlas.db"
        );

        // Ricarica da una nuova istanza verificando persistenza su SQLite + Vault
        let store2 = MemoriaStore::new(&dir);
        let imp2 = store2.impostazioni();
        assert_eq!(imp2.nome_utente, "Marcello");
        assert!(imp2.hotkey_attiva);
        assert_eq!(imp2.gemini_api_key, "AIzaTestKey1234567890");
        assert_eq!(imp2.meteo.modo, "manuale");
        assert_eq!(imp2.meteo.citta, "Palermo");

        let status = store2.storage_status();
        assert_eq!(status.protected_keys_count, 1);
        assert!(status.encrypted_vault);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_retrocompatibilita_memoria_legacy() {
        let dir = temp_test_dir();
        fs::create_dir_all(&dir).expect("crea dir temporanea test");
        let legacy_json = json!({
            "fatti": [{ "id": 1, "data": "01/12/2026 10:00", "testo": "Nota migrata" }],
            "conversazione": [],
            "chat_salvate": [],
            "impostazioni": {
                "voce": "it-IT-DiegoNeural",
                "nome_utente": "Luca",
                "gemini_api_key": "AIzaLegacyMigratedKey"
            }
        });
        fs::write(
            dir.join("memoria_atlas.json"),
            serde_json::to_string_pretty(&legacy_json).unwrap(),
        )
        .expect("scrive json legacy");

        let store = MemoriaStore::new(&dir);
        let imp = store.impostazioni();
        assert_eq!(imp.voce, "Charon");
        assert_eq!(imp.nome_utente, "Luca");
        assert_eq!(imp.gemini_api_key, "AIzaLegacyMigratedKey");
        assert!(!imp.hotkey_attiva);
        assert_eq!(imp.hotkey_combo, DEFAULT_HOTKEY_COMBO);
        assert_eq!(store.get_memory_payload().fatti.len(), 1);
        assert!(!dir.join("memoria_atlas.json").exists());
        assert!(dir.join("memoria_atlas.json.migrated").exists());
        assert!(store.storage_status().migrated_from_json);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_crud_fatti_e_chat_salvate() {
        let dir = temp_test_dir();
        let store = MemoriaStore::new(&dir);

        let f1 = store.aggiungi_fatto("Primo appunto");
        let f2 = store.aggiungi_fatto("Secondo appunto");
        assert_eq!(f1.id, 1);
        assert_eq!(f2.id, 2);
        assert!(store.elimina_fatto(1));
        assert!(!store.elimina_fatto(999));
        assert_eq!(store.get_memory_payload().fatti.len(), 1);

        store.registra_turno_chat("Ciao ATLAS", "Ciao, dimmi pure.");
        assert_eq!(store.get_memory_payload().conversazione.len(), 2);

        let new_res = store.nuova_chat();
        let saved_id = new_res.salvata.expect("chat salvata").id;
        assert!(store.get_memory_payload().conversazione.is_empty());
        assert!(store.get_memory_payload().fatti.is_empty());

        let elenco = store.ottieni_chat_salvate();
        assert_eq!(elenco.chats.len(), 1);
        assert_eq!(elenco.chats[0].appunti_count, 1);

        let open_res = store.apri_chat_salvata(&saved_id);
        assert!(open_res.ok);
        assert_eq!(store.get_memory_payload().conversazione.len(), 2);
        assert_eq!(store.get_memory_payload().fatti.len(), 1);

        store.biforca_chat(1);
        assert_eq!(store.get_memory_payload().conversazione.len(), 1);

        store.tronca_conversazione(0);
        assert!(store.get_memory_payload().conversazione.is_empty());

        assert!(store.elimina_chat_salvata(&saved_id));
        assert!(store.ottieni_chat_salvate().chats.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_appunti_legati_alle_singole_chat() {
        let dir = temp_test_dir();
        let store = MemoriaStore::new(&dir);

        // Chat A: aggiunge un appunto e un turno
        store.aggiungi_fatto("Appunto esclusivo Chat A");
        store.registra_turno_chat("Domanda A", "Risposta A");
        let new_a = store.nuova_chat();
        let chat_a_id = new_a.salvata.expect("Chat A salvata").id;

        // Dopo Nuova Chat, gli appunti attivi devono essere vuoti
        assert!(store.get_memory_payload().fatti.is_empty());
        assert!(store.get_memory_payload().conversazione.is_empty());

        // Chat B: aggiunge un appunto diverso e un turno diverso
        store.aggiungi_fatto("Appunto esclusivo Chat B");
        store.registra_turno_chat("Domanda B", "Risposta B");

        // Riaprendo Chat A: Chat B viene salvata automaticamente e tornano messaggi + appunti di A
        let open_a = store.apri_chat_salvata(&chat_a_id);
        assert!(open_a.ok);
        let mem_a = store.get_memory_payload();
        assert_eq!(mem_a.fatti.len(), 1);
        assert_eq!(mem_a.fatti[0].testo, "Appunto esclusivo Chat A");
        assert_eq!(mem_a.conversazione[0].text, "Domanda A");

        // Anche FTS5 trova gli appunti nella Chat B salvata e chiusa
        let search_b = store.search_memory("esclusivo Chat B", 10);
        assert!(search_b.hits.iter().any(|h| h.kind == "chat"));

        // Trova Chat B nell'archivio e la riapre verificando il ripristino degli appunti di B
        let chat_b_id = store
            .ottieni_chat_salvate()
            .chats
            .into_iter()
            .find(|c| c.id != chat_a_id)
            .expect("Chat B archiviata")
            .id;
        let open_b = store.apri_chat_salvata(&chat_b_id);
        assert!(open_b.ok);
        assert_eq!(open_b.chat.and_then(|c| c.appunti).unwrap_or_default().len(), 1);
        assert_eq!(store.get_memory_payload().fatti[0].testo, "Appunto esclusivo Chat B");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_validazione_chiavi_e_meteo() {
        assert!(!chiave_valida(""));
        assert!(!chiave_valida("   "));
        assert!(!chiave_valida("INCOLLA_QUI_LA_TUA_CHIAVE"));
        assert!(chiave_valida("gsk_test12345"));

        let empty_manual = MeteoSetting {
            modo: "manuale".to_string(),
            citta: "".to_string(),
            lat: None,
            lon: None,
            nome: "".to_string(),
        };
        assert!(valida_nodo_meteo(&empty_manual).is_none());

        let valid_manual = MeteoSetting {
            modo: "manuale".to_string(),
            citta: "Roma".to_string(),
            lat: None,
            lon: None,
            nome: "Roma".to_string(),
        };
        assert!(valida_nodo_meteo(&valid_manual).is_some());

        let valid_auto = MeteoSetting::default();
        assert!(valida_nodo_meteo(&valid_auto).is_some());
    }

    #[test]
    fn test_fts5_search_e_backup_merge_replace() {
        let dir_src = temp_test_dir();
        let src = MemoriaStore::new(&dir_src);
        src.aggiorna_impostazioni(&json!({
            "gemini_api_key": "AIzaSourceBackupKey"
        }));
        src.aggiungi_fatto("Prenotare tagliando auto venerdì");
        src.registra_turno_chat("Ricordami cosa comprare per la spesa", "Latte, caffè e pane.");
        src.nuova_chat();
        src.aggiungi_fatto("Appunto attivo post-archiviazione");

        // Ricerca FTS5 su appunti attivi e chat salvate (inclusi i loro appunti)
        let res_fact = src.search_memory("archiviazione", 10);
        assert!(res_fact.hits.iter().any(|h| h.kind == "fact"));
        let res_chat = src.search_memory("caffè", 10);
        assert!(res_chat.hits.iter().any(|h| h.kind == "chat"));
        let res_chat_note = src.search_memory("tagliando", 10);
        assert!(res_chat_note.hits.iter().any(|h| h.kind == "chat"));

        // Export cifrato con chiavi
        let exported = src
            .export_backup(Some("PassphraseRobusta1"), true)
            .expect("export riuscito");
        assert!(exported.encrypted);
        assert!(exported.includes_keys);

        // Import in modalità merge su secondo store
        let dir_dst = temp_test_dir();
        let dst = MemoriaStore::new(&dir_dst);
        dst.aggiungi_fatto("Nota locale già presente");

        let merged = dst
            .import_backup(&exported.content, Some("PassphraseRobusta1"), "merge")
            .expect("merge riuscito");
        assert_eq!(merged.mode, "merge");
        assert_eq!(merged.facts_imported, 1);
        assert_eq!(merged.chats_imported, 1);
        assert_eq!(merged.keys_imported, 1);
        assert_eq!(dst.get_memory_payload().fatti.len(), 2);
        assert_eq!(dst.impostazioni().gemini_api_key, "AIzaSourceBackupKey");

        // Import in modalità replace rimpiazza la nota precedente
        let replaced = dst
            .import_backup(&exported.content, Some("PassphraseRobusta1"), "replace")
            .expect("replace riuscito");
        assert_eq!(replaced.mode, "replace");
        assert_eq!(dst.get_memory_payload().fatti.len(), 1);

        let _ = fs::remove_dir_all(&dir_src);
        let _ = fs::remove_dir_all(&dir_dst);
    }

    #[test]
    fn test_condivisione_realtime_tra_due_store() {
        let dir = temp_test_dir();
        let store_a = MemoriaStore::new(&dir);
        let store_b = MemoriaStore::new(&dir);

        // Popola cache di A prima che B modifichi DB e Vault
        let _ = store_a.carica();

        store_b.aggiorna_impostazioni(&json!({
            "gemini_api_key": "AIzaRealtimeSharedKey",
            "nome_utente": "Marcello"
        }));
        store_b.aggiungi_fatto("Nota sincronizzata in tempo reale");
        store_b.registra_turno_chat("Ciao", "Risposta condivisa");

        let view_a = store_a.carica();
        assert_eq!(view_a.impostazioni.gemini_api_key, "AIzaRealtimeSharedKey");
        assert_eq!(view_a.impostazioni.nome_utente, "Marcello");
        assert_eq!(view_a.fatti.len(), 1);
        assert_eq!(view_a.fatti[0].testo, "Nota sincronizzata in tempo reale");
        assert_eq!(view_a.conversazione.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
