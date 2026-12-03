//! ATLAS FFI - Esposizione C-ABI Sicura del Core Condiviso `atlas-core`
//!
//! Fornisce funzioni `extern "C"` prive di dipendenze WebView/Tauri per collegare
//! direttamente Android Auto (JNI Kotlin) e Amazon Vega OS (TurboModule C++)
//! a un unico runtime Rust senza limiti CORS.

use atlas_core::AtlasCore;
use base64::Engine;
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
}
