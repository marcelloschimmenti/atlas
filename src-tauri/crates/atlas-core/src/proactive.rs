//! ATLAS Core - Motore Proattivo, Consapevolezza Abitudini & Briefing Mattutino
//!
//! # Ruolo del modulo
//! Implementa l'intelligenza proattiva locale di ATLAS: apprende le abitudini
//! d'uso dell'utente in modo completamente on-device, valuta periodicamente un
//! insieme di regole contestuali deterministiche (Briefing Mattutino, incrocio
//! meteo × agenda, appuntamenti imminenti, attività in scadenza, batteria bassa
//! ed email urgenti) e genera avvisi deduplicati pronti per la UI e per il
//! System Prompt del modello AI.
//!
//! # Dati persistiti in SQLite (`kv_meta`)
//! - `proactive_prefs_json`: preferenze utente normalizzate (`ProactivePreferences`).
//! - `proactive_habits_json`: istogramma orario (24 slot), contatori per macro-tema
//!   e località meteo frequenti (`StoredHabits`).
//! - `proactive_alerts_json`: cronologia recente degli alert (max `MAX_STORED_ALERTS`)
//!   inclusi quelli chiusi (`dismissed = true`) per preservare la deduplicazione giornaliera.
//! - `proactive_briefing_json`: ultimo snapshot `MorningBriefingSnapshot` generato.
//! - `proactive_last_eval_at`: timestamp UTC RFC3339 dell'ultima valutazione eseguita.
//!
//! # Flussi operativi
//! 1. **Apprendimento abitudini locale**: `record_interaction` e `record_city`
//!    aggiornano contatori aggregati senza inviare mai testi o profili a server esterni.
//! 2. **Valutazione asincrona (`evaluate`)**: rispetta le ore silenziose, riusa il
//!    meteo passato dalla UI o dalla cache SQLite (< 20 min), interroga Workspace
//!    solo se Google o Microsoft risultano collegati, raccoglie telemetria locale
//!    (`SistemaService`) e delega il calcolo delle regole alla funzione pura `evaluate_rules_pure`.
//! 3. **Briefing 2.0**: combina meteo, impegni odierni, consigli meteo × agenda,
//!    email urgenti classificate localmente, task aperti e testo `spoken_script` per TTS.
//! 4. **Refresh periodico silenzioso**: aggiorna lo snapshot del briefing (incluso il
//!    cambio fascia saluto Buongiorno/Buon pomeriggio/Buonasera) senza generare popup rumorosi.
//!
//! # Guardrail di privacy e sicurezza
//! - Nessun testo grezzo dell'utente viene memorizzato nei contatori abitudini:
//!   solo etichette tematiche aggregate e frequenze numeriche.
//! - Nessuna chiamata di rete viene eseguita quando il modulo è disattivato o in
//!   fascia silenziosa (salvo richiesta esplicita `force_briefing = true`).
//! - Tutte le preferenze numeriche vengono normalizzate (`sanitize_prefs`) entro
//!   intervalli sicuri prima della persistenza e della valutazione.

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

use crate::cloud_sync::CloudSyncService;
use crate::notifications::RegistroNotifiche;
use crate::storage::{format_utc_rfc3339_now, MemoriaStore};
use crate::system::SistemaService;
use crate::types::{
    CalendarEvent, GmailSummary, GoogleTaskItem, MorningBriefingSnapshot, ProactiveAlert,
    ProactiveEvaluateResponse, ProactivePreferences, ProactiveState, SystemStats,
    UrgentEmailItem, UserHabitsSummary, ValoreMetrico, WeatherData,
};
use crate::weather::MeteoService;
use crate::workspace::WorkspaceService;

// ============================================================================
// 1. Costanti & Tipi Interni Persistiti in SQLite (`kv_meta`)
// ============================================================================

/// Chiave `kv_meta` per le preferenze del motore proattivo.
const META_PROACTIVE_PREFS: &str = "proactive_prefs_json";
/// Chiave `kv_meta` per i contatori aggregati delle abitudini locali.
const META_PROACTIVE_HABITS: &str = "proactive_habits_json";
/// Chiave `kv_meta` per lo storico degli alert proattivi (inclusi quelli chiusi).
const META_PROACTIVE_ALERTS: &str = "proactive_alerts_json";
/// Chiave `kv_meta` per l'ultimo snapshot del briefing del giorno.
const META_PROACTIVE_BRIEFING: &str = "proactive_briefing_json";
/// Chiave `kv_meta` per il timestamp UTC dell'ultima valutazione completata.
const META_PROACTIVE_LAST_EVAL: &str = "proactive_last_eval_at";

/// Numero massimo di alert mantenuti in SQLite per contenere dimensione e costo di lettura.
const MAX_STORED_ALERTS: usize = 40;

/// Contenitore interno serializzato in SQLite per le abitudini d'uso aggregate.
///
/// L'attributo `#[serde(default)]` garantisce retrocompatibilità se vengono
/// introdotti nuovi campi in versioni future di ATLAS.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct StoredHabits {
    /// Numero complessivo di messaggi utente registrati localmente.
    total_interactions: u64,
    /// Vettore di 24 contatori indicizzati per ora locale (`0..=23`).
    hour_counts: Vec<u32>,
    /// Frequenza dei macro-temi individuati localmente (`etichetta -> conteggio`).
    topic_counts: HashMap<String, u32>,
    /// Frequenza delle località meteo consultate (`nome città -> conteggio`).
    city_counts: HashMap<String, u32>,
    /// Timestamp UTC RFC3339 dell'ultima interazione registrata.
    last_interaction_at: String,
}

impl Default for StoredHabits {
    fn default() -> Self {
        Self {
            total_interactions: 0,
            hour_counts: vec![0; 24],
            topic_counts: HashMap::new(),
            city_counts: HashMap::new(),
            last_interaction_at: String::new(),
        }
    }
}

// ============================================================================
// 2. Helper Puri di Validazione, Abitudini, Parsing Date & Regole
// ============================================================================

/// Normalizza le preferenze proattive entro intervalli sicuri e coerenti.
///
/// # Parametri
/// - `prefs`: configurazione grezza letta da SQLite o arrivata dal frontend.
///
/// # Valore restituito
/// Una copia validata con:
/// - `morning_briefing_hour` limitata alla finestra mattutina `5..=12`;
/// - `calendar_lead_minutes` limitata a `10..=240` minuti di preavviso;
/// - `quiet_hours_start` e `quiet_hours_end` riportati nel modulo `0..=23`;
/// - `briefing_refresh_minutes` lasciato a `0` (disabilitato) oppure compreso in `5..=720` min.
pub fn sanitize_prefs(mut prefs: ProactivePreferences) -> ProactivePreferences {
    prefs.morning_briefing_hour = prefs.morning_briefing_hour.clamp(5, 12);
    prefs.calendar_lead_minutes = prefs.calendar_lead_minutes.clamp(10, 240);
    prefs.quiet_hours_start %= 24;
    prefs.quiet_hours_end %= 24;
    // Il valore 0 disabilita il refresh periodico; ogni valore positivo viene
    // vincolato tra 5 minuti (anti-polling aggressivo) e 12 ore.
    if prefs.briefing_refresh_minutes != 0 {
        prefs.briefing_refresh_minutes = prefs.briefing_refresh_minutes.clamp(5, 720);
    }
    prefs
}

/// Restituisce l'indice di fascia oraria del saluto (`0` = mattina, `1` = pomeriggio, `2` = sera).
///
/// Usato per forzare l'aggiornamento del briefing quando si cambia fascia del giorno
/// anche se non è ancora trascorso l'intero intervallo `briefing_refresh_minutes`.
fn greeting_bucket(hour: u32) -> u8 {
    if hour < 13 {
        0
    } else if hour < 18 {
        1
    } else {
        2
    }
}

/// Determina se lo snapshot del briefing esistente richiede un aggiornamento periodico silenzioso.
///
/// # Parametri
/// - `now`: data/ora locale corrente.
/// - `existing`: eventuale snapshot precedente salvato in SQLite.
/// - `refresh_minutes`: intervallo configurato in minuti (`0` = refresh disabilitato).
///
/// # Valore restituito
/// `true` se non esiste snapshot, se appartiene a un giorno diverso, se il timestamp
/// non è parsabile, se è cambiata la fascia del saluto oppure se sono trascorsi almeno
/// `refresh_minutes` minuti dall'ultima generazione.
fn briefing_needs_periodic_refresh(
    now: DateTime<Local>,
    existing: Option<&MorningBriefingSnapshot>,
    refresh_minutes: u32,
) -> bool {
    if refresh_minutes == 0 {
        return false;
    }
    let Some(prev) = existing else {
        return true;
    };
    let today_iso = now.format("%Y-%m-%d").to_string();
    // Cambio mezzanotte: il riepilogo del giorno precedente va rigenerato subito.
    if prev.date != today_iso {
        return true;
    }
    let Ok(dt) = DateTime::parse_from_rfc3339(prev.generated_at.trim()) else {
        return true;
    };
    let gen_local = dt.with_timezone(&Local);
    // Cambio saluto (es. da "Buongiorno" a "Buon pomeriggio" o "Buonasera"):
    // evita testi incoerenti con l'ora attuale.
    if greeting_bucket(gen_local.hour()) != greeting_bucket(now.hour()) {
        return true;
    }
    now.signed_duration_since(gen_local).num_minutes() >= refresh_minutes as i64
}

/// Verifica se l'ora locale corrente rientra nella fascia silenziosa configurata.
///
/// Gestisce correttamente sia intervalli diurni (es. `13..15`) sia intervalli
/// che attraversano la mezzanotte (es. `22..7`). Se `start == end` (modulo 24)
/// le ore silenziose sono considerate disattivate (`false`).
pub fn is_quiet_hours(hour: u8, start: u8, end: u8) -> bool {
    let h = hour % 24;
    let s = start % 24;
    let e = end % 24;
    if s == e {
        return false;
    }
    if s < e {
        // Intervallo normale contenuto nella stessa giornata.
        h >= s && h < e
    } else {
        // Intervallo "a cavallo" della mezzanotte (es. dalle 22:00 alle 07:00).
        h >= s || h < e
    }
}

/// Formatta un `ValoreMetrico` in testo compatto (1 cifra decimale per i float).
fn format_metrico(v: &ValoreMetrico) -> String {
    match v {
        ValoreMetrico::Intero(n) => n.to_string(),
        ValoreMetrico::Decimale(f) => format!("{f:.1}"),
        ValoreMetrico::Testo(s) => s.clone(),
    }
}

/// Traduce un'ora di picco (`0..=23`) in un'etichetta leggibile di fascia d'uso.
fn format_active_window(hour: u8) -> String {
    match hour {
        5..=8 => "Mattina presto (05:00-09:00)".to_string(),
        9..=12 => "Mattina (09:00-13:00)".to_string(),
        13..=17 => "Pomeriggio (13:00-18:00)".to_string(),
        18..=21 => "Sera (18:00-22:00)".to_string(),
        _ => "Notte (22:00-05:00)".to_string(),
    }
}

/// Classifica localmente un messaggio utente in macro-temi per apprendere le abitudini.
///
/// Utilizza un dizionario deterministico di parole chiave (zero chiamate AI o rete).
/// Restituisce al massimo 3 etichette distinte per evitare che un singolo messaggio
/// lungo distorca eccessivamente i contatori globali.
pub fn detect_topics_from_text(text: &str) -> Vec<&'static str> {
    let lower = text.to_lowercase();
    // Ignora saluti o input minimi troppo corti per contenere un argomento significativo.
    if lower.trim().chars().count() < 3 {
        return Vec::new();
    }

    const TOPIC_RULES: &[(&str, &[&str])] = &[
        (
            "Programmazione & Tech",
            &[
                "codice", "rust", "typescript", "javascript", "python", "git", "bug", "errore",
                "compila", "server", "api", "database", "sql", "android", "tauri", "app", "pc",
            ],
        ),
        (
            "Calendario & Impegni",
            &[
                "calendario", "appuntamento", "riunione", "meeting", "evento", "domani", "oggi",
                "agenda", "scadenza", "ricorda", "promemoria",
            ],
        ),
        (
            "Email & Comunicazioni",
            &[
                "email", "mail", "gmail", "outlook", "posta", "messaggio", "bozza", "rispondi",
                "mittente",
            ],
        ),
        (
            "Meteo & Spostamenti",
            &[
                "meteo", "tempo", "pioggia", "sole", "ombrello", "temperatura", "traffico",
                "strada", "percorso", "viaggio", "treno", "volo",
            ],
        ),
        (
            "Lavoro & Produttività",
            &[
                "lavoro", "progetto", "cliente", "task", "attività", "presentazione", "report",
                "ufficio", "fattura",
            ],
        ),
        (
            "Finanza & Spese",
            &[
                "euro", "banca", "spesa", "budget", "stipendio", "invest", "azioni", "crypto",
                "prezzo",
            ],
        ),
        (
            "Salute & Sport",
            &[
                "palestra", "corsa", "allenamento", "medico", "salute", "sonno", "dieta", "cibo",
                "ricetta",
            ],
        ),
        (
            "Studio & Ricerca",
            &[
                "spiega", "studia", "università", "esame", "libro", "articolo", "storia",
                "scienza", "traduci",
            ],
        ),
    ];

    let mut matched = Vec::new();
    for (label, keywords) in TOPIC_RULES {
        if keywords.iter().any(|kw| lower.contains(kw)) {
            matched.push(*label);
        }
        if matched.len() >= 3 {
            break;
        }
    }
    matched
}

/// Aggrega i contatori grezzi `StoredHabits` in un riepilogo leggibile per UI e prompt AI.
///
/// Estrae:
/// - ora di picco (a parità di conteggio privilegia l'ora più bassa tramite `24 - *hr`);
/// - i primi 4 macro-temi più frequenti (ordine decrescente, poi alfabetico);
/// - le prime 3 città più consultate (ordine decrescente, poi alfabetico).
fn summarize_habits(raw: &StoredHabits) -> UserHabitsSummary {
    let mut hours = raw.hour_counts.clone();
    // Difesa contro JSON corrotti o incompleti con meno di 24 bucket orari.
    if hours.len() < 24 {
        hours.resize(24, 0);
    }

    // Filtra solo le ore con almeno una interazione; a parità sceglie la più mattutina.
    let peak_hour = hours
        .iter()
        .enumerate()
        .filter(|(_, count)| **count > 0)
        .max_by_key(|(hr, count)| (**count, 24 - *hr))
        .map(|(hr, _)| hr as u8);

    let typical_active_window = peak_hour
        .map(format_active_window)
        .unwrap_or_else(|| "In fase di apprendimento".to_string());

    let mut topics: Vec<(&String, &u32)> = raw.topic_counts.iter().collect();
    topics.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let top_topics = topics.into_iter().take(4).map(|(k, _)| k.clone()).collect();

    let mut cities: Vec<(&String, &u32)> = raw.city_counts.iter().collect();
    cities.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let favorite_cities = cities.into_iter().take(3).map(|(k, _)| k.clone()).collect();

    UserHabitsSummary {
        total_interactions: raw.total_interactions,
        peak_hour,
        typical_active_window,
        top_topics,
        favorite_cities,
        last_interaction_at: raw.last_interaction_at.clone(),
    }
}

/// Converte una stringa data/ora di un evento calendario (Google o Microsoft) in `DateTime<Local>`.
///
/// Supporta tre formati in ordine di precisione decrescente:
/// 1. RFC3339 completo con offset/timezone (es. `2026-12-08T10:30:00+01:00`);
/// 2. ISO locale senza timezone (`YYYY-MM-DDTHH:MM`) per eventi con orario;
/// 3. Solo data (`YYYY-MM-DD`) per eventi giornalieri, fissata convenzionalmente alle `09:00`.
fn parse_event_local_start(raw: &str, all_day: bool) -> Option<DateTime<Local>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Local));
    }
    if !all_day && trimmed.len() >= 16 {
        let prefix = &trimmed[..16];
        if let Ok(naive) = NaiveDateTime::parse_from_str(prefix, "%Y-%m-%dT%H:%M") {
            return Local.from_local_datetime(&naive).single();
        }
    }
    if all_day && trimmed.len() >= 10 {
        if let Ok(d) = NaiveDate::parse_from_str(&trimmed[..10], "%Y-%m-%d") {
            // Gli eventi "tutto il giorno" non hanno ora: 09:00 evita slittamenti al giorno precedente.
            if let Some(naive) = d.and_hms_opt(9, 0, 0) {
                return Local.from_local_datetime(&naive).single();
            }
        }
    }
    None
}

/// Verifica se il meteo segnala precipitazioni o condizioni avverse rilevanti per gli spostamenti.
///
/// # Valore restituito
/// Tupla `(alert_attivo, probabilita_pioggia_odierna, dettaglio_testuale)`.
/// Considera critiche le parole chiave meteo avverse nella condizione attuale oppure
/// una probabilità di precipitazioni `>= 50%` nella previsione odierna.
pub fn extract_rain_signal(weather: &WeatherData) -> (bool, Option<i64>, String) {
    if !weather.ok {
        return (false, None, String::new());
    }
    let desc_lower = weather.desc.to_lowercase();
    let forecast_today = weather.forecast.first();
    let rain_chance = forecast_today.map(|f| f.rain_chance);
    let forecast_desc = forecast_today
        .map(|f| f.desc.to_lowercase())
        .unwrap_or_default();

    // Radici lessicali italiane per catturare flessioni (es. pioggia/piovoso, temporale/temporali).
    let adverse_words = [
        "piogg", "temporal", "rovesc", "pioviggin", "neve", "grandin", "burrasc",
    ];
    let adverse_now = adverse_words.iter().any(|w| desc_lower.contains(w));
    let adverse_today = adverse_words.iter().any(|w| forecast_desc.contains(w));
    let high_prob = rain_chance.map(|p| p >= 50).unwrap_or(false);

    // Trigger attivo se sta già piovendo/nevicando oppure se la probabilità odierna è elevata.
    let trigger = adverse_now || (high_prob && (adverse_today || rain_chance.unwrap_or(0) >= 60)) || high_prob;
    if !trigger {
        return (false, rain_chance, String::new());
    }

    let detail = if !weather.desc.trim().is_empty() && weather.desc.trim() != "--" {
        if let Some(p) = rain_chance.filter(|&v| v > 0) {
            format!("{} (probabilità {}%)", weather.desc.trim(), p)
        } else {
            weather.desc.trim().to_string()
        }
    } else if let Some(p) = rain_chance {
        format!("precipitazioni previste ({p}%)")
    } else {
        "maltempo previsto".to_string()
    };

    (true, rain_chance, detail)
}

/// Inserisce un alert candidato in testa alla lista storica solo se il suo `id` non esiste già.
///
/// La deduplicazione controlla l'intera lista persistita (compresi gli alert con `dismissed = true`),
/// impedendo che un avviso già chiuso dall'utente ricompaia durante la stessa giornata.
fn append_alert_if_missing(
    alerts: &mut Vec<ProactiveAlert>,
    new_alerts: &mut Vec<ProactiveAlert>,
    candidate: ProactiveAlert,
) {
    if alerts.iter().any(|a| a.id == candidate.id) {
        return;
    }
    new_alerts.push(candidate.clone());
    alerts.insert(0, candidate);
}

/// Classifica localmente le email non lette individuando mittenti prioritari e urgenze.
///
/// Applica tre livelli di priorità crescenti (numero più basso = più urgente):
/// - `0`: **Mittente prioritario** (corrispondenza con token in `priority_senders`, separati da `,` o `;`);
/// - `1`: **Urgente / Scadenza** (parole chiave in oggetto o snippet);
/// - `2`: **Richiede risposta** (punto interrogativo nell'oggetto o frasi d'attesa).
///
/// Restituisce al massimo 4 email ordinate per priorità senza effettuare chiamate di rete.
pub fn classify_urgent_emails(emails: &[GmailSummary], priority_senders: &str) -> Vec<UrgentEmailItem> {
    // Scarta token troppo corti (< 2 caratteri) per evitare falsi positivi su sottostringhe banali.
    let vip_tokens: Vec<String> = priority_senders
        .split([',', ';'])
        .map(|s| s.trim().to_lowercase())
        .filter(|s| s.chars().count() >= 2)
        .collect();

    const URGENT_KEYWORDS: &[&str] = &[
        "urgente",
        "urgent",
        "asap",
        "scadenza",
        "deadline",
        "entro oggi",
        "importante",
        "important",
        "azione richiesta",
        "action required",
        "fattura",
        "pagamento",
        "bonifico",
        "volo",
        "treno",
        "sicurezza",
        "allerta",
    ];
    const REPLY_HINTS: &[&str] = &["conferma", "rispond", "in attesa", "fammi sapere"];

    let mut ranked: Vec<(u8, UrgentEmailItem)> = Vec::new();
    for m in emails {
        if !m.unread {
            continue;
        }
        let from_low = m.from.to_lowercase();
        let subj_low = m.subject.to_lowercase();
        let snip_low = m.snippet.to_lowercase();

        let is_vip = !vip_tokens.is_empty()
            && vip_tokens
                .iter()
                .any(|tok| from_low.contains(tok) || subj_low.contains(tok));
        let is_kw = URGENT_KEYWORDS
            .iter()
            .any(|kw| subj_low.contains(kw) || snip_low.contains(kw));
        let needs_reply = subj_low.contains('?')
            || REPLY_HINTS.iter().any(|h| snip_low.contains(h));

        if !is_vip && !is_kw && !needs_reply {
            continue;
        }

        let (priority, reason) = if is_vip {
            (0u8, "Mittente prioritario".to_string())
        } else if is_kw {
            (1u8, "Urgente / Scadenza".to_string())
        } else {
            (2u8, "Richiede risposta".to_string())
        };

        ranked.push((
            priority,
            UrgentEmailItem {
                id: m.id.clone(),
                provider: m.provider.clone(),
                from: m.from.trim().to_string(),
                subject: if m.subject.trim().is_empty() {
                    "(Senza oggetto)".to_string()
                } else {
                    m.subject.trim().to_string()
                },
                reason,
            },
        ));
    }

    // Ordina per priorità crescente (0 VIP -> 1 parola chiave -> 2 richiesta risposta) e limita a 4.
    ranked.sort_by_key(|(prio, _)| *prio);
    ranked.into_iter().take(4).map(|(_, item)| item).collect()
}

/// Incrocia le condizioni meteo critiche con gli appuntamenti odierni a orario fisso.
///
/// Genera fino a 3 consigli pratici quando rileva almeno una tra:
/// - precipitazioni o maltempo (`extract_rain_signal`);
/// - vento forte (`>= 35 km/h`);
/// - freddo intenso (`<= 6°C`);
/// - caldo intenso (`>= 33°C`).
fn build_weather_agenda_advice(
    now: DateTime<Local>,
    weather_opt: Option<&WeatherData>,
    events: &[CalendarEvent],
) -> Vec<String> {
    let Some(w) = weather_opt else {
        return Vec::new();
    };
    if !w.ok {
        return Vec::new();
    }

    let (has_rain, _, rain_detail) = extract_rain_signal(w);
    let wind_val = match &w.wind_kmph {
        ValoreMetrico::Intero(n) => Some(*n as f64),
        ValoreMetrico::Decimale(f) => Some(*f),
        ValoreMetrico::Testo(_) => None,
    };
    let temp_val = match &w.temp_c {
        ValoreMetrico::Intero(n) => Some(*n as f64),
        ValoreMetrico::Decimale(f) => Some(*f),
        ValoreMetrico::Testo(_) => None,
    };

    let mut condition_note = String::new();
    if has_rain {
        condition_note = format!("{rain_detail}: porta ombrello o prevedi margine sugli spostamenti");
    } else if wind_val.map(|v| v >= 35.0).unwrap_or(false) {
        condition_note = format!("vento forte ({:.0} km/h): attenzione negli spostamenti", wind_val.unwrap_or(0.0));
    } else if temp_val.map(|t| t <= 6.0).unwrap_or(false) {
        condition_note = format!("temperatura rigida ({:.0}°C): vestiti pesante", temp_val.unwrap_or(0.0));
    } else if temp_val.map(|t| t >= 33.0).unwrap_or(false) {
        condition_note = format!("caldo intenso ({:.0}°C): evita ore centrali esposte", temp_val.unwrap_or(0.0));
    }
    if condition_note.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for ev in events {
        if ev.all_day {
            continue;
        }
        let Some(ev_dt) = parse_event_local_start(&ev.start, false) else {
            continue;
        };
        if ev_dt.date_naive() != now.date_naive() {
            continue;
        }
        let hhmm = ev_dt.format("%H:%M").to_string();
        let place = if ev.location.trim().is_empty() {
            String::new()
        } else {
            format!(" ({})", ev.location.trim())
        };
        out.push(format!(
            "{hhmm} {}{place} — {condition_note}",
            ev.summary.trim()
        ));
        if out.len() >= 3 {
            break;
        }
    }
    out
}

/// Costruisce lo snapshot completo del Briefing 2.0 (card UI + testo vocale TTS).
///
/// Combina saluto contestuale (mattina/pomeriggio/sera), sintesi meteo con estremi
/// giornalieri, agenda di oggi, attività aperte, email urgenti classificate localmente,
/// consigli meteo × agenda e conteggio degli appunti salvati nella chat attiva.
#[allow(clippy::too_many_arguments)]
fn build_morning_briefing_snapshot(
    now: DateTime<Local>,
    nome_utente: &str,
    weather_opt: Option<&WeatherData>,
    events: &[CalendarEvent],
    tasks: &[GoogleTaskItem],
    emails: &[GmailSummary],
    priority_senders: &str,
    notes_count: usize,
) -> MorningBriefingSnapshot {
    let today_iso = now.format("%Y-%m-%d").to_string();
    let hour = now.hour();
    let base_saluto = if hour < 13 {
        "Buongiorno"
    } else if hour < 18 {
        "Buon pomeriggio"
    } else {
        "Buonasera"
    };
    let greeting = if nome_utente.trim().is_empty() {
        format!("{base_saluto}! Ecco il tuo riepilogo di oggi.")
    } else {
        format!("{base_saluto} {}, ecco il tuo briefing di oggi.", nome_utente.trim())
    };

    let weather_summary = match weather_opt {
        Some(w) if w.ok => {
            let today_extra = w
                .forecast
                .first()
                .map(|f| {
                    format!(
                        " · min {}°/max {}°C · pioggia {}%",
                        format_metrico(&f.min_c),
                        format_metrico(&f.max_c),
                        f.rain_chance
                    )
                })
                .unwrap_or_default();
            format!(
                "{}: {}°C, {}{}",
                w.citta,
                format_metrico(&w.temp_c),
                w.desc,
                today_extra
            )
        }
        _ => "Meteo locale non disponibile al momento.".to_string(),
    };

    let mut events_summary: Vec<String> = Vec::new();
    for ev in events {
        if let Some(ev_dt) = parse_event_local_start(&ev.start, ev.all_day) {
            if ev_dt.date_naive() == now.date_naive() {
                let when = if ev.all_day {
                    "Tutto il giorno".to_string()
                } else {
                    ev_dt.format("%H:%M").to_string()
                };
                let place = if ev.location.trim().is_empty() {
                    String::new()
                } else {
                    format!(" ({})", ev.location.trim())
                };
                events_summary.push(format!("{when} — {}{place}", ev.summary.trim()));
            }
        }
    }

    let open_tasks: Vec<&GoogleTaskItem> = tasks.iter().filter(|t| !t.completed).collect();
    let tasks_summary: Vec<String> = open_tasks
        .iter()
        .take(5)
        .map(|t| {
            if t.due.trim().is_empty() {
                t.title.trim().to_string()
            } else {
                let d_short: String = t.due.trim().chars().take(10).collect();
                format!("{} (scad. {d_short})", t.title.trim())
            }
        })
        .collect();

    let unread_emails_count = emails.iter().filter(|m| m.unread).count();
    let urgent_emails = classify_urgent_emails(emails, priority_senders);
    let urgent_emails_count = urgent_emails.len();
    let weather_agenda_advice = build_weather_agenda_advice(now, weather_opt, events);

    let mut highlights: Vec<String> = Vec::new();
    highlights.push(format!("Meteo: {weather_summary}"));
    if !events_summary.is_empty() {
        highlights.push(format!(
            "Agenda oggi ({} impegni): {}",
            events_summary.len(),
            events_summary.iter().take(2).cloned().collect::<Vec<_>>().join(" · ")
        ));
    } else {
        highlights.push("Agenda oggi: nessun evento imminente rilevato.".to_string());
    }
    if !weather_agenda_advice.is_empty() {
        highlights.push(format!("Incrocio Meteo × Agenda: {}", weather_agenda_advice[0]));
    }
    if !urgent_emails.is_empty() {
        let preview = urgent_emails
            .iter()
            .take(2)
            .map(|u| format!("{} ({})", u.subject, u.reason))
            .collect::<Vec<_>>()
            .join(", ");
        highlights.push(format!("Email urgenti ({urgent_emails_count}): {preview}"));
    } else if unread_emails_count > 0 {
        highlights.push(format!("Posta in arrivo: {unread_emails_count} email non lette."));
    }
    if !open_tasks.is_empty() {
        highlights.push(format!("Attività aperte: {} da completare.", open_tasks.len()));
    }
    if notes_count > 0 {
        highlights.push(format!("Appunti salvati nella chat attiva: {notes_count}."));
    }

    let mut speech_parts: Vec<String> = vec![greeting.clone()];
    if let Some(w) = weather_opt.filter(|w| w.ok) {
        speech_parts.push(format!(
            "A {} ci sono {} gradi con {}.",
            w.citta,
            format_metrico(&w.temp_c),
            w.desc.to_lowercase()
        ));
    }
    if events_summary.is_empty() {
        speech_parts.push("Oggi non risultano eventi in calendario.".to_string());
    } else {
        speech_parts.push(format!(
            "Hai {} {} in agenda oggi, il primo è {}.",
            events_summary.len(),
            if events_summary.len() == 1 { "impegno" } else { "impegni" },
            events_summary[0].replace(" — ", " alle ")
        ));
    }
    if let Some(adv) = weather_agenda_advice.first() {
        speech_parts.push(format!("Consiglio meteo per l'agenda: {adv}."));
    }
    if !urgent_emails.is_empty() {
        speech_parts.push(format!(
            "Segnalo {} {} urgente in posta: {}.",
            urgent_emails_count,
            "email",
            urgent_emails[0].subject
        ));
    }
    if !open_tasks.is_empty() {
        speech_parts.push(format!(
            "Restano {} attività aperte da completare.",
            open_tasks.len()
        ));
    }
    let spoken_script = speech_parts.join(" ");

    MorningBriefingSnapshot {
        date: today_iso,
        generated_at: now.with_timezone(&chrono::Utc).to_rfc3339(),
        greeting,
        weather_summary,
        events_count: events_summary.len(),
        events_summary,
        tasks_count: open_tasks.len(),
        tasks_summary,
        unread_emails_count,
        urgent_emails_count,
        urgent_emails,
        weather_agenda_advice,
        spoken_script,
        notes_count,
        highlights,
        chat_prompt: "Preparami un briefing sintetico e operativo per organizzare la giornata di oggi tra meteo, impegni in calendario, email urgenti e attività aperte.".to_string(),
    }
}

/// Funzione pura che valuta tutte le regole proattive senza I/O né chiamate di rete.
///
/// Separare il motore decisionale da SQLite/HTTP semplifica i test deterministici offline.
/// Aggiorna `existing_alerts` in-place (deduplicando per `id` giornaliero e troncando a
/// `MAX_STORED_ALERTS`) e restituisce l'eventuale nuovo snapshot briefing insieme alla
/// sola lista di alert generati in questa passata.
#[allow(clippy::too_many_arguments)]
fn evaluate_rules_pure(
    now: DateTime<Local>,
    prefs: &ProactivePreferences,
    nome_utente: &str,
    weather_opt: Option<&WeatherData>,
    events: &[CalendarEvent],
    tasks: &[GoogleTaskItem],
    emails: &[GmailSummary],
    stats: Option<&SystemStats>,
    notes_count: usize,
    existing_alerts: &mut Vec<ProactiveAlert>,
    existing_briefing: Option<&MorningBriefingSnapshot>,
    force_briefing: bool,
) -> (Option<MorningBriefingSnapshot>, Vec<ProactiveAlert>) {
    let mut new_alerts = Vec::new();
    let mut updated_briefing = existing_briefing.cloned();
    let today_iso = now.format("%Y-%m-%d").to_string();
    let now_hour = now.hour() as u8;
    let quiet_now = is_quiet_hours(now_hour, prefs.quiet_hours_start, prefs.quiet_hours_end);

    // Se l'utente ha disattivato il motore proattivo, non emette nulla salvo richiesta esplicita.
    if !prefs.enabled && !force_briefing {
        return (updated_briefing, new_alerts);
    }

    // Regola 1: Briefing Mattutino (automatico nella finestra mattutina, on-demand o refresh periodico silenzioso)
    let already_today = existing_briefing
        .map(|b| b.date == today_iso)
        .unwrap_or(false);
    let auto_briefing_due = prefs.morning_briefing_enabled
        && !quiet_now
        && !already_today
        && now_hour >= prefs.morning_briefing_hour
        && now_hour < 13;
    let periodic_refresh_due = prefs.enabled
        && briefing_needs_periodic_refresh(now, existing_briefing, prefs.briefing_refresh_minutes);

    if force_briefing || auto_briefing_due || periodic_refresh_due {
        let snap = build_morning_briefing_snapshot(
            now,
            nome_utente,
            weather_opt,
            events,
            tasks,
            emails,
            &prefs.priority_senders,
            notes_count,
        );
        // Il refresh periodico aggiorna solo lo snapshot silenziosamente; l'alert visivo
        // viene emesso solo al primo briefing automatico della giornata o su `force_briefing`.
        if force_briefing || auto_briefing_due {
            let summary_body = snap.highlights.iter().take(3).cloned().collect::<Vec<_>>().join(" · ");
            let alert_id = format!("briefing:{today_iso}");
            let briefing_alert = ProactiveAlert {
                id: alert_id.clone(),
                kind: "morning_briefing".to_string(),
                severity: "info".to_string(),
                title: format!("Briefing del giorno · {}", now.format("%d/%m")),
                body: summary_body,
                created_at: format_utc_rfc3339_now(),
                action_prompt: snap.chat_prompt.clone(),
                dismissed: false,
            };

            if let Some(pos) = existing_alerts.iter().position(|a| a.id == alert_id) {
                // Solo una rigenerazione forzata sostituisce l'alert briefing già presente.
                if force_briefing {
                    existing_alerts[pos] = briefing_alert.clone();
                    new_alerts.push(briefing_alert);
                }
            } else {
                new_alerts.push(briefing_alert.clone());
                existing_alerts.insert(0, briefing_alert);
            }
        }
        updated_briefing = Some(snap);
    }

    // Durante le ore silenziose (o con motore spento) le regole 2..6 vengono soppresse.
    if quiet_now || !prefs.enabled {
        return (updated_briefing, new_alerts);
    }

    // Regola 2 & 3: Meteo anticipato rispetto ad eventi + Promemoria eventi imminenti
    let rain_info = weather_opt.map(extract_rain_signal);
    for ev in events {
        if ev.all_day {
            continue;
        }
        let Some(ev_start) = parse_event_local_start(&ev.start, false) else {
            continue;
        };
        let mins_to_start = ev_start.signed_duration_since(now).num_minutes();
        // Considera solo eventi nelle prossime 12 ore (con margine di 10 min su eventi appena iniziati).
        if !(-10..=720).contains(&mins_to_start) {
            continue;
        }

        let hhmm = ev_start.format("%H:%M").to_string();
        let ev_key = if ev.id.trim().is_empty() {
            format!("{}-{}", ev.summary.trim(), hhmm)
        } else {
            ev.id.trim().to_string()
        };
        let place_suffix = if ev.location.trim().is_empty() {
            String::new()
        } else {
            format!(" a {}", ev.location.trim())
        };

        if prefs.calendar_weather_alerts {
            if let Some((true, _, detail)) = &rain_info {
                let cal_weather = ProactiveAlert {
                    id: format!("cal_weather:{today_iso}:{ev_key}"),
                    kind: "calendar_weather".to_string(),
                    severity: "warning".to_string(),
                    title: format!("Meteo prima di \"{}\" ({hhmm})", ev.summary.trim()),
                    body: format!(
                        "Previsto {detail} prima dell'impegno delle {hhmm}{place_suffix}: valuta ombrello o partenza anticipata."
                    ),
                    created_at: format_utc_rfc3339_now(),
                    action_prompt: format!(
                        "Tra quanto inizia \"{}\" delle {hhmm}{place_suffix} e come mi conviene organizzarmi considerando il meteo ({detail})?",
                        ev.summary.trim()
                    ),
                    dismissed: false,
                };
                append_alert_if_missing(existing_alerts, &mut new_alerts, cal_weather);
            }
        }

        if mins_to_start >= 1 && mins_to_start <= prefs.calendar_lead_minutes as i64 {
            let upcoming = ProactiveAlert {
                id: format!("cal_upcoming:{today_iso}:{ev_key}"),
                kind: "calendar_upcoming".to_string(),
                severity: "info".to_string(),
                title: format!("Tra {mins_to_start} min: {}", ev.summary.trim()),
                body: format!("Appuntamento previsto alle {hhmm}{place_suffix}."),
                created_at: format_utc_rfc3339_now(),
                action_prompt: format!(
                    "Riassumimi cosa mi serve per l'impegno \"{}\" alle {hhmm}{place_suffix}.",
                    ev.summary.trim()
                ),
                dismissed: false,
            };
            append_alert_if_missing(existing_alerts, &mut new_alerts, upcoming);
        }
    }

    // Regola 4: Attività in scadenza oggi
    let due_today: Vec<&GoogleTaskItem> = tasks
        .iter()
        .filter(|t| !t.completed && t.due.trim().starts_with(&today_iso))
        .collect();
    if !due_today.is_empty() {
        let preview = due_today
            .iter()
            .take(3)
            .map(|t| t.title.trim())
            .collect::<Vec<_>>()
            .join(", ");
        let task_alert = ProactiveAlert {
            id: format!("task_due:{today_iso}:{}", due_today.len()),
            kind: "task_due".to_string(),
            severity: "info".to_string(),
            title: format!("{} attività in scadenza oggi", due_today.len()),
            body: preview,
            created_at: format_utc_rfc3339_now(),
            action_prompt: "Elenca le mie attività in scadenza oggi e suggerisci da quale iniziare."
                .to_string(),
            dismissed: false,
        };
        append_alert_if_missing(existing_alerts, &mut new_alerts, task_alert);
    }

    // Regola 5: Batteria scarica non in carica
    if prefs.battery_alerts {
        if let Some(st) = stats {
            if let (Some(pct), Some(plugged)) = (st.battery_percent, st.battery_plugged) {
                if !plugged && pct <= 18.0 {
                    // Deduplica per slot da 2 ore: evita notifiche ripetute ogni minuto
                    // ma riavvisa se la batteria resta scarica a distanza di tempo.
                    let slot = now_hour / 2;
                    let bat_alert = ProactiveAlert {
                        id: format!("battery_low:{today_iso}:{slot}"),
                        kind: "battery_low".to_string(),
                        severity: "warning".to_string(),
                        title: format!("Batteria al {:.0}%", pct.round()),
                        body: "Dispositivo non collegato alla corrente: collega il caricabatterie appena possibile."
                            .to_string(),
                        created_at: format_utc_rfc3339_now(),
                        action_prompt: "Mostrami lo stato attuale di batteria e risorse del dispositivo."
                            .to_string(),
                        dismissed: false,
                    };
                    append_alert_if_missing(existing_alerts, &mut new_alerts, bat_alert);
                }
            }
        }
    }

    // Regola 6: Email urgenti non lette o da mittenti prioritari
    if prefs.urgent_email_alerts {
        let urgent_list = classify_urgent_emails(emails, &prefs.priority_senders);
        if !urgent_list.is_empty() {
            let top = &urgent_list[0];
            let count = urgent_list.len();
            let preview = urgent_list
                .iter()
                .take(2)
                .map(|u| format!("{} — {} ({})", u.subject, u.from, u.reason))
                .collect::<Vec<_>>()
                .join("; ");
            // L'ID include il conteggio giornaliero: se arriva una nuova email urgente
            // nel corso della giornata viene generato un nuovo alert aggiornato.
            let mail_alert = ProactiveAlert {
                id: format!("urgent_email:{today_iso}:{count}"),
                kind: "urgent_email".to_string(),
                severity: "warning".to_string(),
                title: if count == 1 {
                    format!("Email urgente: {}", top.subject)
                } else {
                    format!("{count} email urgenti in arrivo")
                },
                body: preview,
                created_at: format_utc_rfc3339_now(),
                action_prompt: "Riassumimi le email urgenti ricevute oggi e preparami una bozza di risposta per la più importante.".to_string(),
                dismissed: false,
            };
            append_alert_if_missing(existing_alerts, &mut new_alerts, mail_alert);
        }
    }

    // Tronca lo storico mantenendo gli alert più recenti (inseriti in testa).
    if existing_alerts.len() > MAX_STORED_ALERTS {
        existing_alerts.truncate(MAX_STORED_ALERTS);
    }

    (updated_briefing, new_alerts)
}

// ============================================================================
// 3. Servizio ProactiveService Persistente
// ============================================================================

/// Servizio stateless che coordina persistenza SQLite, apprendimento abitudini
/// e valutazione asincrona del motore proattivo di ATLAS.
///
/// Lo stato reale è interamente salvato in `MemoriaStore` (`kv_meta`), rendendo il
/// servizio sicuro da clonare e condividere tra thread/comandi IPC Tauri.
#[derive(Clone, Default)]
pub struct ProactiveService;

impl ProactiveService {
    /// Crea una nuova istanza del servizio proattivo.
    pub fn new() -> Self {
        Self
    }

    /// Legge e normalizza le preferenze proattive salvate in `kv_meta`.
    pub fn get_prefs(&self, store: &MemoriaStore) -> ProactivePreferences {
        let raw = store
            .get_meta_value(META_PROACTIVE_PREFS)
            .and_then(|s| serde_json::from_str::<ProactivePreferences>(&s).ok())
            .unwrap_or_default();
        sanitize_prefs(raw)
    }

    /// Salva in SQLite le preferenze normalizzate e restituisce lo stato aggiornato.
    pub fn save_prefs(&self, store: &MemoriaStore, prefs: ProactivePreferences) -> ProactiveState {
        let clean = sanitize_prefs(prefs);
        if let Ok(json) = serde_json::to_string(&clean) {
            let _ = store.set_meta_value(META_PROACTIVE_PREFS, &json);
        }
        self.get_state(store)
    }

    /// Carica i contatori abitudini assicurando sempre 24 slot orari validi.
    fn load_habits(&self, store: &MemoriaStore) -> StoredHabits {
        let mut raw = store
            .get_meta_value(META_PROACTIVE_HABITS)
            .and_then(|s| serde_json::from_str::<StoredHabits>(&s).ok())
            .unwrap_or_default();
        if raw.hour_counts.len() < 24 {
            raw.hour_counts.resize(24, 0);
        }
        raw
    }

    /// Serializza e persiste i contatori abitudini in `kv_meta`.
    fn save_habits(&self, store: &MemoriaStore, habits: &StoredHabits) {
        if let Ok(json) = serde_json::to_string(habits) {
            let _ = store.set_meta_value(META_PROACTIVE_HABITS, &json);
        }
    }

    /// Carica l'elenco completo degli alert proattivi (inclusi quelli già chiusi).
    fn load_alerts(&self, store: &MemoriaStore) -> Vec<ProactiveAlert> {
        store
            .get_meta_value(META_PROACTIVE_ALERTS)
            .and_then(|s| serde_json::from_str::<Vec<ProactiveAlert>>(&s).ok())
            .unwrap_or_default()
    }

    /// Serializza e persiste lo storico degli alert proattivi in `kv_meta`.
    fn save_alerts(&self, store: &MemoriaStore, alerts: &[ProactiveAlert]) {
        if let Ok(json) = serde_json::to_string(alerts) {
            let _ = store.set_meta_value(META_PROACTIVE_ALERTS, &json);
        }
    }

    /// Carica l'ultimo snapshot salvato del briefing del giorno, se presente e valido.
    fn load_briefing(&self, store: &MemoriaStore) -> Option<MorningBriefingSnapshot> {
        store
            .get_meta_value(META_PROACTIVE_BRIEFING)
            .and_then(|s| serde_json::from_str::<MorningBriefingSnapshot>(&s).ok())
    }

    /// Persiste lo snapshot aggiornato del briefing in `kv_meta`.
    fn save_briefing(&self, store: &MemoriaStore, snap: &MorningBriefingSnapshot) {
        if let Ok(json) = serde_json::to_string(snap) {
            let _ = store.set_meta_value(META_PROACTIVE_BRIEFING, &json);
        }
    }

    /// Registra localmente l'orario e i macro-temi di un'interazione utente.
    ///
    /// Non salva il testo del messaggio: incrementa soltanto il bucket orario corrente,
    /// il contatore totale e le frequenze delle categorie rilevate da `detect_topics_from_text`.
    pub fn record_interaction(&self, store: &MemoriaStore, message: &str) {
        let mut habits = self.load_habits(store);
        let hour = (Local::now().hour() as usize).min(23);
        habits.total_interactions = habits.total_interactions.saturating_add(1);
        habits.hour_counts[hour] = habits.hour_counts[hour].saturating_add(1);
        for topic in detect_topics_from_text(message) {
            let entry = habits.topic_counts.entry(topic.to_string()).or_insert(0);
            *entry = entry.saturating_add(1);
        }
        habits.last_interaction_at = format_utc_rfc3339_now();
        self.save_habits(store, &habits);
    }

    /// Registra la località meteo consultata per riconoscere le città frequenti dell'utente.
    ///
    /// Scarta placeholder generici (`""`, `"--"`, `"Posizione GPS"`) per non inquinare
    /// la classifica delle località preferite.
    pub fn record_city(&self, store: &MemoriaStore, city: &str) {
        let clean = city.trim();
        if clean.is_empty() || clean == "--" || clean.eq_ignore_ascii_case("Posizione GPS") {
            return;
        }
        let mut habits = self.load_habits(store);
        let entry = habits.city_counts.entry(clean.to_string()).or_insert(0);
        *entry = entry.saturating_add(1);
        self.save_habits(store, &habits);
    }

    /// Azzera completamente i contatori locali delle abitudini apprese in SQLite.
    pub fn reset_habits(&self, store: &MemoriaStore) -> ProactiveState {
        let _ = store.delete_meta_value(META_PROACTIVE_HABITS);
        self.get_state(store)
    }

    /// Costruisce un blocco testuale compatto da iniettare nel System Prompt di ATLAS.
    ///
    /// Include statistiche sulle abitudini locali, briefing odierno (se presente) e
    /// titoli dei primi 3 avvisi proattivi ancora aperti. Restituisce stringa vuota
    /// se non ci sono ancora dati contestuali significativi.
    pub fn build_habits_prompt_block(&self, store: &MemoriaStore) -> String {
        let habits = summarize_habits(&self.load_habits(store));
        let alerts: Vec<ProactiveAlert> = self
            .load_alerts(store)
            .into_iter()
            .filter(|a| !a.dismissed)
            .take(3)
            .collect();
        let briefing = self.load_briefing(store);

        let mut lines: Vec<String> = Vec::new();
        if habits.total_interactions > 0 {
            lines.push(format!(
                "- Interazioni totali sul dispositivo: {} (fascia più attiva: {}).",
                habits.total_interactions, habits.typical_active_window
            ));
        }
        if !habits.top_topics.is_empty() {
            lines.push(format!(
                "- Temi ricorrenti dell'utente: {}.",
                habits.top_topics.join(", ")
            ));
        }
        if !habits.favorite_cities.is_empty() {
            lines.push(format!(
                "- Località consultate di frequente: {}.",
                habits.favorite_cities.join(", ")
            ));
        }
        if let Some(b) = briefing {
            let today = Local::now().format("%Y-%m-%d").to_string();
            if b.date == today && !b.highlights.is_empty() {
                lines.push(format!(
                    "- Briefing di oggi ({}): {}.",
                    b.date,
                    b.highlights.iter().take(3).cloned().collect::<Vec<_>>().join(" | ")
                ));
            }
        }
        if !alerts.is_empty() {
            let active_titles: Vec<String> = alerts.iter().map(|a| a.title.clone()).collect();
            lines.push(format!(
                "- Avvisi proattivi attualmente aperti: {}.",
                active_titles.join("; ")
            ));
        }

        lines.join("\n")
    }

    /// Restituisce lo stato proattivo corrente esposto al frontend (max 15 alert non chiusi).
    pub fn get_state(&self, store: &MemoriaStore) -> ProactiveState {
        let prefs = self.get_prefs(store);
        let habits = summarize_habits(&self.load_habits(store));
        let now_hour = Local::now().hour() as u8;
        let quiet_hours_active = is_quiet_hours(now_hour, prefs.quiet_hours_start, prefs.quiet_hours_end);
        let visible_alerts: Vec<ProactiveAlert> = self
            .load_alerts(store)
            .into_iter()
            .filter(|a| !a.dismissed)
            .take(15)
            .collect();
        let briefing = self.load_briefing(store);
        let last_evaluated_at = store
            .get_meta_value(META_PROACTIVE_LAST_EVAL)
            .unwrap_or_default();

        ProactiveState {
            prefs,
            habits,
            alerts: visible_alerts,
            briefing,
            quiet_hours_active,
            last_evaluated_at,
        }
    }

    /// Contrassegna un alert proattivo come chiuso mantenendolo in SQLite per deduplicazione.
    ///
    /// In questo modo lo stesso avviso non verrà ricreato fino al giorno successivo
    /// (o allo slot orario successivo nel caso della batteria scarica).
    pub fn dismiss_alert(&self, store: &MemoriaStore, alert_id: &str) -> ProactiveState {
        let target = alert_id.trim();
        if !target.is_empty() {
            let mut alerts = self.load_alerts(store);
            let mut changed = false;
            for item in &mut alerts {
                if item.id == target && !item.dismissed {
                    item.dismissed = true;
                    changed = true;
                }
            }
            if changed {
                self.save_alerts(store, &alerts);
            }
        }
        self.get_state(store)
    }

    /// Valuta in modo asincrono tutte le regole proattive e aggiorna alert e briefing in SQLite.
    ///
    /// # Parametri
    /// - `weather_context`: eventuale meteo già caricato dalla UI per evitare richieste duplicate.
    /// - `force_briefing`: se `true`, ignora il blocco ore silenziose e rigenera il briefing on-demand.
    ///
    /// # Effetti collaterali
    /// Può interrogare `MeteoService` (se la cache SQLite ha più di 20 minuti) e `WorkspaceService`
    /// (solo se Google o Microsoft risultano connessi), quindi aggiorna `kv_meta`.
    #[allow(clippy::too_many_arguments)]
    pub async fn evaluate(
        &self,
        store: &MemoriaStore,
        notifiche: &Arc<RegistroNotifiche>,
        meteo: &MeteoService,
        cloud: &CloudSyncService,
        workspace: &WorkspaceService,
        sistema: &SistemaService,
        weather_context: Option<WeatherData>,
        force_briefing: bool,
    ) -> ProactiveEvaluateResponse {
        let prefs = self.get_prefs(store);
        let now = Local::now();
        let quiet_now = is_quiet_hours(now.hour() as u8, prefs.quiet_hours_start, prefs.quiet_hours_end);

        if !prefs.enabled && !force_briefing {
            return ProactiveEvaluateResponse {
                state: self.get_state(store),
                new_alerts: Vec::new(),
            };
        }
        if quiet_now && !force_briefing {
            let _ = store.set_meta_value(META_PROACTIVE_LAST_EVAL, &format_utc_rfc3339_now());
            return ProactiveEvaluateResponse {
                state: self.get_state(store),
                new_alerts: Vec::new(),
            };
        }

        // 1. Meteo locale (riusa contesto UI valido o cache SQLite < 20 min evitando doppie richieste di rete)
        let resolved_weather = match weather_context {
            Some(w) if w.ok || w.cached => Some(w),
            _ => match meteo.cached_weather_if_fresh(store, 1200) {
                Some(cached) => Some(cached),
                None => {
                    let w = meteo.ottieni_meteo(store, notifiche, "").await;
                    if w.ok || w.cached { Some(w) } else { None }
                }
            },
        };

        // 2. Workspace (solo se Google o Microsoft risultano effettivamente collegati)
        let cloud_status = cloud.get_status(store);
        let (events, tasks, emails) = if cloud_status.connected || cloud_status.microsoft_connected {
            let ov = workspace.get_overview(store, cloud).await;
            (ov.calendar_events, ov.tasks, ov.recent_emails)
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };

        let stats = sistema.ottieni_stato();
        let mem = store.carica();
        let mut stored_alerts = self.load_alerts(store);
        let existing_briefing = self.load_briefing(store);

        let (updated_briefing, new_alerts) = evaluate_rules_pure(
            now,
            &prefs,
            &mem.impostazioni.nome_utente,
            resolved_weather.as_ref(),
            &events,
            &tasks,
            &emails,
            Some(&stats),
            mem.fatti.len(),
            &mut stored_alerts,
            existing_briefing.as_ref(),
            force_briefing,
        );

        self.save_alerts(store, &stored_alerts);
        if let Some(snap) = &updated_briefing {
            self.save_briefing(store, snap);
        }
        let _ = store.set_meta_value(META_PROACTIVE_LAST_EVAL, &format_utc_rfc3339_now());

        ProactiveEvaluateResponse {
            state: self.get_state(store),
            new_alerts,
        }
    }
}

// ============================================================================
// 4. Unit Test Offline Motore Proattivo & Abitudini
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::WeatherForecastDay;
    use chrono::Duration as ChronoDuration;
    use std::fs;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn temp_store_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_proactive_test_{}", Uuid::new_v4()))
    }

    fn sample_rain_weather(citta: &str) -> WeatherData {
        WeatherData {
            citta: citta.to_string(),
            temp_c: ValoreMetrico::Intero(16),
            feels_like_c: ValoreMetrico::Intero(15),
            humidity: ValoreMetrico::Intero(82),
            wind_kmph: ValoreMetrico::Intero(20),
            desc: "Pioggia moderata".to_string(),
            weather_code: Some("296".to_string()),
            gps: true,
            manual: Some(false),
            sunrise: None,
            sunset: None,
            forecast: vec![WeatherForecastDay {
                date: Local::now().format("%Y-%m-%d").to_string(),
                min_c: ValoreMetrico::Intero(13),
                max_c: ValoreMetrico::Intero(18),
                desc: "Pioggia".to_string(),
                weather_code: "296".to_string(),
                rain_chance: 80,
                wind_kmph: ValoreMetrico::Intero(20),
            }],
            air_quality: None,
            ok: true,
            cached: false,
            cached_at: None,
        }
    }

    #[test]
    fn test_quiet_hours_wrap_and_normal() {
        assert!(is_quiet_hours(23, 22, 7));
        assert!(is_quiet_hours(0, 22, 7));
        assert!(is_quiet_hours(6, 22, 7));
        assert!(!is_quiet_hours(7, 22, 7));
        assert!(!is_quiet_hours(14, 22, 7));

        assert!(is_quiet_hours(14, 13, 15));
        assert!(!is_quiet_hours(15, 13, 15));
        assert!(!is_quiet_hours(10, 8, 8));
    }

    #[test]
    fn test_habits_recording_and_prompt_block() {
        let dir = temp_store_dir();
        let store = MemoriaStore::new(&dir);
        let svc = ProactiveService::new();

        svc.record_interaction(&store, "Controlla il mio calendario e le email di lavoro");
        svc.record_interaction(&store, "Aiutami con questo bug Rust su Tauri");
        svc.record_city(&store, "Palermo");
        svc.record_city(&store, "Palermo");

        let state = svc.get_state(&store);
        assert_eq!(state.habits.total_interactions, 2);
        assert!(state.habits.peak_hour.is_some());
        assert!(state.habits.favorite_cities.contains(&"Palermo".to_string()));
        assert!(!state.habits.top_topics.is_empty());

        let prompt_block = svc.build_habits_prompt_block(&store);
        assert!(prompt_block.contains("Palermo"));
        assert!(prompt_block.contains("Interazioni totali"));

        let reset_state = svc.reset_habits(&store);
        assert_eq!(reset_state.habits.total_interactions, 0);
        assert!(reset_state.habits.top_topics.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_calendar_weather_and_upcoming_alerts_dedup() {
        let now = Local.with_ymd_and_hms(2026, 12, 8, 10, 0, 0).unwrap();
        let soon = now + ChronoDuration::minutes(25);
        let rain = sample_rain_weather("Milano");
        let events = vec![CalendarEvent {
            id: "ev-1".to_string(),
            provider: "google".to_string(),
            summary: "Riunione Cliente".to_string(),
            start: soon.to_rfc3339(),
            end: (soon + ChronoDuration::hours(1)).to_rfc3339(),
            location: "Via Torino".to_string(),
            description: String::new(),
            html_link: String::new(),
            all_day: false,
        }];
        let prefs = ProactivePreferences {
            quiet_hours_start: 2,
            quiet_hours_end: 2, // Disattiva ore silenziose nel test indipendentemente dall'orologio reale
            morning_briefing_enabled: false,
            ..Default::default()
        };

        let mut alerts = Vec::new();
        let (_, new1) = evaluate_rules_pure(
            now,
            &prefs,
            "Marcello",
            Some(&rain),
            &events,
            &[],
            &[],
            None,
            0,
            &mut alerts,
            None,
            false,
        );
        assert!(new1.iter().any(|a| a.kind == "calendar_weather"));
        assert!(new1.iter().any(|a| a.kind == "calendar_upcoming"));
        assert_eq!(alerts.len(), new1.len());

        // Seconda valutazione: non deve duplicare gli stessi alert
        let (_, new2) = evaluate_rules_pure(
            now,
            &prefs,
            "Marcello",
            Some(&rain),
            &events,
            &[],
            &[],
            None,
            0,
            &mut alerts,
            None,
            false,
        );
        assert!(new2.is_empty());
    }

    #[test]
    fn test_morning_briefing_builder_with_rain_and_events() {
        let now = Local.with_ymd_and_hms(2026, 12, 8, 9, 30, 0).unwrap();
        let soon = now + ChronoDuration::minutes(90);
        let rain = sample_rain_weather("Roma");
        let events = vec![CalendarEvent {
            id: "ev-brief".to_string(),
            provider: "microsoft".to_string(),
            summary: "Standup Giornaliero".to_string(),
            start: soon.to_rfc3339(),
            end: (soon + ChronoDuration::minutes(30)).to_rfc3339(),
            location: String::new(),
            description: String::new(),
            html_link: String::new(),
            all_day: false,
        }];
        let tasks = vec![GoogleTaskItem {
            id: "t-1".to_string(),
            provider: "google".to_string(),
            list_id: "@default".to_string(),
            title: "Inviare preventivo".to_string(),
            notes: String::new(),
            due: now.format("%Y-%m-%d").to_string(),
            completed: false,
        }];
        let emails = vec![GmailSummary {
            id: "m-1".to_string(),
            provider: "google".to_string(),
            thread_id: "th-1".to_string(),
            from: "team@esempio.it".to_string(),
            subject: "Aggiornamento".to_string(),
            date: String::new(),
            snippet: String::new(),
            unread: true,
        }];

        let prefs = ProactivePreferences {
            quiet_hours_start: 2,
            quiet_hours_end: 2,
            ..Default::default()
        };
        let mut alerts = Vec::new();
        let (briefing_opt, new_alerts) = evaluate_rules_pure(
            now,
            &prefs,
            "Marcello",
            Some(&rain),
            &events,
            &tasks,
            &emails,
            None,
            3,
            &mut alerts,
            None,
            true,
        );

        let snap = briefing_opt.expect("Briefing mattutino atteso");
        assert!(snap.greeting.contains("Marcello"));
        assert!(snap.weather_summary.contains("Roma"));
        assert_eq!(snap.events_count, 1);
        assert_eq!(snap.tasks_count, 1);
        assert_eq!(snap.unread_emails_count, 1);
        assert_eq!(snap.notes_count, 3);
        assert!(!snap.spoken_script.is_empty());
        assert!(new_alerts.iter().any(|a| a.kind == "morning_briefing"));
    }

    #[test]
    fn test_urgent_emails_classification_and_spoken_briefing() {
        let now = Local.with_ymd_and_hms(2026, 12, 8, 9, 30, 0).unwrap();
        let soon = now + ChronoDuration::minutes(60);
        let rain = sample_rain_weather("Palermo");
        let events = vec![CalendarEvent {
            id: "ev-2".to_string(),
            provider: "google".to_string(),
            summary: "Incontro Studio".to_string(),
            start: soon.to_rfc3339(),
            end: (soon + ChronoDuration::hours(1)).to_rfc3339(),
            location: "Centro".to_string(),
            description: String::new(),
            html_link: String::new(),
            all_day: false,
        }];
        let emails = vec![
            GmailSummary {
                id: "m-vip".to_string(),
                provider: "google".to_string(),
                thread_id: "t-vip".to_string(),
                from: "direzione@cliente-top.it".to_string(),
                subject: "Aggiornamento piano".to_string(),
                date: String::new(),
                snippet: "Quando puoi sentiamoci".to_string(),
                unread: true,
            },
            GmailSummary {
                id: "m-kw".to_string(),
                provider: "microsoft".to_string(),
                thread_id: "t-kw".to_string(),
                from: "billing@fornitore.it".to_string(),
                subject: "Fattura in scadenza entro oggi".to_string(),
                date: String::new(),
                snippet: "Azione richiesta".to_string(),
                unread: true,
            },
            GmailSummary {
                id: "m-read".to_string(),
                provider: "google".to_string(),
                thread_id: "t-read".to_string(),
                from: "newsletter@spam.it".to_string(),
                subject: "Urgente offerta!".to_string(),
                date: String::new(),
                snippet: String::new(),
                unread: false,
            },
        ];

        let prefs = ProactivePreferences {
            quiet_hours_start: 2,
            quiet_hours_end: 2,
            priority_senders: "cliente-top.it".to_string(),
            urgent_email_alerts: true,
            ..Default::default()
        };
        let mut alerts = Vec::new();
        let (briefing_opt, new_alerts) = evaluate_rules_pure(
            now,
            &prefs,
            "Marcello",
            Some(&rain),
            &events,
            &[],
            &emails,
            None,
            1,
            &mut alerts,
            None,
            true,
        );

        let snap = briefing_opt.expect("Briefing 2.0 atteso");
        assert_eq!(snap.urgent_emails_count, 2);
        assert_eq!(snap.urgent_emails[0].reason, "Mittente prioritario");
        assert_eq!(snap.urgent_emails[1].reason, "Urgente / Scadenza");
        assert!(!snap.weather_agenda_advice.is_empty());
        assert!(snap.spoken_script.contains("Palermo"));
        assert!(new_alerts.iter().any(|a| a.kind == "urgent_email"));
    }

    #[test]
    fn test_periodic_briefing_refresh_and_greeting_shift() {
        let now_evening = Local.with_ymd_and_hms(2026, 12, 8, 22, 45, 0).unwrap();
        let morning_dt = Local.with_ymd_and_hms(2026, 12, 8, 9, 0, 0).unwrap();
        let stale_snap = MorningBriefingSnapshot {
            date: now_evening.format("%Y-%m-%d").to_string(),
            generated_at: morning_dt.to_rfc3339(),
            greeting: "Buongiorno Marcello".to_string(),
            ..Default::default()
        };
        let prefs = ProactivePreferences {
            quiet_hours_start: 22,
            quiet_hours_end: 7,
            briefing_refresh_minutes: 30,
            ..Default::default()
        };
        let mut alerts = Vec::new();
        let (updated_opt, new_alerts) = evaluate_rules_pure(
            now_evening,
            &prefs,
            "Marcello",
            None,
            &[],
            &[],
            &[],
            None,
            0,
            &mut alerts,
            Some(&stale_snap),
            false,
        );
        let refreshed = updated_opt.expect("Briefing aggiornato periodicamente");
        assert!(refreshed.greeting.starts_with("Buonasera"));
        assert!(new_alerts.is_empty());

        assert!(!briefing_needs_periodic_refresh(
            now_evening,
            Some(&refreshed),
            30,
        ));
        assert!(!briefing_needs_periodic_refresh(
            now_evening,
            Some(&stale_snap),
            0,
        ));
    }
}
