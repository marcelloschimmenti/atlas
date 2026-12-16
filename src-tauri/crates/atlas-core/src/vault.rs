//! ATLAS Core - Vault Cifrato Segreti & Busta Backup `.atlasbak`
//!
//! Isola le chiavi API (e i futuri token OAuth) dal database principale
//! cifrandole con AES-256-GCM tramite chiave di dispositivo custodita nel
//! portachiavi di sistema (desktop) o in `.atlas_device.key` (mobile/fallback).
//! Gestisce inoltre la cifratura/decifratura portatile dei backup `.atlasbak`
//! con PBKDF2-HMAC-SHA256 + AES-256-GCM compatibile con Node.js `node:crypto`.

use crate::types::{AtlasError, AtlasResult, Impostazioni};
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chrono::Utc;
use pbkdf2::pbkdf2_hmac;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// ============================================================================
// 1. Costanti & Tipi Segreti / Backup
// ============================================================================

pub const BACKUP_KDF_ITERATIONS: u32 = 210_000;
const MIN_BACKUP_PASSPHRASE_LEN: usize = 8;

#[cfg(all(feature = "os-keyring", not(test)))]
const KEYRING_SERVICE: &str = "com.atlas.assistant";
#[cfg(all(feature = "os-keyring", not(test)))]
const KEYRING_ACCOUNT: &str = "atlas-device-master-key";

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct VaultSecrets {
    pub gemini_api_key: String,
    pub groq_api_key: String,
    pub openai_api_key: String,
    pub anthropic_api_key: String,
    // Credenziali OAuth 2.0 (Google + Microsoft)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub google_refresh_token: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub google_client_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub google_client_secret: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub google_email: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub google_token_flow: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub microsoft_client_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub microsoft_refresh_token: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub microsoft_email: String,
    // Passphrase E2EE opzionale per sincronizzazione cloud (solo locale, mai esportata)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cloud_sync_passphrase: String,
    #[serde(skip_serializing_if = "is_false")]
    pub cloud_sync_include_keys: bool,
    // Segreti domotica locali (Home Assistant & Philips Hue Bridge, mai esportati in chiaro)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub home_assistant_token: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hue_api_key: String,
    // Token bot Telegram cifrato localmente nel Vault (Fase 13)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub telegram_bot_token: String,
    // Segreti generici estensibili (token MCP, IMAP/CalDAV, MQTT, Mesh P2P) cifrati nel Vault
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub extra_tokens: std::collections::HashMap<String, String>,
}

impl VaultSecrets {
    /** Estrae le chiavi API presenti nella struct `Impostazioni`. */
    pub fn from_impostazioni(imp: &Impostazioni) -> Self {
        Self {
            gemini_api_key: imp.gemini_api_key.trim().to_string(),
            groq_api_key: imp.groq_api_key.trim().to_string(),
            openai_api_key: imp.openai_api_key.trim().to_string(),
            anthropic_api_key: imp.anthropic_api_key.trim().to_string(),
            ..Self::default()
        }
    }

    /** Applica le chiavi API del vault dentro la struct `Impostazioni` in memoria. */
    pub fn apply_to_impostazioni(&self, imp: &mut Impostazioni) {
        imp.gemini_api_key = self.gemini_api_key.trim().to_string();
        imp.groq_api_key = self.groq_api_key.trim().to_string();
        imp.openai_api_key = self.openai_api_key.trim().to_string();
        imp.anthropic_api_key = self.anthropic_api_key.trim().to_string();
    }

    /** Conta quante chiavi provider AI sono configurate nel vault. */
    pub fn count_configured_keys(&self) -> usize {
        [
            &self.gemini_api_key,
            &self.groq_api_key,
            &self.openai_api_key,
            &self.anthropic_api_key,
        ]
        .iter()
        .filter(|k| {
            let t = k.trim();
            !t.is_empty() && !t.starts_with("INCOLLA_QUI")
        })
        .count()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct VaultCipherFile {
    version: u32,
    alg: String,
    nonce_b64: String,
    ciphertext_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEnvelope {
    pub format: String,
    pub version: u32,
    pub created_at: String,
    pub encrypted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kdf: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iterations: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub salt_b64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce_b64: Option<String>,
    pub includes_keys: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ciphertext_b64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
}

// ============================================================================
// 2. Helper Crittografici & File Atomici
// ============================================================================

fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> AtlasResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    if fs::rename(&tmp, path).is_err() {
        fs::write(path, bytes)?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

fn set_private_file_permissions(_path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(_path, fs::Permissions::from_mode(0o600));
    }
}

fn generate_random_key_32() -> [u8; 32] {
    let mut key = [0u8; 32];
    OsRng.fill_bytes(&mut key);
    key
}

fn encrypt_aes_gcm(key: &[u8; 32], plaintext: &[u8]) -> AtlasResult<(String, String)> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| AtlasError::Messaggio(format!("Errore inizializzazione cifrario: {e}")))?;
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|_| AtlasError::Messaggio("Errore durante la cifratura AES-256-GCM.".to_string()))?;
    Ok((B64.encode(nonce_bytes), B64.encode(ciphertext)))
}

fn decrypt_aes_gcm(key: &[u8; 32], nonce_b64: &str, ciphertext_b64: &str) -> AtlasResult<Vec<u8>> {
    let nonce_bytes = B64
        .decode(nonce_b64.trim())
        .map_err(|_| AtlasError::Messaggio("Nonce cifratura non valido.".to_string()))?;
    if nonce_bytes.len() != 12 {
        return Err(AtlasError::Messaggio("Lunghezza nonce AES-GCM non valida.".to_string()));
    }
    let ciphertext = B64
        .decode(ciphertext_b64.trim())
        .map_err(|_| AtlasError::Messaggio("Dati cifrati non validi.".to_string()))?;
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| AtlasError::Messaggio(format!("Errore inizializzazione cifrario: {e}")))?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    cipher
        .decrypt(nonce, ciphertext.as_ref())
        .map_err(|_| AtlasError::Messaggio("Decifratura fallita: passphrase errata o file corrotto.".to_string()))
}

// ============================================================================
// 3. Gestore Vault Segreti di Dispositivo (`SecretVault`)
// ============================================================================

pub struct SecretVault {
    vault_path: PathBuf,
    device_key_path: PathBuf,
    use_os_keyring: bool,
    keyring_active: Mutex<bool>,
}

impl SecretVault {
    /** Crea un nuovo gestore vault nella directory dati dell'applicazione. */
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        let dir = data_dir.as_ref();
        let _ = fs::create_dir_all(dir);
        Self {
            vault_path: dir.join("vault.enc"),
            device_key_path: dir.join(".atlas_device.key"),
            use_os_keyring: cfg!(all(feature = "os-keyring", not(test))),
            keyring_active: Mutex::new(false),
        }
    }

    /** Restituisce il percorso su disco del vault cifrato `vault.enc`. */
    pub fn vault_path(&self) -> &Path {
        &self.vault_path
    }

    /** Restituisce il percorso del file chiave di dispositivo `.atlas_device.key`. */
    pub fn device_key_path(&self) -> &Path {
        &self.device_key_path
    }

    /** Indica se il file `vault.enc` è già stato creato su disco. */
    pub fn exists(&self) -> bool {
        self.vault_path.exists()
    }

    /** Descrive il backend attivo per la custodia della chiave master di dispositivo. */
    pub fn backend_label(&self) -> String {
        let active = self
            .keyring_active
            .lock()
            .map(|g| *g)
            .unwrap_or(false);
        if active {
            "Portachiavi OS + Vault AES-256-GCM".to_string()
        } else {
            "Vault locale cifrato AES-256-GCM".to_string()
        }
    }

    fn set_keyring_active(&self, val: bool) {
        if let Ok(mut g) = self.keyring_active.lock() {
            *g = val;
        }
    }

    fn read_existing_file_device_key(&self) -> Option<[u8; 32]> {
        if !self.device_key_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&self.device_key_path).ok()?;
        let bytes = B64.decode(raw.trim()).ok()?;
        if bytes.len() != 32 {
            return None;
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&bytes);
        Some(key)
    }

    fn ensure_device_key_file(&self, key: &[u8; 32]) {
        if self.read_existing_file_device_key().as_ref() == Some(key) {
            return;
        }
        let encoded = B64.encode(key);
        if write_atomic_bytes(&self.device_key_path, encoded.as_bytes()).is_ok() {
            set_private_file_permissions(&self.device_key_path);
        }
    }

    fn load_file_device_key(&self) -> AtlasResult<[u8; 32]> {
        if let Some(key) = self.read_existing_file_device_key() {
            return Ok(key);
        }
        let key = generate_random_key_32();
        let encoded = B64.encode(key);
        write_atomic_bytes(&self.device_key_path, encoded.as_bytes())?;
        set_private_file_permissions(&self.device_key_path);
        Ok(key)
    }

    #[cfg(all(feature = "os-keyring", not(test)))]
    fn try_os_keyring_key(&self) -> Option<[u8; 32]> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT).ok()?;
        match entry.get_password() {
            Ok(existing) => {
                if let Ok(bytes) = B64.decode(existing.trim()) {
                    if bytes.len() == 32 {
                        let mut key = [0u8; 32];
                        key.copy_from_slice(&bytes);
                        return Some(key);
                    }
                }
                None
            }
            Err(keyring::Error::NoEntry) => {
                // Se esiste gia' una chiave locale precedente la migra nel portachiavi OS
                let key = if self.device_key_path.exists() {
                    self.load_file_device_key().ok()?
                } else {
                    generate_random_key_32()
                };
                if entry.set_password(&B64.encode(key)).is_ok() {
                    Some(key)
                } else {
                    None
                }
            }
            Err(_) => None,
        }
    }

    #[cfg(not(all(feature = "os-keyring", not(test))))]
    fn try_os_keyring_key(&self) -> Option<[u8; 32]> {
        None
    }

    #[cfg(all(feature = "os-keyring", not(test)))]
    fn sync_os_keyring_key(&self, key: &[u8; 32]) {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT) {
            let _ = entry.set_password(&B64.encode(key));
        }
    }

    #[cfg(not(all(feature = "os-keyring", not(test))))]
    fn sync_os_keyring_key(&self, _key: &[u8; 32]) {}

    fn load_or_create_device_key(&self) -> AtlasResult<[u8; 32]> {
        if self.use_os_keyring {
            if let Some(key) = self.try_os_keyring_key() {
                // Mantiene allineata la chiave su file per condivisione sicura con Express locale
                self.ensure_device_key_file(&key);
                self.set_keyring_active(true);
                return Ok(key);
            }
        }
        self.set_keyring_active(false);
        self.load_file_device_key()
    }

    /** Carica e decifra i segreti dal vault locale (restituisce valori vuoti se assente). */
    pub fn load_secrets(&self) -> VaultSecrets {
        let Ok(key) = self.load_or_create_device_key() else {
            return VaultSecrets::default();
        };
        if !self.vault_path.exists() {
            return VaultSecrets::default();
        }
        let Ok(raw) = fs::read_to_string(&self.vault_path) else {
            return VaultSecrets::default();
        };
        let Ok(file) = serde_json::from_str::<VaultCipherFile>(&raw) else {
            return VaultSecrets::default();
        };
        if let Ok(plain) = decrypt_aes_gcm(&key, &file.nonce_b64, &file.ciphertext_b64) {
            if let Ok(secrets) = serde_json::from_slice::<VaultSecrets>(&plain) {
                return secrets;
            }
        }
        // Fallback: se Express locale ha cifrato con `.atlas_device.key`, riallinea il portachiavi OS
        if let Some(file_key) = self.read_existing_file_device_key() {
            if file_key != key {
                if let Ok(plain) = decrypt_aes_gcm(&file_key, &file.nonce_b64, &file.ciphertext_b64) {
                    if let Ok(secrets) = serde_json::from_slice::<VaultSecrets>(&plain) {
                        if self.use_os_keyring {
                            self.sync_os_keyring_key(&file_key);
                        }
                        return secrets;
                    }
                }
            }
        }
        VaultSecrets::default()
    }

    /** Cifra e salva su disco in modo atomico i segreti dell'utente. */
    pub fn save_secrets(&self, secrets: &VaultSecrets) -> AtlasResult<()> {
        let key = self.load_or_create_device_key()?;
        let json_bytes = serde_json::to_vec(secrets)?;
        let (nonce_b64, ciphertext_b64) = encrypt_aes_gcm(&key, &json_bytes)?;
        let wrapper = VaultCipherFile {
            version: 1,
            alg: "aes-256-gcm".to_string(),
            nonce_b64,
            ciphertext_b64,
        };
        let serialized = serde_json::to_vec_pretty(&wrapper)?;
        write_atomic_bytes(&self.vault_path, &serialized)?;
        set_private_file_permissions(&self.vault_path);
        Ok(())
    }
}

// ============================================================================
// 4. Busta Backup Portatile `.atlasbak` (PBKDF2 + AES-256-GCM)
// ============================================================================

/** Sigilla un payload JSON in un file `.atlasbak` (cifrato se fornita la passphrase). */
pub fn seal_backup_payload(
    payload: &Value,
    passphrase: Option<&str>,
    include_keys: bool,
) -> AtlasResult<String> {
    let pass = passphrase.map(str::trim).unwrap_or("");
    if include_keys && pass.chars().count() < MIN_BACKUP_PASSPHRASE_LEN {
        return Err(AtlasError::Messaggio(format!(
            "Per includere le chiavi API è obbligatoria una passphrase di almeno {MIN_BACKUP_PASSPHRASE_LEN} caratteri."
        )));
    }
    if !pass.is_empty() && pass.chars().count() < MIN_BACKUP_PASSPHRASE_LEN {
        return Err(AtlasError::Messaggio(format!(
            "La passphrase deve contenere almeno {MIN_BACKUP_PASSPHRASE_LEN} caratteri."
        )));
    }

    let created_at = Utc::now().to_rfc3339();
    let envelope = if !pass.is_empty() {
        let mut salt = [0u8; 16];
        OsRng.fill_bytes(&mut salt);
        let mut derived_key = [0u8; 32];
        pbkdf2_hmac::<Sha256>(pass.as_bytes(), &salt, BACKUP_KDF_ITERATIONS, &mut derived_key);
        let plain_bytes = serde_json::to_vec(payload)?;
        let (nonce_b64, ciphertext_b64) = encrypt_aes_gcm(&derived_key, &plain_bytes)?;
        BackupEnvelope {
            format: "atlas-backup".to_string(),
            version: 1,
            created_at,
            encrypted: true,
            kdf: Some("pbkdf2-sha256".to_string()),
            iterations: Some(BACKUP_KDF_ITERATIONS),
            salt_b64: Some(B64.encode(salt)),
            nonce_b64: Some(nonce_b64),
            includes_keys: include_keys,
            ciphertext_b64: Some(ciphertext_b64),
            payload: None,
        }
    } else {
        BackupEnvelope {
            format: "atlas-backup".to_string(),
            version: 1,
            created_at,
            encrypted: false,
            kdf: None,
            iterations: None,
            salt_b64: None,
            nonce_b64: None,
            includes_keys: false,
            ciphertext_b64: None,
            payload: Some(payload.clone()),
        }
    };

    Ok(serde_json::to_string_pretty(&envelope)?)
}

/** Apre e verifica una busta `.atlasbak` (o JSON legacy), decifrando se cifrata. */
pub fn open_backup_payload(
    raw_json: &str,
    passphrase: Option<&str>,
) -> AtlasResult<(Value, bool)> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return Err(AtlasError::Messaggio("Il file di backup è vuoto.".to_string()));
    }
    let raw_val: Value = serde_json::from_str(trimmed)
        .map_err(|_| AtlasError::Messaggio("Il file selezionato non è un backup JSON/.atlasbak valido.".to_string()))?;

    let is_envelope = raw_val.get("format").and_then(|v| v.as_str()) == Some("atlas-backup");
    if !is_envelope {
        // Retrocompatibilita' con eventuali export JSON diretti di memoria_atlas.json
        if raw_val.get("fatti").is_some()
            || raw_val.get("chat_salvate").is_some()
            || raw_val.get("impostazioni").is_some()
        {
            return Ok((raw_val, false));
        }
        return Err(AtlasError::Messaggio("Formato backup non riconosciuto.".to_string()));
    }

    let env: BackupEnvelope = serde_json::from_value(raw_val)?;
    if !env.encrypted {
        let payload = env.payload.ok_or_else(|| {
            AtlasError::Messaggio("Payload mancante nel file di backup.".to_string())
        })?;
        return Ok((payload, false));
    }

    let pass = passphrase.map(str::trim).unwrap_or("");
    if pass.is_empty() {
        return Err(AtlasError::Messaggio(
            "Questo backup è cifrato: inserisci la passphrase per ripristinarlo.".to_string(),
        ));
    }

    let salt_b64 = env
        .salt_b64
        .as_deref()
        .ok_or_else(|| AtlasError::Messaggio("Salt mancante nel backup cifrato.".to_string()))?;
    let nonce_b64 = env
        .nonce_b64
        .as_deref()
        .ok_or_else(|| AtlasError::Messaggio("Nonce mancante nel backup cifrato.".to_string()))?;
    let ciphertext_b64 = env
        .ciphertext_b64
        .as_deref()
        .ok_or_else(|| AtlasError::Messaggio("Contenuto cifrato mancante nel backup.".to_string()))?;

    let salt = B64
        .decode(salt_b64.trim())
        .map_err(|_| AtlasError::Messaggio("Salt non valido nel backup.".to_string()))?;
    let iterations = env.iterations.unwrap_or(BACKUP_KDF_ITERATIONS).clamp(10_000, 2_000_000);
    let mut derived_key = [0u8; 32];
    pbkdf2_hmac::<Sha256>(pass.as_bytes(), &salt, iterations, &mut derived_key);

    let plain_bytes = decrypt_aes_gcm(&derived_key, nonce_b64, ciphertext_b64)?;
    let payload: Value = serde_json::from_slice(&plain_bytes).map_err(|_| {
        AtlasError::Messaggio("Passphrase errata o contenuto backup danneggiato.".to_string())
    })?;

    Ok((payload, env.includes_keys))
}

// ============================================================================
// 5. Unit Test Vault & Backup Cifrato
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use uuid::Uuid;

    fn temp_vault_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_vault_test_{}", Uuid::new_v4()))
    }

    #[test]
    fn test_vault_roundtrip_e_cifratura() {
        let dir = temp_vault_dir();
        let vault = SecretVault::new(&dir);

        let secrets = VaultSecrets {
            gemini_api_key: "AIzaSecretVaultTest999".to_string(),
            groq_api_key: "gsk_SecretVaultTest111".to_string(),
            openai_api_key: String::new(),
            anthropic_api_key: "sk-ant-SecretTest".to_string(),
            ..VaultSecrets::default()
        };
        vault.save_secrets(&secrets).expect("salvataggio vault riuscito");
        assert!(vault.exists());

        // Verifica che vault.enc non contenga i segreti in chiaro
        let raw_cipher = fs::read_to_string(vault.vault_path()).expect("legge vault.enc");
        assert!(!raw_cipher.contains("AIzaSecretVaultTest999"));
        assert!(!raw_cipher.contains("gsk_SecretVaultTest111"));

        let vault2 = SecretVault::new(&dir);
        let loaded = vault2.load_secrets();
        assert_eq!(loaded, secrets);
        assert_eq!(loaded.count_configured_keys(), 3);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_backup_cifrato_roundtrip_e_passphrase_errata() {
        let payload = json!({
            "fatti": [{ "id": 1, "data": "04/12/2026", "testo": "Nota riservata" }],
            "chiavi": { "gemini_api_key": "AIzaBackupSecret" }
        });

        let sealed = seal_backup_payload(&payload, Some("PassphraseSicura123"), true)
            .expect("cifratura backup riuscita");
        assert!(!sealed.contains("Nota riservata"));
        assert!(!sealed.contains("AIzaBackupSecret"));

        let (opened, includes_keys) =
            open_backup_payload(&sealed, Some("PassphraseSicura123")).expect("apertura backup riuscita");
        assert!(includes_keys);
        assert_eq!(opened["chiavi"]["gemini_api_key"], "AIzaBackupSecret");

        // Passphrase errata o assente deve fallire
        assert!(open_backup_payload(&sealed, Some("Sbagliata999")).is_err());
        assert!(open_backup_payload(&sealed, None).is_err());
    }

    #[test]
    fn test_backup_rifiuta_chiavi_senza_passphrase() {
        let payload = json!({ "fatti": [] });
        assert!(seal_backup_payload(&payload, None, true).is_err());
        assert!(seal_backup_payload(&payload, Some("corta"), true).is_err());

        // Senza chiavi e senza passphrase funziona (backup solo dati in chiaro)
        let plain = seal_backup_payload(&payload, None, false).expect("backup non cifrato ok");
        let (opened, includes_keys) =
            open_backup_payload(&plain, None).expect("apertura backup non cifrato ok");
        assert!(!includes_keys);
        assert_eq!(opened["fatti"], json!([]));
    }

    #[test]
    fn test_vault_chiave_file_condivisa() {
        let dir = temp_vault_dir();
        let vault1 = SecretVault::new(&dir);
        let secrets = VaultSecrets {
            gemini_api_key: "AIzaSharedVaultKey".to_string(),
            ..VaultSecrets::default()
        };
        vault1.save_secrets(&secrets).expect("save vault1 ok");
        assert!(vault1.device_key_path().exists());

        let vault2 = SecretVault::new(&dir);
        let loaded = vault2.load_secrets();
        assert_eq!(loaded.gemini_api_key, "AIzaSharedVaultKey");

        let _ = fs::remove_dir_all(&dir);
    }
}
