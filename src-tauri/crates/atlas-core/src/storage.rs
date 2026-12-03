//! ATLAS Core - Persistenza `memoria_atlas.json`, Annotazioni, Chat e Voci
//!
//! Gestisce il caricamento/salvataggio atomico della memoria persistente in RAM
//! e su disco, la validazione impostazioni, le annotazioni e l'elenco voci Gemini TTS.

use crate::types::{
    ChatSalvata, ChatSalvataMeta, FattoMemoria, Impostazioni, MemoriaAtlas, MemoriaPayload,
    MessaggioChat, MeteoSetting, NewChatResponse, OpenSavedChatResponse, SavedChatsResponse,
    VoiceItem, DEFAULT_CITTA_METEO, DEFAULT_GEMINI_MODEL, DEFAULT_HOTKEY_COMBO, DEFAULT_VOCE_ATLAS,
};
use chrono::Local;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use uuid::Uuid;

// ============================================================================
// 1. Catalogo Voci Gemini TTS & Mappatura Legacy
// ============================================================================

pub struct VoceMeta {
    pub id: &'static str,
    pub label: &'static str,
    pub style: &'static str,
}

pub const VOCI_GEMINI: &[VoceMeta] = &[
    VoceMeta {
        id: "Kore",
        label: "Kore — Donna (Chiara ed elegante, Gemini TTS)",
        style: "Voce italiana naturale, chiara, sicura e leggermente brillante.",
    },
    VoceMeta {
        id: "Zephyr",
        label: "Zephyr — Donna (Dolce e fluida, Gemini TTS)",
        style: "Voce italiana calda, dolce e conversazionale.",
    },
    VoceMeta {
        id: "Charon",
        label: "Charon — Uomo (Tono caldo e composto, Gemini TTS)",
        style: "Voce maschile italiana composta, profonda ed elegante in stile assistente AI.",
    },
    VoceMeta {
        id: "Fenrir",
        label: "Fenrir — Uomo (Decisa e autorevole, Gemini TTS)",
        style: "Voce maschile italiana nitida, decisa e professionale.",
    },
    VoceMeta {
        id: "Puck",
        label: "Puck — Uomo (Vivace e brillante, Gemini TTS)",
        style: "Voce italiana espressiva, agile e brillante.",
    },
];

// ============================================================================
// 2. Store Persistente Thread-Safe
// ============================================================================

pub struct MemoriaStore {
    file_path: PathBuf,
    cache: Mutex<Option<MemoriaAtlas>>,
}

// ============================================================================
// 3. Helper Puri di Validazione & Formattazione
// ============================================================================

/** Verifica che una chiave API sia valorizzata e non sia il segnaposto di esempio. */
pub fn chiave_valida(val: &str) -> bool {
    let trimmed = val.trim();
    !trimmed.is_empty() && !trimmed.starts_with("INCOLLA_QUI")
}

/** Normalizza l'identificativo della voce Gemini TTS gestendo anche i vecchi nomi Edge TTS. */
pub fn normalize_voice_id(voice_id: &str) -> String {
    let trimmed = voice_id.trim();
    if VOCI_GEMINI.iter().any(|v| v.id == trimmed) {
        return trimmed.to_string();
    }
    match trimmed {
        "it-IT-IsabellaNeural" => "Kore".to_string(),
        "it-IT-ElsaNeural" | "de-DE-SeraphinaMultilingualNeural" => "Zephyr".to_string(),
        "it-IT-DiegoNeural" => "Charon".to_string(),
        "it-IT-GiuseppeMultilingualNeural" => "Fenrir".to_string(),
        "de-DE-FlorianMultilingualNeural" => "Puck".to_string(),
        _ => DEFAULT_VOCE_ATLAS.to_string(),
    }
}

/** Restituisce l'elenco delle voci Gemini TTS disponibili per l'UI. */
pub fn ottieni_voci_disponibili() -> Vec<VoiceItem> {
    VOCI_GEMINI
        .iter()
        .map(|v| VoiceItem {
            id: v.id.to_string(),
            label: v.label.to_string(),
        })
        .collect()
}

/** Restituisce lo stile vocale associato a una voce Gemini TTS. */
pub fn stile_voce_gemini(voice_id: &str) -> &'static str {
    let norm = normalize_voice_id(voice_id);
    VOCI_GEMINI
        .iter()
        .find(|v| v.id == norm)
        .map(|v| v.style)
        .unwrap_or(VOCI_GEMINI[0].style)
}

/** Valida la sezione `meteo` delle impostazioni e restituisce `None` se incompleta. */
pub fn valida_nodo_meteo(m: &MeteoSetting) -> Option<MeteoSetting> {
    let modo = m.modo.trim().to_lowercase();
    if modo != "auto" && modo != "manuale" {
        return None;
    }
    let citta = m.citta.trim().to_string();
    let nome = m.nome.trim().to_string();
    if modo == "manuale" && citta.is_empty() && (m.lat.is_none() || m.lon.is_none()) {
        return None;
    }
    Some(MeteoSetting {
        modo,
        citta,
        lat: m.lat,
        lon: m.lon,
        nome,
    })
}

pub fn format_date_time_now() -> String {
    Local::now().format("%d/%m/%Y %H:%M").to_string()
}

pub fn format_iso_date_time_now() -> String {
    Local::now().format("%Y-%m-%d %H:%M").to_string()
}

pub fn format_time_now() -> String {
    Local::now().format("%H:%M").to_string()
}

fn titolo_fallback(messaggi: &[MessaggioChat]) -> String {
    for msg in messaggi {
        if msg.role == "user" && !msg.text.trim().is_empty() {
            let testo: String = msg.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if testo.chars().count() <= 45 {
                return testo;
            }
            let slice: String = testo.chars().take(45).collect();
            if let Some(last_space) = slice.rfind(' ') {
                if last_space > 10 {
                    return format!("{}...", slice[..last_space].trim());
                }
            }
            return format!("{slice}...");
        }
    }
    "Nuova conversazione".to_string()
}

fn riassunto_chat(chat: &ChatSalvata, includi_messaggi: bool) -> ChatSalvataMeta {
    ChatSalvataMeta {
        id: chat.id.clone(),
        titolo: if chat.titolo.trim().is_empty() {
            "Conversazione".to_string()
        } else {
            chat.titolo.clone()
        },
        creata_il: chat.creata_il.clone(),
        aggiornata_il: chat.aggiornata_il.clone(),
        count: chat.messaggi.len(),
        messaggi: if includi_messaggi {
            Some(chat.messaggi.clone())
        } else {
            None
        },
    }
}

// ============================================================================
// 4. Metodi MemoriaStore
// ============================================================================

impl MemoriaStore {
    /** Crea lo store puntando al file `memoria_atlas.json` nella directory dati specificata. */
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        let dir = data_dir.as_ref();
        let _ = fs::create_dir_all(dir);
        Self {
            file_path: dir.join("memoria_atlas.json"),
            cache: Mutex::new(None),
        }
    }

    /** Restituisce il percorso completo su disco di `memoria_atlas.json`. */
    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

    fn normalize(mut mem: MemoriaAtlas) -> MemoriaAtlas {
        let voce_raw = if !mem.impostazioni.voce.trim().is_empty() {
            mem.impostazioni.voce.clone()
        } else {
            mem.voce.clone().unwrap_or_else(|| DEFAULT_VOCE_ATLAS.to_string())
        };
        mem.impostazioni.voce = normalize_voice_id(&voce_raw);
        if mem.impostazioni.hotkey_combo.trim().is_empty() {
            mem.impostazioni.hotkey_combo = DEFAULT_HOTKEY_COMBO.to_string();
        }
        if mem.impostazioni.gemini_model.trim().is_empty() {
            mem.impostazioni.gemini_model = DEFAULT_GEMINI_MODEL.to_string();
        }
        if mem.impostazioni.ai_model.trim().is_empty() {
            mem.impostazioni.ai_model = mem.impostazioni.gemini_model.clone();
        }
        if mem.impostazioni.ai_provider.trim().is_empty() {
            mem.impostazioni.ai_provider = "gemini".to_string();
        }
        if mem.impostazioni.citta_default.trim().is_empty() {
            mem.impostazioni.citta_default = DEFAULT_CITTA_METEO.to_string();
        }
        mem
    }

    /** Carica `memoria_atlas.json` usando la cache in RAM o leggendo da disco. */
    pub fn carica(&self) -> MemoriaAtlas {
        let mut guard = match self.cache.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(mem) = guard.as_ref() {
            return mem.clone();
        }

        if self.file_path.exists() {
            if let Ok(raw) = fs::read_to_string(&self.file_path) {
                if let Ok(parsed) = serde_json::from_str::<MemoriaAtlas>(&raw) {
                    let norm = Self::normalize(parsed);
                    *guard = Some(norm.clone());
                    return norm;
                }
            }
        }

        let def = MemoriaAtlas::default();
        *guard = Some(def.clone());
        def
    }

    /** Salva la memoria in RAM e persiste su disco in modo sicuro. */
    pub fn salva(&self, mem: MemoriaAtlas) {
        let norm = Self::normalize(mem);
        {
            let mut guard = match self.cache.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            *guard = Some(norm.clone());
        }

        if let Some(parent) = self.file_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&norm) {
            let tmp_path = self.file_path.with_extension("json.tmp");
            if fs::write(&tmp_path, &json).is_ok() {
                if fs::rename(&tmp_path, &self.file_path).is_err() {
                    let _ = fs::write(&self.file_path, json);
                    let _ = fs::remove_file(&tmp_path);
                }
            } else {
                let _ = fs::write(&self.file_path, json);
            }
        }
    }

    pub fn impostazioni(&self) -> Impostazioni {
        self.carica().impostazioni
    }

    pub fn has_any_provider_key(&self) -> bool {
        let imp = self.impostazioni();
        chiave_valida(&imp.gemini_api_key)
            || chiave_valida(&imp.groq_api_key)
            || chiave_valida(&imp.openai_api_key)
            || chiave_valida(&imp.anthropic_api_key)
    }

    pub fn citta_default(&self) -> String {
        let imp = self.impostazioni();
        if let Some(m) = valida_nodo_meteo(&imp.meteo) {
            if m.modo == "manuale" {
                if !m.nome.is_empty() {
                    return m.nome;
                }
                if !m.citta.is_empty() {
                    return m.citta;
                }
            }
        }
        if imp.citta_default.trim().is_empty() {
            DEFAULT_CITTA_METEO.to_string()
        } else {
            imp.citta_default
        }
    }

    /** Applica una patch parziale alle impostazioni e indica se le chiavi API sono cambiate. */
    pub fn aggiorna_impostazioni(&self, patch: &Value) -> (Impostazioni, bool) {
        let mut mem = self.carica();
        let imp = &mut mem.impostazioni;
        let mut keys_changed = false;

        if let Some(obj) = patch.as_object() {
            if let Some(v) = obj.get("voce").and_then(|v| v.as_str()) {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    imp.voce = normalize_voice_id(trimmed);
                    mem.voce = Some(imp.voce.clone());
                }
            }
            if let Some(v) = obj.get("voce_attiva").and_then(|v| v.as_bool()) {
                imp.voce_attiva = v;
            }
            if let Some(v) = obj.get("ragionamento_rapido").and_then(|v| v.as_bool()) {
                imp.ragionamento_rapido = v;
            }
            if let Some(v) = obj.get("hotkey_attiva").and_then(|v| v.as_bool()) {
                imp.hotkey_attiva = v;
            }
            if let Some(v) = obj.get("hotkey_combo").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() {
                    imp.hotkey_combo = v.trim().to_string();
                }
            }
            if let Some(v) = obj.get("modo_tema").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() {
                    imp.modo_tema = v.trim().to_string();
                }
            }
            if let Some(v) = obj.get("layout").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() {
                    imp.layout = v.trim().to_string();
                }
            }
            if let Some(v) = obj.get("colore").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() {
                    imp.colore = v.trim().to_string();
                }
            }
            if let Some(v) = obj.get("font").and_then(|v| v.as_str()) {
                if !v.trim().is_empty() {
                    imp.font = v.trim().to_string();
                }
            }

            if let Some(v) = obj.get("ai_provider").and_then(|v| v.as_str()) {
                imp.ai_provider = v.trim().to_string();
            }
            if let Some(v) = obj.get("ai_model").and_then(|v| v.as_str()) {
                imp.ai_model = v.trim().to_string();
            }
            if let Some(v) = obj.get("gemini_model").and_then(|v| v.as_str()) {
                imp.gemini_model = v.trim().to_string();
            }
            if let Some(v) = obj.get("gemini_api_key").and_then(|v| v.as_str()) {
                imp.gemini_api_key = v.trim().to_string();
                keys_changed = true;
            }
            if let Some(v) = obj.get("groq_api_key").and_then(|v| v.as_str()) {
                imp.groq_api_key = v.trim().to_string();
                keys_changed = true;
            }
            if let Some(v) = obj.get("openai_api_key").and_then(|v| v.as_str()) {
                imp.openai_api_key = v.trim().to_string();
                keys_changed = true;
            }
            if let Some(v) = obj.get("anthropic_api_key").and_then(|v| v.as_str()) {
                imp.anthropic_api_key = v.trim().to_string();
                keys_changed = true;
            }
            if let Some(v) = obj.get("nome_utente").and_then(|v| v.as_str()) {
                imp.nome_utente = v.trim().to_string();
            }
            if let Some(v) = obj.get("citta_default").and_then(|v| v.as_str()) {
                imp.citta_default = v.trim().to_string();
            }

            if obj.contains_key("ai_model") && (imp.ai_provider.is_empty() || imp.ai_provider == "gemini") {
                imp.gemini_model = imp.ai_model.clone();
            } else if obj.contains_key("gemini_model") && !obj.contains_key("ai_model") {
                imp.ai_provider = "gemini".to_string();
                imp.ai_model = imp.gemini_model.clone();
            }

            if let Some(meteo_obj) = obj.get("meteo").and_then(|v| v.as_object()) {
                if let Some(m) = meteo_obj.get("modo").and_then(|v| v.as_str()) {
                    imp.meteo.modo = if m == "manuale" {
                        "manuale".to_string()
                    } else {
                        "auto".to_string()
                    };
                }
                if let Some(c) = meteo_obj.get("citta").and_then(|v| v.as_str()) {
                    imp.meteo.citta = c.to_string();
                }
                if let Some(n) = meteo_obj.get("nome").and_then(|v| v.as_str()) {
                    imp.meteo.nome = n.to_string();
                }
                if let Some(lat_val) = meteo_obj.get("lat") {
                    imp.meteo.lat = lat_val.as_f64();
                }
                if let Some(lon_val) = meteo_obj.get("lon") {
                    imp.meteo.lon = lon_val.as_f64();
                }
            }
        }

        let res = imp.clone();
        self.salva(mem);
        (res, keys_changed)
    }

    // --- Annotazioni & Memoria ---

    pub fn get_memory_payload(&self) -> MemoriaPayload {
        let mem = self.carica();
        let chats = mem
            .chat_salvate
            .iter()
            .map(|c| riassunto_chat(c, false))
            .collect();
        MemoriaPayload {
            fatti: mem.fatti,
            conversazione: mem.conversazione,
            chat_salvate: chats,
            chat_attiva_id: mem.chat_attiva_id,
        }
    }

    pub fn aggiungi_fatto(&self, testo: &str) -> FattoMemoria {
        let mut mem = self.carica();
        let max_id = mem.fatti.iter().map(|f| f.id).max().unwrap_or(0);
        let voce = FattoMemoria {
            id: max_id + 1,
            data: format_date_time_now(),
            testo: testo.trim().to_string(),
        };
        mem.fatti.push(voce.clone());
        self.salva(mem);
        voce
    }

    pub fn elimina_fatto(&self, fatto_id: u64) -> bool {
        let mut mem = self.carica();
        let prima = mem.fatti.len();
        mem.fatti.retain(|f| f.id != fatto_id);
        if mem.fatti.len() < prima {
            self.salva(mem);
            true
        } else {
            false
        }
    }

    // --- Conversazione & Chat Salvate ---

    pub fn cancella_conversazione(&self) {
        let mut mem = self.carica();
        mem.conversazione.clear();
        mem.chat_attiva_id = None;
        self.salva(mem);
    }

    pub fn tronca_conversazione(&self, keep_count: usize) {
        let mut mem = self.carica();
        mem.conversazione.truncate(keep_count);
        self.salva(mem);
    }

    fn salva_chat_corrente(mem: &mut MemoriaAtlas) -> Option<ChatSalvata> {
        if mem.conversazione.is_empty() {
            return None;
        }
        let ora_str = format_iso_date_time_now();
        let copia = mem.conversazione.clone();
        if let Some(attiva_id) = mem.chat_attiva_id.clone() {
            if let Some(existing) = mem.chat_salvate.iter_mut().find(|c| c.id == attiva_id) {
                existing.messaggi = copia.clone();
                existing.aggiornata_il = ora_str;
                if existing.titolo.trim().is_empty() {
                    existing.titolo = titolo_fallback(&copia);
                }
                return Some(existing.clone());
            }
        }

        let nuova = ChatSalvata {
            id: Uuid::new_v4().simple().to_string().chars().take(12).collect(),
            titolo: titolo_fallback(&copia),
            creata_il: ora_str.clone(),
            aggiornata_il: ora_str,
            messaggi: copia,
        };
        mem.chat_salvate.insert(0, nuova.clone());
        Some(nuova)
    }

    pub fn biforca_chat(&self, keep_count: usize) {
        let mut mem = self.carica();
        let conv = mem.conversazione.clone();
        Self::salva_chat_corrente(&mut mem);
        mem.conversazione = conv.into_iter().take(keep_count).collect();
        mem.chat_attiva_id = None;
        self.salva(mem);
    }

    pub fn nuova_chat(&self) -> NewChatResponse {
        let mut mem = self.carica();
        let salvata = Self::salva_chat_corrente(&mut mem);
        if salvata.is_none() && mem.conversazione.is_empty() && mem.chat_attiva_id.is_none() {
            return NewChatResponse {
                ok: true,
                salvata: None,
            };
        }
        mem.conversazione.clear();
        mem.chat_attiva_id = None;
        self.salva(mem);
        NewChatResponse {
            ok: true,
            salvata: salvata.map(|c| riassunto_chat(&c, false)),
        }
    }

    pub fn ottieni_chat_salvate(&self) -> SavedChatsResponse {
        let mem = self.carica();
        let mut chats = mem.chat_salvate.clone();
        chats.sort_by(|a, b| b.aggiornata_il.cmp(&a.aggiornata_il));
        SavedChatsResponse {
            chats: chats.iter().map(|c| riassunto_chat(c, false)).collect(),
            active_id: mem.chat_attiva_id,
        }
    }

    pub fn apri_chat_salvata(&self, chat_id: &str) -> OpenSavedChatResponse {
        let mut mem = self.carica();
        let target = mem.chat_salvate.iter().find(|c| c.id == chat_id).cloned();
        let Some(chat) = target else {
            return OpenSavedChatResponse {
                ok: false,
                chat: None,
            };
        };

        if mem.chat_attiva_id.as_deref() != Some(chat_id) {
            Self::salva_chat_corrente(&mut mem);
            mem.conversazione = chat.messaggi.clone();
            mem.chat_attiva_id = Some(chat.id.clone());
            self.salva(mem);
        }

        OpenSavedChatResponse {
            ok: true,
            chat: Some(riassunto_chat(&chat, true)),
        }
    }

    pub fn elimina_chat_salvata(&self, chat_id: &str) -> bool {
        let mut mem = self.carica();
        let prima = mem.chat_salvate.len();
        mem.chat_salvate.retain(|c| c.id != chat_id);
        if mem.chat_salvate.len() < prima {
            if mem.chat_attiva_id.as_deref() == Some(chat_id) {
                mem.chat_attiva_id = None;
            }
            self.salva(mem);
            true
        } else {
            false
        }
    }

    /** Appende un turno utente/modello alla conversazione attiva (max 60 messaggi). */
    pub fn registra_turno_chat(&self, user_msg: &str, model_reply: &str) {
        let mut mem = self.carica();
        let ora = format_time_now();
        mem.conversazione.push(MessaggioChat {
            id: None,
            role: "user".to_string(),
            text: user_msg.to_string(),
            time: ora.clone(),
            fonti: None,
            is_system: None,
        });
        mem.conversazione.push(MessaggioChat {
            id: None,
            role: "model".to_string(),
            text: model_reply.to_string(),
            time: ora,
            fonti: None,
            is_system: None,
        });
        if mem.conversazione.len() > 60 {
            let drain_len = mem.conversazione.len() - 60;
            mem.conversazione.drain(0..drain_len);
        }
        self.salva(mem);
    }
}

// ============================================================================
// 5. Unit Test Storage & Memoria
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_test_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_storage_test_{}", Uuid::new_v4()))
    }

    #[test]
    fn test_default_e_persistenza_impostazioni() {
        let dir = temp_test_dir();
        let store = MemoriaStore::new(&dir);
        let imp_def = store.impostazioni();
        assert!(!imp_def.hotkey_attiva);
        assert_eq!(imp_def.voce, "Kore");
        assert!(imp_def.ragionamento_rapido);

        let (agg, keys_changed) = store.aggiorna_impostazioni(&json!({
            "nome_utente": "Marcello",
            "hotkey_attiva": true,
            "gemini_api_key": "AIzaTestKey1234567890",
            "meteo": { "modo": "manuale", "citta": "Palermo", "lat": 38.1157, "lon": 13.3615, "nome": "Palermo" }
        }));
        assert!(keys_changed);
        assert!(agg.hotkey_attiva);
        assert_eq!(agg.nome_utente, "Marcello");

        // Ricarica da una nuova istanza verificando persistenza su disco
        let store2 = MemoriaStore::new(&dir);
        let imp2 = store2.impostazioni();
        assert_eq!(imp2.nome_utente, "Marcello");
        assert!(imp2.hotkey_attiva);
        assert_eq!(imp2.gemini_api_key, "AIzaTestKey1234567890");
        assert_eq!(imp2.meteo.modo, "manuale");
        assert_eq!(imp2.meteo.citta, "Palermo");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_retrocompatibilita_memoria_legacy() {
        let dir = temp_test_dir();
        fs::create_dir_all(&dir).expect("crea dir temporanea test");
        let legacy_json = json!({
            "fatti": [],
            "conversazione": [],
            "chat_salvate": [],
            "impostazioni": {
                "voce": "it-IT-DiegoNeural",
                "nome_utente": "Luca"
            }
        });
        fs::write(
            dir.join("memoria_atlas.json"),
            serde_json::to_string_pretty(&legacy_json).unwrap(),
        )
        .expect("scrive json legacy");

        let store = MemoriaStore::new(&dir);
        let imp = store.impostazioni();
        assert_eq!(imp.voce, "Charon");
        assert_eq!(imp.nome_utente, "Luca");
        assert!(!imp.hotkey_attiva);
        assert_eq!(imp.hotkey_combo, DEFAULT_HOTKEY_COMBO);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_crud_fatti_e_chat_salvate() {
        let dir = temp_test_dir();
        let store = MemoriaStore::new(&dir);

        let f1 = store.aggiungi_fatto("Primo appunto");
        let f2 = store.aggiungi_fatto("Secondo appunto");
        assert_eq!(f1.id, 1);
        assert_eq!(f2.id, 2);
        assert!(store.elimina_fatto(1));
        assert!(!store.elimina_fatto(999));
        assert_eq!(store.get_memory_payload().fatti.len(), 1);

        store.registra_turno_chat("Ciao ATLAS", "Ciao, dimmi pure.");
        assert_eq!(store.get_memory_payload().conversazione.len(), 2);

        let new_res = store.nuova_chat();
        let saved_id = new_res.salvata.expect("chat salvata").id;
        assert!(store.get_memory_payload().conversazione.is_empty());

        let elenco = store.ottieni_chat_salvate();
        assert_eq!(elenco.chats.len(), 1);

        let open_res = store.apri_chat_salvata(&saved_id);
        assert!(open_res.ok);
        assert_eq!(store.get_memory_payload().conversazione.len(), 2);

        store.biforca_chat(1);
        assert_eq!(store.get_memory_payload().conversazione.len(), 1);

        store.tronca_conversazione(0);
        assert!(store.get_memory_payload().conversazione.is_empty());

        assert!(store.elimina_chat_salvata(&saved_id));
        assert!(store.ottieni_chat_salvate().chats.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_validazione_chiavi_e_meteo() {
        assert!(!chiave_valida(""));
        assert!(!chiave_valida("   "));
        assert!(!chiave_valida("INCOLLA_QUI_LA_TUA_CHIAVE"));
        assert!(chiave_valida("gsk_test12345"));

        let empty_manual = MeteoSetting {
            modo: "manuale".to_string(),
            citta: "".to_string(),
            lat: None,
            lon: None,
            nome: "".to_string(),
        };
        assert!(valida_nodo_meteo(&empty_manual).is_none());

        let valid_manual = MeteoSetting {
            modo: "manuale".to_string(),
            citta: "Roma".to_string(),
            lat: None,
            lon: None,
            nome: "Roma".to_string(),
        };
        assert!(valida_nodo_meteo(&valid_manual).is_some());

        let valid_auto = MeteoSetting::default();
        assert!(valida_nodo_meteo(&valid_auto).is_some());
    }
}
