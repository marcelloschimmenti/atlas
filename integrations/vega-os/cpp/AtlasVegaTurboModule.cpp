/**
 * ATLAS Amazon Vega OS (Kepler) - Implementazione Bridge C++17 (`AtlasVegaTurboModule`)
 *
 * Gestisce il ciclo di vita RAII delle stringhe allocate in Rust tramite
 * `atlas_ffi_string_free` ed espone tutti i metodi JSON richiesti dal
 * `VegaTransport` di `frontend/src/core/vegaTransport.ts`.
 */

#include "AtlasVegaTurboModule.h"

namespace atlas::vega {

// ============================================================================
// 1. Gestione Memoria RAII Handle & Stringhe FFI
// ============================================================================

void AtlasHandleDeleter::operator()(AtlasHandle* ptr) const noexcept {
    if (ptr != nullptr) {
        atlas_ffi_free(ptr);
    }
}

std::string AtlasVegaTurboModule::consumeFfiString(char* rawPtr) {
    if (rawPtr == nullptr) {
        return "{\"ok\":false,\"error\":\"Puntatore FFI nullo\"}";
    }
    std::string out(rawPtr);
    atlas_ffi_string_free(rawPtr);
    return out;
}

AtlasVegaTurboModule::AtlasVegaTurboModule(const std::string& dataDir)
    : handle_(atlas_ffi_init(dataDir.empty() ? nullptr : dataDir.c_str())) {}

// ============================================================================
// 2. Metodi Esposti al Runtime Kepler / WebView Bridge
// ============================================================================

std::string AtlasVegaTurboModule::getSettingsJson(bool forceRefresh) const {
    return consumeFfiString(atlas_ffi_get_settings_json(handle_.get(), forceRefresh));
}

std::string AtlasVegaTurboModule::saveSettingsJson(const std::string& patchJson) const {
    return consumeFfiString(atlas_ffi_save_settings_json(handle_.get(), patchJson.c_str()));
}

std::string AtlasVegaTurboModule::syncModelsJson(bool forceRefresh) const {
    return consumeFfiString(atlas_ffi_sync_models_json(handle_.get(), forceRefresh));
}

std::string AtlasVegaTurboModule::quickAskJson(const std::string& prompt) const {
    return consumeFfiString(atlas_ffi_quick_ask_json(handle_.get(), prompt.c_str()));
}

std::string AtlasVegaTurboModule::getCarCardsJson() const {
    return consumeFfiString(atlas_ffi_get_car_cards_json(handle_.get()));
}

std::string AtlasVegaTurboModule::getWeatherJson(const std::string& params) const {
    return consumeFfiString(atlas_ffi_get_weather_json(handle_.get(), params.c_str()));
}

std::string AtlasVegaTurboModule::getMemoryJson() const {
    return consumeFfiString(atlas_ffi_get_memory_json(handle_.get()));
}

std::string AtlasVegaTurboModule::addMemoryJson(const std::string& testo) const {
    return consumeFfiString(atlas_ffi_add_memory_json(handle_.get(), testo.c_str()));
}

std::string AtlasVegaTurboModule::deleteMemoryJson(std::uint64_t fattoId) const {
    return consumeFfiString(atlas_ffi_delete_memory_json(handle_.get(), fattoId));
}

std::string AtlasVegaTurboModule::getStatsJson() const {
    return consumeFfiString(atlas_ffi_get_stats_json(handle_.get()));
}

std::string AtlasVegaTurboModule::getNotificationsJson() const {
    return consumeFfiString(atlas_ffi_get_notifications_json(handle_.get()));
}

std::string AtlasVegaTurboModule::synthesizeTtsB64Json(
    const std::string& text,
    const std::string& voiceOpt
) const {
    const char* voicePtr = voiceOpt.empty() ? nullptr : voiceOpt.c_str();
    return consumeFfiString(
        atlas_ffi_synthesize_tts_b64_json(handle_.get(), text.c_str(), voicePtr)
    );
}

std::string AtlasVegaTurboModule::chatJson(
    const std::string& message,
    const std::string& weatherJson
) const {
    const char* weatherPtr = weatherJson.empty() ? nullptr : weatherJson.c_str();
    return consumeFfiString(
        atlas_ffi_chat_json(handle_.get(), message.c_str(), weatherPtr)
    );
}

std::string AtlasVegaTurboModule::suggestCitiesJson(const std::string& query) const {
    return consumeFfiString(
        atlas_ffi_suggest_cities_json(handle_.get(), query.c_str())
    );
}

std::string AtlasVegaTurboModule::probeLocalAiJson(const std::string& url) const {
    const char* urlPtr = url.empty() ? nullptr : url.c_str();
    return consumeFfiString(atlas_ffi_probe_local_ai_json(handle_.get(), urlPtr));
}

std::string AtlasVegaTurboModule::getLocalAiGuideJson() const {
    return consumeFfiString(atlas_ffi_get_local_ai_guide_json(handle_.get()));
}

std::string AtlasVegaTurboModule::getMeshInfoJson(const std::string& primaryUrl) const {
    const char* urlPtr = primaryUrl.empty() ? nullptr : primaryUrl.c_str();
    return consumeFfiString(atlas_ffi_get_mesh_info_json(handle_.get(), urlPtr));
}

std::string AtlasVegaTurboModule::regenerateMeshPinJson() const {
    return consumeFfiString(atlas_ffi_regenerate_mesh_pin_json(handle_.get()));
}

std::string AtlasVegaTurboModule::discoverMeshLanJson() const {
    return consumeFfiString(atlas_ffi_discover_mesh_lan_json(handle_.get()));
}

std::string AtlasVegaTurboModule::upsertMeshPeerJson(const std::string& inputJson) const {
    return consumeFfiString(
        atlas_ffi_upsert_mesh_peer_json(handle_.get(), inputJson.c_str())
    );
}

std::string AtlasVegaTurboModule::deleteMeshPeerJson(const std::string& peerId) const {
    return consumeFfiString(
        atlas_ffi_delete_mesh_peer_json(handle_.get(), peerId.c_str())
    );
}

std::string AtlasVegaTurboModule::syncMeshPeerJson(const std::string& peerId) const {
    return consumeFfiString(
        atlas_ffi_sync_mesh_peer_json(handle_.get(), peerId.c_str())
    );
}

std::string AtlasVegaTurboModule::getProactiveStateJson() const {
    return consumeFfiString(atlas_ffi_get_proactive_state_json(handle_.get()));
}

std::string AtlasVegaTurboModule::saveProactivePrefsJson(const std::string& prefsJson) const {
    return consumeFfiString(
        atlas_ffi_save_proactive_prefs_json(handle_.get(), prefsJson.c_str())
    );
}

std::string AtlasVegaTurboModule::evaluateProactiveJson(
    const std::string& weatherJson,
    bool forceBriefing
) const {
    const char* weatherPtr = weatherJson.empty() ? nullptr : weatherJson.c_str();
    return consumeFfiString(
        atlas_ffi_evaluate_proactive_json(handle_.get(), weatherPtr, forceBriefing)
    );
}

std::string AtlasVegaTurboModule::dismissProactiveAlertJson(const std::string& alertId) const {
    return consumeFfiString(
        atlas_ffi_dismiss_proactive_alert_json(handle_.get(), alertId.c_str())
    );
}

std::string AtlasVegaTurboModule::resetProactiveHabitsJson() const {
    return consumeFfiString(atlas_ffi_reset_proactive_habits_json(handle_.get()));
}

} // namespace atlas::vega
