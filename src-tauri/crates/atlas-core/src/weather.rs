//! ATLAS Core — Servizio Meteo Open-Meteo, Fallback `wttr.in` e Geocoding
//!
//! ## Ruolo del modulo
//! Fornisce dati meteo attuali, orari di alba/tramonto, previsioni giornaliere a 3 giorni e
//! autocompletamento località, utilizzando esclusivamente servizi pubblici **100% gratuiti**
//! e senza chiavi API obbligatorie.
//!
//! ## Architettura e catena di fallback
//! 1. **Rete resiliente (`fetch_json_resiliente`):** usa prioritariamente un client HTTP/1.1
//!    dedicato (con `Accept-Encoding: identity` e connect timeout di 6 s) per evitare problemi
//!    con proxy/VPN aziendali o negoziazioni HTTP/2 difettose; riprova una volta sul client
//!    condiviso (salvo errori HTTP 4xx definitivi).
//! 2. **Geocoding diretto (`geocode_citta` / `suggerisci_citta`):**
//!    Open-Meteo Geocoding → OpenStreetMap Nominatim → tabella locale di emergenza per le
//!    principali città italiane (`coordinate_fallback_citta`).
//! 3. **Reverse geocoding (`reverse_geocode`):**
//!    cache in memoria arrotondata a ~110 m (`{lat:.3},{lon:.3}`) → Nominatim → BigDataCloud.
//! 4. **Previsioni meteo (`ottieni_meteo`):**
//!    Open-Meteo `/v1/forecast` → fallback secondario gratuito `wttr.in/?format=j1`
//!    (per coordinate o per nome città) → cache persistente SQLite `kv_meta` fino a 72 ore
//!    (marcata `cached = true`, `ok = false` se la rete è offline).
//! 5. **Priorità risoluzione località:** coordinate esplicite query string → parametro `citta`
//!    → configurazione manuale salvata → ultima posizione GPS risolta → `citta_default`.
//!
//! ## Dipendenze rilevanti
//! - `reqwest::Client`: richieste HTTP asincrone.
//! - `tokio::sync::Mutex`: protezione asincrona della cache reverse geocoding e ultima posizione GPS.
//! - `chrono`: timestamp epoch e formattazione locale per la cache persistente.
//! - `urlencoding`: codifica sicura dei nomi città e dei parametri query.
//! - `MemoriaStore` & `RegistroNotifiche`: persistenza cache SQLite e segnalazione warning utente.
//!
//! ## Vincoli di piattaforma e policy
//! - 100% gratuito e multipiattaforma (Desktop, Android/Fire TV, iOS, FFI).
//! - Nominatim riceve sempre uno `User-Agent` identificativo (`ATLAS_WEATHER_UA`) come richiesto
//!   dalle policy d'uso di OpenStreetMap.

use crate::notifications::RegistroNotifiche;
use crate::storage::{valida_nodo_meteo, MemoriaStore};
use crate::types::{AirQualityData, ValoreMetrico, WeatherData, WeatherForecastDay, WeatherSuggestion};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex as AsyncMutex;

// ============================================================================
// 1. Costanti di Configurazione e Struct Servizio Meteo
// ============================================================================

/// Endpoint base API previsioni meteo di Open-Meteo (provider primario gratuito).
const OPEN_METEO_FORECAST_BASE: &str = "https://api.open-meteo.com";
/// Endpoint base API qualità dell'aria e pollini di Open-Meteo (100% gratuito, senza API key).
const OPEN_METEO_AIR_BASE: &str = "https://air-quality-api.open-meteo.com";
/// Endpoint base API geocoding/autocompletamento di Open-Meteo.
const OPEN_METEO_GEO_BASE: &str = "https://geocoding-api.open-meteo.com";
/// Endpoint base di OpenStreetMap Nominatim (fallback geocoding diretto e reverse geocoding primario).
const NOMINATIM_BASE: &str = "https://nominatim.openstreetmap.org";
/// Endpoint base di BigDataCloud (fallback gratuito per il reverse geocoding senza chiave).
const BIGDATACLOUD_BASE: &str = "https://api.bigdatacloud.net";
/// Endpoint base di `wttr.in` (provider meteo secondario gratuito via JSON `format=j1`).
const WTTR_BASE: &str = "https://wttr.in";
/// User-Agent applicativo inviato a Nominatim e `wttr.in` per rispettare le rispettive policy.
const ATLAS_WEATHER_UA: &str = "ATLAS-Assistant/5.0 (weather-module)";
/// Chiave di persistenza nella tabella SQLite `kv_meta` per l'ultimo snapshot meteo valido.
const META_WEATHER_CACHE_KEY: &str = "atlas_weather_cache_v1";

/// Wrapper persistito in SQLite contenente l'istante di salvataggio (Unix UTC) e i dati meteo.
#[derive(serde::Serialize, serde::Deserialize)]
struct WeatherCacheSnapshot {
    /// Timestamp epoch UTC in secondi del momento in cui lo snapshot è stato salvato.
    saved_at_epoch: i64,
    /// Dati meteo normalizzati (`cached` viene sempre azzerato al salvataggio).
    weather: WeatherData,
}

/// Servizio asincrono per recupero meteo, previsioni 3 giorni, geocoding e cache offline.
///
/// Gli URL base sono campi stringa di istanza per consentire l'iniezione di mock server locali
/// durante i test unitari (`new_with_bases`) senza toccare la rete reale.
pub struct MeteoService {
    /// Client HTTP condiviso di riserva (configurazione standard di `AtlasCore`).
    client: reqwest::Client,
    /// Client HTTP/1.1 dedicato usato come primo tentativo per maggiore resilienza con proxy/VPN.
    http_client: reqwest::Client,
    /// Cache in memoria `(lat:.3,lon:.3) -> nome località` per ridurre le chiamate reverse geocoding.
    reverse_cache: AsyncMutex<HashMap<String, String>>,
    /// Ultima posizione GPS risolta con successo `(lat, lon, label)` riutilizzata nelle query senza coordinate.
    ultima_posizione_gps: AsyncMutex<Option<(f64, f64, String)>>,
    /// URL base Open-Meteo Forecast (override nei test).
    open_meteo_forecast_base: String,
    /// URL base Open-Meteo Geocoding (override nei test).
    open_meteo_geo_base: String,
    /// URL base OpenStreetMap Nominatim (override nei test).
    nominatim_base: String,
    /// URL base BigDataCloud reverse geocoding (override nei test).
    bigdatacloud_base: String,
    /// URL base `wttr.in` (override nei test).
    wttr_base: String,
}

// ============================================================================
// 2. Helper Puri: Codici Meteo, Query String, Orari e Parser JSON
// ============================================================================

/// Classifica l'indice europeo qualità dell'aria (`european_aqi`) secondo la scala EEA.
fn classify_european_aqi(aqi: Option<i64>) -> &'static str {
    match aqi {
        Some(0..=20) => "Buona",
        Some(21..=40) => "Discreta",
        Some(41..=60) => "Moderata",
        Some(61..=80) => "Scarsa",
        Some(81..=100) => "Molto scarsa",
        Some(_) => "Pessima",
        None => "N/D",
    }
}

/// Classifica il livello dominante di pollini (grani/m³) tra le specie europee monitorate.
fn classify_pollen_level(values: &[Option<f64>]) -> &'static str {
    let max_val = values.iter().flatten().copied().fold(0.0_f64, f64::max);
    if max_val <= 0.5 {
        "Assente"
    } else if max_val < 15.0 {
        "Basso"
    } else if max_val < 80.0 {
        "Medio"
    } else {
        "Alto"
    }
}

/// Converte il JSON `/v1/air-quality` di Open-Meteo in `AirQualityData`.
pub(crate) fn parse_open_meteo_air_quality_json(data: &Value) -> Option<AirQualityData> {
    let cur = data.get("current")?;
    let european_aqi = cur
        .get("european_aqi")
        .and_then(|v| v.as_f64().map(|x| x.round() as i64).or_else(|| v.as_i64()));
    let pm2_5 = cur.get("pm2_5").and_then(|v| v.as_f64());
    let pm10 = cur.get("pm10").and_then(|v| v.as_f64());
    let ozone = cur.get("ozone").and_then(|v| v.as_f64());
    let alder_pollen = cur.get("alder_pollen").and_then(|v| v.as_f64());
    let birch_pollen = cur.get("birch_pollen").and_then(|v| v.as_f64());
    let grass_pollen = cur.get("grass_pollen").and_then(|v| v.as_f64());
    let olive_pollen = cur.get("olive_pollen").and_then(|v| v.as_f64());
    let ragweed_pollen = cur.get("ragweed_pollen").and_then(|v| v.as_f64());

    if european_aqi.is_none() && pm2_5.is_none() && pm10.is_none() && ozone.is_none() {
        return None;
    }
    let pollen_label = classify_pollen_level(&[
        alder_pollen,
        birch_pollen,
        grass_pollen,
        olive_pollen,
        ragweed_pollen,
    ])
    .to_string();
    Some(AirQualityData {
        european_aqi,
        label: classify_european_aqi(european_aqi).to_string(),
        pm2_5,
        pm10,
        ozone,
        pollen_label,
        alder_pollen,
        birch_pollen,
        grass_pollen,
        olive_pollen,
        ragweed_pollen,
    })
}

/// Traduce un codice meteo standard WMO (restituito da Open-Meteo) nella coppia
/// `(descrizione italiana, codice icona WWO compatibile con il frontend)`.
fn wmo_to_info(code: Option<i64>) -> (&'static str, &'static str) {
    match code {
        Some(0) => ("Sereno", "113"),
        Some(1) => ("Prevalentemente sereno", "116"),
        Some(2) => ("Parzialmente nuvoloso", "116"),
        Some(3) => ("Nuvoloso", "122"),
        Some(45 | 48) => ("Nebbia", "248"),
        Some(51 | 53 | 55 | 56 | 57) => ("Pioviggine", "266"),
        Some(61 | 63 | 65 | 66 | 67 | 80 | 81 | 82) => ("Pioggia", "296"),
        Some(71 | 73 | 75 | 77 | 85 | 86) => ("Neve", "332"),
        Some(c) if c >= 95 => ("Temporale", "200"),
        _ => ("Variabile", "116"),
    }
}

/// Traduce un codice meteo WWO (restituito da `wttr.in`) in una descrizione italiana sintetica.
fn wwo_to_desc(code: &str) -> &'static str {
    match code.trim() {
        "113" => "Sereno",
        "116" => "Parzialmente nuvoloso",
        "119" | "122" => "Nuvoloso",
        "143" | "248" | "260" => "Nebbia",
        "176" | "263" | "266" | "281" | "284" => "Pioviggine",
        "293" | "296" | "299" | "302" | "305" | "308" | "311" | "314" | "353" | "356" | "359" => {
            "Pioggia"
        }
        "179" | "182" | "185" | "227" | "230" | "317" | "320" | "323" | "326" | "329" | "332"
        | "335" | "338" | "350" | "362" | "365" | "368" | "371" | "374" | "377" => "Neve",
        "200" | "386" | "389" | "392" | "395" => "Temporale",
        _ => "Variabile",
    }
}

/// Analizza una query string URL (con o senza `?` iniziale) decodificando chiavi e valori UTF-8.
///
/// Parametri malformati o con chiave vuota vengono ignorati senza sollevare errori.
fn parse_query_params(params: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in params.trim_start_matches('?').split('&') {
        if pair.is_empty() {
            continue;
        }
        // Usa `splitn(2, '=')` per preservare eventuali caratteri `=` contenuti nel valore.
        let mut parts = pair.splitn(2, '=');
        let k = parts.next().unwrap_or("");
        let v = parts.next().unwrap_or("");
        let dk = urlencoding::decode(k).unwrap_or_else(|_| k.into()).to_string();
        let dv = urlencoding::decode(v).unwrap_or_else(|_| v.into()).to_string();
        if !dk.is_empty() {
            map.insert(dk, dv);
        }
    }
    map
}

/// Converte un campo JSON numerico o stringa numerica in `ValoreMetrico::Intero` arrotondato.
///
/// Se il campo è assente o non interpretabile come numero, restituisce il segnaposto `"--"`.
fn arrotonda_metrico(val: Option<&Value>) -> ValoreMetrico {
    if let Some(num) = val.and_then(|v| v.as_f64()) {
        return ValoreMetrico::Intero(num.round() as i64);
    }
    if let Some(s) = val.and_then(|v| v.as_str()) {
        if let Ok(num) = s.trim().parse::<f64>() {
            return ValoreMetrico::Intero(num.round() as i64);
        }
    }
    ValoreMetrico::Testo("--".to_string())
}

/// Converte un orario `HH:MM AM/PM` o `HH:MM` nel formato 24 ore `HH:MM` per il calcolo alba/tramonto.
///
/// Gestisce i casi particolari `12:xx AM` → `00:xx`, `12:xx PM` → `12:xx` e scarta le diciture
/// polari `"No sunrise"` / `"No sunset"` restituite da `wttr.in`.
fn parse_wttr_time_to_24h(raw: &str) -> Option<String> {
    // Rimuove spazi e scarta le diciture polari ("No sunrise" / "No sunset") restituite da wttr.in.
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("no sunrise") || trimmed.eq_ignore_ascii_case("no sunset") {
        return None;
    }
    // Identifica il suffisso meridiano (AM/PM) e isola la parte numerica `HH:MM`.
    let upper = trimmed.to_ascii_uppercase();
    let is_am = upper.ends_with("AM");
    let is_pm = upper.ends_with("PM");
    let core = upper
        .trim_end_matches("AM")
        .trim_end_matches("PM")
        .trim();
    let mut parts = core.split(':');
    let mut hour: u32 = parts.next()?.trim().parse().ok()?;
    let minute: u32 = parts.next()?.trim().parse().ok()?;
    // Valida i limiti orari prima della conversione 12h -> 24h.
    if minute > 59 || hour > 23 {
        return None;
    }
    // Gestisce i casi di mezzanotte (12 AM -> 00) e pomeriggio (1..11 PM -> 13..23).
    if is_am {
        if hour == 12 {
            hour = 0;
        }
    } else if is_pm && hour < 12 {
        hour += 12;
    }
    Some(format!("{hour:02}:{minute:02}"))
}

/// Coordinate di emergenza per le principali città italiane quando Open-Meteo e Nominatim sono offline.
///
/// Consente almeno al fallback `wttr.in` via coordinate di continuare a funzionare sulle città più comuni.
fn coordinate_fallback_citta(query: &str) -> Option<(f64, f64, String)> {
    let norm = query.trim().to_ascii_lowercase();
    match norm.as_str() {
        "palermo" => Some((38.1166, 13.3636, "Palermo".to_string())),
        "roma" | "rome" => Some((41.8919, 12.5113, "Roma".to_string())),
        "milano" | "milan" => Some((45.4643, 9.1895, "Milano".to_string())),
        "napoli" | "naples" => Some((40.8522, 14.2681, "Napoli".to_string())),
        "torino" | "turin" => Some((45.0705, 7.6868, "Torino".to_string())),
        "firenze" | "florence" => Some((43.7792, 11.2463, "Firenze".to_string())),
        "bologna" => Some((44.4938, 11.3387, "Bologna".to_string())),
        "venezia" | "venice" => Some((45.4371, 12.3326, "Venezia".to_string())),
        "catania" => Some((37.4922, 15.0704, "Catania".to_string())),
        "bari" => Some((41.1171, 16.8719, "Bari".to_string())),
        "genova" | "genoa" => Some((44.4048, 8.9444, "Genova".to_string())),
        "verona" => Some((45.4299, 10.9844, "Verona".to_string())),
        "messina" => Some((38.1939, 15.5526, "Messina".to_string())),
        "cagliari" => Some((39.2238, 9.1217, "Cagliari".to_string())),
        _ => None,
    }
}

/// Estrae la struttura normalizzata `WeatherData` dal payload JSON Open-Meteo `/v1/forecast`.
///
/// Estrae condizioni istantanee (`current`), alba/tramonto della giornata odierna e fino a
/// 3 giorni di previsioni (`daily`). Se `apparent_temperature` manca, ripiega sulla temperatura reale.
fn parse_open_meteo_forecast_json(
    data: &Value,
    nome_citta: String,
    is_gps: bool,
) -> Result<WeatherData, String> {
    let curr = data
        .get("current")
        .filter(|v| !v.is_null())
        .ok_or_else(|| "Payload Open-Meteo privo della sezione 'current'".to_string())?;
    let (desc, wwo_code) = wmo_to_info(curr.get("weather_code").and_then(|v| v.as_i64()));
    let daily = data.get("daily").unwrap_or(&Value::Null);
    let times = daily.get("time").and_then(|v| v.as_array());
    let t_min = daily.get("temperature_2m_min").and_then(|v| v.as_array());
    let t_max = daily.get("temperature_2m_max").and_then(|v| v.as_array());
    let d_codes = daily.get("weather_code").and_then(|v| v.as_array());
    let d_rain = daily
        .get("precipitation_probability_max")
        .and_then(|v| v.as_array());
    let d_wind = daily.get("wind_speed_10m_max").and_then(|v| v.as_array());
    let sunrise = daily
        .get("sunrise")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let sunset = daily
        .get("sunset")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let mut forecast = Vec::new();
    if let Some(days) = times {
        for (i, d_val) in days.iter().take(3).enumerate() {
            let d_str = d_val.as_str().unwrap_or("").to_string();
            let code_i = d_codes.and_then(|a| a.get(i)).and_then(|v| v.as_i64());
            let (d_desc, d_wwo) = wmo_to_info(code_i);
            let rain = d_rain
                .and_then(|a| a.get(i))
                .and_then(|v| v.as_f64())
                .map(|r| r.round() as i64)
                .unwrap_or(0);
            forecast.push(WeatherForecastDay {
                date: d_str,
                min_c: arrotonda_metrico(t_min.and_then(|a| a.get(i))),
                max_c: arrotonda_metrico(t_max.and_then(|a| a.get(i))),
                desc: d_desc.to_string(),
                weather_code: d_wwo.to_string(),
                rain_chance: rain,
                wind_kmph: arrotonda_metrico(d_wind.and_then(|a| a.get(i))),
            });
        }
    }

    let temp_c = arrotonda_metrico(curr.get("temperature_2m"));
    let feels_like_c = if curr
        .get("apparent_temperature")
        .and_then(|v| v.as_f64())
        .is_some()
    {
        arrotonda_metrico(curr.get("apparent_temperature"))
    } else {
        temp_c.clone()
    };

    Ok(WeatherData {
        citta: nome_citta,
        temp_c,
        feels_like_c,
        humidity: arrotonda_metrico(curr.get("relative_humidity_2m")),
        wind_kmph: arrotonda_metrico(curr.get("wind_speed_10m")),
        desc: desc.to_string(),
        weather_code: Some(wwo_code.to_string()),
        gps: is_gps,
        manual: None,
        sunrise,
        sunset,
        forecast,
        air_quality: None,
        ok: true,
        cached: false,
        cached_at: None,
    })
}

/// Estrae la struttura normalizzata `WeatherData` dal payload JSON gratuito `wttr.in/?format=j1`.
///
/// Usato come parser del provider secondario: converte i codici WWO, normalizza alba/tramonto
/// in formato 24h e seleziona lo slot orario centrale (~12:00) come sintesi delle condizioni diurne,
/// calcolando al contempo il massimo giornaliero di `chanceofrain`.
fn parse_wttr_json(data: &Value, nome_citta: String, is_gps: bool) -> Result<WeatherData, String> {
    let curr = data
        .get("current_condition")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "Payload wttr.in privo di 'current_condition'".to_string())?;

    let wwo_raw = curr
        .get("weatherCode")
        .and_then(|v| v.as_str())
        .unwrap_or("116")
        .trim();
    let wwo_code = if wwo_raw.is_empty() { "116" } else { wwo_raw };
    let desc = wwo_to_desc(wwo_code);

    let temp_c = arrotonda_metrico(curr.get("temp_C"));
    let feels_like_c = match arrotonda_metrico(curr.get("FeelsLikeC")) {
        ValoreMetrico::Testo(_) => temp_c.clone(),
        val => val,
    };

    let days = data.get("weather").and_then(|v| v.as_array());
    let first_astro = days
        .and_then(|a| a.first())
        .and_then(|d| d.get("astronomy"))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first());
    let sunrise = first_astro
        .and_then(|a| a.get("sunrise"))
        .and_then(|v| v.as_str())
        .and_then(parse_wttr_time_to_24h);
    let sunset = first_astro
        .and_then(|a| a.get("sunset"))
        .and_then(|v| v.as_str())
        .and_then(parse_wttr_time_to_24h);

    let mut forecast = Vec::new();
    if let Some(arr) = days {
        for day in arr.iter().take(3) {
            let date = day
                .get("date")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let hourly = day.get("hourly").and_then(|v| v.as_array());
            // Slot centrale (~12:00) rappresentativo delle condizioni diurne
            let mid_slot = hourly.and_then(|h| h.get(h.len() / 2).or_else(|| h.first()));
            let d_code = mid_slot
                .and_then(|s| s.get("weatherCode"))
                .and_then(|v| v.as_str())
                .unwrap_or("116");
            let rain_max = hourly
                .map(|slots| {
                    slots
                        .iter()
                        .filter_map(|s| {
                            s.get("chanceofrain")
                                .and_then(|v| v.as_str())
                                .and_then(|txt| txt.trim().parse::<i64>().ok())
                        })
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            let wind_slot = mid_slot.and_then(|s| s.get("windspeedKmph"));

            forecast.push(WeatherForecastDay {
                date,
                min_c: arrotonda_metrico(day.get("mintempC")),
                max_c: arrotonda_metrico(day.get("maxtempC")),
                desc: wwo_to_desc(d_code).to_string(),
                weather_code: d_code.to_string(),
                rain_chance: rain_max,
                wind_kmph: arrotonda_metrico(wind_slot),
            });
        }
    }

    Ok(WeatherData {
        citta: nome_citta,
        temp_c,
        feels_like_c,
        humidity: arrotonda_metrico(curr.get("humidity")),
        wind_kmph: arrotonda_metrico(curr.get("windspeedKmph")),
        desc: desc.to_string(),
        weather_code: Some(wwo_code.to_string()),
        gps: is_gps,
        manual: None,
        sunrise,
        sunset,
        forecast,
        air_quality: None,
        ok: true,
        cached: false,
        cached_at: None,
    })
}

// ============================================================================
// 3. Implementazione MeteoService
// ============================================================================

impl MeteoService {
    /// Crea il servizio meteo dotandolo di un client HTTP/1.1 dedicato resistente a proxy e VPN.
    ///
    /// Il client primario forza `http1_only()` con connect timeout di 6 secondi; in caso di
    /// errore la rete ripiega sul `client` condiviso passato dal chiamante (`AtlasCore`).
    pub fn new(client: reqwest::Client) -> Self {
        let http_client = reqwest::Client::builder()
            .http1_only()
            .connect_timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| client.clone());
        Self {
            client,
            http_client,
            reverse_cache: AsyncMutex::new(HashMap::new()),
            ultima_posizione_gps: AsyncMutex::new(None),
            open_meteo_forecast_base: OPEN_METEO_FORECAST_BASE.to_string(),
            open_meteo_geo_base: OPEN_METEO_GEO_BASE.to_string(),
            nominatim_base: NOMINATIM_BASE.to_string(),
            bigdatacloud_base: BIGDATACLOUD_BASE.to_string(),
            wttr_base: WTTR_BASE.to_string(),
        }
    }

    /// Costruttore riservato ai test unitari per reindirizzare tutti gli endpoint verso mock locali.
    #[cfg(test)]
    fn new_with_bases(
        client: reqwest::Client,
        open_meteo_forecast_base: String,
        open_meteo_geo_base: String,
        nominatim_base: String,
        bigdatacloud_base: String,
        wttr_base: String,
    ) -> Self {
        let mut svc = Self::new(client);
        svc.open_meteo_forecast_base = open_meteo_forecast_base;
        svc.open_meteo_geo_base = open_meteo_geo_base;
        svc.nominatim_base = nominatim_base;
        svc.bigdatacloud_base = bigdatacloud_base;
        svc.wttr_base = wttr_base;
        svc
    }

    /// Esegue una richiesta GET JSON tentando prima HTTP/1.1 dedicato e poi il client condiviso.
    ///
    /// - Imposta `Accept-Encoding: identity` per evitare decompressioni difettose su proxy/gateway.
    /// - Non effettua retry su errori HTTP 4xx (client error definitivi, es. 404/429).
    /// - Interpone un breve backoff di 120 ms tra primo e secondo tentativo.
    async fn fetch_json_resiliente(
        &self,
        url: &str,
        timeout: Duration,
        user_agent: Option<&str>,
    ) -> Result<Value, String> {
        let mut last_err = String::new();
        // Itera sui due client: prima `self.http_client` (HTTP/1.1 puro), poi `self.client` condiviso.
        for (idx, cli) in [&self.http_client, &self.client].iter().enumerate() {
            let mut req = cli
                .get(url)
                .header("Accept", "application/json")
                // Disabilita gzip/brotli su endpoint JSON leggeri per evitare corruzioni tramite proxy.
                .header("Accept-Encoding", "identity")
                .timeout(timeout);
            // Aggiunge User-Agent solo quando richiesto dal provider (es. policy Nominatim/wttr.in).
            if let Some(ua) = user_agent {
                req = req.header("User-Agent", ua);
            }
            match req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    if !status.is_success() {
                        last_err = format!("HTTP {}", status.as_u16());
                        // Non riprovare su errori HTTP 4xx definitivi
                        if status.is_client_error() {
                            return Err(last_err);
                        }
                        continue;
                    }
                    match resp.text().await {
                        Ok(body) => match serde_json::from_str::<Value>(&body) {
                            Ok(val) => return Ok(val),
                            Err(e) => {
                                last_err = format!("JSON non valido ({e})");
                            }
                        },
                        Err(e) => {
                            last_err = format!("Lettura risposta fallita ({e})");
                        }
                    }
                }
                Err(e) => {
                    last_err = if e.is_timeout() {
                        "Timeout connessione".to_string()
                    } else {
                        e.to_string()
                    };
                }
            }
            if idx == 0 {
                // Piccola pausa prima del secondo tentativo sul client di riserva
                tokio::time::sleep(Duration::from_millis(120)).await;
            }
        }
        Err(last_err)
    }

    /// Suggerisce fino a 6 città corrispondenti alla ricerca utente (Open-Meteo + fallback Nominatim).
    ///
    /// Restituisce un vettore vuoto se la query contiene meno di 2 caratteri o se entrambi i
    /// servizi di autocompletamento non sono raggiungibili.
    pub async fn suggerisci_citta(&self, query: &str) -> Vec<WeatherSuggestion> {
        let q = query.trim();
        if q.chars().count() < 2 {
            return Vec::new();
        }
        let om_url = format!(
            "{}/v1/search?name={}&count=6&language=it&format=json",
            self.open_meteo_geo_base,
            urlencoding::encode(q)
        );
        if let Ok(data) = self
            .fetch_json_resiliente(&om_url, Duration::from_secs(7), None)
            .await
        {
            if let Some(results) = data.get("results").and_then(|r| r.as_array()) {
                let parsed: Vec<WeatherSuggestion> = results
                    .iter()
                    .filter_map(|item| {
                        let name = item.get("name").and_then(|v| v.as_str())?.trim().to_string();
                        if name.is_empty() {
                            return None;
                        }
                        Some(WeatherSuggestion {
                            name,
                            admin1: item
                                .get("admin1")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            country: item
                                .get("country")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            lat: item.get("latitude").and_then(|v| v.as_f64())?,
                            lon: item.get("longitude").and_then(|v| v.as_f64())?,
                        })
                    })
                    .collect();
                if !parsed.is_empty() {
                    return parsed;
                }
            }
        }

        // Fallback gratuito OpenStreetMap Nominatim se Open-Meteo Geocoding fallisce o rate-limita
        let nom_url = format!(
            "{}/search?format=jsonv2&limit=6&addressdetails=1&accept-language=it&q={}",
            self.nominatim_base,
            urlencoding::encode(q)
        );
        let Ok(Value::Array(items)) = self
            .fetch_json_resiliente(&nom_url, Duration::from_secs(7), Some(ATLAS_WEATHER_UA))
            .await
        else {
            return Vec::new();
        };

        items
            .iter()
            .filter_map(|item| {
                let lat = item
                    .get("lat")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<f64>().ok())?;
                let lon = item
                    .get("lon")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<f64>().ok())?;
                let name = item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .or_else(|| item.get("display_name").and_then(|v| v.as_str()))?
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if name.is_empty() {
                    return None;
                }
                let addr = item.get("address");
                let admin1 = addr
                    .and_then(|a| a.get("state").or_else(|| a.get("county")))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let country = addr
                    .and_then(|a| a.get("country"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                Some(WeatherSuggestion {
                    name,
                    admin1,
                    country,
                    lat,
                    lon,
                })
            })
            .collect()
    }

    /// Converte una coppia di coordinate `(lat, lon)` nel nome leggibile della località in italiano.
    ///
    /// Usa una chiave arrotondata a 3 decimali (~110 m di precisione) nella `reverse_cache`
    /// per massimizzare il riuso quando il GPS oscilla leggermente. In caso di miss interroga
    /// prima OpenStreetMap Nominatim e poi BigDataCloud come fallback gratuito.
    async fn reverse_geocode(&self, lat: f64, lon: f64) -> String {
        let key = format!("{lat:.3},{lon:.3}");
        {
            let guard = self.reverse_cache.lock().await;
            if let Some(cached) = guard.get(&key) {
                return cached.clone();
            }
        }

        // Priorità al dettaglio locale più specifico: frazione/quartiere prima del comune/città.
        let mut nome = String::new();
        let nom_url = format!(
            "{}/reverse?format=jsonv2&lat={lat}&lon={lon}&accept-language=it",
            self.nominatim_base
        );
        if let Ok(data) = self
            .fetch_json_resiliente(&nom_url, Duration::from_secs(4), Some(ATLAS_WEATHER_UA))
            .await
        {
            if let Some(addr) = data.get("address").and_then(|a| a.as_object()) {
                for k in [
                    "village",
                    "hamlet",
                    "suburb",
                    "town",
                    "city",
                    "municipality",
                ] {
                    if let Some(s) = addr.get(k).and_then(|v| v.as_str()) {
                        if !s.trim().is_empty() {
                            nome = s.trim().to_string();
                            break;
                        }
                    }
                }
            }
        }

        if nome.is_empty() {
            let bdc_url = format!(
                "{}/data/reverse-geocode-client?latitude={lat}&longitude={lon}&localityLanguage=it",
                self.bigdatacloud_base
            );
            if let Ok(data) = self
                .fetch_json_resiliente(&bdc_url, Duration::from_secs(4), None)
                .await
            {
                for k in ["locality", "city", "principalSubdivision"] {
                    if let Some(s) = data.get(k).and_then(|v| v.as_str()) {
                        if !s.trim().is_empty() {
                            nome = s.trim().to_string();
                            break;
                        }
                    }
                }
            }
        }

        if !nome.is_empty() {
            let mut guard = self.reverse_cache.lock().await;
            guard.insert(key, nome.clone());
        }
        nome
    }

    /// Risolve un nome città in `(latitudine, longitudine, nome normalizzato)`.
    ///
    /// Catena di tentativi:
    /// 1. Open-Meteo Geocoding (`/v1/search`, lingua italiana).
    /// 2. OpenStreetMap Nominatim (`/search`, con `User-Agent` dedicato).
    /// 3. Tabella statica locale `coordinate_fallback_citta` per le principali città italiane.
    async fn geocode_citta(&self, query: &str) -> Result<(f64, f64, String), String> {
        let q = query.trim();
        if q.is_empty() {
            return Err("Nome città vuoto".to_string());
        }
        let url = format!(
            "{}/v1/search?name={}&count=1&language=it&format=json",
            self.open_meteo_geo_base,
            urlencoding::encode(q)
        );
        let om_err = match self
            .fetch_json_resiliente(&url, Duration::from_secs(8), None)
            .await
        {
            Ok(data) => {
                if let Some(item) = data.get("results").and_then(|r| r.as_array()).and_then(|a| a.first()) {
                    if let (Some(lat), Some(lon)) = (
                        item.get("latitude").and_then(|v| v.as_f64()),
                        item.get("longitude").and_then(|v| v.as_f64()),
                    ) {
                        let nome = item
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or(q)
                            .trim()
                            .to_string();
                        return Ok((lat, lon, nome));
                    }
                }
                "Località non trovata su Open-Meteo".to_string()
            }
            Err(e) => e,
        };

        // Fallback Nominatim prima della tabella locale di emergenza
        let nom_url = format!(
            "{}/search?format=jsonv2&limit=1&accept-language=it&q={}",
            self.nominatim_base,
            urlencoding::encode(q)
        );
        if let Ok(Value::Array(items)) = self
            .fetch_json_resiliente(&nom_url, Duration::from_secs(6), Some(ATLAS_WEATHER_UA))
            .await
        {
            if let Some(item) = items.first() {
                if let (Some(lat), Some(lon)) = (
                    item.get("lat")
                        .and_then(|v| v.as_str())
                        .and_then(|s| s.parse::<f64>().ok()),
                    item.get("lon")
                        .and_then(|v| v.as_str())
                        .and_then(|s| s.parse::<f64>().ok()),
                ) {
                    let nome = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(q)
                        .trim()
                        .to_string();
                    return Ok((lat, lon, if nome.is_empty() { q.to_string() } else { nome }));
                }
            }
        }

        if let Some(known) = coordinate_fallback_citta(q) {
            return Ok(known);
        }

        Err(om_err)
    }

    /// Interroga il provider meteo secondario gratuito `wttr.in` in formato JSON (`?format=j1`).
    ///
    /// `query_target` può essere una coppia di coordinate `"lat,lon"` oppure uno slug città URL-encoded.
    async fn fetch_wttr_weather(
        &self,
        query_target: &str,
        nome_citta: String,
        is_gps: bool,
    ) -> Result<WeatherData, String> {
        let url = format!("{}/{}?format=j1", self.wttr_base, query_target);
        let data = self
            .fetch_json_resiliente(&url, Duration::from_secs(10), Some(ATLAS_WEATHER_UA))
            .await?;
        parse_wttr_json(&data, nome_citta, is_gps)
    }

    /// Salva in SQLite `kv_meta` l'ultimo snapshot meteo valido per uso offline e regole proattive.
    ///
    /// Non sovrascrive la cache se il payload ricevuto ha `ok == false`.
    fn persist_weather_cache(&self, store: &MemoriaStore, weather: &WeatherData) {
        if !weather.ok {
            return;
        }
        // Azzera i flag di cache prima della serializzazione così la data viene gestita
        // esclusivamente tramite `saved_at_epoch`.
        let snap = WeatherCacheSnapshot {
            saved_at_epoch: chrono::Utc::now().timestamp(),
            weather: WeatherData {
                cached: false,
                cached_at: None,
                ..weather.clone()
            },
        };
        if let Ok(raw) = serde_json::to_string(&snap) {
            let _ = store.set_meta_value(META_WEATHER_CACHE_KEY, &raw);
        }
    }

    /// Restituisce l'ultimo meteo salvato in SQLite se non più vecchio di `max_age_secs`.
    ///
    /// L'oggetto restituito è sempre marcato con `cached = true` e `cached_at` formattato
    /// nel fuso orario locale (`dd/mm HH:MM`).
    pub fn cached_weather_if_fresh(
        &self,
        store: &MemoriaStore,
        max_age_secs: i64,
    ) -> Option<WeatherData> {
        let raw = store.get_meta_value(META_WEATHER_CACHE_KEY)?;
        let snap = serde_json::from_str::<WeatherCacheSnapshot>(&raw).ok()?;
        let age = chrono::Utc::now().timestamp() - snap.saved_at_epoch;
        if age > max_age_secs {
            return None;
        }
        let mut out = snap.weather;
        out.cached = true;
        out.cached_at = chrono::DateTime::from_timestamp(snap.saved_at_epoch, 0)
            .map(|dt| dt.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string());
        Some(out)
    }

    /// Recupera qualità dell'aria e pollini in modalità best-effort (timeout breve 4 s).
    async fn fetch_air_quality(&self, lat: f64, lon: f64) -> Option<AirQualityData> {
        let url = format!(
            "{OPEN_METEO_AIR_BASE}/v1/air-quality?latitude={lat:.4}&longitude={lon:.4}\
             &current=european_aqi,pm2_5,pm10,ozone,alder_pollen,birch_pollen,grass_pollen,olive_pollen,ragweed_pollen\
             &timezone=auto"
        );
        let json = self
            .fetch_json_resiliente(&url, Duration::from_secs(4), None)
            .await
            .ok()?;
        parse_open_meteo_air_quality_json(&json)
    }

    /// Recupera il meteo corrente e le previsioni 3 giorni a partire da una query string
    /// (`lat`, `lon`, `citta`, `nome`).
    ///
    /// # Ordine di risoluzione della località
    /// 1. Coordinate esplicite `lat` + `lon` passate dal client (GPS).
    /// 2. Parametro testuale `citta`.
    /// 3. Impostazione manuale persistita (`imp.meteo.modo == "manuale"`).
    /// 4. Ultima posizione GPS risolta in memoria (utile per frazioni locali).
    /// 5. Città predefinita salvata nello store (`citta_default`).
    ///
    /// # Catena di resilienza provider
    /// Open-Meteo → `wttr.in` (per coordinate o nome) → ricorsione sulla città default se
    /// falliva una query GPS → cache persistente SQLite fino a 72 ore (`ok = false`, `cached = true`)
    /// → payload segnaposto `"--"` con registrazione di un `warning` su `RegistroNotifiche`.
    pub async fn ottieni_meteo(
        &self,
        store: &MemoriaStore,
        notifiche: &Arc<RegistroNotifiche>,
        params_str: &str,
    ) -> WeatherData {
        let map = parse_query_params(params_str);
        let citta_arg = map.get("citta").map(|s| s.as_str()).filter(|s| !s.is_empty());
        let lat_arg = map.get("lat").and_then(|s| s.trim().parse::<f64>().ok());
        let lon_arg = map.get("lon").and_then(|s| s.trim().parse::<f64>().ok());
        let nome_arg = map
            .get("nome")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let has_coords = lat_arg.is_some() && lon_arg.is_some();
        let mut used_cached_gps = false;
        let mut target_lat = lat_arg;
        let mut target_lon = lon_arg;
        let mut fallback_label = nome_arg
            .clone()
            .unwrap_or_else(|| "Posizione GPS".to_string());
        let mut last_error_detail: Option<String> = None;

        let citta_default = store.citta_default();
        let last_gps = self.ultima_posizione_gps.lock().await.clone();

        // Passo 1: in assenza di coordinate GPS esplicite nella query, determina
        // target_lat/target_lon secondo la priorità: citta arg → manuale salvato → GPS cache → default.
        if !has_coords {
            let imp = store.impostazioni();
            let meteo_salvato = valida_nodo_meteo(&imp.meteo);
            if let Some(q) = citta_arg {
                // Ricerca esplicita per nome città passata dal chiamante.
                let q = q.to_string();
                fallback_label = q.clone();
                match self.geocode_citta(&q).await {
                    Ok((la, lo, nom)) => {
                        target_lat = Some(la);
                        target_lon = Some(lo);
                        fallback_label = nom;
                    }
                    Err(e) => last_error_detail = Some(format!("Geocoding: {e}")),
                }
            } else if let Some(ms) = meteo_salvato.filter(|m| m.modo == "manuale") {
                // L'utente ha fissato manualmente una località nelle impostazioni.
                if ms.lat.is_some() && ms.lon.is_some() {
                    target_lat = ms.lat;
                    target_lon = ms.lon;
                    fallback_label = if !ms.nome.is_empty() {
                        ms.nome
                    } else if !ms.citta.is_empty() {
                        ms.citta
                    } else {
                        citta_default.clone()
                    };
                } else if !ms.citta.is_empty() {
                    fallback_label = ms.citta.clone();
                    match self.geocode_citta(&ms.citta).await {
                        Ok((la, lo, nom)) => {
                            target_lat = Some(la);
                            target_lon = Some(lo);
                            fallback_label = nom;
                        }
                        Err(e) => last_error_detail = Some(format!("Geocoding: {e}")),
                    }
                } else if let Some((la, lo, nom)) = last_gps {
                    // Fallback sull'ultima posizione GPS se il nodo manuale è incompleto.
                    target_lat = Some(la);
                    target_lon = Some(lo);
                    fallback_label = nom;
                    used_cached_gps = true;
                } else {
                    fallback_label = citta_default.clone();
                    match self.geocode_citta(&citta_default).await {
                        Ok((la, lo, nom)) => {
                            target_lat = Some(la);
                            target_lon = Some(lo);
                            fallback_label = nom;
                        }
                        Err(e) => last_error_detail = Some(format!("Geocoding: {e}")),
                    }
                }
            } else if let Some((la, lo, nom)) = last_gps {
                // Riusa le coordinate GPS già risolte evitando fallimenti geocoding su frazioni locali
                target_lat = Some(la);
                target_lon = Some(lo);
                fallback_label = nom;
                used_cached_gps = true;
            } else {
                // Nessun GPS né città manuale: risolve la città predefinita dell'utente.
                fallback_label = citta_default.clone();
                match self.geocode_citta(&citta_default).await {
                    Ok((la, lo, nom)) => {
                        target_lat = Some(la);
                        target_lon = Some(lo);
                        fallback_label = nom;
                    }
                    Err(e) => last_error_detail = Some(format!("Geocoding: {e}")),
                }
            }
        }

        // Passo 2: con coordinate disponibili interroga Open-Meteo e, in caso di errore, `wttr.in`.
        if let (Some(lat), Some(lon)) = (target_lat, target_lon) {
            let url = format!(
                "{}/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,wind_speed_10m_max,sunrise,sunset&timezone=auto&forecast_days=4",
                self.open_meteo_forecast_base
            );

            let resolved_name = if let Some(ref n) = nome_arg {
                n.clone()
            } else if has_coords {
                let rev = self.reverse_geocode(lat, lon).await;
                if rev.is_empty() {
                    fallback_label.clone()
                } else {
                    rev
                }
            } else {
                fallback_label.clone()
            };
            let is_gps = has_coords || used_cached_gps;

            match self
                .fetch_json_resiliente(&url, Duration::from_secs(12), None)
                .await
            {
                Ok(data) => {
                    match parse_open_meteo_forecast_json(&data, resolved_name.clone(), is_gps) {
                        Ok(mut weather) => {
                            // Arricchimento best-effort con AQI e pollini (Open-Meteo Air Quality, zero chiavi).
                            weather.air_quality = self.fetch_air_quality(lat, lon).await;
                            if has_coords && !resolved_name.is_empty() {
                                *self.ultima_posizione_gps.lock().await =
                                    Some((lat, lon, resolved_name));
                            }
                            self.persist_weather_cache(store, &weather);
                            return weather;
                        }
                        Err(e) => {
                            last_error_detail = Some(format!("Open-Meteo: {e}"));
                        }
                    }
                }
                Err(e) => {
                    last_error_detail = Some(format!("Open-Meteo: {e}"));
                }
            }

            // Provider secondario gratuito automatico via coordinate (`wttr.in`)
            let wttr_coord_query = format!("{lat:.4},{lon:.4}");
            match self
                .fetch_wttr_weather(&wttr_coord_query, resolved_name.clone(), is_gps)
                .await
            {
                Ok(weather) => {
                    if has_coords && !resolved_name.is_empty() {
                        *self.ultima_posizione_gps.lock().await = Some((lat, lon, resolved_name));
                    }
                    self.persist_weather_cache(store, &weather);
                    return weather;
                }
                Err(wttr_err) => {
                    last_error_detail = Some(match last_error_detail {
                        Some(prev) => format!("{prev} · wttr.in: {wttr_err}"),
                        None => format!("wttr.in: {wttr_err}"),
                    });
                }
            }
        } else if !fallback_label.trim().is_empty() && fallback_label != "Posizione GPS" {
            // Se il geocoding di una città specifica fallisce, wttr.in può comunque risolverla direttamente per nome
            let city_slug = urlencoding::encode(fallback_label.trim()).into_owned();
            match self
                .fetch_wttr_weather(&city_slug, fallback_label.clone(), false)
                .await
            {
                Ok(weather) => {
                    self.persist_weather_cache(store, &weather);
                    return weather;
                }
                Err(wttr_err) => {
                    last_error_detail = Some(match last_error_detail {
                        Some(prev) => format!("{prev} · wttr.in: {wttr_err}"),
                        None => format!("wttr.in: {wttr_err}"),
                    });
                }
            }
        }

        // Se il tentativo GPS fallisce completamente su entrambi i provider, ripiega una sola volta
        // sulla città di default usando `Box::pin` perché la funzione è async ricorsiva.
        if has_coords {
            let fallback_query = format!("citta={}", urlencoding::encode(&citta_default));
            return Box::pin(self.ottieni_meteo(store, notifiche, &fallback_query)).await;
        }

        // Registra il warning nel centro notifiche prima di tentare la cache persistente offline.
        let detail = last_error_detail
            .map(|d| format!(" ({d})"))
            .unwrap_or_default();
        notifiche.registra(
            "warning",
            "Meteo",
            &format!("Dati meteo non disponibili per {fallback_label}{detail}"),
        );

        // Ultimo paracadute offline: riutilizza dati salvati negli ultimi 3 giorni (72 h)
        // segnalando esplicitamente `ok = false` e `cached = true` così la UI può mostrare
        // il badge di dato stantio senza lasciare i widget vuoti.
        if let Some(mut cached) = self.cached_weather_if_fresh(store, 72 * 3600) {
            let generic_lookup = citta_arg.is_none() && nome_arg.is_none();
            let same_city = cached.citta.eq_ignore_ascii_case(fallback_label.trim());
            if generic_lookup || same_city {
                cached.ok = false;
                cached.cached = true;
                return cached;
            }
        }

        WeatherData {
            citta: fallback_label,
            temp_c: ValoreMetrico::Testo("--".to_string()),
            feels_like_c: ValoreMetrico::Testo("--".to_string()),
            humidity: ValoreMetrico::Testo("--".to_string()),
            wind_kmph: ValoreMetrico::Testo("--".to_string()),
            desc: "Non disponibile".to_string(),
            weather_code: None,
            gps: false,
            manual: None,
            sunrise: None,
            sunset: None,
            forecast: Vec::new(),
            air_quality: None,
            ok: false,
            cached: false,
            cached_at: None,
        }
    }
}

// ============================================================================
// 4. Unit Test Meteo, Fallback Provider e Query String
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Avvia un server HTTP/1.1 locale minimale in ascolto su porta effimera per simulare
    /// risposte di Open-Meteo, Nominatim e `wttr.in` senza dipendere dalla rete internet.
    async fn spawn_mock_http_server(
        routes: Vec<(&'static str, u16, &'static str)>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let routes_cloned = routes.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    let (status, body) = routes_cloned
                        .iter()
                        .find(|(prefix, _, _)| path.starts_with(prefix))
                        .map(|(_, st, b)| (*st, *b))
                        .unwrap_or((404, "{}"));
                    let reason = if status == 200 { "OK" } else { "Error" };
                    let resp = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        (base, handle)
    }

    #[test]
    fn test_wmo_e_parse_query() {
        assert_eq!(wmo_to_info(Some(0)), ("Sereno", "113"));
        assert_eq!(wmo_to_info(Some(61)), ("Pioggia", "296"));
        assert_eq!(wmo_to_info(Some(95)), ("Temporale", "200"));
        assert_eq!(wmo_to_info(None), ("Variabile", "116"));

        let parsed = parse_query_params("?citta=Forl%C3%AC&lat=44.22&lon=12.04");
        assert_eq!(parsed.get("citta").map(String::as_str), Some("Forlì"));
        assert_eq!(parsed.get("lat").map(String::as_str), Some("44.22"));
        assert_eq!(parsed.get("lon").map(String::as_str), Some("12.04"));

        assert_eq!(parse_wttr_time_to_24h("07:17 AM").as_deref(), Some("07:17"));
        assert_eq!(parse_wttr_time_to_24h("04:48 PM").as_deref(), Some("16:48"));
        assert_eq!(parse_wttr_time_to_24h("12:05 PM").as_deref(), Some("12:05"));
        assert_eq!(parse_wttr_time_to_24h("12:10 AM").as_deref(), Some("00:10"));
    }

    #[test]
    fn test_parse_wttr_json() {
        let payload: Value = serde_json::json!({
            "current_condition": [{
                "temp_C": "18",
                "FeelsLikeC": "17",
                "humidity": "64",
                "windspeedKmph": "12",
                "weatherCode": "113"
            }],
            "weather": [
                {
                    "date": "2026-12-17",
                    "mintempC": "11",
                    "maxtempC": "19",
                    "astronomy": [{ "sunrise": "07:16 AM", "sunset": "04:48 PM" }],
                    "hourly": [{ "weatherCode": "113", "chanceofrain": "5", "windspeedKmph": "10" }]
                }
            ]
        });
        let w = parse_wttr_json(&payload, "Palermo".to_string(), false).unwrap();
        assert!(w.ok);
        assert_eq!(w.citta, "Palermo");
        assert_eq!(w.desc, "Sereno");
        assert_eq!(w.sunrise.as_deref(), Some("07:16"));
        assert_eq!(w.sunset.as_deref(), Some("16:48"));
        assert_eq!(w.forecast.len(), 1);
        assert_eq!(w.forecast[0].rain_chance, 5);
    }

    #[tokio::test]
    async fn test_fallback_wttr_quando_open_meteo_fallisce() {
        let wttr_body = r#"{
            "current_condition": [{
                "temp_C": "16",
                "FeelsLikeC": "15",
                "humidity": "68",
                "windspeedKmph": "9",
                "weatherCode": "122"
            }],
            "weather": [{
                "date": "2026-12-17",
                "mintempC": "10",
                "maxtempC": "18",
                "astronomy": [{ "sunrise": "07:17 AM", "sunset": "04:48 PM" }],
                "hourly": [{ "weatherCode": "116", "chanceofrain": "10", "windspeedKmph": "8" }]
            }]
        }"#;
        let (base, handle) = spawn_mock_http_server(vec![
            ("/v1/search", 500, r#"{"error":true}"#),
            ("/search", 500, r#"[]"#),
            ("/v1/forecast", 429, r#"{"reason":"Rate limit"}"#),
            ("/38.1166,13.3636", 200, wttr_body),
        ])
        .await;

        let dir = std::env::temp_dir().join(format!("atlas-weather-fallback-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let store = MemoriaStore::new(&dir);
        let notifiche = Arc::new(RegistroNotifiche::new());
        let svc = MeteoService::new_with_bases(
            reqwest::Client::new(),
            base.clone(),
            base.clone(),
            base.clone(),
            base.clone(),
            base,
        );

        let res = svc.ottieni_meteo(&store, &notifiche, "").await;
        assert!(res.ok, "Il fallback coordinate + wttr.in deve produrre ok=true");
        assert_eq!(res.citta, "Palermo");
        assert_eq!(res.desc, "Nuvoloso");
        assert_eq!(res.sunrise.as_deref(), Some("07:17"));
        assert_eq!(res.sunset.as_deref(), Some("16:48"));
        assert_eq!(res.forecast.len(), 1);
        assert!(!res.cached);

        let cached = svc.cached_weather_if_fresh(&store, 60).expect("cache salvata");
        assert!(cached.cached);
        assert_eq!(cached.citta, "Palermo");

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_parse_open_meteo_air_quality_json() {
        let sample = serde_json::json!({
            "current": {
                "european_aqi": 32,
                "pm2_5": 9.4,
                "pm10": 18.2,
                "ozone": 64.0,
                "grass_pollen": 22.5,
                "olive_pollen": 3.0
            }
        });
        let aq = parse_open_meteo_air_quality_json(&sample).expect("air quality valida");
        assert_eq!(aq.european_aqi, Some(32));
        assert_eq!(aq.label, "Discreta");
        assert_eq!(aq.pollen_label, "Medio");
        assert_eq!(aq.pm2_5, Some(9.4));
    }
}
