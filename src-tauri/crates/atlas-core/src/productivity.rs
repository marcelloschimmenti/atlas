//! ATLAS Core - Servizio Produttività, Visione Contestuale, Clipboard & Snippet (Fase 11)
//!
//! Gestisce i prompt specializzati per visione webcam/schermo (OCR, debug errori,
//! estrazione tabelle), la lettura nativa multipiattaforma degli appunti di sistema,
//! le azioni rapide sulla clipboard e il catalogo persistente di template/snippet
//! in SQLite (`kv_meta`).

use crate::storage::MemoriaStore;
use crate::types::{AtlasError, AtlasResult, ClipboardTextResult, SnippetTemplate};
use chrono::Local;
use std::process::Command;
use uuid::Uuid;

// ============================================================================
// 1. Costanti & Template Predefiniti
// ============================================================================

const META_SNIPPETS_JSON: &str = "atlas_snippets_json";
const MAX_CLIPBOARD_INPUT_CHARS: usize = 24_000;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Restituisce i 5 template iniziali creati al primo avvio del modulo Studio.
fn default_snippets() -> Vec<SnippetTemplate> {
    let now = Local::now().to_rfc3339();
    vec![
        SnippetTemplate {
            id: "email_follow_up".to_string(),
            title: "Email Follow-Up".to_string(),
            category: "Email".to_string(),
            trigger: "followup".to_string(),
            body: "Oggetto: Aggiornamento — {{oggetto}}\n\nBuongiorno,\n\ncome anticipato il {{data}}, ti aggiorno su questo punto:\n{{note}}\n\nResto a disposizione per eventuali chiarimenti.\nCordiali saluti,".to_string(),
            is_builtin: true,
            updated_at: now.clone(),
        },
        SnippetTemplate {
            id: "bug_report".to_string(),
            title: "Bug Report Tecnico".to_string(),
            category: "Sviluppo".to_string(),
            trigger: "bug".to_string(),
            body: "## Bug Report — {{oggetto}}\n- Data/Ora: {{data}} {{ora}}\n\n### Contesto e Errore Rilevato\n{{note}}\n\n### Passi per Riprodurre\n1. ...\n\n### Esito Atteso\n...".to_string(),
            is_builtin: true,
            updated_at: now.clone(),
        },
        SnippetTemplate {
            id: "riunione_verbale".to_string(),
            title: "Verbale Riunione".to_string(),
            category: "Lavoro".to_string(),
            trigger: "verbale".to_string(),
            body: "# Verbale: {{oggetto}}\nData: {{data}} alle {{ora}}\n\n## Punti Discussi\n{{note}}\n\n## Decisioni & Prossimi Passi\n- [ ] Azione 1 — Responsabile\n- [ ] Azione 2 — Scadenza".to_string(),
            is_builtin: true,
            updated_at: now.clone(),
        },
        SnippetTemplate {
            id: "spiegazione_tecnica".to_string(),
            title: "Nota Tecnica / Handover".to_string(),
            category: "Documentazione".to_string(),
            trigger: "tecnica".to_string(),
            body: "### Nota Tecnica: {{oggetto}} ({{data}})\n\n**Sintesi operatività:**\n{{note}}\n\n**Verifiche consigliate:**\n- Controllo log e configurazione locale".to_string(),
            is_builtin: true,
            updated_at: now.clone(),
        },
        SnippetTemplate {
            id: "risposta_rapida".to_string(),
            title: "Risposta Rapida Messaggio".to_string(),
            category: "Chat".to_string(),
            trigger: "ok".to_string(),
            body: "Ciao, ricevuto su \"{{oggetto}}\". {{note}} Ti aggiorno appena completato.".to_string(),
            is_builtin: true,
            updated_at: now,
        },
    ]
}

// ============================================================================
// 2. Helper Puri di Normalizzazione & Prompting
// ============================================================================

/// Normalizza un payload base64 rimuovendo l'eventuale prefisso Data URL (`data:image/...;base64,`).
pub fn sanitize_image_base64(raw: &str, fallback_mime: &str) -> (String, String) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("data:") {
        if let Some((header, data)) = rest.split_once(',') {
            let mime = header
                .split(';')
                .next()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .unwrap_or(fallback_mime)
                .to_string();
            return (data.trim().to_string(), mime);
        }
    }
    let mime = if fallback_mime.trim().is_empty() {
        "image/jpeg".to_string()
    } else {
        fallback_mime.trim().to_string()
    };
    (trimmed.to_string(), mime)
}

/// Tronca in sicurezza un testo utente sul confine di carattere.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

// ============================================================================
// 3. Servizio ProductivityService
// ============================================================================

#[derive(Debug, Default, Clone)]
pub struct ProductivityService;

impl ProductivityService {
    pub fn new() -> Self {
        Self
    }

    /** Carica gli snippet da SQLite, inizializzando i template predefiniti al primo accesso. */
    pub fn list_snippets(&self, store: &MemoriaStore) -> Vec<SnippetTemplate> {
        if let Some(raw) = store.get_meta_value(META_SNIPPETS_JSON) {
            if let Ok(mut items) = serde_json::from_str::<Vec<SnippetTemplate>>(&raw) {
                if !items.is_empty() {
                    items.sort_by(|a, b| {
                        b.is_builtin
                            .cmp(&a.is_builtin)
                            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                    });
                    return items;
                }
            }
        }
        let defaults = default_snippets();
        if let Ok(serialized) = serde_json::to_string(&defaults) {
            let _ = store.set_meta_value(META_SNIPPETS_JSON, &serialized);
        }
        defaults
    }

    fn save_snippets(&self, store: &MemoriaStore, items: &[SnippetTemplate]) -> AtlasResult<()> {
        let serialized = serde_json::to_string(items)
            .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione snippet: {e}")))?;
        store.set_meta_value(META_SNIPPETS_JSON, &serialized)
    }

    /** Crea o aggiorna uno snippet personalizzato/predefinito e restituisce la lista aggiornata. */
    pub fn upsert_snippet(
        &self,
        store: &MemoriaStore,
        id: Option<&str>,
        title: &str,
        category: &str,
        trigger: &str,
        body: &str,
    ) -> AtlasResult<Vec<SnippetTemplate>> {
        let clean_title = title.trim();
        let clean_body = body.trim();
        if clean_title.is_empty() || clean_body.is_empty() {
            return Err(AtlasError::Messaggio(
                "Titolo e contenuto dello snippet sono obbligatori.".to_string(),
            ));
        }

        let clean_cat = if category.trim().is_empty() {
            "Personale".to_string()
        } else {
            category.trim().to_string()
        };
        let clean_trigger = trigger.trim().trim_start_matches('/').to_lowercase();
        let now = Local::now().to_rfc3339();
        let mut items = self.list_snippets(store);

        let target_id = id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        if let Some(existing_id) = target_id {
            if let Some(pos) = items.iter().position(|s| s.id == existing_id) {
                items[pos].title = clean_title.to_string();
                items[pos].category = clean_cat;
                items[pos].trigger = clean_trigger;
                items[pos].body = clean_body.to_string();
                items[pos].updated_at = now;
            } else {
                items.push(SnippetTemplate {
                    id: existing_id,
                    title: clean_title.to_string(),
                    category: clean_cat,
                    trigger: clean_trigger,
                    body: clean_body.to_string(),
                    is_builtin: false,
                    updated_at: now,
                });
            }
        } else {
            let new_id = format!(
                "snip_{}",
                Uuid::new_v4().to_string().replace('-', "")[..10].to_string()
            );
            items.push(SnippetTemplate {
                id: new_id,
                title: clean_title.to_string(),
                category: clean_cat,
                trigger: clean_trigger,
                body: clean_body.to_string(),
                is_builtin: false,
                updated_at: now,
            });
        }

        self.save_snippets(store, &items)?;
        Ok(self.list_snippets(store))
    }

    /** Elimina uno snippet tramite ID (mantenendo almeno i template di sistema se richiesto o ricreandoli se svuotato). */
    pub fn delete_snippet(
        &self,
        store: &MemoriaStore,
        id: &str,
    ) -> AtlasResult<Vec<SnippetTemplate>> {
        let clean_id = id.trim();
        let mut items = self.list_snippets(store);
        let before = items.len();
        items.retain(|s| s.id != clean_id);
        if items.len() == before {
            return Err(AtlasError::Messaggio("Snippet non trovato.".to_string()));
        }
        if items.is_empty() {
            items = default_snippets();
        }
        self.save_snippets(store, &items)?;
        Ok(self.list_snippets(store))
    }

    /** Trova uno snippet per ID esatto oppure per keyword/trigger. */
    pub fn find_snippet(&self, store: &MemoriaStore, id_or_trigger: &str) -> Option<SnippetTemplate> {
        let needle = id_or_trigger.trim().trim_start_matches('/').to_lowercase();
        if needle.is_empty() {
            return None;
        }
        let items = self.list_snippets(store);
        items
            .iter()
            .find(|s| s.id.to_lowercase() == needle)
            .cloned()
            .or_else(|| {
                items
                    .iter()
                    .find(|s| !s.trigger.is_empty() && s.trigger.to_lowercase() == needle)
                    .cloned()
            })
            .or_else(|| {
                items
                    .iter()
                    .find(|s| s.title.to_lowercase().contains(&needle))
                    .cloned()
            })
    }

    /** Compila deterministicamente i segnaposto `{{note}}`, `{{data}}`, `{{ora}}`, `{{oggetto}}`. */
    pub fn render_template_deterministic(
        &self,
        tpl: &SnippetTemplate,
        notes: &str,
        subject: Option<&str>,
    ) -> String {
        let now = Local::now();
        let data_str = now.format("%d/%m/%Y").to_string();
        let ora_str = now.format("%H:%M").to_string();
        let note_val = if notes.trim().is_empty() {
            "Nessun dettaglio aggiuntivo.".to_string()
        } else {
            notes.trim().to_string()
        };
        let obj_val = subject
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| tpl.title.clone());

        tpl.body
            .replace("{{note}}", &note_val)
            .replace("{{data}}", &data_str)
            .replace("{{ora}}", &ora_str)
            .replace("{{oggetto}}", &obj_val)
    }

    /** Costruisce il prompt AI per rifinire uno snippet mantenendone tono e struttura. */
    pub fn build_snippet_ai_prompt(
        &self,
        tpl: &SnippetTemplate,
        notes: &str,
        subject: Option<&str>,
        rendered_base: &str,
    ) -> String {
        let obj = subject
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&tpl.title);
        format!(
            "Rifinisci e completa in italiano questo modello di risposta mantenendo esattamente la struttura chiara e professionale.\n\
             Template: {} (categoria: {})\n\
             Oggetto: {}\n\
             Appunti grezzi utente: {}\n\n\
             Bozza compilata di partenza:\n{}\n\n\
             Restituisci SOLO il testo finale pronto da copiare e incollare, senza preamboli né commenti.",
            tpl.title,
            tpl.category,
            obj,
            if notes.trim().is_empty() {
                "(nessun appunto aggiuntivo)"
            } else {
                notes.trim()
            },
            rendered_base
        )
    }

    /** Restituisce il prompt specializzato di visione AI per la modalità selezionata. */
    pub fn vision_prompt_for_mode(&self, mode: &str, custom_prompt: Option<&str>) -> String {
        let extra = custom_prompt
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("");
        let base = match mode.trim().to_lowercase().as_str() {
            "ocr" => {
                "Estrai fedelmente tutto il testo visibile nell'immagine o nello schermo (OCR), mantenendo ordine, intestazioni e valori numerici principali."
            }
            "error_debug" => {
                "Analizza lo screenshot o la foto alla ricerca di messaggi di errore, stack trace, codici di stato o anomalie UI. Spiega in italiano la causa più probabile e i passi pratici per risolvere."
            }
            "table_extract" => {
                "Estrai eventuali tabelle, elenchi o dati strutturati presenti nell'immagine formattandoli in Markdown ordinato e aggiungendo una breve sintesi dei punti chiave."
            }
            "custom" if !extra.is_empty() => return extra.to_string(),
            _ => {
                "Analizza questa immagine in italiano: descrivi con chiarezza gli elementi principali, eventuale testo leggibile e dettagli utili all'utente."
            }
        };

        if extra.is_empty() {
            base.to_string()
        } else {
            format!("{base}\n\nRichiesta specifica dell'utente: {extra}")
        }
    }

    /** Costruisce il prompt AI per l'azione rapida richiesta sugli appunti. */
    pub fn build_clipboard_prompt(
        &self,
        text: &str,
        action: &str,
        custom_prompt: Option<&str>,
    ) -> String {
        let clipped = truncate_chars(text.trim(), MAX_CLIPBOARD_INPUT_CHARS);
        let extra = custom_prompt
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("");
        match action.trim().to_lowercase().as_str() {
            "summarize" => format!(
                "Riassumi in italiano in modo chiaro e schematico (massimo 6 punti elenco) il seguente testo copiato negli appunti:\n\n{clipped}"
            ),
            "translate_it" => format!(
                "Traduci in italiano naturale e accurato il seguente testo, restituendo solo la traduzione pulita:\n\n{clipped}"
            ),
            "translate_en" => format!(
                "Translate the following text into clear, natural English, returning only the clean translation:\n\n{clipped}"
            ),
            "fix_grammar" => format!(
                "Correggi ortografia, grammatica, punteggiatura e fluidità mantenendo il tono e il significato originali. Restituisci solo il testo corretto:\n\n{clipped}"
            ),
            "extract_actions" => format!(
                "Estrai dal testo seguente una lista puntata chiara di cose da fare, scadenze e decisioni chiave (in italiano):\n\n{clipped}"
            ),
            "explain_code" => format!(
                "Analizza il seguente frammento di codice o log di errore in italiano: spiega cosa fa, segnala eventuali bug/problemi e proponi la soluzione più pulita:\n\n{clipped}"
            ),
            "custom" => {
                if extra.is_empty() {
                    format!("Elabora in italiano il seguente testo degli appunti:\n\n{clipped}")
                } else {
                    format!("{extra}\n\nTesto:\n{clipped}")
                }
            }
            _ => format!(
                "Analizza e sintetizza in italiano il seguente contenuto copiato negli appunti:\n\n{clipped}"
            ),
        }
    }

    /** Legge in modo sicuro e non invasivo il contenuto testuale corrente della clipboard di sistema. */
    pub fn read_system_clipboard(&self) -> ClipboardTextResult {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let script = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Get-Clipboard -Raw";
            match Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-Command",
                    script,
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                Ok(out) if out.status.success() => {
                    let raw = String::from_utf8_lossy(&out.stdout)
                        .trim_end_matches(&['\r', '\n'][..])
                        .to_string();
                    let chars = raw.chars().count();
                    let clipped = truncate_chars(&raw, MAX_CLIPBOARD_INPUT_CHARS);
                    return ClipboardTextResult {
                        ok: true,
                        supported: true,
                        text: clipped,
                        chars,
                        message: if chars == 0 {
                            "Appunti vuoti o contenuto non testuale.".to_string()
                        } else {
                            format!("Letti {chars} caratteri dagli appunti Windows.")
                        },
                    };
                }
                Ok(out) => {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return ClipboardTextResult {
                        ok: false,
                        supported: true,
                        text: String::new(),
                        chars: 0,
                        message: if err.is_empty() {
                            "Impossibile leggere gli appunti di sistema.".to_string()
                        } else {
                            format!("Errore lettura appunti: {err}")
                        },
                    };
                }
                Err(e) => {
                    return ClipboardTextResult {
                        ok: false,
                        supported: true,
                        text: String::new(),
                        chars: 0,
                        message: format!("PowerShell non disponibile per la clipboard: {e}"),
                    };
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            match Command::new("pbpaste").output() {
                Ok(out) if out.status.success() => {
                    let raw = String::from_utf8_lossy(&out.stdout).to_string();
                    let chars = raw.chars().count();
                    return ClipboardTextResult {
                        ok: true,
                        supported: true,
                        text: truncate_chars(&raw, MAX_CLIPBOARD_INPUT_CHARS),
                        chars,
                        message: if chars == 0 {
                            "Appunti macOS vuoti.".to_string()
                        } else {
                            format!("Letti {chars} caratteri da pbpaste.")
                        },
                    };
                }
                Ok(_) | Err(_) => {
                    return ClipboardTextResult {
                        ok: false,
                        supported: true,
                        text: String::new(),
                        chars: 0,
                        message: "Impossibile leggere la clipboard tramite pbpaste.".to_string(),
                    };
                }
            }
        }

        #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
        {
            for (cmd, args) in [
                ("wl-paste", vec!["-n"]),
                ("xclip", vec!["-selection", "clipboard", "-o"]),
                ("xsel", vec!["-ob"]),
            ] {
                if let Ok(out) = Command::new(cmd).args(&args).output() {
                    if out.status.success() {
                        let raw = String::from_utf8_lossy(&out.stdout).to_string();
                        let chars = raw.chars().count();
                        return ClipboardTextResult {
                            ok: true,
                            supported: true,
                            text: truncate_chars(&raw, MAX_CLIPBOARD_INPUT_CHARS),
                            chars,
                            message: if chars == 0 {
                                "Appunti Linux vuoti.".to_string()
                            } else {
                                format!("Letti {chars} caratteri tramite {cmd}.")
                            },
                        };
                    }
                }
            }
            return ClipboardTextResult {
                ok: false,
                supported: false,
                text: String::new(),
                chars: 0,
                message: "Nessuna utility clipboard trovata (wl-paste/xclip/xsel). Incolla il testo manualmente."
                    .to_string(),
            };
        }

        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            ClipboardTextResult {
                ok: false,
                supported: false,
                text: String::new(),
                chars: 0,
                message: "Su mobile usa il pulsante Incolla o incolla il testo nel riquadro dedicato."
                    .to_string(),
            }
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

    fn temp_prod_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_prod_test_{}", Uuid::new_v4()))
    }

    #[test]
    fn test_snippets_seed_upsert_delete_e_match() {
        let dir = temp_prod_dir();
        let store = MemoriaStore::new(&dir);
        let svc = ProductivityService::new();

        let seeded = svc.list_snippets(&store);
        assert!(seeded.len() >= 5);
        assert!(seeded.iter().any(|s| s.id == "bug_report"));

        let matched = svc.find_snippet(&store, "/bug").unwrap();
        assert_eq!(matched.id, "bug_report");

        let after_upsert = svc
            .upsert_snippet(
                &store,
                None,
                "Saluto Cliente",
                "Vendite",
                "ciao",
                "Gentile cliente, {{note}} ({{data}})",
            )
            .unwrap();
        let custom = after_upsert
            .iter()
            .find(|s| s.title == "Saluto Cliente")
            .expect("Snippet personalizzato non salvato");
        let custom_id = custom.id.clone();

        let after_update = svc
            .upsert_snippet(
                &store,
                Some(&custom_id),
                "Saluto Cliente VIP",
                "Vendite",
                "/vip",
                "Gentile VIP: {{note}}",
            )
            .unwrap();
        assert!(after_update
            .iter()
            .any(|s| s.id == custom_id && s.title == "Saluto Cliente VIP" && s.trigger == "vip"));

        let after_delete = svc.delete_snippet(&store, &custom_id).unwrap();
        assert!(!after_delete.iter().any(|s| s.id == custom_id));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_render_template_e_prompt_builders() {
        let svc = ProductivityService::new();
        let tpl = SnippetTemplate {
            id: "t1".to_string(),
            title: "Test".to_string(),
            category: "Lavoro".to_string(),
            trigger: "test".to_string(),
            body: "Obj={{oggetto}} | Data={{data}} {{ora}} | Note={{note}}".to_string(),
            is_builtin: false,
            updated_at: String::new(),
        };

        let rendered = svc.render_template_deterministic(&tpl, "Verificare backup", Some("Sync"));
        assert!(rendered.contains("Obj=Sync"));
        assert!(rendered.contains("Note=Verificare backup"));
        assert!(!rendered.contains("{{data}}"));
        assert!(!rendered.contains("{{ora}}"));

        let (b64, mime) = sanitize_image_base64("data:image/png;base64,QUJD", "image/jpeg");
        assert_eq!(b64, "QUJD");
        assert_eq!(mime, "image/png");

        let vision_err = svc.vision_prompt_for_mode("error_debug", Some("Focus su CORS"));
        assert!(vision_err.contains("stack trace"));
        assert!(vision_err.contains("Focus su CORS"));

        let clip = svc.build_clipboard_prompt("Hello world", "translate_it", None);
        assert!(clip.contains("Traduci in italiano"));
        assert!(clip.contains("Hello world"));
    }
}
