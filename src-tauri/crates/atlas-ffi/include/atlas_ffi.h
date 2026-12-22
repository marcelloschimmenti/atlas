/**
 * ATLAS FFI - Intestazione C99 / C++17 per Runtime Nativi (Android Auto & Vega OS)
 *
 * Ruolo del file:
 *   Dichiara il contratto ABI pubblico (`extern "C"`) esportato dalla libreria
 *   statica/dinamica Rust `atlas-ffi` (`libatlas_ffi.a` / `libatlas_ffi.so`),
 *   permettendo a client C, C++17 (TurboModule Amazon Vega OS / Kepler) e JNI
 *   Kotlin (Android Auto) di interrogare il core condiviso `atlas-core`.
 *
 * Architettura e flusso dati:
 *   Il chiamante inizializza una volta un handle opaco `AtlasHandle*` tramite
 *   `atlas_ffi_init`, richiama gli endpoint sincroni `atlas_ffi_*_json` passando
 *   stringhe UTF-8 terminate da `\0` e riceve in risposta un buffer JSON UTF-8.
 *
 * Regole di ownership e sicurezza memoria:
 *   1. Ogni puntatore `char*` restituito dalle funzioni `atlas_ffi_*_json` e'
 *      allocato sull'heap Rust e DEVE essere liberato dal chiamante esattamente
 *      una volta tramite `atlas_ffi_string_free(ptr)` (mai con `free()` C).
 *   2. L'handle `AtlasHandle*` deve essere distrutto con `atlas_ffi_free(handle)`
 *      solo dopo la conclusione di tutte le chiamate in corso.
 *   3. I puntatori di ingresso nulli vengono gestiti in modo sicuro lato Rust
 *      restituendo `{"ok":false,"error":"..."}` oppure usando un valore di default
 *      dove documentato; `atlas_ffi_free` e `atlas_ffi_string_free` accettano `NULL`.
 *   4. Tutte le chiamate potenzialmente lente (rete, AI, TTS, mDNS) sono bloccanti
 *      sul `Runtime` Tokio condiviso: invocarle sempre fuori dal thread UI.
 *
 * Dipendenze rilevanti:
 *   Standard C99 `<stdbool.h>` e `<stdint.h>` per garantire compatibilita' ABI
 *   uniforme fra compilatori C, C++17 e toolchains NDK/Kepler.
 */

#ifndef ATLAS_FFI_H
#define ATLAS_FFI_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// ============================================================================
// 1. Tipi Opachi & Ciclo di Vita Handle
// ============================================================================

/**
 * Handle opaco thread-safe al motore unificato `AtlasCore`.
 * Il layout interno e' gestito esclusivamente dal codice Rust di `atlas-ffi`.
 */
typedef struct AtlasHandle AtlasHandle;

/**
 * Inizializza `AtlasCore` usando `data_dir_utf8` come directory di persistenza
 * locale (`atlas.db`, `vault.enc`, configurazioni e memoria).
 *
 * @param data_dir_utf8 Percorso assoluto UTF-8 della directory dati; se `NULL`
 *                      o stringa vuota, usa la directory temporanea di sistema.
 * @return Puntatore opaco `AtlasHandle*` allocato in Rust, da liberare con
 *         `atlas_ffi_free`.
 */
AtlasHandle* atlas_ffi_init(const char* data_dir_utf8);

/**
 * Libera un handle precedentemente allocato da `atlas_ffi_init`.
 * E' sicuro passare `NULL` (nessuna operazione).
 *
 * @param handle Handle da distruggere; non deve piu' essere usato dopo la chiamata.
 */
void atlas_ffi_free(AtlasHandle* handle);

/**
 * Libera una stringa UTF-8 allocata in Rust e restituita da `atlas_ffi_*_json`.
 * E' sicuro passare `NULL` (nessuna operazione).
 *
 * @param ptr Puntatore restituito da un endpoint JSON di questa libreria.
 */
void atlas_ffi_string_free(char* ptr);

// ============================================================================
// 2. Endpoint Chat, Guida Auto, Impostazioni & Meteo
// ============================================================================

/**
 * Esegue una domanda rapida su `AtlasCore::quick_ask`.
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param prompt_utf8 Testo della domanda utente in UTF-8 (obbligatorio, non vuoto).
 * @return Stringa JSON `QuickAskResponse` (o errore JSON) allocata in Rust;
 *         liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_quick_ask_json(const AtlasHandle* handle, const char* prompt_utf8);

/**
 * Restituisce le schede essenziali e sicure alla guida (`CarCardsPayload`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_get_car_cards_json(const AtlasHandle* handle);

/**
 * Restituisce le impostazioni complete e i modelli sincronizzati (`ImpostazioniComplete`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param force_refresh Se `true`, forza il refresh remoto dei modelli AI.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_get_settings_json(const AtlasHandle* handle, bool force_refresh);

/**
 * Applica un oggetto JSON patch alle impostazioni persistenti.
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param patch_json_utf8 JSON parziale delle impostazioni (se `NULL`, trattato come `{}`).
 * @return Stringa JSON `ImpostazioniComplete` allocata in Rust; liberare con
 *         `atlas_ffi_string_free`.
 */
char* atlas_ffi_save_settings_json(const AtlasHandle* handle, const char* patch_json_utf8);

/**
 * Sincronizza l'elenco modelli AI dai provider configurati (`CatalogoModelliAi`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param force_refresh Se `true`, bypassa la cache locale.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_sync_models_json(const AtlasHandle* handle, bool force_refresh);

/**
 * Recupera il meteo corrente e le previsioni (`WeatherData`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param params_utf8 Parametri/citta' in UTF-8 (stringa vuota se `NULL`).
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_get_weather_json(const AtlasHandle* handle, const char* params_utf8);

// ============================================================================
// 3. Endpoint Memoria, Telemetria, Notifiche & TTS
// ============================================================================

/**
 * Restituisce annotazioni, chat corrente e chat salvate (`MemoriaPayload`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_get_memory_json(const AtlasHandle* handle);

/**
 * Aggiunge una nuova annotazione alla memoria locale e restituisce `FattoMemoria`.
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param testo_utf8 Testo dell'annotazione (obbligatorio, non vuoto).
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_add_memory_json(const AtlasHandle* handle, const char* testo_utf8);

/**
 * Elimina un'annotazione per ID e restituisce `{ "ok": true }`.
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param fatto_id Identificativo intero a 64 bit senza segno dell'annotazione.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_delete_memory_json(const AtlasHandle* handle, uint64_t fatto_id);

/**
 * Restituisce la telemetria hardware di sistema (`SystemStats`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_get_stats_json(const AtlasHandle* handle);

/**
 * Restituisce le notifiche e i log correnti (`NotifichePayload`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_get_notifications_json(const AtlasHandle* handle);

/**
 * Sintetizza testo in audio WAV tramite Gemini TTS restituendo
 * `{ "ok": true, "mimetype": "audio/wav", "audio_b64": "..." }`.
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param text_utf8 Testo da sintetizzare in voce (obbligatorio, non vuoto).
 * @param voice_opt_utf8 Nome voce opzionale; se `NULL` o vuoto usa la voce predefinita.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_synthesize_tts_b64_json(
    const AtlasHandle* handle,
    const char* text_utf8,
    const char* voice_opt_utf8
);

/**
 * Esegue una chat completa tramite `AtlasCore::stream_chat` aggregando delta,
 * fonti, azioni e stato finale in un unico oggetto JSON.
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param message_utf8 Messaggio utente UTF-8 (obbligatorio, non vuoto).
 * @param weather_json_utf8 Contesto opzionale JSON `WeatherData` (puo' essere `NULL`).
 * @return Stringa JSON finale unificata allocata in Rust; liberare con
 *         `atlas_ffi_string_free`.
 */
char* atlas_ffi_chat_json(
    const AtlasHandle* handle,
    const char* message_utf8,
    const char* weather_json_utf8
);

/**
 * Suggerisce citta' meteo tramite geocoding Open-Meteo (`Vec<WeatherSuggestion>`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param query_utf8 Testo parziale della citta' da cercare (vuoto se `NULL`).
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_suggest_cities_json(const AtlasHandle* handle, const char* query_utf8);

// ============================================================================
// 4. Endpoint AI Locale, ATLAS Mesh P2P & Motore Proattivo
// ============================================================================

/**
 * Verifica la raggiungibilita' di Ollama o di un nodo AI locale LAN (`LocalAiProbeResult`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param url_utf8 URL opzionale da sondare; se `NULL` o vuoto usa quello configurato.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_probe_local_ai_json(const AtlasHandle* handle, const char* url_utf8);

/**
 * Restituisce diagnostica hardware, modelli consigliati e nodi Mesh LAN (`LocalAiGuide`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_get_local_ai_guide_json(const AtlasHandle* handle);

/**
 * Restituisce PIN pairing, payload QR e peer salvati di ATLAS Mesh (`MeshPairingInfo`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param primary_url_utf8 URL primario annunciato nel payload QR (vuoto se `NULL`).
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_get_mesh_info_json(const AtlasHandle* handle, const char* primary_url_utf8);

/**
 * Rigenera il PIN temporaneo locale per il pairing ATLAS Mesh (`MeshPairingInfo`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_regenerate_mesh_pin_json(const AtlasHandle* handle);

/**
 * Esegue auto-discovery mDNS Wi-Fi per nodi ATLAS Mesh e Ollama LAN
 * (`Vec<MeshLanDiscoveryCandidate>`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_discover_mesh_lan_json(const AtlasHandle* handle);

/**
 * Aggiunge o aggiorna un nodo peer ATLAS Mesh da JSON `MeshPeerInput`.
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param input_json_utf8 JSON valido conforme a `MeshPeerInput`.
 * @return Stringa JSON `Vec<MeshPeerConfig>` allocata in Rust; liberare con
 *         `atlas_ffi_string_free`.
 */
char* atlas_ffi_upsert_mesh_peer_json(const AtlasHandle* handle, const char* input_json_utf8);

/**
 * Rimuove un nodo peer ATLAS Mesh per ID (`Vec<MeshPeerConfig>`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param peer_id_utf8 Identificativo del peer da eliminare (obbligatorio, non vuoto).
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_delete_mesh_peer_json(const AtlasHandle* handle, const char* peer_id_utf8);

/**
 * Sincronizza memoria/chat P2P con un nodo peer ATLAS Mesh (`MeshSyncResult`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param peer_id_utf8 Identificativo del peer target (obbligatorio, non vuoto).
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_sync_mesh_peer_json(const AtlasHandle* handle, const char* peer_id_utf8);

/**
 * Restituisce stato, abitudini e briefing del motore proattivo (`ProactiveState`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_get_proactive_state_json(const AtlasHandle* handle);

/**
 * Salva le preferenze proattive da JSON `ProactivePreferences` (`ProactiveState`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param prefs_json_utf8 JSON valido conforme a `ProactivePreferences`.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_save_proactive_prefs_json(const AtlasHandle* handle, const char* prefs_json_utf8);

/**
 * Valuta regole e alert proattivi con contesto meteo opzionale (`ProactiveEvaluateResponse`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param weather_json_utf8 JSON opzionale `WeatherData` (puo' essere `NULL`).
 * @param force_briefing Se `true`, forza l'elaborazione di un nuovo briefing giornaliero.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_evaluate_proactive_json(
    const AtlasHandle* handle,
    const char* weather_json_utf8,
    bool force_briefing
);

/**
 * Archivia/chiude un alert proattivo per ID (`ProactiveState`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @param alert_id_utf8 ID dell'alert da archiviare (stringa vuota se `NULL`).
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_dismiss_proactive_alert_json(const AtlasHandle* handle, const char* alert_id_utf8);

/**
 * Azzera i contatori locali delle abitudini proattive (`ProactiveState`).
 *
 * @param handle Handle valido inizializzato con `atlas_ffi_init`.
 * @return Stringa JSON allocata in Rust; liberare con `atlas_ffi_string_free`.
 */
char* atlas_ffi_reset_proactive_habits_json(const AtlasHandle* handle);

#ifdef __cplusplus
}
#endif

#endif /* ATLAS_FFI_H */
