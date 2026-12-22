/**
 * ATLAS Amazon Vega OS (Kepler) - Intestazione Bridge C++17 (`AtlasVegaTurboModule`)
 *
 * Ruolo del file:
 *   Dichiara il wrapper C++17 ad ownership esclusiva (RAII) sopra l'API C-ABI
 *   esposta da `atlas_ffi.h` (`libatlas_ffi.a`) per l'integrazione nativa su
 *   Amazon Vega OS (Kepler).
 *
 * Architettura e flusso dati:
 *   Il codice React 19 / Kepler (`VegaTransport` in `frontend/src/core/vegaTransport.ts`)
 *   o i componenti nativi React Native invocano i metodi di `AtlasVegaTurboModule`.
 *   Ogni metodo inoltra la richiesta all'handle `AtlasHandle*` gestito tramite
 *   `std::unique_ptr`, copia la risposta in `std::string` e libera subito la
 *   memoria allocata in Rust tramite `consumeFfiString`.
 *
 * Componenti principali:
 *   - `AtlasHandleDeleter`: custom deleter `noexcept` per `atlas_ffi_free`.
 *   - `AtlasVegaTurboModule`: classe non copiabile ma spostabile (move-only)
 *     che espone l'intera superficie JSON di `atlas-ffi`.
 *
 * Dipendenze rilevanti:
 *   - `atlas_ffi.h` (ABI C di `atlas-ffi` / `atlas-core`).
 *   - Standard C++17: `<cstdint>`, `<memory>`, `<string>`.
 *
 * Vincoli di sicurezza e piattaforma:
 *   - Impedisce copie dell'handle (`delete` copy constructor/assignment) per
 *     escludere double-free dell'istanza Rust `AtlasCore`.
 *   - Nessun limite CORS rispetto a chiamate HTTP verso server locali/remoti.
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

/**
 * Custom deleter RAII per `std::unique_ptr<AtlasHandle, AtlasHandleDeleter>`.
 * Consente la distruzione deterministica dell'handle Rust al termine dello scope.
 */
struct AtlasHandleDeleter {
    /**
     * Libera l'handle nativo tramite `atlas_ffi_free` se non nullo.
     * Marcato `noexcept` come richiesto dai distruttori C++ sicuri.
     */
    void operator()(AtlasHandle* ptr) const noexcept;
};

/**
 * Bridge C++17 orientato agli oggetti per Amazon Vega OS (Kepler).
 * Incapsula un singolo `AtlasHandle` con semantica move-only e restituisce
 * stringhe JSON `std::string` gia' liberate sul lato Rust.
 */
class AtlasVegaTurboModule {
public:
    /**
     * Inizializza il core condiviso `atlas-core` nella directory indicata.
     * @param dataDir Percorso della directory dati persistente (`memoria_atlas.json`,
     *                `atlas.db`, `vault.enc`). Se vuota, `atlas_ffi_init` usa la temp dir.
     */
    explicit AtlasVegaTurboModule(const std::string& dataDir);

    /** Distruttore di default: invoca `AtlasHandleDeleter` rilasciando `AtlasHandle*`. */
    ~AtlasVegaTurboModule() = default;

    // Semantica move-only: un `AtlasHandle*` ha un solo proprietario logico.
    AtlasVegaTurboModule(const AtlasVegaTurboModule&) = delete;
    AtlasVegaTurboModule& operator=(const AtlasVegaTurboModule&) = delete;
    AtlasVegaTurboModule(AtlasVegaTurboModule&&) = default;
    AtlasVegaTurboModule& operator=(AtlasVegaTurboModule&&) = default;

    /** Restituisce il JSON `ImpostazioniComplete` con refresh modelli opzionale. */
    std::string getSettingsJson(bool forceRefresh) const;

    /** Salva un oggetto JSON patch nelle impostazioni e restituisce il nuovo stato. */
    std::string saveSettingsJson(const std::string& patchJson) const;

    /** Sincronizza l'elenco modelli AI dai provider configurati (`CatalogoModelliAi`). */
    std::string syncModelsJson(bool forceRefresh) const;

    /** Esegue una richiesta rapida (`QuickAskResponse`) sul core condiviso. */
    std::string quickAskJson(const std::string& prompt) const;

    /** Restituisce le schede essenziali per modalita' auto/TV (`CarCardsPayload`). */
    std::string getCarCardsJson() const;

    /** Recupera meteo corrente e previsioni (`WeatherData`) per i parametri indicati. */
    std::string getWeatherJson(const std::string& params) const;

    /** Restituisce annotazioni, chat corrente e archivio chat (`MemoriaPayload`). */
    std::string getMemoryJson() const;

    /** Aggiunge una nuova annotazione testuale e restituisce `FattoMemoria`. */
    std::string addMemoryJson(const std::string& testo) const;

    /** Elimina un'annotazione per ID intero (`uint64_t`) e restituisce `{ "ok": true }`. */
    std::string deleteMemoryJson(std::uint64_t fattoId) const;

    /** Restituisce la telemetria hardware di sistema (`SystemStats`). */
    std::string getStatsJson() const;

    /** Restituisce notifiche e log correnti (`NotifichePayload`). */
    std::string getNotificationsJson() const;

    /** Sintetizza testo in audio WAV Base64 (`voiceOpt` vuota usa voce predefinita). */
    std::string synthesizeTtsB64Json(
        const std::string& text,
        const std::string& voiceOpt = ""
    ) const;

    /** Esegue una chat completa tramite `stream_chat` aggregato (`weatherJson` opzionale). */
    std::string chatJson(
        const std::string& message,
        const std::string& weatherJson = ""
    ) const;

    /** Restituisce suggerimenti di citta' tramite geocoding Open-Meteo. */
    std::string suggestCitiesJson(const std::string& query) const;

    /** Verifica la raggiungibilita' di Ollama/nodo AI locale (`url` vuota usa default). */
    std::string probeLocalAiJson(const std::string& url = "") const;

    /** Restituisce guida hardware, modelli raccomandati e nodi Mesh LAN (`LocalAiGuide`). */
    std::string getLocalAiGuideJson() const;

    /** Restituisce PIN pairing, QR e lista peer di ATLAS Mesh (`primaryUrl` opzionale). */
    std::string getMeshInfoJson(const std::string& primaryUrl = "") const;

    /** Rigenera il PIN temporaneo locale per il pairing ATLAS Mesh. */
    std::string regenerateMeshPinJson() const;

    /** Esegue auto-discovery mDNS Wi-Fi per nodi ATLAS Mesh e Ollama LAN. */
    std::string discoverMeshLanJson() const;

    /** Aggiunge o aggiorna un peer ATLAS Mesh da payload JSON `MeshPeerInput`. */
    std::string upsertMeshPeerJson(const std::string& inputJson) const;

    /** Elimina un peer ATLAS Mesh dato il suo identificativo. */
    std::string deleteMeshPeerJson(const std::string& peerId) const;

    /** Esegue la sincronizzazione P2P verso il peer ATLAS Mesh indicato. */
    std::string syncMeshPeerJson(const std::string& peerId) const;

    /** Restituisce stato, abitudini e briefing del motore proattivo (`ProactiveState`). */
    std::string getProactiveStateJson() const;

    /** Salva le preferenze proattive da JSON `ProactivePreferences`. */
    std::string saveProactivePrefsJson(const std::string& prefsJson) const;

    /** Valuta regole e alert proattivi con contesto meteo JSON opzionale. */
    std::string evaluateProactiveJson(
        const std::string& weatherJson = "",
        bool forceBriefing = false
    ) const;

    /** Chiude/archivia un alert proattivo per ID mantenendo la deduplicazione giornaliera. */
    std::string dismissProactiveAlertJson(const std::string& alertId) const;

    /** Azzera i contatori locali delle abitudini proattive. */
    std::string resetProactiveHabitsJson() const;

private:
    /** Smart pointer RAII che possiede l'handle opaco restituito da `atlas_ffi_init`. */
    std::unique_ptr<AtlasHandle, AtlasHandleDeleter> handle_;

    /**
     * Converte una stringa C allocata in Rust in `std::string` e la libera subito
     * tramite `atlas_ffi_string_free`, garantendo assenza di memory leak.
     */
    static std::string consumeFfiString(char* rawPtr);
};

} // namespace atlas::vega

#endif /* ATLAS_VEGA_TURBO_MODULE_H */
