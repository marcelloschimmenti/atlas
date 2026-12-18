/**
 * ATLAS FFI - Intestazione C99 / C++17 per Runtime Nativi (Android Auto & Vega OS)
 *
 * Tutte le stringhe JSON restituite dalle funzioni `atlas_ffi_*_json` sono allocate
 * in Rust e devono essere liberate dal chiamante tramite `atlas_ffi_string_free`.
 */

#ifndef ATLAS_FFI_H
#define ATLAS_FFI_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Handle opaco thread-safe al motore unificato AtlasCore. */
typedef struct AtlasHandle AtlasHandle;

/** Inizializza AtlasCore salvando `memoria_atlas.json` dentro `data_dir_utf8`. */
AtlasHandle* atlas_ffi_init(const char* data_dir_utf8);

/** Libera l'handle allocato da `atlas_ffi_init`. */
void atlas_ffi_free(AtlasHandle* handle);

/** Libera una stringa UTF-8 allocata e restituita da `atlas_ffi_*_json`. */
void atlas_ffi_string_free(char* ptr);

/** Esegue una domanda rapida e restituisce il JSON `QuickAskResponse`. */
char* atlas_ffi_quick_ask_json(const AtlasHandle* handle, const char* prompt_utf8);

/** Restituisce le schede essenziali per Android Auto / modalita' auto (`CarCardsPayload`). */
char* atlas_ffi_get_car_cards_json(const AtlasHandle* handle);

/** Restituisce le impostazioni complete con eventuali modelli sincronizzati (`ImpostazioniComplete`). */
char* atlas_ffi_get_settings_json(const AtlasHandle* handle, bool force_refresh);

/** Salva un JSON patch nelle impostazioni e restituisce `ImpostazioniComplete`. */
char* atlas_ffi_save_settings_json(const AtlasHandle* handle, const char* patch_json_utf8);

/** Sincronizza l'elenco modelli AI dai provider configurati (`CatalogoModelliAi`). */
char* atlas_ffi_sync_models_json(const AtlasHandle* handle, bool force_refresh);

/** Recupera il meteo corrente + previsioni (`WeatherData`). */
char* atlas_ffi_get_weather_json(const AtlasHandle* handle, const char* params_utf8);

/** Restituisce annotazioni, chat corrente e chat salvate (`MemoriaPayload`). */
char* atlas_ffi_get_memory_json(const AtlasHandle* handle);

/** Aggiunge una nuova annotazione e restituisce il JSON `FattoMemoria`. */
char* atlas_ffi_add_memory_json(const AtlasHandle* handle, const char* testo_utf8);

/** Elimina un'annotazione per ID e restituisce `{ "ok": true }`. */
char* atlas_ffi_delete_memory_json(const AtlasHandle* handle, uint64_t fatto_id);

/** Restituisce la telemetria hardware di sistema (`SystemStats`). */
char* atlas_ffi_get_stats_json(const AtlasHandle* handle);

/** Restituisce le notifiche e i log correnti (`NotifichePayload`). */
char* atlas_ffi_get_notifications_json(const AtlasHandle* handle);

/** Sintetizza testo in WAV tramite Gemini TTS restituendo `{ ok, mimetype, audio_b64 }`. */
char* atlas_ffi_synthesize_tts_b64_json(
    const AtlasHandle* handle,
    const char* text_utf8,
    const char* voice_opt_utf8
);

/** Esegue una chat completa tramite `AtlasCore::stream_chat` restituendo il JSON finale unificato. */
char* atlas_ffi_chat_json(
    const AtlasHandle* handle,
    const char* message_utf8,
    const char* weather_json_utf8
);

/** Suggerisce citta' meteo tramite Open-Meteo geocoding (`Vec<WeatherSuggestion>`). */
char* atlas_ffi_suggest_cities_json(const AtlasHandle* handle, const char* query_utf8);

/** Verifica la raggiungibilita' di Ollama / nodo AI locale (`LocalAiProbeResult`). */
char* atlas_ffi_probe_local_ai_json(const AtlasHandle* handle, const char* url_utf8);

/** Restituisce diagnostica hardware, modelli consigliati e nodi Mesh LAN (`LocalAiGuide`). */
char* atlas_ffi_get_local_ai_guide_json(const AtlasHandle* handle);

/** Restituisce PIN pairing, payload QR e peer salvati di ATLAS Mesh (`MeshPairingInfo`). */
char* atlas_ffi_get_mesh_info_json(const AtlasHandle* handle, const char* primary_url_utf8);

/** Rigenera il PIN temporaneo locale per il pairing ATLAS Mesh (`MeshPairingInfo`). */
char* atlas_ffi_regenerate_mesh_pin_json(const AtlasHandle* handle);

/** Esegue auto-discovery mDNS Wi-Fi per nodi ATLAS Mesh e Ollama LAN (`Vec<MeshLanDiscoveryCandidate>`). */
char* atlas_ffi_discover_mesh_lan_json(const AtlasHandle* handle);

/** Aggiunge o aggiorna un nodo peer ATLAS Mesh da JSON `MeshPeerInput` (`Vec<MeshPeerConfig>`). */
char* atlas_ffi_upsert_mesh_peer_json(const AtlasHandle* handle, const char* input_json_utf8);

/** Rimuove un nodo peer ATLAS Mesh per ID (`Vec<MeshPeerConfig>`). */
char* atlas_ffi_delete_mesh_peer_json(const AtlasHandle* handle, const char* peer_id_utf8);

/** Sincronizza memoria/chat P2P con un nodo peer ATLAS Mesh (`MeshSyncResult`). */
char* atlas_ffi_sync_mesh_peer_json(const AtlasHandle* handle, const char* peer_id_utf8);

/** Restituisce stato, abitudini e briefing del motore proattivo (`ProactiveState`). */
char* atlas_ffi_get_proactive_state_json(const AtlasHandle* handle);

/** Salva le preferenze proattive da JSON `ProactivePreferences` (`ProactiveState`). */
char* atlas_ffi_save_proactive_prefs_json(const AtlasHandle* handle, const char* prefs_json_utf8);

/** Valuta regole e alert proattivi con contesto meteo opzionale (`ProactiveEvaluateResponse`). */
char* atlas_ffi_evaluate_proactive_json(
    const AtlasHandle* handle,
    const char* weather_json_utf8,
    bool force_briefing
);

/** Archivia/chiude un alert proattivo per ID (`ProactiveState`). */
char* atlas_ffi_dismiss_proactive_alert_json(const AtlasHandle* handle, const char* alert_id_utf8);

/** Azzera i contatori locali delle abitudini proattive (`ProactiveState`). */
char* atlas_ffi_reset_proactive_habits_json(const AtlasHandle* handle);

#ifdef __cplusplus
}
#endif

#endif /* ATLAS_FFI_H */
