//! ATLAS Core — Adattatori Live Secondari Domotica (Fase 32–33)
//!
//! Contiene gli adattatori estratti da `smarthome_connectors.rs` per mantenere il
//! modulo principale snello e leggibile: SmartLife/Tuya (HMAC-SHA256), Samsung
//! SmartThings, SwitchBot v1.1, BTicino/Legrand OAuth, AVE, Vimar, Tapo, EZVIZ
//! e la deduplica LAN ↔ Cloud.

use super::{normalize_base_url, secret_key, StoredConnectorMeta};
use crate::storage::MemoriaStore;
use crate::types::{AtlasError, AtlasResult, SmartHomeDevice};
use chrono::Utc;
use reqwest::Client;
use std::collections::HashMap;
use std::time::Duration;
// ============================================================================
// 3c. Adattatori Live Fase 32 — SmartLife / Tuya (HMAC-SHA256) & SmartThings
// ============================================================================

/// Codifica una slice di byte in esadecimale minuscolo senza dipendenze esterne.
pub(super) fn to_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Calcola l'hash SHA-256 esadecimale minuscolo di `data`.
pub(super) fn sha256_hex_lower(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data);
    to_hex_lower(&h.finalize())
}

/// Implementazione pura RFC 2104 di HMAC-SHA256 (riutilizzata da Tuya e SwitchBot).
pub(crate) fn hmac_sha256_bytes(key: &[u8], msg: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    const BLOCK_SIZE: usize = 64;
    let mut key_block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let mut hk = Sha256::new();
        hk.update(key);
        let digest = hk.finalize();
        key_block[..32].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let final_digest = outer.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&final_digest);
    out
}

/// Restituisce l'endpoint regionale ufficiale Tuya OpenAPI v2.0.
pub(crate) fn tuya_base_url(region: &str) -> &'static str {
    match region.trim().to_ascii_uppercase().as_str() {
        "US" => "https://openapi.tuyaus.com",
        "CN" => "https://openapi.tuyacn.com",
        "IN" => "https://openapi.tuyain.com",
        _ => "https://openapi.tuyaeu.com",
    }
}

/// Calcola la firma HMAC-SHA256 maiuscola richiesta da Tuya Cloud OpenAPI v2.0.
pub(crate) fn tuya_sign_request(
    access_id: &str,
    access_secret: &str,
    access_token: Option<&str>,
    timestamp_ms: &str,
    method: &str,
    path_with_query: &str,
    body: &str,
) -> String {
    let content_hash = sha256_hex_lower(body.as_bytes());
    let string_to_sign = format!("{method}\n{content_hash}\n\n{path_with_query}");
    let payload = format!(
        "{access_id}{}{timestamp_ms}{string_to_sign}",
        access_token.unwrap_or("")
    );
    to_hex_lower(&hmac_sha256_bytes(access_secret.as_bytes(), payload.as_bytes())).to_ascii_uppercase()
}

/// Ottiene un `access_token` Tuya valido (`GET /v1.0/token?grant_type=1`).
pub(super) async fn tuya_get_access_token(
    client: &Client,
    store: &MemoriaStore,
    meta: &StoredConnectorMeta,
) -> AtlasResult<(String, String, String, String)> {
    let region = meta
        .values
        .get("region")
        .map(|s| s.as_str())
        .unwrap_or("EU");
    let access_id = meta
        .values
        .get("access_id")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let secret = store
        .get_secret(&secret_key("tuya_smartlife", "access_secret"))
        .unwrap_or_default();
    if access_id.is_empty() || secret.trim().is_empty() {
        return Err(AtlasError::Messaggio(
            "Access ID o Access Secret SmartLife/Tuya mancanti.".into(),
        ));
    }

    let base_url = tuya_base_url(region).to_string();
    let token_path = "/v1.0/token?grant_type=1";
    let t_ms = Utc::now().timestamp_millis().to_string();
    let sign = tuya_sign_request(&access_id, secret.trim(), None, &t_ms, "GET", token_path, "");

    let resp = client
        .get(format!("{base_url}{token_path}"))
        .timeout(Duration::from_secs(10))
        .header("client_id", &access_id)
        .header("sign", sign)
        .header("t", &t_ms)
        .header("sign_method", "HMAC-SHA256")
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore rete Tuya token: {e}")))?;

    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Risposta JSON token Tuya non valida: {e}")))?;
    let token = json
        .pointer("/result/access_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            let em = json.get("msg").and_then(|v| v.as_str()).unwrap_or("verifica credenziali/quota Trial");
            AtlasError::Messaggio(format!("Tuya token rifiutato: {em}."))
        })?;

    Ok((base_url, access_id, secret.trim().to_string(), token.to_string()))
}

/// Sincronizza i dispositivi dall'API OpenAPI Tuya / SmartLife (cache anti-quota tramite rate-limit).
pub(super) async fn sync_tuya_cloud(
    client: &Client,
    store: &MemoriaStore,
    meta: &StoredConnectorMeta,
) -> AtlasResult<Vec<SmartHomeDevice>> {
    let (base_url, access_id, secret, token) = tuya_get_access_token(client, store, meta).await?;
    let path = "/v1.0/iot-01/associated-users/devices";
    let t_ms = Utc::now().timestamp_millis().to_string();
    let sign = tuya_sign_request(&access_id, &secret, Some(&token), &t_ms, "GET", path, "");

    let resp = client
        .get(format!("{base_url}{path}"))
        .timeout(Duration::from_secs(10))
        .header("client_id", &access_id)
        .header("access_token", &token)
        .header("sign", sign)
        .header("t", &t_ms)
        .header("sign_method", "HMAC-SHA256")
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore rete lista dispositivi Tuya: {e}")))?;
    if !resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "SmartLife / Tuya ha restituito HTTP {}.",
            resp.status()
        )));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("JSON dispositivi Tuya non valido: {e}")))?;
    Ok(parse_tuya_devices(&body, &base_url))
}

/// Converte il payload Tuya `/devices` in `Vec<SmartHomeDevice>`.
pub(crate) fn parse_tuya_devices(payload: &serde_json::Value, base_url: &str) -> Vec<SmartHomeDevice> {
    let now_iso = Utc::now().to_rfc3339();
    let Some(arr) = payload
        .pointer("/result/devices")
        .and_then(|v| v.as_array())
        .or_else(|| payload.get("result").and_then(|v| v.as_array()))
    else {
        return Vec::new();
    };

    arr.iter()
        .filter_map(|item| {
            let id = item.get("id").and_then(|v| v.as_str())?;
            let name = item.get("name").and_then(|v| v.as_str()).unwrap_or(id);
            let cat = item.get("category").and_then(|v| v.as_str()).unwrap_or("");
            let online = item.get("online").and_then(|v| v.as_bool()).unwrap_or(false);
            let kind = match cat {
                "dj" | "dd" | "fwd" | "dc" => "light",
                "cz" | "pc" => "plug",
                "kg" | "tdq" => "switch",
                "wk" | "kt" => "climate",
                "cl" | "clkg" => "cover",
                "fs" => "fan",
                _ => "switch",
            };
            let is_on = item
                .get("status")
                .and_then(|v| v.as_array())
                .and_then(|list| {
                    list.iter()
                        .find(|s| matches!(s.get("code").and_then(|c| c.as_str()), Some("switch_1" | "switch_led" | "switch")))
                        .and_then(|s| s.get("value").and_then(|b| b.as_bool()))
                })
                .unwrap_or(false);

            let model = item
                .get("product_name")
                .or_else(|| item.get("model"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|m| m.to_string());
            Some(SmartHomeDevice {
                id: format!("conn_tuya_smartlife_{id}"),
                name: name.to_string(),
                kind: kind.to_string(),
                protocol: "tuya_smartlife".to_string(),
                room: "SmartLife".to_string(),
                state: if !online {
                    "unavailable"
                } else if is_on {
                    "on"
                } else {
                    "off"
                }
                .to_string(),
                online,
                controllable: true,
                is_critical: false,
                brightness: None,
                temperature: None,
                device_temperature: None,
                target_temperature: None,
                power_watts: None,
                energy_wh: None,
                endpoint_url: Some(base_url.to_string()),
                entity_id: Some(id.to_string()),
                webhook_on_url: None,
                webhook_off_url: None,
                unit: None,
                model,
                updated_at: now_iso.clone(),
            })
        })
        .collect()
}


/// Sincronizza i dispositivi da Samsung SmartThings REST API v1 (BYO Token).
pub(super) async fn sync_smartthings(
    client: &Client,
    store: &MemoriaStore,
) -> AtlasResult<Vec<SmartHomeDevice>> {
    let pat = store
        .get_secret(&secret_key("smartthings", "pat_token"))
        .unwrap_or_default();
    if pat.trim().is_empty() {
        return Err(AtlasError::Messaggio(
            "Personal Access Token Samsung SmartThings mancante.".into(),
        ));
    }

    let resp = client
        .get("https://api.smartthings.com/v1/devices")
        .timeout(Duration::from_secs(10))
        .bearer_auth(pat.trim())
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore rete SmartThings: {e}")))?;

    if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
        return Err(AtlasError::Messaggio(
            "SmartThings ha rifiutato il token (verifica i limiti PAT/piani Samsung o usa il bridge gratuito Home Assistant).".into(),
        ));
    }
    if !resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "SmartThings ha restituito HTTP {}.",
            resp.status()
        )));
    }

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("JSON SmartThings non valido: {e}")))?;
    Ok(parse_smartthings_devices(&body))
}

/// Converte il payload `GET /v1/devices` di Samsung SmartThings in `Vec<SmartHomeDevice>`.
pub(crate) fn parse_smartthings_devices(payload: &serde_json::Value) -> Vec<SmartHomeDevice> {
    let now_iso = Utc::now().to_rfc3339();
    let Some(items) = payload.get("items").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let id = item.get("deviceId").and_then(|v| v.as_str())?;
            let label = item
                .get("label")
                .or_else(|| item.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or(id);
            let caps: Vec<&str> = item
                .pointer("/components/0/capabilities")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|c| c.get("id").and_then(|i| i.as_str()))
                        .collect()
                })
                .unwrap_or_default();
            let is_lock = caps.contains(&"lock");
            let kind = if is_lock {
                "lock"
            } else if caps.contains(&"thermostat") || caps.contains(&"airConditionerMode") {
                "climate"
            } else if caps.contains(&"switchLevel") {
                "light"
            } else if caps.contains(&"switch") {
                "switch"
            } else {
                "sensor"
            };
            let mfg = item
                .get("manufacturerName")
                .or_else(|| item.get("deviceManufacturerCode"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let mdl = item
                .pointer("/ocf/modelNumber")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let model = match (mfg, mdl) {
                (Some(a), Some(b)) => Some(format!("{a} {b}")),
                (Some(a), None) => Some(a.to_string()),
                (None, Some(b)) => Some(b.to_string()),
                (None, None) => None,
            };
            Some(SmartHomeDevice {
                id: format!("conn_smartthings_{id}"),
                name: label.to_string(),
                kind: kind.to_string(),
                protocol: "smartthings".to_string(),
                room: "SmartThings".to_string(),
                state: "active".to_string(),
                online: true,
                controllable: kind != "sensor",
                is_critical: is_lock,
                brightness: None,
                temperature: None,
                device_temperature: None,
                target_temperature: None,
                power_watts: None,
                energy_wh: None,
                endpoint_url: Some("https://api.smartthings.com/v1".to_string()),
                entity_id: Some(id.to_string()),
                webhook_on_url: None,
                webhook_off_url: None,
                unit: None,
                model,
                updated_at: now_iso.clone(),
            })
        })
        .collect()
}

// ============================================================================
// 3d. Adattatori Fase 33 — BTicino/Legrand, Vimar, AVE, Tapo, SwitchBot & Deduplica
// ============================================================================

/// Genera gli header `t`, `nonce` e `sign` (HMAC-SHA256 Base64) richiesti da SwitchBot API v1.1.
pub(crate) fn switchbot_sign_headers(token: &str, secret: &str) -> (String, String, String) {
    use base64::engine::general_purpose::STANDARD as B64;
    use base64::Engine;
    let t_ms = Utc::now().timestamp_millis().to_string();
    let nonce = uuid::Uuid::new_v4().to_string();
    let data = format!("{token}{t_ms}{nonce}");
    let mac = hmac_sha256_bytes(secret.as_bytes(), data.as_bytes());
    (t_ms, nonce, B64.encode(mac))
}

/// Sincronizza i dispositivi SwitchBot tramite Open API v1.1 (100% gratuita).
pub(super) async fn sync_switchbot(
    client: &Client,
    store: &MemoriaStore,
) -> AtlasResult<Vec<SmartHomeDevice>> {
    let token = store
        .get_secret(&secret_key("switchbot", "token"))
        .unwrap_or_default();
    let secret = store
        .get_secret(&secret_key("switchbot", "secret"))
        .unwrap_or_default();
    if token.trim().is_empty() || secret.trim().is_empty() {
        return Err(AtlasError::Messaggio(
            "Open Token o Secret Key SwitchBot mancanti.".into(),
        ));
    }
    let (t_ms, nonce, sign) = switchbot_sign_headers(token.trim(), secret.trim());
    let resp = client
        .get("https://api.switch-bot.com/v1.1/devices")
        .timeout(Duration::from_secs(10))
        .header("Authorization", token.trim())
        .header("t", t_ms)
        .header("nonce", nonce)
        .header("sign", sign)
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore rete SwitchBot: {e}")))?;
    if !resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "SwitchBot ha restituito HTTP {}.",
            resp.status()
        )));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("JSON SwitchBot non valido: {e}")))?;
    Ok(parse_switchbot_devices(&body))
}

/// Converte il payload `GET /v1.1/devices` di SwitchBot in `Vec<SmartHomeDevice>`.
pub(crate) fn parse_switchbot_devices(payload: &serde_json::Value) -> Vec<SmartHomeDevice> {
    let now_iso = Utc::now().to_rfc3339();
    let Some(arr) = payload
        .pointer("/body/deviceList")
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = item.get("deviceId").and_then(|v| v.as_str())?;
            let name = item.get("deviceName").and_then(|v| v.as_str()).unwrap_or(id);
            let dtype = item.get("deviceType").and_then(|v| v.as_str()).unwrap_or("");
            let (kind, controllable, is_critical) = match dtype {
                "Curtain" | "Curtain3" | "Blind Tilt" => ("cover", true, false),
                "Plug" | "Plug Mini (US)" | "Plug Mini (JP)" | "Plug Mini (EU)" => ("plug", true, false),
                "Color Bulb" | "Strip Light" | "Ceiling Light" => ("light", true, false),
                "Smart Lock" | "Smart Lock Pro" => ("lock", true, true),
                "Meter" | "MeterPlus" | "WoIOSensor" => ("sensor", false, false),
                _ => ("switch", true, false),
            };
            let model = if dtype.trim().is_empty() {
                Some("SwitchBot".to_string())
            } else {
                Some(format!("SwitchBot {}", dtype.trim()))
            };
            Some(SmartHomeDevice {
                id: format!("conn_switchbot_{id}"),
                name: name.to_string(),
                kind: kind.to_string(),
                protocol: "switchbot".to_string(),
                room: "SwitchBot".to_string(),
                state: "active".to_string(),
                online: true,
                controllable,
                is_critical,
                brightness: None,
                temperature: None,
                device_temperature: None,
                target_temperature: None,
                power_watts: None,
                energy_wh: None,
                endpoint_url: Some("https://api.switch-bot.com/v1.1".to_string()),
                entity_id: Some(id.to_string()),
                webhook_on_url: None,
                webhook_off_url: None,
                unit: None,
                model,
                updated_at: now_iso.clone(),
            })
        })
        .collect()
}

/// Sincronizza i moduli BTicino / Legrand tramite **OAuth 2.0 Netatmo Connect / Home + Control**.
pub(super) async fn sync_bticino_legrand(
    client: &Client,
    store: &MemoriaStore,
    meta: &StoredConnectorMeta,
) -> AtlasResult<Vec<SmartHomeDevice>> {
    let client_id = meta
        .values
        .get("client_id")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let client_secret = store
        .get_secret(&secret_key("bticino_legrand", "client_secret"))
        .unwrap_or_default();
    let refresh_token = store
        .get_secret(&secret_key("bticino_legrand", "refresh_token"))
        .unwrap_or_default();
    if client_id.is_empty() || client_secret.trim().is_empty() {
        return Err(AtlasError::Messaggio(
            "Client ID o Client Secret Netatmo Connect mancanti.".into(),
        ));
    }
    if refresh_token.trim().is_empty() {
        return Err(AtlasError::Messaggio(
            "Inserisci il Refresh Token OAuth 2.0 ottenuto su dev.netatmo.com (Home + Control).".into(),
        ));
    }

    let token_resp = client
        .post("https://api.netatmo.com/oauth2/token")
        .timeout(Duration::from_secs(10))
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.trim()),
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.trim()),
        ])
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore rete OAuth Netatmo/BTicino: {e}")))?;
    if !token_resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "Netatmo Connect ha rifiutato il token OAuth (HTTP {}).",
            token_resp.status()
        )));
    }
    let tok_json: serde_json::Value = token_resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Risposta OAuth Netatmo non valida: {e}")))?;
    let access_token = tok_json
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AtlasError::Messaggio("access_token assente nella risposta Netatmo.".into()))?;
    if let Some(new_rt) = tok_json.get("refresh_token").and_then(|v| v.as_str()) {
        if !new_rt.trim().is_empty() {
            let _ = store.save_secret(&secret_key("bticino_legrand", "refresh_token"), new_rt.trim());
        }
    }

    let homes_resp = client
        .get("https://api.netatmo.com/api/homesdata")
        .timeout(Duration::from_secs(10))
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore lettura homesdata BTicino/Legrand: {e}")))?;
    if !homes_resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "Netatmo Connect homesdata HTTP {}.",
            homes_resp.status()
        )));
    }
    let homes_json: serde_json::Value = homes_resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("JSON homesdata BTicino non valido: {e}")))?;
    Ok(parse_netatmo_homesdata(&homes_json))
}

/// Converte la risposta `GET /api/homesdata` di Netatmo Connect (BTicino/Legrand) in dispositivi.
pub(crate) fn parse_netatmo_homesdata(payload: &serde_json::Value) -> Vec<SmartHomeDevice> {
    let now_iso = Utc::now().to_rfc3339();
    let Some(homes) = payload.pointer("/body/homes").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for home in homes {
        let home_name = home.get("name").and_then(|v| v.as_str()).unwrap_or("Casa");
        let mut room_names = HashMap::new();
        if let Some(rooms) = home.get("rooms").and_then(|v| v.as_array()) {
            for r in rooms {
                if let (Some(rid), Some(rname)) = (
                    r.get("id").and_then(|v| v.as_str()),
                    r.get("name").and_then(|v| v.as_str()),
                ) {
                    room_names.insert(rid.to_string(), rname.to_string());
                }
            }
        }
        if let Some(modules) = home.get("modules").and_then(|v| v.as_array()) {
            for m in modules {
                let Some(id) = m.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                let name = m.get("name").and_then(|v| v.as_str()).unwrap_or(id);
                let mtype = m.get("type").and_then(|v| v.as_str()).unwrap_or("");
                let room = m
                    .get("room_id")
                    .and_then(|v| v.as_str())
                    .and_then(|rid| room_names.get(rid))
                    .cloned()
                    .unwrap_or_else(|| home_name.to_string());
                let kind = match mtype {
                    "NLL" | "NLF" | "NLFN" | "NLD" => "light",
                    "NLP" | "NLPBS" | "NLE" | "NLC" => "plug",
                    "NLV" | "NLLV" => "cover",
                    "OTH" | "BNS" | "NRV" | "NATherm1" => "climate",
                    _ => "switch",
                };
                let model = if mtype.trim().is_empty() {
                    Some("BTicino/Legrand".to_string())
                } else {
                    Some(format!("BTicino/Legrand {}", mtype.trim()))
                };
                out.push(SmartHomeDevice {
                    id: format!("conn_bticino_legrand_{id}"),
                    name: name.to_string(),
                    kind: kind.to_string(),
                    protocol: "bticino_legrand".to_string(),
                    room,
                    state: "active".to_string(),
                    online: true,
                    controllable: true,
                    is_critical: false,
                    brightness: None,
                    temperature: None,
                    device_temperature: None,
                    target_temperature: None,
                    power_watts: None,
                energy_wh: None,
                    endpoint_url: Some("https://api.netatmo.com/api".to_string()),
                    entity_id: Some(id.to_string()),
                    webhook_on_url: None,
                    webhook_off_url: None,
                    unit: None,
                    model,
                    updated_at: now_iso.clone(),
                });
            }
        }
    }
    out
}

/// Verifica raggiungibilità e legge lo stato locale del webserver **AVE Domina Smart / Plus**.
pub(super) async fn sync_ave_domina_lan(
    client: &Client,
    store: &MemoriaStore,
    meta: &StoredConnectorMeta,
) -> AtlasResult<Vec<SmartHomeDevice>> {
    let url = meta
        .values
        .get("webserver_url")
        .map(|s| normalize_base_url(s))
        .unwrap_or_default();
    if url.is_empty() {
        return Err(AtlasError::Messaggio(
            "Indirizzo IP o URL del webserver AVE mancante.".into(),
        ));
    }
    let user = meta.values.get("username").cloned().unwrap_or_default();
    let pass = store
        .get_secret(&secret_key("ave_domina", "password"))
        .unwrap_or_default();

    let mut req = client.get(&url).timeout(Duration::from_secs(5));
    if !user.trim().is_empty() {
        req = req.basic_auth(user.trim(), Some(pass.trim()));
    }
    let resp = req.send().await.map_err(|e| {
        AtlasError::Messaggio(format!(
            "Webserver AVE non raggiungibile su {url} (verifica LAN e IP): {e}"
        ))
    })?;
    if !resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "Webserver AVE ha risposto HTTP {} (verifica autologin o credenziali locali).",
            resp.status()
        )));
    }
    Ok(vec![SmartHomeDevice {
        id: "conn_ave_domina_webserver".to_string(),
        name: "AVE Domina Webserver".to_string(),
        kind: "sensor".to_string(),
        protocol: "ave_domina".to_string(),
        room: "AVE LAN".to_string(),
        state: "active".to_string(),
        online: true,
        controllable: false,
        is_critical: false,
        endpoint_url: Some(url),
        entity_id: Some("webserver".to_string()),
        updated_at: Utc::now().to_rfc3339(),
        ..Default::default()
    }])
}

/// Verifica configurazione locale del gateway **Vimar By-me Plus** / bridge HomeKit / Cloud opt-in.
pub(super) async fn sync_vimar(
    client: &Client,
    meta: &StoredConnectorMeta,
) -> AtlasResult<Vec<SmartHomeDevice>> {
    let mode = meta
        .values
        .get("mode")
        .map(|s| s.as_str())
        .unwrap_or("byme_lan");
    let host = meta
        .values
        .get("gateway_host")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if mode == "view_cloud_optin" {
        return Err(AtlasError::Messaggio(
            "Vimar non offre OAuth pubblico self-service: usa la modalità 'byme_lan' oppure HomeKit Bridge tramite Home Assistant locale.".into(),
        ));
    }
    if mode == "homekit_bridge" {
        return Err(AtlasError::Messaggio(
            "Per Vimar View Wireless via HomeKit Bridge abbina il gateway in Home Assistant locale: i dispositivi compariranno automaticamente in ATLAS.".into(),
        ));
    }
    if host.is_empty() {
        return Err(AtlasError::Messaggio("IP gateway Vimar By-me Plus mancante.".into()));
    }
    let probe_url = normalize_base_url(&host);
    let _ = client
        .get(&probe_url)
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .map_err(|e| {
            AtlasError::Messaggio(format!(
                "Gateway Vimar By-me Plus non raggiungibile su {probe_url}: {e}"
            ))
        })?;
    Ok(vec![SmartHomeDevice {
        id: "conn_vimar_gateway".to_string(),
        name: "Vimar By-me Plus Gateway".to_string(),
        kind: "sensor".to_string(),
        protocol: "vimar".to_string(),
        room: "Vimar LAN".to_string(),
        state: "active".to_string(),
        online: true,
        controllable: false,
        is_critical: false,
        endpoint_url: Some(probe_url),
        entity_id: Some("gateway".to_string()),
        updated_at: Utc::now().to_rfc3339(),
        ..Default::default()
    }])
}

/// Verifica la configurazione **TP-Link Tapo** (LAN locale / Matter consigliato vs Community opt-in).
pub(super) async fn sync_tplink_tapo(
    _client: &Client,
    meta: &StoredConnectorMeta,
) -> AtlasResult<Vec<SmartHomeDevice>> {
    let mode = meta
        .values
        .get("mode")
        .map(|s| s.as_str())
        .unwrap_or("lan_local");
    if mode == "cloud_community_optin" {
        return Err(AtlasError::Messaggio(
            "Il cloud ufficiale TP-Link Tapo OAuth è riservato a partner approvati. Usa 'lan_local' oppure abbina i dispositivi Matter in Home Assistant.".into(),
        ));
    }
    Ok(vec![SmartHomeDevice {
        id: "conn_tplink_tapo_account".to_string(),
        name: "TP-Link Tapo (Account LAN pronto)".to_string(),
        kind: "sensor".to_string(),
        protocol: "tplink_tapo".to_string(),
        room: "Tapo LAN".to_string(),
        state: "active".to_string(),
        online: true,
        controllable: false,
        is_critical: false,
        endpoint_url: None,
        entity_id: Some("account_lan".to_string()),
        updated_at: Utc::now().to_rfc3339(),
        ..Default::default()
    }])
}

/// Sincronizza telecamere e dispositivi **EZVIZ** via Open Platform gratuita o endpoint RTSP LAN.
pub(super) async fn sync_ezviz(
    client: &Client,
    store: &MemoriaStore,
    meta: &StoredConnectorMeta,
) -> AtlasResult<Vec<SmartHomeDevice>> {
    let mode = meta
        .values
        .get("mode")
        .map(|s| s.as_str())
        .unwrap_or("open_platform");
    let app_key_or_ip = meta
        .values
        .get("app_key")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let app_secret = store
        .get_secret(&secret_key("ezviz", "app_secret"))
        .unwrap_or_default();
    if app_key_or_ip.is_empty() || app_secret.trim().is_empty() {
        return Err(AtlasError::Messaggio(
            "AppKey/IP o AppSecret/Codice Verifica EZVIZ mancanti.".into(),
        ));
    }

    if mode == "rtsp_lan" {
        let host = app_key_or_ip
            .trim_start_matches("http://")
            .trim_start_matches("https://")
            .trim_end_matches('/');
        let rtsp_url = format!("rtsp://admin:<CODE>@{host}:554/ch1/main");
        return Ok(vec![SmartHomeDevice {
            id: format!("conn_ezviz_lan_{}", host.replace('.', "_")),
            name: format!("EZVIZ Camera ({host})"),
            kind: "sensor".to_string(),
            protocol: "ezviz".to_string(),
            room: "Sicurezza LAN".to_string(),
            state: "active".to_string(),
            online: true,
            controllable: false,
            is_critical: false,
            endpoint_url: Some(rtsp_url),
            entity_id: Some(host.to_string()),
            unit: Some("RTSP".to_string()),
            updated_at: Utc::now().to_rfc3339(),
            ..Default::default()
        }]);
    }

    // Autenticazione ufficiale EZVIZ Open Platform (`open.ezvizlife.com`).
    let tok_resp = client
        .post("https://open.ezvizlife.com/api/lapp/token/get")
        .timeout(Duration::from_secs(10))
        .form(&[
            ("appKey", app_key_or_ip.as_str()),
            ("appSecret", app_secret.trim()),
        ])
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore rete EZVIZ Open Platform: {e}")))?;
    let tok_json: serde_json::Value = tok_resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("JSON token EZVIZ non valido: {e}")))?;
    let access_token = tok_json
        .pointer("/data/accessToken")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            let msg = tok_json
                .get("msg")
                .and_then(|v| v.as_str())
                .unwrap_or("verifica AppKey e AppSecret su open.ezvizlife.com");
            AtlasError::Messaggio(format!("EZVIZ token rifiutato: {msg}."))
        })?;

    let list_resp = client
        .post("https://open.ezvizlife.com/api/lapp/device/list")
        .timeout(Duration::from_secs(10))
        .form(&[("accessToken", access_token), ("pageStart", "0"), ("pageSize", "50")])
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore lettura dispositivi EZVIZ: {e}")))?;
    let list_json: serde_json::Value = list_resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("JSON lista dispositivi EZVIZ non valido: {e}")))?;
    Ok(parse_ezviz_devices(&list_json))
}

/// Converte il payload `POST /api/lapp/device/list` di EZVIZ Open Platform in `Vec<SmartHomeDevice>`.
pub(crate) fn parse_ezviz_devices(payload: &serde_json::Value) -> Vec<SmartHomeDevice> {
    let now_iso = Utc::now().to_rfc3339();
    let Some(arr) = payload.get("data").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let serial = item.get("deviceSerial").and_then(|v| v.as_str())?;
            let name = item
                .get("deviceName")
                .and_then(|v| v.as_str())
                .unwrap_or(serial);
            let online = item.get("status").and_then(|v| v.as_i64()).unwrap_or(0) == 1;
            let model = item
                .get("deviceType")
                .and_then(|v| v.as_str())
                .unwrap_or("Camera");
            Some(SmartHomeDevice {
                id: format!("conn_ezviz_{serial}"),
                name: name.to_string(),
                kind: "sensor".to_string(),
                protocol: "ezviz".to_string(),
                room: "Sicurezza EZVIZ".to_string(),
                state: if online { "active" } else { "unavailable" }.to_string(),
                online,
                controllable: false,
                is_critical: false,
                endpoint_url: Some("https://open.ezvizlife.com".to_string()),
                entity_id: Some(serial.to_string()),
                unit: Some(model.to_string()),
                model: Some(format!("EZVIZ {model}")),
                updated_at: now_iso.clone(),
                ..Default::default()
            })
        })
        .collect()
}

/// Deduplica una lista aggregata di dispositivi domotici privilegiando sempre la sorgente
/// più veloce e affidabile (`LAN / Home Assistant` > `Cloud ufficiale` > `BYO / Community`).
pub(crate) fn deduplicate_smarthome_devices(devices: Vec<SmartHomeDevice>) -> Vec<SmartHomeDevice> {
    fn source_priority(protocol: &str) -> u8 {
        match protocol {
            "home_assistant" | "hue" | "shelly" | "wled" | "tasmota" | "ave_domina" | "vimar" => 3,
            "shelly_cloud" | "lg_thinq" | "bticino_legrand" | "switchbot" => 2,
            _ => 1,
        }
    }

    let mut chosen: HashMap<String, SmartHomeDevice> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for dev in devices {
        let key = format!(
            "{}::{}",
            dev.kind.trim().to_ascii_lowercase(),
            dev.name
                .trim()
                .to_ascii_lowercase()
                .replace("shelly ", "")
        );
        if let Some(prev) = chosen.get(&key) {
            if source_priority(&dev.protocol) > source_priority(&prev.protocol) {
                chosen.insert(key, dev);
            }
        } else {
            order.push(key.clone());
            chosen.insert(key, dev);
        }
    }
    order.into_iter().filter_map(|k| chosen.remove(&k)).collect()
}

