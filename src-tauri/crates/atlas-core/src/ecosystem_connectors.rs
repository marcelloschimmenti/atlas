//! ATLAS Core — Mobilità (`OSRM`), `Obsidian`, `Paperless-ngx` & Media LAN (Fase 47)
//!
//! ## Ruolo del modulo
//! Racchiude connettori **100% gratuiti, locali o senza chiavi obbligatorie** per:
//! 1. **Mobilità (`OSRM`):** stima tempo di percorrenza e distanza Casa ↔ Lavoro.
//! 2. **Vault `Obsidian` locale:** riconoscimento directory `.obsidian/` e parsing
//!    dei note Markdown con tag YAML frontmatter.
//! 3. **`Paperless-ngx` REST:** parser documenti/fatture per integrazione RAG.
//! 4. **Media LAN (`Kodi` JSON-RPC / `Jellyfin` sessions):** payload e parser locali.

use crate::storage::MemoriaStore;
use crate::types::{AtlasError, AtlasResult};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

/// Chiave `kv_meta` per le coordinate Casa ↔ Lavoro usate da OSRM e Briefing.
const META_COMMUTE_COORDS_KEY: &str = "commute_coords_v1";
/// Chiave `kv_meta` per il percorso del Vault Obsidian memorizzato.
const META_OBSIDIAN_VAULT_KEY: &str = "obsidian_vault_path_v1";

/// Coordinate Casa ↔ Lavoro persistite per il calcolo percorso OSRM.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CommuteCoords {
    pub home_lat: f64,
    pub home_lon: f64,
    pub work_lat: f64,
    pub work_lon: f64,
}

impl Default for CommuteCoords {
    fn default() -> Self {
        Self {
            home_lat: 41.9028,
            home_lon: 12.4964,
            work_lat: 41.8902,
            work_lon: 12.4922,
        }
    }
}

/// Legge da `kv_meta` le coordinate Casa ↔ Lavoro salvate.
pub fn get_commute_coords(store: &MemoriaStore) -> CommuteCoords {
    store
        .get_meta_value(META_COMMUTE_COORDS_KEY)
        .and_then(|raw| serde_json::from_str::<CommuteCoords>(&raw).ok())
        .unwrap_or_default()
}

/// Valida e salva in `kv_meta` le coordinate Casa ↔ Lavoro.
pub fn save_commute_coords(store: &MemoriaStore, coords: CommuteCoords) -> AtlasResult<CommuteCoords> {
    let valid_lat = |v: f64| v.is_finite() && (-90.0..=90.0).contains(&v);
    let valid_lon = |v: f64| v.is_finite() && (-180.0..=180.0).contains(&v);
    if !valid_lat(coords.home_lat)
        || !valid_lat(coords.work_lat)
        || !valid_lon(coords.home_lon)
        || !valid_lon(coords.work_lon)
    {
        return Err(AtlasError::Messaggio("Coordinate Casa/Lavoro fuori intervallo valido.".to_string()));
    }
    let json = serde_json::to_string(&coords)
        .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione coordinate: {e}")))?;
    store.set_meta_value(META_COMMUTE_COORDS_KEY, &json)?;
    Ok(coords)
}

/// Restituisce l'ultimo percorso Vault Obsidian salvato in `kv_meta`.
pub fn get_obsidian_vault_path(store: &MemoriaStore) -> String {
    store.get_meta_value(META_OBSIDIAN_VAULT_KEY).unwrap_or_default()
}

/// Memorizza il percorso Vault Obsidian validato in `kv_meta`.
pub fn save_obsidian_vault_path(store: &MemoriaStore, raw_path: &str) -> AtlasResult<()> {
    store.set_meta_value(META_OBSIDIAN_VAULT_KEY, raw_path.trim())?;
    Ok(())
}

// ============================================================================
// 1. Mobilità Casa ↔ Lavoro (OSRM gratuito, zero chiavi)
// ============================================================================

/// Stima percorso restituita da `router.project-osrm.org` (o server OSRM self-hosted).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TravelEstimate {
    pub duration_min: u32,
    pub distance_km: f64,
    pub summary: String,
}

/// Converte il JSON `/route/v1/driving/...` di OSRM in `TravelEstimate`.
pub fn parse_osrm_route(payload: &Value) -> Option<TravelEstimate> {
    let route = payload.pointer("/routes/0")?;
    let secs = route.get("duration").and_then(|v| v.as_f64())?;
    let meters = route.get("distance").and_then(|v| v.as_f64())?;
    let duration_min = (secs / 60.0).round().max(1.0) as u32;
    let distance_km = ((meters / 1000.0) * 10.0).round() / 10.0;
    let summary = format!("{distance_km:.1} km · ~{duration_min} min in auto");
    Some(TravelEstimate {
        duration_min,
        distance_km,
        summary,
    })
}

/// Interroga il router pubblico OSRM (100% gratuito, senza API key) tra due coordinate GPS.
pub async fn estimate_travel_osrm(
    client: &Client,
    from_lat: f64,
    from_lon: f64,
    to_lat: f64,
    to_lon: f64,
) -> AtlasResult<TravelEstimate> {
    let url = format!(
        "https://router.project-osrm.org/route/v1/driving/{from_lon:.5},{from_lat:.5};{to_lon:.5},{to_lat:.5}?overview=false"
    );
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore rete OSRM: {e}")))?;
    if !resp.status().is_success() {
        return Err(AtlasError::Messaggio(format!(
            "OSRM ha risposto HTTP {}.",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("JSON OSRM non valido: {e}")))?;
    parse_osrm_route(&json)
        .ok_or_else(|| AtlasError::Messaggio("Nessun percorso restituito da OSRM.".to_string()))
}

// ============================================================================
// 2. Vault Locale Obsidian & Paperless-ngx
// ============================================================================

/// Riepilogo essenziale di una nota Markdown dentro un vault Obsidian locale.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ObsidianNoteEntry {
    pub title: String,
    pub relative_path: String,
    pub tags: Vec<String>,
}

/// Restituisce `true` se `dir` contiene una cartella `.obsidian` (vault Obsidian valido).
pub fn is_obsidian_vault(dir: &Path) -> bool {
    dir.is_dir() && dir.join(".obsidian").is_dir()
}

/// Estrae eventuali tag inline da un frontmatter YAML minimale (`tags: [a, b]`).
fn parse_simple_frontmatter_tags(content: &str) -> Vec<String> {
    let mut lines = content.lines();
    if lines.next().map(str::trim) != Some("---") {
        return Vec::new();
    }
    for ln in lines {
        let t = ln.trim();
        if t == "---" {
            break;
        }
        if let Some(rest) = t.strip_prefix("tags:") {
            return rest
                .trim()
                .trim_matches(|c| c == '[' || c == ']')
                .split(',')
                .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    Vec::new()
}

/// Elenca fino a `max_notes` note `.md` in un vault Obsidian saltando `.obsidian/` e `.trash/`.
pub fn list_obsidian_notes(vault_dir: &Path, max_notes: usize) -> Vec<ObsidianNoteEntry> {
    let mut out = Vec::new();
    if !vault_dir.is_dir() {
        return out;
    }
    let Ok(entries) = std::fs::read_dir(vault_dir) else {
        return out;
    };
    for entry in entries.flatten() {
        if out.len() >= max_notes {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name == ".obsidian" || name == ".trash" || name.starts_with('.') {
            continue;
        }
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md") {
            let content = std::fs::read_to_string(&path).unwrap_or_default();
            let title = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&name)
                .to_string();
            out.push(ObsidianNoteEntry {
                title,
                relative_path: name,
                tags: parse_simple_frontmatter_tags(&content),
            });
        }
    }
    out
}

/// Voce documento restituita dall'API `/api/documents/` di `Paperless-ngx`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PaperlessDocSummary {
    pub id: u64,
    pub title: String,
    pub created: String,
    pub url: String,
}

/// Converte il JSON `/api/documents/` di Paperless-ngx in un elenco compatto.
pub fn parse_paperless_documents(payload: &Value, base_url: &str) -> Vec<PaperlessDocSummary> {
    let base = base_url.trim().trim_end_matches('/');
    let Some(arr) = payload.get("results").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = item.get("id").and_then(|v| v.as_u64())?;
            let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("Documento");
            let created = item.get("created_date").or_else(|| item.get("created")).and_then(|v| v.as_str()).unwrap_or("");
            Some(PaperlessDocSummary {
                id,
                title: title.to_string(),
                created: created.to_string(),
                url: format!("{base}/documents/{id}/details"),
            })
        })
        .collect()
}

// ============================================================================
// 3. Controlli Media LAN (Kodi JSON-RPC & Jellyfin)
// ============================================================================

/// Sessione multimediale attiva rilevata su un server locale Jellyfin.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JellyfinSessionSummary {
    pub device_name: String,
    pub client: String,
    pub now_playing: String,
    pub is_paused: bool,
}

/// Costruisce un payload JSON-RPC 2.0 per controllare un player Kodi in LAN.
pub fn build_kodi_rpc_payload(action: &str) -> Option<Value> {
    match action {
        "play_pause" => Some(serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "Player.PlayPause", "params": { "playerid": 1 }
        })),
        "stop" => Some(serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "Player.Stop", "params": { "playerid": 1 }
        })),
        "mute" => Some(serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "Application.SetMute", "params": { "mute": "toggle" }
        })),
        _ => None,
    }
}

/// Estrae le sessioni di riproduzione attive dall'endpoint `/Sessions` di Jellyfin.
pub fn parse_jellyfin_sessions(payload: &Value) -> Vec<JellyfinSessionSummary> {
    let Some(arr) = payload.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|s| {
            let np = s.get("NowPlayingItem")?.get("Name")?.as_str()?;
            Some(JellyfinSessionSummary {
                device_name: s.get("DeviceName").and_then(|v| v.as_str()).unwrap_or("Media").to_string(),
                client: s.get("Client").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                now_playing: np.to_string(),
                is_paused: s.pointer("/PlayState/IsPaused").and_then(|v| v.as_bool()).unwrap_or(false),
            })
        })
        .collect()
}

// ============================================================================
// 4. LG webOS SSAP & Stato Nodi Tailscale (JSON CLI)
// ============================================================================

/// Nodo remoto rilevato da `tailscale status --json` (zero dipendenze esterne).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TailscalePeerSummary {
    pub hostname: String,
    pub dns_name: String,
    pub os: String,
    pub ip: String,
    pub online: bool,
    pub is_self: bool,
}

/// Riepilogo completo della rete privata Tailscale locale.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct TailscaleStatusSummary {
    pub installed: bool,
    pub backend_state: String,
    pub peers: Vec<TailscalePeerSummary>,
}

/// Costruisce un payload JSON ufficiale **LG webOS SSAP** per comandi TV rapidi.
pub fn build_lg_webos_ssap_payload(action: &str) -> Option<Value> {
    let uri = match action {
        "play" => "ssap://media.controls/play",
        "pause" => "ssap://media.controls/pause",
        "stop" => "ssap://media.controls/stop",
        "mute" => "ssap://audio/setMute",
        "volume_up" => "ssap://audio/volumeUp",
        "volume_down" => "ssap://audio/volumeDown",
        _ => return None,
    };
    let payload = if action == "mute" {
        serde_json::json!({ "mute": true })
    } else {
        serde_json::json!({})
    };
    Some(serde_json::json!({
        "type": "request",
        "id": "atlas_ssap_1",
        "uri": uri,
        "payload": payload
    }))
}

/// Analizza l'output JSON prodotto da `tailscale status --json`.
pub fn parse_tailscale_status_json(payload: &Value) -> TailscaleStatusSummary {
    let backend_state = payload
        .get("BackendState")
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown")
        .to_string();
    let mut peers = Vec::new();
    let push_node = |node: &Value, is_self: bool, out: &mut Vec<TailscalePeerSummary>| {
        let hostname = node
            .get("HostName")
            .and_then(|v| v.as_str())
            .unwrap_or("node")
            .to_string();
        let dns_name = node
            .get("DNSName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim_end_matches('.')
            .to_string();
        let os = node.get("OS").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let ip = node
            .get("TailscaleIPs")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let online = node.get("Online").and_then(|v| v.as_bool()).unwrap_or(is_self);
        out.push(TailscalePeerSummary {
            hostname,
            dns_name,
            os,
            ip,
            online,
            is_self,
        });
    };
    if let Some(self_node) = payload.get("Self") {
        push_node(self_node, true, &mut peers);
    }
    if let Some(map) = payload.get("Peer").and_then(|v| v.as_object()) {
        for peer in map.values() {
            push_node(peer, false, &mut peers);
        }
    }
    peers.sort_by(|a, b| b.is_self.cmp(&a.is_self).then_with(|| b.online.cmp(&a.online)));
    TailscaleStatusSummary {
        installed: true,
        backend_state,
        peers,
    }
}

/// Esegue `tailscale status --json` in modo sicuro (solo desktop; fallback pulito se non installato).
pub fn probe_tailscale_cli_status() -> TailscaleStatusSummary {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let mut cmd = std::process::Command::new("tailscale");
        cmd.args(["status", "--json"]);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                if let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) {
                    return parse_tailscale_status_json(&val);
                }
            }
        }
    }
    TailscaleStatusSummary {
        installed: false,
        backend_state: "NotInstalled".to_string(),
        peers: Vec::new(),
    }
}

// ============================================================================
// 5. Unit Test
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_osrm_route() {
        let sample = serde_json::json!({
            "routes": [{ "duration": 1350.0, "distance": 18420.0 }]
        });
        let est = parse_osrm_route(&sample).expect("route valida");
        assert_eq!(est.duration_min, 23);
        assert_eq!(est.distance_km, 18.4);
    }

    #[test]
    fn test_obsidian_vault_discovery() {
        let dir = std::env::temp_dir().join(format!(
            "atlas_obsidian_test_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(dir.join(".obsidian")).unwrap();
        std::fs::write(
            dir.join("Progetto.md"),
            "---\ntags: [casa, energia]\n---\n# Note\n",
        )
        .unwrap();
        assert!(is_obsidian_vault(&dir));
        let notes = list_obsidian_notes(&dir, 10);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "Progetto");
        assert_eq!(notes[0].tags, vec!["casa", "energia"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_paperless_e_media_lan() {
        let p = serde_json::json!({
            "results": [{ "id": 42, "title": "Bolletta Luce", "created_date": "2026-12-01" }]
        });
        let docs = parse_paperless_documents(&p, "http://192.168.1.50:8000/");
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].url, "http://192.168.1.50:8000/documents/42/details");

        assert!(build_kodi_rpc_payload("play_pause").is_some());
        assert!(build_kodi_rpc_payload("unknown").is_none());

        let jf = serde_json::json!([{
            "DeviceName": "Fire TV",
            "Client": "Jellyfin Android",
            "NowPlayingItem": { "Name": "Interstellar" },
            "PlayState": { "IsPaused": true }
        }]);
        let sess = parse_jellyfin_sessions(&jf);
        assert_eq!(sess.len(), 1);
        assert_eq!(sess[0].now_playing, "Interstellar");
        assert!(sess[0].is_paused);
    }

    #[test]
    fn test_tailscale_json_e_lg_webos_ssap() {
        let ts = serde_json::json!({
            "BackendState": "Running",
            "Self": { "HostName": "atlas-pc", "DNSName": "atlas-pc.tail.ts.net.", "OS": "windows", "TailscaleIPs": ["100.64.0.1"], "Online": true },
            "Peer": {
                "p1": { "HostName": "nas-home", "DNSName": "nas.tail.ts.net.", "OS": "linux", "TailscaleIPs": ["100.64.0.2"], "Online": true },
                "p2": { "HostName": "phone", "DNSName": "phone.tail.ts.net.", "OS": "android", "TailscaleIPs": ["100.64.0.3"], "Online": false }
            }
        });
        let parsed = parse_tailscale_status_json(&ts);
        assert!(parsed.installed);
        assert_eq!(parsed.backend_state, "Running");
        assert_eq!(parsed.peers.len(), 3);
        assert!(parsed.peers[0].is_self);

        let webos = build_lg_webos_ssap_payload("pause").expect("ssap valido");
        assert_eq!(webos["uri"], "ssap://media.controls/pause");
        assert!(build_lg_webos_ssap_payload("bad").is_none());
    }

    #[test]
    fn test_commute_coords_persistence() {
        let dir = std::env::temp_dir().join(format!(
            "atlas_commute_test_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let store = MemoriaStore::new(dir.clone());
        let saved = save_commute_coords(
            &store,
            CommuteCoords {
                home_lat: 45.4642,
                home_lon: 9.19,
                work_lat: 45.48,
                work_lon: 9.21,
            },
        )
        .unwrap();
        assert_eq!(get_commute_coords(&store), saved);
        assert!(save_commute_coords(
            &store,
            CommuteCoords {
                home_lat: 120.0,
                ..saved
            }
        )
        .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
