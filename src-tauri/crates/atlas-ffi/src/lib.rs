//! ATLAS FFI - Esposizione C-ABI Sicura del Core Condiviso `atlas-core`
//!
//! # Ruolo del modulo
//! Questo crate funge da adattatore C-ABI (`extern "C"`) sopra `atlas-core`,
//! esponendo un insieme piatto di funzioni sincrone che scambiano stringhe JSON
//! UTF-8 e non richiedono alcuna dipendenza da WebView, Tauri o framework UI.
//!
//! # Architettura e flusso dati
//! 1. Il runtime nativo chiamante (Android Auto tramite JNI Kotlin oppure
//!    Amazon Vega OS tramite TurboModule C++17) invoca `atlas_ffi_init` passando
//!    la directory dati persistente del dispositivo.
//! 2. La libreria restituisce un puntatore opaco `*mut AtlasHandle` che racchiude
//!    l'istanza di `AtlasCore` condivisa fra tutte le chiamate successive.
//! 3. Ogni endpoint `atlas_ffi_*_json` converte gli argomenti C in `&str` / tipi
//!    Rust tipizzati, esegue eventuali future asincrone sul `Runtime` Tokio
//!    globale tramite `block_on` e serializza l'esito in una `CString` JSON
//!    allocata sull'heap Rust.
//! 4. Il chiamante legge la stringa UTF-8 restituita e DEVE liberarla con
//!    `atlas_ffi_string_free`; a fine ciclo di vita rilascia l'handle con
//!    `atlas_ffi_free`.
//!
//! # Componenti principali
//! - `AtlasHandle`: handle opaco proprietario di `AtlasCore`.
//! - `shared_runtime`: singleton `OnceLock<Option<Runtime>>` per il runtime Tokio.
//! - Helper di marshalling C <-> Rust (`str_from_ptr`, `into_raw_c_string`,
//!   `json_error_ptr`, `serialize_json_ptr`, `core_ref`, `parse_optional_json`).
//! - Funzioni di ciclo di vita memoria (`atlas_ffi_init`, `atlas_ffi_free`,
//!   `atlas_ffi_string_free`).
//! - Endpoint JSON completi per chat, quick-ask, schede auto, impostazioni,
//!   modelli AI, meteo, memoria, statistiche, notifiche, TTS WAV base64,
//!   AI locale, ATLAS Mesh P2P e motore proattivo.
//!
//! # Dipendenze rilevanti
//! - `atlas_core`: logica di dominio condivisa (SQLite, Vault AES-256-GCM, HTTP).
//! - `tokio`: runtime asincrono multi-thread condiviso per eseguire I/O di rete.
//! - `serde` / `serde_json`: serializzazione/deserializzazione payload JSON.
//! - `base64`: codifica dei byte WAV generati dalla sintesi vocale TTS.
//!
//! # Vincoli di sicurezza, ownership e piattaforma
//! - **Ownership memoria FFI**: ogni `*mut c_char` restituito dalle funzioni
//!   `atlas_ffi_*_json` e' di proprieta' esclusiva di Rust finche' il chiamante
//!   non lo riconsegna una sola volta a `atlas_ffi_string_free`. Non usare mai
//!   `free()` del runtime C sul puntatore restituito (rischio mismatch allocatore).
//! - **Puntatori nulli e NUL interni**: tutti gli ingressi vengono controllati
//!   con `is_null()` prima di qualunque dereferenziazione; eventuali byte `\0`
//!   interni alle risposte vengono rimossi prima di costruire la `CString` cosi'
//!   da evitare errori di terminazione o panic oltre il confine FFI.
//! - **Errori strutturati**: gli errori non attraversano mai il confine C come
//!   eccezioni/panic, ma vengono sempre restituiti come JSON `{"ok":false,"error":"..."}`.
//! - **CORS**: essendo chiamate native dirette in-process, aggirano completamente
//!   i limiti CORS tipici delle WebView.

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

/// Handle opaco esposto verso C/C++/Kotlin che mantiene in vita `AtlasCore`.
///
/// Il contenuto della struct non e' visibile dal lato C (`typedef struct AtlasHandle AtlasHandle;`):
/// in questo modo il layout di memoria resta incapsulato in Rust e il chiamante
/// manipola esclusivamente il puntatore restituito da `atlas_ffi_init`.
///
/// # Campi
/// - `core`: istanza di `AtlasCore` legata alla directory dati del dispositivo
///   (`atlas.db`, `vault.enc` e configurazioni locali).
pub struct AtlasHandle {
    core: AtlasCore,
}

/// Restituisce il riferimento `'static` al `Runtime` Tokio condiviso dall'intero processo.
///
/// L'inizializzazione avviene una sola volta tramite `OnceLock`, evitando di
/// ricreare thread pool Tokio a ogni chiamata FFI (che degraderebbe prestazioni
/// e consumo di memoria su dispositivi mobili/embedded come Android Auto e Vega OS).
///
/// # Valore restituito
/// - `Some(&'static Runtime)` se il runtime Tokio e' stato inizializzato correttamente.
/// - `None` nel raro caso in cui il sistema operativo rifiuti la creazione del runtime
///   (es. esaurimento thread/risorse); i chiamanti gestiscono il caso restituendo un
///   errore JSON controllato senza panic.
fn shared_runtime() -> Option<&'static Runtime> {
    static RT: OnceLock<Option<Runtime>> = OnceLock::new();
    // La closure viene eseguita una sola volta alla prima invocazione FFI asincrona.
    RT.get_or_init(|| Runtime::new().ok()).as_ref()
}

// ============================================================================
// 2. Helper Conversione C <-> UTF-8 / JSON
// ============================================================================

/// Converte un puntatore C terminato da NUL in una `String` Rust di proprieta'.
///
/// # Parametri
/// - `ptr`: puntatore `*const c_char` fornito dal chiamante (puo' essere nullo).
///
/// # Valore restituito
/// - `None` se `ptr` e' nullo.
/// - `Some(String)` con il testo decodificato in UTF-8 lossy (eventuali sequenze
///   di byte non valide vengono sostituite con `U+FFFD` per evitare UB o panic).
///
/// # Safety
/// Il chiamante deve garantire che un puntatore non nullo punti a una stringa C
/// valida, leggibile e terminata da `\0` per tutta la durata della chiamata.
fn str_from_ptr(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // Conversione borrow temporanea: il buffer originale rimane di proprieta' del chiamante.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    Some(cstr.to_string_lossy().into_owned())
}

/// Trasferisce una `String` Rust in un buffer C allocato sull'heap Rust (`*mut c_char`).
///
/// # Parametri
/// - `text`: stringa da restituire al chiamante C/C++/Kotlin.
///
/// # Valore restituito
/// Puntatore valido, non nullo e terminato da `\0` che il chiamante deve
/// liberare esattamente una volta con `atlas_ffi_string_free`.
///
/// # Casi limite e scelte difensive
/// Eventuali caratteri `\0` interni impedirebbero a `CString::new` di riuscire:
/// vengono eliminati preventivamente. Se la conversione dovesse comunque fallire,
/// viene restituito un payload JSON di errore statico garantito valido.
fn into_raw_c_string(text: String) -> *mut c_char {
    // Rimuove eventuali byte NUL incorporati che troncherebbero la stringa lato C.
    let clean = text.replace('\0', "");
    match CString::new(clean) {
        Ok(cs) => cs.into_raw(),
        Err(_) => CString::new("{\"ok\":false,\"error\":\"Errore serializzazione CString\"}")
            .expect("CString fallback valido")
            .into_raw(),
    }
}

/// Costruisce un payload JSON di errore standard `{"ok":false,"error":msg}` lato FFI.
///
/// # Parametri
/// - `msg`: descrizione leggibile dell'errore destinata al client nativo o ai log.
///
/// # Valore restituito
/// Stringa C allocata in Rust da liberare con `atlas_ffi_string_free`.
fn json_error_ptr(msg: &str) -> *mut c_char {
    let body = json!({
        "ok": false,
        "error": msg,
    });
    into_raw_c_string(body.to_string())
}

/// Serializza un valore `Serialize` in JSON e ne trasferisce la proprieta' al chiamante C.
///
/// # Parametri
/// - `value`: riferimento al dato prodotto da `atlas-core`.
///
/// # Valore restituito
/// Puntatore `*mut c_char` contenente il JSON serializzato oppure, in caso di
/// fallimento di `serde_json::to_string`, un JSON di errore standardizzato.
/// In entrambi i casi il puntatore va liberato tramite `atlas_ffi_string_free`.
fn serialize_json_ptr<T: Serialize>(value: &T) -> *mut c_char {
    match serde_json::to_string(value) {
        Ok(s) => into_raw_c_string(s),
        Err(e) => json_error_ptr(&format!("Errore serializzazione JSON: {e}")),
    }
}

/// Valida un puntatore `AtlasHandle` e ne estrae un riferimento condiviso a `AtlasCore`.
///
/// # Parametri
/// - `handle`: puntatore opaco ricevuto dalla funzione C-ABI.
///
/// # Valore restituito
/// - `Ok(&'a AtlasCore)` se il puntatore non e' nullo.
/// - `Err(*mut c_char)` contenente un JSON di errore gia' allocato se `handle` e' nullo,
///   cosi' da poterlo restituire immediatamente al chiamante con early-return.
///
/// # Safety
/// La funzione e' `unsafe` perche' assume che un puntatore non nullo sia stato
/// creato da `atlas_ffi_init`, sia ancora valido (non ancora liberato da
/// `atlas_ffi_free`) e rispetti il lifetime `'a` della chiamata corrente.
unsafe fn core_ref<'a>(handle: *const AtlasHandle) -> Result<&'a AtlasCore, *mut c_char> {
    if handle.is_null() {
        return Err(json_error_ptr("Handle AtlasHandle nullo"));
    }
    Ok(&(*handle).core)
}

/// Deserializza un argomento JSON opzionale proveniente da un puntatore C.
///
/// # Parametri
/// - `ptr`: puntatore `*const c_char` potenzialmente nullo, vuoto o malformato.
///
/// # Valore restituito
/// `Some(T)` se il puntatore contiene JSON valido compatibile con `T`;
/// `None` se `ptr` e' nullo, contiene solo spazi oppure non e' deserializzabile.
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

/// Inizializza `AtlasCore` nella directory dati specificata (fallback su temp dir).
///
/// # Parametri
/// - `data_dir_utf8`: percorso assoluto UTF-8 della directory dati persistente
///   (es. `context.filesDir` su Android). Se nullo o vuoto, ripiega su
///   `<temp_dir>/atlas_data` per consentire test e inizializzazioni di emergenza.
///
/// # Valore restituito
/// Puntatore opaco `*mut AtlasHandle` allocato su heap Rust (`Box::into_raw`).
/// Il chiamante e' responsabile di deallocarlo esattamente una volta tramite
/// `atlas_ffi_free` al termine della sessione.
///
/// # Effetti collaterali
/// Prepara il contesto di persistenza locale (`atlas.db`, `vault.enc`, ecc.)
/// gestito internamente da `AtlasCore::new`.
///
/// # Safety
/// `data_dir_utf8`, se non nullo, deve puntare a una stringa C valida terminata da `\0`.
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_init(data_dir_utf8: *const c_char) -> *mut AtlasHandle {
    // Ripulisce eventuali spazi esterni; se assente o vuoto usa una directory temporanea dedicata.
    let dir = str_from_ptr(data_dir_utf8)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("atlas_data"));

    Box::into_raw(Box::new(AtlasHandle {
        core: AtlasCore::new(dir),
    }))
}

/// Libera l'handle `AtlasHandle` precedentemente allocato da `atlas_ffi_init`.
///
/// # Parametri
/// - `handle`: puntatore opaco da distruggere. Se e' nullo l'operazione e' un no-op sicuro.
///
/// # Effetti collaterali
/// Esegue il drop completo di `AtlasCore` e rilascia la memoria heap associata.
///
/// # Safety
/// Non chiamare mai due volte sullo stesso puntatore (double-free) ne' utilizzare
/// `handle` in chiamate concorrenti o successive alla liberazione (use-after-free).
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_free(handle: *mut AtlasHandle) {
    if !handle.is_null() {
        drop(Box::from_raw(handle));
    }
}

/// Libera una stringa JSON UTF-8 restituita da una qualunque funzione `atlas_ffi_*_json`.
///
/// # Parametri
/// - `ptr`: puntatore restituito da `into_raw_c_string` / `atlas_ffi_*_json`.
///   Se e' nullo l'operazione e' un no-op sicuro.
///
/// # Safety
/// Deve essere invocata esattamente una volta per ogni puntatore restituito dalla
/// libreria e solo su puntatori originati dall'allocatore Rust di `atlas-ffi`.
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_string_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(CString::from_raw(ptr));
    }
}

// ============================================================================
// 4. Endpoint C-ABI per Android Auto & Amazon Vega OS
// ============================================================================

/// Esegue una domanda rapida ad ATLAS (`AtlasCore::quick_ask`) e restituisce il JSON `QuickAskResponse`.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `prompt_utf8`: testo della richiesta utente in UTF-8 (non nullo, non vuoto).
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (`atlas_ffi_string_free` richiesta) con la
/// risposta oppure `{"ok":false,"error":"..."}` se handle, prompt o runtime
/// Tokio non sono validi.
///
/// # Effetti collaterali
/// Esegue chiamate di rete verso il provider AI configurato sul runtime Tokio condiviso.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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
    // Blocca il thread chiamante finche' la future asincrona quick_ask completa.
    let res = rt.block_on(core.quick_ask(&prompt, None));
    serialize_json_ptr(&res)
}

/// Restituisce le schede essenziali pensate per la modalita' guida (`CarCardsPayload`).
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
/// Operazione sincrona: legge lo stato locale di `AtlasCore` senza chiamate di rete.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_car_cards_json(handle: *const AtlasHandle) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    serialize_json_ptr(&core.get_car_cards())
}

/// Restituisce le impostazioni complete con eventuale refresh del catalogo modelli (`ImpostazioniComplete`).
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `force_refresh`: se `true`, forza l'aggiornamento remoto dell'elenco modelli AI.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Effetti collaterali
/// Legge SQLite/Vault e, se richiesto, interroga via rete i provider configurati tramite Tokio.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Applica un patch JSON alle impostazioni correnti e restituisce `ImpostazioniComplete`.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `patch_json_utf8`: oggetto JSON parziale; se nullo viene interpretato come `{}`.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`) con
/// le impostazioni aggiornate oppure un errore JSON se il payload non e' valido.
///
/// # Effetti collaterali
/// Persiste le modifiche in `atlas.db` / `vault.enc` e puo' aggiornare i modelli via rete.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Sincronizza l'elenco dei modelli AI disponibili dai provider configurati (`CatalogoModelliAi`).
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `force_refresh`: ignora la cache locale e interroga nuovamente le API remote se `true`.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Recupera il meteo corrente e le previsioni tramite `AtlasCore::get_weather` (`WeatherData`).
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `params_utf8`: query di ricerca/coordinate accettata da `atlas-core` (vuota se nullo).
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Effetti collaterali
/// Esegue richieste HTTP verso il servizio meteo (es. Open-Meteo) sul runtime Tokio.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Restituisce annotazioni, cronologia corrente e chat archiviate (`MemoriaPayload`).
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_memory_json(handle: *const AtlasHandle) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    serialize_json_ptr(&core.get_memory())
}

/// Aggiunge una nuova annotazione alla memoria persistente locale e restituisce `FattoMemoria`.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `testo_utf8`: contenuto testuale dell'annotazione (non nullo, non vuoto dopo `trim`).
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Effetti collaterali
/// Scrive il nuovo fatto nella memoria persistente gestita da `AtlasCore`.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Elimina un'annotazione identificata da `fatto_id` nella memoria persistente.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `fatto_id`: identificativo numerico (`u64`) del fatto da rimuovere.
///
/// # Valore restituito
/// JSON statico `{"ok":true}` allocato in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Effetti collaterali
/// Aggiorna l'archivio persistente rimuovendo la voce richiesta, se presente.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Restituisce la telemetria hardware di sistema raccolta da `atlas-core` (`SystemStats`).
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
#[no_mangle]
pub unsafe extern "C" fn atlas_ffi_get_stats_json(handle: *const AtlasHandle) -> *mut c_char {
    let core = match core_ref(handle) {
        Ok(c) => c,
        Err(err_ptr) => return err_ptr,
    };
    serialize_json_ptr(&core.get_stats())
}

/// Restituisce l'elenco delle notifiche e dei log correnti (`NotifichePayload`).
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Sintetizza del testo in audio WAV tramite `AtlasCore::synthesize_tts` codificato in Base64.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `text_utf8`: testo da pronunciare (obbligatorio, non vuoto).
/// - `voice_opt_utf8`: nome voce opzionale; se nullo o vuoto usa il default di `AtlasCore`.
///
/// # Valore restituito
/// JSON `{"ok":true,"mimetype":"audio/wav","audio_b64":"..."}` oppure un errore JSON,
/// sempre allocato in Rust e da liberare con `atlas_ffi_string_free`.
///
/// # Effetti collaterali
/// Esegue una chiamata asincrona al servizio TTS remoto (es. Gemini TTS) su Tokio.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

    // Codifica il buffer binario WAV in Base64 standard per il trasporto JSON verso C++/Kotlin.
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

/// Esegue una chat completa tramite `stream_chat` aggregando fonti, delta e stato finale JSON.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `message_utf8`: messaggio utente in UTF-8 (non nullo, non vuoto).
/// - `weather_json_utf8`: JSON opzionale `WeatherData` per arricchire il contesto meteo.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`) con campi
/// unificati (`ok`, `risposta`, `fonti`, `azione`, `pending_action`, `agent_steps`,
/// metadati di fallback/stage AI).
///
/// # Flusso di aggregazione
/// L'API C-ABI e' sincrona e priva di callback persistenti: la funzione raccoglie
/// quindi tutti gli eventi `StreamEvent` emessi da `stream_chat` (`delta`, `meta`,
/// `error`, `done`) e restituisce una fotografia finale coerente privilegiando
/// l'evento `done`, poi `error`, infine il testo accumulato dai soli `delta`.
///
/// # Effetti collaterali
/// Esegue inferenza AI (locale o cloud), ricerca web eventuale e salvataggio cronologia.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

    // Contesto meteo facoltativo: un JSON vuoto o non valido viene semplicemente ignorato.
    let weather_ctx = parse_optional_json::<WeatherData>(weather_json_utf8);
    let mut accum_text = String::new();
    let mut meta_fonti: Option<Vec<FonteWeb>> = None;
    let mut meta_steps: Option<Vec<AgentPlanStep>> = None;
    let mut final_done: Option<StreamEvent> = None;
    let mut final_err: Option<String> = None;

    // Consuma lo stream asincrono trasformandolo in un risultato JSON atomico per C/Kotlin.
    rt.block_on(core.stream_chat(&message, weather_ctx, |evt| {
        match evt.event_type.as_str() {
            "delta" => {
                // Accumula i frammenti incrementali nel caso `done` non includa `risposta`.
                if let Some(t) = evt.text {
                    accum_text.push_str(&t);
                }
            }
            "meta" => {
                // Conserva fonti e step dell'agente emessi prima della conclusione dello stream.
                if evt.fonti.is_some() {
                    meta_fonti = evt.fonti;
                }
                if evt.agent_steps.is_some() {
                    meta_steps = evt.agent_steps;
                }
            }
            "error" => {
                // Memorizza l'ultimo messaggio di errore disponibile tra `message` e `text`.
                final_err = evt.message.or(evt.text);
            }
            "done" => {
                final_done = Some(evt);
            }
            _ => {}
        }
    }));

    // Caso principale: stream terminato regolarmente con evento `done`.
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

    // Secondo caso: nessun `done`, ma errore esplicito ricevuto dallo stream.
    if let Some(err) = final_err {
        return json_error_ptr(&err);
    }

    // Fallback difensivo: restituisce almeno testo e metadati accumulati senza perdere la risposta.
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

/// Restituisce suggerimenti citta' meteo tramite geocoding Open-Meteo (`Vec<WeatherSuggestion>`).
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `query_utf8`: testo parziale del nome citta' (vuoto se puntatore nullo).
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Verifica la raggiungibilita' di Ollama o di un nodo AI locale LAN configurato.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `url_utf8`: URL HTTP opzionale del nodo da testare; se nullo o vuoto usa
///   l'endpoint predefinito salvato nelle impostazioni di `AtlasCore`.
///
/// # Valore restituito
/// Stringa JSON `LocalAiProbeResult` allocata in Rust (`atlas_ffi_string_free` richiesta).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Restituisce guida hardware, modelli raccomandati e nodi Mesh LAN per AI locale.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
///
/// # Valore restituito
/// Stringa JSON `LocalAiGuide` allocata in Rust (`atlas_ffi_string_free` richiesta).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Restituisce le informazioni di pairing P2P ATLAS Mesh e la lista dei peer configurati.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `primary_url_utf8`: URL primario opzionale annunciato nel payload QR di pairing.
///
/// # Valore restituito
/// Stringa JSON `MeshPairingInfo` allocata in Rust (`atlas_ffi_string_free` richiesta).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Rigenera il PIN temporaneo locale di pairing per ATLAS Mesh.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
///
/// # Valore restituito
/// Stringa JSON `MeshPairingInfo` aggiornata, allocata in Rust (`atlas_ffi_string_free` richiesta).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Esegue auto-discovery mDNS Wi-Fi di nodi ATLAS Mesh e Ollama LAN (`Vec<MeshLanDiscoveryCandidate>`).
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Effetti collaterali
/// Esegue scansione di rete locale (mDNS) sul runtime Tokio condiviso.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Salva o aggiorna un peer ATLAS Mesh e restituisce l'elenco aggiornato.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `input_json_utf8`: payload JSON serializzato di `MeshPeerInput`.
///
/// # Valore restituito
/// JSON `Vec<MeshPeerConfig>` oppure errore JSON se payload mancante/malformato
/// o se la validazione in `atlas-core` fallisce. Da liberare con `atlas_ffi_string_free`.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Elimina un peer ATLAS Mesh per ID e restituisce l'elenco aggiornato.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `peer_id_utf8`: identificativo del peer da eliminare (non nullo, non vuoto).
///
/// # Valore restituito
/// JSON `Vec<MeshPeerConfig>` aggiornato oppure errore JSON, allocato in Rust
/// (da liberare con `atlas_ffi_string_free`).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Esegue una sincronizzazione P2P verso il peer ATLAS Mesh specificato.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `peer_id_utf8`: identificativo del peer target (non nullo, non vuoto).
///
/// # Valore restituito
/// JSON `MeshSyncResult` oppure errore JSON, allocato in Rust (`atlas_ffi_string_free` richiesta).
///
/// # Effetti collaterali
/// Esegue traffico HTTP/LAN cifrato o autenticato tramite PIN verso il nodo peer.
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Restituisce stato, abitudini e briefing del motore proattivo (`ProactiveState`).
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Salva le preferenze del motore proattivo e restituisce lo stato aggiornato.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `prefs_json_utf8`: JSON serializzato `ProactivePreferences`.
///
/// # Valore restituito
/// JSON `ProactiveState` aggiornato oppure errore JSON se il payload non e' valido,
/// allocato in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Valuta regole e briefing proattivi utilizzando l'eventuale contesto meteo JSON.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `weather_json_utf8`: JSON opzionale `WeatherData` (nullo o vuoto se assente).
/// - `force_briefing`: se `true`, rigenera il briefing anche se gia' mostrato oggi.
///
/// # Valore restituito
/// JSON `ProactiveEvaluateResponse` allocato in Rust (`atlas_ffi_string_free` richiesta).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Chiude/archivia un alert proattivo per ID mantenendo la deduplicazione giornaliera.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
/// - `alert_id_utf8`: identificativo dell'alert da archiviare (stringa vuota se nullo).
///
/// # Valore restituito
/// JSON `ProactiveState` aggiornato, allocato in Rust (`atlas_ffi_string_free` richiesta).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

/// Azzera i contatori locali delle abitudini proattive e restituisce `ProactiveState`.
///
/// # Parametri
/// - `handle`: handle valido creato da `atlas_ffi_init`.
///
/// # Valore restituito
/// Stringa JSON allocata in Rust (da liberare con `atlas_ffi_string_free`).
///
/// # Safety
/// - `handle`, se richiesto e non nullo, deve provenire da `atlas_ffi_init` ed essere ancora valido (non liberato da `atlas_ffi_free`).
/// - Eventuali puntatori `*const c_char`, se non nulli, devono puntare a stringhe C UTF-8 valide e terminate da `\0`.
/// - Il puntatore JSON restituito deve essere liberato esattamente una volta tramite `atlas_ffi_string_free`.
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

    /// Helper di test che verifica non-nullita', decodifica il JSON e libera il buffer Rust.
    fn read_and_free(ptr: *mut c_char) -> Value {
        assert!(!ptr.is_null());
        let txt = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
        unsafe { atlas_ffi_string_free(ptr) };
        serde_json::from_str(&txt).expect("JSON FFI valido")
    }

    /// Verifica il ciclo di vita completo dell'handle, la memoria persistente, le schede auto e `quick_ask`.
    #[test]
    fn test_ciclo_vita_ffi_e_schede_auto() {
        // Directory isolata per evitare interferenze tra processi di test paralleli.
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

            // Senza API Key configurata ci si aspetta un errore controllato che cita "API Key".
            let prompt_c = CString::new("Ciao ATLAS").expect("CString prompt");
            let ask = read_and_free(atlas_ffi_quick_ask_json(handle, prompt_c.as_ptr()));
            assert_eq!(ask["ok"], false);
            assert!(ask["risposta"].as_str().unwrap_or("").contains("API Key"));

            atlas_ffi_free(handle);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    /// Verifica che handle nulli e stringhe nulle producano errori JSON sicuri senza panic o crash.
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

    /// Verifica la parita' funzionale FFI per AI locale, gestione peer Mesh, motore proattivo e chat.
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

            // Porta 1 su loopback: attesa connessione rifiutata per verificare l'esito negativo pulito.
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
