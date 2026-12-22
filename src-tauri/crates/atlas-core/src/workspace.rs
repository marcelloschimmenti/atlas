//! ATLAS Core - Integrazione Workspace Multi-Provider (Google & Microsoft Graph)
//!
//! ## Ruolo architetturale
//! Fornisce accesso unificato alle API ufficiali gratuite di:
//! - **Google Workspace:** Calendar v3, Tasks v1, Gmail v1 (BYO OAuth, sola lettura + bozze),
//!   Google Drive v3 (ricerca/esportazione documenti in sola lettura);
//! - **Microsoft Graph v1.0:** Calendario Outlook, Microsoft To Do, Outlook Mail (lettura + bozze)
//!   e Microsoft OneDrive (ricerca/download documenti in sola lettura).
//!
//! ## Sicurezza, guardrail e gestione segreti
//! - I token OAuth 2.0 sono letti esclusivamente tramite `CloudSyncService` dal Vault cifrato.
//! - Tutte le operazioni di scrittura (`calendar_create`, `calendar_update`, `task_create`,
//!   `task_complete`, `gmail_draft`) sono incapsulate in `PendingAction` e non inviano mai
//!   email automaticamente: creano solo bozze nelle rispettive cartelle Bozze.
//! - I documenti cloud rispettano limiti rigidi di dimensione (`MAX_CLOUD_DOC_BYTES` = 4,5 MB)
//!   e lunghezza testuale (`MAX_CLOUD_DOC_CHARS` = 14.000 caratteri).
//!
//! ## Estrazione documenti e fallback multipiattaforma
//! - File `.docx`: estrazione di `word/document.xml` via `System.IO.Compression.FileSystem`
//!   (PowerShell con `CREATE_NO_WINDOW`) su Windows oppure `unzip -p` su Linux/macOS.
//! - File `.pdf`: parser testuale leggero `(testo) Tj`; se il testo estratto è insufficiente
//!   (< 40 caratteri, tipicamente PDF compresso o scansionato) restituisce i byte in Base64 così
//!   da consentire l'analisi Vision dal modello AI.

use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde_json::{json, Value};
use std::fs;
use std::process::Command;
use std::time::Duration;
use uuid::Uuid;

use crate::cloud_sync::CloudSyncService;
use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, CalendarEvent, CloudDocumentItem, CloudDocumentReadResult,
    CloudDocumentSearchResult, GmailSummary, GoogleTaskItem, PendingAction, WorkspaceActionResult,
    WorkspaceOverview,
};

// ============================================================================
// 1. Costanti API Google Workspace & Microsoft Graph
// ============================================================================

/// Endpoint REST Google Calendar v3 per gli eventi del calendario primario dell'utente.
const CALENDAR_EVENTS_URL: &str = "https://www.googleapis.com/calendar/v3/calendars/primary/events";
/// Endpoint REST Google Tasks v1 per la lista attività predefinita (`@default`).
const TASKS_DEFAULT_LIST_URL: &str = "https://tasks.googleapis.com/tasks/v1/lists/@default/tasks";
/// Endpoint REST Gmail v1 per elenco e metadati dei messaggi dell'utente autenticato.
const GMAIL_MESSAGES_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages";
/// Endpoint REST Gmail v1 per la creazione di bozze senza invio automatico.
const GMAIL_DRAFTS_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/drafts";
/// Endpoint REST Google Drive v3 per ricerca, metadati ed esportazione file.
const GOOGLE_DRIVE_FILES_URL: &str = "https://www.googleapis.com/drive/v3/files";
/// Base URL ufficiale di Microsoft Graph v1.0 (Outlook, To Do, OneDrive).
const MS_GRAPH_BASE: &str = "https://graph.microsoft.com/v1.0";
/// Timeout predefinito (in secondi) per le chiamate REST Workspace.
const HTTP_TIMEOUT_SECS: u64 = 20;
/// Dimensione massima (4,5 MB) per il download rapido al volo di documenti cloud.
const MAX_CLOUD_DOC_BYTES: usize = 4_500_000;
/// Numero massimo di caratteri testuali restituiti dalla lettura di un documento cloud.
const MAX_CLOUD_DOC_CHARS: usize = 14_000;

// ============================================================================
// 2. Servizio Workspace Multi-Provider
// ============================================================================

/// Servizio condiviso per operazioni di lettura/scrittura confermata su Google e Microsoft Graph.
#[derive(Clone)]
pub struct WorkspaceService {
    http: reqwest::Client,
}

impl WorkspaceService {
    /// Crea una nuova istanza del servizio Workspace riusando il client HTTP condiviso.
    pub fn new(http: reqwest::Client) -> Self {
        Self { http }
    }

    /// Verifica la risposta HTTP di Google Workspace traducendo gli errori OAuth/API in messaggi chiari.
    ///
    /// Distingue token scaduti/revocati (`401` o `invalid_grant`), scope insufficienti (`403`),
    /// API non abilitata (`accessNotConfigured`) ed errori applicativi REST generici.
    async fn parse_google_json(&self, resp: reqwest::Response, servizio: &str) -> AtlasResult<Value> {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if status.is_success() {
            if body.trim().is_empty() {
                return Ok(json!({}));
            }
            return serde_json::from_str(&body).map_err(|e| {
                AtlasError::Messaggio(format!("Risposta JSON non valida da {servizio}: {e}"))
            });
        }

        let lower = body.to_lowercase();
        if status.as_u16() == 401 || lower.contains("invalid_grant") {
            return Err(AtlasError::Messaggio(format!(
                "Sessione Google scaduta per {servizio}: ricollega l'account da ☰ → Memoria & Backup."
            )));
        }
        if status.as_u16() == 403
            && (lower.contains("insufficient") || lower.contains("scope") || lower.contains("permission"))
        {
            return Err(AtlasError::Messaggio(format!(
                "Permessi mancanti per {servizio}. Scollega e ricollega Google da ☰ → Memoria & Backup."
            )));
        }
        if status.as_u16() == 403 && lower.contains("accessnotconfigured") {
            return Err(AtlasError::Messaggio(format!(
                "API {servizio} non ancora abilitata nel progetto Google Cloud Console."
            )));
        }

        let api_msg = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| v.get("error")?.get("message")?.as_str().map(str::to_string))
            .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
        Err(AtlasError::Messaggio(format!("Errore {servizio}: {api_msg}")))
    }

    /// Verifica la risposta HTTP di Microsoft Graph v1.0 traducendo gli errori OAuth/API.
    ///
    /// Restituisce `{}` in caso di body vuoto su status `2xx` (es. risposte `204 No Content`).
    async fn parse_ms_json(&self, resp: reqwest::Response, servizio: &str) -> AtlasResult<Value> {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if status.is_success() {
            if body.trim().is_empty() {
                return Ok(json!({}));
            }
            return serde_json::from_str(&body).map_err(|e| {
                AtlasError::Messaggio(format!("Risposta JSON non valida da {servizio}: {e}"))
            });
        }

        if status.as_u16() == 401 {
            return Err(AtlasError::Messaggio(format!(
                "Sessione Microsoft scaduta per {servizio}: ricollega l'account da ☰ → Memoria & Backup."
            )));
        }
        if status.as_u16() == 403 {
            return Err(AtlasError::Messaggio(format!(
                "Permessi Microsoft Graph mancanti per {servizio}. Ricollega l'account Microsoft."
            )));
        }

        let api_msg = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| v.get("error")?.get("message")?.as_str().map(str::to_string))
            .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
        Err(AtlasError::Messaggio(format!("Errore {servizio}: {api_msg}")))
    }

    // ========================================================================
    // 2.1 Google Calendar v3
    // ========================================================================

    /// Elenca gli eventi dei prossimi `days_ahead` giorni dal calendario principale Google.
    ///
    /// Espande gli eventi ricorrenti (`singleEvents=true`) ordinati per inizio; limita
    /// `days_ahead` e `max_results` a `1..=30`.
    pub async fn list_events(
        &self,
        token: &str,
        days_ahead: i64,
        max_results: usize,
    ) -> AtlasResult<Vec<CalendarEvent>> {
        let now = Utc::now();
        let time_min = now.to_rfc3339();
        let time_max = (now + ChronoDuration::days(days_ahead.clamp(1, 30))).to_rfc3339();
        let url = format!(
            "{CALENDAR_EVENTS_URL}?singleEvents=true&orderBy=startTime&timeMin={}&timeMax={}&maxResults={}",
            urlencoding::encode(&time_min),
            urlencoding::encode(&time_max),
            max_results.clamp(1, 30)
        );
        let resp = self
            .http
            .get(&url)
            .bearer_auth(token)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_google_json(resp, "Google Calendar").await?;
        let items = val
            .get("items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items.iter().map(parse_calendar_event).collect())
    }

    /// Crea un nuovo evento su Google Calendar principale (richiede `summary` e `start`).
    ///
    /// Se `end` è omesso imposta automaticamente durata +1 ora (o +1 giorno per eventi all-day).
    pub async fn create_event(&self, token: &str, payload: &Value) -> AtlasResult<CalendarEvent> {
        let summary = payload
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let start_raw = payload
            .get("start")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let end_raw = payload
            .get("end")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if summary.is_empty() || start_raw.is_empty() {
            return Err(AtlasError::Messaggio(
                "Titolo e data/ora di inizio sono obbligatori per creare l'evento.".to_string(),
            ));
        }

        let (start_obj, end_obj) = build_calendar_start_end(start_raw, end_raw)?;
        let mut body = json!({
            "summary": summary,
            "start": start_obj,
            "end": end_obj,
        });
        if let Some(loc) = payload.get("location").and_then(|v| v.as_str()).map(str::trim) {
            if !loc.is_empty() {
                body["location"] = Value::String(loc.to_string());
            }
        }
        if let Some(desc) = payload.get("description").and_then(|v| v.as_str()).map(str::trim) {
            if !desc.is_empty() {
                body["description"] = Value::String(desc.to_string());
            }
        }

        let resp = self
            .http
            .post(CALENDAR_EVENTS_URL)
            .bearer_auth(token)
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_google_json(resp, "Google Calendar").await?;
        Ok(parse_calendar_event(&val))
    }

    /// Aggiorna parzialmente un evento esistente su Google Calendar tramite `PATCH`.
    pub async fn update_event(&self, token: &str, payload: &Value) -> AtlasResult<CalendarEvent> {
        let event_id = payload
            .get("event_id")
            .or_else(|| payload.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if event_id.is_empty() {
            return Err(AtlasError::Messaggio(
                "ID evento mancante per la modifica su Google Calendar.".to_string(),
            ));
        }

        let mut body = json!({});
        if let Some(s) = payload.get("summary").and_then(|v| v.as_str()).map(str::trim) {
            if !s.is_empty() {
                body["summary"] = Value::String(s.to_string());
            }
        }
        if let Some(loc) = payload.get("location").and_then(|v| v.as_str()).map(str::trim) {
            if !loc.is_empty() {
                body["location"] = Value::String(loc.to_string());
            }
        }
        if let Some(desc) = payload.get("description").and_then(|v| v.as_str()).map(str::trim) {
            if !desc.is_empty() {
                body["description"] = Value::String(desc.to_string());
            }
        }
        let start_raw = payload.get("start").and_then(|v| v.as_str()).unwrap_or("").trim();
        let end_raw = payload.get("end").and_then(|v| v.as_str()).unwrap_or("").trim();
        if !start_raw.is_empty() {
            let (start_obj, end_obj) = build_calendar_start_end(start_raw, end_raw)?;
            body["start"] = start_obj;
            if !end_raw.is_empty() {
                body["end"] = end_obj;
            }
        }

        let url = format!("{CALENDAR_EVENTS_URL}/{}", urlencoding::encode(event_id));
        let resp = self
            .http
            .patch(&url)
            .bearer_auth(token)
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_google_json(resp, "Google Calendar").await?;
        Ok(parse_calendar_event(&val))
    }

    // ========================================================================
    // 2.2 Google Tasks v1
    // ========================================================================

    /// Elenca fino a 30 attività dalla lista predefinita Google Tasks (`@default`).
    pub async fn list_tasks(
        &self,
        token: &str,
        show_completed: bool,
    ) -> AtlasResult<Vec<GoogleTaskItem>> {
        let url = format!(
            "{TASKS_DEFAULT_LIST_URL}?showCompleted={}&showHidden={}&maxResults=30",
            show_completed, show_completed
        );
        let resp = self
            .http
            .get(&url)
            .bearer_auth(token)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_google_json(resp, "Google Tasks").await?;
        let items = val
            .get("items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items.iter().map(parse_task_item).collect())
    }

    /// Crea una nuova attività su Google Tasks (normalizzando opzionalmente la scadenza `due`).
    pub async fn create_task(&self, token: &str, payload: &Value) -> AtlasResult<GoogleTaskItem> {
        let title = payload
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if title.is_empty() {
            return Err(AtlasError::Messaggio(
                "Titolo attività obbligatorio per Google Tasks.".to_string(),
            ));
        }
        let mut body = json!({ "title": title });
        if let Some(notes) = payload.get("notes").and_then(|v| v.as_str()).map(str::trim) {
            if !notes.is_empty() {
                body["notes"] = Value::String(notes.to_string());
            }
        }
        if let Some(due) = payload.get("due").and_then(|v| v.as_str()).map(str::trim) {
            if let Some(iso_due) = normalize_task_due(due) {
                body["due"] = Value::String(iso_due);
            }
        }

        let resp = self
            .http
            .post(TASKS_DEFAULT_LIST_URL)
            .bearer_auth(token)
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_google_json(resp, "Google Tasks").await?;
        Ok(parse_task_item(&val))
    }

    /// Imposta come completata o riapre (`needsAction`) un'attività su Google Tasks.
    ///
    /// In fase di riapertura invia esplicitamente `"completed": null` come richiesto dalla API v1.
    pub async fn complete_task(&self, token: &str, payload: &Value) -> AtlasResult<GoogleTaskItem> {
        let task_id = payload
            .get("task_id")
            .or_else(|| payload.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if task_id.is_empty() {
            return Err(AtlasError::Messaggio(
                "ID attività mancante per Google Tasks.".to_string(),
            ));
        }
        let list_id = payload
            .get("list_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("@default");
        let completed = payload
            .get("completed")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let status = if completed { "completed" } else { "needsAction" };
        let url = format!(
            "https://tasks.googleapis.com/tasks/v1/lists/{}/tasks/{}",
            urlencoding::encode(list_id),
            urlencoding::encode(task_id)
        );
        let body = if completed {
            json!({ "status": status })
        } else {
            json!({ "status": status, "completed": Value::Null })
        };

        let resp = self
            .http
            .patch(&url)
            .bearer_auth(token)
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_google_json(resp, "Google Tasks").await?;
        Ok(parse_task_item(&val))
    }

    // ========================================================================
    // 2.3 Gmail v1 (Lettura + Bozze RFC 2822)
    // ========================================================================

    /// Recupera le email recenti corrispondenti alla query Gmail (solo intestazioni + snippet).
    ///
    /// Esegue prima la lista degli ID (`max_results` in `1..=15`) e poi interroga ciascun
    /// messaggio con `format=metadata` limitato a `From`, `Subject` e `Date` per contenere
    /// traffico di rete e consumo di quota.
    pub async fn list_emails(
        &self,
        token: &str,
        query: &str,
        max_results: usize,
    ) -> AtlasResult<Vec<GmailSummary>> {
        let mut url = format!(
            "{GMAIL_MESSAGES_URL}?maxResults={}",
            max_results.clamp(1, 15)
        );
        let clean_q = query.trim();
        if !clean_q.is_empty() {
            url.push_str("&q=");
            url.push_str(&urlencoding::encode(clean_q));
        }
        let resp = self
            .http
            .get(&url)
            .bearer_auth(token)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let list_val = self.parse_google_json(resp, "Gmail").await?;
        let ids: Vec<String> = list_val
            .get("messages")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| m.get("id").and_then(|s| s.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        let mut out = Vec::with_capacity(ids.len());
        for msg_id in ids {
            let msg_url = format!(
                "{GMAIL_MESSAGES_URL}/{}?format=metadata&metadataHeaders=From&metadataHeaders=Subject&metadataHeaders=Date",
                urlencoding::encode(&msg_id)
            );
            let msg_resp = self
                .http
                .get(&msg_url)
                .bearer_auth(token)
                .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
                .send()
                .await?;
            let msg_val = self.parse_google_json(msg_resp, "Gmail").await?;
            out.push(parse_gmail_summary(&msg_val));
        }
        Ok(out)
    }

    /// Salva una bozza email in Gmail (`POST /users/me/drafts`) senza inviarla automaticamente.
    pub async fn create_draft(&self, token: &str, payload: &Value) -> AtlasResult<String> {
        let to = payload.get("to").and_then(|v| v.as_str()).unwrap_or("").trim();
        let subject = payload
            .get("subject")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let body = payload.get("body").and_then(|v| v.as_str()).unwrap_or("").trim();
        if to.is_empty() || subject.is_empty() {
            return Err(AtlasError::Messaggio(
                "Destinatario (`to`) e oggetto (`subject`) sono obbligatori per salvare la bozza Gmail.".to_string(),
            ));
        }

        let raw_b64 = build_gmail_draft_raw(to, subject, body);
        let resp = self
            .http
            .post(GMAIL_DRAFTS_URL)
            .bearer_auth(token)
            .json(&json!({ "message": { "raw": raw_b64 } }))
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_google_json(resp, "Gmail").await?;
        Ok(val
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("bozza")
            .to_string())
    }

    // ========================================================================
    // 2.4 Microsoft Graph v1.0 (Calendario, Microsoft To Do, Outlook Mail)
    // ========================================================================

    /// Elenca gli eventi dei prossimi `days_ahead` giorni dal calendario Microsoft/Outlook.
    ///
    /// Richiede il fuso `UTC` tramite header `Prefer: outlook.timezone="UTC"` per normalizzare
    /// gli orari in modo coerente con Google Calendar.
    pub async fn ms_list_events(
        &self,
        token: &str,
        days_ahead: i64,
        max_results: usize,
    ) -> AtlasResult<Vec<CalendarEvent>> {
        let now = Utc::now();
        let start_dt = now.to_rfc3339();
        let end_dt = (now + ChronoDuration::days(days_ahead.clamp(1, 30))).to_rfc3339();
        let url = format!(
            "{MS_GRAPH_BASE}/me/calendarView?startDateTime={}&endDateTime={}&$top={}&$orderby=start/dateTime",
            urlencoding::encode(&start_dt),
            urlencoding::encode(&end_dt),
            max_results.clamp(1, 30)
        );
        let resp = self
            .http
            .get(&url)
            .bearer_auth(token)
            .header("Prefer", "outlook.timezone=\"UTC\"")
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_ms_json(resp, "Calendario Microsoft").await?;
        let items = val
            .get("value")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items.iter().map(parse_ms_calendar_event).collect())
    }

    /// Crea un evento su Calendario Microsoft/Outlook (`POST /me/events`).
    pub async fn ms_create_event(&self, token: &str, payload: &Value) -> AtlasResult<CalendarEvent> {
        let summary = payload
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let start_raw = payload
            .get("start")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let end_raw = payload
            .get("end")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if summary.is_empty() || start_raw.is_empty() {
            return Err(AtlasError::Messaggio(
                "Titolo e data/ora di inizio sono obbligatori per creare l'evento.".to_string(),
            ));
        }

        let (start_obj, end_obj, is_all_day) = build_ms_calendar_start_end(start_raw, end_raw)?;
        let mut body = json!({
            "subject": summary,
            "start": start_obj,
            "end": end_obj,
            "isAllDay": is_all_day,
        });
        if let Some(loc) = payload.get("location").and_then(|v| v.as_str()).map(str::trim) {
            if !loc.is_empty() {
                body["location"] = json!({ "displayName": loc });
            }
        }
        if let Some(desc) = payload.get("description").and_then(|v| v.as_str()).map(str::trim) {
            if !desc.is_empty() {
                body["body"] = json!({ "contentType": "Text", "content": desc });
            }
        }

        let resp = self
            .http
            .post(format!("{MS_GRAPH_BASE}/me/events"))
            .bearer_auth(token)
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_ms_json(resp, "Calendario Microsoft").await?;
        Ok(parse_ms_calendar_event(&val))
    }

    /// Aggiorna parzialmente un evento esistente su Calendario Microsoft/Outlook (`PATCH`).
    pub async fn ms_update_event(&self, token: &str, payload: &Value) -> AtlasResult<CalendarEvent> {
        let event_id = payload
            .get("event_id")
            .or_else(|| payload.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if event_id.is_empty() {
            return Err(AtlasError::Messaggio(
                "ID evento mancante per la modifica sul calendario Microsoft.".to_string(),
            ));
        }

        let mut body = json!({});
        if let Some(s) = payload.get("summary").and_then(|v| v.as_str()).map(str::trim) {
            if !s.is_empty() {
                body["subject"] = Value::String(s.to_string());
            }
        }
        if let Some(loc) = payload.get("location").and_then(|v| v.as_str()).map(str::trim) {
            if !loc.is_empty() {
                body["location"] = json!({ "displayName": loc });
            }
        }
        if let Some(desc) = payload.get("description").and_then(|v| v.as_str()).map(str::trim) {
            if !desc.is_empty() {
                body["body"] = json!({ "contentType": "Text", "content": desc });
            }
        }
        let start_raw = payload.get("start").and_then(|v| v.as_str()).unwrap_or("").trim();
        let end_raw = payload.get("end").and_then(|v| v.as_str()).unwrap_or("").trim();
        if !start_raw.is_empty() {
            let (start_obj, end_obj, is_all_day) = build_ms_calendar_start_end(start_raw, end_raw)?;
            body["start"] = start_obj;
            body["isAllDay"] = Value::Bool(is_all_day);
            if !end_raw.is_empty() {
                body["end"] = end_obj;
            }
        }

        let url = format!("{MS_GRAPH_BASE}/me/events/{}", urlencoding::encode(event_id));
        let resp = self
            .http
            .patch(&url)
            .bearer_auth(token)
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_ms_json(resp, "Calendario Microsoft").await?;
        Ok(parse_ms_calendar_event(&val))
    }

    /// Risolve l'ID della lista predefinita Microsoft To Do (`wellknownListName == "defaultList"`).
    ///
    /// Se nessuna lista dichiara `defaultList`, ripiega sul primo elenco restituito da Graph.
    async fn ms_get_default_todo_list_id(&self, token: &str) -> AtlasResult<String> {
        let resp = self
            .http
            .get(format!("{MS_GRAPH_BASE}/me/todo/lists"))
            .bearer_auth(token)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_ms_json(resp, "Microsoft To Do").await?;
        let lists = val
            .get("value")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let chosen = lists
            .iter()
            .find(|l| {
                l.get("wellknownListName")
                    .and_then(|v| v.as_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("defaultList"))
            })
            .or_else(|| lists.first())
            .and_then(|l| l.get("id").and_then(|v| v.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AtlasError::Messaggio("Nessun elenco Microsoft To Do trovato.".to_string()))?;
        Ok(chosen.to_string())
    }

    /// Elenca fino a 30 attività dalla lista predefinita Microsoft To Do.
    pub async fn ms_list_tasks(
        &self,
        token: &str,
        show_completed: bool,
    ) -> AtlasResult<Vec<GoogleTaskItem>> {
        let list_id = self.ms_get_default_todo_list_id(token).await?;
        let mut url = format!(
            "{MS_GRAPH_BASE}/me/todo/lists/{}/tasks?$top=30",
            urlencoding::encode(&list_id)
        );
        if !show_completed {
            url.push_str("&$filter=status%20ne%20%27completed%27");
        }
        let resp = self
            .http
            .get(&url)
            .bearer_auth(token)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_ms_json(resp, "Microsoft To Do").await?;
        let items = val
            .get("value")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items
            .iter()
            .map(|item| parse_ms_task_item(item, &list_id))
            .collect())
    }

    /// Crea una nuova attività su Microsoft To Do nella lista predefinita.
    pub async fn ms_create_task(&self, token: &str, payload: &Value) -> AtlasResult<GoogleTaskItem> {
        let title = payload
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if title.is_empty() {
            return Err(AtlasError::Messaggio(
                "Titolo attività obbligatorio per Microsoft To Do.".to_string(),
            ));
        }
        let list_id = self.ms_get_default_todo_list_id(token).await?;
        let mut body = json!({ "title": title });
        if let Some(notes) = payload.get("notes").and_then(|v| v.as_str()).map(str::trim) {
            if !notes.is_empty() {
                body["body"] = json!({ "content": notes, "contentType": "text" });
            }
        }
        if let Some(due) = payload.get("due").and_then(|v| v.as_str()).map(str::trim) {
            if let Some(iso_due) = normalize_task_due(due) {
                body["dueDateTime"] = json!({ "dateTime": iso_due, "timeZone": "UTC" });
            }
        }
        let url = format!(
            "{MS_GRAPH_BASE}/me/todo/lists/{}/tasks",
            urlencoding::encode(&list_id)
        );
        let resp = self
            .http
            .post(&url)
            .bearer_auth(token)
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_ms_json(resp, "Microsoft To Do").await?;
        Ok(parse_ms_task_item(&val, &list_id))
    }

    /// Completa (`completed`) o riapre (`notStarted`) un'attività su Microsoft To Do.
    pub async fn ms_complete_task(&self, token: &str, payload: &Value) -> AtlasResult<GoogleTaskItem> {
        let task_id = payload
            .get("task_id")
            .or_else(|| payload.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if task_id.is_empty() {
            return Err(AtlasError::Messaggio(
                "ID attività mancante per Microsoft To Do.".to_string(),
            ));
        }
        let raw_list = payload
            .get("list_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "@default");
        let list_id = match raw_list {
            Some(id) => id.to_string(),
            None => self.ms_get_default_todo_list_id(token).await?,
        };
        let completed = payload
            .get("completed")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let url = format!(
            "{MS_GRAPH_BASE}/me/todo/lists/{}/tasks/{}",
            urlencoding::encode(&list_id),
            urlencoding::encode(task_id)
        );
        let body = json!({ "status": if completed { "completed" } else { "notStarted" } });
        let resp = self
            .http
            .patch(&url)
            .bearer_auth(token)
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_ms_json(resp, "Microsoft To Do").await?;
        Ok(parse_ms_task_item(&val, &list_id))
    }

    /// Elenca le ultime email della casella Inbox Outlook via Microsoft Graph.
    ///
    /// Applica filtro locale case-insensitive su oggetto, mittente, snippet oppure parola chiave
    /// `unread` (non usa `$search` server-side per evitare limiti OData/permessi extra).
    pub async fn ms_list_emails(
        &self,
        token: &str,
        query: &str,
        max_results: usize,
    ) -> AtlasResult<Vec<GmailSummary>> {
        let fetch_limit = if query.trim().is_empty() {
            max_results.clamp(1, 15)
        } else {
            20
        };
        let url = format!(
            "{MS_GRAPH_BASE}/me/mailFolders/inbox/messages?$top={fetch_limit}&$select=id,subject,from,receivedDateTime,bodyPreview,isRead&$orderby=receivedDateTime%20desc"
        );
        let resp = self
            .http
            .get(&url)
            .bearer_auth(token)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_ms_json(resp, "Outlook Mail").await?;
        let items = val
            .get("value")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let clean_q = query.trim().to_lowercase();
        let mut out: Vec<GmailSummary> = items
            .iter()
            .map(parse_ms_email_summary)
            .filter(|m| {
                if clean_q.is_empty() {
                    return true;
                }
                if clean_q.contains("unread") {
                    return m.unread;
                }
                m.subject.to_lowercase().contains(&clean_q)
                    || m.from.to_lowercase().contains(&clean_q)
                    || m.snippet.to_lowercase().contains(&clean_q)
            })
            .collect();
        out.truncate(max_results.clamp(1, 15));
        Ok(out)
    }

    /// Salva una bozza email su Outlook Mail (`POST /me/messages`, nessun invio diretto).
    pub async fn ms_create_draft(&self, token: &str, payload: &Value) -> AtlasResult<String> {
        let to = payload.get("to").and_then(|v| v.as_str()).unwrap_or("").trim();
        let subject = payload
            .get("subject")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let body = payload.get("body").and_then(|v| v.as_str()).unwrap_or("").trim();
        if to.is_empty() || subject.is_empty() {
            return Err(AtlasError::Messaggio(
                "Destinatario (`to`) e oggetto (`subject`) sono obbligatori per salvare la bozza Outlook.".to_string(),
            ));
        }

        let payload_json = json!({
            "subject": subject,
            "body": { "contentType": "Text", "content": body },
            "toRecipients": [{ "emailAddress": { "address": to } }],
        });
        let resp = self
            .http
            .post(format!("{MS_GRAPH_BASE}/me/messages"))
            .bearer_auth(token)
            .json(&payload_json)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        let val = self.parse_ms_json(resp, "Outlook Mail").await?;
        Ok(val
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("bozza")
            .to_string())
    }

    // ========================================================================
    // 2.5 Panoramica Unificata & Esecuzione Confermata
    // ========================================================================

    /// Carica in parallelo calendario (7gg), attività e ultime email da Google e/o Microsoft.
    ///
    /// Utilizza `tokio::join!` per interrogare concorrentemente i servizi di ciascun provider
    /// collegato, raccoglie eventuali errori parziali senza bloccare gli altri pannelli e
    /// ordina gli eventi unificati in ordine cronologico crescente.
    pub async fn get_overview(
        &self,
        store: &MemoriaStore,
        cloud: &CloudSyncService,
    ) -> WorkspaceOverview {
        let status = cloud.get_status(store);
        if !status.connected && !status.microsoft_connected {
            return WorkspaceOverview {
                connected: false,
                google_email: status.google_email,
                microsoft_connected: false,
                microsoft_email: status.microsoft_email,
                gmail_available: false,
                ..Default::default()
            };
        }

        let mut calendar_events: Vec<CalendarEvent> = Vec::new();
        let mut tasks: Vec<GoogleTaskItem> = Vec::new();
        let mut recent_emails: Vec<GmailSummary> = Vec::new();
        let mut cal_errors: Vec<String> = Vec::new();
        let mut task_errors: Vec<String> = Vec::new();
        let mut mail_errors: Vec<String> = Vec::new();

        if status.connected {
            match cloud.get_access_token(store).await {
                Ok(token) => {
                    if status.google_gmail_enabled {
                        let (cal_res, task_res, mail_res) = tokio::join!(
                            self.list_events(&token, 7, 15),
                            self.list_tasks(&token, false),
                            self.list_emails(&token, "", 8),
                        );
                        match cal_res {
                            Ok(v) => calendar_events.extend(v),
                            Err(e) => cal_errors.push(e.to_string()),
                        }
                        match task_res {
                            Ok(v) => tasks.extend(v),
                            Err(e) => task_errors.push(e.to_string()),
                        }
                        match mail_res {
                            Ok(v) => recent_emails.extend(v),
                            Err(e) => mail_errors.push(e.to_string()),
                        }
                    } else {
                        let (cal_res, task_res) = tokio::join!(
                            self.list_events(&token, 7, 15),
                            self.list_tasks(&token, false),
                        );
                        match cal_res {
                            Ok(v) => calendar_events.extend(v),
                            Err(e) => cal_errors.push(e.to_string()),
                        }
                        match task_res {
                            Ok(v) => tasks.extend(v),
                            Err(e) => task_errors.push(e.to_string()),
                        }
                    }
                }
                Err(err) => cal_errors.push(err.to_string()),
            }
        }

        if status.microsoft_connected {
            match cloud.get_microsoft_access_token(store).await {
                Ok(ms_token) => {
                    let (ms_cal, ms_task, ms_mail) = tokio::join!(
                        self.ms_list_events(&ms_token, 7, 15),
                        self.ms_list_tasks(&ms_token, false),
                        self.ms_list_emails(&ms_token, "", 8),
                    );
                    match ms_cal {
                        Ok(v) => calendar_events.extend(v),
                        Err(e) => cal_errors.push(e.to_string()),
                    }
                    match ms_task {
                        Ok(v) => tasks.extend(v),
                        Err(e) => task_errors.push(e.to_string()),
                    }
                    match ms_mail {
                        Ok(v) => recent_emails.extend(v),
                        Err(e) => mail_errors.push(e.to_string()),
                    }
                }
                Err(err) => cal_errors.push(err.to_string()),
            }
        }

        calendar_events.sort_by(|a, b| a.start.cmp(&b.start));

        let gmail_available = status.google_gmail_enabled || status.microsoft_connected;
        if status.connected && !gmail_available && mail_errors.is_empty() {
            mail_errors.push(
                "Gmail richiede Client ID personale in Avanzate (Strada A). Collega Microsoft per usare Outlook Email con 1 clic."
                    .to_string(),
            );
        }

        WorkspaceOverview {
            connected: status.connected,
            google_email: status.google_email,
            microsoft_connected: status.microsoft_connected,
            microsoft_email: status.microsoft_email,
            gmail_available,
            calendar_events,
            tasks,
            recent_emails,
            calendar_error: (!cal_errors.is_empty()).then(|| cal_errors.join(" · ")),
            tasks_error: (!task_errors.is_empty()).then(|| task_errors.join(" · ")),
            gmail_error: (!mail_errors.is_empty()).then(|| mail_errors.join(" · ")),
        }
    }

    /// Esegue un'azione Workspace (Google o Microsoft) solo dopo conferma esplicita dell'utente.
    ///
    /// Risolve automaticamente il provider target dando priorità al campo `payload.provider`;
    /// per `gmail_draft` preferisce Microsoft se Gmail BYO non è abilitato.
    pub async fn execute_action(
        &self,
        store: &MemoriaStore,
        cloud: &CloudSyncService,
        action: &PendingAction,
    ) -> AtlasResult<WorkspaceActionResult> {
        let status = cloud.get_status(store);
        let requested_prov = action
            .payload
            .get("provider")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase();

        let target_prov = if requested_prov == "microsoft" {
            if !status.microsoft_connected {
                return Err(AtlasError::Messaggio(
                    "Account Microsoft non collegato in ☰ → Memoria & Backup.".to_string(),
                ));
            }
            "microsoft"
        } else if requested_prov == "google" {
            if !status.connected {
                return Err(AtlasError::Messaggio(
                    "Account Google non collegato in ☰ → Memoria & Backup.".to_string(),
                ));
            }
            "google"
        } else if action.kind == "gmail_draft" {
            if status.microsoft_connected && !status.google_gmail_enabled {
                "microsoft"
            } else if status.google_gmail_enabled {
                "google"
            } else if status.microsoft_connected {
                "microsoft"
            } else {
                return Err(AtlasError::Messaggio(
                    "Per salvare bozze email collega Microsoft (1 clic) oppure configura Gmail BYO in Avanzate.".to_string(),
                ));
            }
        } else if status.connected {
            "google"
        } else if status.microsoft_connected {
            "microsoft"
        } else {
            return Err(AtlasError::Messaggio(
                "Nessun account Google o Microsoft collegato in ☰ → Memoria & Backup.".to_string(),
            ));
        };

        if target_prov == "microsoft" {
            let token = cloud.get_microsoft_access_token(store).await?;
            return match action.kind.as_str() {
                "calendar_create" => {
                    let ev = self.ms_create_event(&token, &action.payload).await?;
                    Ok(WorkspaceActionResult {
                        ok: true,
                        kind: action.kind.clone(),
                        message: format!("Evento '{}' creato su Calendario Microsoft.", ev.summary),
                        item_id: Some(ev.id),
                        html_link: (!ev.html_link.is_empty()).then_some(ev.html_link),
                    })
                }
                "calendar_update" => {
                    let ev = self.ms_update_event(&token, &action.payload).await?;
                    Ok(WorkspaceActionResult {
                        ok: true,
                        kind: action.kind.clone(),
                        message: format!("Evento '{}' aggiornato su Calendario Microsoft.", ev.summary),
                        item_id: Some(ev.id),
                        html_link: (!ev.html_link.is_empty()).then_some(ev.html_link),
                    })
                }
                "task_create" => {
                    let t = self.ms_create_task(&token, &action.payload).await?;
                    Ok(WorkspaceActionResult {
                        ok: true,
                        kind: action.kind.clone(),
                        message: format!("Attività '{}' aggiunta a Microsoft To Do.", t.title),
                        item_id: Some(t.id),
                        html_link: None,
                    })
                }
                "task_complete" => {
                    let t = self.ms_complete_task(&token, &action.payload).await?;
                    let msg = if t.completed {
                        format!("Attività '{}' completata su Microsoft To Do.", t.title)
                    } else {
                        format!("Attività '{}' riaperta su Microsoft To Do.", t.title)
                    };
                    Ok(WorkspaceActionResult {
                        ok: true,
                        kind: action.kind.clone(),
                        message: msg,
                        item_id: Some(t.id),
                        html_link: None,
                    })
                }
                "gmail_draft" => {
                    let draft_id = self.ms_create_draft(&token, &action.payload).await?;
                    let subj = action
                        .payload
                        .get("subject")
                        .and_then(|v| v.as_str())
                        .unwrap_or("senza oggetto");
                    Ok(WorkspaceActionResult {
                        ok: true,
                        kind: action.kind.clone(),
                        message: format!("Bozza Outlook '{subj}' salvata nelle Bozze (nessun invio automatico)."),
                        item_id: Some(draft_id),
                        html_link: None,
                    })
                }
                other => Err(AtlasError::Messaggio(format!(
                    "Tipo di azione Workspace non supportato: {other}"
                ))),
            };
        }

        if action.kind == "gmail_draft" && !status.google_gmail_enabled {
            return Err(AtlasError::Messaggio(
                "Gmail OAuth richiede un Client ID personale nella sezione Avanzate.".to_string(),
            ));
        }

        let token = cloud.get_access_token(store).await?;
        match action.kind.as_str() {
            "calendar_create" => {
                let ev = self.create_event(&token, &action.payload).await?;
                Ok(WorkspaceActionResult {
                    ok: true,
                    kind: action.kind.clone(),
                    message: format!("Evento '{}' creato su Google Calendar.", ev.summary),
                    item_id: Some(ev.id),
                    html_link: (!ev.html_link.is_empty()).then_some(ev.html_link),
                })
            }
            "calendar_update" => {
                let ev = self.update_event(&token, &action.payload).await?;
                Ok(WorkspaceActionResult {
                    ok: true,
                    kind: action.kind.clone(),
                    message: format!("Evento '{}' aggiornato su Google Calendar.", ev.summary),
                    item_id: Some(ev.id),
                    html_link: (!ev.html_link.is_empty()).then_some(ev.html_link),
                })
            }
            "task_create" => {
                let t = self.create_task(&token, &action.payload).await?;
                Ok(WorkspaceActionResult {
                    ok: true,
                    kind: action.kind.clone(),
                    message: format!("Attività '{}' aggiunta a Google Tasks.", t.title),
                    item_id: Some(t.id),
                    html_link: None,
                })
            }
            "task_complete" => {
                let t = self.complete_task(&token, &action.payload).await?;
                let msg = if t.completed {
                    format!("Attività '{}' completata su Google Tasks.", t.title)
                } else {
                    format!("Attività '{}' riaperta su Google Tasks.", t.title)
                };
                Ok(WorkspaceActionResult {
                    ok: true,
                    kind: action.kind.clone(),
                    message: msg,
                    item_id: Some(t.id),
                    html_link: None,
                })
            }
            "gmail_draft" => {
                let draft_id = self.create_draft(&token, &action.payload).await?;
                let subj = action
                    .payload
                    .get("subject")
                    .and_then(|v| v.as_str())
                    .unwrap_or("senza oggetto");
                Ok(WorkspaceActionResult {
                    ok: true,
                    kind: action.kind.clone(),
                    message: format!("Bozza Gmail '{subj}' salvata nelle Bozze (nessun invio automatico)."),
                    item_id: Some(draft_id),
                    html_link: None,
                })
            }
            other => Err(AtlasError::Messaggio(format!(
                "Tipo di azione Workspace non supportato: {other}"
            ))),
        }
    }

    /// Cerca documenti su Google Drive e Microsoft OneDrive in sola lettura.
    ///
    /// Esegue escape degli apici singoli per la sintassi query Google Drive (`\'`) e OData
    /// OneDrive (`''`), esclude le cartelle, fonde i risultati ordinati per data modifica
    /// decrescente e segnala eventuali errori per singolo provider senza interrompere l'altro.
    pub async fn search_documents(
        &self,
        store: &MemoriaStore,
        cloud: &CloudSyncService,
        query: &str,
        provider_filter: Option<&str>,
        limit: usize,
    ) -> CloudDocumentSearchResult {
        let status = cloud.get_status(store);
        let clean_q = query.trim().to_string();
        let norm_filter = provider_filter.unwrap_or("all").trim().to_lowercase();
        let max_per_prov = limit.clamp(1, 50);

        let want_google =
            status.connected && (norm_filter.is_empty() || norm_filter == "all" || norm_filter == "google");
        let want_ms =
            status.microsoft_connected && (norm_filter.is_empty() || norm_filter == "all" || norm_filter == "microsoft");

        let mut documents: Vec<CloudDocumentItem> = Vec::new();
        let mut google_error: Option<String> = None;
        let mut microsoft_error: Option<String> = None;

        if want_google {
            match cloud.get_access_token(store).await {
                Ok(token) => {
                    let mut q_drive = "trashed = false and mimeType != 'application/vnd.google-apps.folder'".to_string();
                    if !clean_q.is_empty() {
                        let escaped = clean_q.replace('\\', "\\\\").replace('\'', "\\'");
                        q_drive = format!("{q_drive} and name contains '{escaped}'");
                    }
                    let url = format!(
                        "{GOOGLE_DRIVE_FILES_URL}?q={}&pageSize={max_per_prov}&orderBy=modifiedTime%20desc&fields=files(id,name,mimeType,size,modifiedTime,webViewLink)",
                        urlencoding::encode(&q_drive)
                    );
                    match self
                        .http
                        .get(&url)
                        .bearer_auth(&token)
                        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
                        .send()
                        .await
                    {
                        Ok(resp) => match self.parse_google_json(resp, "Google Drive").await {
                            Ok(val) => documents.extend(parse_google_drive_documents(&val)),
                            Err(e) => google_error = Some(e.to_string()),
                        },
                        Err(e) => google_error = Some(format!("Errore rete Google Drive: {e}")),
                    }
                }
                Err(e) => google_error = Some(e.to_string()),
            }
        }

        if want_ms {
            match cloud.get_microsoft_access_token(store).await {
                Ok(ms_token) => {
                    let url = if clean_q.is_empty() {
                        format!(
                            "{MS_GRAPH_BASE}/me/drive/recent?$top={max_per_prov}&$select=id,name,size,lastModifiedDateTime,webUrl,file,folder"
                        )
                    } else {
                        let safe_q = clean_q.replace('\'', "''");
                        format!(
                            "{MS_GRAPH_BASE}/me/drive/root/search(q='{}')?$top={max_per_prov}&$select=id,name,size,lastModifiedDateTime,webUrl,file,folder",
                            urlencoding::encode(&safe_q)
                        )
                    };
                    match self
                        .http
                        .get(&url)
                        .bearer_auth(&ms_token)
                        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
                        .send()
                        .await
                    {
                        Ok(resp) => match self.parse_ms_json(resp, "Microsoft OneDrive").await {
                            Ok(val) => documents.extend(parse_onedrive_documents(&val)),
                            Err(e) => microsoft_error = Some(e.to_string()),
                        },
                        Err(e) => microsoft_error = Some(format!("Errore rete OneDrive: {e}")),
                    }
                }
                Err(e) => microsoft_error = Some(e.to_string()),
            }
        }

        documents.sort_by(|a, b| b.modified_at.cmp(&a.modified_at));
        documents.truncate(limit.clamp(1, 60));
        let total = documents.len();
        CloudDocumentSearchResult {
            query: clean_q,
            total,
            documents,
            google_error,
            microsoft_error,
        }
    }

    /// Scarica ed estrae il testo di un documento da Google Drive o Microsoft OneDrive.
    ///
    /// Flusso e fallback:
    /// - Verifica dimensione <= `MAX_CLOUD_DOC_BYTES` (4,5 MB) sia dai metadati sia dopo il download.
    /// - Per file nativi Google Workspace esporta automaticamente in `text/plain` o `text/csv`.
    /// - Per `.docx` estrae `word/document.xml`; per `.pdf` usa `extract_pdf_text_lossy` e, se
    ///   restituisce meno di 40 caratteri (PDF compresso o immagine), allega anche la tupla
    ///   `Some((base64, "application/pdf"))` per l'analisi Vision AI.
    /// - Rifiuta i file binari generici che contengono byte NUL nei primi 512 byte.
    pub async fn read_document(
        &self,
        store: &MemoriaStore,
        cloud: &CloudSyncService,
        provider: &str,
        file_id: &str,
        name_hint: &str,
        mime_hint: &str,
    ) -> AtlasResult<(CloudDocumentReadResult, Option<(String, String)>)> {
        let norm_prov = provider.trim().to_lowercase();
        let clean_id = file_id.trim();
        if clean_id.is_empty() {
            return Err(AtlasError::Messaggio("ID documento mancante.".to_string()));
        }

        let mut doc_name = name_hint.trim().to_string();
        let mut doc_mime = mime_hint.trim().to_string();
        let mut web_url = String::new();
        let bytes = if norm_prov == "microsoft" {
            let ms_token = cloud.get_microsoft_access_token(store).await?;
            let meta_url = format!(
                "{MS_GRAPH_BASE}/me/drive/items/{}?$select=id,name,size,webUrl,file",
                urlencoding::encode(clean_id)
            );
            let meta_resp = self
                .http
                .get(&meta_url)
                .bearer_auth(&ms_token)
                .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
                .send()
                .await?;
            if meta_resp.status().is_success() {
                if let Ok(meta) = meta_resp.json::<Value>().await {
                    if let Some(n) = meta.get("name").and_then(|v| v.as_str()) {
                        if !n.is_empty() {
                            doc_name = n.to_string();
                        }
                    }
                    if let Some(m) = meta
                        .get("file")
                        .and_then(|f| f.get("mimeType"))
                        .and_then(|v| v.as_str())
                    {
                        if !m.is_empty() {
                            doc_mime = m.to_string();
                        }
                    }
                    if let Some(u) = meta.get("webUrl").and_then(|v| v.as_str()) {
                        web_url = u.to_string();
                    }
                    if meta.get("size").and_then(|v| v.as_u64()).unwrap_or(0) > MAX_CLOUD_DOC_BYTES as u64 {
                        return Err(AtlasError::Messaggio(
                            "Documento troppo grande per la lettura rapida al volo (limite 4,5 MB).".to_string(),
                        ));
                    }
                }
            }

            let content_url = format!(
                "{MS_GRAPH_BASE}/me/drive/items/{}/content",
                urlencoding::encode(clean_id)
            );
            let resp = self
                .http
                .get(&content_url)
                .bearer_auth(&ms_token)
                .timeout(Duration::from_secs(30))
                .send()
                .await?;
            if !resp.status().is_success() {
                let _ = self.parse_ms_json(resp, "Microsoft OneDrive").await?;
                return Err(AtlasError::Messaggio("Impossibile scaricare il documento OneDrive.".to_string()));
            }
            resp.bytes().await?.to_vec()
        } else {
            let token = cloud.get_access_token(store).await?;
            let meta_url = format!(
                "{GOOGLE_DRIVE_FILES_URL}/{}?fields=id,name,mimeType,size,webViewLink",
                urlencoding::encode(clean_id)
            );
            let meta_resp = self
                .http
                .get(&meta_url)
                .bearer_auth(&token)
                .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
                .send()
                .await?;
            let meta_val = self.parse_google_json(meta_resp, "Google Drive").await?;
            if let Some(n) = meta_val.get("name").and_then(|v| v.as_str()) {
                if !n.is_empty() {
                    doc_name = n.to_string();
                }
            }
            if let Some(m) = meta_val.get("mimeType").and_then(|v| v.as_str()) {
                if !m.is_empty() {
                    doc_mime = m.to_string();
                }
            }
            if let Some(u) = meta_val.get("webViewLink").and_then(|v| v.as_str()) {
                web_url = u.to_string();
            }
            let reported_size = meta_val
                .get("size")
                .and_then(|v| v.as_str().and_then(|s| s.parse::<u64>().ok()).or_else(|| v.as_u64()))
                .unwrap_or(0);
            if reported_size > MAX_CLOUD_DOC_BYTES as u64 {
                return Err(AtlasError::Messaggio(
                    "Documento Google Drive troppo grande (limite 4,5 MB).".to_string(),
                ));
            }

            let export_mime = match doc_mime.as_str() {
                "application/vnd.google-apps.document"
                | "application/vnd.google-apps.presentation" => Some("text/plain"),
                "application/vnd.google-apps.spreadsheet" => Some("text/csv"),
                _ => None,
            };
            let dl_url = if let Some(exp) = export_mime {
                format!(
                    "{GOOGLE_DRIVE_FILES_URL}/{}/export?mimeType={}",
                    urlencoding::encode(clean_id),
                    urlencoding::encode(exp)
                )
            } else {
                format!(
                    "{GOOGLE_DRIVE_FILES_URL}/{}?alt=media",
                    urlencoding::encode(clean_id)
                )
            };
            let dl_resp = self
                .http
                .get(&dl_url)
                .bearer_auth(&token)
                .timeout(Duration::from_secs(30))
                .send()
                .await?;
            if !dl_resp.status().is_success() {
                let _ = self.parse_google_json(dl_resp, "Google Drive").await?;
                return Err(AtlasError::Messaggio("Impossibile scaricare il file Google Drive.".to_string()));
            }
            dl_resp.bytes().await?.to_vec()
        };

        if bytes.len() > MAX_CLOUD_DOC_BYTES {
            return Err(AtlasError::Messaggio(
                "Documento scaricato superiore al limite di 4,5 MB.".to_string(),
            ));
        }

        let name_low = doc_name.to_lowercase();
        let mime_low = doc_mime.to_lowercase();
        let is_docx = name_low.ends_with(".docx")
            || mime_low.contains("wordprocessingml");
        let is_pdf = name_low.ends_with(".pdf") || mime_low == "application/pdf";

        let mut binary_for_ai: Option<(String, String)> = None;
        let extracted_raw: String;

        if is_docx {
            extracted_raw = extract_docx_text_from_bytes(&bytes).unwrap_or_else(|| {
                "Impossibile estrarre il testo da questo file .docx (archivio XML non leggibile).".to_string()
            });
        } else if is_pdf {
            let lossy = extract_pdf_text_lossy(&bytes);
            if lossy.chars().count() >= 40 {
                extracted_raw = lossy;
            } else {
                binary_for_ai = Some((BASE64_STD.encode(&bytes), "application/pdf".to_string()));
                extracted_raw = "[Documento PDF: testo compresso o basato su immagini. Premi 'Riassumi AI' per analizzarlo direttamente con il modello Vision.]".to_string();
            }
        } else if bytes.iter().take(512).any(|&b| b == 0) {
            return Err(AtlasError::Messaggio(format!(
                "Formato binario non testuale ({doc_name}, {doc_mime}). Apri il file nel cloud tramite il link."
            )));
        } else {
            extracted_raw = String::from_utf8_lossy(&bytes).into_owned();
        }

        let total_chars = extracted_raw.chars().count();
        let truncated = total_chars > MAX_CLOUD_DOC_CHARS;
        let content: String = if truncated {
            extracted_raw.chars().take(MAX_CLOUD_DOC_CHARS).collect()
        } else {
            extracted_raw
        };

        Ok((
            CloudDocumentReadResult {
                ok: true,
                provider: if norm_prov == "microsoft" {
                    "microsoft".to_string()
                } else {
                    "google".to_string()
                },
                id: clean_id.to_string(),
                name: doc_name,
                mime_type: doc_mime,
                web_url,
                truncated,
                content,
                summary: None,
                message: if truncated {
                    format!("Estratti i primi {MAX_CLOUD_DOC_CHARS} caratteri dal documento cloud.")
                } else {
                    "Documento cloud letto correttamente.".to_string()
                },
            },
            binary_for_ai,
        ))
    }
}

// ============================================================================
// 3. Helper Parsing Eventi, Tasks, Gmail RFC 2822 & Azioni Pendenti
// ============================================================================

/// Converte un nodo JSON evento di Google Calendar v3 nel modello unificato `CalendarEvent`.
fn parse_calendar_event(val: &Value) -> CalendarEvent {
    let start_node = val.get("start");
    let end_node = val.get("end");
    let start_dt = start_node
        .and_then(|s| s.get("dateTime"))
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let start_date = start_node
        .and_then(|s| s.get("date"))
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let end_dt = end_node
        .and_then(|s| s.get("dateTime"))
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let end_date = end_node
        .and_then(|s| s.get("date"))
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let all_day = start_dt.is_empty() && !start_date.is_empty();

    CalendarEvent {
        id: val.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        provider: "google".to_string(),
        summary: val
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("(Senza titolo)")
            .to_string(),
        start: if !start_dt.is_empty() { start_dt } else { start_date }.to_string(),
        end: if !end_dt.is_empty() { end_dt } else { end_date }.to_string(),
        location: val.get("location").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        description: val
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        html_link: val.get("htmlLink").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        all_day,
    }
}

/// Normalizza le stringhe data/ora di Microsoft Graph eliminando i zeri frazionali superflui.
///
/// Per eventi `all_day` conserva solo `YYYY-MM-DD`; altrimenti aggiunge `Z` se privo di offset.
fn format_ms_graph_utc_iso(raw: &str, all_day: bool) -> String {
    let clean = raw.trim();
    if clean.is_empty() {
        return String::new();
    }
    if all_day {
        return clean.chars().take(10).collect();
    }
    let trimmed_frac = clean.split('.').next().unwrap_or(clean);
    if trimmed_frac.ends_with('Z') || trimmed_frac.contains('+') {
        trimmed_frac.to_string()
    } else {
        format!("{trimmed_frac}Z")
    }
}

/// Converte un nodo JSON evento di Microsoft Graph v1.0 nel modello unificato `CalendarEvent`.
fn parse_ms_calendar_event(val: &Value) -> CalendarEvent {
    let all_day = val.get("isAllDay").and_then(|v| v.as_bool()).unwrap_or(false);
    let start_raw = val
        .get("start")
        .and_then(|s| s.get("dateTime"))
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let end_raw = val
        .get("end")
        .and_then(|s| s.get("dateTime"))
        .and_then(|v| v.as_str())
        .unwrap_or_default();

    CalendarEvent {
        id: val.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        provider: "microsoft".to_string(),
        summary: val
            .get("subject")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("(Senza titolo)")
            .to_string(),
        start: format_ms_graph_utc_iso(start_raw, all_day),
        end: format_ms_graph_utc_iso(end_raw, all_day),
        location: val
            .get("location")
            .and_then(|l| l.get("displayName"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        description: val
            .get("bodyPreview")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        html_link: val.get("webLink").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        all_day,
    }
}

/// Converte un nodo JSON attività di Google Tasks v1 nel modello unificato `GoogleTaskItem`.
fn parse_task_item(val: &Value) -> GoogleTaskItem {
    let status = val.get("status").and_then(|v| v.as_str()).unwrap_or("");
    GoogleTaskItem {
        id: val.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        provider: "google".to_string(),
        list_id: "@default".to_string(),
        title: val
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("(Senza titolo)")
            .to_string(),
        notes: val.get("notes").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        due: val.get("due").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        completed: status.eq_ignore_ascii_case("completed"),
    }
}

/// Converte un nodo JSON attività di Microsoft To Do nel modello unificato `GoogleTaskItem`.
fn parse_ms_task_item(val: &Value, list_id: &str) -> GoogleTaskItem {
    let status = val.get("status").and_then(|v| v.as_str()).unwrap_or("");
    let due_raw = val
        .get("dueDateTime")
        .and_then(|d| d.get("dateTime"))
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    GoogleTaskItem {
        id: val.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        provider: "microsoft".to_string(),
        list_id: list_id.to_string(),
        title: val
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("(Senza titolo)")
            .to_string(),
        notes: val
            .get("body")
            .and_then(|b| b.get("content"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        due: format_ms_graph_utc_iso(due_raw, false),
        completed: status.eq_ignore_ascii_case("completed"),
    }
}

/// Estrae intestazioni `From`/`Subject`/`Date`, snippet e flag `UNREAD` da un messaggio Gmail v1.
fn parse_gmail_summary(val: &Value) -> GmailSummary {
    let headers = val
        .get("payload")
        .and_then(|p| p.get("headers"))
        .and_then(|h| h.as_array())
        .cloned()
        .unwrap_or_default();
    let find_hdr = |name: &str| -> String {
        headers
            .iter()
            .find(|h| {
                h.get("name")
                    .and_then(|n| n.as_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
            .and_then(|h| h.get("value").and_then(|v| v.as_str()))
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let unread = val
        .get("labelIds")
        .and_then(|v| v.as_array())
        .is_some_and(|labels| labels.iter().any(|l| l.as_str() == Some("UNREAD")));

    GmailSummary {
        id: val.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        provider: "google".to_string(),
        thread_id: val
            .get("threadId")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        from: find_hdr("From"),
        subject: {
            let s = find_hdr("Subject");
            if s.is_empty() { "(Senza oggetto)".to_string() } else { s }
        },
        date: find_hdr("Date"),
        snippet: val.get("snippet").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        unread,
    }
}

/// Converte un messaggio Inbox di Microsoft Graph nel modello riepilogativo `GmailSummary`.
fn parse_ms_email_summary(val: &Value) -> GmailSummary {
    let addr = val.get("from").and_then(|f| f.get("emailAddress"));
    let from_name = addr.and_then(|a| a.get("name")).and_then(|v| v.as_str()).unwrap_or("").trim();
    let from_mail = addr
        .and_then(|a| a.get("address"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let from = match (from_name.is_empty(), from_mail.is_empty()) {
        (false, false) if from_name != from_mail => format!("{from_name} <{from_mail}>"),
        (false, _) => from_name.to_string(),
        (_, false) => from_mail.to_string(),
        _ => String::new(),
    };
    let subj = val
        .get("subject")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("(Senza oggetto)")
        .to_string();
    let is_read = val.get("isRead").and_then(|v| v.as_bool()).unwrap_or(true);

    GmailSummary {
        id: val.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        provider: "microsoft".to_string(),
        thread_id: val
            .get("conversationId")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        from,
        subject: subj,
        date: val
            .get("receivedDateTime")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        snippet: val
            .get("bodyPreview")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        unread: !is_read,
    }
}

/// Parsa una data/ora RFC 3339 oppure locale naive ISO (`YYYY-MM-DD[T ]HH:MM[:SS]`).
fn normalize_rfc3339_datetime(raw: &str) -> AtlasResult<DateTime<chrono::FixedOffset>> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        return Ok(dt);
    }
    for fmt in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(raw, fmt) {
            if let Some(local_dt) = Local.from_local_datetime(&naive).earliest() {
                return Ok(local_dt.fixed_offset());
            }
        }
    }
    Err(AtlasError::Messaggio(format!(
        "Formato data/ora non valido ('{raw}'): usa ISO 8601 es. 2026-12-08T09:30:00+01:00"
    )))
}

/// Costruisce gli oggetti JSON `start`/`end` richiesti da Google Calendar (`date` o `dateTime`).
fn build_calendar_start_end(start_raw: &str, end_raw: &str) -> AtlasResult<(Value, Value)> {
    if start_raw.len() == 10 && !start_raw.contains('T') {
        let d = NaiveDate::parse_from_str(start_raw, "%Y-%m-%d").map_err(|_| {
            AtlasError::Messaggio(format!("Data non valida ('{start_raw}'): usa YYYY-MM-DD."))
        })?;
        let end_date_str = if !end_raw.is_empty() {
            end_raw.to_string()
        } else {
            (d + ChronoDuration::days(1)).format("%Y-%m-%d").to_string()
        };
        return Ok((json!({ "date": start_raw }), json!({ "date": end_date_str })));
    }

    let start_dt = normalize_rfc3339_datetime(start_raw)?;
    let end_dt = if !end_raw.is_empty() {
        normalize_rfc3339_datetime(end_raw)?
    } else {
        start_dt + ChronoDuration::hours(1)
    };
    Ok((
        json!({ "dateTime": start_dt.to_rfc3339() }),
        json!({ "dateTime": end_dt.to_rfc3339() }),
    ))
}

/// Costruisce `start`, `end` (in UTC) e il booleano `isAllDay` per Microsoft Graph Calendar.
fn build_ms_calendar_start_end(start_raw: &str, end_raw: &str) -> AtlasResult<(Value, Value, bool)> {
    if start_raw.len() == 10 && !start_raw.contains('T') {
        let d = NaiveDate::parse_from_str(start_raw, "%Y-%m-%d").map_err(|_| {
            AtlasError::Messaggio(format!("Data non valida ('{start_raw}'): usa YYYY-MM-DD."))
        })?;
        let end_date_str = if !end_raw.is_empty() {
            end_raw.to_string()
        } else {
            (d + ChronoDuration::days(1)).format("%Y-%m-%d").to_string()
        };
        return Ok((
            json!({ "dateTime": format!("{start_raw}T00:00:00"), "timeZone": "UTC" }),
            json!({ "dateTime": format!("{end_date_str}T00:00:00"), "timeZone": "UTC" }),
            true,
        ));
    }

    let start_dt = normalize_rfc3339_datetime(start_raw)?.with_timezone(&Utc);
    let end_dt = if !end_raw.is_empty() {
        normalize_rfc3339_datetime(end_raw)?.with_timezone(&Utc)
    } else {
        start_dt + ChronoDuration::hours(1)
    };
    Ok((
        json!({ "dateTime": start_dt.format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": "UTC" }),
        json!({ "dateTime": end_dt.format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": "UTC" }),
        false,
    ))
}

/// Normalizza una scadenza attività (`YYYY-MM-DD` o RFC 3339) in timestamp UTC ISO 8601.
fn normalize_task_due(raw: &str) -> Option<String> {
    let clean = raw.trim();
    if clean.is_empty() {
        return None;
    }
    if DateTime::parse_from_rfc3339(clean).is_ok() {
        return Some(clean.to_string());
    }
    if let Ok(d) = NaiveDate::parse_from_str(clean, "%Y-%m-%d") {
        return Some(format!("{}T00:00:00.000Z", d.format("%Y-%m-%d")));
    }
    None
}

/// Costruisce il messaggio MIME RFC 2822 UTF-8 codificato Base64 URL-safe per bozze Gmail.
///
/// L'oggetto viene codificato secondo RFC 2047 (`=?UTF-8?B?...?=`) per preservare accenti
/// italiani e simboli Unicode; l'intero messaggio è poi codificato `URL_SAFE_NO_PAD` come
/// richiesto dal campo `message.raw` dell'API Gmail.
pub fn build_gmail_draft_raw(to: &str, subject: &str, body: &str) -> String {
    let encoded_subj = format!(
        "=?UTF-8?B?{}?=",
        base64::engine::general_purpose::STANDARD.encode(subject.as_bytes())
    );
    let mime = format!(
        "To: {to}\r\nSubject: {encoded_subj}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{body}"
    );
    URL_SAFE_NO_PAD.encode(mime.as_bytes())
}

/// Parsa un tag di scrittura Workspace in un `PendingAction` per richiedere conferma in chat.
///
/// Supporta `CALENDARIO_CREA`, `CALENDARIO_MODIFICA`, `ATTIVITA_CREA`, `ATTIVITA_COMPLETA`,
/// `GMAIL_BOZZA` e `MAIL_BOZZA`. Restituisce `None` se il JSON non è un oggetto o mancano i
/// campi obbligatori per l'azione richiesta.
pub fn parse_pending_workspace_action(tipo: &str, arg: &str) -> Option<PendingAction> {
    let payload: Value = serde_json::from_str(arg.trim()).ok()?;
    if !payload.is_object() {
        return None;
    }
    let id = format!("act-{}", Uuid::new_v4());
    match tipo {
        "CALENDARIO_CREA" => {
            let summary = payload.get("summary").and_then(|v| v.as_str()).unwrap_or("").trim();
            let start = payload.get("start").and_then(|v| v.as_str()).unwrap_or("").trim();
            if summary.is_empty() || start.is_empty() {
                return None;
            }
            let loc = payload.get("location").and_then(|v| v.as_str()).unwrap_or("").trim();
            let mut summary_text = format!("Evento: \"{summary}\" · Inizio: {start}");
            if !loc.is_empty() {
                summary_text.push_str(&format!(" · Luogo: {loc}"));
            }
            Some(PendingAction {
                id,
                kind: "calendar_create".to_string(),
                title: "Creare evento su Google Calendar?".to_string(),
                summary: summary_text,
                payload,
            })
        }
        "CALENDARIO_MODIFICA" => {
            let event_id = payload
                .get("event_id")
                .or_else(|| payload.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if event_id.is_empty() {
                return None;
            }
            let title_ev = payload
                .get("summary")
                .and_then(|v| v.as_str())
                .unwrap_or(event_id);
            let start = payload.get("start").and_then(|v| v.as_str()).unwrap_or("").trim();
            let summary_text = if start.is_empty() {
                format!("Aggiornare evento \"{title_ev}\"")
            } else {
                format!("Aggiornare \"{title_ev}\" · Nuovo orario: {start}")
            };
            Some(PendingAction {
                id,
                kind: "calendar_update".to_string(),
                title: "Modificare evento su Google Calendar?".to_string(),
                summary: summary_text,
                payload,
            })
        }
        "ATTIVITA_CREA" => {
            let title = payload.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
            if title.is_empty() {
                return None;
            }
            let due = payload.get("due").and_then(|v| v.as_str()).unwrap_or("").trim();
            let summary_text = if due.is_empty() {
                format!("Nuova attività: \"{title}\"")
            } else {
                format!("Nuova attività: \"{title}\" · Scadenza: {due}")
            };
            Some(PendingAction {
                id,
                kind: "task_create".to_string(),
                title: "Aggiungere attività su Google Tasks?".to_string(),
                summary: summary_text,
                payload,
            })
        }
        "ATTIVITA_COMPLETA" => {
            let task_id = payload
                .get("task_id")
                .or_else(|| payload.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if task_id.is_empty() {
                return None;
            }
            let title = payload.get("title").and_then(|v| v.as_str()).unwrap_or(task_id);
            Some(PendingAction {
                id,
                kind: "task_complete".to_string(),
                title: "Segnare completata l'attività?".to_string(),
                summary: format!("Attività: \"{title}\""),
                payload,
            })
        }
        "GMAIL_BOZZA" | "MAIL_BOZZA" => {
            let to = payload.get("to").and_then(|v| v.as_str()).unwrap_or("").trim();
            let subject = payload.get("subject").and_then(|v| v.as_str()).unwrap_or("").trim();
            if to.is_empty() || subject.is_empty() {
                return None;
            }
            Some(PendingAction {
                id,
                kind: "gmail_draft".to_string(),
                title: "Salvare bozza email?".to_string(),
                summary: format!("A: {to} · Oggetto: \"{subject}\""),
                payload,
            })
        }
        _ => None,
    }
}

/// Estrae i metadati dei file dalla risposta JSON di Google Drive v3 (`files`).
pub fn parse_google_drive_documents(val: &Value) -> Vec<CloudDocumentItem> {
    let mut out = Vec::new();
    let Some(items) = val.get("files").and_then(|v| v.as_array()) else {
        return out;
    };
    for f in items {
        let id = f.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if id.is_empty() || name.is_empty() {
            continue;
        }
        let mime_type = f.get("mimeType").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let size_bytes = f
            .get("size")
            .and_then(|v| v.as_str().and_then(|s| s.parse::<u64>().ok()).or_else(|| v.as_u64()))
            .unwrap_or(0);
        let modified_at = f
            .get("modifiedTime")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let web_url = f
            .get("webViewLink")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        out.push(CloudDocumentItem {
            id,
            provider: "google".to_string(),
            name,
            mime_type: mime_type.clone(),
            size_bytes,
            modified_at,
            web_url,
            is_google_workspace: mime_type.starts_with("application/vnd.google-apps."),
        });
    }
    out
}

/// Estrae i metadati dei file (escluse cartelle) dalla risposta JSON di Microsoft Graph OneDrive.
pub fn parse_onedrive_documents(val: &Value) -> Vec<CloudDocumentItem> {
    let mut out = Vec::new();
    let Some(items) = val.get("value").and_then(|v| v.as_array()) else {
        return out;
    };
    for f in items {
        if f.get("folder").is_some() {
            continue;
        }
        let id = f.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if id.is_empty() || name.is_empty() {
            continue;
        }
        let mime_type = f
            .get("file")
            .and_then(|fi| fi.get("mimeType"))
            .and_then(|v| v.as_str())
            .unwrap_or("application/octet-stream")
            .to_string();
        let size_bytes = f.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        let modified_at = f
            .get("lastModifiedDateTime")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let web_url = f.get("webUrl").and_then(|v| v.as_str()).unwrap_or("").to_string();
        out.push(CloudDocumentItem {
            id,
            provider: "microsoft".to_string(),
            name,
            mime_type,
            size_bytes,
            modified_at,
            web_url,
            is_google_workspace: false,
        });
    }
    out
}

/// Estrae testo pulito dal markup `word/document.xml` di un archivio OOXML `.docx`.
///
/// Sostituisce prima i tag strutturali di paragrafo/interruzione/tabulazione con `\n` e `\t`,
/// rimuove ogni tag XML con una semplice macchina a stati (`in_tag`), decodifica le cinque
/// entità XML standard ed elimina le righe vuote residue.
pub fn extract_text_from_word_xml(xml: &str) -> String {
    let with_breaks = xml
        .replace("</w:p>", "\n")
        .replace("<w:br/>", "\n")
        .replace("<w:br />", "\n")
        .replace("<w:tab/>", "\t")
        .replace("<w:tab />", "\t");
    let mut out = String::with_capacity(with_breaks.len() / 3);
    let mut in_tag = false;
    for ch in with_breaks.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let decoded = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'");
    decoded
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Estrae il testo di un file `.docx` in memoria decomprimendo `word/document.xml` con strumenti OS.
///
/// - Scrive temporaneamente i byte in `temp_dir()` e rimuove sempre il file prima di uscire.
/// - Su Windows usa `System.IO.Compression.FileSystem` via PowerShell (`CREATE_NO_WINDOW`)
///   evitando l'escape di apici singoli (`'` → `''`).
/// - Su Linux/macOS utilizza `unzip -p` senza dipendenze Cargo aggiuntive.
pub fn extract_docx_text_from_bytes(bytes: &[u8]) -> Option<String> {
    let tmp_path = std::env::temp_dir().join(format!("atlas-docx-{}.docx", Uuid::new_v4()));
    if fs::write(&tmp_path, bytes).is_err() {
        return None;
    }

    let xml_opt: Option<String>;
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let escaped = tmp_path.to_string_lossy().replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.IO.Compression.FileSystem; \
             $z = [System.IO.Compression.ZipFile]::OpenRead('{escaped}'); \
             $e = $z.GetEntry('word/document.xml'); \
             if ($null -ne $e) {{ \
               $r = New-Object System.IO.StreamReader($e.Open(), [System.Text.Encoding]::UTF8); \
               $r.ReadToEnd(); \
               $r.Close() \
             }}; \
             $z.Dispose()"
        );
        xml_opt = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    }
    #[cfg(not(target_os = "windows"))]
    {
        xml_opt = Command::new("unzip")
            .args(["-p", &tmp_path.to_string_lossy(), "word/document.xml"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    }
    let _ = fs::remove_file(&tmp_path);

    let xml = xml_opt?;
    let text = extract_text_from_word_xml(&xml);
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Estrattore testuale leggero per PDF non compressi (stringhe letterali `(testo) Tj`).
///
/// Gestisce sequenze di escape base (`\n`, `\r`, `\t`, `\\`, `\)`), limita la lunghezza di
/// ogni frammento a 300 byte e raccoglie fino a 800 frammenti. Restituisce stringa vuota se il
/// risultato contiene meno di 20 lettere alfabetiche (tipico di PDF compressi FlateDecode o
/// scansionati), segnalando al chiamante di attivare il fallback Vision AI.
pub fn extract_pdf_text_lossy(bytes: &[u8]) -> String {
    let raw = String::from_utf8_lossy(bytes);
    let mut chunks: Vec<String> = Vec::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '(' {
            let mut buf = String::new();
            let mut escaped = false;
            for inner in chars.by_ref() {
                if escaped {
                    match inner {
                        'n' => buf.push('\n'),
                        'r' => {}
                        't' => buf.push(' '),
                        other => buf.push(other),
                    }
                    escaped = false;
                    continue;
                }
                if inner == '\\' {
                    escaped = true;
                    continue;
                }
                if inner == ')' {
                    break;
                }
                buf.push(inner);
                if buf.len() > 300 {
                    break;
                }
            }
            let trimmed = buf.trim();
            if trimmed.len() >= 3
                && trimmed
                    .chars()
                    .all(|ch| ch.is_ascii_graphic() || ch.is_whitespace() || ch.is_alphabetic())
            {
                chunks.push(trimmed.to_string());
            }
            if chunks.len() >= 800 {
                break;
            }
        }
    }
    let joined = chunks.join(" ");
    if joined.chars().filter(|c| c.is_alphabetic()).count() < 20 {
        String::new()
    } else {
        joined
    }
}

// ============================================================================
// 4. Unit Test Modulo Workspace (Google & Microsoft Graph)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifica codifica RFC 2047 UTF-8 e Base64 URL-safe senza padding per bozze Gmail.
    #[test]
    fn test_build_gmail_draft_raw_utf8() {
        let b64 = build_gmail_draft_raw(
            "marco@example.com",
            "Riunione attività domani",
            "Ciao Marco,\nè confermato per domani mattina.",
        );
        assert!(!b64.contains('='));
        let decoded = URL_SAFE_NO_PAD.decode(b64.as_bytes()).expect("base64url valido");
        let raw = String::from_utf8(decoded).expect("utf8 valido");
        assert!(raw.contains("To: marco@example.com"));
        assert!(raw.contains("Subject: =?UTF-8?B?"));
        assert!(raw.contains("è confermato per domani mattina."));
    }

    /// Verifica il parsing dei tag di scrittura Workspace in `PendingAction` e gli scarti invalidi.
    #[test]
    fn test_parse_pending_workspace_actions() {
        let cal = parse_pending_workspace_action(
            "CALENDARIO_CREA",
            r#"{"summary":"Dentista","start":"2026-12-09T15:30:00+01:00","location":"Palermo"}"#,
        )
        .expect("azione calendario valida");
        assert_eq!(cal.kind, "calendar_create");
        assert!(cal.summary.contains("Dentista"));
        assert!(cal.summary.contains("Palermo"));

        let task = parse_pending_workspace_action(
            "ATTIVITA_CREA",
            r#"{"title":"Pagare bolletta","due":"2026-12-10"}"#,
        )
        .expect("azione task valida");
        assert_eq!(task.kind, "task_create");
        assert!(task.summary.contains("2026-12-10"));

        let draft = parse_pending_workspace_action(
            "MAIL_BOZZA",
            r#"{"to":"anna@example.com","subject":"Preventivo","body":"Ecco il riepilogo.","provider":"microsoft"}"#,
        )
        .expect("azione bozza valida");
        assert_eq!(draft.kind, "gmail_draft");
        assert!(draft.summary.contains("anna@example.com"));

        assert!(parse_pending_workspace_action("GMAIL_BOZZA", r#"{"to":""}"#).is_none());
        assert!(parse_pending_workspace_action("SCONOSCIUTO", "{}").is_none());
    }

    /// Verifica il mapping JSON di Microsoft Graph per eventi, attività To Do ed email Outlook.
    #[test]
    fn test_parse_microsoft_graph_calendar_task_mail() {
        let ev = parse_ms_calendar_event(&json!({
            "id": "ms-ev-1",
            "subject": "Call Outlook",
            "start": { "dateTime": "2026-12-08T10:00:00.0000000", "timeZone": "UTC" },
            "end": { "dateTime": "2026-12-08T11:00:00.0000000", "timeZone": "UTC" },
            "location": { "displayName": "Teams" },
            "isAllDay": false
        }));
        assert_eq!(ev.provider, "microsoft");
        assert_eq!(ev.summary, "Call Outlook");
        assert_eq!(ev.start, "2026-12-08T10:00:00Z");
        assert_eq!(ev.location, "Teams");

        let task = parse_ms_task_item(
            &json!({
                "id": "ms-task-1",
                "title": "Rinnovare assicurazione",
                "status": "notStarted",
                "dueDateTime": { "dateTime": "2026-12-15T00:00:00.0000000", "timeZone": "UTC" }
            }),
            "list-abc",
        );
        assert_eq!(task.provider, "microsoft");
        assert_eq!(task.list_id, "list-abc");
        assert!(!task.completed);
        assert_eq!(task.due, "2026-12-15T00:00:00Z");

        let mail = parse_ms_email_summary(&json!({
            "id": "ms-mail-1",
            "conversationId": "conv-1",
            "subject": "Fattura dicembre",
            "from": { "emailAddress": { "name": "Studio", "address": "info@studio.it" } },
            "receivedDateTime": "2026-12-07T18:20:00Z",
            "bodyPreview": "In allegato la fattura.",
            "isRead": false
        }));
        assert_eq!(mail.provider, "microsoft");
        assert_eq!(mail.from, "Studio <info@studio.it>");
        assert!(mail.unread);
    }

    /// Verifica il parsing dei metadati documenti Google Drive (incl. app native) e OneDrive.
    #[test]
    fn test_parse_cloud_documents_google_e_onedrive() {
        let g_val = json!({
            "files": [
                {
                    "id": "gd-1",
                    "name": "Contratto 2026",
                    "mimeType": "application/vnd.google-apps.document",
                    "modifiedTime": "2026-12-08T19:00:00Z",
                    "webViewLink": "https://docs.google.com/document/d/gd-1"
                },
                {
                    "id": "gd-2",
                    "name": "Budget.pdf",
                    "mimeType": "application/pdf",
                    "size": "20480",
                    "modifiedTime": "2026-12-08T18:00:00Z"
                }
            ]
        });
        let g_docs = parse_google_drive_documents(&g_val);
        assert_eq!(g_docs.len(), 2);
        assert!(g_docs[0].is_google_workspace);
        assert_eq!(g_docs[1].size_bytes, 20480);
        assert!(!g_docs[1].is_google_workspace);

        let ms_val = json!({
            "value": [
                {
                    "id": "folder-1",
                    "name": "Documenti",
                    "folder": { "childCount": 4 }
                },
                {
                    "id": "od-1",
                    "name": "Relazione_Q4.docx",
                    "size": 14500,
                    "lastModifiedDateTime": "2026-12-08T21:10:00Z",
                    "webUrl": "https://onedrive.live.com/od-1",
                    "file": { "mimeType": "application/vnd.openxmlformats-officedocument.wordprocessingml.document" }
                }
            ]
        });
        let od_docs = parse_onedrive_documents(&ms_val);
        assert_eq!(od_docs.len(), 1);
        assert_eq!(od_docs[0].provider, "microsoft");
        assert_eq!(od_docs[0].name, "Relazione_Q4.docx");
        assert_eq!(od_docs[0].size_bytes, 14500);
    }

    /// Verifica estrazione XML `.docx` con entità e comportamento lossy/fallback dei PDF.
    #[test]
    fn test_extract_docx_xml_text_and_pdf_fallback() {
        let xml = r#"<w:document><w:body><w:p><w:r><w:t>Titolo &amp; Note</w:t></w:r></w:p><w:p><w:r><w:t>Voce 1</w:t><w:tab/><w:t>Ok &lt;100&gt;</w:t></w:r></w:p></w:body></w:document>"#;
        let text = extract_text_from_word_xml(xml);
        assert!(text.contains("Titolo & Note"));
        assert!(text.contains("Voce 1\tOk <100>"));

        let simple_pdf = b"%PDF-1.4 (Documento di riepilogo vendite annuali ATLAS) Tj";
        let pdf_text = extract_pdf_text_lossy(simple_pdf);
        assert!(pdf_text.contains("Documento di riepilogo vendite"));

        let compressed_pdf = b"%PDF-1.5 \x00\x01\x02 stream binary only endstream";
        assert!(extract_pdf_text_lossy(compressed_pdf).is_empty());
    }
}
