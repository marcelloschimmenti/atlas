//! ATLAS Core — Vault Cifrato Segreti & Busta Backup `.atlasbak`
//!
//! ## Ruolo del modulo
//! Questo modulo costituisce il perimetro crittografico di ATLAS Core: separa in
//! modo netto tutti i segreti sensibili (chiavi API dei provider AI, credenziali
//! OAuth 2.0 Google/Microsoft, passphrase cloud E2EE, token domotici e bot
//! Telegram) dal database SQLite principale (`atlas.db`), impedendo che finiscano
//! mai in chiaro in tabelle, indici FTS5 o export non cifrati.
//!
//! ## Architettura e flusso dati
//! 1. **Vault di dispositivo (`vault.enc`)**:
//!    - Una chiave master casuale a 256 bit (`[u8; 32]`) viene generata con
//!      `OsRng` (CSPRNG del sistema operativo).
//!    - Su desktop con feature `os-keyring` abilitata (esclusi i test unitari),
//!      la chiave viene custodita nel portachiavi nativo OS (Credential Manager,
//!      Keychain, Secret Service) e riallineata su `.atlas_device.key` per
//!      consentire la condivisione sicura con il processo Express locale.
//!    - Su mobile o in assenza del keyring OS, la chiave risiede in
//!      `.atlas_device.key` con permessi Unix `0o600` (sola lettura/scrittura
//!      per il proprietario).
//!    - I segreti serializzati in JSON vengono cifrati con **AES-256-GCM** e
//!      nonce casuale da 96 bit (12 byte) unico per ogni scrittura atomica.
//! 2. **Busta di backup portatile (`.atlasbak`)**:
//!    - Il formato `atlas-backup` v1 racchiude il payload JSON in chiaro
//!      (solo quando `include_keys == false` e non viene fornita passphrase)
//!      oppure cifrato con **PBKDF2-HMAC-SHA256** (210.000 iterazioni, salt
//!      casuale da 16 byte) + **AES-256-GCM** (nonce casuale da 12 byte).
//!    - I parametri (algoritmo, iterazioni, salt, nonce, ciphertext in Base64
//!      standard) sono pienamente interoperabili con `node:crypto`.
//!
//! ## Componenti principali
//! - `VaultSecrets`: struttura tipizzata dei segreti locali e mappa `extra_tokens`.
//! - `BackupEnvelope`: busta JSON versionata per export/import `.atlasbak`.
//! - `SecretVault`: gestore thread-safe del vault locale con scrittura atomica.
//! - `seal_backup_payload` / `open_backup_payload`: cifratura e decifratura
//!   portatile dei backup con retrocompatibilità verso il vecchio JSON diretto.
//!
//! ## Dipendenze rilevanti
//! - `aes-gcm` (cifratura autenticata AEAD AES-256-GCM).
//! - `pbkdf2` + `sha2` (derivazione chiave PBKDF2-HMAC-SHA256).
//! - `rand::rngs::OsRng` (entropia crittografica del sistema operativo).
//! - `keyring` (opzionale, dietro feature `os-keyring`).
//!
//! ## Vincoli di sicurezza e piattaforma
//! - Le chiavi API non possono mai essere incluse in un `.atlasbak` senza una
//!   passphrase di almeno 8 caratteri.
//! - La passphrase cloud E2EE (`cloud_sync_passphrase`) resta esclusivamente
//!   nel vault locale e non viene mai esportata nel cloud.
//! - Scritture atomiche tramite file `.tmp` + `rename` per evitare corruzioni in
//!   caso di arresto improvviso o crash di processo.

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

/// Numero predefinito di iterazioni PBKDF2-HMAC-SHA256 per la derivazione della
/// chiave dei backup `.atlasbak` (allineato alle raccomandazioni OWASP 2023+ e
/// compatibile con l'implementazione Node.js `node:crypto`).
pub const BACKUP_KDF_ITERATIONS: u32 = 210_000;
/// Lunghezza minima (in caratteri Unicode) richiesta per ogni passphrase E2EE
/// usata per cifrare i backup `.atlasbak` o per includervi le chiavi API.
const MIN_BACKUP_PASSPHRASE_LEN: usize = 8;

/// Nome del servizio registrato nel portachiavi nativo del sistema operativo.
#[cfg(all(feature = "os-keyring", not(test)))]
const KEYRING_SERVICE: &str = "com.atlas.assistant";
/// Nome dell'account/voce che custodisce la chiave master AES-256 del dispositivo.
#[cfg(all(feature = "os-keyring", not(test)))]
const KEYRING_ACCOUNT: &str = "atlas-device-master-key";

/// Helper per `serde(skip_serializing_if)` che omette i booleani impostati a `false`,
/// mantenendo il JSON decifrato del vault più compatto e leggibile.
fn is_false(b: &bool) -> bool {
    !*b
}

/// Insieme completo dei segreti applicativi custoditi esclusivamente dentro `vault.enc`.
///
/// L'attributo `#[serde(default)]` garantisce retrocompatibilità automatica quando
/// vengono introdotti nuovi campi segreti su vault esistenti creati da versioni precedenti.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct VaultSecrets {
    /// Chiave API Google Gemini (usata per LLM e Gemini TTS).
    pub gemini_api_key: String,
    /// Chiave API Groq (provider LLM veloce e Whisper).
    pub groq_api_key: String,
    /// Chiave API OpenAI.
    pub openai_api_key: String,
    /// Chiave API Anthropic (Claude).
    pub anthropic_api_key: String,
    // Credenziali OAuth 2.0 (Google + Microsoft) custodite cifrate nel vault locale
    /// Refresh token OAuth 2.0 Google per rinnovare gli access token senza nuovo login.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub google_refresh_token: String,
    /// Client ID Google BYO opzionale (se vuoto si usano le credenziali built-in).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub google_client_id: String,
    /// Client Secret Google BYO opzionale (associato a `google_client_id`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub google_client_secret: String,
    /// Indirizzo email dell'account Google collegato (solo a scopo informativo in UI).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub google_email: String,
    /// Tipo di flusso OAuth usato per ottenere il token Google (`"pkce"` o `"device"`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub google_token_flow: String,
    /// Application (Client) ID Microsoft Entra BYO opzionale (public client PKCE).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub microsoft_client_id: String,
    /// Refresh token OAuth 2.0 Microsoft Graph (con rotazione automatica gestita in sync).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub microsoft_refresh_token: String,
    /// Indirizzo email / UPN dell'account Microsoft collegato.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub microsoft_email: String,
    // Passphrase E2EE opzionale per sincronizzazione cloud (solo locale, mai esportata)
    /// Passphrase salvata dall'utente per l'auto-sync E2EE senza reinserimento manuale.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cloud_sync_passphrase: String,
    /// Preferenza locale che autorizza l'inclusione delle chiavi API negli snapshot auto-sync.
    #[serde(skip_serializing_if = "is_false")]
    pub cloud_sync_include_keys: bool,
    // Segreti domotica locali (Home Assistant & Philips Hue Bridge, mai esportati in chiaro)
    /// Long-lived access token per l'istanza locale di Home Assistant.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub home_assistant_token: String,
    /// Username / chiave API del Bridge Philips Hue locale.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hue_api_key: String,
    // Token bot Telegram cifrato localmente nel Vault (Fase 13)
    /// Token HTTP API rilasciato da BotFather per l'integrazione Telegram.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub telegram_bot_token: String,
    // Segreti generici estensibili (token MCP, IMAP/CalDAV, MQTT, Mesh P2P) cifrati nel Vault
    /// Dizionario chiave-valore estensibile per segreti di moduli futuri o plugin locali.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub extra_tokens: std::collections::HashMap<String, String>,
}

/// Restituisce `true` se una chiave di `extra_tokens` appartiene ai segreti AI extra sincronizzabili
/// (`openrouter_api_key`, `mistral_api_key`, `github_models_api_key` PAT), escludendo sempre
/// token di pairing o segreti strettamente locali al dispositivo.
///
/// - **Parametri**: `key` — nome della chiave dentro `VaultSecrets.extra_tokens`.
/// - **Ritorno**: `true` solo per chiavi presenti nell'allowlist esplicita AI extra.
pub fn is_syncable_extra_ai_token(key: &str) -> bool {
    matches!(
        key,
        "openrouter_api_key" | "mistral_api_key" | "github_models_api_key"
    )
}

/// Restituisce `true` se una chiave di `extra_tokens` appartiene ai segreti domotici sincronizzabili
/// (`smarthome_conn:*` — inclusi PAT LG ThinQ/SmartThings e Client Secret BTicino/Tuya/EZVIZ — e `mqtt_password`).
///
/// - **Parametri**: `key` — nome della chiave dentro `VaultSecrets.extra_tokens`.
/// - **Ritorno**: `true` solo per prefisso `smarthome_conn:` o chiave esatta `mqtt_password`.
pub fn is_syncable_smarthome_token(key: &str) -> bool {
    key.starts_with("smarthome_conn:") || key == "mqtt_password"
}

/// Restituisce `true` se una chiave di `extra_tokens` può essere inclusa nei backup E2EE (`include_keys == true`).
///
/// Combina le allowlist domotica e AI extra garantendo che nessun segreto locale (es. `mesh_pin:*`)
/// venga mai esportato verso Google Drive, OneDrive o archivi `.atlasbak`.
pub fn is_syncable_extra_token(key: &str) -> bool {
    is_syncable_smarthome_token(key) || is_syncable_extra_ai_token(key)
}

impl VaultSecrets {
    /// Estrae e ripulisce (`trim`) le sole chiavi API AI presenti nella struct `Impostazioni`.
    ///
    /// - **Parametri**: `imp` — impostazioni correnti dell'applicazione in memoria.
    /// - **Ritorno**: nuova istanza `VaultSecrets` con i campi OAuth/domotica/extra vuoti.
    /// - **Nota di sicurezza**: va usata solo per leggere chiavi AI o in combinazione con un
    ///   caricamento preventivo del vault, per evitare di azzerare i token OAuth esistenti.
    pub fn from_impostazioni(imp: &Impostazioni) -> Self {
        Self {
            gemini_api_key: imp.gemini_api_key.trim().to_string(),
            groq_api_key: imp.groq_api_key.trim().to_string(),
            openai_api_key: imp.openai_api_key.trim().to_string(),
            anthropic_api_key: imp.anthropic_api_key.trim().to_string(),
            ..Self::default()
        }
    }

    /// Sovrascrive in memoria le chiavi API AI dentro `Impostazioni` attingendo dal vault.
    ///
    /// - **Parametri**: `imp` — impostazioni caricate da SQLite (sanitizzate e prive di chiavi).
    /// - **Effetti collaterali**: muta i quattro campi `*_api_key` di `imp` in-place.
    pub fn apply_to_impostazioni(&self, imp: &mut Impostazioni) {
        imp.gemini_api_key = self.gemini_api_key.trim().to_string();
        imp.groq_api_key = self.groq_api_key.trim().to_string();
        imp.openai_api_key = self.openai_api_key.trim().to_string();
        imp.anthropic_api_key = self.anthropic_api_key.trim().to_string();
    }

    /// Conta quante chiavi API dei provider AI risultano effettivamente configurate.
    ///
    /// - **Ritorno**: intero tra `0` e `4`; esclude stringhe vuote, composti da soli spazi
    ///   o uguali ai segnaposto di esempio che iniziano con `"INCOLLA_QUI"`.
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

    /// Conta tutti i segreti sincronizzabili nei backup E2EE (`include_keys == true`):
    /// 4 chiavi AI principali, hub HA/Hue, credenziali OAuth BYO (Client ID/Secret, mai refresh token),
    /// chiavi AI extra (OpenRouter/Mistral/GitHub Models PAT) e token connettori domotica/MQTT.
    pub fn count_syncable_secrets(&self) -> usize {
        let mut count = self.count_configured_keys();
        for v in [
            &self.home_assistant_token,
            &self.hue_api_key,
            &self.google_client_id,
            &self.google_client_secret,
            &self.microsoft_client_id,
        ] {
            if !v.trim().is_empty() {
                count += 1;
            }
        }
        count
            + self
                .extra_tokens
                .iter()
                .filter(|(k, v)| is_syncable_extra_token(k) && !v.trim().is_empty())
                .count()
    }
}

/// Rappresentazione serializzata su disco del file cifrato `vault.enc`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct VaultCipherFile {
    /// Versione del formato del vault (attualmente `1`).
    version: u32,
    /// Identificativo dell'algoritmo AEAD utilizzato (`"aes-256-gcm"`).
    alg: String,
    /// Nonce/IV casuale da 12 byte codificato in Base64 standard.
    nonce_b64: String,
    /// Ciphertext comprensivo del tag di autenticazione GCM (16 byte finali), in Base64.
    ciphertext_b64: String,
}

/// Busta JSON portatile per i file di backup e sincronizzazione cloud `.atlasbak`.
///
/// Quando `encrypted == true` i campi `kdf`, `iterations`, `salt_b64`, `nonce_b64` e
/// `ciphertext_b64` sono popolati mentre `payload` è omesso. Quando `encrypted == false`
/// il payload viene inserito direttamente in chiaro in `payload` e `includes_keys` è sempre `false`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEnvelope {
    /// Identificativo fisso del formato (`"atlas-backup"`).
    pub format: String,
    /// Versione dello schema della busta (attualmente `1`).
    pub version: u32,
    /// Timestamp di creazione in formato UTC RFC 3339.
    pub created_at: String,
    /// Indica se il contenuto è protetto da cifratura E2EE (`PBKDF2 + AES-256-GCM`).
    pub encrypted: bool,
    /// Nome della funzione di derivazione chiave (es. `"pbkdf2-sha256"`), se cifrato.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kdf: Option<String>,
    /// Numero di iterazioni PBKDF2 usate per derivare la chiave da 256 bit, se cifrato.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iterations: Option<u32>,
    /// Salt casuale da 16 byte codificato in Base64 standard, se cifrato.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub salt_b64: Option<String>,
    /// Nonce AES-256-GCM da 12 byte codificato in Base64 standard, se cifrato.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce_b64: Option<String>,
    /// Segnala se il payload sigillato contiene anche le chiavi API dei provider AI.
    pub includes_keys: bool,
    /// Contenuto JSON cifrato con tag GCM finale in Base64 standard, se cifrato.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ciphertext_b64: Option<String>,
    /// Contenuto JSON in chiaro (presente esclusivamente per backup non cifrati).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
}

// ============================================================================
// 2. Helper Crittografici & File Atomici
// ============================================================================

/// Scrive `bytes` su `path` in modo pseudo-atomico per prevenire file troncati o corrotti.
///
/// Scrive prima in un file adiacente `.tmp` e poi esegue `fs::rename`, operazione atomica
/// sui filesystem POSIX e generalmente sicura su NTFS. Su Windows, qualora la sostituzione
/// diretta di un file esistente fallisca per lock momentanei, ricorre a una scrittura diretta
/// seguita dalla rimozione del temporaneo.
///
/// - **Effetti collaterali**: crea le directory padre mancanti e scrive sul filesystem.
fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> AtlasResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    // Tentativo primario atomico; fallback compatibile con eventuali lock Windows.
    if fs::rename(&tmp, path).is_err() {
        fs::write(path, bytes)?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

/// Restringe i permessi di un file sensibile a `0o600` (solo proprietario) su piattaforme Unix.
///
/// Su Windows questa funzione è intenzionalmente un no-op perché l'isolamento è demandato
/// alle ACL della cartella dati utente (`%APPDATA%` / `%LOCALAPPDATA%`).
fn set_private_file_permissions(_path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(_path, fs::Permissions::from_mode(0o600));
    }
}

/// Genera una chiave crittografica simmetrica casuale da 256 bit (32 byte) tramite `OsRng`.
fn generate_random_key_32() -> [u8; 32] {
    let mut key = [0u8; 32];
    OsRng.fill_bytes(&mut key);
    key
}

/// Cifra un buffer in chiaro con AES-256-GCM generando un nonce casuale unico da 96 bit.
///
/// - **Parametri**:
///   - `key`: chiave simmetrica a 256 bit (32 byte).
///   - `plaintext`: byte da cifrare e autenticare.
/// - **Ritorno**: tupla `(nonce_b64, ciphertext_b64)` in Base64 standard; il ciphertext
///   include il tag di autenticazione GCM da 16 byte in coda (standard `aes-gcm` / WebCrypto).
/// - **Errori**: restituisce `AtlasError::Messaggio` in caso di chiave o cifratura non valida.
fn encrypt_aes_gcm(key: &[u8; 32], plaintext: &[u8]) -> AtlasResult<(String, String)> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| AtlasError::Messaggio(format!("Errore inizializzazione cifrario: {e}")))?;
    // Nonce da 12 byte (96 bit) mai riutilizzato con la stessa chiave per garantire sicurezza GCM.
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|_| AtlasError::Messaggio("Errore durante la cifratura AES-256-GCM.".to_string()))?;
    Ok((B64.encode(nonce_bytes), B64.encode(ciphertext)))
}

/// Decifra e verifica l'autenticità di un payload cifrato con AES-256-GCM.
///
/// - **Parametri**:
///   - `key`: chiave simmetrica da 256 bit attesa.
///   - `nonce_b64`: nonce da 12 byte codificato in Base64 standard.
///   - `ciphertext_b64`: ciphertext comprensivo del tag GCM finale in Base64 standard.
/// - **Ritorno**: byte decifrati solo se la verifica del tag GCM ha successo.
/// - **Errori**: rifiuta Base64 malformato, nonce di lunghezza diversa da 12 byte o tag errato
///   (chiave/passphrase sbagliata oppure alterazione dei byte cifrati).
fn decrypt_aes_gcm(key: &[u8; 32], nonce_b64: &str, ciphertext_b64: &str) -> AtlasResult<Vec<u8>> {
    let nonce_bytes = B64
        .decode(nonce_b64.trim())
        .map_err(|_| AtlasError::Messaggio("Nonce cifratura non valido.".to_string()))?;
    // Controllo esplicito della dimensione del nonce richiesto da GCM standard (96 bit).
    if nonce_bytes.len() != 12 {
        return Err(AtlasError::Messaggio("Lunghezza nonce AES-GCM non valida.".to_string()));
    }
    let ciphertext = B64
        .decode(ciphertext_b64.trim())
        .map_err(|_| AtlasError::Messaggio("Dati cifrati non validi.".to_string()))?;
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| AtlasError::Messaggio(format!("Errore inizializzazione cifrario: {e}")))?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    // La decifratura AEAD verifica simultaneamente integrità e autenticità tramite il tag.
    cipher
        .decrypt(nonce, ciphertext.as_ref())
        .map_err(|_| AtlasError::Messaggio("Decifratura fallita: passphrase errata o file corrotto.".to_string()))
}

// ============================================================================
// 3. Gestore Vault Segreti di Dispositivo (`SecretVault`)
// ============================================================================

/// Gestore del vault cifrato locale `vault.enc` e della relativa chiave master di dispositivo.
///
/// La chiave master da 256 bit viene cercata nel portachiavi del sistema operativo (quando
/// `os-keyring` è attivo e non siamo nei test) e mantenuta sincronizzata con il file
/// `.atlas_device.key` nella directory dati per interoperabilità con processi locali.
pub struct SecretVault {
    /// Percorso completo del file cifrato `vault.enc`.
    vault_path: PathBuf,
    /// Percorso completo della chiave master locale `.atlas_device.key`.
    device_key_path: PathBuf,
    /// Indica se la build corrente abilita il backend portachiavi del sistema operativo.
    use_os_keyring: bool,
    /// Stato runtime protetto da mutex che segnala se il portachiavi OS è effettivamente in uso.
    keyring_active: Mutex<bool>,
}

impl SecretVault {
    /// Crea un nuovo gestore vault nella directory dati dell'applicazione.
    ///
    /// - **Parametri**: `data_dir` — directory persistente di ATLAS (creata se mancante).
    /// - **Effetti collaterali**: tenta `fs::create_dir_all(data_dir)` senza bloccare se esiste già.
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

    /// Restituisce il percorso su disco del vault cifrato `vault.enc`.
    pub fn vault_path(&self) -> &Path {
        &self.vault_path
    }

    /// Restituisce il percorso del file chiave di dispositivo `.atlas_device.key`.
    pub fn device_key_path(&self) -> &Path {
        &self.device_key_path
    }

    /// Indica se il file `vault.enc` esiste già su disco.
    pub fn exists(&self) -> bool {
        self.vault_path.exists()
    }

    /// Restituisce un'etichetta leggibile in UI per il backend di custodia della chiave master.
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

    /// Aggiorna in modo thread-safe il flag che indica se il portachiavi OS sta funzionando.
    fn set_keyring_active(&self, val: bool) {
        if let Ok(mut g) = self.keyring_active.lock() {
            *g = val;
        }
    }

    /// Tenta di leggere una chiave master valida da 32 byte dal file `.atlas_device.key`.
    ///
    /// Restituisce `None` se il file non esiste, non è leggibile, non è Base64 valido
    /// oppure ha una lunghezza diversa da 32 byte (256 bit).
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

    /// Garantisce che `.atlas_device.key` su disco contenga esattamente `key` con permessi privati.
    ///
    /// Evita riscritture inutili se il file è già identico alla chiave passata, evitando così
    /// di alterare inutilmente il timestamp di modifica monitorato dalla cache stamp di SQLite.
    fn ensure_device_key_file(&self, key: &[u8; 32]) {
        if self.read_existing_file_device_key().as_ref() == Some(key) {
            return;
        }
        let encoded = B64.encode(key);
        if write_atomic_bytes(&self.device_key_path, encoded.as_bytes()).is_ok() {
            set_private_file_permissions(&self.device_key_path);
        }
    }

    /// Carica la chiave master dal file locale, generandola e salvandola se assente o corrotta.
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

    /// Recupera o inizializza la chiave master nel portachiavi nativo del sistema operativo.
    ///
    /// - Se la voce esiste già ed è lunga 32 byte la restituisce direttamente.
    /// - Se manca (`NoEntry`), migra nel portachiavi un eventuale `.atlas_device.key` già
    ///   presente (evitando di rendere illeggibile un `vault.enc` esistente) oppure ne genera una nuova.
    /// - In caso di errore del daemon keyring restituisce `None` attivando il fallback su file.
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
                // Se esiste già una chiave locale precedente la migra nel portachiavi OS
                // invece di sostituirla, così da preservare i segreti già cifrati in vault.enc.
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

    /// Stub no-op quando la feature `os-keyring` è disabilitata o nei test unitari.
    #[cfg(not(all(feature = "os-keyring", not(test))))]
    fn try_os_keyring_key(&self) -> Option<[u8; 32]> {
        None
    }

    /// Aggiorna la voce nel portachiavi OS quando il fallback rileva una chiave valida su file.
    #[cfg(all(feature = "os-keyring", not(test)))]
    fn sync_os_keyring_key(&self, key: &[u8; 32]) {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT) {
            let _ = entry.set_password(&B64.encode(key));
        }
    }

    /// Stub no-op quando la feature `os-keyring` è disabilitata o nei test unitari.
    #[cfg(not(all(feature = "os-keyring", not(test))))]
    fn sync_os_keyring_key(&self, _key: &[u8; 32]) {}

    /// Risolve la chiave master attiva dando priorità al portachiavi OS e ripiegando su file.
    ///
    /// Aggiorna anche lo stato `keyring_active` esposto da `backend_label()`.
    fn load_or_create_device_key(&self) -> AtlasResult<[u8; 32]> {
        if self.use_os_keyring {
            if let Some(key) = self.try_os_keyring_key() {
                // Mantiene allineata la chiave su file per condivisione sicura con Express locale
                // ed evitare disallineamenti qualora i due runtime accedano allo stesso vault.enc.
                self.ensure_device_key_file(&key);
                self.set_keyring_active(true);
                return Ok(key);
            }
        }
        self.set_keyring_active(false);
        self.load_file_device_key()
    }

    /// Carica e decifra tutti i segreti dal file `vault.enc`.
    ///
    /// - **Ritorno**: struct `VaultSecrets` popolata; restituisce `VaultSecrets::default()` se
    ///   il file non esiste, non è leggibile o non può essere decifrato con alcuna chiave disponibile.
    /// - **Fallback di recupero**: se la decifratura con la chiave del portachiavi OS fallisce
    ///   ma `.atlas_device.key` contiene una chiave diversa funzionante (es. scritta da Express
    ///   locale), riallinea il portachiavi OS con quella chiave e restituisce i segreti decifrati.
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
        // Percorso primario: decifra con la chiave master restituita da load_or_create_device_key().
        if let Ok(plain) = decrypt_aes_gcm(&key, &file.nonce_b64, &file.ciphertext_b64) {
            if let Ok(secrets) = serde_json::from_slice::<VaultSecrets>(&plain) {
                return secrets;
            }
        }
        // Fallback: se Express locale ha cifrato con `.atlas_device.key`, decifra con quella chiave
        // e riallinea il portachiavi OS così che le letture successive tornino subito sul percorso primario.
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

    /// Serializza, cifra con AES-256-GCM e scrive atomicamente `secrets` in `vault.enc`.
    ///
    /// - **Parametri**: `secrets` — stato completo dei segreti da persistere.
    /// - **Effetti collaterali**: genera un nuovo nonce casuale, scrive `vault.enc` tramite file
    ///   temporaneo e applica permessi privati `0o600` sui sistemi Unix.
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

/// Sigilla un payload JSON dentro una busta `.atlasbak` (`atlas-backup` v1).
///
/// - **Parametri**:
///   - `payload`: documento JSON da esportare (fatti, chat, impostazioni sanitizzate, tombstones, chiavi opzionali).
///   - `passphrase`: se valorizzata, abilita cifratura E2EE con PBKDF2-HMAC-SHA256 + AES-256-GCM.
///   - `include_keys`: se `true`, obbliga la presenza di una passphrase robusta (>= 8 caratteri).
/// - **Ritorno**: stringa JSON formattata (`pretty`) pronta per il salvataggio locale o l'upload cloud.
/// - **Sicurezza**: utilizza un salt casuale da 16 byte e 210.000 iterazioni PBKDF2 per contrastare
///   attacchi brute-force offline sul file `.atlasbak` eventualmente intercettato sul cloud.
pub fn seal_backup_payload(
    payload: &Value,
    passphrase: Option<&str>,
    include_keys: bool,
) -> AtlasResult<String> {
    let pass = passphrase.map(str::trim).unwrap_or("");
    // Vincolo di sicurezza inderogabile: nessuna chiave API può uscire in chiaro nel backup.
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
        // 1. Genera un salt crittografico casuale da 128 bit (16 byte) unico per snapshot.
        let mut salt = [0u8; 16];
        OsRng.fill_bytes(&mut salt);
        // 2. Deriva una chiave AES-256 dalla passphrase tramite PBKDF2-HMAC-SHA256.
        let mut derived_key = [0u8; 32];
        pbkdf2_hmac::<Sha256>(pass.as_bytes(), &salt, BACKUP_KDF_ITERATIONS, &mut derived_key);
        // 3. Serializza il payload e lo cifra con AES-256-GCM (nonce casuale da 12 byte).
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
        // Percorso non cifrato consentito solo per backup senza chiavi API (`include_keys == false`).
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

/// Controllo rapido del solo flag `includes_keys` sulla busta `.atlasbak` senza rieseguire PBKDF2.
///
/// Utilizzato dal Cloud Sync bidirezionale come guardia anti-wipe per evitare che un secondo
/// dispositivo con il toggle disattivo sovrascriva un archivio cloud già contenente segreti E2EE.
pub fn backup_envelope_includes_keys(raw_json: &str) -> bool {
    let Ok(val) = serde_json::from_str::<Value>(raw_json.trim()) else {
        return false;
    };
    val.get("format").and_then(|v| v.as_str()) == Some("atlas-backup")
        && val
            .get("includes_keys")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
}

/// Apre, valida e (se necessario) decifra una busta `.atlasbak` oppure un export JSON legacy.
///
/// - **Parametri**:
///   - `raw_json`: contenuto testuale completo del file di backup.
///   - `passphrase`: passphrase opzionale richiesta se `envelope.encrypted == true`.
/// - **Ritorno**: tupla `(payload_json, includes_keys)`.
/// - **Casi limite & sicurezza**:
///   - Accetta vecchi file `memoria_atlas.json` privi di busta purché contengano almeno una
///     delle chiavi note (`fatti`, `chat_salvate`, `impostazioni`).
///   - Applica un `clamp(10_000, 2_000_000)` sulle iterazioni PBKDF2 lette dal file per evitare
///     sia downgrade banali sia attacchi DoS con valori di iterazioni spropositati.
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
        // Retrocompatibilità con eventuali export JSON diretti di memoria_atlas.json
        // che non sono racchiusi nella busta versionata `atlas-backup`.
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
    // Limita il numero di iterazioni dichiarate nel file per proteggere la CPU da DoS
    // e impedire valori degeneri inferiori a 10.000 giri PBKDF2.
    let iterations = env.iterations.unwrap_or(BACKUP_KDF_ITERATIONS).clamp(10_000, 2_000_000);
    let mut derived_key = [0u8; 32];
    pbkdf2_hmac::<Sha256>(pass.as_bytes(), &salt, iterations, &mut derived_key);

    // La decifratura GCM fallisce immediatamente in caso di passphrase errata o manomissione.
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

    /// Crea un percorso univoco nella directory temporanea di sistema per isolare ogni test.
    fn temp_vault_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_vault_test_{}", Uuid::new_v4()))
    }

    /// Verifica round-trip di salvataggio/lettura su `SecretVault` e assenza di testo in chiaro in `vault.enc`.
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

    /// Verifica cifratura/decifratura `.atlasbak` con passphrase corretta, errata o assente.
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

    /// Verifica il vincolo di sicurezza che vieta di esportare chiavi API senza passphrase robusta.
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

    /// Verifica che una seconda istanza `SecretVault` sulla stessa directory legga il vault via `.atlas_device.key`.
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
