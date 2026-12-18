//! ATLAS Core - Servizio Meteo Open-Meteo, Fallback wttr.in & Geocoding
//!
//! Recupera meteo attuale e previsioni 3 giorni tramite Open-Meteo (100% gratuito),
//! con client HTTP/1.1 resiliente, fallback geografico Nominatim/tabella locale,
//! provider secondario gratuito (`wttr.in`) e reverse geocoding con cache in memoria.

use crate::notifications::RegistroNotifiche;
use crate::storage::{valida_nodo_meteo, MemoriaStore};
use crate::types::{ValoreMetrico, WeatherData, WeatherForecastDay, WeatherSuggestion};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex as AsyncMutex;

// ============================================================================
// 1. Costanti di Configurazione & Struct Servizio Meteo
// ============================================================================

const OPEN_METEO_FORECAST_BASE: &str = "https://api.open-meteo.com";
const OPEN_METEO_GEO_BASE: &str = "https://geocoding-api.open-meteo.com";
const NOMINATIM_BASE: &str = "https://nominatim.openstreetmap.org";
const BIGDATACLOUD_BASE: &str = "https://api.bigdatacloud.net";
const WTTR_BASE: &str = "https://wttr.in";
const ATLAS_WEATHER_UA: &str = "ATLAS-Assistant/5.0 (weather-module)";
const META_WEATHER_CACHE_KEY: &str = "atlas_weather_cache_v1";

#[derive(serde::Serialize, serde::Deserialize)]
struct WeatherCacheSnapshot {
    saved_at_epoch: i64,
    weather: WeatherData,
}

pub struct MeteoService {
    client: reqwest::Client,
    http_client: reqwest::Client,
    reverse_cache: AsyncMutex<HashMap<String, String>>,
    ultima_posizione_gps: AsyncMutex<Option<(f64, f64, String)>>,
    open_meteo_forecast_base: String,
    open_meteo_geo_base: String,
    nominatim_base: String,
    bigdatacloud_base: String,
    wttr_base: String,
}

// ============================================================================
// 2. Helper Puri Codici Meteo, Query String, Orari & Parser JSON
// ============================================================================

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

fn parse_query_params(params: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in params.trim_start_matches('?').split('&') {
        if pair.is_empty() {
            continue;
        }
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

/** Converte un orario `HH:MM AM/PM` o `HH:MM` in formato 24h `HH:MM` per il calcolo alba/tramonto. */
fn parse_wttr_time_to_24h(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("no sunrise") || trimmed.eq_ignore_ascii_case("no sunset") {
        return None;
    }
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
    if minute > 59 || hour > 23 {
        return None;
    }
    if is_am {
        if hour == 12 {
            hour = 0;
        }
    } else if is_pm && hour < 12 {
        hour += 12;
    }
    Some(format!("{hour:02}:{minute:02}"))
}

/** Coordinate di emergenza per grandi città note quando entrambi i servizi geocoding sono offline. */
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

/** Estrae la struttura `WeatherData` dal payload JSON Open-Meteo `/v1/forecast`. */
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
        ok: true,
        cached: false,
        cached_at: None,
    })
}

/** Estrae la struttura `WeatherData` dal payload JSON gratuito `wttr.in/?format=j1` usato come fallback. */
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
        ok: true,
        cached: false,
        cached_at: None,
    })
}

// ============================================================================
// 3. Implementazione MeteoService
// ============================================================================

impl MeteoService {
    /** Crea il servizio meteo dotandolo di un client HTTP/1.1 dedicato resistente ai proxy/VPN. */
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

    /** Esegue una GET JSON con HTTP/1.1 prioritario e fallback sul client condiviso in caso di errore di rete. */
    async fn fetch_json_resiliente(
        &self,
        url: &str,
        timeout: Duration,
        user_agent: Option<&str>,
    ) -> Result<Value, String> {
        let mut last_err = String::new();
        for (idx, cli) in [&self.http_client, &self.client].iter().enumerate() {
            let mut req = cli
                .get(url)
                .header("Accept", "application/json")
                .header("Accept-Encoding", "identity")
                .timeout(timeout);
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

    /** Suggerisce fino a 6 città corrispondenti alla ricerca utente (Open-Meteo + fallback Nominatim). */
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

    async fn reverse_geocode(&self, lat: f64, lon: f64) -> String {
        let key = format!("{lat:.3},{lon:.3}");
        {
            let guard = self.reverse_cache.lock().await;
            if let Some(cached) = guard.get(&key) {
                return cached.clone();
            }
        }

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

    /** Salva in SQLite `kv_meta` l'ultimo snapshot meteo valido per uso offline/proattivo. */
    fn persist_weather_cache(&self, store: &MemoriaStore, weather: &WeatherData) {
        if !weather.ok {
            return;
        }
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

    /** Restituisce l'ultimo meteo salvato in SQLite se più recente di `max_age_secs` marcandolo `cached = true`. */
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

    /** Recupera il meteo corrente e le previsioni 3 giorni usando query string (`lat`, `lon`, `citta`, `nome`). */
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

        if !has_coords {
            let imp = store.impostazioni();
            let meteo_salvato = valida_nodo_meteo(&imp.meteo);
            if citta_arg.is_none()
                && meteo_salvato.as_ref().map(|m| m.modo.as_str()) == Some("manuale")
            {
                let ms = meteo_salvato.unwrap();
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
            } else if citta_arg.is_none() {
                if let Some((la, lo, nom)) = last_gps {
                    // Riusa le coordinate GPS già risolte evitando fallimenti geocoding su frazioni locali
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
            } else {
                let q = citta_arg.unwrap().to_string();
                fallback_label = q.clone();
                match self.geocode_citta(&q).await {
                    Ok((la, lo, nom)) => {
                        target_lat = Some(la);
                        target_lon = Some(lo);
                        fallback_label = nom;
                    }
                    Err(e) => last_error_detail = Some(format!("Geocoding: {e}")),
                }
            }
        }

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
                        Ok(weather) => {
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

        if has_coords {
            let fallback_query = format!("citta={}", urlencoding::encode(&citta_default));
            return Box::pin(self.ottieni_meteo(store, notifiche, &fallback_query)).await;
        }

        let detail = last_error_detail
            .map(|d| format!(" ({d})"))
            .unwrap_or_default();
        notifiche.registra(
            "warning",
            "Meteo",
            &format!("Dati meteo non disponibili per {fallback_label}{detail}"),
        );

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
            ok: false,
            cached: false,
            cached_at: None,
        }
    }
}

// ============================================================================
// 4. Unit Test Meteo, Fallback Provider & Query String
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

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
}
