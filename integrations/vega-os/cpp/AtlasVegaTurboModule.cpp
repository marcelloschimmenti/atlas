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

} // namespace atlas::vega
