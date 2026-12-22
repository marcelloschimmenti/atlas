//! ATLAS Core — Registro Notifiche e Stato Salute del Sistema
//!
//! ## Ruolo del modulo
//! Mantiene il registro centrale in memoria delle notifiche di sistema (`warning` ed `error`)
//! generate dai vari sottosistemi di ATLAS (AI, Meteo, Cloud Sync, Rete, Domotica, ecc.) e
//! sintetizza lo stato globale di salute del backend (`"ok"`, `"warning"`, `"error"`).
//!
//! ## Architettura e flusso dati
//! 1. **Ring-buffer thread-safe:** le notifiche vengono memorizzate in `Vec<NotificaSistema>`
//!    protetto da `std::sync::Mutex`, con inserimento in testa (ordine cronologico inverso)
//!    e troncamento automatico a `MAX_NOTIFICHE` (60 voci).
//! 2. **Deduplicazione ravvicinata:** eventi identici (stesso livello, sorgente e messaggio
//!    normalizzato) ricevuti entro 5 secondi aggiornano timestamp/orario e risalgono in cima
//!    invece di creare duplicati rumorosi.
//! 3. **Notifica sintetica chiavi API offline:** oltre agli eventi registrati esplicitamente,
//!    `ottieni()` calcola in tempo reale se i provider AI risultano offline (nessuna chiave
//!    salvata oppure ultima verifica fallita) e inietta una voce sintetica con `id: 0` finché
//!    l'utente non la ignora (`offline_dismissed`) o non torna online / modifica le chiavi.
//!
//! ## Dipendenze rilevanti
//! - `chrono::Local`: calcolo timestamp epoch in millisecondi e formattazione `HH:MM:SS`.
//! - `crate::types`: `NotificaSistema`, `ConteggioNotifiche`, `NotifichePayload`,
//!   `MSG_CHIAVI_API_OFFLINE`.
//!
//! ## Vincoli di concorrenza e piattaforma
//! - Modulo 100% puro Rust, indipendente dalla piattaforma (Desktop, Android/Fire TV, iOS, FFI).
//! - Ogni acquisizione del `Mutex` gestisce il caso di `PoisonError` tramite `into_inner()` per
//!   evitare panici a cascata in caso di errore in un altro thread.

use crate::types::{ConteggioNotifiche, NotificaSistema, NotifichePayload, MSG_CHIAVI_API_OFFLINE};
use chrono::Local;
use std::sync::Mutex;

// ============================================================================
// 1. Costanti e Stato Interno del Registro Notifiche
// ============================================================================

/// Numero massimo di notifiche storiche trattenute nel ring-buffer in memoria.
/// Oltre questa soglia le voci più vecchie vengono scartate automaticamente.
const MAX_NOTIFICHE: usize = 60;

// Finestra temporale (in millisecondi) entro cui due notifiche identiche
// vengono fuse in una sola voce aggiornando orario e posizione (valore inline: 5000 ms).

/// Stato mutabile interno protetto da `Mutex` per garantire accesso sicuro da più task async/thread.
struct StatoNotifiche {
    /// Elenco ordinato delle notifiche registrate (le più recenti in testa).
    items: Vec<NotificaSistema>,
    /// Contatore monotonico usato per assegnare identificativi univoci (> 0) alle notifiche reali.
    /// L'id `0` è riservato alla notifica sintetica di chiavi API offline.
    seq: u64,
    /// Indica se è già stata completata almeno una verifica effettiva di connettività AI.
    ai_online_verificato: bool,
    /// Risultato dell'ultima verifica di connettività AI (`true` = almeno un provider raggiungibile).
    ultimo_ai_online: bool,
    /// Se `true`, l'utente ha svuotato/nascosto manualmente l'avviso sintetico di chiavi offline.
    offline_dismissed: bool,
    /// Timestamp epoch (ms) dell'ultima transizione verso lo stato offline AI.
    offline_ts: i64,
    /// Stringa oraria leggibile (`HH:MM:SS`) associata a `offline_ts`.
    offline_ora: String,
}

/// Facciata thread-safe del registro notifiche condivisa tra `AtlasCore` e tutti i servizi di dominio.
///
/// Viene tipicamente incapsulata in `Arc<RegistroNotifiche>` così da consentire a moduli
/// asincroni (meteo, modelli AI, rete, domotica) di segnalare errori e avvisi senza bloccare la UI.
pub struct RegistroNotifiche {
    /// Stato interno sincronizzato via mutex standard (sezioni critiche molto brevi, senza `await`).
    inner: Mutex<StatoNotifiche>,
}

// ============================================================================
// 2. Helper Puri di Formattazione Temporale
// ============================================================================

/// Restituisce l'istante locale corrente come timestamp Unix in millisecondi.
///
/// Usato sia per l'ordinamento cronologico delle notifiche sia per valutare la finestra
/// di deduplicazione di 5 secondi (`5000 ms`).
fn now_millis() -> i64 {
    Local::now().timestamp_millis()
}

/// Formatta l'orario locale corrente nel formato compatto `HH:MM:SS` per la visualizzazione UI.
fn now_hh_mm_ss() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

// ============================================================================
// 3. Logica Pubblica di RegistroNotifiche
// ============================================================================

impl RegistroNotifiche {
    /// Inizializza un registro notifiche vuoto e thread-safe.
    ///
    /// Lo stato AI parte come non ancora verificato (`ai_online_verificato = false`),
    /// così da non forzare falsi positivi prima del primo check effettivo quando una chiave è presente.
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(StatoNotifiche {
                items: Vec::new(),
                seq: 0,
                ai_online_verificato: false,
                ultimo_ai_online: false,
                offline_dismissed: false,
                offline_ts: now_millis(),
                offline_ora: now_hh_mm_ss(),
            }),
        }
    }

    /// Registra un avviso (`"warning"`) o un errore (`"error"`) deduplicando messaggi identici entro 5 secondi.
    ///
    /// # Parametri
    /// - `livello`: severità attesa (`"warning"` o `"error"`).
    /// - `sorgente`: nome del sottosistema mittente (es. `"Meteo"`, `"AI Chat"`); se vuoto diventa `"Sistema"`.
    /// - `messaggio`: testo descrittivo dell'evento, normalizzato sugli spazi e troncato a 360 caratteri.
    ///
    /// # Effetti collaterali
    /// Aggiorna il ring-buffer in memoria e, in caso di superamento di `MAX_NOTIFICHE`, elimina le voci più vecchie.
    pub fn registra(&self, livello: &str, sorgente: &str, messaggio: &str) {
        // Normalizza spazi multipli, tab e newline in singoli spazi e limita la lunghezza
        // per evitare che log o traceback lunghi saturino la UI del centro notifiche.
        let pulito: String = messaggio
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(360)
            .collect();
        // Ignora silenziosamente messaggi vuoti o composti solo da spazi bianchi.
        if pulito.is_empty() {
            return;
        }

        let ora_ms = now_millis();
        let ora_str = now_hh_mm_ss();
        // Assicura una sorgente sempre leggibile nei raggruppamenti e nei filtri UI.
        let src = if sorgente.trim().is_empty() {
            "Sistema".to_string()
        } else {
            sorgente.trim().to_string()
        };

        // Recupera il lock anche se un thread precedente ha avuto un panic (poison recovery),
        // preservando la disponibilità del sistema di logging in-app.
        let mut st = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        // Deduplicazione temporale: se nei precedenti 5 secondi è già arrivato lo stesso identico
        // evento (stesso livello, sorgente e testo normalizzato), non duplica la riga ma la
        // sposta in cima aggiornandone timestamp e orario di visualizzazione.
        if let Some(pos) = st.items.iter().position(|n| {
            n.livello == livello && n.sorgente == src && n.messaggio == pulito && ora_ms - n.timestamp < 5000
        }) {
            let mut existing = st.items.remove(pos);
            existing.timestamp = ora_ms;
            existing.ora = ora_str;
            st.items.insert(0, existing);
            return;
        }

        // Genera un nuovo id progressivo e inserisce la notifica in testa alla lista.
        st.seq += 1;
        let id = st.seq;
        st.items.insert(
            0,
            NotificaSistema {
                id,
                livello: livello.to_string(),
                sorgente: src,
                messaggio: pulito,
                timestamp: ora_ms,
                ora: ora_str,
            },
        );
        // Applica il limite del ring-buffer rimuovendo le notifiche più datate in coda.
        if st.items.len() > MAX_NOTIFICHE {
            st.items.truncate(MAX_NOTIFICHE);
        }
    }

    /// Aggiorna lo stato di connettività AI al termine di una sincronizzazione dei provider.
    ///
    /// - Al passaggio **online → offline** (o alla prima verifica negativa), azzera `offline_dismissed`
    ///   e aggiorna il timestamp dell'avviso affinché l'utente venga riavvisato.
    /// - Al ritorno **online**, resetta `offline_dismissed` così da essere pronti a future cadute.
    pub fn aggiorna_stato_ai(&self, ai_online: bool) {
        let mut st = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if !ai_online && (!st.ai_online_verificato || st.ultimo_ai_online) {
            st.offline_dismissed = false;
            st.offline_ts = now_millis();
            st.offline_ora = now_hh_mm_ss();
        } else if ai_online {
            st.offline_dismissed = false;
        }
        st.ai_online_verificato = true;
        st.ultimo_ai_online = ai_online;
    }

    /// Azzera il flag di verifica AI per forzare un nuovo controllo dopo modifica o import chiavi.
    ///
    /// Viene invocato da `AtlasCore::save_settings`, `AtlasCore::import_backup` e dopo il sync cloud
    /// quando vengono importate nuove credenziali.
    pub fn reset_stato_ai(&self) {
        let mut st = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        st.ai_online_verificato = false;
        st.ultimo_ai_online = false;
        st.offline_dismissed = false;
    }

    /// Restituisce l'elenco ordinato delle notifiche insieme ai contatori e al livello globale.
    ///
    /// # Parametri
    /// - `has_any_key`: `true` se almeno una chiave API provider è presente nello store locale.
    ///
    /// # Valore restituito
    /// `NotifichePayload` contenente le voci ordinate (più recenti prima), il conteggio
    /// di `error`/`warning`/`total` e la severità aggregata (`"error"`, `"warning"` o `"ok"`).
    pub fn ottieni(&self, has_any_key: bool) -> NotifichePayload {
        let st = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        // L'AI è considerata offline se non esiste alcuna chiave configurata oppure se
        // l'ultimo check eseguito ha dato esito negativo.
        let api_keys_offline = !has_any_key || (st.ai_online_verificato && !st.ultimo_ai_online);
        let mut items = st.items.clone();

        // Inietta la notifica sintetica `id: 0` finché l'utente non la chiude con `pulisci()`.
        if api_keys_offline && !st.offline_dismissed {
            items.push(NotificaSistema {
                id: 0,
                livello: "error".to_string(),
                sorgente: "Chiavi API".to_string(),
                messaggio: MSG_CHIAVI_API_OFFLINE.to_string(),
                timestamp: st.offline_ts,
                ora: if st.offline_ora.is_empty() {
                    now_hh_mm_ss()
                } else {
                    st.offline_ora.clone()
                },
            });
            // Riordina per timestamp decrescente; a parità di millisecondo usa l'id decrescente
            // come spareggio deterministico (le notifiche reali hanno id > 0).
            items.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then_with(|| b.id.cmp(&a.id)));
        }

        // Conta separatamente errori e avvisi presenti nell'elenco finale visibile.
        let mut error_count = 0usize;
        let mut warning_count = 0usize;
        for item in &items {
            if item.livello == "error" {
                error_count += 1;
            } else if item.livello == "warning" {
                warning_count += 1;
            }
        }

        // Determina la severità complessiva: mantiene `"error"` anche se l'avviso offline
        // è stato nascosto dall'utente, così gli indicatori di stato restano coerenti.
        let level = if error_count > 0 || api_keys_offline {
            "error"
        } else if warning_count > 0 {
            "warning"
        } else {
            "ok"
        };

        NotifichePayload {
            items,
            counts: ConteggioNotifiche {
                error: error_count,
                warning: warning_count,
                total: error_count + warning_count,
            },
            level: level.to_string(),
        }
    }

    /// Svuota le notifiche visibili marcando come letto l'eventuale avviso di chiavi offline.
    ///
    /// Restituisce lo snapshot aggiornato calcolato tramite `ottieni(has_any_key)`.
    pub fn pulisci(&self, has_any_key: bool) -> NotifichePayload {
        // Blocco delimitato per rilasciare il mutex prima della chiamata a `self.ottieni()`,
        // evitando deadlock sullo stesso thread.
        {
            let mut st = match self.inner.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            st.items.clear();
            st.offline_dismissed = true;
        }
        self.ottieni(has_any_key)
    }
}

impl Default for RegistroNotifiche {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// 4. Unit Test del Registro Notifiche
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifica l'intero ciclo di vita: stato offline senza chiavi, ritorno online,
    /// deduplicazione per testo normalizzato, ordinamento decrescente e pulizia finale.
    #[test]
    fn test_registrazione_dedup_e_offline() {
        let reg = RegistroNotifiche::new();

        // Senza chiavi compare avviso offline Chiavi API
        let offline = reg.ottieni(false);
        assert_eq!(offline.level, "error");
        assert!(offline
            .items
            .iter()
            .any(|n| n.messaggio == MSG_CHIAVI_API_OFFLINE));

        // Stato online con nessun warning/error -> livello ok
        reg.aggiorna_stato_ai(true);
        let ok_res = reg.ottieni(true);
        assert_eq!(ok_res.level, "ok");
        assert_eq!(ok_res.counts.total, 0);

        // Deduplicazione messaggi identici ravvicinati + ordine più recente in testa
        reg.registra("warning", "Meteo", "Servizio lento");
        reg.registra("warning", "Meteo", "Servizio   lento");
        reg.registra("error", "AI Chat", "Quota esaurita");
        let list = reg.ottieni(true);
        assert_eq!(list.counts.error, 1);
        assert_eq!(list.counts.warning, 1);
        assert_eq!(list.items[0].messaggio, "Quota esaurita");
        assert_eq!(list.level, "error");

        // Pulizia notifiche
        let cleared = reg.pulisci(true);
        assert_eq!(cleared.counts.total, 0);
        assert_eq!(cleared.level, "ok");
    }
}
