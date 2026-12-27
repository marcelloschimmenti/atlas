//! ATLAS Core - Domotica Real-Time: WebSocket HA, Client MQTT v3.1.1 & mDNS LAN Discovery (Fase 18)
//!
//! ## Ruolo del modulo
//! Fornisce tre trasporti di rete pure-Rust, 100% gratuiti e senza dipendenze C/OpenSSL esterne,
//! per la comunicazione domotica a bassa latenza e l'auto-discovery sulla rete locale (LAN):
//! 1. **Client `MQTT v3.1.1` leggero su TCP:** sequenza `CONNECT` → `CONNACK` → `PUBLISH` (QoS 0)
//!    → `DISCONNECT`, pensata per inviare comandi rapidi a broker locali come Mosquitto.
//! 2. **Auto-discovery LAN `mDNS` / `DNS-SD`:** invio query UDP multicast su `224.0.0.251:5353`,
//!    generazione annunci PTR+TXT (riutilizzati anche da ATLAS Mesh / Ollama LAN), integrazione con
//!    `discovery.meethue.com` e probe HTTP rapido su hostname `.local`.
//! 3. **Bridge real-time `WebSocket` RFC 6455 verso Home Assistant:** handshake HTTP/1.1 `101` su
//!    `/api/websocket`, autenticazione con token Bearer e chiamata `get_states`, con fallback
//!    automatico a REST HTTPS/HTTP `/api/states` quando la connessione è TLS o rifiutata.
//!
//! ## Modello di sicurezza e protezioni di rete
//! - **Segreti nel Vault:** la password MQTT (`smarthome_mqtt_password`) e il token Home Assistant
//!   non vengono mai salvati nei metadati JSON in chiaro né esposti nelle risposte di configurazione.
//! - **Limiti difensivi e timeout:** I/O bloccante confinato in `tokio::task::spawn_blocking` per non
//!   bloccare il runtime asincrono; timeout stretti (3s MQTT, 4s WS HA, 250–1500ms mDNS, 800ms `.local`);
//!   dimensione massima frame WebSocket in lettura bloccata a `2_000_000` byte anti-OOM.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::time::Duration;

use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, DiscoveredLanDevice, HaRealtimeSyncResult, LanDiscoveryResult,
    MqttConfig, MqttConfigInput, MqttPublishResult,
};

// ============================================================================
// 1. Costanti di Configurazione & Storage MQTT
// ============================================================================

/// Chiave metadati in `MemoriaStore` per le impostazioni non sensibili del client MQTT.
const MQTT_CONFIG_META_KEY: &str = "smarthome_mqtt_config_v1";
/// Chiave nel Vault cifrato per conservare separatamente la password del broker MQTT.
const MQTT_VAULT_PASSWORD_KEY: &str = "smarthome_mqtt_password";

/// Configurazione MQTT persistita nei metadati JSON di `MemoriaStore` (senza password).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct StoredMqttConfig {
    /// Abilita l'invio di messaggi verso il broker MQTT configurato.
    enabled: bool,
    /// Hostname o indirizzo IP del broker (es. `127.0.0.1` o `192.168.1.50`).
    broker_host: String,
    /// Porta TCP del broker MQTT (standard `1883` per connessioni in chiaro).
    broker_port: u16,
    /// Nome utente opzionale per l'autenticazione MQTT.
    username: String,
    /// Prefisso gerarchico consigliato per i topic della casa (es. `atlas/home`).
    topic_prefix: String,
    /// Topic di ripiego usato quando la pubblicazione non specifica un topic esplicito.
    default_topic: String,
}

// ============================================================================
// 2. Helper Wire-Protocol Puri (MQTT v3.1.1, mDNS DNS-SD, WebSocket RFC 6455)
// ============================================================================

/// Codifica il campo `Remaining Length` MQTT v3.1.1 (§2.2.3) in intero a lunghezza variabile base 128.
///
/// I 7 bit bassi di ogni byte trasportano la quota di lunghezza; il bit MSB (`0x80`) segnala la
/// presenza di almeno un byte successivo.
fn encode_mqtt_remaining_len(mut len: usize, out: &mut Vec<u8>) {
    loop {
        let mut byte = (len % 128) as u8;
        len /= 128;
        if len > 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if len == 0 {
            break;
        }
    }
}

/// Accoda una stringa MQTT UTF-8 preceduta dalla sua lunghezza big-endian su 2 byte (`u16`).
///
/// Tronca in sicurezza la lunghezza a `u16::MAX` (65.535 byte) come imposto dallo standard MQTT.
fn push_mqtt_utf8(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    let len = bytes.len().min(u16::MAX as usize) as u16;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&bytes[..len as usize]);
}

/// Costruisce un pacchetto binario MQTT v3.1.1 `CONNECT` (fixed header `0x10`).
///
/// Parametri:
/// - `client_id`: identificativo univoco della sessione cliente.
/// - `username`: se non vuoto attiva il bit flag Username (`0x80`).
/// - `password`: se non vuoto (e con username presente) attiva il bit flag Password (`0x40`).
///
/// Imposta sempre `Clean Session` (`0x02`) e `KeepAlive = 30s` rispettando l'ordine obbligatorio
/// dei campi nel payload (`client_id`, poi `username`, infine `password`).
pub fn encode_mqtt_connect(client_id: &str, username: &str, password: &str) -> Vec<u8> {
    let mut var_payload = Vec::new();
    push_mqtt_utf8(&mut var_payload, "MQTT");
    var_payload.push(0x04); // Protocol level 4 (MQTT 3.1.1)

    // Bit flags: 0x02 = Clean Session, 0x80 = Username present, 0x40 = Password present.
    let mut flags: u8 = 0x02;
    if !username.trim().is_empty() {
        flags |= 0x80;
        if !password.is_empty() {
            flags |= 0x40;
        }
    }
    var_payload.push(flags);
    var_payload.extend_from_slice(&30u16.to_be_bytes()); // KeepAlive 30s

    push_mqtt_utf8(&mut var_payload, client_id);
    if !username.trim().is_empty() {
        push_mqtt_utf8(&mut var_payload, username.trim());
        if !password.is_empty() {
            push_mqtt_utf8(&mut var_payload, password);
        }
    }

    let mut pkt = vec![0x10]; // Packet type CONNECT
    encode_mqtt_remaining_len(var_payload.len(), &mut pkt);
    pkt.extend_from_slice(&var_payload);
    pkt
}

/// Costruisce un pacchetto binario MQTT v3.1.1 `PUBLISH` con QoS 0 (fixed header `0x30`).
///
/// In QoS 0 non è presente il `Packet Identifier`, per cui il corpo contiene solo il topic
/// length-prefixed seguito dai byte grezzi del payload.
pub fn encode_mqtt_publish(topic: &str, payload: &str) -> Vec<u8> {
    let mut body = Vec::new();
    push_mqtt_utf8(&mut body, topic);
    body.extend_from_slice(payload.as_bytes());

    let mut pkt = vec![0x30]; // Packet type PUBLISH (DUP=0, QoS=0, RETAIN=0)
    encode_mqtt_remaining_len(body.len(), &mut pkt);
    pkt.extend_from_slice(&body);
    pkt
}

/// Codifica un nome di dominio DNS in sequenza di label length-prefixed terminate da `0x00`.
///
/// Ignora eventuali label vuote o superiori a 63 byte (limite RFC 1035).
fn encode_dns_name(name: &str, out: &mut Vec<u8>) {
    for label in name.trim_matches('.').split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() || bytes.len() > 63 {
            continue;
        }
        out.push(bytes.len() as u8);
        out.extend_from_slice(bytes);
    }
    out.push(0x00);
}

/// Costruisce una query DNS-SD mDNS PTR (`_http._tcp.local` o simili).
///
/// Genera un header DNS standard da 12 byte con `QDCOUNT = 1`, `QTYPE = 12` (PTR) e `QCLASS = 1` (IN).
pub fn build_mdns_ptr_query(service_name: &str) -> Vec<u8> {
    let mut pkt = vec![
        0x00, 0x00, // Transaction ID (sempre 0 in mDNS)
        0x00, 0x00, // Standard query
        0x00, 0x01, // QDCOUNT = 1
        0x00, 0x00, // ANCOUNT
        0x00, 0x00, // NSCOUNT
        0x00, 0x00, // ARCOUNT
    ];
    encode_dns_name(service_name, &mut pkt);
    pkt.extend_from_slice(&12u16.to_be_bytes()); // QTYPE = PTR
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QCLASS = IN
    pkt
}

/// Costruisce una risposta/annuncio DNS-SD mDNS PTR + TXT per pubblicare servizi LAN
/// (`_atlas-mesh._tcp.local` / `_ollama._tcp.local`).
///
/// Compone una risposta autorevole (`Flags = 0x8400`, `ANCOUNT = 2`) con TTL di 120 secondi:
/// - **Record 1 (PTR):** associa `service_type` a `instance_fqdn`.
/// - **Record 2 (TXT):** pubblica `port=<port>` seguito da tutte le coppie `key=value` fornite
///   (ogni entry è preceduta da 1 byte di lunghezza e limitata a 255 byte come da RFC 1035).
pub fn build_mdns_service_announcement(
    service_type: &str,
    instance_fqdn: &str,
    port: u16,
    txt_entries: &[&str],
) -> Vec<u8> {
    let mut pkt = vec![
        0x00, 0x00, // Transaction ID
        0x84, 0x00, // Flags: Response (0x8000) + Authoritative Answer (0x0400)
        0x00, 0x00, // QDCOUNT = 0
        0x00, 0x02, // ANCOUNT = 2 (PTR + TXT)
        0x00, 0x00, // NSCOUNT = 0
        0x00, 0x00, // ARCOUNT = 0
    ];

    // Record 1: PTR service_type -> instance_fqdn
    encode_dns_name(service_type, &mut pkt);
    pkt.extend_from_slice(&12u16.to_be_bytes()); // TYPE PTR
    pkt.extend_from_slice(&1u16.to_be_bytes()); // CLASS IN
    pkt.extend_from_slice(&120u32.to_be_bytes()); // TTL 120s
    let mut rdata_ptr = Vec::new();
    encode_dns_name(instance_fqdn, &mut rdata_ptr);
    pkt.extend_from_slice(&(rdata_ptr.len() as u16).to_be_bytes());
    pkt.extend_from_slice(&rdata_ptr);

    // Record 2: TXT instance_fqdn -> port + metadata key=value
    encode_dns_name(instance_fqdn, &mut pkt);
    pkt.extend_from_slice(&16u16.to_be_bytes()); // TYPE TXT
    pkt.extend_from_slice(&1u16.to_be_bytes()); // CLASS IN
    pkt.extend_from_slice(&120u32.to_be_bytes()); // TTL 120s
    let mut rdata_txt = Vec::new();
    let port_entry = format!("port={port}");
    let mut all_entries: Vec<&str> = Vec::with_capacity(txt_entries.len() + 1);
    all_entries.push(&port_entry);
    all_entries.extend_from_slice(txt_entries);
    for entry in all_entries {
        let bytes = entry.as_bytes();
        if bytes.is_empty() || bytes.len() > 255 {
            continue;
        }
        rdata_txt.push(bytes.len() as u8);
        rdata_txt.extend_from_slice(bytes);
    }
    pkt.extend_from_slice(&(rdata_txt.len() as u16).to_be_bytes());
    pkt.extend_from_slice(&rdata_txt);

    pkt
}

/// Estrae stringhe testuali leggibili (`.local`, nomi dispositivo, `key=val` TXT) da un pacchetto mDNS.
///
/// Parser euristico privo di gestione della compressione puntatori DNS: raccoglie sequenze contigue
/// lunghe almeno 4 byte composte da caratteri ASCII alfanumerici o `-`, `_`, `.`, `=`.
pub fn extract_mdns_ascii_tokens(packet: &[u8]) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for &b in packet {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'=') {
            cur.push(b as char);
        } else {
            if cur.len() >= 4 {
                tokens.push(cur.clone());
            }
            cur.clear();
        }
    }
    if cur.len() >= 4 {
        tokens.push(cur);
    }
    tokens
}

/// Esegue una scansione UDP multicast mDNS (`224.0.0.251:5353`) per i servizi indicati e restituisce `(ip, tokens)`.
///
/// Apre un socket effimero su `0.0.0.0:0`, invia una query PTR per ciascun servizio e ascolta
/// le risposte entro una finestra limitata (`listen_ms` clamped in `[250, 1500]` ms + 250 ms di margine).
/// Errori di rete o firewall locali vengono gestiti in modo best-effort restituendo i soli pacchetti raccolti.
pub fn scan_mdns_lan_packets(services: &[&str], listen_ms: u64) -> Vec<(String, Vec<String>)> {
    let mut packets = Vec::new();
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return packets;
    };
    let read_ms = listen_ms.clamp(250, 1500);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(read_ms)));

    for svc in services {
        let q = build_mdns_ptr_query(svc);
        let _ = sock.send_to(&q, "224.0.0.251:5353");
    }

    // Buffer da 1500 byte (MTU Ethernet standard) sufficiente per i tipici datagrammi mDNS LAN.
    let mut buf = [0u8; 1500];
    let deadline = std::time::Instant::now() + Duration::from_millis(read_ms + 250);
    while std::time::Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, src)) => {
                let ip = src.ip().to_string();
                let tokens = extract_mdns_ascii_tokens(&buf[..n]);
                if !tokens.is_empty() {
                    packets.push((ip, tokens));
                }
            }
            Err(_) => break,
        }
    }
    packets
}

/// Codifica un frame WebSocket text client mascherato conforme a RFC 6455.
///
/// Imposta `FIN = 1` + opcode testuale `0x1` (`0x81`), il bit `MASK = 1` (`0x80`, obbligatorio per i
/// frame inviati dal client al server), la codifica lunghezza a 7, 16 (`126`) o 64 (`127`) bit e
/// applica lo XOR ciclico con `mask` di 4 byte al payload.
pub fn encode_ws_client_text_frame(text: &str, mask: [u8; 4]) -> Vec<u8> {
    let payload = text.as_bytes();
    let mut frame = vec![0x81u8]; // FIN + Opcode 0x1 (text)
    if payload.len() < 126 {
        frame.push(0x80 | (payload.len() as u8));
    } else if payload.len() <= u16::MAX as usize {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (idx, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[idx % 4]);
    }
    frame
}

/// Legge un singolo frame WebSocket RFC 6455 dal socket TCP e lo decodifica come stringa UTF-8 lossy.
///
/// Nota implementativa: reader minimale pensato per lo scambio JSON di Home Assistant (`auth_required`,
/// `auth_ok`, `get_states`); non gestisce frammentazione multi-frame né frame di controllo ping/pong.
/// Applica un tetto difensivo di `2_000_000` byte (2 MB) alla lunghezza allocata per prevenire OOM.
fn read_ws_text_frame(stream: &mut TcpStream) -> AtlasResult<String> {
    let mut hdr = [0u8; 2];
    stream.read_exact(&mut hdr)?;
    let masked = (hdr[1] & 0x80) != 0;
    let mut len = (hdr[1] & 0x7F) as usize;
    // Gestisce le lunghezze estese RFC 6455: `126` = u16 successivi, `127` = u64 successivi.
    if len == 126 {
        let mut ext = [0u8; 2];
        stream.read_exact(&mut ext)?;
        len = u16::from_be_bytes(ext) as usize;
    } else if len == 127 {
        let mut ext = [0u8; 8];
        stream.read_exact(&mut ext)?;
        len = (u64::from_be_bytes(ext) as usize).min(2_000_000);
    }
    let mut mask = [0u8; 4];
    if masked {
        stream.read_exact(&mut mask)?;
    }
    let mut data = vec![0u8; len.min(2_000_000)];
    stream.read_exact(&mut data)?;
    if masked {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
    }
    Ok(String::from_utf8_lossy(&data).to_string())
}

// ============================================================================
// 3. Servizio Real-Time SmartHome (`SmartHomeRealtimeService`)
// ============================================================================

/// Gestisce MQTT locale, Auto-Discovery mDNS/LAN e WebSocket Home Assistant.
#[derive(Clone)]
pub struct SmartHomeRealtimeService {
    /// Client HTTP condiviso usato per Hue discovery, probe `.local` e fallback REST Home Assistant.
    client: Client,
}

impl SmartHomeRealtimeService {
    /// Crea una nuova istanza di `SmartHomeRealtimeService`.
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// Restituisce la configurazione MQTT persistita mascherando la password dal Vault.
    ///
    /// Se non è presente alcuna configurazione salvata fornisce valori predefiniti locali
    /// (`127.0.0.1:1883`, prefisso `atlas/home`).
    pub fn get_mqtt_config(&self, store: &MemoriaStore) -> MqttConfig {
        let stored: StoredMqttConfig = store
            .get_meta_value(MQTT_CONFIG_META_KEY)
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_else(|| StoredMqttConfig {
                enabled: false,
                broker_host: "127.0.0.1".to_string(),
                broker_port: 1883,
                username: String::new(),
                topic_prefix: "atlas/home".to_string(),
                default_topic: "atlas/home/command".to_string(),
            });
        let has_password = store.get_secret(MQTT_VAULT_PASSWORD_KEY).is_some();
        MqttConfig {
            enabled: stored.enabled,
            broker_host: stored.broker_host,
            broker_port: if stored.broker_port == 0 {
                1883
            } else {
                stored.broker_port
            },
            username: stored.username,
            has_password,
            topic_prefix: stored.topic_prefix,
            default_topic: stored.default_topic,
        }
    }

    /// Salva configurazione MQTT locale e cifra l'eventuale password nel Vault.
    ///
    /// Se `input.password` è `Some("")` elimina il segreto dal Vault; se è `None` lascia invariata
    /// la password precedentemente salvata.
    pub fn save_mqtt_config(
        &self,
        store: &MemoriaStore,
        input: MqttConfigInput,
    ) -> AtlasResult<MqttConfig> {
        let host = input.broker_host.trim().to_string();
        if input.enabled && host.is_empty() {
            return Err(AtlasError::Messaggio(
                "Specifica l'indirizzo IP o hostname del broker MQTT.".into(),
            ));
        }

        if let Some(pwd) = input.password.as_deref() {
            let clean = pwd.trim();
            if clean.is_empty() {
                let _ = store.delete_secret(MQTT_VAULT_PASSWORD_KEY);
            } else {
                store.save_secret(MQTT_VAULT_PASSWORD_KEY, clean)?;
            }
        }

        let stored = StoredMqttConfig {
            enabled: input.enabled,
            broker_host: if host.is_empty() { "127.0.0.1".into() } else { host },
            broker_port: if input.broker_port == 0 { 1883 } else { input.broker_port },
            username: input.username.trim().to_string(),
            topic_prefix: input.topic_prefix.trim().to_string(),
            default_topic: input.default_topic.trim().to_string(),
        };
        store.set_meta_value(MQTT_CONFIG_META_KEY, &serde_json::to_string(&stored)?)?;
        Ok(self.get_mqtt_config(store))
    }

    /// Pubblica un payload su un topic MQTT del broker configurato (connessione TCP effimera QoS 0).
    ///
    /// Se `topic` è vuoto usa `default_topic`. L'intera sessione TCP sincrona (`CONNECT` → verifica
    /// `CONNACK` con byte 0 = `0x20` e return code = `0x00` → `PUBLISH` → `DISCONNECT`) viene eseguita
    /// in `tokio::task::spawn_blocking` con timeout lettura/scrittura di 3 secondi.
    pub async fn publish_mqtt_message(
        &self,
        store: &MemoriaStore,
        topic: &str,
        payload: &str,
    ) -> MqttPublishResult {
        let cfg = self.get_mqtt_config(store);
        let target_topic = if topic.trim().is_empty() {
            cfg.default_topic.clone()
        } else {
            topic.trim().to_string()
        };
        if !cfg.enabled || cfg.broker_host.trim().is_empty() {
            return MqttPublishResult {
                ok: false,
                topic: target_topic,
                message: "Client MQTT non abilitato o broker non configurato.".into(),
            };
        }

        let addr = format!("{}:{}", cfg.broker_host.trim(), cfg.broker_port);
        let user = cfg.username.clone();
        let pwd = store.get_secret(MQTT_VAULT_PASSWORD_KEY).unwrap_or_default();
        let topic_c = target_topic.clone();
        let payload_c = payload.to_string();

        // Isola le socket TCP sincrone nel thread pool blocking di Tokio.
        let res = tokio::task::spawn_blocking(move || -> AtlasResult<()> {
            let mut stream = TcpStream::connect(&addr).map_err(|e| {
                AtlasError::Messaggio(format!("Connessione broker MQTT '{addr}' fallita: {e}"))
            })?;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

            let client_id = format!("atlas-{}", &uuid::Uuid::new_v4().to_string()[..8]);
            stream.write_all(&encode_mqtt_connect(&client_id, &user, &pwd))?;
            stream.flush()?;

            // CONNACK MQTT v3.1.1: 4 byte fissi (`0x20`, len `0x02`, session_present, return_code `0x00` = OK).
            let mut connack = [0u8; 4];
            stream.read_exact(&mut connack)?;
            if connack[0] != 0x20 || connack[3] != 0x00 {
                return Err(AtlasError::Messaggio(format!(
                    "CONNACK MQTT rifiutato (codice {})",
                    connack[3]
                )));
            }

            stream.write_all(&encode_mqtt_publish(&topic_c, &payload_c))?;
            stream.write_all(&[0xE0, 0x00])?; // Pacchetto DISCONNECT pulito
            stream.flush()?;
            Ok(())
        })
        .await;

        match res {
            Ok(Ok(())) => MqttPublishResult {
                ok: true,
                topic: target_topic.clone(),
                message: format!("Messaggio pubblicato su MQTT '{target_topic}'."),
            },
            Ok(Err(e)) => MqttPublishResult {
                ok: false,
                topic: target_topic,
                message: e.to_string(),
            },
            Err(e) => MqttPublishResult {
                ok: false,
                topic: target_topic,
                message: format!("Errore task MQTT: {e}"),
            },
        }
    }

    /// Esegue auto-discovery LAN tramite una pipeline a 3 stadi con deduplica su `endpoint_url`:
    /// 1. ascolto multicast `mDNS` UDP (`224.0.0.251:5353`) per servizi domotici noti;
    /// 2. query JSON gratuita `https://discovery.meethue.com/` per individuare Philips Hue Bridge;
    /// 3. probe HTTP rapido su hostname `.local` (`homeassistant.local:8123` e `wled.local`).
    pub async fn discover_lan_devices(&self) -> LanDiscoveryResult {
        let mut devices: Vec<DiscoveredLanDevice> = Vec::new();
        let mut seen_urls = HashSet::<String>::new();

        // 1. Ascolto mDNS UDP (best-effort su 224.0.0.251:5353 tramite helper condiviso)
        let mdns_res = tokio::task::spawn_blocking(move || -> (Vec<DiscoveredLanDevice>, usize) {
            let packets = scan_mdns_lan_packets(
                &[
                    "_home-assistant._tcp.local",
                    "_shelly._tcp.local",
                    "_wled._tcp.local",
                    "_hue._tcp.local",
                    "_http._tcp.local",
                ],
                650,
            );
            let packet_count = packets.len();
            let mut found = Vec::new();
            for (ip, tokens) in packets {
                // Classifica il tipo di dispositivo cercando parole chiave nei token ASCII estratti.
                let joined = tokens.join(" ").to_ascii_lowercase();
                let (proto, name, port) = if joined.contains("shelly") {
                    ("shelly", "Shelly mDNS", 80)
                } else if joined.contains("wled") {
                    ("wled", "WLED Controller", 80)
                } else if joined.contains("hue") || joined.contains("philips") {
                    ("hue", "Philips Hue Bridge", 80)
                } else if joined.contains("homeassistant") || joined.contains("home-assistant") {
                    ("home_assistant", "Home Assistant", 8123)
                } else {
                    continue;
                };
                let url = if port == 80 {
                    format!("http://{ip}")
                } else {
                    format!("http://{ip}:{port}")
                };
                let detail_str = tokens.into_iter().take(4).collect::<Vec<_>>().join(" · ");
                found.push(DiscoveredLanDevice {
                    ip,
                    name: name.to_string(),
                    protocol: proto.to_string(),
                    endpoint_url: url,
                    detail: detail_str,
                });
            }
            (found, packet_count)
        })
        .await
        .unwrap_or_default();

        for d in mdns_res.0 {
            if seen_urls.insert(d.endpoint_url.clone()) {
                devices.push(d);
            }
        }

        // 2. Philips Hue discovery JSON gratuito (`discovery.meethue.com`)
        if let Ok(resp) = self
            .client
            .get("https://discovery.meethue.com/")
            .timeout(Duration::from_secs(3))
            .send()
            .await
        {
            if let Ok(arr) = resp.json::<Vec<Value>>().await {
                for item in arr {
                    if let Some(ip) = item.get("internalipaddress").and_then(|v| v.as_str()) {
                        let url = format!("http://{ip}");
                        if seen_urls.insert(url.clone()) {
                            devices.push(DiscoveredLanDevice {
                                ip: ip.to_string(),
                                name: "Philips Hue Bridge".to_string(),
                                protocol: "hue".to_string(),
                                endpoint_url: url,
                                detail: "Rilevato via Hue LAN Discovery".to_string(),
                            });
                        }
                    }
                }
            }
        }

        // 3. Probe rapido hostname `.local` per Home Assistant / WLED (qualsiasi risposta HTTP < 500 indica host vivo, anche 401)
        for (proto, name, probe_url, base_url) in [
            ("home_assistant", "Home Assistant (.local)", "http://homeassistant.local:8123/api/", "http://homeassistant.local:8123"),
            ("wled", "WLED (.local)", "http://wled.local/json/info", "http://wled.local"),
        ] {
            if seen_urls.contains(base_url) {
                continue;
            }
            if let Ok(resp) = self.client.get(probe_url).timeout(Duration::from_millis(800)).send().await {
                if resp.status().as_u16() < 500 && seen_urls.insert(base_url.to_string()) {
                    devices.push(DiscoveredLanDevice {
                        ip: base_url.trim_start_matches("http://").split(':').next().unwrap_or("").to_string(),
                        name: name.to_string(),
                        protocol: proto.to_string(),
                        endpoint_url: base_url.to_string(),
                        detail: "Risposta mDNS hostname .local attiva".to_string(),
                    });
                }
            }
        }

        let count = devices.len();
        LanDiscoveryResult {
            ok: true,
            devices,
            mdns_packets: mdns_res.1,
            message: if count == 0 {
                format!("Scansione LAN completata ({} pacchetti mDNS): nessun dispositivo compatibile esposto.", mdns_res.1)
            } else {
                format!("Individuati {count} dispositivi domotici in LAN ({} pacchetti mDNS).", mdns_res.1)
            },
        }
    }

    /// Esegue sincronizzazione real-time via WebSocket Home Assistant (`/api/websocket`) o fallback REST.
    ///
    /// Per URL in chiaro (`http://`) tenta prima il protocollo WebSocket nativo RFC 6455 in `spawn_blocking`
    /// (`GET /api/websocket` → HTTP `101` → `auth_required` → `auth` → `auth_ok` → `get_states`).
    /// Per istanze `https://` (TLS non terminato sul socket TCP grezzo) o in caso di errore WebSocket,
    /// ripiega automaticamente sulla chiamata REST `GET /api/states` gestita da `reqwest`.
    pub async fn sync_home_assistant_realtime(&self, store: &MemoriaStore) -> HaRealtimeSyncResult {
        let vault = store.get_vault_secrets();
        let token = vault.home_assistant_token.trim().to_string();
        let stored: Option<Value> = store
            .get_meta_value("smarthome_config_v1")
            .and_then(|s| serde_json::from_str(&s).ok());
        let ha_url = stored
            .as_ref()
            .and_then(|v| v.get("ha_url").and_then(|u| u.as_str()))
            .unwrap_or("")
            .trim()
            .to_string();

        if ha_url.is_empty() || token.is_empty() {
            return HaRealtimeSyncResult {
                ok: false,
                transport_used: "none".to_string(),
                devices_count: 0,
                message: "Configura prima URL e Token Home Assistant per il bridge real-time.".into(),
            };
        }

        // Percorso primario WebSocket RFC 6455 (solo `http://`; le connessioni `https://` passano subito al fallback TLS).
        if let Some(host_port) = ha_url.strip_prefix("http://") {
            let hp = host_port.split('/').next().unwrap_or("").to_string();
            let addr = if hp.contains(':') { hp.clone() } else { format!("{hp}:8123") };
            let tok_c = token.clone();
            let ws_res = tokio::task::spawn_blocking(move || -> AtlasResult<usize> {
                let mut stream = TcpStream::connect(&addr).map_err(|e| {
                    AtlasError::Messaggio(format!("WebSocket HA '{addr}' non raggiungibile: {e}"))
                })?;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
                let key = base64::engine::general_purpose::STANDARD.encode(b"atlas-ws-nonce16");
                let req = format!(
                    "GET /api/websocket HTTP/1.1\r\nHost: {hp}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
                );
                stream.write_all(req.as_bytes())?;
                stream.flush()?;

                let mut hdr_buf = vec![0u8; 1024];
                let n = stream.read(&mut hdr_buf)?;
                let hdr_str = String::from_utf8_lossy(&hdr_buf[..n]);
                if !hdr_str.contains("101") {
                    return Err(AtlasError::Messaggio("Handshake HTTP 101 WebSocket HA rifiutato.".into()));
                }

                // Sequenza protocollo Home Assistant: consuma `auth_required`, invia token e attende `auth_ok`.
                let _hello = read_ws_text_frame(&mut stream)?;
                let auth_msg = json!({ "type": "auth", "access_token": tok_c }).to_string();
                stream.write_all(&encode_ws_client_text_frame(&auth_msg, [1, 2, 3, 4]))?;
                let auth_rep = read_ws_text_frame(&mut stream)?;
                if !auth_rep.contains("auth_ok") {
                    return Err(AtlasError::Messaggio("Autenticazione WebSocket HA fallita.".into()));
                }

                let get_states = json!({ "id": 1, "type": "get_states" }).to_string();
                stream.write_all(&encode_ws_client_text_frame(&get_states, [5, 6, 7, 8]))?;
                let states_txt = read_ws_text_frame(&mut stream)?;
                let parsed: Value = serde_json::from_str(&states_txt).unwrap_or(Value::Null);
                let count = parsed
                    .get("result")
                    .and_then(|r| r.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                Ok(count)
            })
            .await;

            if let Ok(Ok(count)) = ws_res {
                return HaRealtimeSyncResult {
                    ok: true,
                    transport_used: "websocket".to_string(),
                    devices_count: count,
                    message: format!("Home Assistant WebSocket attivo: {count} entità ricevute in tempo reale."),
                };
            }
        }

        // Fallback HTTPS/HTTP REST `/api/states` (copre sia istanze TLS sia WebSocket non disponibili).
        let rest_url = format!("{}/api/states", ha_url.trim_end_matches('/'));
        match self
            .client
            .get(&rest_url)
            .bearer_auth(&token)
            .timeout(Duration::from_secs(6))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                let arr: Vec<Value> = resp.json().await.unwrap_or_default();
                HaRealtimeSyncResult {
                    ok: true,
                    transport_used: "rest_fallback".to_string(),
                    devices_count: arr.len(),
                    message: format!("Sincronizzate {} entità Home Assistant (TLS fallback).", arr.len()),
                }
            }
            Ok(resp) => HaRealtimeSyncResult {
                ok: false,
                transport_used: "rest_fallback".to_string(),
                devices_count: 0,
                message: format!("Errore Home Assistant HTTP {}", resp.status().as_u16()),
            },
            Err(e) => HaRealtimeSyncResult {
                ok: false,
                transport_used: "none".to_string(),
                devices_count: 0,
                message: e.to_string(),
            },
        }
    }
}

// ============================================================================
// 4. Unit Test Wire-Protocol & MQTT Offline
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn test_store() -> MemoriaStore {
        let dir = std::env::temp_dir().join(format!("atlas_sh_rt_{}", uuid::Uuid::new_v4()));
        MemoriaStore::new(&dir)
    }

    #[test]
    fn test_mqtt_wire_packets_e_ws_mdns_encoding() {
        let conn = encode_mqtt_connect("atlas-1", "marco", "pwd");
        assert_eq!(conn[0], 0x10);
        assert!(conn.windows(4).any(|w| w == b"MQTT"));

        let pub_pkt = encode_mqtt_publish("atlas/light/1", "ON");
        assert_eq!(pub_pkt[0], 0x30);
        assert!(pub_pkt.windows(13).any(|w| w == b"atlas/light/1"));

        let q = build_mdns_ptr_query("_shelly._tcp.local");
        assert_eq!(q[5], 1);
        let tokens = extract_mdns_ascii_tokens(&q);
        assert!(tokens.iter().any(|t| t.contains("shelly")));

        let ann = build_mdns_service_announcement(
            "_atlas-mesh._tcp.local",
            "pc-studio._atlas-mesh._tcp.local",
            47821,
            &["kind=atlas_mesh", "ollama=1"],
        );
        let ann_tokens = extract_mdns_ascii_tokens(&ann);
        assert!(ann_tokens.iter().any(|t| t == "port=47821"));
        assert!(ann_tokens.iter().any(|t| t == "kind=atlas_mesh"));

        let frame = encode_ws_client_text_frame("{\"type\":\"auth\"}", [9, 8, 7, 6]);
        assert_eq!(frame[0], 0x81);
        assert_ne!(frame[1] & 0x80, 0);
    }

    #[test]
    fn test_mqtt_config_crud_e_vault_password() {
        let store = test_store();
        let svc = SmartHomeRealtimeService::new(Client::new());
        let saved = svc
            .save_mqtt_config(
                &store,
                MqttConfigInput {
                    enabled: true,
                    broker_host: "192.168.1.50".into(),
                    broker_port: 1883,
                    username: "mosquitto".into(),
                    password: Some("segreta".into()),
                    topic_prefix: "casa".into(),
                    default_topic: "casa/luce".into(),
                },
            )
            .expect("save mqtt");
        assert!(saved.enabled);
        assert!(saved.has_password);
        assert_eq!(saved.broker_host, "192.168.1.50");
    }
}
