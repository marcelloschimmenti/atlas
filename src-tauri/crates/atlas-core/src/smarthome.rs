//! ATLAS Core - Servizio Domotica & Smart Home (Fase 9)
//!
//! ## Ruolo del modulo
//! Gestisce dispositivi e scene domestiche in modo locale e 100% gratuito, unificando
//! in un modello normalizzato (`SmartHomeDevice`) sia le entità provenienti da Home Assistant
//! sia i dispositivi LAN diretti configurati manualmente dall'utente. Include inoltre la
//! generazione di un blocco compatto di stato casa da iniettare nel system prompt dell'AI.
//!
//! ## Protocolli supportati
//! - **Home Assistant REST API:** `GET /api/states` e `POST /api/services/<domain>/<service>`
//!   con autenticazione Bearer Long-Lived Access Token.
//! - **Shelly (Gen2 + Gen1):** tenta prima RPC Gen2 (`POST /rpc/Switch.Set`) con fallback
//!   automatico all'endpoint HTTP legacy Gen1 (`GET /relay/0?turn=on|off`).
//! - **Philips Hue Bridge (API v1 locale):** lettura luci (`GET /api/<key>/lights`) e comando
//!   (`PUT /api/<key>/lights/<id>/state`) con scala luminosità `1..=254`.
//! - **WLED:** controllo JSON locale (`POST /json/state`) con scala luminosità `0..=255`.
//! - **Tasmota:** comandi HTTP query-string (`GET /cm?cmnd=Power%20...` o `Dimmer%20N`).
//! - **Webhook HTTP generici:** `POST` con payload JSON descrittivo verso URL on/off o unico.
//!
//! ## Modello di sicurezza e guardrail critici
//! - **Segreti nel Vault:** il token Home Assistant e la API key Philips Hue sono salvati
//!   esclusivamente nel Vault cifrato AES-256-GCM; `get_config` espone solo flag booleani
//!   (`ha_token_saved`, `hue_key_saved`), mai i valori in chiaro.
//! - **Conferma esplicita per dispositivi critici:** serrature (`lock`), allarmi (`alarm`) e
//!   comandi sensibili (`unlock`, `disarm`, `arm`) sono bloccati se `require_confirm_critical`
//!   è attivo e `confirmed == false`. Lato prompt AI, `parse_pending_smarthome_action` li
//!   intercetta convertendoli in `PendingAction` soggette ad approvazione utente in chat.
//! - **Resilienza offline:** un errore di rete o un Hue Bridge momentaneamente spento non
//!   impedisce la visualizzazione e il controllo degli altri dispositivi locali.

use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, PendingAction, SmartHomeCommandResult, SmartHomeConfig,
    SmartHomeConfigPatch, SmartHomeDevice, SmartHomeDeviceEnergy, SmartHomeEnergyAlert,
    SmartHomeEnergyPoint, SmartHomeEnergySummary, SmartHomeScene, SmartHomeState,
    WorkspaceActionResult,
};
use chrono::{Duration as ChronoDuration, Local, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

// ============================================================================
// 1. Costanti di Configurazione & Storage
// ============================================================================

/// Chiave metadati in `MemoriaStore` per la configurazione domotica non sensibile.
const META_SMARTHOME_CONFIG: &str = "smarthome_config_v1";
/// Chiave metadati per la lista dei dispositivi domotici personalizzati o alias locali.
const META_SMARTHOME_DEVICES: &str = "smarthome_custom_devices_v1";
/// Chiave metadati per l'elenco delle scene/routine multi-step definite dall'utente.
const META_SMARTHOME_SCENES: &str = "smarthome_scenes_v1";
/// Chiave metadati per gli override persistenti di nome e stanza (rinomina a prova di re-sync).
const META_SMARTHOME_ALIASES: &str = "smarthome_device_aliases_v1";
/// Chiave metadati per lo storico energetico giornaliero (ritenzione 14 giorni, grafico 7gg).
const META_SMARTHOME_ENERGY_LEDGER: &str = "smarthome_energy_ledger_v1";
/// Chiave metadati per il cooldown anti-spam degli alert termici/contatore (`15 min`).
const META_SMARTHOME_ALERT_COOLDOWN: &str = "smarthome_alert_cooldown_v1";
/// Soglia predefinita del contatore domestico italiano (3 kW = 3000 W).
const DEFAULT_POWER_LIMIT_WATTS: u32 = 3000;
/// Tariffa elettrica predefinita (`€/kWh`) per la stima della spesa giornaliera.
const DEFAULT_ENERGY_PRICE_EUR_KWH: f64 = 0.25;
/// Soglia di attenzione predefinita per la temperatura interna chip (`°C`).
const DEFAULT_DEVICE_TEMP_WARN_C: f64 = 75.0;
/// Soglia critica fissa per la temperatura interna chip (10°C sotto il cutoff Shelly a 95°C).
const DEVICE_TEMP_CRITICAL_C: f64 = 85.0;
/// Intervallo minimo di cooldown tra due notifiche identiche di carico o temperatura (secondi).
const ALERT_COOLDOWN_SECS: i64 = 900;
/// Finestra massima (in secondi) per l'integrazione trapezoidale `W -> Wh` (evita salti dopo sospensione PC).
const MAX_INTEGRATION_GAP_SECS: i64 = 600;
/// Numero di giorni conservati nel ledger energetico in SQLite `kv_meta`.
const ENERGY_LEDGER_RETENTION_DAYS: i64 = 14;
/// Numero massimo di dispositivi inclusi nel blocco system prompt AI per contenere i token.
const MAX_PROMPT_DEVICES: usize = 24;
/// Timeout HTTP in secondi per le richieste verso Home Assistant e dispositivi LAN locali.
const HTTP_TIMEOUT_SECS: u64 = 6;

// ============================================================================
// 2. Strutture Interne Persistenti
// ============================================================================

/// Override personalizzato di nome e stanza per un dispositivo domotico (manuale, connettore o HA).
///
/// Salvato separatamente in `META_SMARTHOME_ALIASES` così da sopravvivere automaticamente a
/// ogni successiva risincronizzazione dei connettori cloud o di Home Assistant.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub(crate) struct DeviceAliasOverride {
    /// Nome personalizzato scelto dall'utente.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Stanza personalizzata scelta dall'utente.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<String>,
    /// Tipologia personalizzata scelta dall'utente (`light`, `switch`, `plug`, `cover`, `climate`, ecc.).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// Configurazione domotica serializzata in chiaro nei metadati di `MemoriaStore`.
///
/// Non contiene segreti: token Home Assistant e API key Hue risiedono nel Vault cifrato.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct SmartHomeStoredConfig {
    /// Abilita la sincronizzazione verso Home Assistant e Philips Hue Bridge.
    enabled: bool,
    /// URL base di Home Assistant normalizzato senza `/` finale (es. `http://homeassistant.local:8123`).
    ha_url: String,
    /// Indirizzo base del Philips Hue Bridge normalizzato con schema `http://` o `https://`.
    hue_bridge_ip: String,
    /// Se `true`, richiede conferma esplicita utente per serrature, allarmi e comandi critici.
    require_confirm_critical: bool,
    /// Intervallo di aggiornamento automatico in secondi (`0` = solo manuale, altrimenti `5..=3600`).
    auto_refresh_sec: u32,
    /// Soglia contatore domestico in Watt (`0` = disabilitata, altrimenti `100..=50000`).
    power_limit_watts: u32,
    /// Tariffa stimata in `€/kWh`.
    energy_price_eur_kwh: f64,
    /// Soglia di attenzione per la temperatura interna del dispositivo (`°C`).
    device_temp_warn_c: f64,
}

impl Default for SmartHomeStoredConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            ha_url: String::new(),
            hue_bridge_ip: String::new(),
            require_confirm_critical: true,
            auto_refresh_sec: 15,
            power_limit_watts: DEFAULT_POWER_LIMIT_WATTS,
            energy_price_eur_kwh: DEFAULT_ENERGY_PRICE_EUR_KWH,
            device_temp_warn_c: DEFAULT_DEVICE_TEMP_WARN_C,
        }
    }
}

/// Snapshot persistito per singolo dispositivo utile al calcolo incrementale dei `Wh`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct EnergyDeviceState {
    last_wh: Option<f64>,
    last_watts: f64,
    last_ts_ms: i64,
}

/// Ledger giornaliero compatto dei consumi energetici salvato in `kv_meta`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct EnergyLedger {
    /// Mappa `YYYY-MM-DD -> SmartHomeEnergyPoint`.
    daily: BTreeMap<String, SmartHomeEnergyPoint>,
    /// Data corrente (`YYYY-MM-DD`) cui si riferisce `device_wh_today`.
    today_date: String,
    /// Consumo cumulato giornaliero (`Wh`) per `device_id`.
    device_wh_today: HashMap<String, f64>,
    /// Ultima lettura per dispositivo usata per calcolare delta `Wh`.
    devices: HashMap<String, EnergyDeviceState>,
}

// ============================================================================
// 3. Servizio Principale SmartHomeService
// ============================================================================

/// Orchestratore stateless per configurazione, stato aggregato, comandi e scene Smart Home.
#[derive(Clone)]
pub struct SmartHomeService {
    /// Client HTTP riutilizzabile condiviso da `AtlasCore` (connection pooling e TLS).
    client: Client,
}

impl SmartHomeService {
    /// Inizializza il servizio domotica riusando il client HTTP condiviso di `AtlasCore`.
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// Restituisce la configurazione pubblica (con soli flag booleani per i segreti nel Vault).
    ///
    /// I valori effettivi di `home_assistant_token` e `hue_api_key` non lasciano mai il backend.
    pub fn get_config(&self, store: &MemoriaStore) -> SmartHomeConfig {
        let stored = load_stored_config(store);
        let vault = store.get_vault_secrets();
        SmartHomeConfig {
            enabled: stored.enabled,
            ha_url: stored.ha_url,
            ha_token_saved: !vault.home_assistant_token.trim().is_empty(),
            hue_bridge_ip: stored.hue_bridge_ip,
            hue_key_saved: !vault.hue_api_key.trim().is_empty(),
            require_confirm_critical: stored.require_confirm_critical,
            auto_refresh_sec: normalize_refresh_sec(stored.auto_refresh_sec),
            power_limit_watts: normalize_power_limit(stored.power_limit_watts),
            energy_price_eur_kwh: normalize_energy_price(stored.energy_price_eur_kwh),
            device_temp_warn_c: normalize_temp_warn(stored.device_temp_warn_c),
        }
    }

    /// Aggiorna preferenze domotica (semantica patch) e salva eventuali token cifrati nel Vault.
    ///
    /// Solo i campi `Some(...)` presenti in `patch` vengono sovrascritti; i token vengono scritti
    /// nel Vault cifrato solo se forniti esplicitamente, evitando riscritture inutili su disco.
    pub fn update_config(
        &self,
        store: &MemoriaStore,
        patch: &SmartHomeConfigPatch,
    ) -> AtlasResult<SmartHomeConfig> {
        let mut stored = load_stored_config(store);
        if let Some(enabled) = patch.enabled {
            stored.enabled = enabled;
        }
        if let Some(ref url) = patch.ha_url {
            stored.ha_url = normalize_base_url(url);
        }
        if let Some(ref ip) = patch.hue_bridge_ip {
            stored.hue_bridge_ip = normalize_host_or_url(ip);
        }
        if let Some(confirm) = patch.require_confirm_critical {
            stored.require_confirm_critical = confirm;
        }
        if let Some(sec) = patch.auto_refresh_sec {
            stored.auto_refresh_sec = normalize_refresh_sec(sec);
        }
        if let Some(limit) = patch.power_limit_watts {
            stored.power_limit_watts = normalize_power_limit(limit);
        }
        if let Some(price) = patch.energy_price_eur_kwh {
            stored.energy_price_eur_kwh = normalize_energy_price(price);
        }
        if let Some(temp_warn) = patch.device_temp_warn_c {
            stored.device_temp_warn_c = normalize_temp_warn(temp_warn);
        }

        // Isola i segreti nel Vault cifrato, aggiornandolo solo quando almeno una chiave è nel patch.
        let ha_token_patch = patch.ha_token.as_ref().map(|s| s.trim().to_string());
        let hue_key_patch = patch.hue_api_key.as_ref().map(|s| s.trim().to_string());
        if ha_token_patch.is_some() || hue_key_patch.is_some() {
            store.update_vault_secrets(|vault| {
                if let Some(ref tok) = ha_token_patch {
                    vault.home_assistant_token = tok.clone();
                }
                if let Some(ref key) = hue_key_patch {
                    vault.hue_api_key = key.clone();
                }
            })?;
        }

        save_stored_config(store, &stored)?;
        Ok(self.get_config(store))
    }

    /// Esegue il **pairing automatico locale** con un Philips Hue Bridge (API v1 gratuita).
    ///
    /// Flusso guidato per utenti non esperti:
    /// 1. l'utente preme il tasto fisico rotondo sul Philips Hue Bridge;
    /// 2. entro 30 secondi ATLAS invia `POST {base}/api` con `{"devicetype":"atlas_assistant#local"}`;
    /// 3. in caso di successo salva IP e chiave generata esclusivamente nel Vault AES-256-GCM
    ///    (`hue_api_key`), senza mai restituire la chiave in chiaro al frontend.
    pub async fn pair_hue_bridge(
        &self,
        store: &MemoriaStore,
        bridge_ip: &str,
    ) -> AtlasResult<SmartHomeConfig> {
        let base = normalize_host_or_url(bridge_ip);
        if base.is_empty() {
            return Err(AtlasError::Messaggio(
                "Inserisci o rileva prima l'indirizzo IP del Philips Hue Bridge.".to_string(),
            ));
        }
        let endpoint = format!("{base}/api");
        let resp = self
            .client
            .post(&endpoint)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .json(&json!({ "devicetype": "atlas_assistant#local" }))
            .send()
            .await
            .map_err(|e| {
                AtlasError::Messaggio(format!(
                    "Philips Hue Bridge non raggiungibile su {base} (verifica che PC/telefono siano sulla stessa Wi-Fi): {e}"
                ))
            })?;
        let body: Value = resp.json().await.map_err(|e| {
            AtlasError::Messaggio(format!("Risposta non valida dal Philips Hue Bridge: {e}"))
        })?;
        let key = parse_hue_pair_response(&body)?;
        self.update_config(
            store,
            &SmartHomeConfigPatch {
                enabled: Some(true),
                hue_bridge_ip: Some(base),
                hue_api_key: Some(key),
                ..Default::default()
            },
        )
    }

    /// Scambia il codice OAuth 2.0 / IndieAuth restituito dal login browser di **Home Assistant**
    /// (`POST {ha_url}/auth/token`) e salva il token nel Vault locale cifrato.
    ///
    /// Accetta sia il solo codice sia l'intero URL di redirect contenente `?code=...` così
    /// l'utente non deve estrarlo manualmente.
    pub async fn exchange_ha_oauth_code(
        &self,
        store: &MemoriaStore,
        ha_url: &str,
        client_id: &str,
        raw_code_or_url: &str,
    ) -> AtlasResult<SmartHomeConfig> {
        let base = normalize_base_url(ha_url);
        if base.is_empty() {
            return Err(AtlasError::Messaggio(
                "Inserisci prima l'indirizzo del tuo Home Assistant (es. http://homeassistant.local:8123)."
                    .to_string(),
            ));
        }
        if !base.starts_with("http://") && !base.starts_with("https://") {
            return Err(AtlasError::Messaggio(
                "L'indirizzo Home Assistant deve iniziare con http:// o https://.".to_string(),
            ));
        }
        let code = extract_ha_oauth_code(raw_code_or_url).ok_or_else(|| {
            AtlasError::Messaggio(
                "Codice OAuth Home Assistant non valido: incolla l'URL completo di ritorno o il parametro code."
                    .to_string(),
            )
        })?;
        let cid = if client_id.trim().is_empty() {
            "http://127.0.0.1:47821/"
        } else {
            client_id.trim()
        };
        let resp = self
            .client
            .post(format!("{base}/auth/token"))
            .timeout(Duration::from_secs(10))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("client_id", cid),
            ])
            .send()
            .await
            .map_err(|e| {
                AtlasError::Messaggio(format!("Errore rete scambio token Home Assistant: {e}"))
            })?;
        let status = resp.status();
        let body: Value = resp.json().await.map_err(|e| {
            AtlasError::Messaggio(format!("Risposta token Home Assistant non valida: {e}"))
        })?;
        if !status.is_success() {
            let err_desc = body
                .get("error_description")
                .or_else(|| body.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("codice scaduto o client_id non corrispondente");
            return Err(AtlasError::Messaggio(format!(
                "Home Assistant ha rifiutato il login OAuth (HTTP {status}: {err_desc})."
            )));
        }
        let access_token = body
            .get("access_token")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AtlasError::Messaggio(
                    "access_token mancante nella risposta OAuth di Home Assistant.".to_string(),
                )
            })?;

        self.update_config(
            store,
            &SmartHomeConfigPatch {
                enabled: Some(true),
                ha_url: Some(base),
                ha_token: Some(access_token.to_string()),
                ..Default::default()
            },
        )
    }

    /// Carica tutti i dispositivi locali personalizzati salvati dall'utente in `MemoriaStore`.
    pub fn list_custom_devices(&self, store: &MemoriaStore) -> Vec<SmartHomeDevice> {
        load_custom_devices(store)
    }

    /// Crea o aggiorna un dispositivo domotico locale (Shelly, Hue, WLED, Tasmota, Webhook o alias HA).
    ///
    /// Normalizza `kind`, `protocol`, `room`, `state`, rimuove stringhe opzionali vuote portandole
    /// a `None`, impone `is_critical = true` per serrature e allarmi e calcola un ID stabile se mancante.
    pub fn upsert_device(
        &self,
        store: &MemoriaStore,
        mut device: SmartHomeDevice,
    ) -> AtlasResult<SmartHomeDevice> {
        let name = device.name.trim().to_string();
        if name.is_empty() {
            return Err(AtlasError::Messaggio(
                "Inserisci un nome valido per il dispositivo.".to_string(),
            ));
        }
        device.name = name;
        device.kind = normalize_device_kind(&device.kind);
        device.protocol = normalize_protocol(&device.protocol);
        device.room = if device.room.trim().is_empty() {
            "Casa".to_string()
        } else {
            device.room.trim().to_string()
        };
        if device.state.trim().is_empty() {
            device.state = "off".to_string();
        }
        // Guardrail monotono: un dispositivo `lock` o `alarm` resta sempre critico anche se il client invia `false`.
        device.is_critical = device.is_critical || is_critical_kind(&device.kind);
        device.controllable = device.kind != "sensor";
        device.online = true;
        device.updated_at = now_iso();
        if device.id.trim().is_empty() {
            device.id = make_device_id(&device.protocol, &device.name, device.entity_id.as_deref());
        } else {
            device.id = device.id.trim().to_string();
        }

        // Converte stringhe vuote o solo spazi in `None` per semplificare i fallback dei connettori.
        if let Some(ref url) = device.endpoint_url {
            let trimmed = url.trim().to_string();
            device.endpoint_url = if trimmed.is_empty() { None } else { Some(trimmed) };
        }
        if let Some(ref ent) = device.entity_id {
            let trimmed = ent.trim().to_string();
            device.entity_id = if trimmed.is_empty() { None } else { Some(trimmed) };
        }
        if let Some(ref u) = device.webhook_on_url {
            let trimmed = u.trim().to_string();
            device.webhook_on_url = if trimmed.is_empty() { None } else { Some(trimmed) };
        }
        if let Some(ref u) = device.webhook_off_url {
            let trimmed = u.trim().to_string();
            device.webhook_off_url = if trimmed.is_empty() { None } else { Some(trimmed) };
        }
        if let Some(ref m) = device.model {
            let trimmed = m.trim().to_string();
            device.model = if trimmed.is_empty() { None } else { Some(trimmed) };
        }

        let mut list = load_custom_devices(store);
        let is_connector_device = device.id.starts_with("conn_")
            || matches!(
                device.protocol.as_str(),
                "shelly_cloud"
                    | "lg_thinq"
                    | "tuya_smartlife"
                    | "smartthings"
                    | "bticino_legrand"
                    | "vimar"
                    | "ave_domina"
                    | "tplink_tapo"
                    | "switchbot"
                    | "ezviz"
            );

        // Registra sempre l'override persistente per i dispositivi di connettori o Home Assistant,
        // in modo che le future sincronizzazioni preservino nome e stanza scelti dall'utente.
        if is_connector_device || device.protocol == "home_assistant" {
            let mut aliases = load_device_aliases(store);
            aliases.insert(
                device.id.clone(),
                DeviceAliasOverride {
                    name: Some(device.name.clone()),
                    room: Some(device.room.clone()),
                    kind: Some(device.kind.clone()),
                },
            );
            save_device_aliases(store, &aliases)?;
        }

        if let Some(existing) = list.iter_mut().find(|d| d.id == device.id) {
            // Preserva attributi live (temperatura, potenza, luminosità, stato) se non ridefiniti.
            let mut merged = existing.clone();
            merged.name = device.name.clone();
            merged.room = device.room.clone();
            merged.kind = device.kind.clone();
            merged.is_critical = device.is_critical || is_critical_kind(&merged.kind);
            merged.controllable = merged.kind != "sensor";
            if device.protocol != merged.protocol {
                merged.protocol = device.protocol.clone();
            }
            if !is_connector_device {
                merged = device.clone();
            } else {
                merged.updated_at = device.updated_at.clone();
            }
            *existing = merged.clone();
            device = merged;
        } else {
            list.push(device.clone());
        }
        save_custom_devices(store, &list)?;
        Ok(device)
    }

    /// Elimina un dispositivo domotico locale dall'archivio di ATLAS.
    ///
    /// Restituisce `Ok(true)` se un dispositivo è stato effettivamente rimosso, `Ok(false)` altrimenti.
    pub fn remove_device(&self, store: &MemoriaStore, device_id: &str) -> AtlasResult<bool> {
        let target = device_id.trim();
        if target.is_empty() {
            return Ok(false);
        }
        let mut list = load_custom_devices(store);
        let before = list.len();
        list.retain(|d| d.id != target);
        // Rimuove anche l'eventuale alias persistito per mantenere puliti i metadati.
        let mut aliases = load_device_aliases(store);
        let alias_removed = aliases.remove(target).is_some();
        if alias_removed {
            let _ = save_device_aliases(store, &aliases);
        }
        if list.len() != before {
            save_custom_devices(store, &list)?;
            return Ok(true);
        }
        Ok(alias_removed)
    }

    /// Crea o aggiorna una scena/routine domotica multi-step.
    ///
    /// Scarta automaticamente eventuali step incompleti (senza `device_id` o `command`) e assegna
    /// un ID `scene:<slug>` quando non specificato esplicitamente.
    pub fn upsert_scene(
        &self,
        store: &MemoriaStore,
        mut scene: SmartHomeScene,
    ) -> AtlasResult<SmartHomeScene> {
        let name = scene.name.trim().to_string();
        if name.is_empty() {
            return Err(AtlasError::Messaggio(
                "Inserisci un nome per la scena domotica.".to_string(),
            ));
        }
        scene.name = name;
        scene.description = scene.description.trim().to_string();
        scene.updated_at = now_iso();
        if scene.id.trim().is_empty() {
            scene.id = format!("scene:{}", slugify(&scene.name));
        } else {
            scene.id = scene.id.trim().to_string();
        }
        scene.steps.retain(|s| !s.device_id.trim().is_empty() && !s.command.trim().is_empty());

        let mut list = load_scenes(store);
        if let Some(existing) = list.iter_mut().find(|s| s.id == scene.id) {
            *existing = scene.clone();
        } else {
            list.push(scene.clone());
        }
        save_scenes(store, &list)?;
        Ok(scene)
    }

    /// Elimina una scena/routine salvata.
    ///
    /// Restituisce `Ok(true)` se la scena esisteva ed è stata rimossa, `Ok(false)` altrimenti.
    pub fn remove_scene(&self, store: &MemoriaStore, scene_id: &str) -> AtlasResult<bool> {
        let target = scene_id.trim();
        if target.is_empty() {
            return Ok(false);
        }
        let mut list = load_scenes(store);
        let before = list.len();
        list.retain(|s| s.id != target);
        if list.len() != before {
            save_scenes(store, &list)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Recupera lo stato aggregato della casa (Home Assistant + dispositivi LAN locali + scene).
    ///
    /// Flusso:
    /// 1. parte dai dispositivi personalizzati locali;
    /// 2. se abilitato e configurato Home Assistant, interroga `/api/states` e fonde le entità
    ///    preservando eventuali nomi/stanze personalizzati in locale;
    /// 3. se configurato un Hue Bridge, tenta in modalità best-effort l'aggiornamento delle luci
    ///    (eventuali errori Hue sono ignorati per non oscurare il resto della casa);
    /// 4. ordina per `(room, name)` e raccoglie la lista univoca ordinata delle stanze.
    pub async fn get_state(&self, store: &MemoriaStore) -> SmartHomeState {
        let config = self.get_config(store);
        let vault = store.get_vault_secrets();
        let custom = load_custom_devices(store);
        let scenes = load_scenes(store);

        let mut devices = custom.clone();
        let mut ha_connected = false;
        let mut ha_error: Option<String> = None;

        if config.enabled && !config.ha_url.trim().is_empty() && !vault.home_assistant_token.trim().is_empty() {
            match self
                .fetch_home_assistant_devices(&config.ha_url, &vault.home_assistant_token)
                .await
            {
                Ok(ha_devices) => {
                    ha_connected = true;
                    merge_ha_devices(&mut devices, ha_devices);
                }
                Err(err) => {
                    ha_error = Some(err.to_string());
                }
            }
        }

        // Refresh best-effort del Philips Hue Bridge: non blocca mai la UI in caso di bridge spento o irraggiungibile.
        if config.enabled && !config.hue_bridge_ip.trim().is_empty() && !vault.hue_api_key.trim().is_empty() {
            let _ = self
                .refresh_hue_devices(&config.hue_bridge_ip, &vault.hue_api_key, &mut devices)
                .await;
        }

        // Refresh best-effort di Shelly Cloud e degli altri connettori live (con throttle anti-quota).
        crate::smarthome_connectors::refresh_enabled_shelly_cloud(
            &self.client,
            store,
            &mut devices,
        )
        .await;
        crate::smarthome_connectors::refresh_enabled_connectors_best_effort(
            &self.client,
            store,
            &mut devices,
        )
        .await;

        // Applica gli alias personalizzati (nome/stanza) prima di deduplica e ordinamento stanze.
        apply_device_aliases(store, &mut devices);
        let mut devices = crate::smarthome_connectors::deduplicate_smarthome_devices(devices);
        devices.sort_by(|a, b| a.room.cmp(&b.room).then_with(|| a.name.cmp(&b.name)));
        let rooms = collect_sorted_rooms(&devices);
        let mut energy = update_energy_ledger_and_evaluate_alerts(store, &devices, &config);
        // Rileva eventuali elettrodomestici LG ThinQ appena passati a fine ciclo.
        let cycle_alerts =
            crate::smarthome_connectors::detect_lg_cycle_completion_alerts(store, &devices);
        energy.active_alerts.extend(cycle_alerts);

        SmartHomeState {
            config,
            devices,
            scenes,
            rooms,
            ha_connected,
            ha_error,
            last_sync: Some(now_iso()),
            energy,
        }
    }

    /// Esegue un comando su un dispositivo singolo (Home Assistant o connettore LAN diretto).
    ///
    /// Guardrail critico: se `require_confirm_critical` è attivo e il dispositivo/comando è
    /// classificato come critico (`is_critical_command`), rifiuta l'esecuzione finché `confirmed`
    /// non è esplicitamente `true`. In caso di successo aggiorna lo stato ottimistico locale se il
    /// dispositivo è presente nell'elenco personalizzato.
    pub async fn run_command(
        &self,
        store: &MemoriaStore,
        device_id: &str,
        command: &str,
        value: Option<Value>,
        confirmed: bool,
    ) -> AtlasResult<SmartHomeCommandResult> {
        let state = self.get_state(store).await;
        let device = find_device(&state.devices, device_id).ok_or_else(|| {
            AtlasError::Messaggio(format!("Dispositivo domotico non trovato: '{device_id}'."))
        })?;

        let norm_cmd = normalize_command(command);
        let critical_action = is_critical_command(&device, &norm_cmd);
        // Blocco obbligatorio pre-dispatch per azioni sensibili (serrature, allarmi, unlock/disarm/arm).
        if state.config.require_confirm_critical && critical_action && !confirmed {
            return Err(AtlasError::Messaggio(format!(
                "Azione critica su '{}' ('{}'): richiede conferma esplicita.",
                device.name, norm_cmd
            )));
        }

        let updated = match device.protocol.as_str() {
            "home_assistant" => {
                let vault = store.get_vault_secrets();
                self.dispatch_ha_command(
                    &state.config.ha_url,
                    &vault.home_assistant_token,
                    &device,
                    &norm_cmd,
                    value.clone(),
                )
                .await?
            }
            "shelly" => self.dispatch_shelly_command(&device, &norm_cmd, value.clone()).await?,
            "shelly_cloud" | "lg_thinq" | "tuya_smartlife" | "smartthings" | "switchbot" | "ezviz" => {
                crate::smarthome_connectors::dispatch_connector_command(
                    &self.client,
                    store,
                    &device,
                    &norm_cmd,
                    value.clone(),
                )
                .await?
            }
            "hue" => {
                let vault = store.get_vault_secrets();
                self.dispatch_hue_command(
                    &state.config.hue_bridge_ip,
                    &vault.hue_api_key,
                    &device,
                    &norm_cmd,
                    value.clone(),
                )
                .await?
            }
            "wled" => self.dispatch_wled_command(&device, &norm_cmd, value.clone()).await?,
            "tasmota" => self.dispatch_tasmota_command(&device, &norm_cmd, value.clone()).await?,
            "webhook" => self.dispatch_webhook_command(&device, &norm_cmd, value.clone()).await?,
            other => {
                return Err(AtlasError::Messaggio(format!(
                    "Protocollo domotico non supportato: {other}"
                )))
            }
        };

        // Se è un dispositivo salvato localmente, persiste subito il nuovo stato ottimistico su disco.
        let mut custom = load_custom_devices(store);
        if let Some(entry) = custom.iter_mut().find(|d| d.id == updated.id) {
            *entry = updated.clone();
            let _ = save_custom_devices(store, &custom);
        }

        Ok(SmartHomeCommandResult {
            ok: true,
            message: format!(
                "{}: comando '{}' eseguito ({}).",
                updated.name, norm_cmd, updated.state
            ),
            device: Some(updated),
            executed_steps: 1,
        })
    }

    /// Esegue in sequenza tutti i passi di una scena domotica salvata (cercata per ID o nome case-insensitive).
    ///
    /// Tolleranza ai guasti parziali: se un singolo dispositivo fallisce o è offline, la scena
    /// prosegue con gli step successivi e riporta gli errori come avvisi nel messaggio finale.
    /// Restituisce `Err` solo se nessuno step è andato a buon fine.
    pub async fn run_scene(
        &self,
        store: &MemoriaStore,
        scene_id_or_name: &str,
        confirmed: bool,
    ) -> AtlasResult<SmartHomeCommandResult> {
        let scenes = load_scenes(store);
        let q = scene_id_or_name.trim().to_lowercase();
        let scene = scenes
            .into_iter()
            .find(|s| s.id.to_lowercase() == q || s.name.to_lowercase() == q)
            .ok_or_else(|| {
                AtlasError::Messaggio(format!("Scena domotica non trovata: '{scene_id_or_name}'."))
            })?;

        let mut executed = 0usize;
        let mut errors: Vec<String> = Vec::new();
        for step in &scene.steps {
            match self
                .run_command(store, &step.device_id, &step.command, step.value.clone(), confirmed)
                .await
            {
                Ok(_) => executed += 1,
                Err(e) => errors.push(format!("{}: {}", step.device_id, e)),
            }
        }

        if executed == 0 && !errors.is_empty() {
            return Err(AtlasError::Messaggio(format!(
                "Scena '{}' non eseguita: {}",
                scene.name,
                errors.join("; ")
            )));
        }

        let suffix = if errors.is_empty() {
            String::new()
        } else {
            format!(" (avvisi: {})", errors.join("; "))
        };
        Ok(SmartHomeCommandResult {
            ok: true,
            message: format!(
                "Scena '{}' completata ({}/{} passaggi){}.",
                scene.name,
                executed,
                scene.steps.len(),
                suffix
            ),
            device: None,
            executed_steps: executed,
        })
    }

    /// Esegue un'azione domotica precedentemente confermata dall'utente nella chat (`confirmed = true`).
    pub async fn execute_confirmed_action(
        &self,
        store: &MemoriaStore,
        action: &PendingAction,
    ) -> AtlasResult<WorkspaceActionResult> {
        let device_id = action
            .payload
            .get("device_id")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let command = action
            .payload
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let value = action.payload.get("value").cloned();
        let res = self
            .run_command(store, device_id, command, value, true)
            .await?;
        Ok(WorkspaceActionResult {
            ok: res.ok,
            kind: action.kind.clone(),
            message: res.message,
            item_id: res.device.map(|d| d.id),
            html_link: None,
        })
    }

    /// Costruisce il blocco testuale sintetico per iniettare casa/dispositivi/scene nel system prompt AI.
    ///
    /// Restituisce stringa vuota se la domotica è disabilitata e non ci sono dispositivi né scene.
    pub fn build_prompt_block(&self, state: &SmartHomeState) -> String {
        if !state.config.enabled && state.devices.is_empty() && state.scenes.is_empty() {
            return String::new();
        }
        format_smarthome_prompt_block(state)
    }

    // ------------------------------------------------------------------------
    // Connettori specifici per protocollo
    // ------------------------------------------------------------------------

    /// Scarica l'elenco completo delle entità da Home Assistant (`GET /api/states`).
    async fn fetch_home_assistant_devices(
        &self,
        ha_url: &str,
        ha_token: &str,
    ) -> AtlasResult<Vec<SmartHomeDevice>> {
        let endpoint = format!("{}/api/states", normalize_base_url(ha_url));
        let resp = self
            .client
            .get(&endpoint)
            .bearer_auth(ha_token.trim())
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(AtlasError::Messaggio(format!(
                "Home Assistant HTTP {}",
                resp.status().as_u16()
            )));
        }
        let body: Value = resp.json().await?;
        Ok(parse_home_assistant_states(&body))
    }

    /// Traduce un comando normalizzato in chiamata `POST /api/services/<domain>/<service>` su Home Assistant.
    async fn dispatch_ha_command(
        &self,
        ha_url: &str,
        ha_token: &str,
        device: &SmartHomeDevice,
        command: &str,
        value: Option<Value>,
    ) -> AtlasResult<SmartHomeDevice> {
        if ha_url.trim().is_empty() || ha_token.trim().is_empty() {
            return Err(AtlasError::Messaggio(
                "Configura URL e Long-Lived Token di Home Assistant nel pannello Casa.".to_string(),
            ));
        }
        let entity_id = device
            .entity_id
            .clone()
            .unwrap_or_else(|| device.id.trim_start_matches("ha:").to_string());
        let domain = entity_id.split('.').next().unwrap_or("homeassistant");
        let (service_domain, service_name, body) = build_ha_service_call(&entity_id, domain, &device.kind, command, value.clone());

        let endpoint = format!(
            "{}/api/services/{}/{}",
            normalize_base_url(ha_url),
            service_domain,
            service_name
        );
        let resp = self
            .client
            .post(&endpoint)
            .bearer_auth(ha_token.trim())
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(AtlasError::Messaggio(format!(
                "Home Assistant ha rifiutato il comando (HTTP {}).",
                resp.status().as_u16()
            )));
        }
        Ok(apply_optimistic_state(device, command, value))
    }

    /// Comanda uno Shelly in LAN supportando trasparentemente firmware Gen2 (RPC) e Gen1 (HTTP GET).
    async fn dispatch_shelly_command(
        &self,
        device: &SmartHomeDevice,
        command: &str,
        value: Option<Value>,
    ) -> AtlasResult<SmartHomeDevice> {
        let base = device
            .endpoint_url
            .as_deref()
            .map(normalize_base_url)
            .filter(|u| !u.is_empty())
            .ok_or_else(|| {
                AtlasError::Messaggio("Dispositivo Shelly privo di indirizzo/endpoint URL.".to_string())
            })?;

        let turn_on = match command {
            "turn_on" | "on" | "open" => true,
            "turn_off" | "off" | "close" => false,
            "toggle" => device.state != "on",
            "set_brightness" => extract_numeric_value(&value).unwrap_or(50.0) > 0.0,
            _ => true,
        };

        // Prova prima API Shelly Gen2 RPC (`/rpc/Switch.Set`); se fallisce o risponde non-2xx, ripiega su Gen1 (`/relay/0`).
        let rpc_url = format!("{base}/rpc/Switch.Set");
        let rpc_res = self
            .client
            .post(&rpc_url)
            .json(&json!({ "id": 0, "on": turn_on }))
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await;

        let ok = match rpc_res {
            Ok(r) if r.status().is_success() => true,
            _ => {
                let verb = if turn_on { "on" } else { "off" };
                let gen1_url = format!("{base}/relay/0?turn={verb}");
                let r1 = self
                    .client
                    .get(&gen1_url)
                    .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
                    .send()
                    .await?;
                r1.status().is_success()
            }
        };

        if !ok {
            return Err(AtlasError::Messaggio(
                "Il dispositivo Shelly non ha risposto positivamente.".to_string(),
            ));
        }

        let effective_cmd = if turn_on { "turn_on" } else { "turn_off" };
        Ok(apply_optimistic_state(device, effective_cmd, value))
    }

    /// Invia comandi accensione/spegnimento o dimmering a una lampada tramite Philips Hue Bridge API v1.
    ///
    /// L'URL del bridge specifico del dispositivo ha precedenza rispetto all'IP globale configurato.
    /// La luminosità percentuale (`0..=100`) viene convertita nella scala nativa Hue (`1..=254`).
    async fn dispatch_hue_command(
        &self,
        hue_ip: &str,
        hue_key: &str,
        device: &SmartHomeDevice,
        command: &str,
        value: Option<Value>,
    ) -> AtlasResult<SmartHomeDevice> {
        let bridge_base = device
            .endpoint_url
            .as_deref()
            .map(normalize_base_url)
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| normalize_host_or_url(hue_ip));
        if bridge_base.is_empty() || hue_key.trim().is_empty() {
            return Err(AtlasError::Messaggio(
                "Configura IP Bridge Hue e API Key Hue nelle impostazioni Domotica.".to_string(),
            ));
        }

        let light_id = device
            .entity_id
            .as_deref()
            .unwrap_or("1")
            .trim()
            .trim_start_matches("hue:");
        let url = format!("{bridge_base}/api/{}/lights/{light_id}/state", hue_key.trim());

        let mut payload = json!({});
        match command {
            "turn_on" | "on" => payload["on"] = json!(true),
            "turn_off" | "off" => payload["on"] = json!(false),
            "toggle" => payload["on"] = json!(device.state != "on"),
            "set_brightness" => {
                let pct = extract_numeric_value(&value).unwrap_or(100.0).clamp(0.0, 100.0);
                if pct <= 0.0 {
                    payload["on"] = json!(false);
                } else {
                    // API Hue v1: luminosità massima `254` (minimo `1` quando la luce è accesa).
                    let bri = ((pct / 100.0) * 254.0).round() as u8;
                    payload["on"] = json!(true);
                    payload["bri"] = json!(bri.max(1));
                }
            }
            _ => payload["on"] = json!(true),
        }

        let resp = self
            .client
            .put(&url)
            .json(&payload)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(AtlasError::Messaggio(format!(
                "Philips Hue Bridge HTTP {}",
                resp.status().as_u16()
            )));
        }
        Ok(apply_optimistic_state(device, command, value))
    }

    /// Controlla una striscia/controller LED WLED tramite API locale `POST /json/state`.
    ///
    /// Converte la luminosità percentuale (`0..=100`) nella scala WLED (`0..=255`).
    async fn dispatch_wled_command(
        &self,
        device: &SmartHomeDevice,
        command: &str,
        value: Option<Value>,
    ) -> AtlasResult<SmartHomeDevice> {
        let base = device
            .endpoint_url
            .as_deref()
            .map(normalize_base_url)
            .filter(|u| !u.is_empty())
            .ok_or_else(|| AtlasError::Messaggio("URL WLED mancante.".to_string()))?;
        let url = format!("{base}/json/state");

        let mut body = json!({});
        match command {
            "turn_on" | "on" => body["on"] = json!(true),
            "turn_off" | "off" => body["on"] = json!(false),
            "toggle" => body["on"] = json!(device.state != "on"),
            "set_brightness" => {
                let pct = extract_numeric_value(&value).unwrap_or(80.0).clamp(0.0, 100.0);
                // API WLED: scala luminosità a 8 bit (`0..=255`).
                let bri = ((pct / 100.0) * 255.0).round() as u8;
                body["on"] = json!(pct > 0.0);
                body["bri"] = json!(bri);
            }
            _ => body["on"] = json!(true),
        }

        let resp = self
            .client
            .post(&url)
            .json(&body)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(AtlasError::Messaggio(format!(
                "WLED HTTP {}",
                resp.status().as_u16()
            )));
        }
        Ok(apply_optimistic_state(device, command, value))
    }

    /// Invia un comando HTTP a un dispositivo Tasmota tramite endpoint `/cm?cmnd=...`.
    async fn dispatch_tasmota_command(
        &self,
        device: &SmartHomeDevice,
        command: &str,
        value: Option<Value>,
    ) -> AtlasResult<SmartHomeDevice> {
        let base = device
            .endpoint_url
            .as_deref()
            .map(normalize_base_url)
            .filter(|u| !u.is_empty())
            .ok_or_else(|| AtlasError::Messaggio("URL Tasmota mancante.".to_string()))?;
        let cmnd = match command {
            "turn_on" | "on" => "Power%20On".to_string(),
            "turn_off" | "off" => "Power%20Off".to_string(),
            "toggle" => "Power%20Toggle".to_string(),
            "set_brightness" => {
                let pct = extract_numeric_value(&value).unwrap_or(100.0).clamp(0.0, 100.0) as u8;
                format!("Dimmer%20{pct}")
            }
            _ => "Power%20Toggle".to_string(),
        };
        let url = format!("{base}/cm?cmnd={cmnd}");
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(AtlasError::Messaggio(format!(
                "Tasmota HTTP {}",
                resp.status().as_u16()
            )));
        }
        Ok(apply_optimistic_state(device, command, value))
    }

    /// Invoca un webhook HTTP generico (`POST` JSON) scegliendo `webhook_on_url` o `webhook_off_url`.
    ///
    /// Se non è configurato un URL specifico per la direzione del comando, ripiega su `endpoint_url`.
    async fn dispatch_webhook_command(
        &self,
        device: &SmartHomeDevice,
        command: &str,
        value: Option<Value>,
    ) -> AtlasResult<SmartHomeDevice> {
        let turn_on = matches!(command, "turn_on" | "on" | "open" | "unlock" | "arm")
            || (command == "toggle" && device.state != "on");
        let target_url = if turn_on {
            device
                .webhook_on_url
                .as_deref()
                .or(device.endpoint_url.as_deref())
        } else {
            device
                .webhook_off_url
                .as_deref()
                .or(device.endpoint_url.as_deref())
        }
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AtlasError::Messaggio("URL Webhook non configurato.".to_string()))?;

        let resp = self
            .client
            .post(target_url)
            .json(&json!({
                "device_id": device.id,
                "name": device.name,
                "command": command,
                "value": value,
            }))
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(AtlasError::Messaggio(format!(
                "Webhook HTTP {}",
                resp.status().as_u16()
            )));
        }
        Ok(apply_optimistic_state(device, command, value))
    }

    /// Interroga `GET /api/<key>/lights` sul Hue Bridge per aggiornare stato/luminosità o scoprire nuove luci.
    ///
    /// Timeout ridotto a 4s per evitare rallentamenti sensibili in `get_state`. Le luci già censite
    /// localmente mantengono nome/stanza utente e aggiornano solo telemetria (`state`, `online`, `brightness`).
    async fn refresh_hue_devices(
        &self,
        hue_ip: &str,
        hue_key: &str,
        devices: &mut Vec<SmartHomeDevice>,
    ) -> AtlasResult<()> {
        let base = normalize_host_or_url(hue_ip);
        if base.is_empty() || hue_key.trim().is_empty() {
            return Ok(());
        }
        let url = format!("{base}/api/{}/lights", hue_key.trim());
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(4))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Ok(());
        }
        let map: Value = resp.json().await?;
        let Some(obj) = map.as_object() else {
            return Ok(());
        };
        for (light_num, entry) in obj {
            let name = entry
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Luce Hue")
                .to_string();
            let on = entry
                .get("state")
                .and_then(|s| s.get("on"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            // Converte `bri` Hue (0..254) in percentuale UI (0..100%).
            let bri = entry
                .get("state")
                .and_then(|s| s.get("bri"))
                .and_then(|v| v.as_u64())
                .map(|b| (((b as f64) / 254.0) * 100.0).round().clamp(0.0, 100.0) as u8);
            let reachable = entry
                .get("state")
                .and_then(|s| s.get("reachable"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let id = format!("hue:{light_id}", light_id = light_num);
            if let Some(existing) = devices.iter_mut().find(|d| d.id == id) {
                existing.state = if on { "on" } else { "off" }.to_string();
                existing.online = reachable;
                existing.brightness = bri;
                existing.updated_at = now_iso();
            } else {
                devices.push(SmartHomeDevice {
                    id,
                    name,
                    kind: "light".to_string(),
                    protocol: "hue".to_string(),
                    room: "Philips Hue".to_string(),
                    state: if on { "on" } else { "off" }.to_string(),
                    online: reachable,
                    controllable: true,
                    is_critical: false,
                    brightness: bri,
                    temperature: None,
                    device_temperature: None,
                    target_temperature: None,
                    power_watts: None,
                    energy_wh: None,
                    endpoint_url: Some(base.clone()),
                    entity_id: Some(light_num.clone()),
                    webhook_on_url: None,
                    webhook_off_url: None,
                    unit: None,
                    model: Some("Philips Hue".to_string()),
                    updated_at: now_iso(),
                });
            }
        }
        Ok(())
    }
}

// ============================================================================
// 4. Parser Stati Home Assistant, Prompt AI & Guardrail Conferma
// ============================================================================

/// Converte l'array JSON restituito da `GET /api/states` di Home Assistant in dispositivi normalizzati.
///
/// Filtra automaticamente domini non pertinenti (es. `automation`, `sun`, `zone`) e mappa i domini
/// supportati (`light`, `switch`, `climate`, `cover`, `fan`, `lock`, `alarm_control_panel`, `sensor`,
/// `binary_sensor`, `media_player`, `scene`, `script`). Marca come critiche anche eventuali entità con
/// `device_class` sensibile (`lock`, `garage_door`, `door`).
pub fn parse_home_assistant_states(raw: &Value) -> Vec<SmartHomeDevice> {
    let Some(items) = raw.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let entity_id = item
            .get("entity_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if entity_id.is_empty() {
            continue;
        }
        let domain = entity_id.split('.').next().unwrap_or("");
        let kind = match domain {
            "light" => "light",
            "switch" | "input_boolean" => "switch",
            "climate" => "climate",
            "cover" => "cover",
            "fan" => "fan",
            "lock" => "lock",
            "alarm_control_panel" => "alarm",
            "sensor" | "binary_sensor" => "sensor",
            "media_player" => "media",
            "scene" | "script" => "scene",
            _ => continue,
        };

        let attrs = item.get("attributes").unwrap_or(&Value::Null);
        let state_raw = item
            .get("state")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .trim()
            .to_string();
        let online = !matches!(state_raw.as_str(), "unavailable" | "unknown");
        let name = attrs
            .get("friendly_name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(entity_id)
            .to_string();
        let room = attrs
            .get("area_name")
            .or_else(|| attrs.get("room"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Home Assistant")
            .to_string();

        // Converte la luminosità Home Assistant (`0..=255`) in percentuale (`0..=100%`).
        let brightness = attrs
            .get("brightness")
            .and_then(|v| v.as_f64())
            .map(|b| ((b / 255.0) * 100.0).round().clamp(0.0, 100.0) as u8);
        // Per i termostati legge `current_temperature`; per i sensori di temperatura parsa lo stato numerico.
        let temperature = attrs
            .get("current_temperature")
            .and_then(|v| v.as_f64())
            .or_else(|| {
                let dc = attrs.get("device_class").and_then(|v| v.as_str()).unwrap_or("");
                if dc == "temperature" {
                    state_raw.parse::<f64>().ok()
                } else {
                    None
                }
            });
        let target_temperature = attrs.get("temperature").and_then(|v| v.as_f64());
        let power_watts = attrs
            .get("current_power_w")
            .or_else(|| attrs.get("power"))
            .and_then(|v| v.as_f64());
        let unit = attrs
            .get("unit_of_measurement")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        // Considera critici oltre a `lock`/`alarm` anche varchi/porte/garage segnalati via `device_class`.
        let is_critical = is_critical_kind(kind)
            || matches!(
                attrs.get("device_class").and_then(|v| v.as_str()),
                Some("lock" | "garage_door" | "door")
            );

        out.push(SmartHomeDevice {
            id: format!("ha:{entity_id}"),
            name,
            kind: kind.to_string(),
            protocol: "home_assistant".to_string(),
            room,
            state: state_raw,
            online,
            controllable: kind != "sensor",
            is_critical,
            brightness,
            temperature,
            device_temperature: None,
            target_temperature,
            power_watts,
            energy_wh: None,
            endpoint_url: None,
            entity_id: Some(entity_id.to_string()),
            webhook_on_url: None,
            webhook_off_url: None,
            unit,
            model: None,
            updated_at: item
                .get("last_updated")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(now_iso),
        });
    }
    out
}

/// Formatta una sintesi compatta della casa da iniettare nel system prompt AI.
///
/// Limita l'elenco a `MAX_PROMPT_DEVICES` (24) dispositivi e 12 scene per evitare di saturare la
/// finestra di contesto del modello LLM, segnalando esplicitamente i dispositivi marcati `critico`.
pub fn format_smarthome_prompt_block(state: &SmartHomeState) -> String {
    let mut lines = Vec::new();
    lines.push("DOMOTICA & CASA SMART (stato attuale):".to_string());
    if !state.energy.active_alerts.is_empty() {
        let alerts_joined = state
            .energy
            .active_alerts
            .iter()
            .map(|a| format!("[{}] {}", a.level.to_ascii_uppercase(), a.message))
            .collect::<Vec<_>>()
            .join(" | ");
        lines.push(format!("- ALERT DOMOTICA ATTIVI: {alerts_joined}"));
    }
    if !state.devices.is_empty() {
        // Riepilogo energetico totale istantaneo e storico giornaliero (Voce Casa 3.0).
        let total_watts: f64 = state
            .devices
            .iter()
            .filter_map(|d| d.power_watts)
            .filter(|w| w.is_finite() && *w >= 0.0)
            .sum();
        if total_watts > 0.0 || state.energy.today_kwh > 0.0 || state.energy.week_kwh > 0.0 {
            let limit_note = if state.energy.power_limit_watts > 0 {
                format!(", soglia contatore {} W", state.energy.power_limit_watts)
            } else {
                String::new()
            };
            lines.push(format!(
                "- Energia casa: istantaneo {total_watts:.1} W{limit_note}, oggi {:.2} kWh (~€{:.2}), ultimi 7gg {:.2} kWh",
                state.energy.today_kwh, state.energy.estimated_today_eur, state.energy.week_kwh
            ));
        }
        // Fascia oraria luce ARERA offline per suggerimenti su lavatrice/lavastoviglie (Fase 44).
        if let (Some(band), Some(tip)) = (
            state.energy.arera_band.as_deref(),
            state.energy.arera_tip.as_deref(),
        ) {
            lines.push(format!("- Fascia luce ARERA attuale: {band} ({tip})"));
        }

        for dev in state.devices.iter().take(MAX_PROMPT_DEVICES) {
            let mut details = Vec::new();
            details.push(format!("stato={}", dev.state));
            if let Some(bri) = dev.brightness {
                details.push(format!("lum={bri}%"));
            }
            if let Some(t) = dev.temperature {
                details.push(format!("temp_amb={t:.1}°C"));
            }
            if let Some(dt) = dev.device_temperature {
                details.push(format!("temp_disp={dt:.1}°C"));
            }
            if let Some(tt) = dev.target_temperature {
                details.push(format!("target={tt:.1}°C"));
            }
            if let Some(pw) = dev.power_watts {
                details.push(format!("potenza={pw:.1}W"));
            }
            if let Some(unit) = dev.unit.as_deref() {
                if dev.protocol == "lg_thinq" && !unit.trim().is_empty() {
                    details.push(format!("tempo_residuo={unit}"));
                }
            }
            if dev.is_critical {
                details.push("critico".to_string());
            }
            lines.push(format!(
                "- [{}] {} ({}, stanza: {}, id: {}): {}",
                dev.kind,
                dev.name,
                dev.protocol,
                dev.room,
                dev.id,
                details.join(", ")
            ));
        }
    } else {
        lines.push("- Nessun dispositivo configurato al momento.".to_string());
    }
    if !state.scenes.is_empty() {
        let scene_names: Vec<String> = state
            .scenes
            .iter()
            .take(12)
            .map(|s| format!("{} (id:{})", s.name, s.id))
            .collect();
        lines.push(format!("Scene disponibili: {}", scene_names.join(", ")));
    }
    lines.join("\n")
}

/// Verifica se un tag `[AZIONE:DOMOTICA:{...}]` richiede conferma esplicita (`lock`/`alarm`/`unlock`/`disarm`).
///
/// Accetta alias tolleranti nei campi JSON (`device_id`/`id`/`name` e `command`/`action`).
/// Se il dispositivo non è ancora salvato localmente (es. entità dinamica Home Assistant), applica
/// comunque un'euristica di sicurezza sul nome/ID (`lock.`, `alarm`, `serratura`, `allarme`) e sul comando
/// (`unlock`, `disarm`, `arm`) per prevenire esecuzioni non confermate.
pub fn parse_pending_smarthome_action(
    store: &MemoriaStore,
    payload_raw: &str,
) -> Option<PendingAction> {
    let parsed: Value = serde_json::from_str(payload_raw.trim()).ok()?;
    let device_ref = parsed
        .get("device_id")
        .or_else(|| parsed.get("id"))
        .or_else(|| parsed.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let command = normalize_command(
        parsed
            .get("command")
            .or_else(|| parsed.get("action"))
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    if device_ref.is_empty() || command.is_empty() {
        return None;
    }

    let stored_cfg = load_stored_config(store);
    if !stored_cfg.require_confirm_critical {
        return None;
    }

    let custom = load_custom_devices(store);
    let matched_custom = find_device(&custom, device_ref);
    // Euristica difensiva per entità non censite localmente (es. provenienza live da Home Assistant).
    let ref_lower = device_ref.to_lowercase();
    let is_crit_by_name = ref_lower.contains("lock.")
        || ref_lower.contains("alarm")
        || ref_lower.contains("serratura")
        || ref_lower.contains("allarme");
    let is_crit = matched_custom
        .as_ref()
        .map(|d| is_critical_command(d, &command))
        .unwrap_or_else(|| {
            is_crit_by_name || matches!(command.as_str(), "unlock" | "disarm" | "arm")
        });

    if !is_crit {
        return None;
    }

    let display_name = matched_custom
        .as_ref()
        .map(|d| d.name.clone())
        .unwrap_or_else(|| device_ref.to_string());
    let dev_id = matched_custom
        .as_ref()
        .map(|d| d.id.clone())
        .unwrap_or_else(|| device_ref.to_string());

    Some(PendingAction {
        id: format!("smarthome-{}", Utc::now().timestamp_millis()),
        kind: "smarthome_command".to_string(),
        title: format!("Conferma azione critica domotica: {display_name}"),
        summary: format!("Comando '{command}' su '{display_name}' ({dev_id})."),
        payload: json!({
            "device_id": dev_id,
            "command": command,
            "value": parsed.get("value").cloned().unwrap_or(Value::Null),
        }),
    })
}

// ============================================================================
// 5. Funzioni Helper Pure e Persistenza
// ============================================================================

/// Carica la configurazione domotica da SQLite (`MemoriaStore`), ripiegando sui default se assente o corrotta.
fn load_stored_config(store: &MemoriaStore) -> SmartHomeStoredConfig {
    store
        .get_meta_value(META_SMARTHOME_CONFIG)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Persiste la configurazione domotica serializzata in JSON nei metadati di `MemoriaStore`.
fn save_stored_config(store: &MemoriaStore, cfg: &SmartHomeStoredConfig) -> AtlasResult<()> {
    let raw = serde_json::to_string(cfg)?;
    store.set_meta_value(META_SMARTHOME_CONFIG, &raw)
}

/// Carica l'elenco dei dispositivi locali personalizzati (lista vuota se assente o JSON non valido).
pub(crate) fn load_custom_devices(store: &MemoriaStore) -> Vec<SmartHomeDevice> {
    store
        .get_meta_value(META_SMARTHOME_DEVICES)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Salva l'elenco dei dispositivi locali personalizzati nei metadati di `MemoriaStore`.
pub(crate) fn save_custom_devices(store: &MemoriaStore, list: &[SmartHomeDevice]) -> AtlasResult<()> {
    let raw = serde_json::to_string(list)?;
    store.set_meta_value(META_SMARTHOME_DEVICES, &raw)
}

/// Carica la mappa degli alias personalizzati (`device_id -> { name, room }`).
pub(crate) fn load_device_aliases(
    store: &MemoriaStore,
) -> std::collections::HashMap<String, DeviceAliasOverride> {
    store
        .get_meta_value(META_SMARTHOME_ALIASES)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Persiste la mappa degli alias personalizzati in `MemoriaStore`.
pub(crate) fn save_device_aliases(
    store: &MemoriaStore,
    aliases: &std::collections::HashMap<String, DeviceAliasOverride>,
) -> AtlasResult<()> {
    let raw = serde_json::to_string(aliases)?;
    store.set_meta_value(META_SMARTHOME_ALIASES, &raw)
}

/// Applica eventuali override di nome e stanza salvati dall'utente ai dispositivi caricati.
pub(crate) fn apply_device_aliases(store: &MemoriaStore, devices: &mut [SmartHomeDevice]) {
    let aliases = load_device_aliases(store);
    if aliases.is_empty() {
        return;
    }
    for dev in devices.iter_mut() {
        if let Some(ov) = aliases.get(&dev.id) {
            if let Some(ref custom_name) = ov.name {
                if !custom_name.trim().is_empty() {
                    dev.name = custom_name.trim().to_string();
                }
            }
            if let Some(ref custom_room) = ov.room {
                if !custom_room.trim().is_empty() {
                    dev.room = custom_room.trim().to_string();
                }
            }
            if let Some(ref custom_kind) = ov.kind {
                if !custom_kind.trim().is_empty() {
                    let norm_kind = normalize_device_kind(custom_kind);
                    dev.kind = norm_kind.clone();
                    dev.is_critical = dev.is_critical || is_critical_kind(&norm_kind);
                    dev.controllable = norm_kind != "sensor";
                }
            }
        }
    }
}

/// Carica tutte le scene/routine domotiche salvate.
fn load_scenes(store: &MemoriaStore) -> Vec<SmartHomeScene> {
    store
        .get_meta_value(META_SMARTHOME_SCENES)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Persiste l'elenco delle scene/routine domotiche nei metadati di `MemoriaStore`.
fn save_scenes(store: &MemoriaStore, list: &[SmartHomeScene]) -> AtlasResult<()> {
    let raw = serde_json::to_string(list)?;
    store.set_meta_value(META_SMARTHOME_SCENES, &raw)
}

/// Restituisce il timestamp UTC corrente in formato ISO 8601 / RFC 3339.
fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

/// Normalizza l'intervallo di auto-refresh: `0` indica solo manuale, altrimenti clamp in `[5, 3600]` secondi.
fn normalize_refresh_sec(sec: u32) -> u32 {
    if sec == 0 {
        0
    } else {
        sec.clamp(5, 3600)
    }
}

/// Normalizza la soglia contatore domestico (`0` = disabilitata, altrimenti `100..=50000 W`).
fn normalize_power_limit(raw: u32) -> u32 {
    if raw == 0 {
        0
    } else {
        raw.clamp(100, 50_000)
    }
}

/// Normalizza la tariffa elettrica (`€/kWh`) in un intervallo realistico (`0.01..=5.00`).
fn normalize_energy_price(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        DEFAULT_ENERGY_PRICE_EUR_KWH
    } else {
        (raw.clamp(0.01, 5.0) * 1000.0).round() / 1000.0
    }
}

/// Normalizza la soglia termica interna del chip (`°C`) tra `50.0` e `92.0` (prima dello stacco a `95°C`).
fn normalize_temp_warn(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        DEFAULT_DEVICE_TEMP_WARN_C
    } else {
        (raw.clamp(50.0, 92.0) * 10.0).round() / 10.0
    }
}

/// Interpreta la risposta JSON di `POST /api` restituita dal Philips Hue Bridge locale.
///
/// Riconosce esplicitamente l'errore Hue `101` ("link button not pressed") fornendo istruzioni
/// chiare in italiano all'utente.
pub(crate) fn parse_hue_pair_response(body: &Value) -> AtlasResult<String> {
    let first = body
        .as_array()
        .and_then(|arr| arr.first())
        .unwrap_or(body);
    if let Some(username) = first
        .pointer("/success/username")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(username.to_string());
    }
    let err_type = first.pointer("/error/type").and_then(|v| v.as_u64());
    if err_type == Some(101) {
        return Err(AtlasError::Messaggio(
            "Premi il tasto fisico rotondo sul Philips Hue Bridge e riprova entro 30 secondi."
                .to_string(),
        ));
    }
    let desc = first
        .pointer("/error/description")
        .and_then(|v| v.as_str())
        .unwrap_or("pairing rifiutato dal Bridge");
    Err(AtlasError::Messaggio(format!(
        "Philips Hue Bridge: {desc}."
    )))
}

/// Estrae il parametro `code` da una stringa che può essere sia il codice nudo sia
/// l'intero URL di redirect restituito da Home Assistant (`http://.../?code=XYZ&state=...`).
pub(crate) fn extract_ha_oauth_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(idx) = trimmed.find("code=") {
        let rest = &trimmed[idx + 5..];
        let val = rest.split('&').next().unwrap_or("").trim();
        if !val.is_empty() {
            return Some(val.to_string());
        }
        return None;
    }
    // Se non contiene spazi né caratteri URL sospetti, trattalo come codice puro.
    if !trimmed.contains(' ') && !trimmed.contains('/') && !trimmed.contains('?') {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Aggiorna il ledger energetico giornaliero (`Wh` e picco `W`), genera la serie ultimi 7 giorni
/// e valuta eventuali alert di carico contatore o surriscaldamento chip (`device_temperature`).
pub(crate) fn update_energy_ledger_and_evaluate_alerts(
    store: &MemoriaStore,
    devices: &[SmartHomeDevice],
    config: &SmartHomeConfig,
) -> SmartHomeEnergySummary {
    let now_local = Local::now();
    let now_ms = Utc::now().timestamp_millis();
    let today_str = now_local.format("%Y-%m-%d").to_string();

    let mut ledger: EnergyLedger = store
        .get_meta_value(META_SMARTHOME_ENERGY_LEDGER)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();

    // Reset contatori per dispositivo al cambio giornata.
    if ledger.today_date != today_str {
        ledger.today_date = today_str.clone();
        ledger.device_wh_today.clear();
    }

    let mut current_total_watts = 0.0f64;
    let mut active_alerts: Vec<SmartHomeEnergyAlert> = Vec::new();
    let ts_iso = now_iso();

    for dev in devices {
        let curr_watts = dev
            .power_watts
            .filter(|w| w.is_finite() && *w >= 0.0)
            .unwrap_or(0.0);
        current_total_watts += curr_watts;

        // Valutazione soglia termica hardware (`device_temperature`, distinta dalla temperatura ambiente).
        if let Some(dt) = dev.device_temperature.filter(|t| t.is_finite()) {
            if dt >= DEVICE_TEMP_CRITICAL_C {
                active_alerts.push(SmartHomeEnergyAlert {
                    id: format!("temp_{}", dev.id),
                    level: "critical".to_string(),
                    message: format!(
                        "{}: temperatura interna critica ({dt:.1}°C, cutoff hardware ~95°C).",
                        dev.name
                    ),
                    triggered_at: ts_iso.clone(),
                });
            } else if dt >= config.device_temp_warn_c {
                active_alerts.push(SmartHomeEnergyAlert {
                    id: format!("temp_{}", dev.id),
                    level: "warning".to_string(),
                    message: format!(
                        "{}: temperatura interna elevata ({dt:.1}°C, soglia {:.0}°C).",
                        dev.name, config.device_temp_warn_c
                    ),
                    triggered_at: ts_iso.clone(),
                });
            }
        }

        // Aggiorna i Wh consumati usando preferibilmente il contatore hardware `energy_wh`,
        // oppure l'integrazione trapezoidale della potenza limitata a gap ≤ 10 minuti.
        let curr_wh = dev.energy_wh.filter(|v| v.is_finite() && *v >= 0.0);
        let prev = ledger.devices.get(&dev.id).cloned().unwrap_or_default();
        let mut delta_wh = 0.0f64;

        if let (Some(c_wh), Some(p_wh)) = (curr_wh, prev.last_wh) {
            let diff = c_wh - p_wh;
            // Scarta eventuali reset hardware o salti anomali > 50 kWh in un solo tick.
            if diff > 0.0 && diff <= 50_000.0 {
                delta_wh = diff;
            }
        } else if prev.last_ts_ms > 0 {
            let dt_secs = (now_ms - prev.last_ts_ms) / 1000;
            if dt_secs > 0 && dt_secs <= MAX_INTEGRATION_GAP_SECS {
                let avg_w = ((prev.last_watts + curr_watts) / 2.0).max(0.0);
                delta_wh = avg_w * (dt_secs as f64 / 3600.0);
            }
        }

        if delta_wh > 0.0 {
            let day_entry = ledger
                .daily
                .entry(today_str.clone())
                .or_insert_with(|| SmartHomeEnergyPoint {
                    date: today_str.clone(),
                    wh: 0.0,
                    peak_watts: 0.0,
                });
            day_entry.wh += delta_wh;
            *ledger.device_wh_today.entry(dev.id.clone()).or_insert(0.0) += delta_wh;
        }

        ledger.devices.insert(
            dev.id.clone(),
            EnergyDeviceState {
                last_wh: curr_wh.or(prev.last_wh),
                last_watts: curr_watts,
                last_ts_ms: now_ms,
            },
        );
    }

    // Aggiorna picco di potenza giornaliero anche se `delta_wh == 0`.
    let today_point = ledger
        .daily
        .entry(today_str.clone())
        .or_insert_with(|| SmartHomeEnergyPoint {
            date: today_str.clone(),
            wh: 0.0,
            peak_watts: 0.0,
        });
    if current_total_watts > today_point.peak_watts {
        today_point.peak_watts = current_total_watts;
    }

    // Valutazione guardrail contatore domestico (preavviso al 90%, critico al 100%).
    let limit = config.power_limit_watts;
    if limit > 0 {
        let limit_f = limit as f64;
        if current_total_watts >= limit_f {
            active_alerts.insert(
                0,
                SmartHomeEnergyAlert {
                    id: "meter_limit".to_string(),
                    level: "critical".to_string(),
                    message: format!(
                        "Soglia contatore superata: {current_total_watts:.0} W su {limit} W impostati!"
                    ),
                    triggered_at: ts_iso,
                },
            );
        } else if current_total_watts >= limit_f * 0.9 {
            active_alerts.insert(
                0,
                SmartHomeEnergyAlert {
                    id: "meter_limit".to_string(),
                    level: "warning".to_string(),
                    message: format!(
                        "Carico vicino alla soglia contatore: {current_total_watts:.0} W su {limit} W ({:.0}%).",
                        (current_total_watts / limit_f) * 100.0
                    ),
                    triggered_at: ts_iso,
                },
            );
        }
    }

    // Mantiene solo gli ultimi 14 giorni nel ledger.
    let cutoff = (now_local - ChronoDuration::days(ENERGY_LEDGER_RETENTION_DAYS))
        .format("%Y-%m-%d")
        .to_string();
    ledger.daily.retain(|k, _| k.as_str() >= cutoff.as_str());

    if let Ok(raw) = serde_json::to_string(&ledger) {
        let _ = store.set_meta_value(META_SMARTHOME_ENERGY_LEDGER, &raw);
    }

    // Costruisce la serie ordinata degli ultimi 7 giorni (incluso oggi, riempiendo a 0 i giorni mancanti).
    let mut daily_7: Vec<SmartHomeEnergyPoint> = Vec::with_capacity(7);
    let mut week_wh = 0.0f64;
    for offset in (0..7).rev() {
        let date_str = (now_local - ChronoDuration::days(offset))
            .format("%Y-%m-%d")
            .to_string();
        let pt = ledger
            .daily
            .get(&date_str)
            .cloned()
            .unwrap_or(SmartHomeEnergyPoint {
                date: date_str,
                wh: 0.0,
                peak_watts: 0.0,
            });
        week_wh += pt.wh;
        daily_7.push(pt);
    }

    let today_wh = ledger.daily.get(&today_str).map(|p| p.wh).unwrap_or(0.0);
    let today_kwh = (today_wh / 1000.0 * 1000.0).round() / 1000.0;
    let week_kwh = (week_wh / 1000.0 * 1000.0).round() / 1000.0;
    let estimated_today_eur = (today_kwh * config.energy_price_eur_kwh * 100.0).round() / 100.0;

    let mut top_devices: Vec<SmartHomeDeviceEnergy> = devices
        .iter()
        .filter_map(|d| {
            let wh_today = ledger.device_wh_today.get(&d.id).copied().unwrap_or(0.0);
            let current_watts = d.power_watts.filter(|w| w.is_finite() && *w >= 0.0).unwrap_or(0.0);
            if wh_today <= 0.0 && current_watts <= 0.0 && d.power_watts.is_none() {
                return None;
            }
            Some(SmartHomeDeviceEnergy {
                device_id: d.id.clone(),
                name: d.name.clone(),
                wh_today: (wh_today * 10.0).round() / 10.0,
                current_watts,
            })
        })
        .collect();
    top_devices.sort_by(|a, b| {
        b.wh_today
            .partial_cmp(&a.wh_today)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                b.current_watts
                    .partial_cmp(&a.current_watts)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });
    top_devices.truncate(6);

    let arera = crate::energy_plus::current_arera_band_at(now_local);
    SmartHomeEnergySummary {
        current_total_watts: (current_total_watts * 10.0).round() / 10.0,
        today_kwh,
        week_kwh,
        estimated_today_eur,
        power_limit_watts: limit,
        energy_price_eur_kwh: config.energy_price_eur_kwh,
        device_temp_warn_c: config.device_temp_warn_c,
        daily: daily_7,
        top_devices,
        active_alerts,
        arera_band: Some(arera.band),
        arera_label: Some(arera.label),
        arera_tip: Some(arera.appliance_tip),
    }
}

/// Filtra gli alert energetici/termici non ancora notificati negli ultimi 15 minuti (anti-spam)
/// e aggiorna i timestamp di cooldown persistenti in `kv_meta`.
pub(crate) fn take_fresh_alerts_to_notify(
    store: &MemoriaStore,
    alerts: &[SmartHomeEnergyAlert],
) -> Vec<SmartHomeEnergyAlert> {
    if alerts.is_empty() {
        return Vec::new();
    }
    let now_s = Utc::now().timestamp();
    let mut cooldowns: HashMap<String, i64> = store
        .get_meta_value(META_SMARTHOME_ALERT_COOLDOWN)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();

    let mut fresh = Vec::new();
    for a in alerts {
        let key = format!("{}:{}", a.id, a.level);
        let last = cooldowns.get(&key).copied().unwrap_or(0);
        if now_s - last >= ALERT_COOLDOWN_SECS {
            cooldowns.insert(key, now_s);
            fresh.push(a.clone());
        }
    }

    if !fresh.is_empty() {
        cooldowns.retain(|_, ts| now_s - *ts < ALERT_COOLDOWN_SECS * 4);
        if let Ok(raw) = serde_json::to_string(&cooldowns) {
            let _ = store.set_meta_value(META_SMARTHOME_ALERT_COOLDOWN, &raw);
        }
    }
    fresh
}

/// Rimuove spazi superflui e eventuali slash `/` finali da un URL base.
fn normalize_base_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

/// Normalizza un IP/hostname o URL aggiungendo `http://` se lo schema non è specificato.
fn normalize_host_or_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    }
}

/// Normalizza la categoria del dispositivo supportando alias in italiano e inglese (default: `"switch"`).
fn normalize_device_kind(raw: &str) -> String {
    match raw.trim().to_lowercase().as_str() {
        "light" | "luce" => "light",
        "switch" | "interruttore" => "switch",
        "plug" | "presa" => "plug",
        "climate" | "termostato" | "clima" => "climate",
        "cover" | "tapparella" => "cover",
        "fan" | "ventilatore" => "fan",
        "lock" | "serratura" => "lock",
        "alarm" | "allarme" => "alarm",
        "sensor" | "sensore" => "sensor",
        "scene" | "scena" => "scene",
        "media" => "media",
        _ => "switch",
    }
    .to_string()
}

/// Normalizza l'identificativo del protocollo supportato (default fallback: `"webhook"`).
fn normalize_protocol(raw: &str) -> String {
    match raw.trim().to_lowercase().as_str() {
        "home_assistant" | "ha" => "home_assistant",
        "shelly" => "shelly",
        "shelly_cloud" => "shelly_cloud",
        "matter" => "matter",
        "lg_thinq" => "lg_thinq",
        "tuya_smartlife" => "tuya_smartlife",
        "smartthings" => "smartthings",
        "bticino_legrand" => "bticino_legrand",
        "vimar" => "vimar",
        "ave_domina" => "ave_domina",
        "tplink_tapo" => "tplink_tapo",
        "switchbot" => "switchbot",
        "ezviz" => "ezviz",
        "hue" => "hue",
        "wled" => "wled",
        "tasmota" => "tasmota",
        "webhook" => "webhook",
        _ => "webhook",
    }
    .to_string()
}

/// Mappa sinonimi italiani/inglesi di comandi domotici verso verbi canonici interni.
fn normalize_command(raw: &str) -> String {
    match raw.trim().to_lowercase().as_str() {
        "on" | "accendi" | "turn_on" => "turn_on",
        "off" | "spegni" | "turn_off" => "turn_off",
        "toggle" | "inverti" | "commuta" => "toggle",
        "brightness" | "set_brightness" | "luminosita" => "set_brightness",
        "temp" | "set_temperature" | "temperatura" => "set_temperature",
        "open" | "apri" => "open",
        "close" | "chiudi" => "close",
        "lock" | "blocca" => "lock",
        "unlock" | "sblocca" => "unlock",
        "arm" | "arma" => "arm",
        "disarm" | "disarma" => "disarm",
        other => return other.to_string(),
    }
    .to_string()
}

/// Restituisce `true` per i tipi di dispositivo di sicurezza intrinsecamente critici (`lock`, `alarm`).
fn is_critical_kind(kind: &str) -> bool {
    matches!(kind, "lock" | "alarm")
}

/// Valuta se la coppia `(dispositivo, comando)` richiede conferma esplicita dell'utente.
fn is_critical_command(device: &SmartHomeDevice, command: &str) -> bool {
    device.is_critical
        || is_critical_kind(&device.kind)
        || matches!(command, "unlock" | "disarm" | "arm")
}

/// Converte una stringa libera in uno slug ASCII minuscolo separato da underscore `_`.
fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('_');
            prev_dash = true;
        }
    }
    out.trim_matches('_').to_string()
}

/// Genera un ID deterministico per dispositivo: `ha:<entity_id>` oppure `<protocol>:<slug(name)>`.
fn make_device_id(protocol: &str, name: &str, entity_id: Option<&str>) -> String {
    if protocol == "home_assistant" {
        if let Some(ent) = entity_id.map(str::trim).filter(|s| !s.is_empty()) {
            return format!("ha:{ent}");
        }
    }
    format!("{protocol}:{}", slugify(name))
}

/// Cerca un dispositivo per ID/entity_id/nome esatto (case-insensitive) con fallback a sottostringa del nome.
fn find_device(devices: &[SmartHomeDevice], query: &str) -> Option<SmartHomeDevice> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    devices
        .iter()
        .find(|d| {
            d.id.to_lowercase() == q
                || d.entity_id
                    .as_deref()
                    .map(|e| e.to_lowercase() == q)
                    .unwrap_or(false)
                || d.name.to_lowercase() == q
        })
        .cloned()
        .or_else(|| {
            // Fallback flessibile per riferimenti parziali provenienti dal linguaggio naturale dell'AI.
            devices
                .iter()
                .find(|d| d.name.to_lowercase().contains(&q))
                .cloned()
        })
}

/// Fonde gli stati live di Home Assistant nella lista dispositivi preservando nome e stanza locali.
fn merge_ha_devices(target: &mut Vec<SmartHomeDevice>, ha_devices: Vec<SmartHomeDevice>) {
    for ha in ha_devices {
        if let Some(existing) = target.iter_mut().find(|d| d.id == ha.id) {
            // Aggiorna solo telemetria/stato dinamico, preservando eventuali alias e stanze scelti dall'utente.
            existing.state = ha.state;
            existing.online = ha.online;
            existing.brightness = ha.brightness;
            existing.temperature = ha.temperature;
            existing.target_temperature = ha.target_temperature;
            existing.power_watts = ha.power_watts;
            existing.updated_at = ha.updated_at;
        } else {
            target.push(ha);
        }
    }
}

/// Restituisce la lista ordinata e deduplicata delle stanze non vuote tramite `BTreeSet`.
fn collect_sorted_rooms(devices: &[SmartHomeDevice]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for d in devices {
        if !d.room.trim().is_empty() {
            set.insert(d.room.trim().to_string());
        }
    }
    set.into_iter().collect()
}

/// Estrae un valore numerico `f64` da un `serde_json::Value` numerico o stringa numerica.
fn extract_numeric_value(value: &Option<Value>) -> Option<f64> {
    match value {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// Costruisce la tupla `(service_domain, service_name, body)` per le chiamate REST di Home Assistant.
///
/// Applica clamp difensivi per luminosità (`0..=100%`, con `0` mappato a `light.turn_off`)
/// e temperatura target dei termostati (`10..=32°C`).
fn build_ha_service_call(
    entity_id: &str,
    domain: &str,
    kind: &str,
    command: &str,
    value: Option<Value>,
) -> (&'static str, &'static str, Value) {
    let mut body = json!({ "entity_id": entity_id });
    match command {
        "turn_on" => ("homeassistant", "turn_on", body),
        "turn_off" => ("homeassistant", "turn_off", body),
        "toggle" => ("homeassistant", "toggle", body),
        "open" => ("cover", "open_cover", body),
        "close" => ("cover", "close_cover", body),
        "lock" => ("lock", "lock", body),
        "unlock" => ("lock", "unlock", body),
        "arm" => ("alarm_control_panel", "alarm_arm_away", body),
        "disarm" => ("alarm_control_panel", "alarm_disarm", body),
        "set_brightness" => {
            let pct = extract_numeric_value(&value).unwrap_or(100.0).clamp(0.0, 100.0) as u8;
            if pct == 0 {
                ("light", "turn_off", body)
            } else {
                body["brightness_pct"] = json!(pct);
                ("light", "turn_on", body)
            }
        }
        "set_temperature" => {
            let temp = extract_numeric_value(&value).unwrap_or(21.0).clamp(10.0, 32.0);
            body["temperature"] = json!(temp);
            ("climate", "set_temperature", body)
        }
        _ => {
            // Fallback sicuro: per una serratura preferisce sempre il blocco invece del toggle.
            if domain == "lock" || kind == "lock" {
                ("lock", "lock", body)
            } else {
                ("homeassistant", "toggle", body)
            }
        }
    }
}

/// Restituisce una copia del dispositivo con stato aggiornato in modo ottimistico dopo l'invio riuscito del comando.
///
/// Consente alla UI di riflettere immediatamente la variazione senza attendere il ciclo di polling successivo.
fn apply_optimistic_state(
    device: &SmartHomeDevice,
    command: &str,
    value: Option<Value>,
) -> SmartHomeDevice {
    let mut next = device.clone();
    next.updated_at = now_iso();
    match command {
        "turn_on" => {
            next.state = "on".to_string();
        }
        "turn_off" => {
            next.state = "off".to_string();
        }
        "toggle" => {
            next.state = if next.state == "on" { "off" } else { "on" }.to_string();
        }
        "open" => next.state = "open".to_string(),
        "close" => next.state = "closed".to_string(),
        "lock" => next.state = "locked".to_string(),
        "unlock" => next.state = "unlocked".to_string(),
        "arm" => next.state = "armed_away".to_string(),
        "disarm" => next.state = "disarmed".to_string(),
        "set_brightness" => {
            if let Some(pct) = extract_numeric_value(&value) {
                let p = pct.clamp(0.0, 100.0).round() as u8;
                next.brightness = Some(p);
                next.state = if p == 0 { "off" } else { "on" }.to_string();
            }
        }
        "set_temperature" => {
            if let Some(t) = extract_numeric_value(&value) {
                next.target_temperature = Some((t * 10.0).round() / 10.0);
                next.state = "heat".to_string();
            }
        }
        _ => {}
    }
    next
}

// ============================================================================
// 6. Test Unitari Offline
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_smarthome_config_devices_rooms_and_critical_guardrail() {
        let root = std::env::temp_dir().join(format!(
            "atlas_smarthome_test_1_{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(1)
        ));
        let store = MemoriaStore::new(root.join("store"));
        let svc = SmartHomeService::new(Client::new());

        let cfg = svc
            .update_config(
                &store,
                &SmartHomeConfigPatch {
                    enabled: Some(true),
                    ha_url: Some("http://homeassistant.local:8123/".to_string()),
                    ha_token: Some("ha-secret-token-123".to_string()),
                    hue_bridge_ip: Some("192.168.1.42".to_string()),
                    hue_api_key: Some("hue-key-xyz".to_string()),
                    require_confirm_critical: Some(true),
                    auto_refresh_sec: Some(12),
                    ..Default::default()
                },
            )
            .expect("aggiornamento config");
        assert!(cfg.enabled);
        assert_eq!(cfg.ha_url, "http://homeassistant.local:8123");
        assert!(cfg.ha_token_saved);
        assert!(cfg.hue_key_saved);
        assert_eq!(cfg.hue_bridge_ip, "http://192.168.1.42");

        // Inserisce una luce Shelly e una serratura critica
        let lamp = svc
            .upsert_device(
                &store,
                SmartHomeDevice {
                    name: "Luce Salotto".to_string(),
                    kind: "light".to_string(),
                    protocol: "shelly".to_string(),
                    room: "Soggiorno".to_string(),
                    endpoint_url: Some("http://192.168.1.77".to_string()),
                    ..Default::default()
                },
            )
            .expect("upsert luce");
        assert!(!lamp.is_critical);

        let door = svc
            .upsert_device(
                &store,
                SmartHomeDevice {
                    name: "Porta Ingresso".to_string(),
                    kind: "lock".to_string(),
                    protocol: "home_assistant".to_string(),
                    room: "Ingresso".to_string(),
                    entity_id: Some("lock.porta_ingresso".to_string()),
                    ..Default::default()
                },
            )
            .expect("upsert serratura");
        assert!(door.is_critical);

        // Guardrail: luce normale non genera pending action; serratura/unlock sì
        let normal_pending = parse_pending_smarthome_action(
            &store,
            &json!({ "device_id": lamp.id, "command": "turn_on" }).to_string(),
        );
        assert!(normal_pending.is_none());

        let crit_pending = parse_pending_smarthome_action(
            &store,
            &json!({ "device_id": door.id, "command": "unlock" }).to_string(),
        )
        .expect("azione critica attesa");
        assert_eq!(crit_pending.kind, "smarthome_command");

        // Scena multi-step salvata e rimovibile
        let scene = svc
            .upsert_scene(
                &store,
                SmartHomeScene {
                    name: "Sera Cinema".to_string(),
                    description: "Abbassa luce salotto".to_string(),
                    steps: vec![crate::types::SmartHomeSceneStep {
                        device_id: lamp.id.clone(),
                        command: "set_brightness".to_string(),
                        value: Some(json!(25)),
                    }],
                    ..Default::default()
                },
            )
            .expect("upsert scena");
        assert_eq!(scene.id, "scene:sera_cinema");

        let rt = tokio::runtime::Runtime::new().unwrap();
        let state = rt.block_on(svc.get_state(&store));
        assert_eq!(state.devices.len(), 2);
        assert_eq!(state.rooms, vec!["Ingresso".to_string(), "Soggiorno".to_string()]);
        assert_eq!(state.scenes.len(), 1);

        // Verifica supporto auto_refresh_sec = 0 (solo manuale) e ripristino periodico
        let manual_cfg = svc
            .update_config(
                &store,
                &SmartHomeConfigPatch {
                    auto_refresh_sec: Some(0),
                    ..Default::default()
                },
            )
            .expect("config manuale");
        assert_eq!(manual_cfg.auto_refresh_sec, 0);

        let periodic_cfg = svc
            .update_config(
                &store,
                &SmartHomeConfigPatch {
                    auto_refresh_sec: Some(30),
                    ..Default::default()
                },
            )
            .expect("config periodica");
        assert_eq!(periodic_cfg.auto_refresh_sec, 30);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_parse_home_assistant_states_and_prompt_block() {
        let ha_json = json!([
            {
                "entity_id": "light.soggiorno",
                "state": "on",
                "attributes": {
                    "friendly_name": "Lampada Soggiorno",
                    "area_name": "Soggiorno",
                    "brightness": 128
                }
            },
            {
                "entity_id": "climate.casa",
                "state": "heat",
                "attributes": {
                    "friendly_name": "Termostato Casa",
                    "area_name": "Corridoio",
                    "current_temperature": 20.5,
                    "temperature": 22.0
                }
            },
            {
                "entity_id": "lock.garage",
                "state": "locked",
                "attributes": {
                    "friendly_name": "Basculante Garage",
                    "area_name": "Garage"
                }
            }
        ]);

        let devices = parse_home_assistant_states(&ha_json);
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].brightness, Some(50));
        assert_eq!(devices[1].temperature, Some(20.5));
        assert_eq!(devices[1].target_temperature, Some(22.0));
        assert!(devices[2].is_critical);

        let state = SmartHomeState {
            config: SmartHomeConfig {
                enabled: true,
                ..Default::default()
            },
            devices,
            scenes: vec![SmartHomeScene {
                id: "scene:buonanotte".to_string(),
                name: "Buonanotte".to_string(),
                description: "Spegni tutto".to_string(),
                steps: vec![],
                updated_at: String::new(),
            }],
            rooms: vec!["Corridoio".into(), "Garage".into(), "Soggiorno".into()],
            ha_connected: true,
            ha_error: None,
            last_sync: None,
            energy: SmartHomeEnergySummary::default(),
        };

        let prompt = format_smarthome_prompt_block(&state);
        assert!(prompt.contains("Lampada Soggiorno"));
        assert!(prompt.contains("lum=50%"));
        assert!(prompt.contains("Basculante Garage"));
        assert!(prompt.contains("critico"));
        assert!(prompt.contains("Buonanotte"));
    }

    #[test]
    fn test_rinomina_e_stanza_dispositivo_persistono_su_resync() {
        let dir = std::env::temp_dir().join(format!(
            "atlas_sh_rename_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let store = MemoriaStore::new(&dir);
        let svc = SmartHomeService::new(Client::new());

        // Simula dispositivo importato dal connettore Shelly Cloud.
        let initial = SmartHomeDevice {
            id: "conn_shelly_cloud_8caab542be81".to_string(),
            name: "Shelly 8caab542be81".to_string(),
            kind: "plug".to_string(),
            protocol: "shelly_cloud".to_string(),
            room: "Shelly Cloud".to_string(),
            state: "off".to_string(),
            online: true,
            controllable: true,
            power_watts: Some(18.5),
            ..Default::default()
        };
        save_custom_devices(&store, std::slice::from_ref(&initial)).unwrap();

        // L'utente rinomina il dispositivo e cambia stanza: il protocollo `shelly_cloud`
        // e le metriche live (`power_watts`) devono rimanere intatti.
        let mut renamed = initial.clone();
        renamed.name = "Presa Caldaia".to_string();
        renamed.room = "Cucina".to_string();
        renamed.kind = "light".to_string();
        let saved = svc.upsert_device(&store, renamed).unwrap();
        assert_eq!(saved.protocol, "shelly_cloud");
        assert_eq!(saved.name, "Presa Caldaia");
        assert_eq!(saved.room, "Cucina");
        assert_eq!(saved.kind, "light");
        assert_eq!(saved.power_watts, Some(18.5));

        // Simula una nuova sync cloud con il nome tecnico originale: l'alias deve prevalere!
        let _ = crate::smarthome_connectors::upsert_connector_devices(
            &store,
            "shelly_cloud",
            &[initial],
        )
        .unwrap();
        let stored_after = load_custom_devices(&store);
        assert_eq!(stored_after[0].name, "Presa Caldaia");
        assert_eq!(stored_after[0].room, "Cucina");
        assert_eq!(stored_after[0].kind, "light");
    }

    #[test]
    fn test_energy_ledger_and_thermal_meter_alerts() {
        let dir = std::env::temp_dir().join(format!(
            "atlas_sh_energy_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let store = MemoriaStore::new(&dir);
        let cfg = SmartHomeConfig {
            power_limit_watts: 3000,
            energy_price_eur_kwh: 0.30,
            device_temp_warn_c: 75.0,
            ..Default::default()
        };

        let mut dev = SmartHomeDevice {
            id: "sh_1".to_string(),
            name: "Forno".to_string(),
            kind: "plug".to_string(),
            protocol: "shelly_cloud".to_string(),
            room: "Cucina".to_string(),
            state: "on".to_string(),
            online: true,
            controllable: true,
            power_watts: Some(3200.0),
            energy_wh: Some(1000.0),
            device_temperature: Some(86.2),
            ..Default::default()
        };

        let s1 = update_energy_ledger_and_evaluate_alerts(&store, &[dev.clone()], &cfg);
        assert_eq!(s1.daily.len(), 7, "lo storico grafico deve coprire sempre 7 giorni");
        assert_eq!(s1.active_alerts.len(), 2, "attesi alert contatore e temperatura critica");
        assert_eq!(s1.active_alerts[0].id, "meter_limit");
        assert_eq!(s1.active_alerts[0].level, "critical");
        assert_eq!(s1.active_alerts[1].level, "critical");

        // Cooldown anti-spam: prima chiamata restituisce entrambi, seconda immediata 0.
        assert_eq!(take_fresh_alerts_to_notify(&store, &s1.active_alerts).len(), 2);
        assert_eq!(take_fresh_alerts_to_notify(&store, &s1.active_alerts).len(), 0);

        // Secondo campionamento con +500 Wh sul contatore hardware: deve incrementare oggi/costo.
        dev.energy_wh = Some(1500.0);
        let s2 = update_energy_ledger_and_evaluate_alerts(&store, &[dev], &cfg);
        assert!((s2.today_kwh - 0.5).abs() < 0.001);
        assert!((s2.estimated_today_eur - 0.15).abs() < 0.01);

        // Verifica Voce Casa 3.0 nel prompt AI.
        let st = SmartHomeState {
            config: cfg,
            devices: vec![],
            scenes: vec![],
            rooms: vec![],
            ha_connected: false,
            ha_error: None,
            last_sync: None,
            energy: s2,
        };
        let prompt = format_smarthome_prompt_block(&st);
        assert!(prompt.contains("ALERT DOMOTICA ATTIVI"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_hue_pair_parser_e_ha_oauth_code_extractor() {
        let ok_hue = json!([{ "success": { "username": "hue-generated-key-abc" } }]);
        assert_eq!(
            parse_hue_pair_response(&ok_hue).unwrap(),
            "hue-generated-key-abc"
        );
        let btn_err = json!([{ "error": { "type": 101, "description": "link button not pressed" } }]);
        let msg = parse_hue_pair_response(&btn_err).unwrap_err().to_string();
        assert!(msg.contains("tasto fisico rotondo"), "messaggio guidato atteso: {msg}");

        assert_eq!(
            extract_ha_oauth_code("http://127.0.0.1:47821/?code=ha_code_99&state=xyz").as_deref(),
            Some("ha_code_99")
        );
        assert_eq!(extract_ha_oauth_code("pure_code_123").as_deref(), Some("pure_code_123"));
        assert_eq!(extract_ha_oauth_code("   "), None);
    }
}
