//! ATLAS Core — Matter Multi-Admin Setup Payload & Registro Pairing (Fase 41, v7.7.0)
//!
//! ## Ruolo del modulo
//! Implementa in **Rust puro (zero dipendenze esterne C++/SDK CHIP)** la validazione,
//! decodifica sicura e gestione persistente dei codici **Matter Multi-Admin** condivisi da
//! Google Home, Amazon Alexa o Apple Home (`11` cifre, `21` cifre oppure QR `MT:...`).
//!
//! ## Architettura e flusso dati
//! 1. **Validazione Verhoeff (CSA Matter Spec):** verifica il check digit crittografico sui
//!    codici manuali `11`/`21` cifre, rilevando errori di digitazione e trasposizioni adiacenti.
//! 2. **Decodifica campi Matter:** estrae `discriminator_hint`, `setup_passcode` (verificando
//!    l'esclusione dei PIN vietati dallo standard: `00000000`, `11111111..99999999`, `12345678`,
//!    `87654321`) ed eventuali `vendor_id`/`product_id` sui codici a `21` cifre.
//! 3. **Mascheramento segreti:** il codice grezzo non viene mai esposto in chiaro in elenco o
//!    nei log; la UI riceve solo `code_masked` (es. `••••-•••-8901` o `MT:••••••XXXX`).
//! 4. **Integrazione Android & Desktop:** su Android con Google Play Services avvia l'intent
//!    nativo `Commissioning API`; su Desktop / Fire TV registra il dispositivo nella lista
//!    Multi-Admin pronto per commissioning locale via Home Assistant Matter Server o controller
//!    Rust nativo (`rs-matter` / `matter-rust`, documentato in `integrations/matter/README.md`).

use crate::storage::MemoriaStore;
use crate::types::{AtlasError, AtlasResult, SmartHomeDevice};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ============================================================================
// 1. Costanti di Configurazione & Tabelle Verhoeff (CSA Matter Core Spec)
// ============================================================================

/// Chiave metadati in `MemoriaStore` per la lista dei dispositivi Matter Multi-Admin salvati.
const META_MATTER_ENTRIES: &str = "matter_multiadmin_entries_v1";

/// Tabella di moltiplicazione del gruppo diedrico D5 (algoritmo Verhoeff).
const VERHOEFF_D: [[u8; 10]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    [1, 2, 3, 4, 0, 6, 7, 8, 9, 5],
    [2, 3, 4, 0, 1, 7, 8, 9, 5, 6],
    [3, 4, 0, 1, 2, 8, 9, 5, 6, 7],
    [4, 0, 1, 2, 3, 9, 5, 6, 7, 8],
    [5, 9, 8, 7, 6, 0, 4, 3, 2, 1],
    [6, 5, 9, 8, 7, 1, 0, 4, 3, 2],
    [7, 6, 5, 9, 8, 2, 1, 0, 4, 3],
    [8, 7, 6, 5, 9, 3, 2, 1, 0, 4],
    [9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
];

/// Tabella di permutazione per l'algoritmo Verhoeff.
const VERHOEFF_P: [[u8; 10]; 8] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    [1, 5, 7, 6, 2, 8, 3, 0, 9, 4],
    [5, 8, 0, 3, 7, 9, 6, 1, 4, 2],
    [8, 9, 1, 6, 0, 4, 3, 5, 2, 7],
    [9, 4, 5, 3, 1, 2, 6, 8, 7, 0],
    [4, 2, 8, 6, 5, 7, 3, 9, 0, 1],
    [2, 7, 9, 3, 8, 0, 6, 4, 1, 5],
    [7, 0, 4, 6, 9, 1, 3, 2, 5, 8],
];

/// Tabella inversa per il calcolo del check digit Verhoeff.
#[cfg(test)]
const VERHOEFF_INV: [u8; 10] = [0, 4, 3, 2, 1, 5, 6, 7, 8, 9];

// ============================================================================
// 2. Tipi Pubblici Serializzabili
// ============================================================================

/// Esito validato della decodifica di un setup payload Matter (`11`/`21` cifre o QR `MT:...`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecodedMatterPayload {
    /// Tipo di codice: `"manual_11"`, `"manual_21"` oppure `"qr_mt"`.
    pub code_kind: String,
    /// Rappresentazione sicura mascherata (nessun PIN completo esposto in log o UI).
    pub code_masked: String,
    /// Ultimi bit significativi del discriminatore a 12 bit (se codice manuale).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discriminator_hint: Option<u8>,
    /// Vendor ID Matter opzionale (presente solo nei codici manuali a 21 cifre).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vendor_id: Option<u16>,
    /// Product ID Matter opzionale (presente solo nei codici manuali a 21 cifre).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_id: Option<u16>,
}

/// Voce persistita di abbinamento Matter Multi-Admin visibile nella UI di ATLAS.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MatterCommissionEntry {
    pub id: String,
    pub label: String,
    pub room: String,
    pub code_kind: String,
    pub code_masked: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discriminator_hint: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vendor_id: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_id: Option<u16>,
    /// Stato: `"ready"` | `"commissioned_android"` | `"queued_desktop"`.
    pub status: String,
    pub created_at: String,
}

// ============================================================================
// 3. Validazione Verhoeff & Parser Matter Setup Payload
// ============================================================================

/// Verifica il check digit Verhoeff su una stringa composta esclusivamente da cifre ASCII.
pub fn verify_verhoeff(digits: &str) -> bool {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let mut c: u8 = 0;
    for (i, b) in digits.bytes().rev().enumerate() {
        let d = (b - b'0') as usize;
        c = VERHOEFF_D[c as usize][VERHOEFF_P[i % 8][d] as usize];
    }
    c == 0
}

/// Calcola il check digit Verhoeff per una sequenza numerica (helper usato nei test unitari).
#[cfg(test)]
pub fn compute_verhoeff_check_digit(body_digits: &str) -> u8 {
    let mut c: u8 = 0;
    for (i, b) in body_digits.bytes().rev().enumerate() {
        let d = (b - b'0') as usize;
        c = VERHOEFF_D[c as usize][VERHOEFF_P[(i + 1) % 8][d] as usize];
    }
    VERHOEFF_INV[c as usize]
}

/// Verifica se un Setup Passcode Matter (27 bit) è vietato dalla specifica CSA Section 5.1.1.6.
fn is_forbidden_passcode(pin: u32) -> bool {
    if pin == 0 || pin > 99_999_998 {
        return true;
    }
    matches!(
        pin,
        11_111_111
            | 22_222_222
            | 33_333_333
            | 44_444_444
            | 55_555_555
            | 66_666_666
            | 77_777_777
            | 88_888_888
            | 99_999_999
            | 12_345_678
            | 87_654_321
    )
}

/// Valida e decodifica un codice Matter Multi-Admin (manuale `11`/`21` cifre oppure QR `MT:...`).
pub fn parse_matter_setup_payload(raw: &str) -> AtlasResult<DecodedMatterPayload> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AtlasError::Messaggio(
            "Incolla un codice Matter di 11 o 21 cifre oppure un QR 'MT:...' condiviso da Google Home / Alexa / Apple Home."
                .into(),
        ));
    }

    // 1. Formato QR Code ufficiale Matter (`MT:<Base38>`).
    if trimmed.to_ascii_uppercase().starts_with("MT:") {
        let body = trimmed[3..].trim();
        let valid_base38 = body.len() >= 19
            && body
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
        if !valid_base38 {
            return Err(AtlasError::Messaggio(
                "Codice QR Matter 'MT:...' non valido o incompleto (verifica di aver copiato l'intera stringa Base38)."
                    .into(),
            ));
        }
        let tail: String = body.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
        return Ok(DecodedMatterPayload {
            code_kind: "qr_mt".to_string(),
            code_masked: format!("MT:••••••{tail}"),
            discriminator_hint: None,
            vendor_id: None,
            product_id: None,
        });
    }

    // 2. Formato manuale numerico (`11` o `21` cifre, ignorando spazi e trattini).
    let digits: String = trimmed
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '\t' | '\n' | '\r'))
        .collect();
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(AtlasError::Messaggio(
            "Il codice manuale Matter deve contenere solo cifre (11 o 21 cifre) oppure iniziare con 'MT:'."
                .into(),
        ));
    }
    if digits.len() != 11 && digits.len() != 21 {
        return Err(AtlasError::Messaggio(format!(
            "Lunghezza codice Matter non valida ({} cifre): sono attese 11 o 21 cifre.",
            digits.len()
        )));
    }
    if !verify_verhoeff(&digits) {
        return Err(AtlasError::Messaggio(
            "Codice Matter errato (cifra di controllo Verhoeff non valida): ricontrolla eventuali cifre invertite."
                .into(),
        ));
    }

    let c1: u32 = digits[0..1].parse().unwrap_or(0);
    let c2: u32 = digits[1..6].parse().unwrap_or(0);
    let c3: u32 = digits[6..10].parse().unwrap_or(0);
    let disc_hi = ((c1 & 0x03) << 2) | ((c2 >> 14) & 0x03);
    let passcode = (c2 & 0x3FFF) | (c3 << 14);
    if is_forbidden_passcode(passcode) {
        return Err(AtlasError::Messaggio(
            "PIN di abbinamento Matter non consentito dallo standard CSA.".into(),
        ));
    }

    let is_long = digits.len() == 21;
    let (vendor_id, product_id) = if is_long {
        let vid: Option<u16> = digits[10..15].parse().ok();
        let pid: Option<u16> = digits[15..20].parse().ok();
        (vid, pid)
    } else {
        (None, None)
    };
    let tail = &digits[digits.len() - 4..];
    let masked = if is_long {
        format!("••••-•••-••••-••••-{tail}")
    } else {
        format!("••••-•••-{tail}")
    };

    Ok(DecodedMatterPayload {
        code_kind: if is_long { "manual_21" } else { "manual_11" }.to_string(),
        code_masked: masked,
        discriminator_hint: Some(disc_hi as u8),
        vendor_id,
        product_id,
    })
}

// ============================================================================
// 4. Persistenza Locale & Integrazione SmartHome
// ============================================================================

/// Restituisce tutte le voci Matter Multi-Admin salvate localmente.
pub fn list_matter_entries(store: &MemoriaStore) -> Vec<MatterCommissionEntry> {
    store
        .get_meta_value(META_MATTER_ENTRIES)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Salva la lista Matter Multi-Admin in `kv_meta`.
fn save_matter_entries(store: &MemoriaStore, entries: &[MatterCommissionEntry]) -> AtlasResult<()> {
    let raw = serde_json::to_string(entries)?;
    store.set_meta_value(META_MATTER_ENTRIES, &raw)
}

/// Valida un codice Matter Multi-Admin, registra la voce mascherata in storage e crea
/// un alias corrispondente in `Domotica` così l'utente può monitorarlo e rinominarlo subito.
pub fn save_matter_entry(
    store: &MemoriaStore,
    label: &str,
    room: &str,
    raw_payload: &str,
    status_override: Option<&str>,
) -> AtlasResult<MatterCommissionEntry> {
    let decoded = parse_matter_setup_payload(raw_payload)?;
    let clean_label = if label.trim().is_empty() {
        "Dispositivo Matter".to_string()
    } else {
        label.trim().to_string()
    };
    let clean_room = if room.trim().is_empty() {
        "Casa".to_string()
    } else {
        room.trim().to_string()
    };
    let status = status_override
        .map(str::trim)
        .filter(|s| matches!(*s, "ready" | "commissioned_android" | "queued_desktop"))
        .unwrap_or("queued_desktop")
        .to_string();

    let id = format!("matter_{}", Uuid::new_v4().simple());
    let entry = MatterCommissionEntry {
        id: id.clone(),
        label: clean_label.clone(),
        room: clean_room.clone(),
        code_kind: decoded.code_kind,
        code_masked: decoded.code_masked.clone(),
        discriminator_hint: decoded.discriminator_hint,
        vendor_id: decoded.vendor_id,
        product_id: decoded.product_id,
        status,
        created_at: Utc::now().to_rfc3339(),
    };

    let mut list = list_matter_entries(store);
    list.push(entry.clone());
    save_matter_entries(store, &list)?;

    // Espone anche il dispositivo come card in Stanze & Controlli (nessun segreto nel record).
    let mut devices = crate::smarthome::load_custom_devices(store);
    devices.push(SmartHomeDevice {
        id: format!("conn_matter_{id}"),
        name: clean_label,
        kind: "sensor".to_string(),
        protocol: "matter".to_string(),
        room: clean_room,
        state: "active".to_string(),
        online: true,
        controllable: false,
        is_critical: false,
        model: Some("Matter Multi-Admin".to_string()),
        unit: Some(decoded.code_masked),
        updated_at: entry.created_at.clone(),
        ..Default::default()
    });
    let _ = crate::smarthome::save_custom_devices(store, &devices);

    Ok(entry)
}

/// Rimuove una voce Matter Multi-Admin e il relativo alias nella lista dispositivi domotici.
pub fn remove_matter_entry(store: &MemoriaStore, entry_id: &str) -> AtlasResult<bool> {
    let target = entry_id.trim();
    if target.is_empty() {
        return Ok(false);
    }
    let mut list = list_matter_entries(store);
    let before = list.len();
    list.retain(|e| e.id != target);
    let removed = list.len() != before;
    if removed {
        save_matter_entries(store, &list)?;
        let dev_id = format!("conn_matter_{target}");
        let mut devices = crate::smarthome::load_custom_devices(store);
        devices.retain(|d| d.id != dev_id);
        let _ = crate::smarthome::save_custom_devices(store, &devices);
    }
    Ok(removed)
}

// ============================================================================
// 5. Test Unitari Offline
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn build_valid_11_digit_code(disc_hi: u32, passcode: u32) -> String {
        let c1 = (disc_hi >> 2) & 0x03;
        let c2 = ((disc_hi & 0x03) << 14) | (passcode & 0x3FFF);
        let c3 = (passcode >> 14) & 0x1FFF;
        let body = format!("{c1}{c2:05}{c3:04}");
        let chk = compute_verhoeff_check_digit(&body);
        format!("{body}{chk}")
    }

    #[test]
    fn test_matter_verhoeff_e_manual_code_11_cifre() {
        let valid = build_valid_11_digit_code(0x0A, 20_202_021);
        assert_eq!(valid.len(), 11);
        assert!(verify_verhoeff(&valid));

        let decoded = parse_matter_setup_payload(&format!("{} {} {}", &valid[..4], &valid[4..7], &valid[7..]))
            .expect("codice 11 cifre valido");
        assert_eq!(decoded.code_kind, "manual_11");
        assert_eq!(decoded.discriminator_hint, Some(0x0A));
        assert!(decoded.code_masked.starts_with("••••-•••-"));
        assert!(!decoded.code_masked.contains(&valid[..4]));

        // Errore di una singola cifra deve essere intercettato dal check digit Verhoeff.
        let mut bad = valid.clone();
        let last = bad.pop().unwrap();
        bad.push(if last == '0' { '1' } else { '0' });
        assert!(parse_matter_setup_payload(&bad).is_err());

        // PIN vietato (12345678) deve essere rifiutato anche con check digit valido.
        let forbidden = build_valid_11_digit_code(0x01, 12_345_678);
        assert!(parse_matter_setup_payload(&forbidden).is_err());
    }

    #[test]
    fn test_matter_qr_e_persistenza_store() {
        let qr = "MT:Y.K9042C00KA0648G00";
        let dec = parse_matter_setup_payload(qr).expect("QR MT valido");
        assert_eq!(dec.code_kind, "qr_mt");
        assert_eq!(dec.code_masked, "MT:••••••8G00");
        assert!(parse_matter_setup_payload("MT:bad!").is_err());

        let dir = std::env::temp_dir().join(format!(
            "atlas_matter_test_{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let store = MemoriaStore::new(&dir);
        let code = build_valid_11_digit_code(0x03, 34_567_890);
        let entry = save_matter_entry(&store, "Lampada Letto", "Camera", &code, None).unwrap();
        assert_eq!(list_matter_entries(&store).len(), 1);
        assert!(crate::smarthome::load_custom_devices(&store)
            .iter()
            .any(|d| d.protocol == "matter" && d.name == "Lampada Letto"));

        assert!(remove_matter_entry(&store, &entry.id).unwrap());
        assert!(list_matter_entries(&store).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
