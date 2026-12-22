//! ATLAS Core - Sync P2P LAN Cifrata (ATLAS Mesh) & Loader Plugin Utente Esterni (Fase 19)
//!
//! Fornisce due funzionalità chiave di autonomia ed estensibilità a costo zero:
//! 1) **ATLAS Mesh (`MeshService`):** sincronizzazione diretta Desktop <-> Smartphone <-> Tablet
//!    sulla stessa rete Wi-Fi mediante scambio HTTP LAN cifrato E2EE (AES-256-GCM con PIN pairing
//!    e riuso del merge con tombstones di `MemoriaStore`), senza passare da server cloud;
//! 2) **Loader Plugin Utente (`UserPluginLoader`):** carica manifest JSON sicuri e dichiarativi
//!    da `<data_dir>/plugins/*.json` validando i campi e registrandoli nell'HUD senza ricompilare.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use rand::Rng;
use reqwest::Client;
use serde_json::json;

use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, MeshPairingInfo, MeshPeerConfig, MeshPeerInput, MeshSyncResult,
    UserPluginManifest,
};

// ============================================================================
// 1. Costanti Configurazione & Storage
// ============================================================================

const MESH_PAIRING_PIN_KEY: &str = "atlas_mesh_pairing_pin_v1";
const MESH_PEERS_META_KEY: &str = "atlas_mesh_peers_v1";
const MESH_LAST_MSG_KEY: &str = "atlas_mesh_last_sync_msg_v1";
const MESH_VAULT_PIN_PREFIX: &str = "mesh_peer_pin_";
const USER_PLUGINS_DIR: &str = "plugins";
const MAX_PLUGIN_BYTES: u64 = 128 * 1024;
const MAX_PLUGIN_ITEMS: usize = 20;
const MAX_PLUGIN_TEMPLATE_CHARS: usize = 4000;

// ============================================================================
// 2. Helper Puri Crittografia PIN, Validazione & Sanitizzazione Manifest
// ============================================================================

fn generate_pairing_pin() -> String {
    let mut rng = rand::thread_rng();
    let num: u32 = rng.gen_range(10_000_000..=99_999_999);
    format!("{num}")
}

fn derive_mesh_passphrase(pin: &str) -> String {
    format!("atlas-mesh-v1::{}", pin.trim())
}

fn secret_key_for_peer(peer_id: &str) -> String {
    format!("{MESH_VAULT_PIN_PREFIX}{peer_id}")
}

/** Normalizza uno slug univoco e sicuro per plugin esterni su filesystem (anti path traversal). */
pub fn sanitize_plugin_id(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let trimmed = clean.trim_matches(['-', '_']).to_string();
    if trimmed.is_empty() {
        format!("custom-{}", &uuid::Uuid::new_v4().to_string()[..6])
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn sanitize_manifest(mut manifest: UserPluginManifest, file_name: String) -> AtlasResult<UserPluginManifest> {
    let title = manifest.title.trim().to_string();
    if title.is_empty() {
        return Err(AtlasError::Messaggio(
            "Il manifest plugin deve specificare un campo 'title'.".into(),
        ));
    }
    let base_id = if manifest.id.trim().is_empty() {
        &title
    } else {
        &manifest.id
    };
    manifest.id = sanitize_plugin_id(base_id);
    manifest.title = title;
    manifest.description = manifest.description.trim().to_string();
    if manifest.icon_emoji.trim().is_empty() {
        manifest.icon_emoji = "🧩".to_string();
    }
    if manifest.version.trim().is_empty() {
        manifest.version = "1.0.0".to_string();
    }
    manifest.source_file = file_name;

    if manifest.fields.len() > MAX_PLUGIN_ITEMS || manifest.actions.len() > MAX_PLUGIN_ITEMS {
        return Err(AtlasError::Messaggio(format!(
            "Il plugin '{}' supera il limite di {MAX_PLUGIN_ITEMS} campi/azioni consentiti.",
            manifest.title
        )));
    }

    // Validazione sandbox dichiarativa: consenti solo `prompt` o URL `http(s)://` sicuri
    for act in &mut manifest.actions {
        if act.template.chars().count() > MAX_PLUGIN_TEMPLATE_CHARS {
            return Err(AtlasError::Messaggio(format!(
                "Template azione troppo lungo nel plugin '{}' (max {MAX_PLUGIN_TEMPLATE_CHARS} caratteri).",
                manifest.title
            )));
        }
        act.kind = if act.kind.trim().eq_ignore_ascii_case("url") {
            let tpl = act.template.trim();
            if !tpl.starts_with("http://") && !tpl.starts_with("https://") {
                return Err(AtlasError::Messaggio(format!(
                    "Azione URL non sicura nel plugin '{}': ammesso solo http:// o https://",
                    manifest.title
                )));
            }
            "url".to_string()
        } else {
            "prompt".to_string()
        };
    }

    Ok(manifest)
}

fn plugins_dir_for_store(store: &MemoriaStore) -> PathBuf {
    store
        .file_path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(USER_PLUGINS_DIR)
}

// ============================================================================
// 3. Servizio ATLAS Mesh (`MeshService` — Sync P2P LAN Cifrata E2EE)
// ============================================================================

/// Orchestra pairing QR/PIN e sincronizzazione incrementale cifrata su rete locale.
pub struct MeshService {
    client: Client,
}

impl MeshService {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /** Restituisce o inizializza il PIN di pairing a 6 cifre del nodo locale. */
    pub fn ensure_local_pin(&self, store: &MemoriaStore) -> String {
        if let Some(pin) = store
            .get_meta_value(MESH_PAIRING_PIN_KEY)
            .filter(|p| p.trim().len() >= 6)
        {
            return pin.trim().to_string();
        }
        let next = generate_pairing_pin();
        let _ = store.set_meta_value(MESH_PAIRING_PIN_KEY, &next);
        next
    }

    /** Rigenera un nuovo PIN di pairing per la rete locale LAN. */
    pub fn regenerate_local_pin(&self, store: &MemoriaStore) -> MeshPairingInfo {
        let next = generate_pairing_pin();
        let _ = store.set_meta_value(MESH_PAIRING_PIN_KEY, &next);
        self.get_pairing_info(store, "http://127.0.0.1:47821", "ATLAS")
    }

    /** Restituisce il PIN salvato nel Vault per un peer ATLAS Mesh configurato. */
    pub fn get_peer_pin(&self, store: &MemoriaStore, peer_id: &str) -> Option<String> {
        store
            .get_secret(&secret_key_for_peer(peer_id.trim()))
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
    }

    /** Verifica in tempo costante il PIN pairing di un peer LAN autorizzato su route protette. */
    pub fn verify_incoming_pin(&self, store: &MemoriaStore, provided_pin: &str) -> bool {
        let expected = self.ensure_local_pin(store);
        let a = expected.as_bytes();
        let b = provided_pin.trim().as_bytes();
        if a.is_empty() || a.len() != b.len() {
            return false;
        }
        let mut diff: u8 = 0;
        for (x, y) in a.iter().zip(b.iter()) {
            diff |= x ^ y;
        }
        diff == 0
    }

    /** Restituisce stato completo pairing Mesh, stringa QR URI e peer configurati. */
    pub fn get_pairing_info(
        &self,
        store: &MemoriaStore,
        primary_url: &str,
        device_name: &str,
    ) -> MeshPairingInfo {
        let pin = self.ensure_local_pin(store);
        let peers = self.list_peers(store);
        let last_msg = store
            .get_meta_value(MESH_LAST_MSG_KEY)
            .unwrap_or_else(|| "Pronto per il pairing P2P sulla stessa rete Wi-Fi.".to_string());
        let qr_payload = format!(
            "atlas-mesh://pair?url={}&pin={}&name={}",
            urlencoding::encode(primary_url.trim()),
            urlencoding::encode(&pin),
            urlencoding::encode(device_name.trim())
        );

        MeshPairingInfo {
            pairing_pin: pin,
            qr_payload,
            device_name: device_name.to_string(),
            peers,
            last_sync_message: last_msg,
        }
    }

    pub fn list_peers(&self, store: &MemoriaStore) -> Vec<MeshPeerConfig> {
        let mut peers: Vec<MeshPeerConfig> = store
            .get_meta_value(MESH_PEERS_META_KEY)
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        for peer in &mut peers {
            peer.has_pin = store.get_secret(&secret_key_for_peer(&peer.id)).is_some();
        }
        peers
    }

    fn save_peers(&self, store: &MemoriaStore, peers: &[MeshPeerConfig]) -> AtlasResult<()> {
        store.set_meta_value(MESH_PEERS_META_KEY, &serde_json::to_string(peers)?)
    }

    /** Aggiunge o aggiorna un nodo peer sulla rete locale LAN salvandone il PIN nel Vault. */
    pub fn upsert_peer(
        &self,
        store: &MemoriaStore,
        input: MeshPeerInput,
    ) -> AtlasResult<Vec<MeshPeerConfig>> {
        let name = input.name.trim().to_string();
        let endpoint = input.endpoint_url.trim().trim_end_matches('/').to_string();
        if name.is_empty() || (!endpoint.starts_with("http://") && !endpoint.starts_with("https://")) {
            return Err(AtlasError::Messaggio(
                "Specifica nome e URL LAN valido (es. http://192.168.1.25:47821).".into(),
            ));
        }

        let mut peers = self.list_peers(store);
        let id = input
            .id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("peer-{}", &uuid::Uuid::new_v4().to_string()[..8]));

        if let Some(pin) = input.pairing_pin.as_deref() {
            let clean = pin.trim();
            if clean.is_empty() {
                let _ = store.delete_secret(&secret_key_for_peer(&id));
            } else {
                if clean.len() < 6 {
                    return Err(AtlasError::Messaggio(
                        "Il PIN ATLAS Mesh deve contenere almeno 6 caratteri.".into(),
                    ));
                }
                store.save_secret(&secret_key_for_peer(&id), clean)?;
            }
        }
        let has_pin = store.get_secret(&secret_key_for_peer(&id)).is_some();

        if let Some(existing) = peers.iter_mut().find(|p| p.id == id) {
            existing.name = name;
            existing.endpoint_url = endpoint;
            existing.has_pin = has_pin;
        } else {
            peers.push(MeshPeerConfig {
                id,
                name,
                endpoint_url: endpoint,
                has_pin,
                last_sync: None,
                last_status: None,
            });
        }
        self.save_peers(store, &peers)?;
        Ok(self.list_peers(store))
    }

    pub fn delete_peer(&self, store: &MemoriaStore, id: &str) -> AtlasResult<Vec<MeshPeerConfig>> {
        let mut peers = self.list_peers(store);
        let target = id.trim();
        peers.retain(|p| p.id != target);
        let _ = store.delete_secret(&secret_key_for_peer(target));
        self.save_peers(store, &peers)?;
        Ok(self.list_peers(store))
    }

    /** Esporta pacchetto incrementale cifrato E2EE (AES-256-GCM) con il PIN locale o fornito. */
    pub fn export_encrypted_packet(
        &self,
        store: &MemoriaStore,
        pin_override: Option<&str>,
    ) -> AtlasResult<String> {
        let pin = pin_override
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.ensure_local_pin(store));
        let passphrase = derive_mesh_passphrase(&pin);
        let exp = store.export_backup(Some(&passphrase), false)?;
        Ok(exp.content)
    }

    /** Decifra ed esegue il merge P2P anti-conflitto di un pacchetto ricevuto via Mesh LAN. */
    pub fn import_encrypted_packet(
        &self,
        store: &MemoriaStore,
        packet: &str,
        pin_override: Option<&str>,
    ) -> AtlasResult<(usize, usize)> {
        let pin = pin_override
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.ensure_local_pin(store));
        let passphrase = derive_mesh_passphrase(&pin);
        let res = store.import_backup(packet, Some(&passphrase), "merge")?;
        Ok((res.facts_imported, res.chats_imported))
    }

    /** Avvia scambio bidirezionale cifrato E2EE verso un nodo peer su `POST /api/mesh/exchange`. */
    pub async fn sync_with_peer(&self, store: &MemoriaStore, peer_id: &str) -> MeshSyncResult {
        let peers = self.list_peers(store);
        let Some(peer) = peers.iter().find(|p| p.id == peer_id.trim()).cloned() else {
            return MeshSyncResult {
                ok: false,
                peer_id: peer_id.to_string(),
                peer_name: String::new(),
                imported_facts: 0,
                imported_chats: 0,
                message: "Peer ATLAS Mesh non trovato.".into(),
            };
        };

        let pin = store
            .get_secret(&secret_key_for_peer(&peer.id))
            .unwrap_or_else(|| self.ensure_local_pin(store));
        let Ok(outgoing_packet) = self.export_encrypted_packet(store, Some(&pin)) else {
            return MeshSyncResult {
                ok: false,
                peer_id: peer.id,
                peer_name: peer.name,
                imported_facts: 0,
                imported_chats: 0,
                message: "Errore cifratura pacchetto Mesh.".into(),
            };
        };

        let exchange_url = format!("{}/api/mesh/exchange", peer.endpoint_url.trim_end_matches('/'));
        let resp = self
            .client
            .post(&exchange_url)
            .json(&json!({ "packet": outgoing_packet }))
            .timeout(Duration::from_secs(10))
            .send()
            .await;

        let mut updated_peers = self.list_peers(store);
        match resp {
            Ok(r) if r.status().is_success() => {
                let body: serde_json::Value = r.json().await.unwrap_or_default();
                let incoming_packet = body
                    .get("packet")
                    .and_then(|p| p.as_str())
                    .unwrap_or("");
                match self.import_encrypted_packet(store, incoming_packet, Some(&pin)) {
                    Ok((imp_facts, imp_chats)) => {
                        let msg = format!(
                            "Sync Mesh P2P con '{}' completata (+{imp_facts} appunti, +{imp_chats} chat).",
                            peer.name
                        );
                        if let Some(p) = updated_peers.iter_mut().find(|p| p.id == peer.id) {
                            p.last_sync = Some(Utc::now().to_rfc3339());
                            p.last_status = Some(msg.clone());
                        }
                        let _ = self.save_peers(store, &updated_peers);
                        let _ = store.set_meta_value(MESH_LAST_MSG_KEY, &msg);
                        MeshSyncResult {
                            ok: true,
                            peer_id: peer.id,
                            peer_name: peer.name,
                            imported_facts: imp_facts,
                            imported_chats: imp_chats,
                            message: msg,
                        }
                    }
                    Err(e) => {
                        let msg = format!("Errore decifratura/PIN peer '{}': {e}", peer.name);
                        if let Some(p) = updated_peers.iter_mut().find(|p| p.id == peer.id) {
                            p.last_status = Some(msg.clone());
                        }
                        let _ = self.save_peers(store, &updated_peers);
                        MeshSyncResult {
                            ok: false,
                            peer_id: peer.id,
                            peer_name: peer.name,
                            imported_facts: 0,
                            imported_chats: 0,
                            message: msg,
                        }
                    }
                }
            }
            Ok(r) => {
                let msg = format!(
                    "Peer '{}' ha risposto HTTP {} (verifica PIN / Mesh LAN).",
                    peer.name,
                    r.status().as_u16()
                );
                if let Some(p) = updated_peers.iter_mut().find(|p| p.id == peer.id) {
                    p.last_status = Some(msg.clone());
                }
                let _ = self.save_peers(store, &updated_peers);
                MeshSyncResult {
                    ok: false,
                    peer_id: peer.id,
                    peer_name: peer.name,
                    imported_facts: 0,
                    imported_chats: 0,
                    message: msg,
                }
            }
            Err(e) => {
                let msg = format!("Nodo peer '{}' non raggiungibile in LAN: {e}", peer.name);
                if let Some(p) = updated_peers.iter_mut().find(|p| p.id == peer.id) {
                    p.last_status = Some(msg.clone());
                }
                let _ = self.save_peers(store, &updated_peers);
                MeshSyncResult {
                    ok: false,
                    peer_id: peer.id,
                    peer_name: peer.name,
                    imported_facts: 0,
                    imported_chats: 0,
                    message: msg,
                }
            }
        }
    }
}

// ============================================================================
// 4. Loader Sicuro Plugin Utente Esterni (`<data_dir>/plugins/*.json`)
// ============================================================================

/// Carica e valida plugin JSON dichiarativi salvati localmente dall'utente.
#[derive(Default)]
pub struct UserPluginLoader;

impl UserPluginLoader {
    pub fn new() -> Self {
        Self
    }

    /** Scansiona `<data_dir>/plugins/` e restituisce tutti i manifest plugin validi. */
    pub fn list_plugins(&self, store: &MemoriaStore) -> Vec<UserPluginManifest> {
        let dir = plugins_dir_for_store(store);
        let _ = fs::create_dir_all(&dir);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Vec::new();
        };

        let mut list = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext != "json" {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_PLUGIN_BYTES {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(parsed) = serde_json::from_str::<UserPluginManifest>(&raw) else {
                continue;
            };
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("plugin.json")
                .to_string();
            if let Ok(valid) = sanitize_manifest(parsed, fname) {
                list.push(valid);
            }
        }
        list.sort_by(|a, b| a.title.cmp(&b.title));
        list
    }

    /** Salva un nuovo plugin dichiarativo validato in `<data_dir>/plugins/<id>.json`. */
    pub fn save_plugin(
        &self,
        store: &MemoriaStore,
        manifest: UserPluginManifest,
    ) -> AtlasResult<Vec<UserPluginManifest>> {
        let slug_preview = sanitize_plugin_id(if manifest.id.trim().is_empty() {
            &manifest.title
        } else {
            &manifest.id
        });
        let fname = format!("{slug_preview}.json");
        let valid = sanitize_manifest(manifest, fname.clone())?;
        let dir = plugins_dir_for_store(store);
        fs::create_dir_all(&dir)?;
        let target = dir.join(fname);
        if target.parent() != Some(dir.as_path()) {
            return Err(AtlasError::Messaggio(
                "Percorso manifest plugin non valido.".into(),
            ));
        }
        fs::write(target, serde_json::to_string_pretty(&valid)?)?;
        Ok(self.list_plugins(store))
    }

    /** Elimina un plugin esterno identificato da `id` rimuovendone il manifest su disco. */
    pub fn delete_plugin(
        &self,
        store: &MemoriaStore,
        id: &str,
    ) -> AtlasResult<Vec<UserPluginManifest>> {
        let slug = sanitize_plugin_id(id);
        let dir = plugins_dir_for_store(store);
        let direct = dir.join(format!("{slug}.json"));
        if direct.exists() {
            let _ = fs::remove_file(&direct);
        } else if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if let Ok(raw) = fs::read_to_string(&p) {
                    if let Ok(m) = serde_json::from_str::<UserPluginManifest>(&raw) {
                        if sanitize_plugin_id(&m.id) == slug {
                            let _ = fs::remove_file(&p);
                        }
                    }
                }
            }
        }
        Ok(self.list_plugins(store))
    }
}

// ============================================================================
// 5. Unit Test ATLAS Mesh & Loader Plugin Utente
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{UserPluginAction, UserPluginField};

    fn test_store() -> MemoriaStore {
        let dir = std::env::temp_dir().join(format!("atlas_mesh_test_{}", uuid::Uuid::new_v4()));
        MemoriaStore::new(&dir)
    }

    #[test]
    fn test_mesh_cifratura_aes256_e_merge_dedup() {
        let store_a = test_store();
        let store_b = test_store();
        let mesh = MeshService::new(Client::new());

        store_a.aggiungi_fatto("Appunto da Desktop A");
        store_b.aggiungi_fatto("Appunto da Tablet B");

        let shared_pin = "847291";
        let packet_a = mesh
            .export_encrypted_packet(&store_a, Some(shared_pin))
            .expect("export a");

        // PIN errato deve essere rifiutato
        assert!(mesh
            .import_encrypted_packet(&store_b, &packet_a, Some("000000"))
            .is_err());

        let (imp_facts, _) = mesh
            .import_encrypted_packet(&store_b, &packet_a, Some(shared_pin))
            .expect("merge a -> b");
        assert_eq!(imp_facts, 1);

        let all_b = store_b.get_memory_payload().fatti;
        assert_eq!(all_b.len(), 2);
        assert!(all_b.iter().any(|f| f.testo.contains("Desktop A")));
        assert!(all_b.iter().any(|f| f.testo.contains("Tablet B")));
    }

    #[test]
    fn test_user_plugin_manifest_save_list_delete() {
        let store = test_store();
        let loader = UserPluginLoader::new();

        // Sicurezza URL javascript: bloccata
        let unsafe_res = loader.save_plugin(
            &store,
            UserPluginManifest {
                id: "bad".into(),
                title: "Unsafe".into(),
                actions: vec![UserPluginAction {
                    label: "Run".into(),
                    kind: "url".into(),
                    template: "javascript:alert(1)".into(),
                }],
                ..Default::default()
            },
        );
        assert!(unsafe_res.is_err());

        let saved = loader
            .save_plugin(
                &store,
                UserPluginManifest {
                    id: "../Quick Note!".into(),
                    title: "Generatore Report".into(),
                    description: "Crea un report rapido in chat".into(),
                    icon_emoji: "📊".into(),
                    version: "1.0.0".into(),
                    fields: vec![UserPluginField {
                        key: "progetto".into(),
                        label: "Progetto".into(),
                        placeholder: "es. Apollo".into(),
                        default_value: "ATLAS".into(),
                    }],
                    actions: vec![UserPluginAction {
                        label: "Genera Report".into(),
                        kind: "prompt".into(),
                        template: "Scrivi report stato per {{progetto}}".into(),
                    }],
                    source_file: String::new(),
                },
            )
            .expect("save ok");

        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, "quick-note");
        assert_eq!(loader.list_plugins(&store).len(), 1);

        let after_del = loader.delete_plugin(&store, "quick-note").expect("del ok");
        assert!(after_del.is_empty());
    }
}
