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
        live_implemented: true,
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
        live_implemented: true,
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
        live_implemented: true,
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
        badge: "Gratuito (rinnovabile) / LAN",
        badge_kind: "official_cloud",
        description: "Prese, lampadine, interruttori, termostati e tapparelle compatibili Tuya / SmartLife.",
        docs_url: "https://iot.tuya.com",
        setup_steps: &[
            "Registrati su iot.tuya.com e crea un progetto Cloud Development (servizio IoT Core gratuito).",
            "Collega l'app SmartLife/Tuya in Devices → Link Tuya App Account.",
            "Copia Access ID, Access Secret e scegli il data center (EU). Se il piano scade, richiedi 'Extend Trial Period' gratuito (rinnovabile ogni 6 mesi) oppure usa local_key LAN.",
        ],
        free_note: "Alexa e Google usano l'accordo commerciale partner Tuya; per app esterne il portale iot.tuya.com offre IoT Core gratuito rinnovabile ogni 6 mesi (oppure controllo local_key LAN senza cloud).",
        rate_limit_ms: 2000,
        live_implemented: true,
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
            FieldDef {
                key: "local_keys_json",
                label: "Mappa local_key LAN opzionale (JSON)",
                placeholder: "{\"device_id\":\"local_key\"}",
                kind: "password",
                required: false,
                secret: true,
                help: "Opzionale per controllo LAN diretto senza consumare quota cloud mensile.",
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
        live_implemented: true,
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
        live_implemented: true,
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
        live_implemented: true,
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
        live_implemented: true,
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
        live_implemented: true,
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
    ConnectorDef {
        id: "ezviz",
        name: "EZVIZ",
        vendor: "EZVIZ",
        badge: "API Ufficiale / RTSP LAN",
        badge_kind: "official_cloud",
        description: "Telecamere Wi-Fi, videocitofoni, campane e prese smart via EZVIZ Open Platform o RTSP locale.",
        docs_url: "https://open.ezvizlife.com",
        setup_steps: &[
            "Cloud Open Platform (anche telecamere a batteria): crea un'app gratuita su open.ezvizlife.com e copia AppKey e AppSecret.",
            "In alternativa (LAN locale zero-latenza): abilita 'LAN Live View' nell'app EZVIZ, disattiva 'Image Encryption' e usa il codice di verifica a 6 lettere dell'etichetta.",
            "Scegli la modalità 'open_platform' (default) oppure 'rtsp_lan'.",
        ],
        free_note: "100% gratuito sia via RTSP/ONVIF locale sia con account developer EZVIZ Open Platform.",
        rate_limit_ms: 1200,
        live_implemented: true,
        fields: &[
            FieldDef {
                key: "mode",
                label: "Modalità Connessione",
                placeholder: "open_platform",
                kind: "select",
                required: true,
                secret: false,
                help: "Usa 'open_platform' per tutte le cam (incluse batteria) o 'rtsp_lan' in Wi-Fi locale.",
                options: &["open_platform", "rtsp_lan"],
            },
            FieldDef {
                key: "app_key",
                label: "AppKey / IP Telecamera LAN",
                placeholder: "AppKey EZVIZ oppure 192.168.1.80",
                kind: "text",
                required: true,
                secret: false,
                help: "AppKey per Open Platform, oppure indirizzo IP locale della camera in modalità RTSP.",
                options: &[],
            },
            FieldDef {
                key: "app_secret",
                label: "AppSecret / Codice Verifica",
                placeholder: "AppSecret EZVIZ o codice 6 lettere",
                kind: "password",
                required: true,
                secret: true,
                help: "Custodito cifrato esclusivamente nel Vault AES-256-GCM.",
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

        let sync_res: AtlasResult<Vec<SmartHomeDevice>> = match def.id {
            "shelly_cloud" => sync_shelly_cloud(&self.client, store, entry).await,
            "lg_thinq" => sync_lg_thinq(&self.client, store, entry).await,
            "tuya_smartlife" => sync_tuya_cloud(&self.client, store, entry).await,
            "smartthings" => sync_smartthings(&self.client, store).await,
            "switchbot" => sync_switchbot(&self.client, store).await,
            "bticino_legrand" => sync_bticino_legrand(&self.client, store, entry).await,
            "ave_domina" => sync_ave_domina_lan(&self.client, store, entry).await,
            "vimar" => sync_vimar(&self.client, entry).await,
            "tplink_tapo" => sync_tplink_tapo(&self.client, entry).await,
            "ezviz" => sync_ezviz(&self.client, store, entry).await,
            _ => Err(AtlasError::Messaggio(format!(
                "Connettore '{}' non supportato.",
                def.name
            ))),
        };

        match sync_res {
            Ok(devices) => {
                let (imported_count, updated_count) =
                    upsert_connector_devices(store, def.id, &devices)?;
                let message = format!(
                    "{}: sincronizzati {} dispositivi ({} nuovi, {} aggiornati).",
                    def.name,
                    devices.len(),
                    imported_count,
                    updated_count
                );
                entry.status = "connected".to_string();
                entry.last_message = message.clone();
                save_connectors_meta(store, &meta_map)?;
                Ok(SmartHomeConnectorSyncResult {
                    ok: true,
                    connector_id: def.id.to_string(),
                    message,
                    imported_count,
                    updated_count,
                    devices,
                    synced_at: now_iso,
                })
            }
            Err(err) => {
                let msg = err.to_string();
                entry.status = "error".to_string();
                entry.last_message = msg.clone();
                let _ = save_connectors_meta(store, &meta_map);
                Err(AtlasError::Messaggio(msg))
            }
        }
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
    let aliases = crate::smarthome::load_device_aliases(store);
    let mut imported = 0usize;
    let mut updated = 0usize;

    for dev in incoming {
        let mut normalized = dev.clone();
        if !normalized.id.starts_with(&prefix) {
            normalized.id = format!("{prefix}{}", normalized.id);
        }
        // Preserva nome e stanza personalizzati dall'utente se già registrati come alias.
        if let Some(ov) = aliases.get(&normalized.id) {
            if let Some(ref custom_name) = ov.name {
                if !custom_name.trim().is_empty() {
                    normalized.name = custom_name.trim().to_string();
                }
            }
            if let Some(ref custom_room) = ov.room {
                if !custom_room.trim().is_empty() {
                    normalized.room = custom_room.trim().to_string();
                }
            }
            if let Some(ref custom_kind) = ov.kind {
                if !custom_kind.trim().is_empty() {
                    let k = custom_kind.trim().to_lowercase();
                    normalized.is_critical =
                        normalized.is_critical || k == "lock" || k == "alarm";
                    normalized.controllable = k != "sensor";
                    normalized.kind = k;
                }
            }
        }
        if let Some(slot) = existing.iter_mut().find(|x| x.id == normalized.id) {
            // Preserva marca/modello già rilevati se la sincronizzazione corrente non li restituisce.
            if normalized.model.is_none() && slot.model.is_some() {
                normalized.model = slot.model.clone();
            }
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
// 3b. Adattatori Live Fase 31 — Shelly Cloud (API v2) & LG ThinQ Connect (PAT)
// ============================================================================

/// Normalizza un `server_uri` Shelly rimuovendo eventuali `/` finali e imponendo HTTPS.
fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

/// Restituisce l'endpoint regionale ufficiale LG ThinQ Connect in base al codice paese ISO-2.
pub(crate) fn lg_thinq_base_url(country_code: &str) -> &'static str {
    match country_code.trim().to_ascii_uppercase().as_str() {
        "US" | "CA" | "MX" | "BR" | "AR" | "CL" | "CO" | "PE" => "https://api-aic.lgthinq.com",
        "KR" | "JP" | "AU" | "NZ" | "SG" | "IN" | "TW" | "TH" | "VN" => "https://api-kic.lgthinq.com",
        _ => "https://api-eic.lgthinq.com",
    }
}

/// Scarica stato e inventario dispositivi dal server Shelly Cloud dell'utente.
async fn sync_shelly_cloud(
    client: &Client,
    store: &MemoriaStore,
    meta: &StoredConnectorMeta,
) -> AtlasResult<Vec<SmartHomeDevice>> {
    let server_uri = meta
        .values
        .get("server_uri")
        .map(|s| normalize_base_url(s))
        .unwrap_or_default();
    let auth_key = store
        .get_secret(&secret_key("shelly_cloud", "auth_key"))
        .unwrap_or_default();
    if server_uri.is_empty() || auth_key.trim().is_empty() {
        return Err(AtlasError::Messaggio(
            "Server URI o Auth Key Shelly Cloud mancanti.".into(),
        ));
    }

    let url = format!("{server_uri}/device/all_status");
    let resp = client
        .post(&url)
        .timeout(Duration::from_secs(10))
        .query(&[("auth_key", auth_key.trim())])
        .send()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Errore rete Shelly Cloud: {e}")))?;

    let status = resp.status();
    if status.as_u16() == 429 {
        return Err(AtlasError::Messaggio(
            "Shelly Cloud ha risposto HTTP 429 (limite 1 richiesta/sec): riprova tra poco.".into(),
        ));
    }
    if !status.is_success() {
        return Err(AtlasError::Messaggio(format!(
            "Shelly Cloud ha restituito HTTP {status}: verifica Server URI e Auth Key."
        )));
    }

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Risposta JSON Shelly non valida: {e}")))?;
    let mut devices = parse_shelly_cloud_devices(&body, &server_uri);
    enrich_shelly_models_via_v2(client, store, &server_uri, auth_key.trim(), &mut devices).await;
    Ok(devices)
}

/// Voce di cache `(label marca/modello opzionale, istante di lettura)` per singolo `device_id` Shelly.
type ShellyModelCacheMap = HashMap<String, (Option<String>, Instant)>;

/// Cache in memoria per evitare chiamate ripetitive a `/v2/devices/api/get` ad ogni ciclo
/// di polling (limite gratuito Shelly 1 req/s).
static SHELLY_MODEL_CACHE: std::sync::OnceLock<Mutex<ShellyModelCacheMap>> =
    std::sync::OnceLock::new();

/// Mappa codici SKU Shelly (`SHSW-*`, `SNSW-*`, `S3SW-*`, `S4SW-*`, `SPSW-*`, ecc.)
/// e nomi app (`shelly1pmg3`, `shellyplus1pm`, ...) in etichette leggibili `Marca + Modello`.
///
/// Se né `code` né `dev_type` rientrano nella tabella nota, restituisce comunque un'etichetta
/// informativa `"Shelly <codice>"` (con suffisso generazione quando disponibile) anziché il
/// generico `"Shelly Cloud"`.
pub(crate) fn shelly_model_label(code: &str, dev_type: &str, gen: &str) -> Option<String> {
    let normalize_gen = |g: &str| -> Option<&'static str> {
        match g.trim().to_ascii_uppercase().as_str() {
            "1" | "G1" | "GEN1" => Some("Gen1"),
            "2" | "G2" | "GEN2" => Some("Gen2"),
            "3" | "G3" | "GEN3" => Some("Gen3"),
            "4" | "G4" | "GEN4" => Some("Gen4"),
            _ => None,
        }
    };

    let lookup = |raw: &str| -> Option<&'static str> {
        let up = raw.trim().to_ascii_uppercase();
        if up.is_empty() {
            return None;
        }
        match up.as_str() {
            // --- Gen 1 ---
            "SHSW-1" => Some("Shelly 1 (Gen1)"),
            "SHSW-L" => Some("Shelly 1L (Gen1)"),
            "SHSW-PM" => Some("Shelly 1PM (Gen1)"),
            "SHSW-21" => Some("Shelly 2 (Gen1)"),
            "SHSW-25" => Some("Shelly 2.5 (Gen1)"),
            "SHSW-44" => Some("Shelly 4Pro (Gen1)"),
            "SHPLG-1" | "SHPLG2-1" => Some("Shelly Plug (Gen1)"),
            "SHPLG-S" => Some("Shelly Plug S (Gen1)"),
            "SHPLG-U1" => Some("Shelly Plug US (Gen1)"),
            "SHDM-1" | "SHDM-2" => Some("Shelly Dimmer 2 (Gen1)"),
            "SHRGBW2" => Some("Shelly RGBW2"),
            "SHEM" => Some("Shelly EM (Gen1)"),
            "SHEM-3" => Some("Shelly 3EM (Gen1)"),
            "SHHT-1" => Some("Shelly H&T (Gen1)"),
            "SHDW-1" | "SHDW-2" => Some("Shelly Door/Window (Gen1)"),
            "SHWT-1" => Some("Shelly Flood (Gen1)"),
            "SHMOS-01" | "SHMOS-02" => Some("Shelly Motion (Gen1)"),
            "SHBDUO-1" => Some("Shelly Duo"),
            "SHBLB-1" | "SHCB-1" => Some("Shelly Bulb"),
            "SHIX3-1" => Some("Shelly i3 (Gen1)"),
            "SHBTN-1" | "SHBTN-2" => Some("Shelly Button1"),

            // --- Plus Series (Gen 2) ---
            "SNSW-001X16EU" | "SNSW-001X15UL" => Some("Shelly Plus 1"),
            "SNSW-001P16EU" | "SNSW-001P15UL" => Some("Shelly Plus 1PM"),
            "SNSW-001X8EU" => Some("Shelly Plus 1 Mini"),
            "SNSW-001P8EU" => Some("Shelly Plus 1PM Mini"),
            "SNSW-002P16EU" | "SNSW-102P16EU" => Some("Shelly Plus 2PM"),
            "SNSW-001X15UL-PM" => Some("Shelly Plus 1PM UL"),
            "SNPM-001PCEU16" => Some("Shelly Plus PM Mini"),
            "SNPL-00112EU" | "SNPL-00110IT" | "SNPL-00112UK" => Some("Shelly Plus Plug S"),
            "SNPL-00116US" => Some("Shelly Plus Plug US"),
            "SNHT-001" | "SNSN-0013A" => Some("Shelly Plus H&T"),
            "SNSN-0024X" => Some("Shelly Plus i4"),
            "SNSN-0043X" => Some("Shelly Plus i4 DC"),
            "SNDM-00100WW" => Some("Shelly Plus Dimmer 0-10V"),
            "SNDC-0D4P10WW" => Some("Shelly Plus RGBW PM"),

            // --- Pro Series (DIN-rail Gen 2 / Gen 3) ---
            "SPSW-001XE16EU" | "SPSW-201XE16EU" => Some("Shelly Pro 1"),
            "SPSW-001PE16EU" | "SPSW-201PE16EU" => Some("Shelly Pro 1PM"),
            "SPSW-002XE16EU" | "SPSW-202XE16EU" => Some("Shelly Pro 2"),
            "SPSW-002PE16EU" | "SPSW-202PE16EU" => Some("Shelly Pro 2PM"),
            "SPSW-003XE16EU" => Some("Shelly Pro 3"),
            "SPSW-004PE16EU" | "SPSW-104PE16EU" => Some("Shelly Pro 4PM"),
            "SPEM-003CEBEU" | "SPEM-003CEBEU63" => Some("Shelly Pro 3EM"),
            "SPEM-002CEBEU50" => Some("Shelly Pro EM-50"),
            "SPDM-001PE01EU" => Some("Shelly Pro Dimmer 1PM"),
            "SPDM-002PE01EU" => Some("Shelly Pro Dimmer 2PM"),
            "SPDC-001XE16EU" => Some("Shelly Pro Dual Cover PM"),

            // --- Gen 3 ---
            "S3SW-001X16EU" | "S3SW-001X15UL" => Some("Shelly 1 Gen3"),
            "S3SW-001P16EU" | "S3SW-001P15UL" => Some("Shelly 1PM Gen3"),
            "S3SW-001X8EU" => Some("Shelly 1 Mini Gen3"),
            "S3SW-001P8EU" => Some("Shelly 1PM Mini Gen3"),
            "S3SW-002P16EU" => Some("Shelly 2PM Gen3"),
            "S3PM-001PCEU16" => Some("Shelly PM Mini Gen3"),
            "S3PL-00112EU" | "S3PL-20112EU" => Some("Shelly Plug S Gen3"),
            "S3SN-0024X" => Some("Shelly i4 Gen3"),
            "S3DM-0A101WWL" => Some("Shelly Dimmer 0/1-10V PM Gen3"),
            "S3HT-001" | "S3SN-0U12A" => Some("Shelly H&T Gen3"),
            "S3EM-002CXCEU" => Some("Shelly EM Gen3"),
            "S3EM-003CXCEU" => Some("Shelly 3EM-63 Gen3"),

            // --- Gen 4 ---
            "S4SW-001X16EU" => Some("Shelly 1 Gen4"),
            "S4SW-001P16EU" => Some("Shelly 1PM Gen4"),
            "S4SW-001X8EU" => Some("Shelly 1 Mini Gen4"),
            "S4SW-001P8EU" => Some("Shelly 1PM Mini Gen4"),
            "S4SW-002P16EU" => Some("Shelly 2PM Gen4"),
            "S4PM-001PCEU16" => Some("Shelly PM Mini Gen4"),

            // --- Nomi app/modello eventualmente restituiti dal campo `code` v2 ---
            "SHELLY1" => Some("Shelly 1 (Gen1)"),
            "SHELLY1PM" => Some("Shelly 1PM (Gen1)"),
            "SHELLY25" | "SHELLY2.5" => Some("Shelly 2.5 (Gen1)"),
            "SHELLYPLUGS" => Some("Shelly Plug S (Gen1)"),
            "SHELLYPLUS1" => Some("Shelly Plus 1"),
            "SHELLYPLUS1PM" => Some("Shelly Plus 1PM"),
            "SHELLYPLUS2PM" => Some("Shelly Plus 2PM"),
            "SHELLYPLUSPLUGS" => Some("Shelly Plus Plug S"),
            "SHELLY1G3" => Some("Shelly 1 Gen3"),
            "SHELLY1PMG3" => Some("Shelly 1PM Gen3"),
            "SHELLY1MINIG3" => Some("Shelly 1 Mini Gen3"),
            "SHELLY1PMMINIG3" => Some("Shelly 1PM Mini Gen3"),
            "SHELLY2PMG3" => Some("Shelly 2PM Gen3"),
            "SHELLYPMMINIG3" => Some("Shelly PM Mini Gen3"),
            "SHELLYPLUGSG3" => Some("Shelly Plug S Gen3"),
            "SHELLY1PMG4" => Some("Shelly 1PM Gen4"),
            "SHELLY1PMMINIG4" => Some("Shelly 1PM Mini Gen4"),
            "SHELLY2PMG4" => Some("Shelly 2PM Gen4"),
            _ => None,
        }
    };

    if let Some(hit) = lookup(code).or_else(|| lookup(dev_type)) {
        return Some(hit.to_string());
    }

    // Scarta classificazioni generiche (`switch`, `cover`, `light`, `relay`, `sensor`) se
    // non è disponibile uno SKU più specifico.
    let is_generic = |s: &str| {
        matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "" | "switch" | "relay" | "cover" | "roller" | "light" | "plug" | "sensor" | "device" | "gateway"
        )
    };
    let best = if !is_generic(code) {
        code.trim()
    } else if !is_generic(dev_type) {
        dev_type.trim()
    } else {
        ""
    };

    if !best.is_empty() {
        let base = if best.to_ascii_lowercase().starts_with("shelly") {
            best.to_string()
        } else {
            format!("Shelly {best}")
        };
        if let Some(g) = normalize_gen(gen) {
            if !base.to_ascii_lowercase().contains(&g.to_ascii_lowercase()) {
                return Some(format!("{base} ({g})"));
            }
        }
        return Some(base);
    }

    normalize_gen(gen).map(|g| format!("Shelly {g}"))
}

/// Estrae una mappa `device_id -> "Marca Modello"` dalla risposta JSON dell'endpoint
/// Shelly Cloud v2 (`POST /v2/devices/api/get`).
pub(crate) fn parse_shelly_v2_models(payload: &serde_json::Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(items) = payload.as_array() else {
        return out;
    };
    for item in items {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let code = item.get("code").and_then(|v| v.as_str()).unwrap_or("");
        let dev_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let gen_buf;
        let gen = match item.get("gen") {
            Some(serde_json::Value::String(s)) => s.as_str(),
            Some(serde_json::Value::Number(n)) => {
                gen_buf = n.to_string();
                gen_buf.as_str()
            }
            _ => "",
        };
        if let Some(label) = shelly_model_label(code, dev_type, gen) {
            out.insert(id.to_string(), label);
        }
    }
    out
}

/// Arricchisce i dispositivi Shelly privi di `model` interrogando **una sola volta**
/// l'endpoint moderno `POST /v2/devices/api/get` (rispettando `1.15s` di pausa anti-429
/// dopo `/device/all_status`) e memorizzando i risultati in cache e in SQLite.
async fn enrich_shelly_models_via_v2(
    client: &Client,
    store: &MemoriaStore,
    server_uri: &str,
    auth_key: &str,
    devices: &mut [SmartHomeDevice],
) {
    if devices.is_empty() {
        return;
    }

    // Precarica in cache eventuali modelli già salvati in SQLite (persistiti tra riavvii).
    let stored = load_custom_devices(store);
    let cache = SHELLY_MODEL_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut missing_ids: Vec<String> = Vec::new();
    {
        let Ok(mut guard) = cache.lock() else {
            return;
        };
        let now = Instant::now();
        for s in &stored {
            if let (Some(eid), Some(model)) = (s.entity_id.as_deref(), s.model.as_deref()) {
                if s.protocol == "shelly_cloud" && !model.trim().is_empty() {
                    guard
                        .entry(eid.to_string())
                        .or_insert_with(|| (Some(model.trim().to_string()), now));
                }
            }
        }

        for dev in devices.iter_mut() {
            let Some(eid) = dev.entity_id.as_deref() else {
                continue;
            };
            if let Some(ref m) = dev.model {
                if !m.trim().is_empty() {
                    guard.insert(eid.to_string(), (Some(m.clone()), now));
                    continue;
                }
            }
            if let Some((cached, fetched_at)) = guard.get(eid) {
                if let Some(ref m) = cached {
                    dev.model = Some(m.clone());
                    continue;
                }
                // Evita di martellare l'endpoint v2 se il modello non era disponibile da meno di 1h.
                if now.duration_since(*fetched_at) < Duration::from_secs(3600) {
                    continue;
                }
            }
            missing_ids.push(eid.to_string());
        }
    }

    if missing_ids.is_empty() {
        return;
    }

    // Rispetta il limite gratuito Shelly Cloud (1 richiesta/sec) dopo `/device/all_status`.
    tokio::time::sleep(Duration::from_millis(1150)).await;
    let body = serde_json::json!({
        "ids": missing_ids,
        "select": ["status"]
    });
    let Ok(resp) = client
        .post(format!("{server_uri}/v2/devices/api/get"))
        .timeout(Duration::from_secs(10))
        .query(&[("auth_key", auth_key)])
        .json(&body)
        .send()
        .await
    else {
        return;
    };
    if !resp.status().is_success() {
        return;
    }
    let Ok(json) = resp.json::<serde_json::Value>().await else {
        return;
    };
    let resolved = parse_shelly_v2_models(&json);
    let now = Instant::now();
    if let Ok(mut guard) = cache.lock() {
        for eid in &missing_ids {
            let label = resolved.get(eid).cloned();
            guard.insert(eid.clone(), (label, now));
        }
    }
    for dev in devices.iter_mut() {
        if dev.model.is_none() {
            if let Some(eid) = dev.entity_id.as_deref() {
                if let Some(label) = resolved.get(eid) {
                    dev.model = Some(label.clone());
                }
            }
        }
    }
}

/// Estrae la potenza istantanea (in Watt) da qualsiasi struttura Shelly Gen1/Gen2/Gen3,
/// sommando i canali multipli (`switch:0`/`switch:1`, `meters`, `emeters`) quando presenti.
fn extract_shelly_power_watts(entry: &serde_json::Value) -> Option<f64> {
    // 1. Somma `apower` dai canali `switch:N` (Gen2 / Gen3: 1PM, 2PM, Plus 1PM, Plug S).
    let mut sw_sum = 0.0f64;
    let mut sw_found = false;
    for ch in 0..4 {
        let key = format!("switch:{ch}");
        if let Some(p) = entry
            .get(&key)
            .and_then(|s| s.get("apower"))
            .and_then(|v| v.as_f64())
        {
            sw_sum += p;
            sw_found = true;
        }
    }
    if sw_found {
        return Some(sw_sum);
    }

    // 2. Moduli di misura dedicati Gen2/Gen3 (`pm1:0`, `em1:0`, `em:0`, `cover:0`, `light:0`).
    for (section, field) in [
        ("pm1:0", "apower"),
        ("em1:0", "act_power"),
        ("em:0", "total_act_power"),
        ("cover:0", "apower"),
        ("light:0", "apower"),
    ] {
        if let Some(p) = entry
            .get(section)
            .and_then(|s| s.get(field))
            .and_then(|v| v.as_f64())
        {
            return Some(p);
        }
    }

    // 3. Moduli Gen1 (`meters[]` / `emeters[]`, somma multi-canale).
    for arr_key in ["meters", "emeters"] {
        if let Some(arr) = entry.get(arr_key).and_then(|v| v.as_array()) {
            let mut sum = 0.0f64;
            let mut found = false;
            for item in arr {
                if let Some(p) = item.get("power").and_then(|v| v.as_f64()) {
                    sum += p;
                    found = true;
                }
            }
            if found {
                return Some(sum);
            }
        }
    }

    // 4. Fallback campo piatto `power` eventualmente presente in risposte custom.
    entry.get("power").and_then(|v| v.as_f64())
}

/// Estrae il contatore cumulativo di energia (in Watt-ora, `Wh`) dai payload Shelly Gen1/Gen2/Gen3.
///
/// Unità ufficiali Shelly:
/// - **Gen2 / Gen3 (`switch:N.aenergy.total`, `pm1:0.aenergy.total`, `cover:0.aenergy.total`,
///   `light:0.aenergy.total`, `em1:0.total_act_energy`, `em:0.total_act`):** già espressi in **`Wh`**.
/// - **Gen1 `meters[].total`:** espressi in **`W·min`** → divisi per `60.0` per ottenere **`Wh`**.
/// - **Gen1 `emeters[].total`:** già espressi in **`Wh`**.
fn extract_shelly_energy_wh(entry: &serde_json::Value) -> Option<f64> {
    let valid_non_neg = |v: f64| if v.is_finite() && v >= 0.0 { Some(v) } else { None };

    // 1. Somma `aenergy.total` dei canali `switch:0..3` (Gen2/Gen3: 1PM, 2PM, Plus 1PM, Plug S).
    let mut sw_sum = 0.0f64;
    let mut sw_found = false;
    for ch in 0..4 {
        let key = format!("switch:{ch}");
        if let Some(wh) = entry
            .get(&key)
            .and_then(|s| s.pointer("/aenergy/total"))
            .and_then(|v| v.as_f64())
            .and_then(valid_non_neg)
        {
            sw_sum += wh;
            sw_found = true;
        }
    }
    if sw_found {
        return Some(sw_sum);
    }

    // 2. Moduli energia dedicati Gen2/Gen3 (`pm1:0`, `cover:0`, `light:0`, `em1:0`, `em:0`).
    for pointer in [
        "/pm1:0/aenergy/total",
        "/cover:0/aenergy/total",
        "/light:0/aenergy/total",
        "/em1:0/total_act_energy",
        "/em:0/total_act",
    ] {
        if let Some(wh) = entry
            .pointer(pointer)
            .and_then(|v| v.as_f64())
            .and_then(valid_non_neg)
        {
            return Some(wh);
        }
    }

    // 3. Moduli Gen1 `meters[]` (unità W·min -> convertite in Wh dividendo per 60).
    if let Some(arr) = entry.get("meters").and_then(|v| v.as_array()) {
        let mut sum = 0.0f64;
        let mut found = false;
        for item in arr {
            if let Some(wmin) = item.get("total").and_then(|v| v.as_f64()).and_then(valid_non_neg) {
                sum += wmin / 60.0;
                found = true;
            }
        }
        if found {
            return Some(sum);
        }
    }

    // 4. Moduli Gen1 `emeters[]` (già in Wh).
    if let Some(arr) = entry.get("emeters").and_then(|v| v.as_array()) {
        let mut sum = 0.0f64;
        let mut found = false;
        for item in arr {
            if let Some(wh) = item.get("total").and_then(|v| v.as_f64()).and_then(valid_non_neg) {
                sum += wh;
                found = true;
            }
        }
        if found {
            return Some(sum);
        }
    }

    None
}

/// Estrae separatamente la **temperatura ambientale** (sensore esterno/dedicato o H&T)
/// e la **temperatura interna del dispositivo/chip** (termistore PCB di sicurezza Shelly)
/// da qualsiasi struttura JSON Shelly (Gen1, Gen2 Plus/Pro e Gen3/Mini).
///
/// Ritorna `(ambient_temp_c, device_temp_c)`:
/// - **`ambient_temp_c` (`temperature`):** sonde esterne Gen1 (`ext_temperature.<idx>.tC`),
///   componenti sensore dedicati Gen2/Gen3 (`temperature:0..3.tC`, es. Shelly H&T Gen3 o
///   Plus Add-on) e sensori standalone Gen1 (`tmp.value` oppure `tmp.tC` su dispositivi privi
///   di relè/luci/tapparelle).
/// - **`device_temp_c` (`device_temperature`):** termistore interno degli attuatori/misuratori
///   (`tmp.tC` sui relè Gen1, `<comp>.temperature.tC` su `switch:0..3`, `pm1:0..1`, `cover:0..1`,
///   `light:0..1`, `em1:0..1`, `em:0`, oppure `sys.temperature.tC`).
fn extract_shelly_temperatures(entry: &serde_json::Value) -> (Option<f64>, Option<f64>) {
    // Helper locale per accettare solo valori finiti (scarta NaN/Inf).
    let valid_c = |v: f64| if v.is_finite() { Some(v) } else { None };

    // Un dispositivo Gen1 è considerato attuatore se espone canali relè, luci o tapparelle:
    // in quel caso `tmp.tC` rappresenta il calore interno del chip e non la stanza.
    let is_gen1_actuator = entry.get("relays").is_some()
        || entry.get("lights").is_some()
        || entry.get("rollers").is_some();

    let mut ambient_temp: Option<f64> = None;
    let mut device_temp: Option<f64> = None;

    // 1. Sonde esterne ambientali Gen1 (add-on DS18B20 in `ext_temperature.<indice>.tC`).
    if let Some(ext_map) = entry.get("ext_temperature").and_then(|v| v.as_object()) {
        for slot in ext_map.values() {
            if let Some(tc) = slot.get("tC").and_then(|v| v.as_f64()).and_then(valid_c) {
                ambient_temp = Some(tc);
                break;
            }
        }
    }

    // 2. Componenti sensore ambientali dedicati Gen2/Gen3 (`temperature:0..3`, es. H&T Gen3 / Add-on).
    if ambient_temp.is_none() {
        for ch in 0..4 {
            let key = format!("temperature:{ch}");
            if let Some(tc) = entry
                .get(&key)
                .and_then(|t| t.get("tC"))
                .and_then(|v| v.as_f64())
                .and_then(valid_c)
            {
                ambient_temp = Some(tc);
                break;
            }
        }
    }

    // 3. Blocco Gen1 `tmp`: `tmp.value` (sensori H&T/Flood/DW) -> ambientale;
    //    `tmp.tC` -> interno chip per attuatori, ambientale per sensori standalone.
    if let Some(tmp) = entry.get("tmp") {
        let is_valid = tmp
            .get("is_valid")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if is_valid {
            if ambient_temp.is_none() {
                let units = tmp
                    .get("units")
                    .and_then(|v| v.as_str())
                    .unwrap_or("C");
                if let Some(val) = tmp.get("value").and_then(|v| v.as_f64()).and_then(valid_c) {
                    let celsius = if units.eq_ignore_ascii_case("F") {
                        (val - 32.0) * 5.0 / 9.0
                    } else {
                        val
                    };
                    ambient_temp = Some(celsius);
                }
            }
            if let Some(tc) = tmp.get("tC").and_then(|v| v.as_f64()).and_then(valid_c) {
                if is_gen1_actuator {
                    device_temp = Some(tc);
                } else if ambient_temp.is_none() {
                    ambient_temp = Some(tc);
                }
            }
        }
    }

    // 4. Temperatura interna dei componenti attuatore/misura Gen2/Gen3 (`<comp>.temperature.tC`).
    if device_temp.is_none() {
        for key in [
            "switch:0", "switch:1", "switch:2", "switch:3",
            "pm1:0", "pm1:1",
            "cover:0", "cover:1",
            "light:0", "light:1",
            "em1:0", "em1:1",
            "em:0",
        ] {
            if let Some(tc) = entry
                .get(key)
                .and_then(|s| s.get("temperature"))
                .and_then(|t| t.get("tC"))
                .and_then(|v| v.as_f64())
                .and_then(valid_c)
            {
                device_temp = Some(tc);
                break;
            }
        }
    }

    // 5. Fallback di sistema (`sys.temperature.tC`, `temperature.tC`, `temperature` numerico).
    if device_temp.is_none() {
        device_temp = entry
            .pointer("/sys/temperature/tC")
            .or_else(|| entry.pointer("/temperature/tC"))
            .or_else(|| entry.get("temperature"))
            .and_then(|v| v.as_f64())
            .and_then(valid_c);
    }

    (ambient_temp, device_temp)
}

/// Timestamp dell'ultimo refresh automatico/forzato di Shelly Cloud (guardia anti-429).
static SHELLY_LAST_REFRESH: std::sync::OnceLock<Mutex<Option<Instant>>> = std::sync::OnceLock::new();

/// Azzera il throttle di auto-refresh Shelly Cloud affinché il prossimo `get_state`
/// rilegga immediatamente dal server stato, temperatura e potenza reali.
pub(crate) fn reset_shelly_refresh_throttle() {
    if let Some(lock) = SHELLY_LAST_REFRESH.get() {
        if let Ok(mut guard) = lock.lock() {
            *guard = None;
        }
    }
}

/// Aggiorna in modo best-effort stato, temperatura e potenza live dei dispositivi Shelly Cloud
/// abilitati durante il polling periodico `SmartHomeService::get_state`.
///
/// Rispetta sempre un intervallo minimo di `1.1s` (rate-limit Shelly API v2).
pub(crate) async fn refresh_enabled_shelly_cloud(
    client: &Client,
    store: &MemoriaStore,
    devices: &mut Vec<SmartHomeDevice>,
) {
    let meta_map = load_connectors_meta(store);
    let Some(shelly_meta) = meta_map.get("shelly_cloud") else {
        return;
    };
    if !shelly_meta.enabled {
        return;
    }

    let lock = SHELLY_LAST_REFRESH.get_or_init(|| Mutex::new(None));
    {
        let Ok(mut guard) = lock.lock() else {
            return;
        };
        let now = Instant::now();
        if let Some(prev) = *guard {
            // Rispetta sempre il limite Shelly API v2 (1 req/s) senza ritardare i comandi manuali.
            if now.duration_since(prev) < Duration::from_millis(1150) {
                return;
            }
        }
        *guard = Some(now);
    }

    if let Ok(fresh) = sync_shelly_cloud(client, store, shelly_meta).await {
        if !fresh.is_empty() {
            let _ = upsert_connector_devices(store, "shelly_cloud", &fresh);
            // Aggiorna anche la lista in memoria appena passata da `get_state`.
            let aliases = crate::smarthome::load_device_aliases(store);
            for mut f in fresh {
                if let Some(ov) = aliases.get(&f.id) {
                    if let Some(ref custom_name) = ov.name {
                        if !custom_name.trim().is_empty() {
                            f.name = custom_name.trim().to_string();
                        }
                    }
                    if let Some(ref custom_room) = ov.room {
                        if !custom_room.trim().is_empty() {
                            f.room = custom_room.trim().to_string();
                        }
                    }
                    if let Some(ref custom_kind) = ov.kind {
                        if !custom_kind.trim().is_empty() {
                            let k = custom_kind.trim().to_lowercase();
                            f.is_critical = f.is_critical || k == "lock" || k == "alarm";
                            f.controllable = k != "sensor";
                            f.kind = k;
                        }
                    }
                }
                if let Some(slot) = devices.iter_mut().find(|d| d.id == f.id) {
                    *slot = f;
                } else {
                    devices.push(f);
                }
            }
        }
    }
}

/// Chiave metadati per la mappa `shelly_id_minuscolo -> http://ip_locale` popolata da mDNS.
const META_SHELLY_LAN_MAP: &str = "shelly_lan_ip_map_v1";
/// Chiave metadati per lo stato precedente degli elettrodomestici LG ThinQ (`id -> (state, had_timer)`).
const META_LG_PREV_STATES: &str = "lg_thinq_prev_states_v1";

/// Timestamp dell'ultimo refresh automatico per i connettori secondari (protezione quote gratuite).
static CONNECTORS_LAST_REFRESH: std::sync::OnceLock<Mutex<HashMap<String, Instant>>> =
    std::sync::OnceLock::new();

/// Estrae eventuali identificativi esadecimali a 12 caratteri (MAC / Shelly device ID) dai token
/// mDNS annunciati da uno Shelly in LAN e registra l'associazione `id -> http://<ip>`.
pub(crate) fn record_shelly_lan_from_mdns(
    store: &MemoriaStore,
    detail: &str,
    lan_url: &str,
) -> Option<String> {
    let clean_url = normalize_base_url(lan_url);
    if !clean_url.starts_with("http://") && !clean_url.starts_with("https://") {
        return None;
    }
    let hex_id = detail
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|tok| tok.len() == 12 && tok.chars().all(|ch| ch.is_ascii_hexdigit()))
        .map(|s| s.to_ascii_lowercase())?;
    let mut map: HashMap<String, String> = store
        .get_meta_value(META_SHELLY_LAN_MAP)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    map.insert(hex_id.clone(), clean_url);
    if let Ok(raw) = serde_json::to_string(&map) {
        let _ = store.set_meta_value(META_SHELLY_LAN_MAP, &raw);
    }
    Some(hex_id)
}

/// Risolve l'eventuale URL LAN locale precedentemente appreso via mDNS per un `entity_id` Shelly.
pub(crate) fn resolve_shelly_lan_url(store: &MemoriaStore, entity_id: &str) -> Option<String> {
    let key = entity_id.trim().to_ascii_lowercase();
    let map: HashMap<String, String> = store
        .get_meta_value(META_SHELLY_LAN_MAP)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    map.get(&key).cloned()
}

/// Tenta di inviare un comando diretto allo Shelly sulla LAN locale (Gen2 RPC con fallback Gen1)
/// con timeout rapido (`1200ms`). Restituisce `true` solo se lo Shelly ha confermato localmente.
async fn try_shelly_lan_command(
    client: &Client,
    lan_url: &str,
    device_kind: &str,
    turn_on: bool,
    cover_pos: Option<u64>,
) -> bool {
    let base = normalize_base_url(lan_url);
    if device_kind == "cover" {
        let pos = cover_pos.unwrap_or(if turn_on { 100 } else { 0 }).min(100);
        let rpc = client
            .post(format!("{base}/rpc/Cover.GoToPosition"))
            .timeout(Duration::from_millis(1200))
            .json(&serde_json::json!({ "id": 0, "pos": pos }))
            .send()
            .await;
        return matches!(rpc, Ok(r) if r.status().is_success());
    }
    // Tentativo Gen2/Gen3 RPC (`Switch.Set`).
    if let Ok(resp) = client
        .post(format!("{base}/rpc/Switch.Set"))
        .timeout(Duration::from_millis(1200))
        .json(&serde_json::json!({ "id": 0, "on": turn_on }))
        .send()
        .await
    {
        if resp.status().is_success() {
            return true;
        }
    }
    // Fallback Gen1 HTTP (`GET /relay/0?turn=on|off`).
    let turn_str = if turn_on { "on" } else { "off" };
    matches!(
        client
            .get(format!("{base}/relay/0?turn={turn_str}"))
            .timeout(Duration::from_millis(1200))
            .send()
            .await,
        Ok(r) if r.status().is_success()
    )
}

/// Aggiorna in modo best-effort e fortemente throttled (`45-60s`) gli altri connettori live
/// abilitati (`lg_thinq`, `tuya_smartlife`, `smartthings`, `switchbot`) proteggendo le quote gratuite.
pub(crate) async fn refresh_enabled_connectors_best_effort(
    client: &Client,
    store: &MemoriaStore,
    devices: &mut Vec<SmartHomeDevice>,
) {
    let meta_map = load_connectors_meta(store);
    let specs: &[(&str, u64)] = &[
        ("lg_thinq", 45),
        ("tuya_smartlife", 60),
        ("smartthings", 45),
        ("switchbot", 45),
    ];

    for (conn_id, min_secs) in specs {
        let Some(meta) = meta_map.get(*conn_id) else {
            continue;
        };
        if !meta.enabled {
            continue;
        }
        let lock = CONNECTORS_LAST_REFRESH.get_or_init(|| Mutex::new(HashMap::new()));
        let due = {
            let Ok(mut guard) = lock.lock() else {
                continue;
            };
            let now = Instant::now();
            match guard.get(*conn_id) {
                Some(prev) if now.duration_since(*prev) < Duration::from_secs(*min_secs) => false,
                _ => {
                    guard.insert((*conn_id).to_string(), now);
                    true
                }
            }
        };
        if !due {
            continue;
        }

        let fresh_res = match *conn_id {
            "lg_thinq" => sync_lg_thinq(client, store, meta).await,
            "tuya_smartlife" => sync_tuya_cloud(client, store, meta).await,
            "smartthings" => sync_smartthings(client, store).await,
            "switchbot" => sync_switchbot(client, store).await,
            _ => continue,
        };
        if let Ok(fresh) = fresh_res {
            if !fresh.is_empty() {
                let _ = upsert_connector_devices(store, conn_id, &fresh);
                for f in fresh {
                    if let Some(slot) = devices.iter_mut().find(|d| d.id == f.id) {
                        slot.state = f.state;
                        slot.online = f.online;
                        if f.unit.is_some() {
                            slot.unit = f.unit;
                        }
                        if f.temperature.is_some() {
                            slot.temperature = f.temperature;
                        }
                        if f.target_temperature.is_some() {
                            slot.target_temperature = f.target_temperature;
                        }
                        if f.model.is_some() {
                            slot.model = f.model;
                        }
                    } else {
                        devices.push(f);
                    }
                }
            }
        }
    }
}

/// Rileva la transizione di fine ciclo (`on -> done` oppure `on -> off` con timer attivo in precedenza)
/// sugli elettrodomestici **LG ThinQ** e restituisce alert pronti per UI e Centro Notifiche.
pub(crate) fn detect_lg_cycle_completion_alerts(
    store: &MemoriaStore,
    devices: &[SmartHomeDevice],
) -> Vec<crate::types::SmartHomeEnergyAlert> {
    let mut prev_map: HashMap<String, (String, bool)> = store
        .get_meta_value(META_LG_PREV_STATES)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let mut next_map = prev_map.clone();
    let mut alerts = Vec::new();
    let now_iso = Utc::now().to_rfc3339();

    for dev in devices.iter().filter(|d| d.protocol == "lg_thinq") {
        let had_timer = dev.unit.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
        if let Some((prev_state, prev_had_timer)) = prev_map.get(&dev.id) {
            let finished = prev_state == "on"
                && (dev.state == "done" || (dev.state == "off" && *prev_had_timer));
            if finished {
                alerts.push(crate::types::SmartHomeEnergyAlert {
                    id: format!("lg_done_{}", dev.id),
                    level: "warning".to_string(),
                    message: format!("{}: ciclo terminato!", dev.name),
                    triggered_at: now_iso.clone(),
                });
            }
        }
        next_map.insert(dev.id.clone(), (dev.state.clone(), had_timer));
    }

    if next_map != prev_map {
        prev_map = next_map;
        if let Ok(raw) = serde_json::to_string(&prev_map) {
            let _ = store.set_meta_value(META_LG_PREV_STATES, &raw);
        }
    }
    alerts
}

/// Estrae e valida l'URL HTTPS dello snapshot restituito dall'endpoint `POST /api/lapp/device/capture`
/// di EZVIZ Open Platform (rifiuta schemi non HTTPS per prevenire rischi SSRF/mixed-content).
pub(crate) fn parse_ezviz_snapshot_url(payload: &serde_json::Value) -> Option<String> {
    payload
        .pointer("/data/picUrl")
        .or_else(|| payload.get("picUrl"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|u| u.starts_with("https://"))
        .map(|u| u.to_string())
}

/// Converte il payload JSON Shelly Cloud (`device/all_status` o batch v2) in `Vec<SmartHomeDevice>`.
pub(crate) fn parse_shelly_cloud_devices(
    payload: &serde_json::Value,
    server_uri: &str,
) -> Vec<SmartHomeDevice> {
    let now_iso = Utc::now().to_rfc3339();
    let Some(map) = payload
        .pointer("/data/devices_status")
        .and_then(|v| v.as_object())
        .or_else(|| payload.get("devices_status").and_then(|v| v.as_object()))
    else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(map.len());
    for (dev_id, entry) in map {
        let online = entry
            .get("_dev_info")
            .and_then(|d| d.get("online"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let code = entry
            .get("_dev_info")
            .and_then(|d| d.get("code"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let dev_type = entry
            .get("_dev_info")
            .and_then(|d| d.get("type"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let gen_buf;
        let gen = match entry.pointer("/_dev_info/gen") {
            Some(serde_json::Value::String(s)) => s.as_str(),
            Some(serde_json::Value::Number(n)) => {
                gen_buf = n.to_string();
                gen_buf.as_str()
            }
            _ => "",
        };
        let model = shelly_model_label(code, dev_type, gen);

        let detected_power = extract_shelly_power_watts(entry);

        // Rileva relè/switch Gen2 (`switch:0`) o Gen1 (`relays[0]`), tapparella (`cover:0` / `rollers[0]`) o luce (`light:0` / `lights[0]`).
        let (kind, state, power_watts, brightness, controllable) =
            if let Some(sw) = entry.get("switch:0") {
                let is_on = sw.get("output").and_then(|v| v.as_bool()).unwrap_or(false);
                ("switch", if is_on { "on" } else { "off" }, detected_power, None, true)
            } else if let Some(cov) = entry.get("cover:0") {
                let st = cov.get("state").and_then(|v| v.as_str()).unwrap_or("stopped");
                let pos = cov.get("current_pos").and_then(|v| v.as_u64()).map(|n| n.min(100) as u8);
                let norm = if st == "open" || pos.unwrap_or(0) > 0 { "open" } else { "closed" };
                ("cover", norm, detected_power, pos, true)
            } else if let Some(lt) = entry.get("light:0") {
                let is_on = lt.get("output").and_then(|v| v.as_bool()).unwrap_or(false);
                let br = lt.get("brightness").and_then(|v| v.as_u64()).map(|n| n.min(100) as u8);
                ("light", if is_on { "on" } else { "off" }, detected_power, br, true)
            } else if let Some(rel) = entry.get("relays").and_then(|r| r.get(0)) {
                let is_on = rel.get("ison").and_then(|v| v.as_bool()).unwrap_or(false);
                ("plug", if is_on { "on" } else { "off" }, detected_power, None, true)
            } else if let Some(lt) = entry.get("lights").and_then(|r| r.get(0)) {
                let is_on = lt.get("ison").and_then(|v| v.as_bool()).unwrap_or(false);
                let br = lt.get("brightness").and_then(|v| v.as_u64()).map(|n| n.min(100) as u8);
                ("light", if is_on { "on" } else { "off" }, detected_power, br, true)
            } else {
                ("sensor", if online { "active" } else { "unavailable" }, detected_power, None, false)
            };

        let friendly_name = if let Some(ref m) = model {
            format!("{m} ({})", &dev_id[..dev_id.len().min(6)])
        } else if code.is_empty() {
            format!("Shelly {dev_id}")
        } else {
            format!("Shelly {code} ({})", &dev_id[..dev_id.len().min(6)])
        };
        let unit = if power_watts.is_some() && kind == "sensor" {
            Some("W".to_string())
        } else {
            None
        };

        let (ambient_temp, device_temp) = extract_shelly_temperatures(entry);
        let energy_wh = extract_shelly_energy_wh(entry);
        out.push(SmartHomeDevice {
            id: format!("conn_shelly_cloud_{dev_id}"),
            name: friendly_name,
            kind: kind.to_string(),
            protocol: "shelly_cloud".to_string(),
            room: "Shelly Cloud".to_string(),
            state: if online { state } else { "unavailable" }.to_string(),
            online,
            controllable,
            is_critical: false,
            brightness,
            temperature: ambient_temp,
            device_temperature: device_temp,
            target_temperature: None,
            power_watts,
            energy_wh,
            endpoint_url: Some(server_uri.to_string()),
            entity_id: Some(dev_id.clone()),
            webhook_on_url: None,
            webhook_off_url: None,
            unit,
            model,
            updated_at: now_iso.clone(),
        });
    }
    out
}

/// Chiave gateway pubblica ufficiale dell'API **LG ThinQ Connect** (la stessa inclusa
/// nell'SDK open-source ufficiale `thinq-connect/pythinqconnect`). Non è un segreto utente:
/// l'autenticazione dell'account avviene esclusivamente tramite il Personal Access Token (PAT)
/// custodito nel Vault locale AES-256-GCM.
const LG_THINQ_PUBLIC_API_KEY: &str = "v6GFvkweNo7DK7yD3ylIZ9w52aKBU0eJ7wLXkSR3";
/// Chiave metadati in `MemoriaStore` per il `client_id` UUID v4 persistito per LG ThinQ.
const META_LG_CLIENT_ID: &str = "lg_thinq_client_id_v1";

/// Restituisce (o genera e persiste) il `client_id` UUID v4 univoco dell'installazione
/// richiesto dall'header `x-client-id` di LG ThinQ Connect.
fn get_or_create_lg_client_id(store: &MemoriaStore) -> String {
    if let Some(existing) = store.get_meta_value(META_LG_CLIENT_ID) {
        let clean = existing.trim();
        if !clean.is_empty() {
            return clean.to_string();
        }
    }
    let generated = format!("atlas-{}", uuid::Uuid::new_v4());
    let _ = store.set_meta_value(META_LG_CLIENT_ID, &generated);
    generated
}

/// Genera un `x-message-id` univoco da 22 caratteri in formato Base64 URL-safe senza padding,
/// conforme alle specifiche ufficiali di `pythinqconnect`.
pub(crate) fn generate_lg_message_id() -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    URL_SAFE_NO_PAD.encode(uuid::Uuid::new_v4().as_bytes())
}

/// Applica tutti gli header obbligatori dell'API ufficiale LG ThinQ Connect ad una richiesta.
fn apply_lg_thinq_headers(
    req: reqwest::RequestBuilder,
    pat: &str,
    country: &str,
    client_id: &str,
) -> reqwest::RequestBuilder {
    req.bearer_auth(pat.trim())
        .header("x-api-key", LG_THINQ_PUBLIC_API_KEY)
        .header("x-service-phase", "OP")
        .header("x-country", country)
        .header("x-client-id", client_id)
        .header("x-message-id", generate_lg_message_id())
}

/// Estrae un dettaglio leggibile dal corpo di errore JSON/testo di LG ThinQ Connect.
fn extract_lg_error_detail(body_text: &str) -> String {
    let trimmed = body_text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        let code = val
            .pointer("/error/code")
            .or_else(|| val.get("code"))
            .and_then(|v| v.as_str().map(str::to_string).or_else(|| Some(v.to_string())));
        let msg = val
            .pointer("/error/message")
            .or_else(|| val.get("message"))
            .and_then(|v| v.as_str());
        if let (Some(c), Some(m)) = (code.as_deref(), msg) {
            return format!(" [{c}: {m}]");
        }
        if let Some(m) = msg {
            return format!(" [{m}]");
        }
    }
    let short: String = trimmed.chars().take(180).collect();
    format!(" [{short}]")
}

/// Scarica elenco e stato ciclo degli elettrodomestici dall'API ufficiale LG ThinQ Connect.
async fn sync_lg_thinq(
    client: &Client,
    store: &MemoriaStore,
    meta: &StoredConnectorMeta,
) -> AtlasResult<Vec<SmartHomeDevice>> {
    let pat = store
        .get_secret(&secret_key("lg_thinq", "pat_token"))
        .unwrap_or_default();
    let country = meta
        .values
        .get("country_code")
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "IT".to_string());
    if pat.trim().is_empty() {
        return Err(AtlasError::Messaggio("Personal Access Token LG ThinQ mancante.".into()));
    }

    let base_url = lg_thinq_base_url(&country);
    let client_id = get_or_create_lg_client_id(store);
    let resp = apply_lg_thinq_headers(
        client
            .get(format!("{base_url}/devices"))
            .timeout(Duration::from_secs(10)),
        &pat,
        &country,
        &client_id,
    )
    .send()
    .await
    .map_err(|e| AtlasError::Messaggio(format!("Errore rete LG ThinQ: {e}")))?;

    let status = resp.status();
    if !status.is_success() {
        let body_text = resp.text().await.unwrap_or_default();
        let detail = extract_lg_error_detail(&body_text);
        return Err(AtlasError::Messaggio(format!(
            "LG ThinQ ha restituito HTTP {status}{detail}: verifica PAT e codice paese ({country}, es. IT per account europei)."
        )));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AtlasError::Messaggio(format!("Risposta JSON LG ThinQ non valida: {e}")))?;

    let mut devices = parse_lg_thinq_devices(&body, base_url);
    // Recupera stato ciclo/tempo residuo per i primi 12 elettrodomestici senza rallentare la sync.
    for dev in devices.iter_mut().take(12) {
        if let Some(eid) = dev.entity_id.clone() {
            if let Ok(st_resp) = apply_lg_thinq_headers(
                client
                    .get(format!("{base_url}/devices/{eid}/state"))
                    .timeout(Duration::from_secs(6)),
                &pat,
                &country,
                &client_id,
            )
            .send()
            .await
            {
                if st_resp.status().is_success() {
                    if let Ok(st_json) = st_resp.json::<serde_json::Value>().await {
                        let (state_lbl, remain_opt, temp_opt, target_opt) =
                            extract_thinq_cycle_status(&st_json);
                        dev.state = state_lbl;
                        if remain_opt.is_some() {
                            dev.unit = remain_opt;
                        }
                        if temp_opt.is_some() {
                            dev.temperature = temp_opt;
                        }
                        if target_opt.is_some() {
                            dev.target_temperature = target_opt;
                        }
                    }
                }
            }
        }
    }
    Ok(devices)
}

/// Converte il payload `GET /devices` di LG ThinQ Connect in `Vec<SmartHomeDevice>`.
pub(crate) fn parse_lg_thinq_devices(
    payload: &serde_json::Value,
    base_url: &str,
) -> Vec<SmartHomeDevice> {
    let now_iso = Utc::now().to_rfc3339();
    let Some(arr) = payload
        .get("response")
        .and_then(|v| v.as_array())
        .or_else(|| payload.as_array())
    else {
        return Vec::new();
    };

    arr.iter()
        .filter_map(|item| {
            let dev_id = item.get("deviceId").and_then(|v| v.as_str())?;
            let info = item.get("deviceInfo").unwrap_or(item);
            let dev_type = info
                .get("deviceType")
                .and_then(|v| v.as_str())
                .unwrap_or("DEVICE");
            let alias = info
                .get("alias")
                .or_else(|| info.get("modelName"))
                .and_then(|v| v.as_str())
                .unwrap_or(dev_type);
            let (kind, controllable) = match dev_type {
                "DEVICE_AIR_CONDITIONER" => ("climate", true),
                "DEVICE_AIR_PURIFIER" | "DEVICE_DEHUMIDIFIER" => ("fan", true),
                _ => ("switch", false),
            };
            let model_raw = info
                .get("modelName")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let model = model_raw.map(|m| {
                if m.to_ascii_uppercase().starts_with("LG") {
                    m.to_string()
                } else {
                    format!("LG {m}")
                }
            });
            Some(SmartHomeDevice {
                id: format!("conn_lg_thinq_{dev_id}"),
                name: alias.to_string(),
                kind: kind.to_string(),
                protocol: "lg_thinq".to_string(),
                room: "LG ThinQ".to_string(),
                state: "active".to_string(),
                online: true,
                controllable,
                is_critical: false,
                brightness: None,
                temperature: None,
                device_temperature: None,
                target_temperature: None,
                power_watts: None,
                energy_wh: None,
                endpoint_url: Some(base_url.to_string()),
                entity_id: Some(dev_id.to_string()),
                webhook_on_url: None,
                webhook_off_url: None,
                unit: None,
                model,
                updated_at: now_iso.clone(),
            })
        })
        .collect()
}

/// Estrae stato operativo, tempo residuo ciclo, temperatura corrente e target da `/devices/{id}/state`.
pub(crate) fn extract_thinq_cycle_status(
    state_json: &serde_json::Value,
) -> (String, Option<String>, Option<f64>, Option<f64>) {
    let root = state_json.get("response").unwrap_or(state_json);
    let run_state = root
        .pointer("/runState/currentState")
        .and_then(|v| v.as_str())
        .or_else(|| root.pointer("/operation/airConOperationMode").and_then(|v| v.as_str()))
        .unwrap_or("IDLE");
    let remain_h = root
        .pointer("/timer/remainHour")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let remain_m = root
        .pointer("/timer/remainMinute")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let remain_label = if remain_h > 0 || remain_m > 0 {
        Some(format!("{remain_h}h {remain_m:02}m"))
    } else {
        None
    };
    let current_temp = root
        .pointer("/temperature/currentTemperature")
        .and_then(|v| v.as_f64());
    let target_temp = root
        .pointer("/temperature/targetTemperature")
        .and_then(|v| v.as_f64());

    let norm_state = match run_state.to_ascii_uppercase().as_str() {
        "RUNNING" | "RINSING" | "SPINNING" | "DRYING" | "POWER_ON" => "on",
        "END" | "COMPLETE" => "done",
        "POWER_OFF" | "INITIAL" | "IDLE" => "off",
        _ => "active",
    };
    (norm_state.to_string(), remain_label, current_temp, target_temp)
}

/// Esegue un comando live instradandolo verso l'adattatore cloud del connettore proprietario.
pub(crate) async fn dispatch_connector_command(
    client: &Client,
    store: &MemoriaStore,
    device: &SmartHomeDevice,
    command: &str,
    value: Option<serde_json::Value>,
) -> AtlasResult<SmartHomeDevice> {
    let mut updated = device.clone();
    let entity_id = device
        .entity_id
        .as_deref()
        .ok_or_else(|| AtlasError::Messaggio("Dispositivo connettore privo di entity_id.".into()))?;

    match device.protocol.as_str() {
        "shelly_cloud" => {
            let meta_map = load_connectors_meta(store);
            let server_uri = meta_map
                .get("shelly_cloud")
                .and_then(|m| m.values.get("server_uri"))
                .map(|s| normalize_base_url(s))
                .or_else(|| device.endpoint_url.clone())
                .unwrap_or_default();
            let auth_key = store
                .get_secret(&secret_key("shelly_cloud", "auth_key"))
                .unwrap_or_default();
            if server_uri.is_empty() || auth_key.trim().is_empty() {
                return Err(AtlasError::Messaggio(
                    "Credenziali Shelly Cloud non configurate nel Vault.".into(),
                ));
            }
            let turn_on = match command {
                "turn_on" | "open" => true,
                "turn_off" | "close" => false,
                "toggle" => device.state != "on" && device.state != "open",
                _ => {
                    return Err(AtlasError::Messaggio(format!(
                        "Comando '{command}' non supportato su Shelly Cloud."
                    )));
                }
            };
            let cover_pos = value.as_ref().and_then(|v| v.as_u64()).map(|n| n.min(100));
            // Modalità LAN-First: se lo Shelly è stato individuato via mDNS nella rete locale,
            // tenta prima l'invio diretto (zero latenza cloud e funzionamento offline).
            let lan_handled = if let Some(lan_url) = resolve_shelly_lan_url(store, entity_id) {
                try_shelly_lan_command(client, &lan_url, &device.kind, turn_on, cover_pos).await
            } else {
                false
            };

            if !lan_handled {
                let (route, payload) = if device.kind == "cover" {
                    let pos = cover_pos.unwrap_or(if turn_on { 100 } else { 0 });
                    (
                        "/v2/devices/api/set/cover",
                        serde_json::json!({ "id": entity_id, "channel": 0, "position": pos }),
                    )
                } else {
                    (
                        "/v2/devices/api/set/switch",
                        serde_json::json!({ "id": entity_id, "channel": 0, "on": turn_on }),
                    )
                };
                let resp = client
                    .post(format!("{server_uri}{route}"))
                    .timeout(Duration::from_secs(8))
                    .query(&[("auth_key", auth_key.trim())])
                    .json(&payload)
                    .send()
                    .await
                    .map_err(|e| AtlasError::Messaggio(format!("Errore comando Shelly Cloud: {e}")))?;
                if !resp.status().is_success() {
                    return Err(AtlasError::Messaggio(format!(
                        "Shelly Cloud ha rifiutato il comando (HTTP {}).",
                        resp.status()
                    )));
                }
            }
            updated.state = if device.kind == "cover" {
                if turn_on { "open" } else { "closed" }
            } else if turn_on {
                "on"
            } else {
                "off"
            }
            .to_string();
            // Allinea subito i watt a 0 allo spegnimento per evitare letture stantie pre-comando.
            if !turn_on && updated.power_watts.is_some() {
                updated.power_watts = Some(0.0);
            }
            // Forza la rilettura live post-comando (attesa 1.2s per rispettare il rate-limit 1 req/s
            // e dare tempo allo Shelly di pubblicare la nuova potenza sul cloud).
            reset_shelly_refresh_throttle();
            if let Some(shelly_meta) = meta_map.get("shelly_cloud") {
                tokio::time::sleep(Duration::from_millis(1200)).await;
                if let Ok(fresh_list) = sync_shelly_cloud(client, store, shelly_meta).await {
                    if let Some(fresh_dev) = fresh_list
                        .iter()
                        .find(|d| d.entity_id.as_deref() == Some(entity_id))
                    {
                        updated.state = fresh_dev.state.clone();
                        updated.online = fresh_dev.online;
                        if fresh_dev.power_watts.is_some() {
                            updated.power_watts = fresh_dev.power_watts;
                        }
                        if fresh_dev.energy_wh.is_some() {
                            updated.energy_wh = fresh_dev.energy_wh;
                        }
                        if fresh_dev.temperature.is_some() {
                            updated.temperature = fresh_dev.temperature;
                        }
                        if fresh_dev.device_temperature.is_some() {
                            updated.device_temperature = fresh_dev.device_temperature;
                        }
                        if fresh_dev.brightness.is_some() {
                            updated.brightness = fresh_dev.brightness;
                        }
                        if fresh_dev.model.is_some() {
                            updated.model = fresh_dev.model.clone();
                        }
                    }
                    let _ = upsert_connector_devices(store, "shelly_cloud", &fresh_list);
                }
            }
        }
        "lg_thinq" => {
            let meta_map = load_connectors_meta(store);
            let country = meta_map
                .get("lg_thinq")
                .and_then(|m| m.values.get("country_code"))
                .cloned()
                .unwrap_or_else(|| "IT".to_string());
            let pat = store
                .get_secret(&secret_key("lg_thinq", "pat_token"))
                .unwrap_or_default();
            if pat.trim().is_empty() {
                return Err(AtlasError::Messaggio(
                    "Personal Access Token LG ThinQ mancante nel Vault.".into(),
                ));
            }
            let base_url = lg_thinq_base_url(&country);
            let payload = if command == "set_temperature" {
                let target_t = value
                    .as_ref()
                    .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                    .unwrap_or(22.0)
                    .clamp(16.0, 30.0);
                updated.target_temperature = Some((target_t * 2.0).round() / 2.0);
                serde_json::json!({
                    "temperature": { "targetTemperature": updated.target_temperature.unwrap() }
                })
            } else {
                let turn_on = match command {
                    "turn_on" => true,
                    "turn_off" => false,
                    "toggle" => device.state != "on",
                    _ => {
                        return Err(AtlasError::Messaggio(format!(
                            "Comando '{command}' non supportato su LG ThinQ."
                        )));
                    }
                };
                updated.state = if turn_on { "on" } else { "off" }.to_string();
                serde_json::json!({
                    "operation": {
                        "airConOperationMode": if turn_on { "POWER_ON" } else { "POWER_OFF" }
                    }
                })
            };
            let client_id = get_or_create_lg_client_id(store);
            let resp = apply_lg_thinq_headers(
                client
                    .post(format!("{base_url}/devices/{entity_id}/control"))
                    .timeout(Duration::from_secs(8))
                    .json(&payload),
                &pat,
                &country,
                &client_id,
            )
            .send()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("Errore comando LG ThinQ: {e}")))?;
            if !resp.status().is_success() {
                let status = resp.status();
                let body_text = resp.text().await.unwrap_or_default();
                let detail = extract_lg_error_detail(&body_text);
                return Err(AtlasError::Messaggio(format!(
                    "LG ThinQ ha rifiutato il comando (HTTP {status}{detail})."
                )));
            }
            // Refresh rapido dello stato reale post-comando.
            tokio::time::sleep(Duration::from_millis(800)).await;
            if let Ok(st_resp) = apply_lg_thinq_headers(
                client
                    .get(format!("{base_url}/devices/{entity_id}/state"))
                    .timeout(Duration::from_secs(6)),
                &pat,
                &country,
                &client_id,
            )
            .send()
            .await
            {
                if st_resp.status().is_success() {
                    if let Ok(st_json) = st_resp.json::<serde_json::Value>().await {
                        let (st_lbl, rem_opt, t_opt, tgt_opt) =
                            extract_thinq_cycle_status(&st_json);
                        updated.state = st_lbl;
                        if rem_opt.is_some() {
                            updated.unit = rem_opt;
                        }
                        if t_opt.is_some() {
                            updated.temperature = t_opt;
                        }
                        if tgt_opt.is_some() {
                            updated.target_temperature = tgt_opt;
                        }
                    }
                }
            }
        }
        "tuya_smartlife" => {
            let meta_map = load_connectors_meta(store);
            let tuya_meta = meta_map
                .get("tuya_smartlife")
                .ok_or_else(|| AtlasError::Messaggio("Connettore Tuya non configurato.".into()))?;
            let (base_url, access_id, secret, token) =
                tuya_get_access_token(client, store, tuya_meta).await?;
            let turn_on = match command {
                "turn_on" | "open" => true,
                "turn_off" | "close" => false,
                "toggle" => device.state != "on" && device.state != "open",
                _ => {
                    return Err(AtlasError::Messaggio(format!(
                        "Comando '{command}' non supportato su SmartLife / Tuya."
                    )));
                }
            };
            let path = format!("/v1.0/iot-03/devices/{entity_id}/commands");
            let body_json = serde_json::json!({
                "commands": [{ "code": "switch_1", "value": turn_on }]
            })
            .to_string();
            let t_ms = Utc::now().timestamp_millis().to_string();
            let sign = tuya_sign_request(&access_id, &secret, Some(&token), &t_ms, "POST", &path, &body_json);
            let resp = client
                .post(format!("{base_url}{path}"))
                .timeout(Duration::from_secs(8))
                .header("client_id", &access_id)
                .header("access_token", &token)
                .header("sign", sign)
                .header("t", &t_ms)
                .header("sign_method", "HMAC-SHA256")
                .header("Content-Type", "application/json")
                .body(body_json)
                .send()
                .await
                .map_err(|e| AtlasError::Messaggio(format!("Errore comando Tuya: {e}")))?;
            if !resp.status().is_success() {
                return Err(AtlasError::Messaggio(format!(
                    "SmartLife / Tuya ha rifiutato il comando (HTTP {}).",
                    resp.status()
                )));
            }
            updated.state = if turn_on { "on" } else { "off" }.to_string();
        }
        "smartthings" => {
            let pat = store
                .get_secret(&secret_key("smartthings", "pat_token"))
                .unwrap_or_default();
            if pat.trim().is_empty() {
                return Err(AtlasError::Messaggio(
                    "Personal Access Token SmartThings mancante nel Vault.".into(),
                ));
            }
            let st_cmd = if command == "set_brightness" {
                let lvl = value
                    .as_ref()
                    .and_then(|v| v.as_u64())
                    .map(|n| n.min(100))
                    .unwrap_or(100);
                updated.brightness = Some(lvl as u8);
                updated.state = if lvl > 0 { "on" } else { "off" }.to_string();
                serde_json::json!({
                    "component": "main",
                    "capability": "switchLevel",
                    "command": "setLevel",
                    "arguments": [lvl]
                })
            } else {
                let turn_on = match command {
                    "turn_on" | "open" => true,
                    "turn_off" | "close" => false,
                    "toggle" => device.state != "on",
                    _ => {
                        return Err(AtlasError::Messaggio(format!(
                            "Comando '{command}' non supportato su SmartThings."
                        )));
                    }
                };
                updated.state = if turn_on { "on" } else { "off" }.to_string();
                serde_json::json!({
                    "component": "main",
                    "capability": "switch",
                    "command": if turn_on { "on" } else { "off" },
                    "arguments": []
                })
            };
            let resp = client
                .post(format!("https://api.smartthings.com/v1/devices/{entity_id}/commands"))
                .timeout(Duration::from_secs(8))
                .bearer_auth(pat.trim())
                .json(&serde_json::json!({ "commands": [st_cmd] }))
                .send()
                .await
                .map_err(|e| AtlasError::Messaggio(format!("Errore comando SmartThings: {e}")))?;
            if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
                return Err(AtlasError::Messaggio(
                    "SmartThings ha rifiutato il token (verifica i limiti API/PAT Samsung o usa il bridge Home Assistant gratuito).".into(),
                ));
            }
            if !resp.status().is_success() {
                return Err(AtlasError::Messaggio(format!(
                    "SmartThings ha restituito HTTP {}.",
                    resp.status()
                )));
            }
        }
        "switchbot" => {
            let token = store
                .get_secret(&secret_key("switchbot", "token"))
                .unwrap_or_default();
            let secret = store
                .get_secret(&secret_key("switchbot", "secret"))
                .unwrap_or_default();
            if token.trim().is_empty() || secret.trim().is_empty() {
                return Err(AtlasError::Messaggio(
                    "Open Token o Secret Key SwitchBot mancanti nel Vault.".into(),
                ));
            }
            let turn_on = match command {
                "turn_on" | "open" => true,
                "turn_off" | "close" => false,
                "toggle" => device.state != "on",
                _ => {
                    return Err(AtlasError::Messaggio(format!(
                        "Comando '{command}' non supportato su SwitchBot."
                    )));
                }
            };
            let (t_ms, nonce, sign) = switchbot_sign_headers(token.trim(), secret.trim());
            let body = serde_json::json!({
                "command": if turn_on { "turnOn" } else { "turnOff" },
                "parameter": "default",
                "commandType": "command"
            });
            let resp = client
                .post(format!("https://api.switch-bot.com/v1.1/devices/{entity_id}/commands"))
                .timeout(Duration::from_secs(8))
                .header("Authorization", token.trim())
                .header("t", t_ms)
                .header("nonce", nonce)
                .header("sign", sign)
                .json(&body)
                .send()
                .await
                .map_err(|e| AtlasError::Messaggio(format!("Errore comando SwitchBot: {e}")))?;
            if !resp.status().is_success() {
                return Err(AtlasError::Messaggio(format!(
                    "SwitchBot ha rifiutato il comando (HTTP {}).",
                    resp.status()
                )));
            }
            updated.state = if turn_on { "on" } else { "off" }.to_string();
        }
        "ezviz" => {
            if command != "capture_snapshot" {
                return Err(AtlasError::Messaggio(format!(
                    "Comando '{command}' non supportato su EZVIZ (usa 'capture_snapshot')."
                )));
            }
            let meta_map = load_connectors_meta(store);
            let app_key = meta_map
                .get("ezviz")
                .and_then(|m| m.values.get("app_key"))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let app_secret = store
                .get_secret(&secret_key("ezviz", "app_secret"))
                .unwrap_or_default();
            if app_key.is_empty() || app_secret.trim().is_empty() {
                return Err(AtlasError::Messaggio(
                    "Credenziali EZVIZ Open Platform mancanti nel Vault.".into(),
                ));
            }
            let tok_resp = client
                .post("https://open.ezvizlife.com/api/lapp/token/get")
                .timeout(Duration::from_secs(10))
                .form(&[("appKey", app_key.as_str()), ("appSecret", app_secret.trim())])
                .send()
                .await
                .map_err(|e| AtlasError::Messaggio(format!("Errore rete token EZVIZ: {e}")))?;
            let tok_json: serde_json::Value = tok_resp
                .json()
                .await
                .map_err(|e| AtlasError::Messaggio(format!("JSON token EZVIZ non valido: {e}")))?;
            let access_token = tok_json
                .pointer("/data/accessToken")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AtlasError::Messaggio("Token EZVIZ rifiutato.".into()))?;
            let cap_resp = client
                .post("https://open.ezvizlife.com/api/lapp/device/capture")
                .timeout(Duration::from_secs(10))
                .form(&[
                    ("accessToken", access_token),
                    ("deviceSerial", entity_id),
                    ("channelNo", "1"),
                ])
                .send()
                .await
                .map_err(|e| AtlasError::Messaggio(format!("Errore cattura snapshot EZVIZ: {e}")))?;
            let cap_json: serde_json::Value = cap_resp
                .json()
                .await
                .map_err(|e| AtlasError::Messaggio(format!("JSON snapshot EZVIZ non valido: {e}")))?;
            let pic_url = parse_ezviz_snapshot_url(&cap_json).ok_or_else(|| {
                let msg = cap_json
                    .get("msg")
                    .and_then(|v| v.as_str())
                    .unwrap_or("camera offline o crittografia attiva");
                AtlasError::Messaggio(format!("Snapshot EZVIZ non disponibile: {msg}."))
            })?;
            updated.endpoint_url = Some(pic_url);
        }
        other => {
            return Err(AtlasError::Messaggio(format!(
                "Adattatore comandi live non ancora attivo per '{other}'."
            )));
        }
    }

    updated.updated_at = Utc::now().to_rfc3339();
    let _ = upsert_connector_devices(store, &device.protocol, std::slice::from_ref(&updated));
    Ok(updated)
}

// ============================================================================
// 3c. Adattatori Live Fase 32 — SmartLife / Tuya (HMAC-SHA256) & SmartThings
// ============================================================================

/// Codifica una slice di byte in esadecimale minuscolo senza dipendenze esterne.
fn to_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Calcola l'hash SHA-256 esadecimale minuscolo di `data`.
fn sha256_hex_lower(data: &[u8]) -> String {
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
async fn tuya_get_access_token(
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
async fn sync_tuya_cloud(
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
async fn sync_smartthings(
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
async fn sync_switchbot(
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
async fn sync_bticino_legrand(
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
async fn sync_ave_domina_lan(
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
async fn sync_vimar(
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
async fn sync_tplink_tapo(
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
async fn sync_ezviz(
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
        assert_eq!(list.len(), 10, "il catalogo deve esporre i 10 ecosistemi inclusi EZVIZ");
        assert!(list.iter().any(|c| c.id == "ezviz"));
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

        // Prima chiamata al rate-limiter consentita, seconda immediata bloccata.
        assert!(svc.check_and_mark_rate_limit("shelly_cloud", 1100).is_none());
        assert!(svc.check_and_mark_rate_limit("shelly_cloud", 1100).is_some());

        // Sync offline su connettore LAN locale (tplink_tapo in modalità lan_local): zero rete.
        let mut tapo_vals = HashMap::new();
        tapo_vals.insert("mode".into(), "lan_local".into());
        tapo_vals.insert("email".into(), "user@example.it".into());
        tapo_vals.insert("password".into(), "PASS".into());
        svc.configure_connector(
            &store,
            SmartHomeConnectorConfigInput {
                connector_id: "tplink_tapo".into(),
                enabled: true,
                values: tapo_vals,
            },
        )
        .unwrap();
        let res = svc.sync_connector(&store, "tplink_tapo").await.unwrap();
        assert!(res.ok);
        let err = svc.sync_connector(&store, "tplink_tapo").await.unwrap_err();
        assert!(err.to_string().contains("Attendi"));

        // La disconnessione rimuove segreto nel Vault e dispositivi importati.
        let disconnected = svc.disconnect_connector(&store, "shelly_cloud").unwrap();
        assert!(!disconnected.configured);
        assert_eq!(disconnected.device_count, 0);
        assert!(store.get_secret("smarthome_conn:shelly_cloud:auth_key").is_none());
        assert!(
            !load_custom_devices(&store).iter().any(|d| d.protocol == "shelly_cloud"),
            "i dispositivi shelly_cloud devono essere rimossi alla disconnessione"
        );
    }

    #[test]
    fn test_parse_shelly_cloud_e_lg_thinq() {
        let shelly_json = serde_json::json!({
            "data": {
                "devices_status": {
                    "abc123def": {
                        "_dev_info": { "online": true, "code": "S3SW-001P16EU", "gen": "G3" },
                        "switch:0": { "output": true, "apower": 42.5, "temperature": { "tC": 36.4, "tF": 97.5 } }
                    },
                    "cov456": {
                        "_dev_info": { "online": true, "code": "SHSW-25" },
                        "relays": [{ "ison": false }],
                        "cover:0": { "state": "open", "current_pos": 80 },
                        "tmp": { "tC": 29.2, "is_valid": true }
                    }
                }
            }
        });
        let sh_devs = parse_shelly_cloud_devices(&shelly_json, "https://shelly-12-eu.shelly.cloud");
        assert_eq!(sh_devs.len(), 2);
        let sw = sh_devs.iter().find(|d| d.entity_id.as_deref() == Some("abc123def")).unwrap();
        assert_eq!(sw.state, "on");
        assert_eq!(sw.power_watts, Some(42.5));
        assert_eq!(sw.model.as_deref(), Some("Shelly 1PM Gen3"));

        // Verifica estrazione energia cumulativa `energy_wh` (Gen2 aenergy.total, Gen1 meters/60, Gen1 emeters).
        let energy_sample = serde_json::json!({
            "switch:0": { "aenergy": { "total": 1250.5 } }
        });
        assert_eq!(extract_shelly_energy_wh(&energy_sample), Some(1250.5));
        let gen1_meters = serde_json::json!({
            "meters": [{ "total": 3600.0 }]
        });
        assert_eq!(extract_shelly_energy_wh(&gen1_meters), Some(60.0));
        let gen1_emeters = serde_json::json!({
            "emeters": [{ "total": 400.0 }, { "total": 125.0 }]
        });
        assert_eq!(extract_shelly_energy_wh(&gen1_emeters), Some(525.0));
        assert_eq!(sw.temperature, None, "switch:0.temperature.tC è temperatura interna, non ambientale");
        assert_eq!(sw.device_temperature, Some(36.4), "temperatura interna Gen2/Gen3 da switch:0.temperature.tC");
        let cov = sh_devs.iter().find(|d| d.entity_id.as_deref() == Some("cov456")).unwrap();
        assert_eq!(cov.model.as_deref(), Some("Shelly 2.5 (Gen1)"));
        assert_eq!(cov.temperature, None, "tmp.tC su attuatore Gen1 è temperatura interna, non ambientale");
        assert_eq!(cov.device_temperature, Some(29.2), "temperatura interna Gen1 da tmp.tC");

        // Verifica anche formati Shelly PM Mini (`pm1:0`), sensore ambientale `temperature:0`, `tmp.is_valid: false` e multi-canale.
        let shelly_pm_json = serde_json::json!({
            "data": {
                "devices_status": {
                    "pmmini1": {
                        "_dev_info": { "online": true },
                        "switch:0": { "output": true },
                        "pm1:0": { "apower": 12.3, "temperature": { "tC": 31.8 } }
                    },
                    "dual2pm": {
                        "_dev_info": { "online": true },
                        "switch:0": { "output": true, "apower": 10.0, "temperature": { "tC": 41.4 } },
                        "switch:1": { "output": true, "apower": 5.5 },
                        "temperature:0": { "tC": 22.5 }
                    },
                    "invalidtmp": {
                        "_dev_info": { "online": true },
                        "relays": [{ "ison": false }],
                        "tmp": { "tC": 99.0, "is_valid": false }
                    }
                }
            }
        });
        let pm_devs = parse_shelly_cloud_devices(&shelly_pm_json, "https://shelly-12-eu.shelly.cloud");
        let pm = pm_devs.iter().find(|d| d.entity_id.as_deref() == Some("pmmini1")).unwrap();
        assert_eq!(pm.power_watts, Some(12.3));
        assert_eq!(pm.device_temperature, Some(31.8), "temperatura interna da pm1:0.temperature.tC");
        assert_eq!(pm.temperature, None);
        let dual = pm_devs.iter().find(|d| d.entity_id.as_deref() == Some("dual2pm")).unwrap();
        assert_eq!(dual.power_watts, Some(15.5));
        assert_eq!(dual.temperature, Some(22.5), "temperatura ambientale da sensore dedicato temperature:0.tC");
        assert_eq!(dual.device_temperature, Some(41.4), "temperatura interna chip da switch:0.temperature.tC");
        let inv = pm_devs.iter().find(|d| d.entity_id.as_deref() == Some("invalidtmp")).unwrap();
        assert_eq!(inv.temperature, None, "tmp.is_valid=false deve essere ignorato");
        assert_eq!(inv.device_temperature, None, "tmp.is_valid=false deve essere ignorato");

        // Verifica mappatura modelli Shelly Cloud API v2 (`code` + `type` + `gen`).
        assert_eq!(shelly_model_label("SNSW-001P16EU", "switch", "2").as_deref(), Some("Shelly Plus 1PM"));
        assert_eq!(shelly_model_label("S3SW-001P8EU", "switch", "G3").as_deref(), Some("Shelly 1PM Mini Gen3"));
        assert_eq!(shelly_model_label("SHSW-PM", "", "1").as_deref(), Some("Shelly 1PM (Gen1)"));
        assert_eq!(shelly_model_label("S4SW-002P16EU", "", "4").as_deref(), Some("Shelly 2PM Gen4"));
        assert_eq!(shelly_model_label("UNKNOWN-X99", "switch", "G3").as_deref(), Some("Shelly UNKNOWN-X99 (Gen3)"));
        let v2_models = parse_shelly_v2_models(&serde_json::json!([
            { "id": "cc8da25a2640", "code": "S3SW-001P16EU", "type": "switch", "gen": "G3" },
            { "id": "8caab542be81", "code": "SHSW-PM", "type": "relay", "gen": 1 }
        ]));
        assert_eq!(v2_models.get("cc8da25a2640").map(String::as_str), Some("Shelly 1PM Gen3"));
        assert_eq!(v2_models.get("8caab542be81").map(String::as_str), Some("Shelly 1PM (Gen1)"));

        assert_eq!(lg_thinq_base_url("IT"), "https://api-eic.lgthinq.com");
        assert_eq!(lg_thinq_base_url("US"), "https://api-aic.lgthinq.com");
        assert_eq!(lg_thinq_base_url("KR"), "https://api-kic.lgthinq.com");

        let thinq_json = serde_json::json!({
            "response": [
                {
                    "deviceId": "lg-wash-1",
                    "deviceInfo": { "deviceType": "DEVICE_WASHER", "alias": "Lavatrice Casa" }
                },
                {
                    "deviceId": "lg-ac-2",
                    "deviceInfo": { "deviceType": "DEVICE_AIR_CONDITIONER", "alias": "Clima Studio" }
                }
            ]
        });
        let lg_devs = parse_lg_thinq_devices(&thinq_json, "https://api-eic.lgthinq.com");
        assert_eq!(lg_devs.len(), 2);
        assert_eq!(lg_devs[0].name, "Lavatrice Casa");
        assert!(lg_devs[1].controllable);

        let st_json = serde_json::json!({
            "response": {
                "runState": { "currentState": "RUNNING" },
                "timer": { "remainHour": 1, "remainMinute": 25 }
            }
        });
        let (st, remain, _, tgt) = extract_thinq_cycle_status(&st_json);
        assert_eq!(st, "on");
        assert_eq!(remain.as_deref(), Some("1h 25m"));
        assert_eq!(tgt, None);

        // Verifica target_temperature, alert fine ciclo LG ThinQ e mappatura Shelly LAN-First.
        let ac_json = serde_json::json!({
            "response": {
                "operation": { "airConOperationMode": "POWER_ON" },
                "temperature": { "currentTemperature": 24.0, "targetTemperature": 21.5 }
            }
        });
        let (ac_st, _, ac_curr, ac_tgt) = extract_thinq_cycle_status(&ac_json);
        assert_eq!((ac_st.as_str(), ac_curr, ac_tgt), ("on", Some(24.0), Some(21.5)));

        let st_cycle = temp_store("lg_cycle");
        let mut washer = SmartHomeDevice {
            id: "conn_lg_thinq_w1".into(),
            name: "Lavatrice Casa".into(),
            protocol: "lg_thinq".into(),
            state: "on".into(),
            unit: Some("0h 10m".into()),
            ..Default::default()
        };
        assert!(detect_lg_cycle_completion_alerts(&st_cycle, std::slice::from_ref(&washer)).is_empty());
        washer.state = "done".into();
        washer.unit = None;
        let done_alerts = detect_lg_cycle_completion_alerts(&st_cycle, &[washer]);
        assert_eq!(done_alerts.len(), 1);
        assert!(done_alerts[0].message.contains("ciclo terminato"));

        let st_lan = temp_store("shelly_lan");
        let mapped = record_shelly_lan_from_mdns(&st_lan, "shelly1pmg3-cc8da25a2640._http._tcp", "http://192.168.1.55");
        assert_eq!(mapped.as_deref(), Some("cc8da25a2640"));
        assert_eq!(resolve_shelly_lan_url(&st_lan, "CC8DA25A2640").as_deref(), Some("http://192.168.1.55"));

        // Verifica validazione HTTPS-only per snapshot EZVIZ.
        assert_eq!(
            parse_ezviz_snapshot_url(&serde_json::json!({"data":{"picUrl":"https://cdn.ezvizlife.com/pic.jpg"}})).as_deref(),
            Some("https://cdn.ezvizlife.com/pic.jpg")
        );
        assert_eq!(
            parse_ezviz_snapshot_url(&serde_json::json!({"data":{"picUrl":"http://insecure.local/x"}})),
            None
        );

        // Verifica generazione header obbligatori LG ThinQ Connect (`x-message-id` 22 char + `client_id` persistente).
        let mid = generate_lg_message_id();
        assert_eq!(mid.len(), 22, "x-message-id UUID base64url no-pad deve essere lungo 22 caratteri");
        assert_eq!(extract_lg_error_detail(r#"{"error":{"code":"1307","message":"Invalid country"}}"#), " [1307: Invalid country]");
        let st_lg = temp_store("lg_cid");
        let cid1 = get_or_create_lg_client_id(&st_lg);
        let cid2 = get_or_create_lg_client_id(&st_lg);
        assert_eq!(cid1, cid2, "x-client-id deve restare stabile tra chiamate successive");
    }

    #[test]
    fn test_tuya_hmac_signature_e_parser_smartthings() {
        assert_eq!(tuya_base_url("EU"), "https://openapi.tuyaeu.com");
        assert_eq!(tuya_base_url("US"), "https://openapi.tuyaus.com");
        let sig = tuya_sign_request("id1", "sec1", None, "1700000000000", "GET", "/v1.0/token?grant_type=1", "");
        assert_eq!(sig.len(), 64);
        assert!(sig.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));

        let tuya_json = serde_json::json!({
            "result": {
                "devices": [
                    {
                        "id": "tuy-1",
                        "name": "Presa TV",
                        "category": "cz",
                        "online": true,
                        "status": [{ "code": "switch_1", "value": true }]
                    }
                ]
            }
        });
        let td = parse_tuya_devices(&tuya_json, "https://openapi.tuyaeu.com");
        assert_eq!(td.len(), 1);
        assert_eq!(td[0].kind, "plug");
        assert_eq!(td[0].state, "on");

        let st_json = serde_json::json!({
            "items": [
                {
                    "deviceId": "st-lock-1",
                    "label": "Porta Ingresso",
                    "components": [{ "capabilities": [{ "id": "lock" }] }]
                },
                {
                    "deviceId": "st-light-2",
                    "label": "Lampada Sala",
                    "components": [{ "capabilities": [{ "id": "switch" }, { "id": "switchLevel" }] }]
                }
            ]
        });
        let sd = parse_smartthings_devices(&st_json);
        assert_eq!(sd.len(), 2);
        assert!(sd[0].is_critical, "le serrature SmartThings devono richiedere conferma");
        assert_eq!(sd[1].kind, "light");
    }

    #[test]
    fn test_switchbot_netatmo_e_deduplica_lan_cloud() {
        let (t, nonce, sign) = switchbot_sign_headers("TOK", "SEC");
        assert!(!t.is_empty() && !nonce.is_empty() && !sign.is_empty());

        let sb_json = serde_json::json!({
            "body": {
                "deviceList": [
                    { "deviceId": "sb-1", "deviceName": "Tenda Sala", "deviceType": "Curtain3" },
                    { "deviceId": "sb-2", "deviceName": "Serratura Porta", "deviceType": "Smart Lock" }
                ]
            }
        });
        let sb = parse_switchbot_devices(&sb_json);
        assert_eq!(sb.len(), 2);
        assert_eq!(sb[0].kind, "cover");
        assert!(sb[1].is_critical);

        let nt_json = serde_json::json!({
            "body": {
                "homes": [{
                    "name": "Casa",
                    "rooms": [{ "id": "r1", "name": "Cucina" }],
                    "modules": [
                        { "id": "m1", "name": "Luce Cucina", "type": "NLL", "room_id": "r1" },
                        { "id": "m2", "name": "Smarther", "type": "BNS", "room_id": "r1" }
                    ]
                }]
            }
        });
        let nt = parse_netatmo_homesdata(&nt_json);
        assert_eq!(nt.len(), 2);
        assert_eq!(nt[0].room, "Cucina");
        assert_eq!(nt[1].kind, "climate");

        let d_cloud = SmartHomeDevice {
            id: "conn_shelly_cloud_1".into(),
            name: "Presa Studio".into(),
            kind: "plug".into(),
            protocol: "shelly_cloud".into(),
            ..Default::default()
        };
        let d_lan = SmartHomeDevice {
            id: "local_1".into(),
            name: "Presa Studio".into(),
            kind: "plug".into(),
            protocol: "shelly".into(),
            ..Default::default()
        };
        let dedup = deduplicate_smarthome_devices(vec![d_cloud, d_lan]);
        assert_eq!(dedup.len(), 1);
        assert_eq!(dedup[0].protocol, "shelly", "la sorgente LAN deve avere priorità sul Cloud");
    }

    #[test]
    fn test_parse_ezviz_devices() {
        let json = serde_json::json!({
            "code": "200",
            "data": [
                { "deviceSerial": "G12345678", "deviceName": "Ingresso C6N", "deviceType": "CS-C6N", "status": 1 },
                { "deviceSerial": "H98765432", "deviceName": "Giardino", "deviceType": "CS-EB3", "status": 0 }
            ]
        });
        let devs = parse_ezviz_devices(&json);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0].name, "Ingresso C6N");
        assert!(devs[0].online);
        assert_eq!(devs[1].state, "unavailable");
    }
}
