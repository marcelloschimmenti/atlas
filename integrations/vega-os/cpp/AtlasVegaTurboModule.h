/**
 * ATLAS Amazon Vega OS (Kepler) - Intestazione Bridge C++17 (`AtlasVegaTurboModule`)
 *
 * Avvolge in RAII l'handle nativo C-ABI `AtlasHandle*` esposto da `atlas_ffi.h`
 * (`libatlas_ffi.a`) per servire sia la WebView React 19 (`VegaTransport`) sia
 * eventuali componenti nativi React Native / Kepler senza limiti CORS.
 */

#ifndef ATLAS_VEGA_TURBO_MODULE_H
#define ATLAS_VEGA_TURBO_MODULE_H

#include "atlas_ffi.h"
#include <cstdint>
#include <memory>
#include <string>

// ============================================================================
// 1. Classe Wrapper C++17 AtlasVegaTurboModule
// ============================================================================

namespace atlas::vega {

struct AtlasHandleDeleter {
    void operator()(AtlasHandle* ptr) const noexcept;
};

class AtlasVegaTurboModule {
public:
    /** Inizializza il core condiviso salvando `memoria_atlas.json` in `dataDir`. */
    explicit AtlasVegaTurboModule(const std::string& dataDir);
    ~AtlasVegaTurboModule() = default;

    AtlasVegaTurboModule(const AtlasVegaTurboModule&) = delete;
    AtlasVegaTurboModule& operator=(const AtlasVegaTurboModule&) = delete;
    AtlasVegaTurboModule(AtlasVegaTurboModule&&) = default;
    AtlasVegaTurboModule& operator=(AtlasVegaTurboModule&&) = default;

    std::string getSettingsJson(bool forceRefresh) const;
    std::string saveSettingsJson(const std::string& patchJson) const;
    std::string syncModelsJson(bool forceRefresh) const;
    std::string quickAskJson(const std::string& prompt) const;
    std::string getCarCardsJson() const;
    std::string getWeatherJson(const std::string& params) const;
    std::string getMemoryJson() const;
    std::string addMemoryJson(const std::string& testo) const;
    std::string deleteMemoryJson(std::uint64_t fattoId) const;
    std::string getStatsJson() const;
    std::string getNotificationsJson() const;
    std::string synthesizeTtsB64Json(
        const std::string& text,
        const std::string& voiceOpt = ""
    ) const;
    std::string chatJson(
        const std::string& message,
        const std::string& weatherJson = ""
    ) const;
    std::string suggestCitiesJson(const std::string& query) const;
    std::string probeLocalAiJson(const std::string& url = "") const;
    std::string getLocalAiGuideJson() const;
    std::string getMeshInfoJson(const std::string& primaryUrl = "") const;
    std::string regenerateMeshPinJson() const;
    std::string discoverMeshLanJson() const;
    std::string upsertMeshPeerJson(const std::string& inputJson) const;
    std::string deleteMeshPeerJson(const std::string& peerId) const;
    std::string syncMeshPeerJson(const std::string& peerId) const;
    std::string getProactiveStateJson() const;
    std::string saveProactivePrefsJson(const std::string& prefsJson) const;
    std::string evaluateProactiveJson(
        const std::string& weatherJson = "",
        bool forceBriefing = false
    ) const;
    std::string dismissProactiveAlertJson(const std::string& alertId) const;
    std::string resetProactiveHabitsJson() const;

private:
    std::unique_ptr<AtlasHandle, AtlasHandleDeleter> handle_;

    static std::string consumeFfiString(char* rawPtr);
};

} // namespace atlas::vega

#endif /* ATLAS_VEGA_TURBO_MODULE_H */
