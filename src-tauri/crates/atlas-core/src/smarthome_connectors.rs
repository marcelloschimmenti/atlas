//! ATLAS Core — Registro & Gestore Connettori Domotica ("Skill" Cloud / OAuth / LAN, Fase 30)
//!
//! ## Ruolo del modulo
//! Sostituisce il modello basato esclusivamente sull'inserimento manuale di IP locali con un
//! catalogo unificato di **Connettori & Integrazioni Domotica** (concettualmente simile alle
//! Skill Alexa o a "Funziona con Google Nest"), mantenendo comunque invariati Home Assistant,
//! Philips Hue Bridge e MQTT locale.
//!
//! ## Architettura e flusso dati
//! 1. **Catalogo dichiarativo (`CONNECTOR_CATALOG`):** descrive i 9 ecosistemi supportati dalla
//!    Roadmap `v6.4.0 → v7.0.0` (`shelly_cloud`, `lg_thinq`, `tuya_smartlife`, `smartthings`,
//!    `bticino_legrand`, `vimar`, `ave_domina`, `tplink_tapo`, `switchbot`), comprensivi di badge
//!    di trasparenza (`API Ufficiale Cloud`, `API Ufficiale OAuth`, `LAN Locale`, `Cloud Trial / LAN`,
//!    `BYO Token`, `Community opt-in`), istruzioni guidate e link ai portali ufficiali.
//! 2. **Separazione sicura tra metadati e segreti:**
//!    - I campi non sensibili (`url`, `text`, `select`), il flag `enabled`, lo stato e il timestamp
//!      `last_sync` sono salvati in `MemoriaStore` (`kv_meta`, chiave `smarthome_connectors_meta_v1`).
//!    - Tutti i campi marcati `secret: true` vengono custoditi **esclusivamente** nel Vault cifrato
//!      AES-256-GCM tramite `store.save_secret("smarthome_conn:<id>:<field>", ...)` e non vengono
//!      mai restituiti al frontend (la UI riceve solo il flag booleano `saved`).
//! 3. **Rate-limiting e deduplica:** un `Mutex<HashMap<String, Instant>>` in memoria garantisce il
//!    rispetto del `rate_limit_ms` dichiarato dal singolo provider (es. `1000 ms` su Shelly Cloud).
//!    Gli helper `upsert_connector_devices` e `remove_connector_devices` aggiornano in sicurezza la
//!    stessa collezione `smarthome_custom_devices_v1` letta da `SmartHomeService`.

use crate::smarthome::{load_custom_devices, save_custom_devices};
use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, SmartHomeConnectorConfigInput, SmartHomeConnectorField,
    SmartHomeConnectorInfo, SmartHomeConnectorSyncResult, SmartHomeDevice,
};
use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ============================================================================
// 1. Costanti & Tipi Interni del Catalogo Connettori
// ============================================================================

/// Chiave metadati in `MemoriaStore` per configurazione non sensibile e stato dei connettori.
const META_CONNECTORS_KEY: &str = "smarthome_connectors_meta_v1";

/// Prefisso delle chiavi salvate in `VaultSecrets.extra_tokens` (AES-256-GCM).
const VAULT_SECRET_PREFIX: &str = "smarthome_conn:";

/// Definizione statica immutabile di un campo del modulo credenziali di un connettore.
struct FieldDef {
    key: &'static str,
    label: &'static str,
    placeholder: &'static str,
    kind: &'static str,
    required: bool,
    secret: bool,
    help: &'static str,
    options: &'static [&'static str],
}

/// Definizione statica di un connettore domotico registrato nel catalogo di ATLAS.
struct ConnectorDef {
    id: &'static str,
    name: &'static str,
    vendor: &'static str,
    badge: &'static str,
    badge_kind: &'static str,
    description: &'static str,
    docs_url: &'static str,
    setup_steps: &'static [&'static str],
    free_note: &'static str,
    rate_limit_ms: u64,
    /// `true` quando l'adattatore di rete live è già implementato in questa versione.
    live_implemented: bool,
    fields: &'static [FieldDef],
}

/// Catalogo ufficiale dei connettori domotici di ATLAS (Roadmap `v6.4.0 → v7.0.0`).
const CONNECTOR_CATALOG: &[ConnectorDef] = &[
    ConnectorDef {
        id: "shelly_cloud",
        name: "Shelly Cloud",
        vendor: "Shelly (Allterco)",
        badge: "API Ufficiale Cloud",
        badge_kind: "official_cloud",
        description: "Relè, luci, dimmer, tapparelle e misuratori energia (W/kWh) via Control API v2.",
        docs_url: "https://control.shelly.cloud",
        setup_steps: &[
            "Accedi a control.shelly.cloud con il tuo account Shelly.",
            "Apri Impostazioni utente → Authorization Cloud Key.",
            "Copia sia il Server URI (es. https://shelly-xx-eu.shelly.cloud) sia l'Auth Key.",
        ],
        free_note: "100% gratuito (limite API v2: 1 richiesta/sec; preferenza LAN quando raggiungibile).",
        rate_limit_ms: 1100,
        live_implemented: false,
        fields: &[
            FieldDef {
                key: "server_uri",
                label: "Server URI Shelly",
                placeholder: "https://shelly-xx-eu.shelly.cloud",
                kind: "url",
                required: true,
                secret: false,
                help: "Indirizzo del server assegnato al tuo account Shelly Cloud.",
                options: &[],
            },
            FieldDef {
                key: "auth_key",
                label: "Authorization Cloud Key",
                placeholder: "Incolla l'Auth Key Shelly",
                kind: "password",
                required: true,
                secret: true,
                help: "Custodita cifrata nel Vault locale (cambia se reimposti la password Shelly).",
                options: &[],
            },
        ],
    },
    ConnectorDef {
        id: "lg_thinq",
        name: "LG ThinQ",
        vendor: "LG Electronics",
        badge: "API Ufficiale Cloud",
        badge_kind: "official_cloud",
        description: "Lavatrice, asciugatrice, lavastoviglie, frigorifero e climatizzatori con stato ciclo.",
        docs_url: "https://connect-pat.lgthinq.com",
        setup_steps: &[
            "Apri connect-pat.lgthinq.com e accedi con email e password LG (evita login social SSO).",
            "Crea un nuovo Personal Access Token selezionando la lettura e controllo dispositivi.",
            "Incolla il token qui e verifica il codice paese (es. IT).",
        ],
        free_note: "100% gratuito tramite API ufficiale LG ThinQ Connect.",
        rate_limit_ms: 1500,
        live_implemented: false,
        fields: &[
            FieldDef {
                key: "pat_token",
                label: "Personal Access Token (PAT)",
                placeholder: "Incolla il token ThinQ Connect",
                kind: "password",
                required: true,
                secret: true,
                help: "LG mostra il token una sola volta alla creazione.",
                options: &[],
            },
            FieldDef {
                key: "country_code",
                label: "Codice Paese Account",
                placeholder: "IT",
                kind: "select",
                required: true,
                secret: false,
                help: "Deve coincidere con la regione in cui è registrato l'account LG.",
                options: &["IT", "DE", "FR", "ES", "GB", "US", "KR"],
            },
        ],
    },
    ConnectorDef {
        id: "bticino_legrand",
        name: "BTicino / Legrand",
        vendor: "Legrand / Netatmo Connect",
        badge: "API Ufficiale OAuth",
        badge_kind: "official_oauth",
        description: "Living Now, Livinglight with Netatmo, Smarther, prese, tapparelle e moduli energia.",
        docs_url: "https://dev.netatmo.com",
        setup_steps: &[
            "Crea un'app gratuita su dev.netatmo.com (sezione Works with Legrand / Home + Control).",
            "Copia Client ID e Client Secret e autorizza gli scope Home + Control.",
            "Incolla eventuale Refresh Token OAuth 2.0 per il rinnovo automatico.",
        ],
        free_note: "100% gratuito con account developer self-service Netatmo Connect.",
        rate_limit_ms: 1500,
        live_implemented: false,
        fields: &[
            FieldDef {
                key: "client_id",
                label: "OAuth Client ID",
                placeholder: "Client ID Netatmo Connect",
                kind: "text",
                required: true,
                secret: false,
                help: "Identificativo dell'app creata sul portale Netatmo Connect.",
                options: &[],
            },
            FieldDef {
                key: "client_secret",
                label: "OAuth Client Secret",
                placeholder: "Client Secret Netatmo Connect",
                kind: "password",
                required: true,
                secret: true,
                help: "Salvato cifrato esclusivamente nel Vault AES-256-GCM.",
                options: &[],
            },
            FieldDef {
                key: "refresh_token",
                label: "Refresh Token OAuth 2.0",
                placeholder: "Opzionale in fase di preparazione",
                kind: "password",
                required: false,
                secret: true,
                help: "Consente ad ATLAS di rinnovare automaticamente l'accesso senza rieffettuare login.",
                options: &[],
            },
        ],
    },
    ConnectorDef {
        id: "tuya_smartlife",
        name: "SmartLife / Tuya",
        vendor: "Tuya Smart",
        badge: "Cloud Trial / LAN",
        badge_kind: "trial_cloud",
        description: "Prese, lampadine, interruttori, termostati e tapparelle compatibili Tuya / SmartLife.",
        docs_url: "https://iot.tuya.com",
        setup_steps: &[
            "Registrati su iot.tuya.com e crea un progetto Cloud Development (Trial gratuito).",
            "Collega l'app SmartLife/Tuya in Devices → Link Tuya App Account.",
            "Copia Access ID, Access Secret e scegli il data center (EU consigliato).",
        ],
        free_note: "Trial gratuito limitato (~26k req/mese); supporta local_key LAN senza limiti di quota.",
        rate_limit_ms: 2000,
        live_implemented: false,
        fields: &[
            FieldDef {
                key: "region",
                label: "Regione Data Center",
                placeholder: "EU",
                kind: "select",
                required: true,
                secret: false,
                help: "Per account italiani selezionare normalmente EU (Central Europe).",
                options: &["EU", "US", "CN", "IN"],
            },
            FieldDef {
                key: "access_id",
                label: "Access ID / Client ID",
                placeholder: "Access ID progetto Tuya",
                kind: "text",
                required: true,
                secret: false,
                help: "Presente nella panoramica del progetto Cloud Development.",
                options: &[],
            },
            FieldDef {
                key: "access_secret",
                label: "Access Secret / Client Secret",
                placeholder: "Incolla l'Access Secret",
                kind: "password",
                required: true,
                secret: true,
                help: "Salvato cifrato nel Vault locale.",
                options: &[],
            },
        ],
    },
    ConnectorDef {
        id: "smartthings",
        name: "Samsung SmartThings",
        vendor: "Samsung",
        badge: "BYO Token",
        badge_kind: "byo_token",
        description: "Elettrodomestici Samsung, sensori Zigbee/Z-Wave e dispositivi collegati all'hub SmartThings.",
        docs_url: "https://account.smartthings.com/tokens",
        setup_steps: &[
            "Verifica la disponibilità dei Personal Access Token sul tuo account SmartThings.",
            "Incolla un token BYO con permessi di lettura e comando dispositivi.",
            "In alternativa, collega SmartThings tramite Home Assistant locale (100% gratuito).",
        ],
        free_note: "Attenzione: Samsung limita i PAT liberi per uso programmatico; fallback gratuito via Home Assistant.",
        rate_limit_ms: 1500,
        live_implemented: false,
        fields: &[
            FieldDef {
                key: "pat_token",
                label: "Personal Access Token (BYO)",
                placeholder: "Bearer token SmartThings",
                kind: "password",
                required: true,
                secret: true,
                help: "Token opzionale fornito dall'utente; custodito nel Vault locale.",
                options: &[],
            },
        ],
    },
    ConnectorDef {
        id: "vimar",
        name: "Vimar View / By-me Plus",
        vendor: "Vimar",
        badge: "LAN Locale / Community",
        badge_kind: "lan_local",
        description: "Luci, dimmer, tapparelle, clima e energia su gateway By-me Plus (01410/01411) o View Wireless.",
        docs_url: "https://www.vimar.com",
        setup_steps: &[
            "Per By-me Plus: indica l'IP del gateway locale (01410/01411) e il codice di setup da VIEW Pro.",
            "Per View Wireless: usa il bridge HomeKit locale (senza dispositivi Apple) via Home Assistant.",
            "In alternativa, scegli la modalità Community Cloud opt-in (soggetta a variazioni Vimar).",
        ],
        free_note: "100% gratuito (nessun OAuth pubblico self-service Vimar; consigliata modalità LAN locale).",
        rate_limit_ms: 1000,
        live_implemented: false,
        fields: &[
            FieldDef {
                key: "mode",
                label: "Modalità Connessione",
                placeholder: "byme_lan",
                kind: "select",
                required: true,
                secret: false,
                help: "LAN diretta consigliata per stabilità e latenza zero.",
                options: &["byme_lan", "homekit_bridge", "view_cloud_optin"],
            },
            FieldDef {
                key: "gateway_host",
                label: "IP Gateway / Email View",
                placeholder: "es. 192.168.1.40 oppure email",
                kind: "text",
                required: true,
                secret: false,
                help: "Indirizzo IP locale del gateway By-me Plus o username per sync cloud opt-in.",
                options: &[],
            },
            FieldDef {
                key: "secret_value",
                label: "Setup Code / Password",
                placeholder: "Codice locale VIEW Pro o password",
                kind: "password",
                required: true,
                secret: true,
                help: "Salvato cifrato nel Vault locale.",
                options: &[],
            },
        ],
    },
    ConnectorDef {
        id: "ave_domina",
        name: "AVE Domina Smart / Plus",
        vendor: "AVE",
        badge: "LAN Locale",
        badge_kind: "lan_local",
        description: "Luci, dimmer, tapparelle, termostati, scenari e zone allarme via webserver AVE locale.",
        docs_url: "https://www.ave.it",
        setup_steps: &[
            "Inserisci l'indirizzo IP o hostname del webserver AVE sulla rete domestica (es. 192.168.1.60).",
            "Se attivo l'autologin locale, lascia opzionali username e password.",
            "In caso contrario indica le credenziali del webserver locale.",
        ],
        free_note: "100% gratuito e locale (AVE Connect non espone OAuth pubblico self-service).",
        rate_limit_ms: 800,
        live_implemented: false,
        fields: &[
            FieldDef {
                key: "webserver_url",
                label: "URL / IP Webserver AVE",
                placeholder: "http://192.168.1.60",
                kind: "url",
                required: true,
                secret: false,
                help: "Indirizzo del modulo webserver AVE raggiungibile nella tua LAN.",
                options: &[],
            },
            FieldDef {
                key: "username",
                label: "Username (opzionale)",
                placeholder: "admin",
                kind: "text",
                required: false,
                secret: false,
                help: "Non necessario se sul webserver è abilitato l'autologin locale.",
                options: &[],
            },
            FieldDef {
                key: "password",
                label: "Password (opzionale)",
                placeholder: "Password webserver locale",
                kind: "password",
                required: false,
                secret: true,
                help: "Salvata cifrata nel Vault locale.",
                options: &[],
            },
        ],
    },
    ConnectorDef {
        id: "tplink_tapo",
        name: "TP-Link Tapo",
        vendor: "TP-Link",
        badge: "LAN Locale / Community",
        badge_kind: "community_optin",
        description: "Prese P100/P110, lampadine, strisce LED e hub Tapo via LAN locale autenticata o Matter.",
        docs_url: "https://www.tapo.com",
        setup_steps: &[
            "Per LAN locale (consigliato): attiva Account di terze parti nell'app Tapo.",
            "Inserisci email, password Tapo e (in LAN) IP del dispositivo o sottorete.",
            "Il cloud ufficiale Tapo OAuth è riservato a partner aziendali approvati.",
        ],
        free_note: "100% gratuito in LAN/Matter; modalità cloud community opt-in marcata come sperimentale.",
        rate_limit_ms: 1200,
        live_implemented: false,
        fields: &[
            FieldDef {
                key: "mode",
                label: "Modalità Connessione",
                placeholder: "lan_local",
                kind: "select",
                required: true,
                secret: false,
                help: "Scegli tra controllo LAN diretto o sync cloud community opt-in.",
                options: &["lan_local", "cloud_community_optin"],
            },
            FieldDef {
                key: "email",
                label: "Email Account Tapo",
                placeholder: "nome@esempio.it",
                kind: "text",
                required: true,
                secret: false,
                help: "Usata per l'autenticazione locale dei dispositivi Tapo moderni.",
                options: &[],
            },
            FieldDef {
                key: "password",
                label: "Password Tapo",
                placeholder: "Password account Tapo",
                kind: "password",
                required: true,
                secret: true,
                help: "Custodita esclusivamente nel Vault cifrato AES-256-GCM.",
                options: &[],
            },
        ],
    },
    ConnectorDef {
        id: "switchbot",
        name: "SwitchBot",
        vendor: "SwitchBot",
        badge: "API Ufficiale Cloud",
        badge_kind: "official_cloud",
        description: "Bot, tende motorizzate, hub IR, sensori temperatura/umidità e prese SwitchBot.",
        docs_url: "https://github.com/OpenWonderLabs/SwitchBotAPI",
        setup_steps: &[
            "Apri l'app SwitchBot → Profilo → Preferenze → tocca 10 volte la versione app.",
            "Apri Opzioni sviluppatore e genera Open Token e Secret Key.",
            "Incolla entrambi i valori qui per sincronizzare i dispositivi.",
        ],
        free_note: "100% gratuito tramite SwitchBot Open API v1.1.",
        rate_limit_ms: 1000,
        live_implemented: false,
        fields: &[
            FieldDef {
                key: "token",
                label: "Open Token",
                placeholder: "Token SwitchBot v1.1",
                kind: "password",
                required: true,
                secret: true,
                help: "Custodito cifrato nel Vault locale.",
                options: &[],
            },
            FieldDef {
                key: "secret",
                label: "Secret Key",
                placeholder: "Secret Key SwitchBot v1.1",
                kind: "password",
                required: true,
                secret: true,
                help: "Usata per la firma HMAC-SHA256 delle richieste API v1.1.",
                options: &[],
            },
        ],
    },
];

/// Stato persistito non sensibile per un singolo connettore in `kv_meta`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct StoredConnectorMeta {
    enabled: bool,
    values: HashMap<String, String>,
    status: String,
    last_sync: Option<String>,
    last_message: String,
}

/// Mappa completa dei metadati connettori indicizzata per `connector_id`.
type StoredConnectorsMap = HashMap<String, StoredConnectorMeta>;

// ============================================================================
// 2. Servizio SmartHomeConnectorsService
// ============================================================================

/// Orchestratore dei connettori domotici ("Skill" Cloud / OAuth / LAN) di ATLAS.
///
/// Condivide il `reqwest::Client` di `AtlasCore` e mantiene un rate-limiter in memoria
/// per proteggere i limiti gratuiti delle API remote (es. Shelly Cloud `1 req/s`).
#[derive(Clone)]
pub struct SmartHomeConnectorsService {
    #[allow(dead_code)]
    client: Client,
    /// Istante dell'ultima richiesta eseguita per ciascun `connector_id`.
    last_call: Arc<Mutex<HashMap<String, Instant>>>,
}

impl SmartHomeConnectorsService {
    /// Inizializza il gestore dei connettori riusando il client HTTP condiviso.
    pub fn new(client: Client) -> Self {
        Self {
            client,
            last_call: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Restituisce il catalogo completo dei connettori arricchito con stato live,
    /// conteggio dei dispositivi importati e soli flag booleani per i campi segreti.
    pub fn list_connectors(&self, store: &MemoriaStore) -> Vec<SmartHomeConnectorInfo> {
        let meta_map = load_connectors_meta(store);
        let devices = load_custom_devices(store);

        CONNECTOR_CATALOG
            .iter()
            .map(|def| build_connector_info(def, meta_map.get(def.id), store, &devices))
            .collect()
    }

    /// Aggiorna configurazione, flag di attivazione e credenziali di un connettore.
    ///
    /// - I campi `secret: true` sono salvati **solo** nel Vault (`extra_tokens`); se omessi
    ///   o lasciati vuoti, l'eventuale segreto già memorizzato nel Vault viene preservato.
    /// - I campi non segreti (`url`, `text`, `select`) sono salvati nei metadati JSON.
    pub fn configure_connector(
        &self,
        store: &MemoriaStore,
        input: SmartHomeConnectorConfigInput,
    ) -> AtlasResult<SmartHomeConnectorInfo> {
        let def = find_connector_def(&input.connector_id)?;
        let mut meta_map = load_connectors_meta(store);
        let entry = meta_map.entry(def.id.to_string()).or_default();

        for field in def.fields {
            if let Some(raw_val) = input.values.get(field.key) {
                let clean = raw_val.trim();
                if field.secret {
                    // Preserva il segreto esistente se l'utente lascia il campo password vuoto.
                    if !clean.is_empty() {
                        store.save_secret(&secret_key(def.id, field.key), clean)?;
                    }
                } else {
                    if clean.is_empty() {
                        entry.values.remove(field.key);
                    } else {
                        entry.values.insert(field.key.to_string(), clean.to_string());
                    }
                }
            }
        }

        let configured = is_connector_configured(def, entry, store);
        if input.enabled && !configured {
            return Err(AtlasError::Messaggio(format!(
                "Completa tutti i campi obbligatori per attivare '{}'.",
                def.name
            )));
        }

        entry.enabled = input.enabled;
        entry.status = if configured {
            if entry.enabled {
                "ready".to_string()
            } else {
                "disconnected".to_string()
            }
        } else {
            "disconnected".to_string()
        };
        entry.last_message = if configured {
            if def.live_implemented {
                "Credenziali salvate nel Vault locale: pronto per la sincronizzazione.".to_string()
            } else {
                "Credenziali salvate nel Vault locale (adattatore di rete in arrivo nelle Fasi 31–33)."
                    .to_string()
            }
        } else {
            "Configurazione salvata (mancano ancora campi obbligatori).".to_string()
        };

        save_connectors_meta(store, &meta_map)?;
        let devices = load_custom_devices(store);
        Ok(build_connector_info(def, meta_map.get(def.id), store, &devices))
    }

    /// Esegue una sincronizzazione controllata (con rate-limit) su un singolo connettore.
    ///
    /// Nella Fase 30 valida credenziali, rate-limit e pipeline di stato/merge; gli adattatori
    /// HTTP/OAuth/WebSocket reali dei singoli brand vengono collegati progressivamente nelle
    /// Fasi 31 (Shelly Cloud, LG ThinQ), 32 (Tuya, SmartThings) e 33 (BTicino, Vimar, AVE, Tapo).
    pub async fn sync_connector(
        &self,
        store: &MemoriaStore,
        connector_id: &str,
    ) -> AtlasResult<SmartHomeConnectorSyncResult> {
        let def = find_connector_def(connector_id)?;
        let mut meta_map = load_connectors_meta(store);
        let entry = meta_map.entry(def.id.to_string()).or_default();

        if !is_connector_configured(def, entry, store) {
            return Err(AtlasError::Messaggio(format!(
                "Connettore '{}' non ancora configurato: inserisci prima le credenziali.",
                def.name
            )));
        }

        // Rate-limiter per provider (evita errori HTTP 429 su API gratuite come Shelly v2).
        if let Some(wait_ms) = self.check_and_mark_rate_limit(def.id, def.rate_limit_ms) {
            return Err(AtlasError::Messaggio(format!(
                "Attendi {:.1}s prima di risincronizzare '{}' (limite API gratuite).",
                wait_ms as f64 / 1000.0,
                def.name
            )));
        }

        let now_iso = Utc::now().to_rfc3339();
        entry.last_sync = Some(now_iso.clone());

        // Segnaposto pulito per Fase 30: nessuna chiamata fittizia o dispositivo simulato.
        let message = format!(
            "Connettore '{}' verificato e pronto nel Vault (sync API live previsto nelle Fasi 31–33).",
            def.name
        );
        entry.status = "ready".to_string();
        entry.last_message = message.clone();
        save_connectors_meta(store, &meta_map)?;

        Ok(SmartHomeConnectorSyncResult {
            ok: true,
            connector_id: def.id.to_string(),
            message,
            imported_count: 0,
            updated_count: 0,
            devices: Vec::new(),
            synced_at: now_iso,
        })
    }

    /// Disconnette un connettore eliminando tutti i segreti salvati nel Vault, azzerando
    /// i metadati non sensibili e rimuovendo eventuali dispositivi importati da quel provider.
    pub fn disconnect_connector(
        &self,
        store: &MemoriaStore,
        connector_id: &str,
    ) -> AtlasResult<SmartHomeConnectorInfo> {
        let def = find_connector_def(connector_id)?;
        for field in def.fields {
            if field.secret {
                let _ = store.delete_secret(&secret_key(def.id, field.key));
            }
        }

        let mut meta_map = load_connectors_meta(store);
        meta_map.remove(def.id);
        save_connectors_meta(store, &meta_map)?;

        // Pulisce anche eventuali dispositivi precedentemente importati da questo connettore.
        let _ = remove_connector_devices(store, def.id)?;

        let devices = load_custom_devices(store);
        Ok(build_connector_info(def, None, store, &devices))
    }

    /// Controlla se è trascorso l'intervallo minimo `rate_limit_ms` dall'ultima chiamata.
    /// Restituisce `Some(remaining_ms)` se va atteso, altrimenti aggiorna il timestamp e torna `None`.
    fn check_and_mark_rate_limit(&self, connector_id: &str, rate_limit_ms: u64) -> Option<u64> {
        if rate_limit_ms == 0 {
            return None;
        }
        let mut guard = self.last_call.lock().ok()?;
        let now = Instant::now();
        if let Some(prev) = guard.get(connector_id) {
            let elapsed = now.duration_since(*prev);
            let min_gap = Duration::from_millis(rate_limit_ms);
            if elapsed < min_gap {
                return Some((min_gap - elapsed).as_millis() as u64);
            }
        }
        guard.insert(connector_id.to_string(), now);
        None
    }
}

// ============================================================================
// 3. Helper Puri & Gestione Dispositivi Connettore in Storage
// ============================================================================

/// Risolve la definizione statica di un connettore oppure restituisce errore esplicito.
fn find_connector_def(connector_id: &str) -> AtlasResult<&'static ConnectorDef> {
    let target = connector_id.trim();
    CONNECTOR_CATALOG
        .iter()
        .find(|def| def.id == target)
        .ok_or_else(|| AtlasError::Messaggio(format!("Connettore domotico sconosciuto: '{}'.", target)))
}

/// Costruisce la chiave Vault univoca per una coppia `(connector_id, field_key)`.
fn secret_key(connector_id: &str, field_key: &str) -> String {
    format!("{VAULT_SECRET_PREFIX}{connector_id}:{field_key}")
}

/// Prefisso deterministico applicato all'`id` dei dispositivi importati da un connettore.
pub fn connector_device_prefix(connector_id: &str) -> String {
    format!("conn_{connector_id}_")
}

/// Carica la mappa JSON dei metadati non sensibili dei connettori.
fn load_connectors_meta(store: &MemoriaStore) -> StoredConnectorsMap {
    store
        .get_meta_value(META_CONNECTORS_KEY)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Salva la mappa JSON dei metadati non sensibili dei connettori.
fn save_connectors_meta(store: &MemoriaStore, map: &StoredConnectorsMap) -> AtlasResult<()> {
    let raw = serde_json::to_string(map)?;
    store.set_meta_value(META_CONNECTORS_KEY, &raw)
}

/// Verifica se tutti i campi obbligatori di un connettore sono presenti (in meta o nel Vault).
fn is_connector_configured(
    def: &ConnectorDef,
    meta: &StoredConnectorMeta,
    store: &MemoriaStore,
) -> bool {
    def.fields.iter().all(|f| {
        if !f.required {
            return true;
        }
        if f.secret {
            store
                .get_secret(&secret_key(def.id, f.key))
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false)
        } else {
            meta.values
                .get(f.key)
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false)
        }
    })
}

/// Costruisce la vista pubblica `SmartHomeConnectorInfo` oscurando rigorosamente i segreti.
fn build_connector_info(
    def: &ConnectorDef,
    meta_opt: Option<&StoredConnectorMeta>,
    store: &MemoriaStore,
    devices: &[SmartHomeDevice],
) -> SmartHomeConnectorInfo {
    let default_meta = StoredConnectorMeta::default();
    let meta = meta_opt.unwrap_or(&default_meta);
    let configured = is_connector_configured(def, meta, store);
    let prefix = connector_device_prefix(def.id);
    let device_count = devices
        .iter()
        .filter(|d| d.id.starts_with(&prefix) || d.protocol == def.id)
        .count();

    let fields = def
        .fields
        .iter()
        .map(|f| {
            let saved = if f.secret {
                store
                    .get_secret(&secret_key(def.id, f.key))
                    .map(|v| !v.trim().is_empty())
                    .unwrap_or(false)
            } else {
                meta.values
                    .get(f.key)
                    .map(|v| !v.trim().is_empty())
                    .unwrap_or(false)
            };
            let value = if f.secret {
                // Mai restituire valori segreti in chiaro al renderer.
                String::new()
            } else {
                meta.values
                    .get(f.key)
                    .cloned()
                    .or_else(|| {
                        if f.kind == "select" {
                            f.options.first().map(|s| (*s).to_string())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default()
            };
            SmartHomeConnectorField {
                key: f.key.to_string(),
                label: f.label.to_string(),
                placeholder: f.placeholder.to_string(),
                kind: f.kind.to_string(),
                required: f.required,
                secret: f.secret,
                help: f.help.to_string(),
                options: f.options.iter().map(|s| (*s).to_string()).collect(),
                value,
                saved,
            }
        })
        .collect();

    let status = if !configured {
        "disconnected".to_string()
    } else if !meta.status.is_empty() {
        meta.status.clone()
    } else if meta.enabled {
        "ready".to_string()
    } else {
        "disconnected".to_string()
    };

    SmartHomeConnectorInfo {
        id: def.id.to_string(),
        name: def.name.to_string(),
        vendor: def.vendor.to_string(),
        badge: def.badge.to_string(),
        badge_kind: def.badge_kind.to_string(),
        description: def.description.to_string(),
        docs_url: def.docs_url.to_string(),
        setup_steps: def.setup_steps.iter().map(|s| (*s).to_string()).collect(),
        free_note: def.free_note.to_string(),
        rate_limit_ms: def.rate_limit_ms,
        fields,
        enabled: meta.enabled,
        configured,
        status,
        last_sync: meta.last_sync.clone(),
        last_message: meta.last_message.clone(),
        device_count,
        live_implemented: def.live_implemented,
    }
}

/// Inserisce o aggiorna nella lista persistita i dispositivi scoperti da un connettore,
/// preservando tutti i dispositivi di altri connettori o aggiunti manualmente.
///
/// Restituisce la coppia `(imported_count, updated_count)`.
#[allow(dead_code)]
pub(crate) fn upsert_connector_devices(
    store: &MemoriaStore,
    connector_id: &str,
    incoming: &[SmartHomeDevice],
) -> AtlasResult<(usize, usize)> {
    let prefix = connector_device_prefix(connector_id);
    let mut existing = load_custom_devices(store);
    let mut imported = 0usize;
    let mut updated = 0usize;

    for dev in incoming {
        let mut normalized = dev.clone();
        if !normalized.id.starts_with(&prefix) {
            normalized.id = format!("{prefix}{}", normalized.id);
        }
        if let Some(slot) = existing.iter_mut().find(|x| x.id == normalized.id) {
            *slot = normalized;
            updated += 1;
        } else {
            existing.push(normalized);
            imported += 1;
        }
    }

    save_custom_devices(store, &existing)?;
    Ok((imported, updated))
}

/// Rimuove dalla lista persistita tutti i dispositivi associati a un connettore disconnesso.
pub(crate) fn remove_connector_devices(
    store: &MemoriaStore,
    connector_id: &str,
) -> AtlasResult<usize> {
    let prefix = connector_device_prefix(connector_id);
    let mut existing = load_custom_devices(store);
    let before = existing.len();
    existing.retain(|d| !d.id.starts_with(&prefix));
    let removed = before.saturating_sub(existing.len());
    if removed > 0 {
        save_custom_devices(store, &existing)?;
    }
    Ok(removed)
}

// ============================================================================
// 4. Test Unitari Rust
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_store(label: &str) -> MemoriaStore {
        let dir: PathBuf = std::env::temp_dir().join(format!(
            "atlas_connectors_test_{}_{}",
            label,
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        MemoriaStore::new(dir)
    }

    #[test]
    fn test_catalogo_connettori_e_sicurezza_vault() {
        let store = temp_store("vault");
        let svc = SmartHomeConnectorsService::new(Client::new());

        let list = svc.list_connectors(&store);
        assert_eq!(list.len(), 9, "il catalogo deve esporre i 9 ecosistemi pianificati");
        assert!(list.iter().any(|c| c.id == "shelly_cloud"));
        assert!(list.iter().any(|c| c.id == "lg_thinq"));
        assert!(list.iter().any(|c| c.id == "bticino_legrand"));
        assert!(list.iter().any(|c| c.id == "vimar"));
        assert!(list.iter().any(|c| c.id == "ave_domina"));
        assert!(list.iter().any(|c| c.id == "tplink_tapo"));

        // Salvataggio credenziali Shelly Cloud: il segreto deve andare solo nel Vault.
        let mut values = HashMap::new();
        values.insert("server_uri".into(), "https://shelly-12-eu.shelly.cloud".into());
        values.insert("auth_key".into(), "SUPER_SECRET_SHELLY_KEY".into());

        let info = svc
            .configure_connector(
                &store,
                SmartHomeConnectorConfigInput {
                    connector_id: "shelly_cloud".into(),
                    enabled: true,
                    values,
                },
            )
            .expect("configurazione shelly_cloud valida");

        assert!(info.configured);
        assert!(info.enabled);
        let auth_field = info.fields.iter().find(|f| f.key == "auth_key").unwrap();
        assert!(auth_field.saved, "flag saved deve essere true");
        assert!(auth_field.value.is_empty(), "il segreto non deve mai essere esposto in chiaro");

        // Il segreto deve invece essere leggibile internamente dal Vault.
        assert_eq!(
            store.get_secret("smarthome_conn:shelly_cloud:auth_key").as_deref(),
            Some("SUPER_SECRET_SHELLY_KEY")
        );

        // Lasciare vuoto il campo password durante un nuovo salvataggio preserva il segreto.
        let mut update_only_url = HashMap::new();
        update_only_url.insert("auth_key".into(), "".into());
        let info2 = svc
            .configure_connector(
                &store,
                SmartHomeConnectorConfigInput {
                    connector_id: "shelly_cloud".into(),
                    enabled: true,
                    values: update_only_url,
                },
            )
            .expect("aggiornamento senza sovrascrivere il segreto");
        assert!(info2.configured);
        assert_eq!(
            store.get_secret("smarthome_conn:shelly_cloud:auth_key").as_deref(),
            Some("SUPER_SECRET_SHELLY_KEY")
        );
    }

    #[tokio::test]
    async fn test_sync_rate_limit_e_disconnessione() {
        let store = temp_store("sync");
        let svc = SmartHomeConnectorsService::new(Client::new());

        let mut values = HashMap::new();
        values.insert("server_uri".into(), "https://shelly-12-eu.shelly.cloud".into());
        values.insert("auth_key".into(), "KEY_TEST".into());
        svc.configure_connector(
            &store,
            SmartHomeConnectorConfigInput {
                connector_id: "shelly_cloud".into(),
                enabled: true,
                values,
            },
        )
        .unwrap();

        // Inserisce un dispositivo collegato al connettore per verificarne la rimozione al disconnect.
        let sample_dev = SmartHomeDevice {
            id: "relay_1".into(),
            name: "Presa Studio".into(),
            kind: "plug".into(),
            protocol: "shelly_cloud".into(),
            room: "Studio".into(),
            state: "on".into(),
            online: true,
            controllable: true,
            ..Default::default()
        };
        let (imp, upd) = upsert_connector_devices(&store, "shelly_cloud", &[sample_dev]).unwrap();
        assert_eq!((imp, upd), (1, 0));

        // Prima sync consentita, seconda immediata bloccata dal rate-limiter.
        let res = svc.sync_connector(&store, "shelly_cloud").await.unwrap();
        assert!(res.ok);
        let err = svc.sync_connector(&store, "shelly_cloud").await.unwrap_err();
        assert!(err.to_string().contains("Attendi"));

        // La disconnessione rimuove segreto nel Vault e dispositivi importati.
        let disconnected = svc.disconnect_connector(&store, "shelly_cloud").unwrap();
        assert!(!disconnected.configured);
        assert_eq!(disconnected.device_count, 0);
        assert!(store.get_secret("smarthome_conn:shelly_cloud:auth_key").is_none());
        assert!(load_custom_devices(&store).is_empty());
    }
}
