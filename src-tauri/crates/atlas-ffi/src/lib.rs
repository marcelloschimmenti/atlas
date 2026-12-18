//! ATLAS FFI - Esposizione C-ABI Sicura del Core Condiviso `atlas-core`
//!
//! Fornisce funzioni `extern "C"` prive di dipendenze WebView/Tauri per collegare
//! direttamente Android Auto (JNI Kotlin) e Amazon Vega OS (TurboModule C++)
//! a un unico runtime Rust senza limiti CORS.

use atlas_core::types::{
    AgentPlanStep, FonteWeb, MeshPeerInput, ProactivePreferences, StreamEvent, WeatherData,
};
use atlas_core::AtlasCore;
use base64::Engine;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::PathBuf;
use std::sync::OnceLock;
use tokio::runtime::Runtime;

// ============================================================================
// 1. Handle Opaco & Runtime Tokio Condiviso
// ============================================================================

pub struct AtlasHandle {
    core: AtlasCore,
}

fn shared_runtime() -> Option<&'static Runtime> {
    static RT: OnceLock<Option<Runtime>> = OnceLock::new();
    RT.get_or_init(|| Runtime::new().ok()).as_ref()
}

// ============================================================================
// 2. Helper Conversione C <-> UTF-8 / JSON
// ============================================================================

fn str_from_ptr(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let cstr = unsafe { CStr::from_ptr(ptr) };
    Some(cstr.to_string_lossy().into_owned())
}

fn into_raw_c_string(text: String) -> *mut c_char {
    let clean = text.replace('\0', "");
    match CString::new(clean) {
        Ok(cs) => cs.into_raw(),
        Err(_) => CString::new("{\"ok\":false,\"error\":\"Errore serializzazione CString\"}")
            .expect("CString fallback valido")
            .into_raw(),
    }
}

fn json_error_ptr(msg: &str) -> *mut c_char {
    let body = json!({
        "ok": false,
        "error": msg,
    });
    into_raw_c_string(body.to_string())
}

fn serialize_json_ptr<T: Serialize>(value: &T) -> *mut c_char {
    match serde_json::to_string(value) {
        Ok(s) => into_raw_c_string(s),
        Err(e) => json_error_ptr(&format!("Errore serializzazione JSON: {e}")),
    }
}

unsafe fn core_ref<'a>(handle: *const AtlasHandle) -> Result<&'a AtlasCore, *mut c_char> {
    if handle.is_null() {
        return Err(json_error_ptr("Handle AtlasHandle nullo"));
    }
    Ok(&(*handle).core)
}

fn parse_optional_json<T: DeserializeOwned>(ptr: *const c_char) -> Option<T> {
    let raw = str_from_ptr(ptr)?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    serde_json::from_str::<T>(trimmed).ok()
}

// ============================================================================
// 3. Ciclo di Vita Handle & Gestione Memoria
// ============================================================================

/** Inizializza `AtlasCore` nella directory dati specificata (fallback su temp dir). */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_init(data_dir_utf8: *const c_char) -> *mut AtlasHandle {
    let dir = str_from_ptr(data_dir_utf8)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("atlas_data"));

    Box::into_raw(Box::new(AtlasHandle {
        core: AtlasCore::new(dir),
    }))
}

/** Libera l'handle allocato da `atlas_ffi_init`. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_free(handle: *mut AtlasHandle) {
    if !handle.is_null() {
        drop(Box::from_raw(handle));
    }
}

/** Libera una stringa JSON restituita dalle API FFI di ATLAS. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_string_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(CString::from_raw(ptr));
    }
}

// ============================================================================
// 4. Endpoint C-ABI per Android Auto & Amazon Vega OS
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_quick_ask_json(
    handle: *const AtlasHandle,
    prompt_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(prompt) = str_from_ptr(prompt_utf8).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return json_error_ptr("Prompt mancante o vuoto");
    };
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    let res = rt.block_on(core.quick_ask(&prompt, None));
    serialize_json_ptr(&res)
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_car_cards_json(handle: *const AtlasHandle) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    serialize_json_ptr(&core.get_car_cards())
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_settings_json(
    handle: *const AtlasHandle,
    force_refresh: bool,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    let res = rt.block_on(core.get_settings(force_refresh));
    serialize_json_ptr(&res)
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_save_settings_json(
    handle: *const AtlasHandle,
    patch_json_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let raw_patch = str_from_ptr(patch_json_utf8).unwrap_or_else(|| "{}".to_string());
    let patch: Value = match serde_json::from_str(&raw_patch) {
        Ok(v) => v,
        Err(e) => return json_error_ptr(&format!("JSON patch non valido: {e}")),
    };
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    let res = rt.block_on(core.save_settings(patch));
    serialize_json_ptr(&res)
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_sync_models_json(
    handle: *const AtlasHandle,
    force_refresh: bool,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    let res = rt.block_on(core.sync_models(force_refresh));
    serialize_json_ptr(&res)
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_weather_json(
    handle: *const AtlasHandle,
    params_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let params = str_from_ptr(params_utf8).unwrap_or_default();
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    let res = rt.block_on(core.get_weather(&params));
    serialize_json_ptr(&res)
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_memory_json(handle: *const AtlasHandle) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    serialize_json_ptr(&core.get_memory())
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_add_memory_json(
    handle: *const AtlasHandle,
    testo_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(testo) = str_from_ptr(testo_utf8).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return json_error_ptr("Testo annotazione vuoto");
    };
    serialize_json_ptr(&core.add_memory(&testo))
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_delete_memory_json(
    handle: *const AtlasHandle,
    fatto_id: u64,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    core.delete_memory(fatto_id);
    into_raw_c_string("{\"ok\":true}".to_string())
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_stats_json(handle: *const AtlasHandle) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    serialize_json_ptr(&core.get_stats())
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_notifications_json(
    handle: *const AtlasHandle,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    serialize_json_ptr(&core.get_notifications())
}

#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_synthesize_tts_b64_json(
    handle: *const AtlasHandle,
    text_utf8: *const c_char,
    voice_opt_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(text) = str_from_ptr(text_utf8).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return json_error_ptr("Testo TTS vuoto");
    };
    let voice_opt = str_from_ptr(voice_opt_utf8)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };

    match rt.block_on(core.synthesize_tts(&text, voice_opt.as_deref())) {
        Ok(wav_bytes) => {
            let b64 = base64::engine::general_purpose::STANDARD.encode(wav_bytes);
            into_raw_c_string(
                json!({
                    "ok": true,
                    "mimetype": "audio/wav",
                    "audio_b64": b64,
                })
                .to_string(),
            )
        }
        Err(e) => json_error_ptr(&e.to_string()),
    }
}

/** Esegue una chat completa tramite `stream_chat` aggregando fonti, delta e stato finale JSON. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_chat_json(
    handle: *const AtlasHandle,
    message_utf8: *const c_char,
    weather_json_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(message) = str_from_ptr(message_utf8).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return json_error_ptr("Messaggio chat mancante o vuoto");
    };
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };

    let weather_ctx = parse_optional_json::<WeatherData>(weather_json_utf8);
    let mut accum_text = String::new();
    let mut meta_fonti: Option<Vec<FonteWeb>> = None;
    let mut meta_steps: Option<Vec<AgentPlanStep>> = None;
    let mut final_done: Option<StreamEvent> = None;
    let mut final_err: Option<String> = None;

    rt.block_on(core.stream_chat(&message, weather_ctx, |evt| {
        match evt.event_type.as_str() {
            "delta" => {
                if let Some(t) = evt.text {
                    accum_text.push_str(&t);
                }
            }
            "meta" => {
                if evt.fonti.is_some() {
                    meta_fonti = evt.fonti;
                }
                if evt.agent_steps.is_some() {
                    meta_steps = evt.agent_steps;
                }
            }
            "error" => {
                final_err = evt.message.or(evt.text);
            }
            "done" => {
                final_done = Some(evt);
            }
            _ => {}
        }
    }));

    if let Some(done) = final_done {
        let risposta = done.risposta.unwrap_or(accum_text);
        let payload = json!({
            "ok": true,
            "risposta": risposta,
            "fonti": done.fonti.or(meta_fonti).unwrap_or_default(),
            "azione": done.azione,
            "pending_action": done.pending_action,
            "agent_steps": done.agent_steps.or(meta_steps).unwrap_or_default(),
            "nome_utente": done.nome_utente,
            "fallback_stage": done.fallback_stage,
            "slm_prompt": done.slm_prompt,
            "ai_stage": done.ai_stage,
            "ai_provider_label": done.ai_provider_label,
        });
        return into_raw_c_string(payload.to_string());
    }

    if let Some(err) = final_err {
        return json_error_ptr(&err);
    }

    let payload = json!({
        "ok": true,
        "risposta": accum_text,
        "fonti": meta_fonti.unwrap_or_default(),
        "azione": Value::Null,
        "pending_action": Value::Null,
        "agent_steps": meta_steps.unwrap_or_default(),
    });
    into_raw_c_string(payload.to_string())
}

/** Restituisce suggerimenti citta' meteo tramite geocoding Open-Meteo. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_suggest_cities_json(
    handle: *const AtlasHandle,
    query_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let query = str_from_ptr(query_utf8).unwrap_or_default();
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    let res = rt.block_on(core.suggest_cities(&query));
    serialize_json_ptr(&res)
}

/** Verifica la raggiungibilita' di Ollama o di un nodo AI locale LAN configurato. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_probe_local_ai_json(
    handle: *const AtlasHandle,
    url_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let url_opt = str_from_ptr(url_utf8)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    let res = rt.block_on(core.probe_local_ai(url_opt.as_deref()));
    serialize_json_ptr(&res)
}

/** Restituisce guida hardware, modelli raccomandati e nodi Mesh LAN per AI locale. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_local_ai_guide_json(
    handle: *const AtlasHandle,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    let res = rt.block_on(core.get_local_ai_guide());
    serialize_json_ptr(&res)
}

/** Restituisce le informazioni di pairing P2P ATLAS Mesh e la lista dei peer configurati. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_mesh_info_json(
    handle: *const AtlasHandle,
    primary_url_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let primary_url = str_from_ptr(primary_url_utf8).unwrap_or_default();
    serialize_json_ptr(&core.get_mesh_info(&primary_url))
}

/** Rigenera il PIN temporaneo locale di pairing per ATLAS Mesh. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_regenerate_mesh_pin_json(
    handle: *const AtlasHandle,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    serialize_json_ptr(&core.regenerate_mesh_pin())
}

/** Esegue auto-discovery mDNS Wi-Fi di nodi ATLAS Mesh e Ollama LAN (`Vec<MeshLanDiscoveryCandidate>`). */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_discover_mesh_lan_json(
    handle: *const AtlasHandle,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    serialize_json_ptr(&rt.block_on(core.discover_mesh_lan_candidates()))
}

/** Salva o aggiorna un peer ATLAS Mesh e restituisce l'elenco aggiornato. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_upsert_mesh_peer_json(
    handle: *const AtlasHandle,
    input_json_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(input) = parse_optional_json::<MeshPeerInput>(input_json_utf8) else {
        return json_error_ptr("Payload MeshPeerInput JSON non valido o mancante");
    };
    match core.upsert_mesh_peer(input) {
        Ok(peers) => serialize_json_ptr(&peers),
        Err(e) => json_error_ptr(&e.to_string()),
    }
}

/** Elimina un peer ATLAS Mesh per ID e restituisce l'elenco aggiornato. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_delete_mesh_peer_json(
    handle: *const AtlasHandle,
    peer_id_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(peer_id) = str_from_ptr(peer_id_utf8).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return json_error_ptr("ID peer Mesh mancante o vuoto");
    };
    match core.delete_mesh_peer(&peer_id) {
        Ok(peers) => serialize_json_ptr(&peers),
        Err(e) => json_error_ptr(&e.to_string()),
    }
}

/** Esegue una sincronizzazione P2P verso il peer ATLAS Mesh specificato. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_sync_mesh_peer_json(
    handle: *const AtlasHandle,
    peer_id_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(peer_id) = str_from_ptr(peer_id_utf8).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return json_error_ptr("ID peer Mesh mancante o vuoto");
    };
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    let res = rt.block_on(core.sync_mesh_peer(&peer_id));
    serialize_json_ptr(&res)
}

/** Restituisce stato, abitudini e briefing del motore proattivo. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_proactive_state_json(
    handle: *const AtlasHandle,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    serialize_json_ptr(&core.get_proactive_state())
}

/** Salva le preferenze del motore proattivo e restituisce lo stato aggiornato. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_save_proactive_prefs_json(
    handle: *const AtlasHandle,
    prefs_json_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(prefs) = parse_optional_json::<ProactivePreferences>(prefs_json_utf8) else {
        return json_error_ptr("Payload ProactivePreferences JSON non valido o mancante");
    };
    serialize_json_ptr(&core.save_proactive_prefs(prefs))
}

/** Valuta regole e briefing proattivi utilizzando l'eventuale contesto meteo JSON. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_evaluate_proactive_json(
    handle: *const AtlasHandle,
    weather_json_utf8: *const c_char,
    force_briefing: bool,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let Some(rt) = shared_runtime() else {
        return json_error_ptr("Runtime Tokio non disponibile");
    };
    let weather_ctx = parse_optional_json::<WeatherData>(weather_json_utf8);
    let res = rt.block_on(core.evaluate_proactive(weather_ctx, force_briefing));
    serialize_json_ptr(&res)
}

/** Chiude/archivia un alert proattivo per ID mantenendo la deduplicazione giornaliera. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_dismiss_proactive_alert_json(
    handle: *const AtlasHandle,
    alert_id_utf8: *const c_char,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    let alert_id = str_from_ptr(alert_id_utf8).unwrap_or_default();
    serialize_json_ptr(&core.dismiss_proactive_alert(&alert_id))
}

/** Azzera i contatori locali delle abitudini proattive. */
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_reset_proactive_habits_json(
    handle: *const AtlasHandle,
) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    serialize_json_ptr(&core.reset_proactive_habits())
}

// ============================================================================
// 5. Unit Test FFI C-ABI
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn read_and_free(ptr: *mut c_char) -> Value {
        assert!(!ptr.is_null());
        let txt = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
        unsafe { atlas_ffi_string_free(ptr) };
        serde_json::from_str(&txt).expect("JSON FFI valido")
    }

    #[test]
    fn test_ciclo_vita_ffi_e_schede_auto() {
        let dir = std::env::temp_dir().join(format!("atlas_ffi_test_{}", std::process::id()));
        let dir_c = CString::new(dir.to_string_lossy().as_ref()).expect("CString dir");

        unsafe {
            let handle = atlas_ffi_init(dir_c.as_ptr());
            assert!(!handle.is_null());

            let nota_c = CString::new("Promemoria tagliando auto").expect("CString nota");
            let added = read_and_free(atlas_ffi_add_memory_json(handle, nota_c.as_ptr()));
            assert_eq!(added["testo"], "Promemoria tagliando auto");

            let mem = read_and_free(atlas_ffi_get_memory_json(handle));
            assert_eq!(mem["fatti"].as_array().map(Vec::len), Some(1));

            let cards = read_and_free(atlas_ffi_get_car_cards_json(handle));
            let cards_arr = cards["cards"].as_array().expect("cards array");
            assert!(cards_arr
                .iter()
                .any(|c| c["sottotitolo"].as_str().unwrap_or("").contains("tagliando auto")));

            let stats = read_and_free(atlas_ffi_get_stats_json(handle));
            assert!(stats["cpu"].as_f64().is_some());

            let prompt_c = CString::new("Ciao ATLAS").expect("CString prompt");
            let ask = read_and_free(atlas_ffi_quick_ask_json(handle, prompt_c.as_ptr()));
            assert_eq!(ask["ok"], false);
            assert!(ask["risposta"].as_str().unwrap_or("").contains("API Key"));

            atlas_ffi_free(handle);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_sicurezza_puntatori_nulli() {
        unsafe {
            let err_null_handle = read_and_free(atlas_ffi_get_car_cards_json(std::ptr::null()));
            assert_eq!(err_null_handle["ok"], false);

            let dir = std::env::temp_dir().join(format!("atlas_ffi_null_{}", std::process::id()));
            let dir_c = CString::new(dir.to_string_lossy().as_ref()).expect("CString dir");
            let handle = atlas_ffi_init(dir_c.as_ptr());

            let err_prompt = read_and_free(atlas_ffi_quick_ask_json(handle, std::ptr::null()));
            assert_eq!(err_prompt["ok"], false);

            let err_nota = read_and_free(atlas_ffi_add_memory_json(handle, std::ptr::null()));
            assert_eq!(err_nota["ok"], false);

            atlas_ffi_free(handle);
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn test_parita_local_ai_mesh_proactive_e_chat_ffi() {
        let dir = std::env::temp_dir().join(format!("atlas_ffi_v52_{}", std::process::id()));
        let dir_c = CString::new(dir.to_string_lossy().as_ref()).expect("CString dir");

        unsafe {
            let handle = atlas_ffi_init(dir_c.as_ptr());
            assert!(!handle.is_null());

            let guide = read_and_free(atlas_ffi_get_local_ai_guide_json(handle));
            assert!(!guide["recommended_model"].as_str().unwrap_or("").is_empty());
            assert!(guide["mesh_nodes"].is_array());

            let bad_url = CString::new("http://127.0.0.1:1").expect("CString url");
            let probe = read_and_free(atlas_ffi_probe_local_ai_json(handle, bad_url.as_ptr()));
            assert_eq!(probe["ok"], false);

            let mesh_url = CString::new("http://192.168.1.10:3000").expect("CString mesh");
            let mesh_info = read_and_free(atlas_ffi_get_mesh_info_json(handle, mesh_url.as_ptr()));
            assert!(mesh_info["pairing_pin"].as_str().map(str::len).unwrap_or(0) >= 6);

            let peer_in = CString::new(
                r#"{"name":"PC Studio","endpoint_url":"http://192.168.1.50:47821","pairing_pin":"12345678"}"#,
            )
            .expect("CString peer");
            let peers = read_and_free(atlas_ffi_upsert_mesh_peer_json(handle, peer_in.as_ptr()));
            let peer_arr = peers.as_array().expect("peers array");
            assert_eq!(peer_arr.len(), 1);
            let peer_id = peer_arr[0]["id"].as_str().expect("peer id");
            let peer_id_c = CString::new(peer_id).expect("CString peer id");
            let peers_after = read_and_free(atlas_ffi_delete_mesh_peer_json(handle, peer_id_c.as_ptr()));
            assert_eq!(peers_after.as_array().map(Vec::len), Some(0));

            let proactive = read_and_free(atlas_ffi_get_proactive_state_json(handle));
            assert!(proactive["habits"].is_object());
            let evaluated = read_and_free(atlas_ffi_evaluate_proactive_json(handle, std::ptr::null(), true));
            assert!(evaluated["state"].is_object());

            let msg_c = CString::new("ciao").expect("CString msg");
            let chat = read_and_free(atlas_ffi_chat_json(handle, msg_c.as_ptr(), std::ptr::null()));
            assert!(chat["risposta"].as_str().is_some());

            atlas_ffi_free(handle);
            let _ = fs::remove_dir_all(&dir);
        }
    }
}
