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
mod cloud_extra;
#[cfg(test)]
mod tests;

pub(crate) use cloud_extra::*;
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
pub(super) struct StoredConnectorMeta {
    enabled: bool,
    values: HashMap<String, String>,
    status: String,
    last_sync: Option<String>,
    /// Timestamp UTC RFC 3339 dell'ultima modifica di configurazione (usato dal merge Cloud Sync).
    updated_at: Option<String>,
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
        entry.updated_at = Some(Utc::now().to_rfc3339());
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
pub(super) fn secret_key(connector_id: &str, field_key: &str) -> String {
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
pub(super) fn normalize_base_url(raw: &str) -> String {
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
                let rounded = (target_t * 2.0).round() / 2.0;
                updated.target_temperature = Some(rounded);
                serde_json::json!({
                    "temperature": { "targetTemperature": rounded }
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

