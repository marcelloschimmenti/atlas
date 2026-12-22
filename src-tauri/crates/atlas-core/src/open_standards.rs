//! ATLAS Core - Connettori Standard Aperti: CalDAV/iCal, CardDAV, RSS/Atom & IMAP/SMTP (Fase 18)
//!
//! ## Ruolo architetturale
//! Offre integrazioni 100% gratuite, locali e indipendenti da vendor cloud tramite protocolli
//! aperti standardizzati:
//! - **Calendari `CalDAV` / iCalendar (`.ics`, `webcal://`, `webcals://`):** compatibile con
//!   Nextcloud, Radicale, iCloud e feed pubblici;
//! - **Rubriche `CardDAV` / vCard (`.vcf`):** estrazione di nome, email, telefono e organizzazione;
//! - **Feed `RSS 2.0` / `Atom`:** aggregazione leggera di notizie/articoli senza servizi terzi;
//! - **Posta `IMAP` / `SMTP`:** client TCP leggero compatibile con Proton Mail Bridge
//!   (`127.0.0.1:1143/1025`) e server mail locali/LAN.
//!
//! ## Sicurezza, persistenza e fallback
//! - I metadati non sensibili degli account sono salvati in SQLite (`kv_meta`, chiave
//!   `open_standards_accounts_v1`); le password risiedono esclusivamente nel Vault cifrato
//!   AES-256-GCM con prefisso `open_std_pwd_`.
//! - Il client `IMAP` opera **in sola lettura** (`BODY.PEEK`) così da non alterare il flag
//!   `\Seen` delle email dell'utente sul server remoto.
//! - Il client `SMTP` è protetto da **conferma esplicita obbligatoria** (`confirmed == true`)
//!   e applica il dot-stuffing RFC 5321 (`\n.` → `\n..`) nel corpo del messaggio.
//! - Le operazioni socket bloccanti (`IMAP`/`SMTP`) girano dentro `tokio::task::spawn_blocking`
//!   con timeout espliciti (6s in lettura/scrittura) per non bloccare il runtime asincrono.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::Duration;

use base64::Engine;
use chrono::Utc;
use regex::Regex;
use reqwest::Client;

use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, OpenAccountConfig, OpenAccountInput, OpenCalendarEvent,
    OpenContactEntry, OpenEmailItem, OpenFeedItem, OpenSmtpSendResult, OpenStandardsOverview,
};

// ============================================================================
// 1. Costanti di Configurazione & Limiti Sicurezza
// ============================================================================

/// Chiave in `kv_meta` SQLite dove viene serializzata la lista di account standard aperti.
const OPEN_ACCOUNTS_META_KEY: &str = "open_standards_accounts_v1";
/// Prefisso usato nel Vault cifrato per isolare le credenziali di ogni account (`open_std_pwd_<id>`).
const OPEN_PWD_VAULT_PREFIX: &str = "open_std_pwd_";
/// Numero massimo di articoli estratti per singolo feed RSS 2.0 o Atom.
const MAX_FEED_ITEMS: usize = 12;
/// Numero massimo di eventi `VEVENT` estratti per singola sorgente `.ics`/CalDAV.
const MAX_EVENTS_PER_SOURCE: usize = 20;
/// Numero massimo di contatti `VCARD` estratti per singola rubrica `.vcf`/CardDAV.
const MAX_CONTACTS_PER_SOURCE: usize = 30;

// ============================================================================
// 2. Parser Puri iCalendar (.ics), vCard (.vcf) & RSS/Atom XML
// ============================================================================

/// Normalizza il tipo di connettore aperto in uno dei quattro identificativi canonici.
///
/// Qualsiasi valore sconosciuto ripiega in modo sicuro su `"caldav_ics"`.
fn normalize_kind(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "carddav" | "vcard" => "carddav".to_string(),
        "rss" | "atom" | "rss_atom" | "feed" => "rss_atom".to_string(),
        "imap" | "smtp" | "imap_smtp" | "mail" => "imap_smtp".to_string(),
        _ => "caldav_ics".to_string(),
    }
}

/// Compone la chiave univoca del Vault associata all'account standard aperto `id`.
fn secret_key_for_account(id: &str) -> String {
    format!("{OPEN_PWD_VAULT_PREFIX}{id}")
}

/// Ricompone le righe ripiegate (line folding RFC 5545 / RFC 6350) di file `.ics` e `.vcf`.
///
/// Negli standard iCalendar e vCard una riga lunga viene spezzata andando a capo e iniziando
/// la riga successiva con uno spazio (`' '`) o una tabulazione (`'\t'`). Questa funzione
/// normalizza i terminatori `\r\n` e riaggancia i segmenti continuati alla riga precedente.
fn unfold_ical_lines(raw: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.replace("\r\n", "\n").lines() {
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(line.to_string());
    }
    lines
}

/// Ripulisce un frammento testuale XML/HTML rimuovendo `CDATA`, tag e principali entità HTML.
///
/// Collassa inoltre sequenze multiple di whitespace in singoli spazi per ottenere titoli
/// e riassunti leggibili nella UI.
fn decode_xml_text(raw: &str) -> String {
    let without_cdata = raw.replace("<![CDATA[", "").replace("]]>", "");
    let tag_re = Regex::new(r"<[^>]+>").expect("regex xml tag valida");
    tag_re
        .replace_all(&without_cdata, " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Estrae e decodifica il contenuto testuale del primo tag `<tag ...>...</tag>` nel blocco XML.
///
/// I flag regex `(?is)` rendono il matching case-insensitive e multiriga (`.` include `\n`).
fn extract_tag_value(block: &str, tag: &str) -> String {
    let pattern = format!(r"(?is)<{tag}(?:\s[^>]*)?>(.*?)</{tag}>");
    let Ok(re) = Regex::new(&pattern) else {
        return String::new();
    };
    re.captures(block)
        .and_then(|c| c.get(1).map(|m| decode_xml_text(m.as_str())))
        .unwrap_or_default()
}

/// Estrae eventi `VEVENT` da testo iCalendar (`.ics`) o risposta XML CalDAV.
///
/// Gestisce il line folding RFC 5545, i parametri di proprietà (es. `DTSTART;TZID=...:`),
/// l'unescape base (`\,`, `\n`) e tronca il risultato a `MAX_EVENTS_PER_SOURCE`.
pub fn parse_ical_events(raw_text: &str, account_name: &str) -> Vec<OpenCalendarEvent> {
    let mut events = Vec::new();
    let lines = unfold_ical_lines(raw_text);
    let mut current: Option<OpenCalendarEvent> = None;

    for line in lines {
        let t = line.trim();
        // Inizio di un nuovo blocco evento iCalendar.
        if t.eq_ignore_ascii_case("BEGIN:VEVENT") {
            current = Some(OpenCalendarEvent {
                account_name: account_name.to_string(),
                ..Default::default()
            });
            continue;
        }
        // Chiusura blocco: salva l'evento solo se possiede un titolo (`SUMMARY`).
        if t.eq_ignore_ascii_case("END:VEVENT") {
            if let Some(ev) = current.take() {
                if !ev.summary.is_empty() {
                    events.push(ev);
                    if events.len() >= MAX_EVENTS_PER_SOURCE {
                        break;
                    }
                }
            }
            continue;
        }
        let Some(ref mut ev) = current else {
            continue;
        };
        // Separa `CHIAVE;PARAM=VAL:CONTENUTO` estraendo solo la chiave canonica in maiuscolo.
        if let Some((prop, val)) = t.split_once(':') {
            let key = prop.split(';').next().unwrap_or("").to_ascii_uppercase();
            let clean = val
                .replace("\\,", ",")
                .replace("\\n", " ")
                .trim()
                .to_string();
            match key.as_str() {
                "UID" => ev.uid = clean,
                "SUMMARY" => ev.summary = clean,
                "DTSTART" => ev.start = clean,
                "DTEND" => ev.end = clean,
                "LOCATION" => ev.location = clean,
                _ => {}
            }
        }
    }
    events
}

/// Estrae contatti `VCARD` da file `.vcf` o risposta CardDAV.
///
/// Conserva il primo `EMAIL` e il primo `TEL` incontrati (evitando che recapiti secondari
/// sovrascrivano quelli principali) e sostituisce il separatore `;` di `ORG` con uno spazio.
/// Risulta limitato a `MAX_CONTACTS_PER_SOURCE` voci per proteggere memoria e UI.
pub fn parse_vcard_contacts(raw_text: &str, account_name: &str) -> Vec<OpenContactEntry> {
    let mut contacts = Vec::new();
    let lines = unfold_ical_lines(raw_text);
    let mut current: Option<OpenContactEntry> = None;

    for line in lines {
        let t = line.trim();
        if t.eq_ignore_ascii_case("BEGIN:VCARD") {
            current = Some(OpenContactEntry {
                account_name: account_name.to_string(),
                ..Default::default()
            });
            continue;
        }
        // Scarta eventuali vCard prive sia di nome completo (`FN`) sia di email.
        if t.eq_ignore_ascii_case("END:VCARD") {
            if let Some(c) = current.take() {
                if !c.full_name.is_empty() || !c.email.is_empty() {
                    contacts.push(c);
                    if contacts.len() >= MAX_CONTACTS_PER_SOURCE {
                        break;
                    }
                }
            }
            continue;
        }
        let Some(ref mut c) = current else {
            continue;
        };
        if let Some((prop, val)) = t.split_once(':') {
            let key = prop.split(';').next().unwrap_or("").to_ascii_uppercase();
            let clean = val.trim().to_string();
            match key.as_str() {
                "FN" => c.full_name = clean,
                "EMAIL" if c.email.is_empty() => c.email = clean,
                "TEL" if c.phone.is_empty() => c.phone = clean,
                "ORG" => c.org = clean.replace(';', " ").trim().to_string(),
                _ => {}
            }
        }
    }
    contacts
}

/// Estrae notizie/articoli da feed XML `RSS 2.0` (`<item>`) oppure `Atom` (`<entry>`).
///
/// Prova prima il formato `RSS 2.0`; solo se non produce risultati esegue il fallback sul
/// formato `Atom` (dove il link può risiedere nell'attributo `href` di `<link .../>` e il
/// testo riassuntivo in `<summary>` o `<content>`). Ogni riassunto è troncato a 220 caratteri.
pub fn parse_rss_atom_items(xml_text: &str, account_name: &str) -> Vec<OpenFeedItem> {
    let mut items = Vec::new();

    // Passata 1: feed RSS 2.0 (`<item>...</item>`).
    if let Ok(re_rss) = Regex::new(r"(?is)<item(?:\s[^>]*)?>(.*?)</item>") {
        for cap in re_rss.captures_iter(xml_text).take(MAX_FEED_ITEMS) {
            let block = cap.get(1).map(|m| m.as_str()).unwrap_or("");
            let title = extract_tag_value(block, "title");
            let link = extract_tag_value(block, "link");
            let published = extract_tag_value(block, "pubDate");
            let summary: String = extract_tag_value(block, "description")
                .chars()
                .take(220)
                .collect();
            if !title.is_empty() {
                items.push(OpenFeedItem {
                    account_name: account_name.to_string(),
                    title,
                    link,
                    published,
                    summary,
                });
            }
        }
    }

    // Passata 2 (fallback): feed Atom (`<entry>...</entry>`) se non sono stati trovati item RSS.
    if items.is_empty() {
        if let Ok(re_atom) = Regex::new(r"(?is)<entry(?:\s[^>]*)?>(.*?)</entry>") {
            let link_href_re = Regex::new(r#"(?i)<link[^>]*href=["']([^"']+)["']"#)
                .expect("regex atom link valida");
            for cap in re_atom.captures_iter(xml_text).take(MAX_FEED_ITEMS) {
                let block = cap.get(1).map(|m| m.as_str()).unwrap_or("");
                let title = extract_tag_value(block, "title");
                // In Atom `<link href="...">` ha priorità sul testo interno del tag.
                let link = link_href_re
                    .captures(block)
                    .and_then(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
                    .unwrap_or_else(|| extract_tag_value(block, "link"));
                let published = extract_tag_value(block, "updated");
                let raw_sum = extract_tag_value(block, "summary");
                let summary: String = if raw_sum.is_empty() {
                    extract_tag_value(block, "content")
                } else {
                    raw_sum
                }
                .chars()
                .take(220)
                .collect();
                if !title.is_empty() {
                    items.push(OpenFeedItem {
                        account_name: account_name.to_string(),
                        title,
                        link,
                        published,
                        summary,
                    });
                }
            }
        }
    }

    items
}

// ============================================================================
// 3. Client IMAP (Sola Lettura Header) & SMTP (Invio Protetto da Conferma)
// ============================================================================

/// Legge gli ultimi 8 messaggi della `INBOX` tramite protocollo TCP `IMAP4rev1` in sola lettura.
///
/// Parametri e default:
/// - `host_port`: `host:porta` (usa `:143` se la porta è omessa; Proton Bridge usa `127.0.0.1:1143`).
/// - Applica timeout di 6s in lettura/scrittura e limita le iterazioni di parsing per evitare
///   loop infiniti su server lenti o risposte anomale.
/// - Usa `BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE)]` per **non** marcare come letti i messaggi.
/// - Rimuove eventuali virgolette doppie da username/password prima del comando `LOGIN`.
fn imap_fetch_recent_headers(
    host_port: &str,
    username: &str,
    password: &str,
    account_name: &str,
) -> AtlasResult<Vec<OpenEmailItem>> {
    let addr = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:143")
    };
    let mut stream = TcpStream::connect(&addr)
        .map_err(|e| AtlasError::Messaggio(format!("Connessione IMAP '{addr}' fallita: {e}")))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(6)));

    // Clona lo stream TCP per separare lettura bufferizzata e scrittura dei comandi taggati.
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut greeting = String::new();
    let _ = reader.read_line(&mut greeting);

    // Previene injection di apici doppi nella stringa quotata del comando IMAP `LOGIN`.
    let safe_user = username.replace('"', "");
    let safe_pwd = password.replace('"', "");
    // Pipelining dei comandi A1 (autenticazione) e A2 (selezione INBOX per leggere `EXISTS`).
    writeln!(stream, "A1 LOGIN \"{safe_user}\" \"{safe_pwd}\"\r")?;
    writeln!(stream, "A2 SELECT INBOX\r")?;
    stream.flush()?;

    let mut exists = 0usize;
    let mut buf = String::new();
    for _ in 0..80 {
        buf.clear();
        if reader.read_line(&mut buf).unwrap_or(0) == 0 {
            break;
        }
        let up = buf.to_ascii_uppercase();
        // Estrae N dalla risposta untagged `* N EXISTS` che indica il totale messaggi in INBOX.
        if up.contains(" EXISTS") {
            if let Some(num) = buf
                .split_whitespace()
                .nth(1)
                .and_then(|n| n.parse::<usize>().ok())
            {
                exists = num;
            }
        }
        if buf.starts_with("A2 ") {
            if !up.contains("OK") {
                return Err(AtlasError::Messaggio(format!("IMAP login/select fallito: {}", buf.trim())));
            }
            break;
        }
        if buf.starts_with("A1 NO") || buf.starts_with("A1 BAD") {
            return Err(AtlasError::Messaggio(format!("Autenticazione IMAP rifiutata: {}", buf.trim())));
        }
    }

    let mut emails = Vec::new();
    if exists > 0 {
        // Scarica solo la coda degli ultimi 8 messaggi (`exists - 7` ..= `exists`, almeno da 1).
        let start_seq = exists.saturating_sub(7).max(1);
        writeln!(
            stream,
            "A3 FETCH {start_seq}:{exists} (FLAGS BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE)])\r"
        )?;
        stream.flush()?;

        let mut cur_uid = String::new();
        let mut cur_from = String::new();
        let mut cur_subj = String::new();
        let mut cur_date = String::new();
        let mut cur_unseen = true;

        // Limite di 400 righe per tutelarsi da header anomali o stream non terminati.
        for _ in 0..400 {
            buf.clear();
            if reader.read_line(&mut buf).unwrap_or(0) == 0 {
                break;
            }
            let t = buf.trim_end_matches(['\r', '\n']);
            // Inizio di una risposta untagged `* <seq> FETCH (...)`.
            if t.starts_with("* ") && t.to_ascii_uppercase().contains("FETCH") {
                cur_uid = t.split_whitespace().nth(1).unwrap_or("0").to_string();
                cur_from.clear();
                cur_subj.clear();
                cur_date.clear();
                cur_unseen = !t.contains("\\Seen");
            } else if let Some(val) = t.strip_prefix("From:").or_else(|| t.strip_prefix("FROM:")) {
                cur_from = val.trim().to_string();
            } else if let Some(val) = t.strip_prefix("Subject:").or_else(|| t.strip_prefix("SUBJECT:")) {
                cur_subj = val.trim().to_string();
            } else if let Some(val) = t.strip_prefix("Date:").or_else(|| t.strip_prefix("DATE:")) {
                cur_date = val.trim().to_string();
            } else if t == ")" && (!cur_subj.is_empty() || !cur_from.is_empty()) {
                // La riga `)` chiude il blocco FETCH corrente: finalizza l'header raccolto.
                emails.push(OpenEmailItem {
                    account_name: account_name.to_string(),
                    uid: cur_uid.clone(),
                    from: cur_from.clone(),
                    subject: if cur_subj.is_empty() { "(Senza oggetto)".into() } else { cur_subj.clone() },
                    date: cur_date.clone(),
                    unseen: cur_unseen,
                });
            } else if t.starts_with("A3 ") {
                break;
            }
        }
    }

    let _ = writeln!(stream, "A4 LOGOUT\r");
    // Inverte l'ordine così le email più recenti compaiono per prime nella UI.
    emails.reverse();
    Ok(emails)
}

/// Invia una email di testo semplice tramite protocollo TCP `SMTP` (es. Proton Mail Bridge).
///
/// Effetti collaterali e sicurezza:
/// - Usa `:1025` come porta di default (tipica di Proton Bridge locale) se omessa.
/// - Autentica con `AUTH PLAIN` Base64 (`\0username\0password`) solo se entrambe le credenziali
///   sono valorizzate.
/// - Esegue il dot-stuffing RFC 5321 (`\n.` → `\n..`) affinché un punto a inizio riga nel
///   corpo email non chiuda prematuramente la fase `DATA`.
/// - **Nota:** il guardrail di conferma esplicita (`confirmed`) è applicato dal chiamante
///   `OpenStandardsService::send_smtp_email`.
fn smtp_send_plain(
    host_port: &str,
    username: &str,
    password: &str,
    to: &str,
    subject: &str,
    body: &str,
) -> AtlasResult<String> {
    let addr = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:1025")
    };
    let mut stream = TcpStream::connect(&addr)
        .map_err(|e| AtlasError::Messaggio(format!("Connessione SMTP '{addr}' fallita: {e}")))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(6)));
    let mut reader = BufReader::new(stream.try_clone()?);

    // Legge una risposta SMTP possibilmente multiriga: le righe intermedie hanno `-` al byte 3,
    // mentre l'ultima riga termina con spazio (`' '`) dopo il codice numerico a 3 cifre.
    let read_reply = |r: &mut BufReader<TcpStream>| -> String {
        let mut out = String::new();
        let mut line = String::new();
        while r.read_line(&mut line).unwrap_or(0) > 0 {
            out.push_str(&line);
            let bytes = line.as_bytes();
            if bytes.len() >= 4 && bytes[3] == b' ' {
                break;
            }
            if bytes.len() < 4 {
                break;
            }
            line.clear();
        }
        out
    };

    let _ = read_reply(&mut reader);
    writeln!(stream, "EHLO atlas.local\r")?;
    stream.flush()?;
    let _ = read_reply(&mut reader);

    // Autenticazione SASL `AUTH PLAIN` solo quando username e password sono forniti.
    if !username.trim().is_empty() && !password.trim().is_empty() {
        let auth_raw = format!("\0{}\0{}", username.trim(), password.trim());
        let b64 = base64::engine::general_purpose::STANDARD.encode(auth_raw.as_bytes());
        writeln!(stream, "AUTH PLAIN {b64}\r")?;
        stream.flush()?;
        let auth_rep = read_reply(&mut reader);
        if auth_rep.starts_with('5') || auth_rep.starts_with('4') {
            return Err(AtlasError::Messaggio(format!("SMTP AUTH fallita: {}", auth_rep.trim())));
        }
    }

    let sender = if username.contains('@') {
        username.trim().to_string()
    } else {
        format!("{}@localhost", username.trim())
    };
    writeln!(stream, "MAIL FROM:<{sender}>\r")?;
    stream.flush()?;
    let _ = read_reply(&mut reader);

    writeln!(stream, "RCPT TO:<{}>\r", to.trim())?;
    stream.flush()?;
    let _ = read_reply(&mut reader);

    writeln!(stream, "DATA\r")?;
    stream.flush()?;
    let _ = read_reply(&mut reader);

    // Trasmissione intestazioni UTF-8, corpo con dot-stuffing e terminatore `\r\n.\r\n`.
    writeln!(
        stream,
        "From: <{sender}>\r\nTo: <{}>\r\nSubject: {}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{}\r\n.\r",
        to.trim(),
        subject.trim(),
        body.replace("\n.", "\n..")
    )?;
    stream.flush()?;
    let data_rep = read_reply(&mut reader);
    let _ = writeln!(stream, "QUIT\r");

    if !data_rep.starts_with("250") && !data_rep.is_empty() {
        return Err(AtlasError::Messaggio(format!("Risposta SMTP inattesa: {}", data_rep.trim())));
    }
    Ok(format!("Email inviata tramite bridge SMTP a {}", to.trim()))
}

// ============================================================================
// 4. Servizio OpenStandardsService
// ============================================================================

/// Gestisce account standard aperti (`CalDAV/iCal`, `CardDAV`, `RSS/Atom`, `IMAP/SMTP`).
///
/// Riutilizza il client HTTP condiviso per feed e endpoint DAV, e isola l'I/O TCP
/// sincrono di `IMAP`/`SMTP` in thread bloccanti dedicati.
pub struct OpenStandardsService {
    client: Client,
}

impl OpenStandardsService {
    /// Crea una nuova istanza del servizio `OpenStandardsService`.
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// Elenca gli account standard aperti salvati localmente aggiornando il flag `has_password`.
    ///
    /// La password in chiaro non viene mai inclusa nella struttura restituita alla UI.
    pub fn list_accounts(&self, store: &MemoriaStore) -> Vec<OpenAccountConfig> {
        let mut list: Vec<OpenAccountConfig> = store
            .get_meta_value(OPEN_ACCOUNTS_META_KEY)
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();

        for acc in &mut list {
            acc.has_password = store
                .get_secret(&secret_key_for_account(&acc.id))
                .is_some();
        }
        list
    }

    /// Persiste la lista degli account standard aperti come JSON in SQLite (`kv_meta`).
    fn save_accounts(&self, store: &MemoriaStore, list: &[OpenAccountConfig]) -> AtlasResult<()> {
        store.set_meta_value(OPEN_ACCOUNTS_META_KEY, &serde_json::to_string(list)?)
    }

    /// Crea o aggiorna una sorgente standard aperta salvando la password cifrata nel Vault.
    ///
    /// Converte automaticamente gli schemi `webcal://` e `webcals://` in `https://` per la
    /// compatibilità con `reqwest`. Se `input.password` è `Some("")`, rimuove il segreto
    /// esistente; se è `None`, mantiene la password precedentemente salvata nel Vault.
    pub fn upsert_account(
        &self,
        store: &MemoriaStore,
        input: OpenAccountInput,
    ) -> AtlasResult<Vec<OpenAccountConfig>> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AtlasError::Messaggio(
                "Specifica un nome identificativo per la sorgente.".into(),
            ));
        }
        let kind = normalize_kind(&input.kind);
        let endpoint = input
            .endpoint
            .trim()
            .replace("webcal://", "https://")
            .replace("webcals://", "https://");
        if endpoint.is_empty() {
            return Err(AtlasError::Messaggio(
                "Specifica l'URL o l'host della sorgente.".into(),
            ));
        }

        let mut list = self.list_accounts(store);
        let id = input
            .id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("open-{}", &uuid::Uuid::new_v4().to_string()[..8]));

        if let Some(pwd) = input.password.as_deref() {
            let clean = pwd.trim();
            if clean.is_empty() {
                let _ = store.delete_secret(&secret_key_for_account(&id));
            } else {
                store.save_secret(&secret_key_for_account(&id), clean)?;
            }
        }
        let has_password = store.get_secret(&secret_key_for_account(&id)).is_some();

        if let Some(existing) = list.iter_mut().find(|a| a.id == id) {
            existing.name = name;
            existing.kind = kind;
            existing.endpoint = endpoint;
            existing.smtp_endpoint = input.smtp_endpoint.trim().to_string();
            existing.username = input.username.trim().to_string();
            existing.enabled = input.enabled;
            existing.has_password = has_password;
        } else {
            list.push(OpenAccountConfig {
                id,
                name,
                kind,
                endpoint,
                smtp_endpoint: input.smtp_endpoint.trim().to_string(),
                username: input.username.trim().to_string(),
                enabled: input.enabled,
                has_password,
                last_sync: None,
                last_error: None,
            });
        }

        self.save_accounts(store, &list)?;
        Ok(self.list_accounts(store))
    }

    /// Elimina un account standard aperto da SQLite e cancella la relativa password dal Vault.
    pub fn delete_account(
        &self,
        store: &MemoriaStore,
        id: &str,
    ) -> AtlasResult<Vec<OpenAccountConfig>> {
        let mut list = self.list_accounts(store);
        let target = id.trim();
        list.retain(|a| a.id != target);
        let _ = store.delete_secret(&secret_key_for_account(target));
        self.save_accounts(store, &list)?;
        Ok(self.list_accounts(store))
    }

    /// Sincronizza in sequenza tutte le sorgenti aperte abilitate (`CalDAV/.ics`, `CardDAV`, `RSS/Atom`, `IMAP`).
    ///
    /// Aggiorna `last_sync` e `last_error` per ciascun account senza interrompere la sync
    /// globale in caso di errore su una singola sorgente. Per `imap_smtp` esegue il client TCP
    /// in un thread separato tramite `tokio::task::spawn_blocking`.
    pub async fn sync_overview(&self, store: &MemoriaStore) -> OpenStandardsOverview {
        let mut accounts = self.list_accounts(store);
        let mut events = Vec::new();
        let mut contacts = Vec::new();
        let mut feed_items = Vec::new();
        let mut emails = Vec::new();
        let mut errors = 0usize;

        for acc in accounts.iter_mut().filter(|a| a.enabled) {
            let pwd = store.get_secret(&secret_key_for_account(&acc.id));
            let res: AtlasResult<()> = match acc.kind.as_str() {
                "caldav_ics" => {
                    match self
                        .fetch_http_text(&acc.endpoint, &acc.username, pwd.as_deref(), false)
                        .await
                    {
                        Ok(txt) => {
                            let parsed = parse_ical_events(&txt, &acc.name);
                            events.extend(parsed);
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                }
                "carddav" => {
                    match self
                        .fetch_http_text(&acc.endpoint, &acc.username, pwd.as_deref(), true)
                        .await
                    {
                        Ok(txt) => {
                            let parsed = parse_vcard_contacts(&txt, &acc.name);
                            contacts.extend(parsed);
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                }
                "rss_atom" => {
                    match self
                        .fetch_http_text(&acc.endpoint, &acc.username, pwd.as_deref(), false)
                        .await
                    {
                        Ok(txt) => {
                            let parsed = parse_rss_atom_items(&txt, &acc.name);
                            feed_items.extend(parsed);
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                }
                "imap_smtp" => {
                    let host = acc.endpoint.clone();
                    let user = acc.username.clone();
                    let pass = pwd.unwrap_or_default();
                    let name = acc.name.clone();
                    match tokio::task::spawn_blocking(move || {
                        imap_fetch_recent_headers(&host, &user, &pass, &name)
                    })
                    .await
                    {
                        Ok(Ok(list)) => {
                            emails.extend(list);
                            Ok(())
                        }
                        Ok(Err(e)) => Err(e),
                        Err(e) => Err(AtlasError::Messaggio(format!("Task IMAP: {e}"))),
                    }
                }
                _ => Ok(()),
            };

            match res {
                Ok(()) => {
                    acc.last_sync = Some(Utc::now().to_rfc3339());
                    acc.last_error = None;
                }
                Err(e) => {
                    errors += 1;
                    acc.last_error = Some(e.to_string());
                }
            }
        }

        let _ = self.save_accounts(store, &accounts);
        let msg = if accounts.is_empty() {
            "Nessuna sorgente aperta configurata.".to_string()
        } else if errors > 0 {
            format!("Sync completata con {errors} errori su alcune sorgenti.")
        } else {
            format!(
                "Sincronizzati {} eventi, {} contatti, {} notizie feed e {} email.",
                events.len(),
                contacts.len(),
                feed_items.len(),
                emails.len()
            )
        };

        OpenStandardsOverview {
            accounts,
            events,
            contacts,
            feed_items,
            emails,
            status_message: msg,
        }
    }

    /// Invia una email via SMTP aperto (Proton Bridge / server locale) solo previa conferma esplicita.
    ///
    /// Se `confirmed == false`, non apre alcuna connessione di rete e restituisce
    /// `requires_confirmation = true` per permettere alla UI di mostrare il riepilogo di conferma.
    pub async fn send_smtp_email(
        &self,
        store: &MemoriaStore,
        account_id: &str,
        to: &str,
        subject: &str,
        body: &str,
        confirmed: bool,
    ) -> OpenSmtpSendResult {
        if to.trim().is_empty() || !to.contains('@') || subject.trim().is_empty() {
            return OpenSmtpSendResult {
                ok: false,
                requires_confirmation: false,
                message: "Specifica destinatario email valido e oggetto.".into(),
            };
        }

        let accounts = self.list_accounts(store);
        let Some(acc) = accounts.into_iter().find(|a| a.id == account_id.trim()) else {
            return OpenSmtpSendResult {
                ok: false,
                requires_confirmation: false,
                message: "Account IMAP/SMTP non trovato.".into(),
            };
        };

        if acc.smtp_endpoint.trim().is_empty() {
            return OpenSmtpSendResult {
                ok: false,
                requires_confirmation: false,
                message: "Endpoint SMTP non configurato per questo account.".into(),
            };
        }

        if !confirmed {
            return OpenSmtpSendResult {
                ok: false,
                requires_confirmation: true,
                message: format!(
                    "Confermi invio email via SMTP ({}) a {}?",
                    acc.smtp_endpoint,
                    to.trim()
                ),
            };
        }

        let host = acc.smtp_endpoint;
        let user = acc.username;
        let pwd = store.get_secret(&secret_key_for_account(&acc.id)).unwrap_or_default();
        let to_s = to.to_string();
        let subj_s = subject.to_string();
        let body_s = body.to_string();

        match tokio::task::spawn_blocking(move || {
            smtp_send_plain(&host, &user, &pwd, &to_s, &subj_s, &body_s)
        })
        .await
        {
            Ok(Ok(msg)) => OpenSmtpSendResult {
                ok: true,
                requires_confirmation: false,
                message: msg,
            },
            Ok(Err(e)) => OpenSmtpSendResult {
                ok: false,
                requires_confirmation: false,
                message: e.to_string(),
            },
            Err(e) => OpenSmtpSendResult {
                ok: false,
                requires_confirmation: false,
                message: format!("Errore task SMTP: {e}"),
            },
        }
    }

    /// Scarica il testo HTTP/HTTPS di una sorgente CalDAV/iCal, CardDAV o RSS/Atom.
    ///
    /// Imposta header `Accept` appropriati in base a `carddav_report`, applica timeout di 12s
    /// e aggiunge autenticazione HTTP Basic quando `username` è valorizzato.
    async fn fetch_http_text(
        &self,
        url: &str,
        username: &str,
        password: Option<&str>,
        carddav_report: bool,
    ) -> AtlasResult<String> {
        let mut req = if carddav_report {
            self.client
                .get(url)
                .header("Accept", "text/vcard, text/plain, application/xml, */*")
        } else {
            self.client
                .get(url)
                .header("Accept", "text/calendar, application/rss+xml, application/atom+xml, application/xml, text/xml, */*")
        }
        .timeout(Duration::from_secs(12));

        if !username.trim().is_empty() {
            req = req.basic_auth(username.trim(), password);
        }

        let resp = req.send().await?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(AtlasError::Messaggio(format!(
                "Risposta HTTP {} da {}",
                status.as_u16(),
                url
            )));
        }
        Ok(body)
    }
}

// ============================================================================
// 5. Unit Test Parser & Guardrail Standard Aperti
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Crea uno `MemoriaStore` isolato in una directory temporanea univoca per i unit test.
    fn test_store() -> MemoriaStore {
        let dir = std::env::temp_dir().join(format!("atlas_openstd_{}", uuid::Uuid::new_v4()));
        MemoriaStore::new(&dir)
    }

    /// Verifica i parser puri `.ics` (incluso line folding), `.vcf` e `RSS 2.0` con `CDATA`.
    #[test]
    fn test_parse_ical_vcard_e_rss_atom() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:ev-1\r\nSUMMARY:Riunione Sprint\r\nDTSTART:20261217T093000Z\r\nDTEND:20261217T103000Z\r\nLOCATION:Sala \r\n A\r\nEND:VEVENT\r\nEND:VCALENDAR";
        let events = parse_ical_events(ics, "Nextcloud");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].summary, "Riunione Sprint");
        assert_eq!(events[0].location, "Sala A");

        let vcf = "BEGIN:VCARD\nFN:Elena Verdi\nEMAIL;TYPE=WORK:elena@example.org\nTEL:+39333112233\nORG:Studio;Design\nEND:VCARD";
        let contacts = parse_vcard_contacts(vcf, "CardDAV");
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].full_name, "Elena Verdi");
        assert_eq!(contacts[0].email, "elena@example.org");

        let rss = "<rss><channel><item><title><![CDATA[Release ATLAS]]></title><link>https://example.org/r</link><pubDate>Mon, 16 Dec 2026</pubDate><description>Nuove API aperte</description></item></channel></rss>";
        let feeds = parse_rss_atom_items(rss, "Blog");
        assert_eq!(feeds.len(), 1);
        assert_eq!(feeds[0].title, "Release ATLAS");
        assert_eq!(feeds[0].link, "https://example.org/r");
    }

    /// Verifica CRUD account con password nel Vault, guardrail di conferma SMTP ed eliminazione.
    #[tokio::test]
    async fn test_open_accounts_crud_e_smtp_guardrail() {
        let store = test_store();
        let svc = OpenStandardsService::new(Client::new());
        let list = svc
            .upsert_account(
                &store,
                OpenAccountInput {
                    id: Some("proton-local".into()),
                    name: "Proton Bridge".into(),
                    kind: "imap_smtp".into(),
                    endpoint: "127.0.0.1:1143".into(),
                    smtp_endpoint: "127.0.0.1:1025".into(),
                    username: "user@proton.me".into(),
                    password: Some("bridge-pwd".into()),
                    enabled: true,
                },
            )
            .expect("upsert");
        assert_eq!(list.len(), 1);
        assert!(list[0].has_password);

        let guard = svc
            .send_smtp_email(&store, "proton-local", "dest@example.com", "Test", "Corpo", false)
            .await;
        assert!(!guard.ok);
        assert!(guard.requires_confirmation);

        let deleted = svc.delete_account(&store, "proton-local").expect("del");
        assert!(deleted.is_empty());
    }
}
