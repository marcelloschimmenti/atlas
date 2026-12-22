//! ATLAS Core - Memoria Semantica Trasversale, Riunioni & Messaggistica Istantanea (Fase 13)
//!
//! # Ruolo del modulo
//! Fornisce tre capacità avanzate 100% gratuite e orientate alla privacy locale:
//! 1. **Memoria semantica trasversale**: ricerca multi-sorgente unificata su appunti
//!    della sessione attiva, cronologia chat salvate, verbali riunioni, file locali
//!    autorizzati, indice SQLite FTS5 RAG (`rag_docs`/`rag_chunks_fts`) ed email
//!    Workspace, con ranking multi-segnale (`0..=100`) e prompt di sintesi AI;
//! 2. **Riunioni & Note vocali**: estrazione deterministica offline di sintesi,
//!    decisioni e punti d'azione con scadenze intuite (`Oggi`, `Domani`, `Questa settimana`),
//!    parser JSON per l'analisi AI e tracciamento dell'esportazione verso task o note;
//! 3. **Messaggistica istantanea**: integrazione Telegram Bot API ufficiale gratuita
//!    (`getUpdates` / `sendMessage`) e generazione di deep-link WhatsApp `https://wa.me/...`.
//!
//! # Dati persistiti
//! - **SQLite `kv_meta`**:
//!   - `atlas_meetings_json`: verbali `MeetingRecord` (ultimi `MAX_MEETINGS` = 40).
//!   - `atlas_messaging_cfg_json`: impostazioni canali (`StoredMessagingConfig`).
//!   - `atlas_messaging_contacts_json`: rubrica `MessagingContact`.
//!   - `atlas_messaging_inbox_json`: ultimi messaggi Telegram in ingresso (`MAX_INBOX_ITEMS` = 40).
//! - **Vault cifrato AES-256-GCM**: `telegram_bot_token` (mai esposto in chiaro verso la UI).
//!
//! # Guardrail di sicurezza e privacy
//! - **Conferma esplicita invio**: quando `require_confirm_send = true` (default),
//!   `send_quick_message` blocca l'invio e restituisce `requires_confirmation: true`
//!   finché l'utente non approva destinatario e anteprima.
//! - **Whitelist file locali**: la ricerca su filesystem passa esclusivamente tramite
//!   `DeviceControlService::search_local_files` / `read_local_file`.
//! - **Timeout HTTP**: ogni chiamata alla Telegram Bot API usa `HTTP_TIMEOUT_SECS` (12 s).
//! - **Nessuna fuga di segreti**: `get_messaging_state` restituisce solo il booleano
//!   `telegram_token_saved`, mai il token grezzo.

use crate::device_control::DeviceControlService;
use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, GmailSummary, IncomingMessageItem, MeetingActionItem, MeetingRecord,
    MessagingConfig, MessagingConfigPatch, MessagingContact, MessagingState, SemanticMemoryHit,
    SendMessageResult,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;
use uuid::Uuid;

// ============================================================================
// 1. Costanti & Configurazione Persistita
// ============================================================================

/// Chiave `kv_meta` per l'elenco JSON dei verbali di riunione/note vocali.
const META_MEETINGS_JSON: &str = "atlas_meetings_json";
/// Chiave `kv_meta` per la configurazione non segreta dei canali di messaggistica.
const META_MSG_CFG_JSON: &str = "atlas_messaging_cfg_json";
/// Chiave `kv_meta` per la rubrica dei contatti Telegram/WhatsApp.
const META_MSG_CONTACTS_JSON: &str = "atlas_messaging_contacts_json";
/// Chiave `kv_meta` per i messaggi Telegram ricevuti tramite polling `getUpdates`.
const META_MSG_INBOX_JSON: &str = "atlas_messaging_inbox_json";
/// Limite massimo di verbali mantenuti in testa alla cronologia SQLite.
const MAX_MEETINGS: usize = 40;
/// Limite massimo di messaggi in ingresso conservati nell'inbox Telegram locale.
const MAX_INBOX_ITEMS: usize = 40;
/// Timeout HTTP (in secondi) per le chiamate verso `api.telegram.org`.
const HTTP_TIMEOUT_SECS: u64 = 12;

/// Configurazione messaggistica serializzata in chiaro in SQLite (senza token segreti).
///
/// Il `telegram_bot_token` è volutamente escluso da questa struct perché salvato
/// separatamente nel Vault cifrato AES-256-GCM.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct StoredMessagingConfig {
    /// Abilita il canale Telegram Bot API.
    telegram_enabled: bool,
    /// Chat ID Telegram di ripiego usato se il destinatario non viene specificato.
    telegram_default_chat_id: String,
    /// Prefisso telefonico internazionale predefinito per i numeri WhatsApp locali (es. `+39`).
    whatsapp_default_country_code: String,
    /// Guardrail di sicurezza: impone conferma esplicita prima di ogni invio o apertura link.
    require_confirm_send: bool,
    /// Data/ora leggibile dell'ultima sincronizzazione riuscita con Telegram `getUpdates`.
    last_sync: Option<String>,
}

impl Default for StoredMessagingConfig {
    fn default() -> Self {
        Self {
            telegram_enabled: false,
            telegram_default_chat_id: String::new(),
            whatsapp_default_country_code: "+39".to_string(),
            require_confirm_send: true,
            last_sync: None,
        }
    }
}

// ============================================================================
// 2. Helper Puri (Tokenizzazione Semantica, Parsing Riunioni, Telefono)
// ============================================================================

/// Restituisce l'elenco di stop-word italiane e inglesi escluse dal ranking semantico.
fn stop_words() -> &'static [&'static str] {
    &[
        "il", "lo", "la", "i", "gli", "le", "un", "uno", "una", "di", "a", "da", "in", "con",
        "su", "per", "tra", "fra", "che", "chi", "cui", "e", "o", "ma", "se", "non", "piu",
        "dei", "degli", "delle", "del", "della", "dello", "al", "alla", "allo", "nel", "nella",
        "the", "and", "for", "with", "this", "that", "from", "sono", "siamo", "come", "dove",
        "quando", "quali", "cosa", "sui", "sulle", "suo", "mia", "mio",
    ]
}

/// Estrae token semantici normalizzati rimuovendo punteggiatura, stop-word e duplicati.
///
/// Scarta i termini con meno di 3 caratteri per ridurre il rumore nella ricerca
/// trasversale multi-sorgente.
pub fn tokenize_semantic(text: &str) -> Vec<String> {
    let stops = stop_words();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() >= 3)
    {
        if !stops.contains(&raw) && seen.insert(raw.to_string()) {
            out.push(raw.to_string());
        }
    }
    out
}

/// Calcola uno score di rilevanza normalizzato `0.0..=100.0` tra query e documento.
///
/// Somma tre segnali e satura a `100.0`:
/// - `+36.0` se la query completa compare esattamente in titolo o corpo;
/// - `+18.0` per ogni token presente nel titolo, `+11.0` se presente solo nel corpo;
/// - fino a `+35.0` proporzionale alla frazione di token della query soddisfatti (`matched / len`).
pub fn compute_semantic_score(
    query_tokens: &[String],
    raw_query: &str,
    title: &str,
    body: &str,
) -> f64 {
    if query_tokens.is_empty() && raw_query.trim().is_empty() {
        return 0.0;
    }
    let title_lower = title.to_lowercase();
    let body_lower = body.to_lowercase();
    let combined = format!("{title_lower}\n{body_lower}");
    let q_lower = raw_query.trim().to_lowercase();

    let mut score = 0.0_f64;
    if !q_lower.is_empty() && combined.contains(&q_lower) {
        score += 36.0;
    }

    if !query_tokens.is_empty() {
        let mut matched = 0usize;
        for tok in query_tokens {
            if title_lower.contains(tok) {
                score += 18.0;
                matched += 1;
            } else if body_lower.contains(tok) {
                score += 11.0;
                matched += 1;
            }
        }
        let ratio = (matched as f64) / (query_tokens.len() as f64);
        score += ratio * 35.0;
    }

    score.min(100.0)
}

/// Compatta gli spazi multipli di un testo e lo tronca a `max_chars` caratteri Unicode.
fn make_snippet(text: &str, max_chars: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped: String = clean.chars().take(max_chars).collect();
    if clean.chars().count() > max_chars {
        format!("{clipped}...")
    } else {
        clipped
    }
}

/// Estrae sintesi, decisioni e punti d'azione in modo deterministico da una trascrizione.
///
/// Usato sia come analisi offline immediata sia come fallback se il modello AI non è
/// disponibile o produce JSON non valido.
/// - Suddivide il testo per fine frase (`\n`, `.`, `!`, `?`) ignorando frammenti < 4 caratteri.
/// - Rileva fino a 8 **decisioni** e fino a 12 **azioni** tramite marcatori lessicali italiani.
/// - Inferisce una scadenza approssimata (`Domani`, `Oggi`, `Questa settimana`) se citata.
/// - Usa le prime 3 frasi come sintesi testuale di default.
pub fn extract_meeting_structure_offline(
    title: &str,
    transcript: &str,
) -> (String, Vec<String>, Vec<MeetingActionItem>) {
    let sentences: Vec<String> = transcript
        .split(['\n', '.', '!', '?'])
        .map(str::trim)
        .filter(|s| s.chars().count() >= 4)
        .map(str::to_string)
        .collect();

    let decision_markers = [
        "deciso",
        "approvato",
        "concordato",
        "confermato",
        "scelto",
        "stabilito",
        "ok per",
    ];
    let action_markers = [
        "[ ]",
        "todo",
        "azione:",
        "da fare",
        "inviare",
        "preparare",
        "verificare",
        "controllare",
        "entro",
        "aggiornare",
        "chiamare",
        "scrivere",
        "completare",
    ];

    let mut decisions = Vec::new();
    let mut actions = Vec::new();

    for line in &sentences {
        let lower = line.to_lowercase();
        let clean_line = line
            .trim_start_matches(['-', '*', '•', ' '])
            .trim_start_matches("[ ]")
            .trim()
            .to_string();
        if clean_line.is_empty() {
            continue;
        }
        if decision_markers.iter().any(|m| lower.contains(m)) && decisions.len() < 8 {
            decisions.push(clean_line.clone());
        }
        if action_markers.iter().any(|m| lower.contains(m)) && actions.len() < 12 {
            let due_hint = if lower.contains("domani") {
                "Domani".to_string()
            } else if lower.contains("oggi") {
                "Oggi".to_string()
            } else if lower.contains("venerd") || lower.contains("settimana") {
                "Questa settimana".to_string()
            } else {
                String::new()
            };
            actions.push(MeetingActionItem {
                id: format!("act_{}", &Uuid::new_v4().to_string()[..8]),
                text: clean_line,
                owner: "Io".to_string(),
                due_hint,
                exported_to_task: false,
                saved_as_note: false,
            });
        }
    }

    let summary = if sentences.is_empty() {
        format!("Verbale '{}': nessun contenuto testuale analizzabile.", title.trim())
    } else {
        sentences
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(". ")
    };

    (summary, decisions, actions)
}

/// Normalizza un recapito telefonico e costruisce il deep-link gratuito `https://wa.me/<numero>`.
///
/// Gestisce numeri già internazionali (`+...` o `00...`) e numeri locali a cui antepone
/// le cifre di `default_country` (se non già presenti). Rifiuta input con meno di 7 cifre
/// e applica `urlencoding::encode` al testo del messaggio.
pub fn build_whatsapp_deeplink(raw_recipient: &str, default_country: &str, text: &str) -> Result<String, String> {
    let cleaned_raw = raw_recipient.trim();
    if cleaned_raw.is_empty() {
        return Err("Numero WhatsApp destinatario obbligatorio.".to_string());
    }
    let has_intl = cleaned_raw.starts_with('+') || cleaned_raw.starts_with("00");
    let mut digits: String = cleaned_raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if cleaned_raw.starts_with("00") && digits.len() > 2 {
        digits = digits[2..].to_string();
    } else if !has_intl {
        let prefix: String = default_country.chars().filter(|c| c.is_ascii_digit()).collect();
        if !prefix.is_empty() && !digits.starts_with(&prefix) {
            digits = format!("{prefix}{digits}");
        }
    }
    if digits.len() < 7 {
        return Err("Numero WhatsApp non valido: inserisci almeno 7 cifre.".to_string());
    }
    Ok(format!(
        "https://wa.me/{digits}?text={}",
        urlencoding::encode(text.trim())
    ))
}

// ============================================================================
// 3. Servizio Unificato KnowledgeCommsService
// ============================================================================

/// Servizio che raggruppa memoria semantica trasversale, verbali riunioni e messaggistica.
///
/// Mantiene un `reqwest::Client` condiviso (con connection pool riutilizzato) per le
/// chiamate asincrone alla Telegram Bot API.
#[derive(Debug, Clone)]
pub struct KnowledgeCommsService {
    /// Client HTTP condiviso per le richieste verso `api.telegram.org`.
    client: reqwest::Client,
}

impl KnowledgeCommsService {
    /// Crea una nuova istanza del servizio riutilizzando il client HTTP fornito.
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }

    // ------------------------------------------------------------------------
    // Memoria Semantica Trasversale
    // ------------------------------------------------------------------------

    /// Esegue la scansione trasversale su tutte le fonti personali autorizzate di ATLAS.
    ///
    /// Sorgenti interrogate (deduplicate tramite coppia `(source_kind, id)`):
    /// 1. Appunti della sessione attiva (`mem.fatti`);
    /// 2. Chat salvate con relativi appunti e messaggi (`mem.chat_salvate`);
    /// 3. Verbali di riunioni e note vocali (`list_meetings`);
    /// 4. File locali in whitelist (`DeviceControlService`, anteprima fino a 2200 char);
    /// 5. Indice RAG SQLite FTS5 (`rag_chunks_fts` con ranking `bm25`, se popolato);
    /// 6. Email recenti Workspace passate dal chiamante.
    ///
    /// Restituisce `(hits_ordinati_per_score, riepilogo_sorgenti_scansionate)`.
    pub fn search_cross_memory(
        &self,
        store: &MemoriaStore,
        device_control: &DeviceControlService,
        emails: &[GmailSummary],
        query: &str,
        limit: usize,
    ) -> (Vec<SemanticMemoryHit>, Vec<String>) {
        let q = query.trim();
        let tokens = tokenize_semantic(q);
        let max_hits = limit.clamp(1, 30);
        let mut hits: Vec<SemanticMemoryHit> = Vec::new();
        let mut sources_scanned = Vec::new();
        let mut dedup: HashSet<(String, String)> = HashSet::new();

        let mem = store.carica();

        // 1) Appunti della sessione corrente
        sources_scanned.push(format!("Appunti ({})", mem.fatti.len()));
        for f in &mem.fatti {
            let score = compute_semantic_score(&tokens, q, "Appunto", &f.testo);
            if score > 0.0 && dedup.insert(("note".to_string(), f.id.to_string())) {
                hits.push(SemanticMemoryHit {
                    source_kind: "note".to_string(),
                    id: f.id.to_string(),
                    title: format!("Appunto · {}", f.data),
                    snippet: make_snippet(&f.testo, 220),
                    date: f.data.clone(),
                    score,
                    origin_detail: "Memoria locale".to_string(),
                });
            }
        }

        // 2) Cronologia chat salvate e relativi appunti
        sources_scanned.push(format!("Chat salvate ({})", mem.chat_salvate.len()));
        for chat in &mem.chat_salvate {
            let corpus = format!(
                "{}\n{}\n{}",
                chat.titolo,
                chat.appunti
                    .iter()
                    .map(|a| a.testo.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                chat.messaggi
                    .iter()
                    .map(|m| m.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            let score = compute_semantic_score(&tokens, q, &chat.titolo, &corpus);
            if score > 0.0 && dedup.insert(("chat".to_string(), chat.id.clone())) {
                hits.push(SemanticMemoryHit {
                    source_kind: "chat".to_string(),
                    id: chat.id.clone(),
                    title: chat.titolo.clone(),
                    snippet: make_snippet(&corpus, 220),
                    date: chat.aggiornata_il.clone(),
                    score,
                    origin_detail: format!("{} messaggi", chat.messaggi.len()),
                });
            }
        }

        // 3) Riunioni e note vocali salvate
        let meetings = self.list_meetings(store);
        sources_scanned.push(format!("Riunioni ({})", meetings.len()));
        for mtg in &meetings {
            let corpus = format!(
                "{}\n{}\n{}",
                mtg.summary,
                mtg.decisions.join(" "),
                mtg.transcript
            );
            let score = compute_semantic_score(&tokens, q, &mtg.title, &corpus);
            if score > 0.0 && dedup.insert(("meeting".to_string(), mtg.id.clone())) {
                hits.push(SemanticMemoryHit {
                    source_kind: "meeting".to_string(),
                    id: mtg.id.clone(),
                    title: mtg.title.clone(),
                    snippet: make_snippet(&corpus, 220),
                    date: mtg.created_at.clone(),
                    score,
                    origin_detail: format!("{} azioni", mtg.action_items.len()),
                });
            }
        }

        // 4) File locali autorizzati in whitelist
        let file_res = device_control.search_local_files(store, q, 8);
        sources_scanned.push(format!("File locali ({})", file_res.files.len()));
        for file in &file_res.files {
            let content_preview = if file.readable_text {
                device_control
                    .read_local_file(store, &file.path, Some(2200))
                    .map(|r| r.content)
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let score = compute_semantic_score(&tokens, q, &file.name, &content_preview)
                .max(32.0);
            if dedup.insert(("local_file".to_string(), file.path.clone())) {
                hits.push(SemanticMemoryHit {
                    source_kind: "local_file".to_string(),
                    id: file.path.clone(),
                    title: file.name.clone(),
                    snippet: if content_preview.is_empty() {
                        format!("Percorso autorizzato: {}", file.parent_dir)
                    } else {
                        make_snippet(&content_preview, 220)
                    },
                    date: file.modified_at.clone(),
                    score,
                    origin_detail: file.parent_dir.clone(),
                });
            }
        }

        // 4b) Chunk RAG indicizzati (PDF/DOCX/Markdown/Codice)
        // Usa ricerca full-text SQLite FTS5 con prefisso (`"termine"*`) per catturare varianti.
        let rag_hits: Vec<(String, String, String, String, f64)> = store
            .with_db(|conn| {
                let mut rows_out = Vec::new();
                let doc_count: i64 = conn
                    .query_row("SELECT COUNT(*) FROM rag_docs", [], |r| r.get(0))
                    .unwrap_or(0);
                if doc_count == 0 {
                    return Ok(rows_out);
                }
                // Rimuove eventuali virgolette interne per non rompere la sintassi MATCH di FTS5.
                let fts_tokens: Vec<String> = q
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .map(str::trim)
                    .filter(|s| s.chars().count() >= 2)
                    .take(8)
                    .map(|s| format!("\"{}\"*", s.replace('"', "")))
                    .collect();
                if !fts_tokens.is_empty() {
                    let fts_q = fts_tokens.join(" OR ");
                    if let Ok(mut stmt) = conn.prepare(
                        "SELECT c.doc_path, d.name, c.page_label, c.content, d.indexed_at
                         FROM rag_chunks_fts
                         JOIN rag_chunks c ON c.id = CAST(rag_chunks_fts.chunk_id AS INTEGER)
                         JOIN rag_docs d ON d.path = c.doc_path
                         WHERE rag_chunks_fts MATCH ?1
                         ORDER BY bm25(rag_chunks_fts) ASC
                         LIMIT 6",
                    ) {
                        if let Ok(mapped) = stmt.query_map(rusqlite::params![&fts_q], |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                                r.get::<_, String>(3)?,
                                r.get::<_, String>(4)?,
                            ))
                        }) {
                            for item in mapped.flatten() {
                                let sc = compute_semantic_score(&tokens, q, &item.1, &item.3).max(40.0);
                                rows_out.push((item.0, item.1, item.2, item.3, sc));
                            }
                        }
                    }
                }
                Ok(rows_out)
            })
            .unwrap_or_default();
        if !rag_hits.is_empty() {
            sources_scanned.push(format!("Indice RAG ({})", rag_hits.len()));
            for (doc_path, doc_name, page_label, content, score) in rag_hits {
                let key_id = format!("{doc_path}#{page_label}");
                if dedup.insert(("rag_doc".to_string(), key_id.clone())) {
                    hits.push(SemanticMemoryHit {
                        source_kind: "rag_doc".to_string(),
                        id: key_id,
                        title: format!("{doc_name} ({page_label})"),
                        snippet: make_snippet(&content, 220),
                        date: String::new(),
                        score,
                        origin_detail: doc_path,
                    });
                }
            }
        }

        // 5) Email recenti da Workspace (se passate)
        if !emails.is_empty() {
            sources_scanned.push(format!("Email Workspace ({})", emails.len()));
            for em in emails {
                let corpus = format!("Da: {}\nOggetto: {}\n{}", em.from, em.subject, em.snippet);
                let score = compute_semantic_score(&tokens, q, &em.subject, &corpus);
                if score > 0.0 && dedup.insert(("email".to_string(), em.id.clone())) {
                    hits.push(SemanticMemoryHit {
                        source_kind: "email".to_string(),
                        id: em.id.clone(),
                        title: em.subject.clone(),
                        snippet: make_snippet(&corpus, 220),
                        date: em.date.clone(),
                        score,
                        origin_detail: format!("{} · {}", em.provider, em.from),
                    });
                }
            }
        }

        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits.truncate(max_hits);
        (hits, sources_scanned)
    }

    /// Costruisce il prompt AI per sintetizzare una risposta incrociata dalle prime 10 fonti trovate.
    ///
    /// Vincola esplicitamente il modello a basarsi SOLO sulle evidenze fornite e a citare
    /// tipo e titolo della sorgente così da ridurre le allucinazioni.
    pub fn build_semantic_ai_prompt(&self, query: &str, hits: &[SemanticMemoryHit]) -> String {
        let mut lines = Vec::new();
        for (i, h) in hits.iter().take(10).enumerate() {
            lines.push(format!(
                "[{}] ({}) {} — {} [{}]",
                i + 1,
                h.source_kind.to_uppercase(),
                h.title,
                h.snippet,
                h.origin_detail
            ));
        }
        format!(
            "Rispondi in italiano alla domanda dell'utente incrociando SOLO queste evidenze provenienti dalle sue fonti personali.\n\
             Domanda: {}\n\nFonti trovate:\n{}\n\n\
             Fornisci una risposta chiara, concreta e cita tra parentesi il tipo/titolo della fonte quando utile.",
            query.trim(),
            lines.join("\n")
        )
    }

    // ------------------------------------------------------------------------
    // Trascrizione & Sintesi Riunioni / Note Vocali
    // ------------------------------------------------------------------------

    /// Carica l'elenco dei verbali salvati in SQLite (in ordine dal più recente).
    pub fn list_meetings(&self, store: &MemoriaStore) -> Vec<MeetingRecord> {
        if let Some(raw) = store.get_meta_value(META_MEETINGS_JSON) {
            if let Ok(items) = serde_json::from_str::<Vec<MeetingRecord>>(&raw) {
                return items;
            }
        }
        Vec::new()
    }

    /// Serializza e persiste i verbali di riunione in `kv_meta`.
    fn save_meetings(&self, store: &MemoriaStore, items: &[MeetingRecord]) -> AtlasResult<()> {
        let serialized = serde_json::to_string(items)
            .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione riunioni: {e}")))?;
        store.set_meta_value(META_MEETINGS_JSON, &serialized)
    }

    /// Costruisce il prompt AI per ottenere `summary`, `decisions` e `action_items` in JSON stretto.
    ///
    /// Tronca la trascrizione a `12.000` caratteri Unicode per contenere latenza e limiti di contesto.
    pub fn build_meeting_ai_prompt(&self, title: &str, transcript: &str) -> String {
        let clipped: String = transcript.trim().chars().take(12_000).collect();
        format!(
            "Analizza la trascrizione della riunione/nota vocale '{}' e restituisci esclusivamente JSON valido con questo schema:\n\
             {{\"summary\":\"...\",\"decisions\":[\"...\"],\"action_items\":[{{\"text\":\"...\",\"owner\":\"Io\",\"due_hint\":\"...\"}}]}}\n\n\
             Trascrizione:\n{}",
            title.trim(),
            clipped
        )
    }

    /// Effettua il parsing tollerante del JSON restituito dall'AI per un verbale riunione.
    ///
    /// Rimuove eventuali recinzioni Markdown (` ```json ... ``` `) prima del parsing e
    /// restituisce `None` se la risposta non è JSON valido o il campo `summary` è vuoto,
    /// consentendo al chiamante di ripiegare su `extract_meeting_structure_offline`.
    pub fn parse_meeting_ai_json(
        &self,
        raw: &str,
    ) -> Option<(String, Vec<String>, Vec<MeetingActionItem>)> {
        let cleaned = raw
            .trim()
            .trim_start_matches("```json")
            .trim_start_matches("```")
            .trim_end_matches("```")
            .trim();
        let val: Value = serde_json::from_str(cleaned).ok()?;
        let summary = val
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if summary.is_empty() {
            return None;
        }
        let decisions = val
            .get("decisions")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let actions = val
            .get("action_items")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let txt = item.get("text")?.as_str()?.trim().to_string();
                        if txt.is_empty() {
                            return None;
                        }
                        Some(MeetingActionItem {
                            id: format!("act_{}", &Uuid::new_v4().to_string()[..8]),
                            text: txt,
                            owner: item
                                .get("owner")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Io")
                                .trim()
                                .to_string(),
                            due_hint: item
                                .get("due_hint")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .trim()
                                .to_string(),
                            exported_to_task: false,
                            saved_as_note: false,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some((summary, decisions, actions))
    }

    /// Salva una nuova riunione sintetizzata in testa alla lista SQLite (troncata a `MAX_MEETINGS`).
    #[allow(clippy::too_many_arguments)]
    pub fn save_meeting_record(
        &self,
        store: &MemoriaStore,
        title: &str,
        transcript: &str,
        duration_sec: u64,
        summary: String,
        decisions: Vec<String>,
        action_items: Vec<MeetingActionItem>,
    ) -> AtlasResult<MeetingRecord> {
        let mut items = self.list_meetings(store);
        let clean_title = if title.trim().is_empty() {
            format!("Riunione {}", Local::now().format("%d/%m %H:%M"))
        } else {
            title.trim().to_string()
        };
        let record = MeetingRecord {
            id: format!("mtg_{}", &Uuid::new_v4().to_string()[..8]),
            title: clean_title,
            created_at: Local::now().format("%d/%m/%Y %H:%M").to_string(),
            duration_sec,
            transcript: transcript.trim().to_string(),
            summary,
            decisions,
            action_items,
        };
        items.insert(0, record.clone());
        items.truncate(MAX_MEETINGS);
        self.save_meetings(store, &items)?;
        Ok(record)
    }

    /// Elimina un verbale riunione tramite ID e restituisce l'elenco aggiornato.
    pub fn delete_meeting(&self, store: &MemoriaStore, id: &str) -> AtlasResult<Vec<MeetingRecord>> {
        let mut items = self.list_meetings(store);
        let before = items.len();
        items.retain(|m| m.id != id.trim());
        if items.len() == before {
            return Err(AtlasError::Messaggio("Verbale riunione non trovato.".to_string()));
        }
        self.save_meetings(store, &items)?;
        Ok(items)
    }

    /// Cerca una specifica azione all'interno di un verbale riunione restituendo entrambi i record.
    pub fn find_meeting_action(
        &self,
        store: &MemoriaStore,
        meeting_id: &str,
        action_id: &str,
    ) -> Option<(MeetingRecord, MeetingActionItem)> {
        let meetings = self.list_meetings(store);
        let mtg = meetings.into_iter().find(|m| m.id == meeting_id.trim())?;
        let act = mtg
            .action_items
            .iter()
            .find(|a| a.id == action_id.trim())?
            .clone();
        Some((mtg, act))
    }

    /// Segna un'azione di riunione come esportata verso task Workspace o nota locale.
    pub fn mark_action_exported(
        &self,
        store: &MemoriaStore,
        meeting_id: &str,
        action_id: &str,
        target: &str,
    ) -> AtlasResult<()> {
        let mut items = self.list_meetings(store);
        if let Some(mtg) = items.iter_mut().find(|m| m.id == meeting_id.trim()) {
            if let Some(act) = mtg.action_items.iter_mut().find(|a| a.id == action_id.trim()) {
                if target == "workspace_task" {
                    act.exported_to_task = true;
                } else {
                    act.saved_as_note = true;
                }
                self.save_meetings(store, &items)?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Messaggistica Istantanea (Telegram Bot API & WhatsApp Deep-Link)
    // ------------------------------------------------------------------------

    /// Carica la configurazione messaggistica non segreta da SQLite.
    fn load_msg_cfg(&self, store: &MemoriaStore) -> StoredMessagingConfig {
        if let Some(raw) = store.get_meta_value(META_MSG_CFG_JSON) {
            if let Ok(c) = serde_json::from_str::<StoredMessagingConfig>(&raw) {
                return c;
            }
        }
        StoredMessagingConfig::default()
    }

    /// Persiste la configurazione messaggistica non segreta in `kv_meta`.
    fn save_msg_cfg(&self, store: &MemoriaStore, cfg: &StoredMessagingConfig) -> AtlasResult<()> {
        let raw = serde_json::to_string(cfg)
            .map_err(|e| AtlasError::Messaggio(format!("Errore salvataggio config messaggistica: {e}")))?;
        store.set_meta_value(META_MSG_CFG_JSON, &raw)
    }

    /// Carica la rubrica dei contatti salvati per Telegram/WhatsApp.
    fn list_contacts(&self, store: &MemoriaStore) -> Vec<MessagingContact> {
        if let Some(raw) = store.get_meta_value(META_MSG_CONTACTS_JSON) {
            if let Ok(items) = serde_json::from_str::<Vec<MessagingContact>>(&raw) {
                return items;
            }
        }
        Vec::new()
    }

    /// Persiste la rubrica dei contatti in `kv_meta`.
    fn save_contacts(&self, store: &MemoriaStore, items: &[MessagingContact]) -> AtlasResult<()> {
        let raw = serde_json::to_string(items)
            .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione contatti: {e}")))?;
        store.set_meta_value(META_MSG_CONTACTS_JSON, &raw)
    }

    /// Carica i messaggi Telegram ricevuti in cache locale.
    fn list_inbox(&self, store: &MemoriaStore) -> Vec<IncomingMessageItem> {
        if let Some(raw) = store.get_meta_value(META_MSG_INBOX_JSON) {
            if let Ok(items) = serde_json::from_str::<Vec<IncomingMessageItem>>(&raw) {
                return items;
            }
        }
        Vec::new()
    }

    /// Persiste la cache locale dei messaggi Telegram in ingresso.
    fn save_inbox(&self, store: &MemoriaStore, items: &[IncomingMessageItem]) -> AtlasResult<()> {
        let raw = serde_json::to_string(items)
            .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione inbox: {e}")))?;
        store.set_meta_value(META_MSG_INBOX_JSON, &raw)
    }

    /// Restituisce lo stato pubblico della messaggistica senza mai esporre il token nel Vault.
    pub fn get_messaging_state(&self, store: &MemoriaStore) -> MessagingState {
        let stored = self.load_msg_cfg(store);
        let vault = store.get_vault_secrets();
        let token_saved = !vault.telegram_bot_token.trim().is_empty();
        MessagingState {
            config: MessagingConfig {
                telegram_enabled: stored.telegram_enabled,
                telegram_token_saved: token_saved,
                telegram_default_chat_id: stored.telegram_default_chat_id,
                whatsapp_default_country_code: stored.whatsapp_default_country_code,
                require_confirm_send: stored.require_confirm_send,
            },
            contacts: self.list_contacts(store),
            inbox: self.list_inbox(store),
            last_sync: stored.last_sync,
            status_message: if token_saved {
                "Canale Telegram configurato nel Vault; WhatsApp pronto tramite link protetto."
                    .to_string()
            } else {
                "Configura un Telegram Bot Token gratuito (o usa WhatsApp rapido) e conferma sempre prima di inviare."
                    .to_string()
            },
        }
    }

    /// Aggiorna preferenze messaggistica salvando l'eventuale Telegram Bot Token nel Vault AES-256-GCM.
    ///
    /// Se viene inserito un token non vuoto e il patch non specifica `telegram_enabled`,
    /// abilita automaticamente il canale Telegram per ridurre i passaggi di configurazione.
    pub fn update_messaging_config(
        &self,
        store: &MemoriaStore,
        patch: MessagingConfigPatch,
    ) -> AtlasResult<MessagingState> {
        let mut stored = self.load_msg_cfg(store);
        if let Some(en) = patch.telegram_enabled {
            stored.telegram_enabled = en;
        }
        if let Some(cid) = patch.telegram_default_chat_id {
            stored.telegram_default_chat_id = cid.trim().to_string();
        }
        if let Some(cc) = patch.whatsapp_default_country_code {
            let trimmed = cc.trim();
            if !trimmed.is_empty() {
                stored.whatsapp_default_country_code = trimmed.to_string();
            }
        }
        if let Some(req) = patch.require_confirm_send {
            stored.require_confirm_send = req;
        }
        if let Some(ref tok) = patch.telegram_bot_token {
            let clean_tok = tok.trim().to_string();
            store.update_vault_secrets(|v| {
                v.telegram_bot_token = clean_tok.clone();
            })?;
            if !clean_tok.is_empty() && patch.telegram_enabled.is_none() {
                stored.telegram_enabled = true;
            }
        }
        self.save_msg_cfg(store, &stored)?;
        Ok(self.get_messaging_state(store))
    }

    /// Crea o aggiorna un contatto nella rubrica Telegram/WhatsApp validando nome e recapito.
    pub fn upsert_contact(
        &self,
        store: &MemoriaStore,
        mut contact: MessagingContact,
    ) -> AtlasResult<Vec<MessagingContact>> {
        contact.name = contact.name.trim().to_string();
        contact.handle = contact.handle.trim().to_string();
        if contact.name.is_empty() || contact.handle.is_empty() {
            return Err(AtlasError::Messaggio(
                "Nome e recapito/chat_id del contatto sono obbligatori.".to_string(),
            ));
        }
        contact.channel = if contact.channel.trim().eq_ignore_ascii_case("whatsapp") {
            "whatsapp".to_string()
        } else {
            "telegram".to_string()
        };
        let mut items = self.list_contacts(store);
        let clean_id = contact.id.trim().to_string();
        if clean_id.is_empty() {
            contact.id = format!("cnt_{}", &Uuid::new_v4().to_string()[..8]);
            items.push(contact);
        } else if let Some(pos) = items.iter().position(|c| c.id == clean_id) {
            items[pos] = contact;
        } else {
            items.push(contact);
        }
        self.save_contacts(store, &items)?;
        Ok(items)
    }

    /// Elimina un contatto dalla rubrica tramite ID.
    pub fn delete_contact(
        &self,
        store: &MemoriaStore,
        id: &str,
    ) -> AtlasResult<Vec<MessagingContact>> {
        let mut items = self.list_contacts(store);
        let before = items.len();
        items.retain(|c| c.id != id.trim());
        if items.len() == before {
            return Err(AtlasError::Messaggio("Contatto non trovato.".to_string()));
        }
        self.save_contacts(store, &items)?;
        Ok(items)
    }

    /// Sincronizza gli ultimi messaggi testuali in ingresso dal Bot Telegram tramite `getUpdates`.
    ///
    /// - Deduplica i messaggi usando `tg_<message_id>` per evitare duplicati tra polling successivi.
    /// - Aggiunge automaticamente alla rubrica i nuovi mittenti rilevati.
    /// - Tronca la cronologia locale a `MAX_INBOX_ITEMS` e aggiorna `last_sync`.
    pub async fn sync_telegram_inbox(&self, store: &MemoriaStore) -> AtlasResult<MessagingState> {
        let mut stored = self.load_msg_cfg(store);
        let token = store.get_vault_secrets().telegram_bot_token.trim().to_string();
        if token.is_empty() {
            return Err(AtlasError::Messaggio(
                "Configura prima il Telegram Bot Token nel pannello Messaggistica.".to_string(),
            ));
        }

        let url = format!("https://api.telegram.org/bot{token}/getUpdates?limit=25");
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let payload: Value = resp.json().await?;
        if payload.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            let desc = payload
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("Errore Telegram Bot API");
            return Err(AtlasError::Messaggio(desc.to_string()));
        }

        let mut inbox = self.list_inbox(store);
        let mut existing_ids: HashSet<String> = inbox.iter().map(|m| m.id.clone()).collect();
        let mut contacts = self.list_contacts(store);

        if let Some(updates) = payload.get("result").and_then(|v| v.as_array()) {
            // Itera al contrario per inserire in testa i messaggi più recenti.
            for upd in updates.iter().rev() {
                let msg = match upd.get("message").or_else(|| upd.get("edited_message")) {
                    Some(m) => m,
                    None => continue,
                };
                // Ignora aggiornamenti non testuali (sticker, foto senza didascalia, eventi servizio).
                let text = msg.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
                if text.is_empty() {
                    continue;
                }
                let msg_id = msg
                    .get("message_id")
                    .and_then(|v| v.as_i64())
                    .map(|n| format!("tg_{n}"))
                    .unwrap_or_else(|| format!("tg_{}", Uuid::new_v4()));
                let chat_id = msg
                    .get("chat")
                    .and_then(|c| c.get("id"))
                    .and_then(|v| v.as_i64())
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                if chat_id.is_empty() || existing_ids.contains(&msg_id) {
                    continue;
                }
                let first_name = msg
                    .get("from")
                    .and_then(|f| f.get("first_name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Utente Telegram");
                let username = msg
                    .get("from")
                    .and_then(|f| f.get("username"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let sender_name = if username.is_empty() {
                    first_name.to_string()
                } else {
                    format!("{first_name} (@{username})")
                };

                existing_ids.insert(msg_id.clone());
                inbox.insert(
                    0,
                    IncomingMessageItem {
                        id: msg_id,
                        channel: "telegram".to_string(),
                        sender_name: sender_name.clone(),
                        chat_id: chat_id.clone(),
                        text: text.to_string(),
                        timestamp: Local::now().format("%d/%m %H:%M").to_string(),
                        reply_draft: None,
                    },
                );

                // Auto-arricchimento rubrica: salva il chat_id Telegram se mai visto prima.
                if !contacts
                    .iter()
                    .any(|c| c.channel == "telegram" && c.handle == chat_id)
                {
                    contacts.push(MessagingContact {
                        id: format!("cnt_{}", &Uuid::new_v4().to_string()[..8]),
                        name: first_name.to_string(),
                        channel: "telegram".to_string(),
                        handle: chat_id,
                        notes: "Rilevato da Telegram inbox".to_string(),
                    });
                }
            }
        }

        inbox.truncate(MAX_INBOX_ITEMS);
        stored.last_sync = Some(Local::now().format("%d/%m/%Y %H:%M").to_string());
        self.save_inbox(store, &inbox)?;
        self.save_contacts(store, &contacts)?;
        self.save_msg_cfg(store, &stored)?;
        Ok(self.get_messaging_state(store))
    }

    /// Prepara o invia un messaggio rapido su Telegram o WhatsApp applicando il guardrail di conferma.
    ///
    /// - Se `recipient` è vuoto e il canale è `telegram`, usa `telegram_default_chat_id`.
    /// - Se `require_confirm_send` è attivo e `confirmed == false`, non effettua alcun invio né
    ///   genera link esterni ma restituisce `requires_confirmation: true` con l'anteprima.
    /// - Per `whatsapp` restituisce un deep-link sicuro `https://wa.me/...` da aprire nel browser/app.
    /// - Per `telegram` esegue POST a `sendMessage` con il token letto dal Vault cifrato.
    pub async fn send_quick_message(
        &self,
        store: &MemoriaStore,
        channel: &str,
        recipient: &str,
        text: &str,
        confirmed: bool,
    ) -> SendMessageResult {
        let cfg = self.load_msg_cfg(store);
        let clean_channel = if channel.trim().eq_ignore_ascii_case("whatsapp") {
            "whatsapp".to_string()
        } else {
            "telegram".to_string()
        };
        let clean_text = text.trim().to_string();
        let mut target_recipient = recipient.trim().to_string();
        if target_recipient.is_empty() && clean_channel == "telegram" {
            target_recipient = cfg.telegram_default_chat_id.clone();
        }

        if target_recipient.is_empty() || clean_text.is_empty() {
            return SendMessageResult {
                ok: false,
                requires_confirmation: false,
                channel: clean_channel,
                recipient: target_recipient,
                preview_text: clean_text,
                external_url: None,
                message: "Destinatario e testo del messaggio sono obbligatori.".to_string(),
            };
        }

        if cfg.require_confirm_send && !confirmed {
            return SendMessageResult {
                ok: false,
                requires_confirmation: true,
                channel: clean_channel.clone(),
                recipient: target_recipient.clone(),
                preview_text: clean_text,
                external_url: None,
                message: format!(
                    "Conferma richiesta prima di inviare su {} a '{}'.",
                    clean_channel.to_uppercase(),
                    target_recipient
                ),
            };
        }

        if clean_channel == "whatsapp" {
            return match build_whatsapp_deeplink(
                &target_recipient,
                &cfg.whatsapp_default_country_code,
                &clean_text,
            ) {
                Ok(url) => SendMessageResult {
                    ok: true,
                    requires_confirmation: false,
                    channel: clean_channel,
                    recipient: target_recipient,
                    preview_text: clean_text,
                    external_url: Some(url),
                    message: "Messaggio WhatsApp pronto: apertura chat sicura tramite link ufficiale."
                        .to_string(),
                },
                Err(msg) => SendMessageResult {
                    ok: false,
                    requires_confirmation: false,
                    channel: clean_channel,
                    recipient: target_recipient,
                    preview_text: clean_text,
                    external_url: None,
                    message: msg,
                },
            };
        }

        let token = store.get_vault_secrets().telegram_bot_token.trim().to_string();
        if token.is_empty() {
            return SendMessageResult {
                ok: false,
                requires_confirmation: false,
                channel: clean_channel,
                recipient: target_recipient,
                preview_text: clean_text,
                external_url: None,
                message: "Telegram Bot Token mancante nel Vault.".to_string(),
            };
        }

        let url = format!("https://api.telegram.org/bot{token}/sendMessage");
        let body = serde_json::json!({
            "chat_id": target_recipient,
            "text": clean_text,
        });
        match self
            .client
            .post(&url)
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await
        {
            Ok(resp) => match resp.json::<Value>().await {
                Ok(json) if json.get("ok").and_then(|v| v.as_bool()) == Some(true) => {
                    SendMessageResult {
                        ok: true,
                        requires_confirmation: false,
                        channel: clean_channel,
                        recipient: target_recipient,
                        preview_text: clean_text,
                        external_url: None,
                        message: "Messaggio Telegram inviato con successo.".to_string(),
                    }
                }
                Ok(json) => SendMessageResult {
                    ok: false,
                    requires_confirmation: false,
                    channel: clean_channel,
                    recipient: target_recipient,
                    preview_text: clean_text,
                    external_url: None,
                    message: json
                        .get("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Errore Telegram sendMessage")
                        .to_string(),
                },
                Err(e) => SendMessageResult {
                    ok: false,
                    requires_confirmation: false,
                    channel: clean_channel,
                    recipient: target_recipient,
                    preview_text: clean_text,
                    external_url: None,
                    message: format!("Risposta Telegram non valida: {e}"),
                },
            },
            Err(e) => SendMessageResult {
                ok: false,
                requires_confirmation: false,
                channel: clean_channel,
                recipient: target_recipient,
                preview_text: clean_text,
                external_url: None,
                message: format!("Connessione Telegram fallita: {e}"),
            },
        }
    }
}

// ============================================================================
// 4. Unit Test Offline
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_kc_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_kc_test_{}", Uuid::new_v4()))
    }

    #[test]
    fn test_memoria_semantica_scoring_e_cross_source() {
        let dir = temp_kc_dir();
        let store = MemoriaStore::new(&dir);
        let device_control = DeviceControlService::new();
        let svc = KnowledgeCommsService::new(reqwest::Client::new());

        store.aggiungi_fatto("Verificare contratto fornitore energia entro venerdì per progetto Apollo");
        svc.save_meeting_record(
            &store,
            "Allineamento Apollo",
            "Abbiamo deciso di inviare il preventivo energia aggiornato.",
            320,
            "Allineamento sui costi Apollo".to_string(),
            vec!["Approvare preventivo".to_string()],
            vec![],
        )
        .unwrap();

        let emails = vec![GmailSummary {
            id: "em1".to_string(),
            provider: "google".to_string(),
            thread_id: "t1".to_string(),
            from: "fornitore@example.com".to_string(),
            subject: "Offerta energia progetto Apollo".to_string(),
            date: "2026-12-14".to_string(),
            snippet: "In allegato il dettaglio costi aggiornato".to_string(),
            unread: true,
        }];

        let (hits, scanned) = svc.search_cross_memory(
            &store,
            &device_control,
            &emails,
            "progetto Apollo energia",
            10,
        );
        assert!(scanned.len() >= 4);
        assert!(hits.iter().any(|h| h.source_kind == "note"));
        assert!(hits.iter().any(|h| h.source_kind == "meeting"));
        assert!(hits.iter().any(|h| h.source_kind == "email"));
        assert!(hits[0].score > 25.0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_riunioni_estrazione_deterministica_e_persistenza() {
        let dir = temp_kc_dir();
        let store = MemoriaStore::new(&dir);
        let svc = KnowledgeCommsService::new(reqwest::Client::new());

        let transcript = "Oggi abbiamo analizzato la release mobile.\n\
                          Abbiamo deciso di mantenere il backup automatico ogni 30 minuti.\n\
                          - [ ] Preparare le note di rilascio entro domani.\n\
                          Verificare i test iOS su GitHub Actions.";
        let (summary, decisions, actions) =
            extract_meeting_structure_offline("Standup Release", transcript);
        assert!(summary.contains("release mobile"));
        assert_eq!(decisions.len(), 1);
        assert!(actions.len() >= 2);

        let saved = svc
            .save_meeting_record(&store, "Standup Release", transcript, 420, summary, decisions, actions)
            .unwrap();
        let list = svc.list_meetings(&store);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, saved.id);

        svc.mark_action_exported(&store, &saved.id, &saved.action_items[0].id, "note")
            .unwrap();
        let updated = svc.list_meetings(&store);
        assert!(updated[0].action_items[0].saved_as_note);

        let after_del = svc.delete_meeting(&store, &saved.id).unwrap();
        assert!(after_del.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_messaggistica_guardrail_conferma_e_whatsapp_deeplink() {
        let dir = temp_kc_dir();
        let store = MemoriaStore::new(&dir);
        let svc = KnowledgeCommsService::new(reqwest::Client::new());

        svc.update_messaging_config(
            &store,
            MessagingConfigPatch {
                telegram_bot_token: Some("123456:FAKE_TOKEN".to_string()),
                require_confirm_send: Some(true),
                whatsapp_default_country_code: Some("+39".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        let state = svc.get_messaging_state(&store);
        assert!(state.config.telegram_token_saved);
        assert!(state.config.require_confirm_send);

        // Senza conferma esplicita deve bloccarsi chiedendo conferma
        let blocked = svc
            .send_quick_message(&store, "whatsapp", "3331234567", "Arrivo tra 10 min", false)
            .await;
        assert!(!blocked.ok);
        assert!(blocked.requires_confirmation);

        // Con conferma esplicita genera link wa.me con prefisso +39
        let allowed = svc
            .send_quick_message(&store, "whatsapp", "3331234567", "Arrivo tra 10 min", true)
            .await;
        assert!(allowed.ok);
        let url = allowed.external_url.unwrap();
        assert!(url.starts_with("https://wa.me/393331234567?text="));

        let _ = fs::remove_dir_all(&dir);
    }
}
