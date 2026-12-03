//! ATLAS Core - Registro Notifiche e Stato Salute Sistema
//!
//! Gestisce il ring-buffer delle notifiche (`warning` / `error`) con
//! deduplicazione ravvicinata e segnalazione offline chiavi API.

use crate::types::{ConteggioNotifiche, NotificaSistema, NotifichePayload, MSG_CHIAVI_API_OFFLINE};
use chrono::Local;
use std::sync::Mutex;

// ============================================================================
// 1. Costanti & Stato Registro Notifiche
// ============================================================================

const MAX_NOTIFICHE: usize = 60;

struct StatoNotifiche {
    items: Vec<NotificaSistema>,
    seq: u64,
    ai_online_verificato: bool,
    ultimo_ai_online: bool,
    offline_dismissed: bool,
    offline_ts: i64,
    offline_ora: String,
}

pub struct RegistroNotifiche {
    inner: Mutex<StatoNotifiche>,
}

// ============================================================================
// 2. Helper Formattazione Orario
// ============================================================================

fn now_millis() -> i64 {
    Local::now().timestamp_millis()
}

fn now_hh_mm_ss() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

// ============================================================================
// 3. Logica Pubblica RegistroNotifiche
// ============================================================================

impl RegistroNotifiche {
    /** Inizializza un registro notifiche vuoto thread-safe. */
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

    /** Registra un avviso (`warning`) o errore (`error`) deduplicando messaggi identici entro 5 secondi. */
    pub fn registra(&self, livello: &str, sorgente: &str, messaggio: &str) {
        let pulito: String = messaggio
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(360)
            .collect();
        if pulito.is_empty() {
            return;
        }

        let ora_ms = now_millis();
        let ora_str = now_hh_mm_ss();
        let src = if sorgente.trim().is_empty() {
            "Sistema".to_string()
        } else {
            sorgente.trim().to_string()
        };

        let mut st = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        if let Some(pos) = st.items.iter().position(|n| {
            n.livello == livello && n.sorgente == src && n.messaggio == pulito && ora_ms - n.timestamp < 5000
        }) {
            let mut existing = st.items.remove(pos);
            existing.timestamp = ora_ms;
            existing.ora = ora_str;
            st.items.insert(0, existing);
            return;
        }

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
        if st.items.len() > MAX_NOTIFICHE {
            st.items.truncate(MAX_NOTIFICHE);
        }
    }

    /** Aggiorna lo stato di connettivita' AI al termine di una sincronizzazione provider. */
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

    /** Azzera la flag di verifica per forzare un nuovo controllo dopo modifica chiavi. */
    pub fn reset_stato_ai(&self) {
        let mut st = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        st.ai_online_verificato = false;
        st.ultimo_ai_online = false;
        st.offline_dismissed = false;
    }

    /** Restituisce l'elenco ordinato delle notifiche insieme ai contatori globali. */
    pub fn ottieni(&self, has_any_key: bool) -> NotifichePayload {
        let st = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        let api_keys_offline = !has_any_key || (st.ai_online_verificato && !st.ultimo_ai_online);
        let mut items = st.items.clone();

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
            items.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then_with(|| b.id.cmp(&a.id)));
        }

        let mut error_count = 0usize;
        let mut warning_count = 0usize;
        for item in &items {
            if item.livello == "error" {
                error_count += 1;
            } else if item.livello == "warning" {
                warning_count += 1;
            }
        }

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

    /** Svuota le notifiche visibili marcando come letto l'eventuale avviso chiavi mancanti. */
    pub fn pulisci(&self, has_any_key: bool) -> NotifichePayload {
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
// 4. Unit Test Registro Notifiche
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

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
