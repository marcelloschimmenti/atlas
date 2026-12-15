//! ATLAS Core - Servizio Meteo Open-Meteo & Geocoding
//!
//! Recupera meteo attuale e previsioni 3 giorni tramite Open-Meteo (100% gratuito),
//! suggerimenti località e reverse geocoding con cache in memoria.

use crate::notifications::RegistroNotifiche;
use crate::storage::{valida_nodo_meteo, MemoriaStore};
use crate::types::{ValoreMetrico, WeatherData, WeatherForecastDay, WeatherSuggestion};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex as AsyncMutex;

// ============================================================================
// 1. Servizio Meteo & Cache Reverse Geocoding
// ============================================================================

pub struct MeteoService {
    client: reqwest::Client,
    reverse_cache: AsyncMutex<HashMap<String, String>>,
    ultima_posizione_gps: AsyncMutex<Option<(f64, f64, String)>>,
}

// ============================================================================
// 2. Helper Puri Codici WMO & Query String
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
    match val.and_then(|v| v.as_f64()) {
        Some(num) => ValoreMetrico::Intero(num.round() as i64),
        None => ValoreMetrico::Testo("--".to_string()),
    }
}

// ============================================================================
// 3. Implementazione MeteoService
// ============================================================================

impl MeteoService {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client,
            reverse_cache: AsyncMutex::new(HashMap::new()),
            ultima_posizione_gps: AsyncMutex::new(None),
        }
    }

    /** Suggerisce fino a 6 città corrispondenti alla ricerca utente tramite Open-Meteo Geocoding. */
    pub async fn suggerisci_citta(&self, query: &str) -> Vec<WeatherSuggestion> {
        let q = query.trim();
        if q.chars().count() < 2 {
            return Vec::new();
        }
        let url = format!(
            "https://geocoding-api.open-meteo.com/v1/search?name={}&count=6&language=it&format=json",
            urlencoding::encode(q)
        );
        let Ok(resp) = self.client.get(&url).timeout(Duration::from_secs(5)).send().await else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(data) = resp.json::<Value>().await else {
            return Vec::new();
        };
        let Some(results) = data.get("results").and_then(|r| r.as_array()) else {
            return Vec::new();
        };

        results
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
            "https://nominatim.openstreetmap.org/reverse?format=jsonv2&lat={lat}&lon={lon}&accept-language=it"
        );
        if let Ok(resp) = self
            .client
            .get(&nom_url)
            .header("User-Agent", "ATLAS-Assistant/2.2")
            .timeout(Duration::from_secs(4))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(data) = resp.json::<Value>().await {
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
            }
        }

        if nome.is_empty() {
            let bdc_url = format!(
                "https://api.bigdatacloud.net/data/reverse-geocode-client?latitude={lat}&longitude={lon}&localityLanguage=it"
            );
            if let Ok(resp) = self
                .client
                .get(&bdc_url)
                .timeout(Duration::from_secs(4))
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(data) = resp.json::<Value>().await {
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
            }
        }

        if !nome.is_empty() {
            let mut guard = self.reverse_cache.lock().await;
            guard.insert(key, nome.clone());
        }
        nome
    }

    async fn geocode_citta(&self, query: &str) -> Option<(f64, f64, String)> {
        let q = query.trim();
        if q.is_empty() {
            return None;
        }
        let url = format!(
            "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=it&format=json",
            urlencoding::encode(q)
        );
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let data: Value = resp.json().await.ok()?;
        let item = data.get("results")?.as_array()?.first()?;
        let lat = item.get("latitude")?.as_f64()?;
        let lon = item.get("longitude")?.as_f64()?;
        let nome = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(q)
            .trim()
            .to_string();
        Some((lat, lon, nome))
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
        let nome_arg = map.get("nome").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

        let has_coords = lat_arg.is_some() && lon_arg.is_some();
        let mut used_cached_gps = false;
        let mut target_lat = lat_arg;
        let mut target_lon = lon_arg;
        let mut fallback_label = nome_arg
            .clone()
            .unwrap_or_else(|| "Posizione GPS".to_string());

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
                    if let Some((la, lo, nom)) = self.geocode_citta(&ms.citta).await {
                        target_lat = Some(la);
                        target_lon = Some(lo);
                        fallback_label = nom;
                    }
                } else if let Some((la, lo, nom)) = last_gps {
                    target_lat = Some(la);
                    target_lon = Some(lo);
                    fallback_label = nom;
                    used_cached_gps = true;
                } else {
                    fallback_label = citta_default.clone();
                    if let Some((la, lo, nom)) = self.geocode_citta(&citta_default).await {
                        target_lat = Some(la);
                        target_lon = Some(lo);
                        fallback_label = nom;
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
                    if let Some((la, lo, nom)) = self.geocode_citta(&citta_default).await {
                        target_lat = Some(la);
                        target_lon = Some(lo);
                        fallback_label = nom;
                    }
                }
            } else {
                let q = citta_arg.unwrap().to_string();
                fallback_label = q.clone();
                if let Some((la, lo, nom)) = self.geocode_citta(&q).await {
                    target_lat = Some(la);
                    target_lon = Some(lo);
                    fallback_label = nom;
                }
            }
        }

        if let (Some(lat), Some(lon)) = (target_lat, target_lon) {
            let url = format!(
                "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,wind_speed_10m_max,sunrise,sunset&timezone=auto&forecast_days=4"
            );

            match self.client.get(&url).timeout(Duration::from_secs(8)).send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(data) = resp.json::<Value>().await {
                        let curr = data.get("current").unwrap_or(&Value::Null);
                        let nome_citta = if let Some(n) = nome_arg {
                            n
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

                        if has_coords && !nome_citta.is_empty() {
                            *self.ultima_posizione_gps.lock().await =
                                Some((lat, lon, nome_citta.clone()));
                        }

                        let (desc, wwo_code) = wmo_to_info(curr.get("weather_code").and_then(|v| v.as_i64()));
                        let daily = data.get("daily").unwrap_or(&Value::Null);
                        let times = daily.get("time").and_then(|v| v.as_array());
                        let t_min = daily.get("temperature_2m_min").and_then(|v| v.as_array());
                        let t_max = daily.get("temperature_2m_max").and_then(|v| v.as_array());
                        let d_codes = daily.get("weather_code").and_then(|v| v.as_array());
                        let d_rain = daily.get("precipitation_probability_max").and_then(|v| v.as_array());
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
                        let feels_like_c = if curr.get("apparent_temperature").and_then(|v| v.as_f64()).is_some() {
                            arrotonda_metrico(curr.get("apparent_temperature"))
                        } else {
                            temp_c.clone()
                        };

                        return WeatherData {
                            citta: nome_citta,
                            temp_c,
                            feels_like_c,
                            humidity: arrotonda_metrico(curr.get("relative_humidity_2m")),
                            wind_kmph: arrotonda_metrico(curr.get("wind_speed_10m")),
                            desc: desc.to_string(),
                            weather_code: Some(wwo_code.to_string()),
                            gps: has_coords || used_cached_gps,
                            manual: None,
                            sunrise,
                            sunset,
                            forecast,
                            ok: true,
                        };
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    notifiche.registra(
                        "warning",
                        "Meteo",
                        &format!("Servizio meteo non raggiungibile ({e})"),
                    );
                }
            }
        }

        if has_coords {
            let fallback_query = format!("citta={}", urlencoding::encode(&citta_default));
            return Box::pin(self.ottieni_meteo(store, notifiche, &fallback_query)).await;
        }

        notifiche.registra(
            "warning",
            "Meteo",
            &format!("Dati meteo non disponibili per {fallback_label}"),
        );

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
        }
    }
}

// ============================================================================
// 4. Unit Test Codici WMO & Query Meteo
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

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
    }
}
