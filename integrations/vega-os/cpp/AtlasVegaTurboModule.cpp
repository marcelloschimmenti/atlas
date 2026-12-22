/**
 * ATLAS Amazon Vega OS (Kepler) - Implementazione Bridge C++17 (`AtlasVegaTurboModule`)
 *
 * Ruolo del file:
 *   Implementa il wrapper RAII dichiarato in `AtlasVegaTurboModule.h`, traducendo
 *   i metodi C++17 usati da `VegaTransport` (`frontend/src/core/vegaTransport.ts`)
 *   nelle chiamate C-ABI `atlas_ffi_*_json` esposte da `atlas-ffi`.
 *
 * Gestione memoria e sicurezza:
 *   - `AtlasHandleDeleter` rilascia automaticamente `AtlasHandle*` alla distruzione
 *     del modulo tramite `atlas_ffi_free`.
 *   - `consumeFfiString` copia il contenuto UTF-8 in `std::string` e richiama subito
 *     `atlas_ffi_string_free`, evitando memory leak o deallocazioni con `free()` C.
 *   - I parametri opzionali vuoti (`std::string::empty()`) vengono convertiti in
 *     `nullptr` cosi' da attivare correttamente i valori di default lato Rust.
 *
 * Dipendenze rilevanti:
 *   `AtlasVegaTurboModule.h` (che include `atlas_ffi.h` e gli header STL).
 */

#include "AtlasVegaTurboModule.h"

namespace atlas::vega {

// ============================================================================
// 1. Gestione Memoria RAII Handle & Stringhe FFI
// ============================================================================

/**
 * Rilascia in sicurezza l'handle opaco Rust.
 * Il controllo `ptr != nullptr` mantiene il deleter idempotente anche quando
 * lo smart pointer e' vuoto o e' gia' stato spostato via `std::move`.
 */
void AtlasHandleDeleter::operator()(AtlasHandle* ptr) const noexcept {
    if (ptr != nullptr) {
        atlas_ffi_free(ptr);
    }
}

/**
 * Converte una stringa C restituita da Rust in `std::string` e libera il buffer nativo.
 *
 * @param rawPtr Puntatore `char*` allocato da `atlas_ffi_*_json`.
 * @return Copia C++ del JSON restituito, oppure un JSON di errore se `rawPtr` e' nullo.
 * @note L'ordine copia -> `atlas_ffi_string_free` e' obbligatorio per evitare use-after-free.
 */
std::string AtlasVegaTurboModule::consumeFfiString(char* rawPtr) {
    if (rawPtr == nullptr) {
        return "{\"ok\":false,\"error\":\"Puntatore FFI nullo\"}";
    }
    std::string out(rawPtr);
    atlas_ffi_string_free(rawPtr);
    return out;
}

/**
 * Costruisce il modulo inizializzando `AtlasCore` nella directory `dataDir`.
 * Se `dataDir` e' vuota passa `nullptr`, delegando a `atlas_ffi_init` il fallback
 * sulla directory temporanea di sistema.
 */
AtlasVegaTurboModule::AtlasVegaTurboModule(const std::string& dataDir)
    : handle_(atlas_ffi_init(dataDir.empty() ? nullptr : dataDir.c_str())) {}

// ============================================================================
// 2. Metodi Esposti al Runtime Kepler / WebView Bridge
// ============================================================================

/** Recupera le impostazioni complete; se `forceRefresh` e' true aggiorna anche i modelli. */
std::string AtlasVegaTurboModule::getSettingsJson(bool forceRefresh) const {
    return consumeFfiString(atlas_ffi_get_settings_json(handle_.get(), forceRefresh));
}

/** Invia un JSON patch parziale per aggiornare e persistere le impostazioni. */
std::string AtlasVegaTurboModule::saveSettingsJson(const std::string& patchJson) const {
    return consumeFfiString(atlas_ffi_save_settings_json(handle_.get(), patchJson.c_str()));
}

/** Sincronizza l'elenco dei modelli AI disponibili dai provider configurati. */
std::string AtlasVegaTurboModule::syncModelsJson(bool forceRefresh) const {
    return consumeFfiString(atlas_ffi_sync_models_json(handle_.get(), forceRefresh));
}

/** Esegue una domanda rapida su `AtlasCore::quick_ask`. */
std::string AtlasVegaTurboModule::quickAskJson(const std::string& prompt) const {
    return consumeFfiString(atlas_ffi_quick_ask_json(handle_.get(), prompt.c_str()));
}

/** Ottiene le schede compatte adatte a schermi guida/TV (`CarCardsPayload`). */
std::string AtlasVegaTurboModule::getCarCardsJson() const {
    return consumeFfiString(atlas_ffi_get_car_cards_json(handle_.get()));
}

/** Recupera il meteo corrente e le previsioni per i parametri forniti. */
std::string AtlasVegaTurboModule::getWeatherJson(const std::string& params) const {
    return consumeFfiString(atlas_ffi_get_weather_json(handle_.get(), params.c_str()));
}

/** Restituisce annotazioni, conversazione corrente e chat archiviate. */
std::string AtlasVegaTurboModule::getMemoryJson() const {
    return consumeFfiString(atlas_ffi_get_memory_json(handle_.get()));
}

/** Salva una nuova annotazione nella memoria persistente locale. */
std::string AtlasVegaTurboModule::addMemoryJson(const std::string& testo) const {
    return consumeFfiString(atlas_ffi_add_memory_json(handle_.get(), testo.c_str()));
}

/** Rimuove un'annotazione identificata da `fattoId`. */
std::string AtlasVegaTurboModule::deleteMemoryJson(std::uint64_t fattoId) const {
    return consumeFfiString(atlas_ffi_delete_memory_json(handle_.get(), fattoId));
}

/** Legge la telemetria hardware di sistema raccolta dal core Rust. */
std::string AtlasVegaTurboModule::getStatsJson() const {
    return consumeFfiString(atlas_ffi_get_stats_json(handle_.get()));
}

/** Recupera notifiche e log applicativi correnti. */
std::string AtlasVegaTurboModule::getNotificationsJson() const {
    return consumeFfiString(atlas_ffi_get_notifications_json(handle_.get()));
}

/**
 * Richiede la sintesi vocale TTS restituendo JSON con audio WAV codificato in Base64.
 * Converte `voiceOpt` vuota in `nullptr` per lasciare scegliere la voce di default a Rust.
 */
std::string AtlasVegaTurboModule::synthesizeTtsB64Json(
    const std::string& text,
    const std::string& voiceOpt
) const {
    const char* voicePtr = voiceOpt.empty() ? nullptr : voiceOpt.c_str();
    return consumeFfiString(
        atlas_ffi_synthesize_tts_b64_json(handle_.get(), text.c_str(), voicePtr)
    );
}

/**
 * Inoltra un messaggio alla pipeline chat completa (`stream_chat` aggregato lato FFI).
 * Se `weatherJson` e' vuoto invia `nullptr` evitando il parsing superfluo di JSON vuoto.
 */
std::string AtlasVegaTurboModule::chatJson(
    const std::string& message,
    const std::string& weatherJson
) const {
    const char* weatherPtr = weatherJson.empty() ? nullptr : weatherJson.c_str();
    return consumeFfiString(
        atlas_ffi_chat_json(handle_.get(), message.c_str(), weatherPtr)
    );
}

/** Restituisce suggerimenti di localita' tramite geocoding Open-Meteo. */
std::string AtlasVegaTurboModule::suggestCitiesJson(const std::string& query) const {
    return consumeFfiString(
        atlas_ffi_suggest_cities_json(handle_.get(), query.c_str())
    );
}

/**
 * Verifica la raggiungibilita' di Ollama o di un nodo AI locale LAN.
 * Passa `nullptr` quando `url` e' vuota per usare l'URL salvato nelle impostazioni.
 */
std::string AtlasVegaTurboModule::probeLocalAiJson(const std::string& url) const {
    const char* urlPtr = url.empty() ? nullptr : url.c_str();
    return consumeFfiString(atlas_ffi_probe_local_ai_json(handle_.get(), urlPtr));
}

/** Restituisce diagnostica hardware, modelli consigliati e nodi Mesh disponibili. */
std::string AtlasVegaTurboModule::getLocalAiGuideJson() const {
    return consumeFfiString(atlas_ffi_get_local_ai_guide_json(handle_.get()));
}

/**
 * Ottiene le informazioni di pairing P2P di ATLAS Mesh (PIN, QR e peer salvati).
 * Se `primaryUrl` e' vuota invia `nullptr` per delegare la selezione al core.
 */
std::string AtlasVegaTurboModule::getMeshInfoJson(const std::string& primaryUrl) const {
    const char* urlPtr = primaryUrl.empty() ? nullptr : primaryUrl.c_str();
    return consumeFfiString(atlas_ffi_get_mesh_info_json(handle_.get(), urlPtr));
}

/** Rigenera il PIN locale temporaneo per il pairing dei dispositivi Mesh. */
std::string AtlasVegaTurboModule::regenerateMeshPinJson() const {
    return consumeFfiString(atlas_ffi_regenerate_mesh_pin_json(handle_.get()));
}

/** Avvia il discovery mDNS in LAN di nodi ATLAS Mesh e server Ollama. */
std::string AtlasVegaTurboModule::discoverMeshLanJson() const {
    return consumeFfiString(atlas_ffi_discover_mesh_lan_json(handle_.get()));
}

/** Crea o aggiorna un nodo peer ATLAS Mesh dal JSON `MeshPeerInput`. */
std::string AtlasVegaTurboModule::upsertMeshPeerJson(const std::string& inputJson) const {
    return consumeFfiString(
        atlas_ffi_upsert_mesh_peer_json(handle_.get(), inputJson.c_str())
    );
}

/** Elimina il peer ATLAS Mesh identificato da `peerId`. */
std::string AtlasVegaTurboModule::deleteMeshPeerJson(const std::string& peerId) const {
    return consumeFfiString(
        atlas_ffi_delete_mesh_peer_json(handle_.get(), peerId.c_str())
    );
}

/** Esegue una sincronizzazione P2P di memoria e conversazioni verso `peerId`. */
std::string AtlasVegaTurboModule::syncMeshPeerJson(const std::string& peerId) const {
    return consumeFfiString(
        atlas_ffi_sync_mesh_peer_json(handle_.get(), peerId.c_str())
    );
}

/** Restituisce stato, abitudini e briefing correnti del motore proattivo. */
std::string AtlasVegaTurboModule::getProactiveStateJson() const {
    return consumeFfiString(atlas_ffi_get_proactive_state_json(handle_.get()));
}

/** Persiste le preferenze del motore proattivo serializzate in `prefsJson`. */
std::string AtlasVegaTurboModule::saveProactivePrefsJson(const std::string& prefsJson) const {
    return consumeFfiString(
        atlas_ffi_save_proactive_prefs_json(handle_.get(), prefsJson.c_str())
    );
}

/**
 * Valuta regole e alert proattivi con eventuale contesto meteo opzionale.
 * Quando `weatherJson` e' vuoto invia `nullptr` al core Rust.
 */
std::string AtlasVegaTurboModule::evaluateProactiveJson(
    const std::string& weatherJson,
    bool forceBriefing
) const {
    const char* weatherPtr = weatherJson.empty() ? nullptr : weatherJson.c_str();
    return consumeFfiString(
        atlas_ffi_evaluate_proactive_json(handle_.get(), weatherPtr, forceBriefing)
    );
}

/** Archivia l'alert proattivo `alertId` preservando la deduplicazione giornaliera. */
std::string AtlasVegaTurboModule::dismissProactiveAlertJson(const std::string& alertId) const {
    return consumeFfiString(
        atlas_ffi_dismiss_proactive_alert_json(handle_.get(), alertId.c_str())
    );
}

/** Azzera i contatori locali delle abitudini proattive. */
std::string AtlasVegaTurboModule::resetProactiveHabitsJson() const {
    return consumeFfiString(atlas_ffi_reset_proactive_habits_json(handle_.get()));
}

} // namespace atlas::vega
