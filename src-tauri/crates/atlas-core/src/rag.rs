//! ATLAS Core - RAG Locale & Indicizzazione Documenti (Fase 15)
//!
//! Indicizza in modo incrementale i documenti nelle cartelle autorizzate
//! (PDF, DOCX, Markdown, CSV, JSON, testi e codice) dentro SQLite (`rag_docs`,
//! `rag_chunks`, `rag_chunks_fts`), combinando ricerca BM25 FTS5 con eventuale
//! embedding locale gratuito su Ollama (`/api/embed` / `/api/embeddings`)
//! e fallback 100% offline basato su densità TF locale.

use crate::device_control::{validate_path_in_allowed_dirs, DeviceControlService};
use crate::models::{discover_local_models, normalize_local_api_base};
use crate::storage::{format_iso_date_time_now, MemoriaStore};
use crate::types::{
    AtlasError, AtlasResult, Impostazioni, RagChunkHit, RagDocumentInfo, RagIndexResult,
    RagIndexStatus, RagSearchResult,
};
use crate::workspace::{extract_docx_text_from_bytes, extract_pdf_text_lossy};
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

// ============================================================================
// 1. Costanti Limiti Scansione & Chunking
// ============================================================================

const MAX_SCAN_DEPTH: usize = 5;
const MAX_INDEXED_FILES: usize = 400;
const MAX_DOC_BYTES: u64 = 4 * 1024 * 1024;
const CHUNK_TARGET_CHARS: usize = 900;
const CHUNK_OVERLAP_CHARS: usize = 140;
const MAX_CHUNKS_PER_DOC: usize = 120;
const EMBED_BATCH_SIZE: usize = 16;

// ============================================================================
// 2. Tipi Interni di Estrazione
// ============================================================================

#[derive(Debug, Clone)]
struct ExtractedSegment {
    page_label: String,
    text: String,
}

#[derive(Debug, Clone)]
struct PreparedChunk {
    chunk_index: usize,
    page_label: String,
    content: String,
    embedding: Option<Vec<f32>>,
}

// ============================================================================
// 3. Servizio Principale `RagService`
// ============================================================================

pub struct RagService {
    client: reqwest::Client,
}

impl RagService {
    /** Crea una nuova istanza del servizio RAG locale riutilizzando il client HTTP condiviso. */
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }

    /** Restituisce lo stato attuale dell'indice RAG e l'elenco dei documenti indicizzati. */
    pub fn get_status(&self, store: &MemoriaStore, device: &DeviceControlService) -> AtlasResult<RagIndexStatus> {
        let imp = store.impostazioni();
        let allowed_dirs = device.get_allowed_dirs(store);
        store.with_db(|conn| {
            let total_chunks: usize = conn
                .query_row("SELECT COUNT(*) FROM rag_chunks", [], |row| row.get::<_, i64>(0))
                .unwrap_or(0)
                .max(0) as usize;
            let total_vectors: usize = conn
                .query_row(
                    "SELECT COUNT(*) FROM rag_chunks WHERE embedding_json IS NOT NULL AND embedding_json != ''",
                    [],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap_or(0)
                .max(0) as usize;

            let mut stmt = conn
                .prepare(
                    "SELECT path, name, ext, size_bytes, chunk_count, page_count, indexed_at
                     FROM rag_docs ORDER BY indexed_at DESC, name ASC",
                )
                .map_err(|e| AtlasError::Messaggio(format!("Errore lettura rag_docs: {e}")))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(RagDocumentInfo {
                        path: row.get(0)?,
                        name: row.get(1)?,
                        ext: row.get(2)?,
                        size_bytes: row.get::<_, i64>(3)?.max(0) as u64,
                        chunk_count: row.get::<_, i64>(4)?.max(0) as usize,
                        page_count: row.get::<_, i64>(5)?.max(0) as usize,
                        indexed_at: row.get(6)?,
                    })
                })
                .map_err(|e| AtlasError::Messaggio(format!("Errore query rag_docs: {e}")))?;

            let mut docs = Vec::new();
            for item in rows.flatten() {
                docs.push(item);
            }
            let embedding_model = conn
                .query_row(
                    "SELECT value FROM kv_meta WHERE key = 'rag_last_embedding_model'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .ok()
                .filter(|s| !s.trim().is_empty());

            Ok(RagIndexStatus {
                total_docs: docs.len(),
                total_chunks,
                total_vectors,
                allowed_dirs,
                auto_inject: imp.rag_auto_inject,
                embedding_model,
                docs,
            })
        })
    }

    /** Azzera completamente l'indice RAG locale lasciando intatte chat e memorie utente. */
    pub fn clear_index(&self, store: &MemoriaStore, device: &DeviceControlService) -> AtlasResult<RagIndexStatus> {
        store.with_db(|conn| {
            let tx = conn
                .transaction()
                .map_err(|e| AtlasError::Messaggio(format!("Errore transazione clear RAG: {e}")))?;
            tx.execute("DELETE FROM rag_chunks_fts", [])
                .map_err(|e| AtlasError::Messaggio(format!("Errore pulizia rag_chunks_fts: {e}")))?;
            tx.execute("DELETE FROM rag_chunks", [])
                .map_err(|e| AtlasError::Messaggio(format!("Errore pulizia rag_chunks: {e}")))?;
            tx.execute("DELETE FROM rag_docs", [])
                .map_err(|e| AtlasError::Messaggio(format!("Errore pulizia rag_docs: {e}")))?;
            tx.execute("DELETE FROM kv_meta WHERE key = 'rag_last_embedding_model'", [])
                .ok();
            tx.commit()
                .map_err(|e| AtlasError::Messaggio(format!("Errore commit clear RAG: {e}")))?;
            Ok(())
        })?;
        self.get_status(store, device)
    }

    /** Indicizza in modo incrementale i documenti supportati nelle cartelle autorizzate. */
    pub async fn index_allowed_dirs(
        &self,
        store: &MemoriaStore,
        device: &DeviceControlService,
        force: bool,
    ) -> AtlasResult<RagIndexResult> {
        let imp = store.impostazioni();
        let allowed_dirs = device.get_allowed_dirs(store);
        let candidates = collect_candidate_files(&allowed_dirs);

        // Rileva eventuale modello di embedding locale su Ollama
        let embedding_model = if imp.local_ai_enabled && !imp.local_ai_url.trim().is_empty() {
            match discover_local_models(&self.client, &imp.local_ai_url).await {
                Ok((_, embed_models, _)) => embed_models.into_iter().next(),
                Err(_) => None,
            }
        } else {
            None
        };

        let existing_stamps = store.with_db(|conn| {
            let mut map: HashMap<String, (String, u64)> = HashMap::new();
            let mut stmt = conn
                .prepare("SELECT path, modified_ns, size_bytes FROM rag_docs")
                .map_err(|e| AtlasError::Messaggio(format!("Errore lettura indici esistenti: {e}")))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?.max(0) as u64,
                    ))
                })
                .map_err(|e| AtlasError::Messaggio(format!("Errore query indici esistenti: {e}")))?;
            for (p, m, sz) in rows.flatten() {
                map.insert(p, (m, sz));
            }
            Ok(map)
        })?;

        let mut seen_paths: HashSet<String> = HashSet::new();
        let mut indexed_docs = 0usize;
        let mut skipped_docs = 0usize;
        let mut used_embeddings = false;

        for path in &candidates {
            let Ok(canon) = validate_path_in_allowed_dirs(path, &allowed_dirs) else {
                continue;
            };
            let norm_path = strip_win_extended(&canon.to_string_lossy());
            seen_paths.insert(norm_path.clone());

            let Ok(meta) = fs::metadata(&canon) else {
                continue;
            };
            let size_bytes = meta.len();
            if size_bytes == 0 || size_bytes > MAX_DOC_BYTES {
                continue;
            }
            let modified_ns = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos().to_string())
                .unwrap_or_else(|| "0".to_string());

            if !force {
                if let Some((prev_mod, prev_sz)) = existing_stamps.get(&norm_path) {
                    if prev_mod == &modified_ns && *prev_sz == size_bytes {
                        skipped_docs += 1;
                        continue;
                    }
                }
            }

            let ext = canon
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let name = canon
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| norm_path.clone());

            let Ok(bytes) = fs::read(&canon) else {
                continue;
            };
            let segments = extract_document_segments(&ext, &bytes);
            if segments.is_empty() {
                continue;
            }
            let page_count = segments.len();
            let raw_chunks = build_chunks_from_segments(&segments);
            if raw_chunks.is_empty() {
                continue;
            }

            let mut prepared: Vec<PreparedChunk> = raw_chunks
                .into_iter()
                .enumerate()
                .map(|(idx, (page_label, content))| PreparedChunk {
                    chunk_index: idx,
                    page_label,
                    content,
                    embedding: None,
                })
                .collect();

            if let Some(ref em_model) = embedding_model {
                let texts: Vec<&str> = prepared.iter().map(|c| c.content.as_str()).collect();
                if let Ok(vectors) =
                    fetch_ollama_embeddings(&self.client, &imp.local_ai_url, em_model, &texts).await
                {
                    if vectors.len() == prepared.len() {
                        for (c, vec_val) in prepared.iter_mut().zip(vectors) {
                            if !vec_val.is_empty() {
                                used_embeddings = true;
                                c.embedding = Some(vec_val);
                            }
                        }
                    }
                }
            }

            let now = format_iso_date_time_now();
            let chunk_count = prepared.len();
            store.with_db(|conn| {
                let tx = conn
                    .transaction()
                    .map_err(|e| AtlasError::Messaggio(format!("Errore transazione RAG doc: {e}")))?;
                // Rimuove eventuali chunk precedenti dello stesso file anche da FTS5
                {
                    let mut old_ids_stmt = tx
                        .prepare("SELECT id FROM rag_chunks WHERE doc_path = ?1")
                        .map_err(|e| AtlasError::Messaggio(format!("Errore query chunk vecchi: {e}")))?;
                    let old_ids: Vec<i64> = old_ids_stmt
                        .query_map(params![&norm_path], |row| row.get::<_, i64>(0))
                        .map_err(|e| AtlasError::Messaggio(format!("Errore map chunk vecchi: {e}")))?
                        .flatten()
                        .collect();
                    for cid in old_ids {
                        let _ = tx.execute(
                            "DELETE FROM rag_chunks_fts WHERE chunk_id = ?1",
                            params![cid.to_string()],
                        );
                    }
                }
                tx.execute("DELETE FROM rag_chunks WHERE doc_path = ?1", params![&norm_path])
                    .map_err(|e| AtlasError::Messaggio(format!("Errore delete chunk vecchi: {e}")))?;

                tx.execute(
                    "INSERT OR REPLACE INTO rag_docs
                     (path, name, ext, modified_ns, size_bytes, chunk_count, page_count, indexed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        &norm_path,
                        &name,
                        &ext,
                        &modified_ns,
                        size_bytes as i64,
                        chunk_count as i64,
                        page_count as i64,
                        &now
                    ],
                )
                .map_err(|e| AtlasError::Messaggio(format!("Errore salvataggio rag_docs: {e}")))?;

                for ch in &prepared {
                    let emb_json = ch
                        .embedding
                        .as_ref()
                        .and_then(|v| serde_json::to_string(v).ok());
                    tx.execute(
                        "INSERT INTO rag_chunks (doc_path, chunk_index, page_label, content, embedding_json)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            &norm_path,
                            ch.chunk_index as i64,
                            &ch.page_label,
                            &ch.content,
                            emb_json
                        ],
                    )
                    .map_err(|e| AtlasError::Messaggio(format!("Errore insert rag_chunks: {e}")))?;
                    let chunk_id = tx.last_insert_rowid();
                    tx.execute(
                        "INSERT INTO rag_chunks_fts (chunk_id, doc_name, page_label, content)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![chunk_id.to_string(), &name, &ch.page_label, &ch.content],
                    )
                    .map_err(|e| AtlasError::Messaggio(format!("Errore insert rag_chunks_fts: {e}")))?;
                }
                tx.commit()
                    .map_err(|e| AtlasError::Messaggio(format!("Errore commit RAG doc: {e}")))?;
                Ok(())
            })?;
            indexed_docs += 1;
        }

        // Pulizia file rimossi o fuori whitelist
        let mut removed_docs = 0usize;
        let stale_paths: Vec<String> = existing_stamps
            .keys()
            .filter(|p| !seen_paths.contains(*p))
            .cloned()
            .collect();
        if !stale_paths.is_empty() {
            store.with_db(|conn| {
                let tx = conn
                    .transaction()
                    .map_err(|e| AtlasError::Messaggio(format!("Errore transazione pulizia RAG: {e}")))?;
                for sp in &stale_paths {
                    let mut ids_stmt = tx
                        .prepare("SELECT id FROM rag_chunks WHERE doc_path = ?1")
                        .map_err(|e| AtlasError::Messaggio(format!("Errore query chunk stale: {e}")))?;
                    let ids: Vec<i64> = ids_stmt
                        .query_map(params![sp], |row| row.get::<_, i64>(0))
                        .map_err(|e| AtlasError::Messaggio(format!("Errore map chunk stale: {e}")))?
                        .flatten()
                        .collect();
                    for cid in ids {
                        let _ = tx.execute(
                            "DELETE FROM rag_chunks_fts WHERE chunk_id = ?1",
                            params![cid.to_string()],
                        );
                    }
                    tx.execute("DELETE FROM rag_chunks WHERE doc_path = ?1", params![sp])
                        .ok();
                    tx.execute("DELETE FROM rag_docs WHERE path = ?1", params![sp])
                        .ok();
                    removed_docs += 1;
                }
                tx.commit()
                    .map_err(|e| AtlasError::Messaggio(format!("Errore commit pulizia RAG: {e}")))?;
                Ok(())
            })?;
        }

        let em_to_save = embedding_model.clone().unwrap_or_default();
        let _ = store.set_meta_value("rag_last_embedding_model", &em_to_save);

        let total_chunks = store.with_db(|conn| {
            Ok(conn
                .query_row("SELECT COUNT(*) FROM rag_chunks", [], |row| row.get::<_, i64>(0))
                .unwrap_or(0)
                .max(0) as usize)
        })?;

        let msg = if candidates.is_empty() {
            "Nessun documento supportato trovato nelle cartelle autorizzate.".to_string()
        } else {
            format!(
                "Indice RAG aggiornato: {indexed_docs} indicizzati, {skipped_docs} invariati, {removed_docs} rimossi ({total_chunks} frammenti totali)."
            )
        };

        Ok(RagIndexResult {
            ok: true,
            indexed_docs,
            skipped_docs,
            removed_docs,
            total_chunks,
            used_embeddings,
            embedding_model,
            message: msg,
        })
    }

    /** Esegue ricerca ibrida locale (FTS5 BM25 + coseno vettori locali o TF fallback). */
    pub async fn search(
        &self,
        store: &MemoriaStore,
        imp: &Impostazioni,
        query: &str,
        limit: usize,
    ) -> AtlasResult<RagSearchResult> {
        let q = query.trim();
        let top_k = limit.clamp(1, 20);
        if q.is_empty() {
            return Ok(RagSearchResult {
                ok: true,
                query: String::new(),
                hits: Vec::new(),
                total_indexed_docs: 0,
                used_vectors: false,
                message: "Query vuota.".to_string(),
            });
        }

        let (total_indexed_docs, fts_candidates, vector_candidates, last_embed_model) =
            store.with_db(|conn| {
                let docs_count = conn
                    .query_row("SELECT COUNT(*) FROM rag_docs", [], |row| row.get::<_, i64>(0))
                    .unwrap_or(0)
                    .max(0) as usize;
                if docs_count == 0 {
                    return Ok((0usize, Vec::new(), Vec::new(), None));
                }

                let embed_model = conn
                    .query_row(
                        "SELECT value FROM kv_meta WHERE key = 'rag_last_embedding_model'",
                        [],
                        |row| row.get::<_, String>(0),
                    )
                    .ok()
                    .filter(|s| !s.trim().is_empty());

                // 1. Ricerca BM25 tramite FTS5
                let mut fts_rows: Vec<(i64, String, String, String, usize, String, f64)> = Vec::new();
                if let Some(fts_q) = build_rag_fts_query(q) {
                    if let Ok(mut stmt) = conn.prepare(
                        "SELECT c.id, c.doc_path, d.name, c.page_label, c.chunk_index, c.content, bm25(rag_chunks_fts)
                         FROM rag_chunks_fts
                         JOIN rag_chunks c ON c.id = CAST(rag_chunks_fts.chunk_id AS INTEGER)
                         JOIN rag_docs d ON d.path = c.doc_path
                         WHERE rag_chunks_fts MATCH ?1
                         ORDER BY bm25(rag_chunks_fts) ASC
                         LIMIT 24",
                    ) {
                        if let Ok(mapped) = stmt.query_map(params![&fts_q], |row| {
                            Ok((
                                row.get::<_, i64>(0)?,
                                row.get::<_, String>(1)?,
                                row.get::<_, String>(2)?,
                                row.get::<_, String>(3)?,
                                row.get::<_, i64>(4)?.max(0) as usize,
                                row.get::<_, String>(5)?,
                                row.get::<_, f64>(6)?,
                            ))
                        }) {
                            for item in mapped.flatten() {
                                fts_rows.push(item);
                            }
                        }
                    }
                }

                // 2. Candidati con vettore o fallback TF locale (max 250 chunk recenti)
                type RagChunkRow = (i64, String, String, String, usize, String, Option<String>);
                let mut all_rows: Vec<RagChunkRow> = Vec::new();
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT c.id, c.doc_path, d.name, c.page_label, c.chunk_index, c.content, c.embedding_json
                     FROM rag_chunks c
                     JOIN rag_docs d ON d.path = c.doc_path
                     ORDER BY c.id DESC
                     LIMIT 250",
                ) {
                    if let Ok(mapped) = stmt.query_map([], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, i64>(4)?.max(0) as usize,
                            row.get::<_, String>(5)?,
                            row.get::<_, Option<String>>(6)?,
                        ))
                    }) {
                        for item in mapped.flatten() {
                            all_rows.push(item);
                        }
                    }
                }

                Ok((docs_count, fts_rows, all_rows, embed_model))
            })?;

        if total_indexed_docs == 0 {
            return Ok(RagSearchResult {
                ok: true,
                query: q.to_string(),
                hits: Vec::new(),
                total_indexed_docs: 0,
                used_vectors: false,
                message: "Nessun documento locale ancora indicizzato.".to_string(),
            });
        }

        // Calcola embedding query se ci sono vettori salvati e Ollama è attivo
        let has_any_vector = vector_candidates
            .iter()
            .any(|(_, _, _, _, _, _, e)| e.as_deref().is_some_and(|s| !s.is_empty()));
        let query_vec = if has_any_vector && imp.local_ai_enabled && !imp.local_ai_url.trim().is_empty() {
            if let Some(ref em_model) = last_embed_model {
                fetch_ollama_embeddings(&self.client, &imp.local_ai_url, em_model, &[q])
                    .await
                    .ok()
                    .and_then(|mut v| v.pop())
                    .filter(|v| !v.is_empty())
            } else {
                None
            }
        } else {
            None
        };
        let used_vectors = query_vec.is_some();

        // Unisce punteggi BM25, similarità coseno vettoriale e matching lessicale
        let mut combined: HashMap<i64, (RagChunkHit, f64, f64, f64)> = HashMap::new();
        for (cid, doc_path, doc_name, page_label, chunk_index, content, bm25_raw) in fts_rows_iter(fts_candidates) {
            // In SQLite FTS5 `bm25()` restituisce numeri negativi (più negativo = migliore)
            let bm25_norm = 1.0 / (1.0 + (-bm25_raw).max(0.0).recip_or_zero());
            let snippet = make_rag_snippet(&content, q, 220);
            combined.insert(
                cid,
                (
                    RagChunkHit {
                        doc_path,
                        doc_name,
                        page_label,
                        chunk_index,
                        score: bm25_norm,
                        match_kind: "fts5".to_string(),
                        snippet,
                        content,
                    },
                    bm25_norm,
                    0.0,
                    lexical_overlap_score(q, ""),
                ),
            );
        }

        for (cid, doc_path, doc_name, page_label, chunk_index, content, emb_json) in vector_candidates {
            let lex = lexical_overlap_score(q, &content);
            let cos = match (&query_vec, emb_json.as_deref()) {
                (Some(qv), Some(raw_json)) if !raw_json.is_empty() => {
                    serde_json::from_str::<Vec<f32>>(raw_json)
                        .ok()
                        .map(|dv| cosine_similarity(qv, &dv).max(0.0))
                        .unwrap_or(0.0)
                }
                _ => 0.0,
            };

            if let Some(entry) = combined.get_mut(&cid) {
                entry.2 = cos;
                entry.3 = lex;
            } else if cos >= 0.36 || lex >= 0.28 {
                let snippet = make_rag_snippet(&content, q, 220);
                combined.insert(
                    cid,
                    (
                        RagChunkHit {
                            doc_path,
                            doc_name,
                            page_label,
                            chunk_index,
                            score: 0.0,
                            match_kind: if cos >= 0.36 { "vector".to_string() } else { "tf".to_string() },
                            snippet,
                            content,
                        },
                        0.0,
                        cos,
                        lex,
                    ),
                );
            }
        }

        let mut ranked: Vec<RagChunkHit> = combined
            .into_values()
            .map(|(mut hit, bm25, cos, lex)| {
                let score = if used_vectors {
                    bm25 * 0.45 + cos * 0.45 + lex * 0.10
                } else {
                    bm25 * 0.65 + lex * 0.35
                };
                if bm25 > 0.0 && cos > 0.2 {
                    hit.match_kind = "hybrid".to_string();
                } else if cos > 0.25 {
                    hit.match_kind = "vector".to_string();
                } else if bm25 > 0.0 {
                    hit.match_kind = "fts5".to_string();
                } else {
                    hit.match_kind = "tf".to_string();
                }
                hit.score = (score * 100.0).round() / 100.0;
                hit
            })
            .filter(|h| h.score >= 0.12)
            .collect();

        ranked.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        ranked.truncate(top_k);

        let count = ranked.len();
        Ok(RagSearchResult {
            ok: true,
            query: q.to_string(),
            hits: ranked,
            total_indexed_docs,
            used_vectors,
            message: if count == 0 {
                format!("Nessun passaggio pertinente trovato su {total_indexed_docs} documenti indicizzati.")
            } else {
                format!("Trovati {count} frammenti pertinenti su {total_indexed_docs} documenti.")
            },
        })
    }

    /** Costruisce il blocco compatto di contesto RAG da iniettare nel prompt di chat. */
    pub async fn build_prompt_context(
        &self,
        store: &MemoriaStore,
        imp: &Impostazioni,
        user_prompt: &str,
        limit: usize,
    ) -> String {
        if !imp.rag_auto_inject || user_prompt.trim().chars().count() < 4 {
            return String::new();
        }
        let Ok(res) = self.search(store, imp, user_prompt, limit).await else {
            return String::new();
        };
        if res.hits.is_empty() {
            return String::new();
        }
        let blocks: Vec<String> = res
            .hits
            .iter()
            .enumerate()
            .map(|(i, h)| {
                let excerpt = truncate_text(&h.content, 520);
                format!(
                    "[Doc {} — {} ({}) | Rilevanza {:.2}]\n{}",
                    i + 1,
                    h.doc_name,
                    h.page_label,
                    h.score,
                    excerpt
                )
            })
            .collect();
        format!(
            "DOCUMENTI LOCALI PERTINENTI (RAG):\n{}\n(Se usi queste informazioni nella risposta, cita il nome del file e la pagina/sezione.)",
            blocks.join("\n\n")
        )
    }
}

// ============================================================================
// 4. Helper Puri di Estrazione, Chunking, Vettori & Query
// ============================================================================

trait Bm25NormExt {
    fn recip_or_zero(self) -> f64;
}

impl Bm25NormExt for f64 {
    fn recip_or_zero(self) -> f64 {
        if self > 0.0001 {
            self
        } else {
            0.0
        }
    }
}

fn fts_rows_iter(
    rows: Vec<(i64, String, String, String, usize, String, f64)>,
) -> Vec<(i64, String, String, String, usize, String, f64)> {
    rows
}

fn strip_win_extended(raw: &str) -> String {
    raw.strip_prefix(r"\\?\").unwrap_or(raw).to_string()
}

fn is_supported_rag_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "markdown"
            | "csv"
            | "json"
            | "log"
            | "yaml"
            | "yml"
            | "toml"
            | "ini"
            | "xml"
            | "html"
            | "htm"
            | "sql"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "py"
            | "kt"
            | "java"
            | "c"
            | "cpp"
            | "h"
            | "css"
            | "docx"
            | "pdf"
    )
}

fn collect_candidate_files(allowed_dirs: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir_raw in allowed_dirs {
        let dir = Path::new(dir_raw.trim());
        if dir.is_dir() {
            walk_dir_collect(dir, 0, &mut out);
        }
        if out.len() >= MAX_INDEXED_FILES {
            break;
        }
    }
    out.truncate(MAX_INDEXED_FILES);
    out
}

fn walk_dir_collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_INDEXED_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_INDEXED_FILES {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.')
            || matches!(
                name.as_str(),
                "node_modules" | "target" | "dist" | "build" | "__pycache__"
            )
        {
            continue;
        }
        if path.is_dir() {
            walk_dir_collect(&path, depth + 1, out);
        } else if path.is_file() {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if is_supported_rag_ext(&ext) {
                out.push(path);
            }
        }
    }
}

fn extract_document_segments(ext: &str, bytes: &[u8]) -> Vec<ExtractedSegment> {
    match ext {
        "docx" => extract_docx_text_from_bytes(bytes)
            .map(|txt| split_text_by_line_pages(&txt, 45))
            .unwrap_or_default(),
        "pdf" => extract_pdf_segments(bytes),
        _ => {
            if bytes.iter().take(512).any(|&b| b == 0) {
                return Vec::new();
            }
            let text = String::from_utf8_lossy(bytes);
            split_text_by_line_pages(&text, 55)
        }
    }
}

fn extract_pdf_segments(bytes: &[u8]) -> Vec<ExtractedSegment> {
    let raw = String::from_utf8_lossy(bytes);
    if raw.contains('\x0c') {
        let mut out = Vec::new();
        for (idx, part) in raw.split('\x0c').enumerate() {
            let txt = extract_pdf_text_lossy(part.as_bytes());
            if !txt.trim().is_empty() {
                out.push(ExtractedSegment {
                    page_label: format!("Pag. {}", idx + 1),
                    text: txt,
                });
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    let full = extract_pdf_text_lossy(bytes);
    if full.trim().is_empty() {
        return Vec::new();
    }
    vec![ExtractedSegment {
        page_label: "Pag. 1".to_string(),
        text: full,
    }]
}

fn split_text_by_line_pages(text: &str, lines_per_block: usize) -> Vec<ExtractedSegment> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < lines.len() {
        let end = (start + lines_per_block).min(lines.len());
        let block = lines[start..end].join("\n");
        if !block.trim().is_empty() {
            out.push(ExtractedSegment {
                page_label: format!("Righe {}-{}", start + 1, end),
                text: block,
            });
        }
        start = end;
    }
    out
}

/** Divide i segmenti del documento in chunk con overlap mantenendo i riferimenti pagina/righe. */
fn build_chunks_from_segments(segments: &[ExtractedSegment]) -> Vec<(String, String)> {
    let mut chunks = Vec::new();
    for seg in segments {
        let normalized = seg.text.trim();
        if normalized.is_empty() {
            continue;
        }
        let chars: Vec<char> = normalized.chars().collect();
        if chars.len() <= CHUNK_TARGET_CHARS {
            chunks.push((seg.page_label.clone(), normalized.to_string()));
            if chunks.len() >= MAX_CHUNKS_PER_DOC {
                break;
            }
            continue;
        }

        let mut pos = 0usize;
        while pos < chars.len() && chunks.len() < MAX_CHUNKS_PER_DOC {
            let mut end = (pos + CHUNK_TARGET_CHARS).min(chars.len());
            if end < chars.len() {
                // Cerca un confine naturale vicino alla fine del chunk
                let search_from = (pos + CHUNK_TARGET_CHARS / 2).min(end);
                for idx in (search_from..end).rev() {
                    if matches!(chars[idx], '\n' | '.' | '!' | '?') {
                        end = idx + 1;
                        break;
                    }
                }
            }
            let chunk_str: String = chars[pos..end].iter().collect();
            let trimmed = chunk_str.trim();
            if !trimmed.is_empty() {
                chunks.push((seg.page_label.clone(), trimmed.to_string()));
            }
            if end >= chars.len() {
                break;
            }
            pos = end.saturating_sub(CHUNK_OVERLAP_CHARS);
        }
    }
    chunks
}

fn build_rag_fts_query(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(str::trim)
        .filter(|s| s.chars().count() >= 2)
        .take(10)
        .map(|s| format!("\"{}\"*", s.replace('"', "")))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" OR "))
    }
}

fn lexical_overlap_score(query: &str, text: &str) -> f64 {
    if text.trim().is_empty() {
        return 0.0;
    }
    let q_tokens: HashSet<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .map(str::trim)
        .filter(|s| s.chars().count() >= 2)
        .map(str::to_string)
        .collect();
    if q_tokens.is_empty() {
        return 0.0;
    }
    let low_text = text.to_lowercase();
    let matched = q_tokens.iter().filter(|t| low_text.contains(t.as_str())).count();
    matched as f64 / q_tokens.len() as f64
}

fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for (x, y) in a.iter().zip(b.iter()) {
        let xf = *x as f64;
        let yf = *y as f64;
        dot += xf * yf;
        na += xf * xf;
        nb += yf * yf;
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom <= 1e-9 {
        0.0
    } else {
        dot / denom
    }
}

fn make_rag_snippet(text: &str, query: &str, max_chars: usize) -> String {
    let compact: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = compact.chars().collect();
    if chars.len() <= max_chars {
        return compact;
    }
    let low = compact.to_lowercase();
    let first_tok = query
        .split(|c: char| !c.is_alphanumeric())
        .find(|s| s.chars().count() >= 2)
        .unwrap_or(query)
        .to_lowercase();
    if !first_tok.is_empty() {
        if let Some(byte_idx) = low.find(&first_tok) {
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
    }
    let slice: String = chars[..max_chars].iter().collect();
    format!("{slice}...")
}

fn truncate_text(raw: &str, max_chars: usize) -> String {
    let count = raw.chars().count();
    if count <= max_chars {
        raw.to_string()
    } else {
        let head: String = raw.chars().take(max_chars).collect();
        format!("{head}...")
    }
}

async fn fetch_ollama_embeddings(
    client: &reqwest::Client,
    raw_url: &str,
    model: &str,
    inputs: &[&str],
) -> AtlasResult<Vec<Vec<f32>>> {
    if inputs.is_empty() {
        return Ok(Vec::new());
    }
    let base = normalize_local_api_base(raw_url);
    let root = base.trim_end_matches("/v1");
    let mut out = Vec::with_capacity(inputs.len());

    for batch in inputs.chunks(EMBED_BATCH_SIZE) {
        let resp = client
            .post(format!("{root}/api/embed"))
            .timeout(Duration::from_secs(12))
            .json(&json!({
                "model": model,
                "input": batch
            }))
            .send()
            .await?;
        if resp.status().is_success() {
            let body: Value = resp.json().await?;
            if let Some(arr) = body.get("embeddings").and_then(|v| v.as_array()) {
                for item in arr {
                    let vec_f32: Vec<f32> = item
                        .as_array()
                        .map(|nums| {
                            nums.iter()
                                .filter_map(|n| n.as_f64().map(|f| f as f32))
                                .collect()
                        })
                        .unwrap_or_default();
                    out.push(vec_f32);
                }
                continue;
            }
        }
        // Fallback legacy Ollama `/api/embeddings` per singola stringa
        for text in batch {
            let r2 = client
                .post(format!("{root}/api/embeddings"))
                .timeout(Duration::from_secs(8))
                .json(&json!({ "model": model, "prompt": text }))
                .send()
                .await?;
            if !r2.status().is_success() {
                return Err(AtlasError::Messaggio("Embedding locale non disponibile.".to_string()));
            }
            let b2: Value = r2.json().await?;
            let vec_f32: Vec<f32> = b2
                .get("embedding")
                .and_then(|v| v.as_array())
                .map(|nums| {
                    nums.iter()
                        .filter_map(|n| n.as_f64().map(|f| f as f32))
                        .collect()
                })
                .unwrap_or_default();
            out.push(vec_f32);
        }
    }
    Ok(out)
}

// ============================================================================
// 5. Unit Test Offline RAG & Indicizzazione
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn temp_workspace_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("atlas-rag-{label}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[tokio::test]
    async fn test_rag_indicizzazione_incrementale_e_ricerca_fts() {
        let root = temp_workspace_dir("fts");
        let data_dir = root.join("data");
        let docs_dir = root.join("docs");
        fs::create_dir_all(&docs_dir).expect("docs dir");

        let doc1 = docs_dir.join("architettura_atlas.md");
        fs::write(
            &doc1,
            "# Architettura ATLAS\nIl backend unificato usa Rust con SQLite FTS5 e Vault AES-256-GCM.\nLa sincronizzazione E2EE supporta Google Drive e OneDrive.\n",
        )
        .expect("write doc1");

        let doc2 = docs_dir.join("note_domotica.txt");
        fs::write(
            &doc2,
            "Checklist sensori soggiorno:\nShelly Dimmer luce principale\nHome Assistant porta d'ingresso\n",
        )
        .expect("write doc2");

        let store = MemoriaStore::new(&data_dir);
        let device = DeviceControlService::new();
        device
            .set_allowed_dirs(&store, &[docs_dir.to_string_lossy().to_string()])
            .expect("allowed dirs");

        let rag = RagService::new(reqwest::Client::new());
        let first = rag
            .index_allowed_dirs(&store, &device, false)
            .await
            .expect("first index");
        assert!(first.ok);
        assert_eq!(first.indexed_docs, 2);
        assert_eq!(first.skipped_docs, 0);
        assert!(first.total_chunks >= 2);

        // Seconda passata senza modifiche: deve saltare entrambi i file
        let second = rag
            .index_allowed_dirs(&store, &device, false)
            .await
            .expect("second index");
        assert_eq!(second.indexed_docs, 0);
        assert_eq!(second.skipped_docs, 2);

        let imp = store.impostazioni();
        let search = rag
            .search(&store, &imp, "Vault AES-256-GCM SQLite", 5)
            .await
            .expect("search");
        assert!(search.ok);
        assert!(!search.hits.is_empty());
        assert_eq!(search.hits[0].doc_name, "architettura_atlas.md");
        assert!(!search.hits[0].page_label.is_empty());

        // Rimozione doc2 deve pulire i chunk corrispondenti
        fs::remove_file(&doc2).expect("remove doc2");
        let third = rag
            .index_allowed_dirs(&store, &device, false)
            .await
            .expect("third index");
        assert_eq!(third.removed_docs, 1);

        let status = rag.get_status(&store, &device).expect("status");
        assert_eq!(status.total_docs, 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_rag_chunking_con_overlap() {
        let long_text = "ATLAS assistente locale. ".repeat(80);
        let segs = vec![ExtractedSegment {
            page_label: "Pag. 3".to_string(),
            text: long_text,
        }];
        let chunks = build_chunks_from_segments(&segs);
        assert!(chunks.len() >= 2);
        assert!(chunks.iter().all(|(p, c)| p == "Pag. 3" && !c.is_empty()));
    }

    #[test]
    fn test_rag_cosine_similarity_e_clear() {
        let a = vec![1.0_f32, 0.0, 1.0];
        let b = vec![1.0_f32, 0.0, 1.0];
        let c = vec![0.0_f32, 1.0, 0.0];
        assert!((cosine_similarity(&a, &b) - 1.0).abs() < 1e-6);
        assert!(cosine_similarity(&a, &c).abs() < 1e-6);
    }
}
