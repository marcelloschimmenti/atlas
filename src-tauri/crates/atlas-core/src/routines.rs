//! ATLAS Core - Routine Contestuali, Modalità Focus & Notifiche Intelligenti (Fase 12)
//!
//! # Ruolo del modulo
//! Gestisce in modo completamente locale, deterministico e a costo zero:
//! 1. **Routine contestuali multi-step**: regole abilitabili con trigger singoli o
//!    multi-condizione in logica AND/OR (orario + giorni, geofence GPS tramite formula
//!    di Haversine, eventi di sistema, condizione meteo e frase vocale);
//! 2. **Modalità Focus & Report settimanale**: timer Pomodoro / Deep Work / custom con
//!    auto-completamento persistente, calcolo della serie di giorni consecutivi (streak),
//!    fascia oraria più produttiva e riepilogo degli ultimi 7 giorni;
//! 3. **Filtro notifiche intelligenti & Digest**: separazione tra notifiche urgenti e
//!    notifiche silenziate tramite Scudo Focus automatico, con raggruppamento per sorgente.
//!
//! # Dati persistiti in SQLite (`kv_meta`)
//! - `atlas_routines_json`: elenco delle `RoutineRule` (inizializzato con 3 routine builtin).
//! - `atlas_focus_state_json`: stato della sessione Focus attiva e storico (`StoredFocusContainer`,
//!   limitato a `MAX_FOCUS_HISTORY` record).
//! - `atlas_notif_filter_json`: preferenze del filtro notifiche (`NotificationFilterConfig`).
//!
//! # Flussi operativi e guardrail
//! - **Cooldown anti-duplicazione**: evita attivazioni ripetute della stessa routine
//!   (55 min per orario, 30 min per geofence, 5 min per eventi di sistema).
//! - **Limiti di sicurezza**: raggio geofence minimo `50 m`, durata Focus compresa tra
//!   `1` e `240` minuti, storico potato automaticamente oltre 90 record.
//! - **Resilienza**: se SQLite è vuoto o la lista routine viene svuotata, vengono
//!   rigenerate le routine predefinite così la UI rimane sempre operativa.

use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, DailyFocusStat, FocusSessionRecord, FocusSessionState,
    NotificaSistema, NotificationDigestGroup, NotificationDigestSummary, NotificationFilterConfig,
    RoutineAction, RoutineRule, RoutineTrigger, ValoreMetrico, WeatherData, WeeklyHabitsReport,
};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, Timelike, Weekday};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

// ============================================================================
// 1. Costanti & Stato Interno Persistito
// ============================================================================

/// Chiave `kv_meta` per la lista JSON delle routine contestuali.
const META_ROUTINES_JSON: &str = "atlas_routines_json";
/// Chiave `kv_meta` per sessione Focus attiva e storico delle sessioni concluse.
const META_FOCUS_STATE_JSON: &str = "atlas_focus_state_json";
/// Chiave `kv_meta` per la configurazione del filtro notifiche intelligenti.
const META_NOTIF_FILTER_JSON: &str = "atlas_notif_filter_json";
/// Numero massimo di sessioni Focus conservate nello storico locale per evitare crescita illimitata.
const MAX_FOCUS_HISTORY: usize = 90;

/// Struttura contenitore serializzata in SQLite per stato attivo e storico Focus.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct StoredFocusContainer {
    /// Sessione attualmente in corso (oppure stato inattivo di default).
    active_session: FocusSessionState,
    /// Cronologia ordinata cronologicamente delle sessioni completate o interrotte.
    history: Vec<FocusSessionRecord>,
}

/// Restituisce le 3 routine predefinite (`work_mode`, `deep_focus_25`, `relax_mode`)
/// usate come seed iniziale al primo avvio o quando la lista viene svuotata.
fn default_routines() -> Vec<RoutineRule> {
    vec![
        RoutineRule {
            id: "work_mode".to_string(),
            name: "Modalità Lavoro".to_string(),
            description: "Attiva Focus 50 min, filtra le notifiche e prepara il briefing operativo."
                .to_string(),
            enabled: true,
            trigger: RoutineTrigger {
                kind: "schedule".to_string(),
                time_hhmm: Some("09:00".to_string()),
                days_of_week: vec![0, 1, 2, 3, 4],
                ..Default::default()
            },
            actions: vec![
                RoutineAction {
                    kind: "set_focus".to_string(),
                    target: "deep_work".to_string(),
                    value: Some("50".to_string()),
                },
                RoutineAction {
                    kind: "set_notif_mode".to_string(),
                    target: "focus_shield".to_string(),
                    value: None,
                },
                RoutineAction {
                    kind: "chat_prompt".to_string(),
                    target: "Prepara il piano prioritario della giornata con impegni e attività urgenti.".to_string(),
                    value: None,
                },
            ],
            last_triggered_at: None,
            run_count: 0,
            is_builtin: true,
        },
        RoutineRule {
            id: "deep_focus_25".to_string(),
            name: "Focus Deep Work".to_string(),
            description: "Sessione rapida da 25 minuti con notifiche solo urgenti.".to_string(),
            enabled: true,
            trigger: RoutineTrigger {
                kind: "manual".to_string(),
                ..Default::default()
            },
            actions: vec![
                RoutineAction {
                    kind: "set_focus".to_string(),
                    target: "pomodoro".to_string(),
                    value: Some("25".to_string()),
                },
                RoutineAction {
                    kind: "set_notif_mode".to_string(),
                    target: "urgent_only".to_string(),
                    value: None,
                },
            ],
            last_triggered_at: None,
            run_count: 0,
            is_builtin: true,
        },
        RoutineRule {
            id: "relax_mode".to_string(),
            name: "Modalità Relax".to_string(),
            description: "Termina la sessione Focus e ripristina tutte le notifiche.".to_string(),
            enabled: true,
            trigger: RoutineTrigger {
                kind: "manual".to_string(),
                ..Default::default()
            },
            actions: vec![
                RoutineAction {
                    kind: "set_focus".to_string(),
                    target: "stop".to_string(),
                    value: Some("false".to_string()),
                },
                RoutineAction {
                    kind: "set_notif_mode".to_string(),
                    target: "all".to_string(),
                    value: None,
                },
            ],
            last_triggered_at: None,
            run_count: 0,
            is_builtin: true,
        },
    ]
}

/// Restituisce la configurazione predefinita del filtro notifiche intelligenti.
///
/// Parte in modalità `all` con Scudo Focus automatico attivo (`auto_shield_in_focus = true`)
/// e un set di parole chiave urgenti in italiano per non perdere mai errori o scadenze.
fn default_notif_filter() -> NotificationFilterConfig {
    NotificationFilterConfig {
        mode: "all".to_string(),
        auto_shield_in_focus: true,
        urgent_keywords: vec![
            "errore".to_string(),
            "urgente".to_string(),
            "critico".to_string(),
            "scadenza".to_string(),
            "batteria".to_string(),
            "offline".to_string(),
            "sicurezza".to_string(),
            "allarme".to_string(),
        ],
        muted_sources: Vec::new(),
        digest_enabled: true,
    }
}

// ============================================================================
// 2. Helper Puri (Haversine, Date, Settimana)
// ============================================================================

/// Calcola la distanza geodetica in metri tra due coordinate WGS84 tramite formula di Haversine.
///
/// # Parametri
/// - `lat1`, `lon1`: latitudine e longitudine del primo punto in gradi decimali.
/// - `lat2`, `lon2`: latitudine e longitudine del secondo punto in gradi decimali.
///
/// # Valore restituito
/// Distanza superficiale approssimata lungo il cerchio massimo terrestre (raggio medio `6.371 km`).
pub fn haversine_meters(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let d_lat = (lat2 - lat1).to_radians();
    let d_lon = (lon2 - lon1).to_radians();
    let r_lat1 = lat1.to_radians();
    let r_lat2 = lat2.to_radians();
    // Termine `a` = quadrato della semicorda tra i due punti sulla sfera unitaria.
    let a = (d_lat / 2.0).sin().powi(2)
        + r_lat1.cos() * r_lat2.cos() * (d_lon / 2.0).sin().powi(2);
    // Angolo centrale `c` in radianti moltiplicato per il raggio medio terrestre.
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
    EARTH_RADIUS_M * c
}

/// Valuta se il meteo attuale soddisfa una condizione semplificata (`rain`/`clear`/`cold`/`hot`).
///
/// Accetta sia alias inglesi sia italiani. Se `cond` è vuota o `"any"`, restituisce `true`
/// così le routine senza vincolo meteo non vengono bloccate. Le soglie termiche sono:
/// - `cold` / `freddo`: `<= 12°C`;
/// - `hot` / `caldo`: `>= 28°C`.
pub fn weather_matches_condition(weather: Option<&WeatherData>, cond: &str) -> bool {
    let norm = cond.trim().to_ascii_lowercase();
    if norm.is_empty() || norm == "any" {
        return true;
    }
    let Some(w) = weather.filter(|d| d.ok) else {
        return false;
    };
    let desc = w.desc.to_ascii_lowercase();
    // Accetta sia numeri tipizzati sia stringhe con virgola decimale (formato locale italiano).
    let temp = match &w.temp_c {
        ValoreMetrico::Intero(n) => Some(*n as f64),
        ValoreMetrico::Decimale(f) => Some(*f),
        ValoreMetrico::Testo(s) => s.trim().replace(',', ".").parse::<f64>().ok(),
    };
    match norm.as_str() {
        "rain" | "pioggia" => {
            desc.contains("piogg")
                || desc.contains("tempor")
                || desc.contains("acquazz")
                || desc.contains("piov")
                || desc.contains("rain")
        }
        "clear" | "sereno" => {
            desc.contains("seren") || desc.contains("sole") || desc.contains("clear")
        }
        "cold" | "freddo" => temp.map(|t| t <= 12.0).unwrap_or(false),
        "hot" | "caldo" => temp.map(|t| t >= 28.0).unwrap_or(false),
        _ => false,
    }
}

/// Converte il giorno della settimana in indice `0..=6` (`0` = Lunedì, `6` = Domenica).
fn weekday_index(w: Weekday) -> u8 {
    w.num_days_from_monday() as u8
}

/// Restituisce l'abbreviazione italiana di 3 lettere del giorno della settimana.
fn weekday_short_it(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Lun",
        Weekday::Tue => "Mar",
        Weekday::Wed => "Mer",
        Weekday::Thu => "Gio",
        Weekday::Fri => "Ven",
        Weekday::Sat => "Sab",
        Weekday::Sun => "Dom",
    }
}

/// Calcola quanti minuti interi sono trascorsi da un timestamp RFC3339 fino a `now`.
///
/// Restituisce `None` se la stringa manca, è vuota o non è in formato RFC3339 valido
/// (in tal caso il cooldown anti-duplicazione non blocca l'esecuzione).
fn minutes_since_rfc3339(ts: Option<&str>, now: DateTime<Local>) -> Option<i64> {
    let raw = ts?.trim();
    if raw.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| (now - dt.with_timezone(&Local)).num_minutes())
}

// ============================================================================
// 3. Servizio RoutinesFocusService
// ============================================================================

/// Servizio stateless per routine contestuali, sessioni Focus e digest notifiche.
///
/// Tutto lo stato persistente risiede in `MemoriaStore` (`kv_meta`), così il servizio
/// può essere clonato e condiviso senza lock aggiuntivi tra i comandi IPC.
#[derive(Debug, Default, Clone)]
pub struct RoutinesFocusService;

impl RoutinesFocusService {
    /// Crea una nuova istanza di `RoutinesFocusService`.
    pub fn new() -> Self {
        Self
    }

    // ------------------------------------------------------------------------
    // Gestione Routine Contestuali
    // ------------------------------------------------------------------------

    /// Carica le routine salvate in SQLite (eseguendo il seed delle 3 routine predefinite se vuoto).
    pub fn list_routines(&self, store: &MemoriaStore) -> Vec<RoutineRule> {
        if let Some(raw) = store.get_meta_value(META_ROUTINES_JSON) {
            if let Ok(items) = serde_json::from_str::<Vec<RoutineRule>>(&raw) {
                if !items.is_empty() {
                    return items;
                }
            }
        }
        let defaults = default_routines();
        if let Ok(serialized) = serde_json::to_string(&defaults) {
            let _ = store.set_meta_value(META_ROUTINES_JSON, &serialized);
        }
        defaults
    }

    /// Serializza e salva l'intero elenco delle routine in `kv_meta`.
    fn save_routines(&self, store: &MemoriaStore, items: &[RoutineRule]) -> AtlasResult<()> {
        let serialized = serde_json::to_string(items)
            .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione routine: {e}")))?;
        store.set_meta_value(META_ROUTINES_JSON, &serialized)
    }

    /// Crea o aggiorna una routine contestuale validando nome e tipo di trigger.
    ///
    /// Se `rule.id` è vuoto genera un ID univoco `routine_<10 hex>` con `is_builtin = false`.
    /// Quando aggiorna una routine esistente preserva il flag `is_builtin`, il contatore
    /// `run_count` (se il payload arriva a 0) e l'ultimo timestamp di attivazione.
    pub fn upsert_routine(
        &self,
        store: &MemoriaStore,
        mut rule: RoutineRule,
    ) -> AtlasResult<Vec<RoutineRule>> {
        rule.name = rule.name.trim().to_string();
        if rule.name.is_empty() {
            return Err(AtlasError::Messaggio(
                "Il nome della routine è obbligatorio.".to_string(),
            ));
        }
        if rule.trigger.kind.trim().is_empty() {
            rule.trigger.kind = "manual".to_string();
        }
        let mut items = self.list_routines(store);
        let incoming_id = rule.id.trim().to_string();
        if incoming_id.is_empty() {
            let short = Uuid::new_v4().to_string().replace('-', "");
            rule.id = format!("routine_{}", &short[..10]);
            rule.is_builtin = false;
            items.push(rule);
        } else if let Some(pos) = items.iter().position(|r| r.id == incoming_id) {
            // Preserva metadati gestiti dal runtime così l'edit dalla UI non li azzera.
            rule.is_builtin = items[pos].is_builtin;
            if rule.run_count == 0 {
                rule.run_count = items[pos].run_count;
            }
            if rule.last_triggered_at.is_none() {
                rule.last_triggered_at = items[pos].last_triggered_at.clone();
            }
            items[pos] = rule;
        } else {
            rule.id = incoming_id;
            items.push(rule);
        }
        self.save_routines(store, &items)?;
        Ok(items)
    }

    /// Elimina una routine per ID; se la lista resta vuota rigenera quelle predefinite.
    pub fn delete_routine(&self, store: &MemoriaStore, id: &str) -> AtlasResult<Vec<RoutineRule>> {
        let clean = id.trim();
        let mut items = self.list_routines(store);
        let before = items.len();
        items.retain(|r| r.id != clean);
        if items.len() == before {
            return Err(AtlasError::Messaggio("Routine non trovata.".to_string()));
        }
        if items.is_empty() {
            items = default_routines();
        }
        self.save_routines(store, &items)?;
        Ok(items)
    }

    /// Segna una routine come appena eseguita aggiornando `last_triggered_at` e `run_count`.
    ///
    /// Restituisce `Ok(None)` se l'ID indicato non è presente in SQLite.
    pub fn mark_routine_triggered(
        &self,
        store: &MemoriaStore,
        routine_id: &str,
    ) -> AtlasResult<Option<RoutineRule>> {
        let mut items = self.list_routines(store);
        let Some(pos) = items.iter().position(|r| r.id == routine_id) else {
            return Ok(None);
        };
        items[pos].last_triggered_at = Some(Local::now().to_rfc3339());
        items[pos].run_count = items[pos].run_count.saturating_add(1);
        let updated = items[pos].clone();
        self.save_routines(store, &items)?;
        Ok(Some(updated))
    }

    /// Valuta quali routine abilitate soddisfano orario, geofence o evento al timestamp `now`.
    ///
    /// Wrapper semplificato di `find_due_routines_multi` senza vincoli meteo o vocali.
    pub fn find_due_routines_at(
        &self,
        store: &MemoriaStore,
        now: DateTime<Local>,
        lat: Option<f64>,
        lon: Option<f64>,
        event_kind: Option<&str>,
    ) -> Vec<RoutineRule> {
        self.find_due_routines_multi(store, now, lat, lon, event_kind, None, None)
    }

    /// Valuta le routine abilitate con supporto multi-condizione AND/OR (Fase 25).
    ///
    /// Combina fino a 5 condizioni indipendenti:
    /// 1. **Orario (`schedule`)**: giorno settimana opzionale, tolleranza `±2 min`, cooldown `55 min`.
    /// 2. **Geofence (`geofence`)**: distanza Haversine `<= radius` (min `50 m`), cooldown `30 min`.
    /// 3. **Evento di sistema (`event`)**: confronto case-insensitive, cooldown `5 min`.
    /// 4. **Meteo (`weather_condition`)**: valutato tramite `weather_matches_condition`.
    /// 5. **Frase vocale (`voice_phrase`)**: ricerca sottostringa case-insensitive nel testo trascritto.
    ///
    /// Se `require_all_conditions` è `true` (oppure è presente una sola condizione attiva),
    /// tutte le condizioni devono risultare vere (AND); altrimenti ne basta una (OR).
    #[allow(clippy::too_many_arguments)]
    pub fn find_due_routines_multi(
        &self,
        store: &MemoriaStore,
        now: DateTime<Local>,
        lat: Option<f64>,
        lon: Option<f64>,
        event_kind: Option<&str>,
        weather: Option<&WeatherData>,
        voice_text: Option<&str>,
    ) -> Vec<RoutineRule> {
        let items = self.list_routines(store);
        let today_idx = weekday_index(now.weekday());
        let now_min = (now.time().hour() * 60 + now.time().minute()) as i32;
        let clean_event = event_kind.map(str::trim).filter(|s| !s.is_empty());
        let clean_voice = voice_text
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        let mut matched = Vec::new();
        for rule in items {
            if !rule.enabled {
                continue;
            }
            let elapsed_min = minutes_since_rfc3339(rule.last_triggered_at.as_deref(), now);
            let trig = &rule.trigger;
            let primary_kind = trig.kind.trim().to_ascii_lowercase();

            // Raccoglie l'esito booleano di ogni condizione configurata per il trigger.
            let mut checks: Vec<bool> = Vec::new();

            // Condizione orario (attiva se kind == schedule oppure valorizzata con multi-condizione)
            if primary_kind == "schedule"
                || (trig.require_all_conditions && trig.time_hhmm.as_deref().is_some_and(|s| !s.trim().is_empty()))
            {
                let ok = if !trig.days_of_week.is_empty() && !trig.days_of_week.contains(&today_idx) {
                    false
                } else if let Some(hhmm) = trig.time_hhmm.as_deref() {
                    if let Ok(target_time) = NaiveTime::parse_from_str(hhmm.trim(), "%H:%M") {
                        let target_min = (target_time.hour() * 60 + target_time.minute()) as i32;
                        // Finestra ±2 minuti per tollerare il polling periodico; cooldown 55 min anti-doppio avvio.
                        let diff = (now_min - target_min).abs();
                        diff <= 2 && elapsed_min.map(|m| m >= 55).unwrap_or(true)
                    } else {
                        false
                    }
                } else {
                    false
                };
                checks.push(ok);
            }

            // Condizione geofence GPS
            if primary_kind == "geofence"
                || (trig.require_all_conditions && trig.geo_lat.is_some() && trig.geo_lon.is_some())
            {
                let ok = match (lat, lon, trig.geo_lat, trig.geo_lon) {
                    (Some(cur_lat), Some(cur_lon), Some(t_lat), Some(t_lon)) => {
                        // Impone raggio minimo 50 m per assorbire il jitter GPS; cooldown 30 min.
                        let radius = trig.geo_radius_m.unwrap_or(250).max(50) as f64;
                        let dist = haversine_meters(cur_lat, cur_lon, t_lat, t_lon);
                        dist <= radius && elapsed_min.map(|m| m >= 30).unwrap_or(true)
                    }
                    _ => false,
                };
                checks.push(ok);
            }

            // Condizione evento di sistema
            if primary_kind == "event"
                || (trig.require_all_conditions && trig.event_kind.as_deref().is_some_and(|s| !s.trim().is_empty()))
            {
                let ok = match (clean_event, trig.event_kind.as_deref()) {
                    (Some(in_evt), Some(rule_evt)) => {
                        // Cooldown breve (5 min) per evitare raffiche sullo stesso evento OS.
                        in_evt.eq_ignore_ascii_case(rule_evt.trim())
                            && elapsed_min.map(|m| m >= 5).unwrap_or(true)
                    }
                    _ => false,
                };
                checks.push(ok);
            }

            // Condizione meteo aggiuntiva (Fase 25)
            if let Some(cond) = trig
                .weather_condition
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("any"))
            {
                checks.push(weather_matches_condition(weather, cond));
            }

            // Condizione frase vocale aggiuntiva (Fase 25)
            if let Some(phrase) = trig
                .voice_phrase
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
            {
                let ok = clean_voice
                    .as_deref()
                    .map(|v| v.contains(&phrase))
                    .unwrap_or(false);
                checks.push(ok);
            }

            // Nessuna condizione automatica (es. routine manuale): non scatta mai da sola.
            if checks.is_empty() {
                continue;
            }
            let satisfied = if trig.require_all_conditions || checks.len() == 1 {
                checks.into_iter().all(|c| c)
            } else {
                checks.into_iter().any(|c| c)
            };
            if satisfied {
                matched.push(rule);
            }
        }
        matched
    }

    /// Scorciatoia che valuta le routine dovute usando l'ora locale corrente (`Local::now()`).
    pub fn find_due_routines(
        &self,
        store: &MemoriaStore,
        lat: Option<f64>,
        lon: Option<f64>,
        event_kind: Option<&str>,
    ) -> Vec<RoutineRule> {
        self.find_due_routines_at(store, Local::now(), lat, lon, event_kind)
    }

    /// Valuta le routine con trigger domotico (`smarthome_metric`: potenza `W`, temperatura
    /// ambientale `temp_amb`, temperatura chip `temp_disp` o fine ciclo elettrodomestico)
    /// applicando un cooldown minimo di `15 min` anti-spam.
    pub fn find_due_routines_smarthome(
        &self,
        store: &MemoriaStore,
        sh_state: &crate::types::SmartHomeState,
    ) -> Vec<RoutineRule> {
        let now = Local::now();
        self.list_routines(store)
            .into_iter()
            .filter(|rule| {
                if !rule.enabled {
                    return false;
                }
                let elapsed = minutes_since_rfc3339(rule.last_triggered_at.as_deref(), now);
                if elapsed.map(|m| m < 15).unwrap_or(false) {
                    return false;
                }
                evaluate_smarthome_trigger(&rule.trigger, sh_state)
            })
            .collect()
    }

    // ------------------------------------------------------------------------
    // Gestione Modalità Focus & Storico
    // ------------------------------------------------------------------------

    /// Carica il contenitore Focus (sessione attiva + storico) da SQLite.
    fn load_focus_container(&self, store: &MemoriaStore) -> StoredFocusContainer {
        if let Some(raw) = store.get_meta_value(META_FOCUS_STATE_JSON) {
            if let Ok(c) = serde_json::from_str::<StoredFocusContainer>(&raw) {
                return c;
            }
        }
        StoredFocusContainer::default()
    }

    /// Serializza e persiste il contenitore Focus in `kv_meta`.
    fn save_focus_container(
        &self,
        store: &MemoriaStore,
        container: &StoredFocusContainer,
    ) -> AtlasResult<()> {
        let serialized = serde_json::to_string(container)
            .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione Focus: {e}")))?;
        store.set_meta_value(META_FOCUS_STATE_JSON, &serialized)
    }

    /// Sincronizza il timer Focus rispetto a `now`, auto-completandolo se scaduto.
    ///
    /// Quando `ends_at <= now`, sposta la sessione nello storico come `completed = true`,
    /// pota eventuali record oltre `MAX_FOCUS_HISTORY` e persiste immediatamente lo stato.
    /// In caso contrario aggiorna solo `remaining_seconds` in memoria senza scrivere su disco.
    fn sync_focus_container(&self, store: &MemoriaStore, now: DateTime<Local>) -> StoredFocusContainer {
        let mut container = self.load_focus_container(store);
        if container.active_session.active {
            if let Some(ends_raw) = container.active_session.ends_at.clone() {
                if let Ok(ends_dt) = DateTime::parse_from_rfc3339(&ends_raw) {
                    let ends_local = ends_dt.with_timezone(&Local);
                    if ends_local <= now {
                        // Sessione terminata: usa `started_at` se valido, altrimenti `ends_local` come ripiego.
                        let started = container
                            .active_session
                            .started_at
                            .as_deref()
                            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                            .map(|d| d.with_timezone(&Local))
                            .unwrap_or(ends_local);
                        container.history.push(FocusSessionRecord {
                            id: format!("focus_{}", &Uuid::new_v4().to_string()[..8]),
                            date: started.format("%Y-%m-%d").to_string(),
                            hour: started.hour() as u8,
                            mode: container.active_session.mode.clone(),
                            label: container.active_session.label.clone(),
                            planned_minutes: container.active_session.duration_minutes,
                            completed_minutes: container.active_session.duration_minutes.max(1),
                            completed: true,
                        });
                        // Mantiene solo gli ultimi `MAX_FOCUS_HISTORY` record rimuovendo i più vecchi in testa.
                        if container.history.len() > MAX_FOCUS_HISTORY {
                            let excess = container.history.len() - MAX_FOCUS_HISTORY;
                            container.history.drain(0..excess);
                        }
                        container.active_session = FocusSessionState::default();
                        let _ = self.save_focus_container(store, &container);
                    } else {
                        // Timer ancora attivo: ricalcola i secondi residui al volo per la UI.
                        container.active_session.remaining_seconds =
                            (ends_local - now).num_seconds().max(0) as u64;
                    }
                }
            }
        }
        container
    }

    /// Restituisce lo stato corrente del timer Focus aggiornato e auto-completato se scaduto.
    pub fn get_focus_state(&self, store: &MemoriaStore) -> FocusSessionState {
        self.sync_focus_container(store, Local::now()).active_session
    }

    /// Avvia una nuova sessione Focus con modalità, etichetta e durata (`1..=240` min).
    ///
    /// Eventuali sessioni già scadute vengono prima finalizzate da `sync_focus_container`;
    /// una sessione attiva precedente viene sostituita dalla nuova.
    pub fn start_focus_session(
        &self,
        store: &MemoriaStore,
        mode: &str,
        label: &str,
        duration_minutes: u32,
        silence_notifications: bool,
    ) -> AtlasResult<FocusSessionState> {
        let now = Local::now();
        let mut container = self.sync_focus_container(store, now);
        let mins = duration_minutes.clamp(1, 240);
        let clean_mode = if mode.trim().is_empty() {
            "pomodoro".to_string()
        } else {
            mode.trim().to_string()
        };
        let clean_label = if label.trim().is_empty() {
            match clean_mode.as_str() {
                "deep_work" => "Deep Work".to_string(),
                "sprint" => "Sprint Rapido".to_string(),
                _ => "Focus Pomodoro".to_string(),
            }
        } else {
            label.trim().to_string()
        };
        let ends_at = now + Duration::minutes(i64::from(mins));
        container.active_session = FocusSessionState {
            active: true,
            mode: clean_mode,
            label: clean_label,
            started_at: Some(now.to_rfc3339()),
            ends_at: Some(ends_at.to_rfc3339()),
            duration_minutes: mins,
            remaining_seconds: u64::from(mins) * 60,
            silence_notifications,
        };
        self.save_focus_container(store, &container)?;
        Ok(container.active_session)
    }

    /// Arresta o completa anticipatamente la sessione Focus registrandola nello storico settimanale.
    ///
    /// Se `completed = true` accredita almeno 1 minuto anche per chiusure rapide;
    /// azzera sempre la sessione attiva in SQLite.
    pub fn stop_focus_session(
        &self,
        store: &MemoriaStore,
        completed: bool,
    ) -> AtlasResult<FocusSessionState> {
        let now = Local::now();
        let mut container = self.sync_focus_container(store, now);
        if container.active_session.active {
            let started = container
                .active_session
                .started_at
                .as_deref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.with_timezone(&Local))
                .unwrap_or(now);
            let elapsed_min = ((now - started).num_seconds().max(0) / 60) as u32;
            let recorded_min = if completed {
                elapsed_min.max(1)
            } else {
                elapsed_min
            };
            container.history.push(FocusSessionRecord {
                id: format!("focus_{}", &Uuid::new_v4().to_string()[..8]),
                date: started.format("%Y-%m-%d").to_string(),
                hour: started.hour() as u8,
                mode: container.active_session.mode.clone(),
                label: container.active_session.label.clone(),
                planned_minutes: container.active_session.duration_minutes,
                completed_minutes: recorded_min,
                completed,
            });
            if container.history.len() > MAX_FOCUS_HISTORY {
                let excess = container.history.len() - MAX_FOCUS_HISTORY;
                container.history.drain(0..excess);
            }
        }
        container.active_session = FocusSessionState::default();
        self.save_focus_container(store, &container)?;
        Ok(container.active_session)
    }

    /// Inserisce un record Focus nello storico locale (usato da test o migrazioni).
    pub fn append_focus_record(&self, store: &MemoriaStore, record: FocusSessionRecord) -> AtlasResult<()> {
        let mut container = self.load_focus_container(store);
        container.history.push(record);
        if container.history.len() > MAX_FOCUS_HISTORY {
            let excess = container.history.len() - MAX_FOCUS_HISTORY;
            container.history.drain(0..excess);
        }
        self.save_focus_container(store, &container)
    }

    /// Calcola il report settimanale delle sessioni Focus degli ultimi 7 giorni alla data odierna.
    pub fn build_weekly_report(
        &self,
        store: &MemoriaStore,
        top_topics: Vec<String>,
    ) -> WeeklyHabitsReport {
        self.build_weekly_report_at(store, Local::now().date_naive(), top_topics)
    }

    /// Variante deterministica di `build_weekly_report` che accetta una data di riferimento `today`.
    ///
    /// Costruisce una mappa ordinata di esattamente 7 giorni (`today - 6 ..= today`),
    /// calcola la serie consecutiva di giorni attivi (`streak`, partendo da ieri se oggi
    /// non ha ancora sessioni registrate) e individua l'ora più produttiva.
    pub fn build_weekly_report_at(
        &self,
        store: &MemoriaStore,
        today: NaiveDate,
        top_topics: Vec<String>,
    ) -> WeeklyHabitsReport {
        let container = self.sync_focus_container(store, Local::now());
        let start = today - Duration::days(6);

        let mut day_map: BTreeMap<NaiveDate, (u32, usize)> = BTreeMap::new();
        for offset in 0..7 {
            day_map.insert(start + Duration::days(offset), (0, 0));
        }

        let mut sessions_completed = 0usize;
        let mut sessions_total = 0usize;
        let mut total_focus_minutes = 0u32;
        let mut hour_minutes: HashMap<u8, u32> = HashMap::new();
        let mut all_active_dates: HashSet<NaiveDate> = HashSet::new();

        for rec in &container.history {
            if let Ok(rec_date) = NaiveDate::parse_from_str(rec.date.trim(), "%Y-%m-%d") {
                if rec.completed_minutes > 0 || rec.completed {
                    all_active_dates.insert(rec_date);
                }
                if rec_date >= start && rec_date <= today {
                    sessions_total += 1;
                    if rec.completed {
                        sessions_completed += 1;
                    }
                    total_focus_minutes = total_focus_minutes.saturating_add(rec.completed_minutes);
                    if let Some(entry) = day_map.get_mut(&rec_date) {
                        entry.0 = entry.0.saturating_add(rec.completed_minutes);
                        entry.1 += 1;
                    }
                    let hm = hour_minutes.entry(rec.hour).or_insert(0);
                    *hm = hm.saturating_add(rec.completed_minutes.max(1));
                }
            }
        }

        let daily_minutes: Vec<DailyFocusStat> = day_map
            .iter()
            .map(|(d, (mins, sess))| DailyFocusStat {
                date: d.format("%Y-%m-%d").to_string(),
                day_label: weekday_short_it(d.weekday()).to_string(),
                minutes: *mins,
                sessions: *sess,
            })
            .collect();

        let active_days = daily_minutes.iter().filter(|d| d.minutes > 0 || d.sessions > 0).count();

        // Calcola la serie consecutiva: se oggi non risulta ancora attivo, parte da ieri
        // per non azzerare prematuramente la streak durante la giornata in corso.
        let mut streak = 0usize;
        let mut cursor = today;
        if !all_active_dates.contains(&cursor) {
            let yesterday = today - Duration::days(1);
            if all_active_dates.contains(&yesterday) {
                cursor = yesterday;
            }
        }
        while all_active_dates.contains(&cursor) {
            streak += 1;
            cursor -= Duration::days(1);
        }

        let best_hour = hour_minutes
            .into_iter()
            .max_by_key(|(_, mins)| *mins)
            .map(|(h, _)| h);

        let summary_text = if sessions_total == 0 {
            "Nessuna sessione Focus negli ultimi 7 giorni. Avvia un timer da 25 o 50 minuti per costruire la tua serie."
                .to_string()
        } else {
            let peak_hint = best_hour
                .map(|h| format!(" La tua fascia più produttiva è intorno alle {h:02}:00."))
                .unwrap_or_default();
            format!(
                "Negli ultimi 7 giorni hai accumulato {total_focus_minutes} min di Focus ({sessions_completed}/{sessions_total} sessioni completate su {active_days} giorni attivi, serie attuale {streak}g).{peak_hint}"
            )
        };

        WeeklyHabitsReport {
            week_start: start.format("%Y-%m-%d").to_string(),
            week_end: today.format("%Y-%m-%d").to_string(),
            total_focus_minutes,
            sessions_completed,
            sessions_total,
            active_days,
            current_streak_days: streak,
            best_hour,
            daily_minutes,
            top_topics,
            summary_text,
        }
    }

    // ------------------------------------------------------------------------
    // Notifiche Intelligenti & Digest
    // ------------------------------------------------------------------------

    /// Carica la configurazione del filtro notifiche intelligenti (eseguendo seed se assente).
    pub fn get_notif_filter(&self, store: &MemoriaStore) -> NotificationFilterConfig {
        if let Some(raw) = store.get_meta_value(META_NOTIF_FILTER_JSON) {
            if let Ok(mut cfg) = serde_json::from_str::<NotificationFilterConfig>(&raw) {
                if cfg.mode.trim().is_empty() {
                    cfg.mode = "all".to_string();
                }
                return cfg;
            }
        }
        let defaults = default_notif_filter();
        if let Ok(serialized) = serde_json::to_string(&defaults) {
            let _ = store.set_meta_value(META_NOTIF_FILTER_JSON, &serialized);
        }
        defaults
    }

    /// Normalizza e salva la configurazione del filtro notifiche intelligenti in SQLite.
    ///
    /// Limita `mode` ai valori supportati (`all`, `urgent_only`, `focus_shield`),
    /// ripulisce parole chiave in minuscolo e scarta sorgenti silenziate vuote.
    pub fn save_notif_filter(
        &self,
        store: &MemoriaStore,
        mut cfg: NotificationFilterConfig,
    ) -> AtlasResult<NotificationFilterConfig> {
        let mode = cfg.mode.trim().to_lowercase();
        cfg.mode = match mode.as_str() {
            "urgent_only" | "focus_shield" => mode,
            _ => "all".to_string(),
        };
        cfg.urgent_keywords = cfg
            .urgent_keywords
            .into_iter()
            .map(|k| k.trim().to_lowercase())
            .filter(|k| !k.is_empty())
            .collect();
        cfg.muted_sources = cfg
            .muted_sources
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let serialized = serde_json::to_string(&cfg)
            .map_err(|e| AtlasError::Messaggio(format!("Errore salvataggio filtro notifiche: {e}")))?;
        store.set_meta_value(META_NOTIF_FILTER_JSON, &serialized)?;
        Ok(cfg)
    }

    /// Classifica le notifiche separando quelle urgenti e raggruppando il resto in Digest.
    ///
    /// Se una sessione Focus con `silence_notifications` è attiva e `auto_shield_in_focus`
    /// è abilitato, forza la modalità effettiva `focus_shield`. Le sorgenti presenti in
    /// `muted_sources` vengono sempre trattenute nel Digest anche se contengono parole urgenti.
    pub fn build_notification_digest(
        &self,
        store: &MemoriaStore,
        items: &[NotificaSistema],
    ) -> NotificationDigestSummary {
        let cfg = self.get_notif_filter(store);
        let focus = self.get_focus_state(store);

        // Determina la modalità effettiva combinando preferenza salvata e Scudo Focus automatico.
        let effective_mode = if cfg.mode == "focus_shield"
            || (focus.active && focus.silence_notifications && cfg.auto_shield_in_focus)
        {
            "focus_shield".to_string()
        } else {
            cfg.mode.clone()
        };
        let shield_active = effective_mode != "all" || !cfg.muted_sources.is_empty();

        let muted_lower: Vec<String> = cfg
            .muted_sources
            .iter()
            .map(|s| s.to_lowercase())
            .collect();
        let keywords_lower: Vec<String> = cfg
            .urgent_keywords
            .iter()
            .map(|k| k.to_lowercase())
            .collect();

        let mut urgent_items = Vec::new();
        let mut filtered_items = Vec::new();

        for item in items {
            let src_lower = item.sorgente.to_lowercase();
            let msg_lower = item.messaggio.to_lowercase();
            let is_muted = muted_lower.iter().any(|m| src_lower.contains(m));
            // Le sorgenti silenziate prevalgono su urgenza e livello "error".
            let is_urgent = !is_muted
                && (item.livello == "error"
                    || keywords_lower
                        .iter()
                        .any(|kw| msg_lower.contains(kw) || src_lower.contains(kw)));

            let allow_direct = match effective_mode.as_str() {
                "all" => !is_muted,
                "urgent_only" | "focus_shield" => is_urgent,
                _ => !is_muted,
            };

            if allow_direct {
                urgent_items.push(item.clone());
            } else {
                filtered_items.push(item.clone());
            }
        }

        // Aggrega le notifiche filtrate per sorgente mantenendo l'ultima occorrenza incontrata.
        let mut groups_map: BTreeMap<String, NotificationDigestGroup> = BTreeMap::new();
        for f in &filtered_items {
            let entry = groups_map
                .entry(f.sorgente.clone())
                .or_insert_with(|| NotificationDigestGroup {
                    source: f.sorgente.clone(),
                    count: 0,
                    latest_ora: f.ora.clone(),
                    latest_message: f.messaggio.clone(),
                    level: f.livello.clone(),
                });
            entry.count += 1;
        }
        let mut digest_groups: Vec<NotificationDigestGroup> = if cfg.digest_enabled {
            groups_map.into_values().collect()
        } else {
            Vec::new()
        };
        // Ordina i gruppi dal più rumoroso al meno rumoroso.
        digest_groups.sort_by_key(|g| std::cmp::Reverse(g.count));

        NotificationDigestSummary {
            effective_mode,
            shield_active,
            urgent_count: urgent_items.len(),
            filtered_count: filtered_items.len(),
            urgent_items,
            digest_groups,
        }
    }
}

// ============================================================================
// 4. Unit Test Offline
// ============================================================================

/// Valuta una condizione domotica (`power_gt`, `temp_amb_gt`, `temp_amb_lt`, `temp_disp_gt`,
/// `cycle_done`) sullo stato attuale della casa smart (Fase 38).
pub fn evaluate_smarthome_trigger(
    trig: &crate::types::RoutineTrigger,
    state: &crate::types::SmartHomeState,
) -> bool {
    let Some(metric) = trig
        .smarthome_metric
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
    else {
        return false;
    };
    let target_id = trig
        .smarthome_device_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let threshold = trig.smarthome_threshold.unwrap_or(0.0);

    match metric.to_ascii_lowercase().as_str() {
        "power_gt" => {
            if let Some(id) = target_id {
                state
                    .devices
                    .iter()
                    .find(|d| d.id == id)
                    .and_then(|d| d.power_watts)
                    .is_some_and(|w| w > threshold)
            } else {
                let total: f64 = state
                    .devices
                    .iter()
                    .filter_map(|d| d.power_watts)
                    .filter(|w| w.is_finite() && *w >= 0.0)
                    .sum();
                total > threshold
            }
        }
        "temp_amb_gt" => state
            .devices
            .iter()
            .filter(|d| target_id.is_none_or(|id| d.id == id))
            .filter_map(|d| d.temperature)
            .any(|t| t > threshold),
        "temp_amb_lt" => state
            .devices
            .iter()
            .filter(|d| target_id.is_none_or(|id| d.id == id))
            .filter_map(|d| d.temperature)
            .any(|t| t < threshold),
        "temp_disp_gt" => state
            .devices
            .iter()
            .filter(|d| target_id.is_none_or(|id| d.id == id))
            .filter_map(|d| d.device_temperature)
            .any(|t| t > threshold),
        "cycle_done" => {
            let alert_hit = state.energy.active_alerts.iter().any(|a| {
                a.id.starts_with("lg_done_")
                    && target_id.is_none_or(|id| a.id.ends_with(id))
            });
            let dev_hit = state
                .devices
                .iter()
                .filter(|d| target_id.is_none_or(|id| d.id == id))
                .any(|d| d.protocol == "lg_thinq" && d.state == "done");
            alert_hit || dev_hit
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::fs;
    use std::path::PathBuf;

    fn temp_routines_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_routines_test_{}", Uuid::new_v4()))
    }

    #[test]
    fn test_haversine_e_valutazione_routine_orario_geofence() {
        let dir = temp_routines_dir();
        let store = MemoriaStore::new(&dir);
        let svc = RoutinesFocusService::new();

        // Seed iniziale 3 routine
        let seeded = svc.list_routines(&store);
        assert!(seeded.len() >= 3);
        assert!(seeded.iter().any(|r| r.id == "work_mode"));

        // Distanza nulla e ~111m per 0.001 gradi di latitudine
        assert!(haversine_meters(38.1157, 13.3615, 38.1157, 13.3615) < 0.1);
        let d_palermo = haversine_meters(38.1157, 13.3615, 38.1167, 13.3615);
        assert!(d_palermo > 90.0 && d_palermo < 130.0);

        // Aggiunge routine geofence Ufficio + routine schedule 09:00
        svc.upsert_routine(
            &store,
            RoutineRule {
                id: "geo_ufficio".to_string(),
                name: "Arrivo in Ufficio".to_string(),
                description: "Geofence test".to_string(),
                enabled: true,
                trigger: RoutineTrigger {
                    kind: "geofence".to_string(),
                    geo_label: Some("Ufficio".to_string()),
                    geo_lat: Some(38.1157),
                    geo_lon: Some(13.3615),
                    geo_radius_m: Some(250),
                    ..Default::default()
                },
                actions: vec![],
                ..Default::default()
            },
        )
        .unwrap();

        // Mercoledì 09:01 con coordinate entro 111m
        let wed_0901 = Local
            .from_local_datetime(
                &NaiveDate::from_ymd_opt(2026, 12, 9)
                    .unwrap()
                    .and_hms_opt(9, 1, 0)
                    .unwrap(),
            )
            .single()
            .unwrap();

        let due = svc.find_due_routines_at(&store, wed_0901, Some(38.1167), Some(13.3615), None);
        assert!(due.iter().any(|r| r.id == "work_mode"));
        assert!(due.iter().any(|r| r.id == "geo_ufficio"));

        // Segna eseguita e verifica cooldown anti-duplicazione
        svc.mark_routine_triggered(&store, "geo_ufficio").unwrap();
        let after = svc.list_routines(&store);
        let geo = after.iter().find(|r| r.id == "geo_ufficio").unwrap();
        assert_eq!(geo.run_count, 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ciclo_vita_focus_e_report_settimanale() {
        let dir = temp_routines_dir();
        let store = MemoriaStore::new(&dir);
        let svc = RoutinesFocusService::new();

        let started = svc
            .start_focus_session(&store, "deep_work", "Architettura", 50, true)
            .unwrap();
        assert!(started.active);
        assert!(started.silence_notifications);
        assert_eq!(started.duration_minutes, 50);

        let stopped = svc.stop_focus_session(&store, true).unwrap();
        assert!(!stopped.active);

        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        svc.append_focus_record(
            &store,
            FocusSessionRecord {
                id: "f_prev1".to_string(),
                date: "2026-12-13".to_string(),
                hour: 10,
                mode: "pomodoro".to_string(),
                label: "Code Review".to_string(),
                planned_minutes: 25,
                completed_minutes: 25,
                completed: true,
            },
        )
        .unwrap();
        svc.append_focus_record(
            &store,
            FocusSessionRecord {
                id: "f_prev2".to_string(),
                date: "2026-12-14".to_string(),
                hour: 10,
                mode: "deep_work".to_string(),
                label: "Implementazione".to_string(),
                planned_minutes: 50,
                completed_minutes: 50,
                completed: true,
            },
        )
        .unwrap();

        let report = svc.build_weekly_report_at(&store, today, vec!["rust".to_string()]);
        assert!(report.total_focus_minutes >= 75);
        assert_eq!(report.daily_minutes.len(), 7);
        assert!(report.current_streak_days >= 2);
        assert_eq!(report.best_hour, Some(10));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_filtro_notifiche_intelligenti_e_digest() {
        let dir = temp_routines_dir();
        let store = MemoriaStore::new(&dir);
        let svc = RoutinesFocusService::new();

        // Attiva Focus con silenzia_notifications -> scudo automatico
        svc.start_focus_session(&store, "pomodoro", "Sprint", 25, true)
            .unwrap();

        let items = vec![
            NotificaSistema {
                id: 1,
                livello: "error".to_string(),
                sorgente: "Sync Cloud".to_string(),
                messaggio: "Errore autenticazione scaduta".to_string(),
                timestamp: 100,
                ora: "10:00:00".to_string(),
            },
            NotificaSistema {
                id: 2,
                livello: "warning".to_string(),
                sorgente: "Meteo".to_string(),
                messaggio: "Aggiornamento previsioni completato".to_string(),
                timestamp: 90,
                ora: "09:58:00".to_string(),
            },
            NotificaSistema {
                id: 3,
                livello: "warning".to_string(),
                sorgente: "Meteo".to_string(),
                messaggio: "Nuovo bollettino vento".to_string(),
                timestamp: 80,
                ora: "09:50:00".to_string(),
            },
        ];

        let digest = svc.build_notification_digest(&store, &items);
        assert!(digest.shield_active);
        assert_eq!(digest.effective_mode, "focus_shield");
        assert_eq!(digest.urgent_count, 1);
        assert_eq!(digest.filtered_count, 2);
        assert_eq!(digest.digest_groups.len(), 1);
        assert_eq!(digest.digest_groups[0].source, "Meteo");
        assert_eq!(digest.digest_groups[0].count, 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_trigger_multi_condizione_meteo_e_voce() {
        let dir = temp_routines_dir();
        let store = MemoriaStore::new(&dir);
        let svc = RoutinesFocusService::new();

        let rain_weather = WeatherData {
            citta: "Palermo".to_string(),
            temp_c: ValoreMetrico::Intero(11),
            feels_like_c: ValoreMetrico::Intero(10),
            humidity: ValoreMetrico::Intero(82),
            wind_kmph: ValoreMetrico::Intero(18),
            desc: "Pioggia leggera".to_string(),
            weather_code: Some("61".to_string()),
            gps: false,
            manual: Some(true),
            sunrise: None,
            sunset: None,
            forecast: vec![],
            air_quality: None,
            ok: true,
            cached: false,
            cached_at: None,
        };
        assert!(weather_matches_condition(Some(&rain_weather), "rain"));
        assert!(weather_matches_condition(Some(&rain_weather), "cold"));
        assert!(!weather_matches_condition(Some(&rain_weather), "clear"));
        assert!(!weather_matches_condition(Some(&rain_weather), "hot"));

        let now = Local::now();
        let hhmm = format!("{:02}:{:02}", now.time().hour(), now.time().minute());
        svc.upsert_routine(
            &store,
            RoutineRule {
                id: "rain_morning".to_string(),
                name: "Mattina Piovosa".to_string(),
                description: "Test AND meteo + orario + voce".to_string(),
                enabled: true,
                trigger: RoutineTrigger {
                    kind: "schedule".to_string(),
                    time_hhmm: Some(hhmm),
                    days_of_week: vec![],
                    weather_condition: Some("rain".to_string()),
                    voice_phrase: Some("esco".to_string()),
                    require_all_conditions: true,
                    ..Default::default()
                },
                actions: vec![RoutineAction {
                    kind: "chat_prompt".to_string(),
                    target: "Ricordami l'ombrello".to_string(),
                    value: None,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        let miss = svc.find_due_routines_multi(
            &store,
            now,
            None,
            None,
            None,
            Some(&rain_weather),
            Some("ciao"),
        );
        assert!(miss.iter().all(|r| r.id != "rain_morning"));

        let hit = svc.find_due_routines_multi(
            &store,
            now,
            None,
            None,
            None,
            Some(&rain_weather),
            Some("Atlas, esco di casa"),
        );
        assert!(hit.iter().any(|r| r.id == "rain_morning"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_routine_trigger_domotica_energia_e_temperatura() {
        let state = crate::types::SmartHomeState {
            devices: vec![
                crate::types::SmartHomeDevice {
                    id: "sh_forno".into(),
                    name: "Forno".into(),
                    power_watts: Some(2650.0),
                    temperature: Some(21.0),
                    device_temperature: Some(78.5),
                    ..Default::default()
                },
                crate::types::SmartHomeDevice {
                    id: "conn_lg_thinq_w1".into(),
                    name: "Lavatrice".into(),
                    protocol: "lg_thinq".into(),
                    state: "done".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let p_trig = crate::types::RoutineTrigger {
            smarthome_metric: Some("power_gt".into()),
            smarthome_threshold: Some(2500.0),
            ..Default::default()
        };
        assert!(evaluate_smarthome_trigger(&p_trig, &state));

        let td_trig = crate::types::RoutineTrigger {
            smarthome_metric: Some("temp_disp_gt".into()),
            smarthome_threshold: Some(75.0),
            ..Default::default()
        };
        assert!(evaluate_smarthome_trigger(&td_trig, &state));

        let cyc_trig = crate::types::RoutineTrigger {
            smarthome_metric: Some("cycle_done".into()),
            smarthome_device_id: Some("conn_lg_thinq_w1".into()),
            ..Default::default()
        };
        assert!(evaluate_smarthome_trigger(&cyc_trig, &state));

        let ta_miss = crate::types::RoutineTrigger {
            smarthome_metric: Some("temp_amb_gt".into()),
            smarthome_threshold: Some(30.0),
            ..Default::default()
        };
        assert!(!evaluate_smarthome_trigger(&ta_miss, &state));
    }
}
