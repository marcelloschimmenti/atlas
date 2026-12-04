/**
 * ATLAS Android Auto - Ponte Kotlin Thread-Safe verso `libatlas_tauri_lib.so` (o `libatlas_ffi.so`)
 *
 * Carica la libreria nativa integrata nell'APK Tauri (`atlas_tauri_lib`, con fallback
 * su `atlas_ffi` per build standalone) e gestisce il ciclo di vita dell'handle condiviso
 * sulla stessa directory dati `atlas.db` + `vault.enc` dell'app Android.
 */
package com.atlas.assistant.auto

import android.content.Context
import org.json.JSONObject

// ============================================================================
// 1. Modelli Dati per Schede Android Auto
// ============================================================================

data class CarCardItem(
    val id: String,
    val titolo: String,
    val sottotitolo: String,
    val prompt: String?
)

data class CarCardsResult(
    val aiOnline: Boolean,
    val hasApiKey: Boolean,
    val cittaDefault: String,
    val cards: List<CarCardItem>
)

// ============================================================================
// 2. Wrapper Bridge JNI `AtlasCoreBridge`
// ============================================================================

class AtlasCoreBridge(context: Context) {
    private val dataDirPath: String = context.filesDir.absolutePath
    private var handlePtr: Long = 0L

    private external fun nativeInit(dataDir: String): Long
    private external fun nativeFree(handlePtr: Long)
    private external fun nativeGetCarCards(handlePtr: Long): String
    private external fun nativeQuickAsk(handlePtr: Long, prompt: String): String

    companion object {
        @Volatile
        private var nativeLoaded = false

        init {
            nativeLoaded = loadFirstAvailable("atlas_tauri_lib", "atlas_ffi")
        }

        private fun loadFirstAvailable(vararg names: String): Boolean {
            for (lib in names) {
                try {
                    System.loadLibrary(lib)
                    return true
                } catch (_: UnsatisfiedLinkError) {
                    // Prova il prossimo nome libreria disponibile nell'APK
                }
            }
            return false
        }
    }

    /** Verifica se la libreria nativa ATLAS e' disponibile nell'APK. */
    fun isNativeAvailable(): Boolean = nativeLoaded

    @Synchronized
    private fun ensureHandle(): Long {
        if (!nativeLoaded) return 0L
        if (handlePtr == 0L) {
            handlePtr = nativeInit(dataDirPath)
        }
        return handlePtr
    }

    /** Restituisce le schede essenziali e sicure alla guida generate da `atlas-core`. */
    fun getCarCards(): CarCardsResult {
        val ptr = ensureHandle()
        if (ptr == 0L) {
            return CarCardsResult(
                aiOnline = false,
                hasApiKey = false,
                cittaDefault = "Palermo",
                cards = listOf(
                    CarCardItem(
                        id = "native-missing",
                        titolo = "ATLAS Core in attesa di collegamento",
                        sottotitolo = "Apri ATLAS sul telefono per configurare o aggiornare la sessione",
                        prompt = null
                    )
                )
            )
        }

        return try {
            val raw = nativeGetCarCards(ptr)
            val json = JSONObject(raw)
            val arr = json.optJSONArray("cards")
            val cards = mutableListOf<CarCardItem>()
            if (arr != null) {
                for (i in 0 until arr.length()) {
                    val obj = arr.getJSONObject(i)
                    cards.add(
                        CarCardItem(
                            id = obj.optString("id", "card-$i"),
                            titolo = obj.optString("titolo", "ATLAS"),
                            sottotitolo = obj.optString("sottotitolo", ""),
                            prompt = if (obj.has("prompt") && !obj.isNull("prompt")) {
                                obj.optString("prompt")
                            } else {
                                null
                            }
                        )
                    )
                }
            }
            CarCardsResult(
                aiOnline = json.optBoolean("ai_online", false),
                hasApiKey = json.optBoolean("has_api_key", false),
                cittaDefault = json.optString("citta_default", "Palermo"),
                cards = cards
            )
        } catch (err: Exception) {
            CarCardsResult(
                aiOnline = false,
                hasApiKey = false,
                cittaDefault = "Palermo",
                cards = listOf(
                    CarCardItem(
                        id = "error",
                        titolo = "Errore caricamento schede",
                        sottotitolo = err.message ?: "Errore imprevisto",
                        prompt = null
                    )
                )
            )
        }
    }

    /** Esegue una richiesta testuale rapida su `atlas-core` restituendo la risposta pulita. */
    fun quickAsk(prompt: String): String {
        val ptr = ensureHandle()
        if (ptr == 0L) {
            return "Modulo nativo ATLAS non disponibile in questa build."
        }
        return try {
            val raw = nativeQuickAsk(ptr, prompt)
            val json = JSONObject(raw)
            json.optString("risposta").ifBlank {
                json.optString("error", "Nessuna risposta ricevuta da ATLAS.")
            }
        } catch (err: Exception) {
            "Errore richiesta ATLAS: ${err.message ?: "sconosciuto"}"
        }
    }

    /** Libera esplicitamente la memoria nativa associata ad `AtlasHandle`. */
    @Synchronized
    fun close() {
        if (nativeLoaded && handlePtr != 0L) {
            nativeFree(handlePtr)
            handlePtr = 0L
        }
    }
}
