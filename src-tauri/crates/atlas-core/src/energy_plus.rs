//! ATLAS Core — Energia 2.0: Fasce ARERA F1/F2/F3 Offline, Fotovoltaico & Trifase (Fase 44)
//!
//! ## Ruolo del modulo
//! Fornisce strumenti **100% gratuiti e offline** per valutare il costo reale della
//! corrente domestica italiana e integrare inverter solari / misuratori trifase locali:
//! - **Fasce orarie ARERA (`F1`, `F2`, `F3`)** con festività nazionali italiane fisse
//!   e consigli automatici per elettrodomestici (es. lavatrice/lavastoviglie LG ThinQ).
//! - **Parser locale `Fronius Solar API v1`** (`GetPowerFlowRealtimeData.fcgi`).
//! - **Parser locale trifase `Shelly Pro 3EM / EM`** (`em:0` / `emdata:0` RPC Gen2/Gen3).

use crate::storage::MemoriaStore;
use crate::types::{AtlasError, AtlasResult};
use chrono::{DateTime, Datelike, Local, Timelike, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Chiave `kv_meta` per gli endpoint LAN opzionali Fronius Solar / Shelly Pro 3EM.
const META_ENERGY_LAN_KEY: &str = "energy_lan_endpoints_v1";

/// Endpoint LAN salvati per polling automatico fotovoltaico e misuratore trifase.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct EnergyLanEndpoints {
    pub fronius_url: String,
    pub shelly_3em_url: String,
}

/// Legge da `kv_meta` gli endpoint LAN salvati per Fronius e Shelly Pro 3EM.
pub fn get_energy_lan_endpoints(store: &MemoriaStore) -> EnergyLanEndpoints {
    store
        .get_meta_value(META_ENERGY_LAN_KEY)
        .and_then(|raw| serde_json::from_str::<EnergyLanEndpoints>(&raw).ok())
        .unwrap_or_default()
}

/// Salva in `kv_meta` gli endpoint LAN validati per Fronius e Shelly Pro 3EM.
pub fn save_energy_lan_endpoints(
    store: &MemoriaStore,
    input: EnergyLanEndpoints,
) -> AtlasResult<EnergyLanEndpoints> {
    let check = |raw: &str| -> AtlasResult<String> {
        let t = raw.trim().trim_end_matches('/');
        if t.is_empty() {
            return Ok(String::new());
        }
        if (!t.starts_with("http://") && !t.starts_with("https://"))
            || t.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(AtlasError::Messaggio(
                "Endpoint energia LAN non valido: usa http:// o https:// senza spazi.".to_string(),
            ));
        }
        Ok(t.to_string())
    };
    let clean = EnergyLanEndpoints {
        fronius_url: check(&input.fronius_url)?,
        shelly_3em_url: check(&input.shelly_3em_url)?,
    };
    let raw = serde_json::to_string(&clean)
        .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione endpoint energia: {e}")))?;
    store.set_meta_value(META_ENERGY_LAN_KEY, &raw)?;
    Ok(clean)
}

// ============================================================================
// 1. Tipi Pubblici Energia 2.0
// ============================================================================

/// Informazioni sulla fascia oraria elettrica ARERA attiva in un determinato istante.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AreraBandInfo {
    /// Codice fascia (`"F1"`, `"F2"`, `"F3"`).
    pub band: String,
    /// Descrizione sintetica leggibile in italiano.
    pub label: String,
    /// Consiglio pratico per elettrodomestici ad alto assorbimento.
    pub appliance_tip: String,
}

/// Telemetria istantanea di un inverter fotovoltaico locale (es. Fronius Solar API v1).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SolarPowerFlow {
    pub pv_watts: f64,
    pub grid_watts: f64,
    pub load_watts: f64,
    pub battery_soc_pct: Option<f64>,
    pub self_consumption_pct: Option<f64>,
}

/// Telemetria trifase estratta da un misuratore locale Shelly Pro 3EM / EM (`EM.GetStatus`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ThreePhaseMeterReading {
    pub total_act_power_w: f64,
    pub total_energy_wh: Option<f64>,
    pub phase_powers_w: [f64; 3],
}

// ============================================================================
// 2. Calcolo Offline Fasce Luce ARERA (F1 / F2 / F3)
// ============================================================================

/// Restituisce `true` se la coppia `(mese, giorno)` corrisponde a una festività nazionale italiana fissa.
pub fn is_italian_fixed_holiday(month: u32, day: u32) -> bool {
    matches!(
        (month, day),
        (1, 1)    // Capodanno
            | (1, 6)  // Epifania
            | (4, 25) // Liberazione
            | (5, 1)  // Festa dei Lavoratori
            | (6, 2)  // Festa della Repubblica
            | (8, 15) // Ferragosto
            | (11, 1) // Ognissanti
            | (12, 8) // Immacolata
            | (12, 25) // Natale
            | (12, 26) // Santo Stefano
    )
}

/// Calcola la fascia oraria ARERA (`F1`, `F2`, `F3`) per data e ora locali indicate.
///
/// Regole ufficiali ARERA (Italia):
/// - **Domenica e festivi:** `F3` tutto il giorno.
/// - **Sabato:** `F2` 07:00–22:59, `F3` 23:00–06:59.
/// - **Lunedì–Venerdì:** `F1` 08:00–18:59, `F2` 07:00–07:59 e 19:00–22:59, `F3` 23:00–06:59.
pub fn arera_band_for(month: u32, day: u32, weekday: Weekday, hour: u32) -> AreraBandInfo {
    let band = if weekday == Weekday::Sun || is_italian_fixed_holiday(month, day) {
        "F3"
    } else if weekday == Weekday::Sat {
        if (7..23).contains(&hour) { "F2" } else { "F3" }
    } else if (8..19).contains(&hour) {
        "F1"
    } else if hour == 7 || (19..23).contains(&hour) {
        "F2"
    } else {
        "F3"
    };

    let (label, appliance_tip) = match band {
        "F1" => (
            "Ore di punta (F1)",
            "Fascia più cara: rimanda lavatrice/lavastoviglie dopo le 19:00 (F2) o le 23:00 (F3).",
        ),
        "F2" => (
            "Ore intermedie (F2)",
            "Fascia intermedia conveniente per carichi programmati; minimo tariffario dalle 23:00 (F3).",
        ),
        _ => (
            "Ore fuori punta (F3)",
            "Fascia più economica attiva ora: ideale per lavatrice, asciugatrice, lavastoviglie o ricarica EV.",
        ),
    };

    AreraBandInfo {
        band: band.to_string(),
        label: label.to_string(),
        appliance_tip: appliance_tip.to_string(),
    }
}

/// Restituisce la fascia oraria ARERA attiva nell'istante `dt` (timezone locale).
pub fn current_arera_band_at(dt: DateTime<Local>) -> AreraBandInfo {
    arera_band_for(dt.month(), dt.day(), dt.weekday(), dt.hour())
}

/// Restituisce la fascia oraria ARERA attiva adesso sul dispositivo.
pub fn current_arera_band() -> AreraBandInfo {
    current_arera_band_at(Local::now())
}

// ============================================================================
// 3. Parser Locali Fotovoltaico (Fronius) & Misuratori Trifase (Shelly Pro 3EM)
// ============================================================================

/// Converte il payload JSON dell'endpoint locale `Fronius Solar API v1`
/// (`http://<ip>/solar_api/v1/GetPowerFlowRealtimeData.fcgi`) in `SolarPowerFlow`.
pub fn parse_fronius_power_flow(payload: &Value) -> Option<SolarPowerFlow> {
    let site = payload.pointer("/Body/Data/Site")?;
    let pv_watts = site.get("P_PV").and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0);
    let grid_watts = site.get("P_Grid").and_then(|v| v.as_f64()).unwrap_or(0.0);
    // Fronius riporta il carico domestico (`P_Load`) come valore negativo.
    let load_watts = site.get("P_Load").and_then(|v| v.as_f64()).unwrap_or(0.0).abs();
    let battery_soc_pct = payload
        .pointer("/Body/Data/Inverters/1/SOC")
        .and_then(|v| v.as_f64())
        .map(|s| s.clamp(0.0, 100.0));
    let self_consumption_pct = site
        .get("rel_SelfConsumption")
        .and_then(|v| v.as_f64())
        .map(|p| p.clamp(0.0, 100.0));
    Some(SolarPowerFlow {
        pv_watts,
        grid_watts,
        load_watts,
        battery_soc_pct,
        self_consumption_pct,
    })
}

/// Converte lo stato RPC `EM.GetStatus` di un misuratore trifase **Shelly Pro 3EM / EM**
/// in una lettura strutturata di potenza attiva totale, fasi `A/B/C` ed energia opzionale.
pub fn parse_shelly_3em_status(payload: &Value) -> Option<ThreePhaseMeterReading> {
    let em = payload.get("em:0").unwrap_or(payload);
    let a = em.get("a_act_power").and_then(|v| v.as_f64())?;
    let b = em.get("b_act_power").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let c = em.get("c_act_power").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let total_act_power_w = em
        .get("total_act_power")
        .and_then(|v| v.as_f64())
        .unwrap_or(a + b + c);
    let total_energy_wh = payload
        .pointer("/emdata:0/total_act")
        .or_else(|| em.get("total_act"))
        .and_then(|v| v.as_f64());
    Some(ThreePhaseMeterReading {
        total_act_power_w,
        total_energy_wh,
        phase_powers_w: [a, b, c],
    })
}

// ============================================================================
// 4. Unit Test
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_arera_bands_f1_f2_f3_e_festivi() {
        assert_eq!(arera_band_for(5, 12, Weekday::Tue, 10).band, "F1");
        assert_eq!(arera_band_for(5, 12, Weekday::Tue, 7).band, "F2");
        assert_eq!(arera_band_for(5, 12, Weekday::Tue, 20).band, "F2");
        assert_eq!(arera_band_for(5, 12, Weekday::Tue, 23).band, "F3");
        assert_eq!(arera_band_for(5, 16, Weekday::Sat, 14).band, "F2");
        assert_eq!(arera_band_for(5, 17, Weekday::Sun, 14).band, "F3");
        assert_eq!(arera_band_for(12, 25, Weekday::Fri, 12).band, "F3");
    }

    #[test]
    fn test_parse_fronius_power_flow() {
        let sample = serde_json::json!({
            "Body": {
                "Data": {
                    "Site": { "P_PV": 3420.5, "P_Grid": -1200.0, "P_Load": -2220.5, "rel_SelfConsumption": 64.9 },
                    "Inverters": { "1": { "SOC": 78.2 } }
                }
            }
        });
        let pf = parse_fronius_power_flow(&sample).expect("fronius flow valido");
        assert_eq!(pf.pv_watts, 3420.5);
        assert_eq!(pf.load_watts, 2220.5);
        assert_eq!(pf.battery_soc_pct, Some(78.2));
        assert_eq!(pf.self_consumption_pct, Some(64.9));
    }

    #[test]
    fn test_parse_shelly_3em_status() {
        let sample = serde_json::json!({
            "em:0": { "a_act_power": 420.5, "b_act_power": 310.0, "c_act_power": 180.2, "total_act_power": 910.7 },
            "emdata:0": { "total_act": 14820.4 }
        });
        let r = parse_shelly_3em_status(&sample).expect("3em valido");
        assert_eq!(r.total_act_power_w, 910.7);
        assert_eq!(r.total_energy_wh, Some(14820.4));
        assert_eq!(r.phase_powers_w, [420.5, 310.0, 180.2]);
    }

    #[test]
    fn test_energy_lan_endpoints_persistence() {
        let dir = std::env::temp_dir().join(format!(
            "atlas_energy_lan_test_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let store = MemoriaStore::new(dir.clone());
        let saved = save_energy_lan_endpoints(
            &store,
            EnergyLanEndpoints {
                fronius_url: "http://192.168.1.50/".into(),
                shelly_3em_url: "http://192.168.1.51".into(),
            },
        )
        .unwrap();
        assert_eq!(saved.fronius_url, "http://192.168.1.50");
        assert_eq!(get_energy_lan_endpoints(&store).shelly_3em_url, "http://192.168.1.51");
        assert!(save_energy_lan_endpoints(
            &store,
            EnergyLanEndpoints {
                fronius_url: "javascript:alert(1)".into(),
                shelly_3em_url: String::new(),
            }
        )
        .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
