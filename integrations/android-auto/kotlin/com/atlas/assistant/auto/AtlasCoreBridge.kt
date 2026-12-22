/**
 * ATLAS Android Auto - Ponte Kotlin Thread-Safe verso `libatlas_tauri_lib.so` (o `libatlas_ffi.so`)
 *
 * Ruolo del file:
 *   Fornisce il layer di interoperabilita' JNI tra le schermate Android Auto
 *   (`AtlasCarScreen`, `AtlasCarReplyScreen`) e il motore condiviso Rust `atlas-core`.
 *
 * Architettura e flusso dati:
 *   1. Al primo caricamento della classe, il blocco `companion object` tenta
 *      `System.loadLibrary("atlas_tauri_lib")` (libreria integrata nell'APK Tauri)
 *      e in fallback `"atlas_ffi"` (build standalone C-ABI/JNI).
 *   2. L'handle nativo (`Long` rappresentante il puntatore `*mut AtlasHandle`)
 *      viene inizializzato in modo pigro e sincronizzato (`@Synchronized`) sulla
 *      stessa directory dati `context.filesDir.absolutePath` usata dall'app Tauri
 *      (`atlas.db` e `vault.enc`).
 *   3. Le risposte JSON restituite dalle funzioni `external fun` vengono decodificate
 *      con `org.json.JSONObject` in modelli Kotlin tipizzati o stringhe pronte per
 *      visualizzazione e lettura vocale TTS.
 *
 * Componenti principali:
 *   - `CarCardItem` e `CarCardsResult`: modelli dati immutabili per il `ListTemplate`.
 *   - `AtlasCoreBridge`: wrapper JNI con gestione sicura dell'handle e fallback di errore.
 *
 * Vincoli di sicurezza e memoria:
 *   - `ensureHandle()` e `close()` sono `@Synchronized` per prevenire race condition,
 *     doppie inizializzazioni o double-free sul puntatore nativo.
 *   - Se la libreria nativa non e' presente nell'APK, nessun crash: i metodi restituiscono
 *     schede e messaggi informativi di fallback.
 */
package com.atlas.assistant.auto

import android.content.Context
import org.json.JSONObject

// ============================================================================
// 1. Modelli Dati per Schede Android Auto
// ============================================================================

/**
 * Singola scheda rapida mostrata nella lista principale di Android Auto.
 *
 * @property id Identificativo univoco della scheda (usato come fallback `"card-$i"`).
 * @property titolo Titolo sintetico ben leggibile sul cruscotto.
 * @property sottotitolo Breve testo di contesto sotto al titolo.
 * @property prompt Prompt opzionale inviato ad ATLAS al tocco; se `null` la riga non e' cliccabile.
 */
data class CarCardItem(
    val id: String,
    val titolo: String,
    val sottotitolo: String,
    val prompt: String?
)

/**
 * Risultato aggregato restituito da `nativeGetCarCards`.
 *
 * @property aiOnline Indica se almeno un provider AI locale/cloud risulta operativo.
 * @property hasApiKey Indica se una chiave API cloud e' configurata nel vault locale.
 * @property cittaDefault Citta' predefinita usata per meteo e briefing contestuali.
 * @property cards Elenco ordinato delle schede rapide da mostrare in `ListTemplate`.
 */
data class CarCardsResult(
    val aiOnline: Boolean,
    val hasApiKey: Boolean,
    val cittaDefault: String,
    val cards: List<CarCardItem>
)

// ============================================================================
// 2. Wrapper Bridge JNI `AtlasCoreBridge`
// ============================================================================

/**
 * Adattatore JNI thread-safe che gestisce il ciclo di vita di `AtlasHandle`.
 *
 * @param context Contesto Android usato unicamente per ricavare `context.filesDir`.
 */
class AtlasCoreBridge(context: Context) {
    /** Percorso assoluto della directory privata interna condivisa con Tauri (`atlas.db`, `vault.enc`). */
    private val dataDirPath: String = context.filesDir.absolutePath

    /** Indirizzo numerico del puntatore opaco nativo (`0L` = non inizializzato o liberato). */
    private var handlePtr: Long = 0L

    /** Crea lato nativo un nuovo `AtlasHandle` legato a `dataDir` e restituisce il puntatore. */
    private external fun nativeInit(dataDir: String): Long

    /** Distrugge lato nativo l'istanza `AtlasHandle` puntata da `handlePtr`. */
    private external fun nativeFree(handlePtr: Long)

    /** Restituisce il JSON `CarCardsPayload` prodotto da `atlas-core`. */
    private external fun nativeGetCarCards(handlePtr: Long): String

    /** Esegue `atlas-core::quick_ask` e restituisce il JSON `QuickAskResponse`. */
    private external fun nativeQuickAsk(handlePtr: Long, prompt: String): String

    companion object {
        /** Stato globale condiviso del caricamento della libreria nativa `.so`. */
        @Volatile
        private var nativeLoaded = false

        init {
            // Preferisce la libreria integrata nell'APK Tauri, con fallback sulla libreria FFI standalone.
            nativeLoaded = loadFirstAvailable("atlas_tauri_lib", "atlas_ffi")
        }

        /**
         * Tenta di caricare in ordine la prima libreria nativa disponibile nell'APK.
         *
         * @param names Nomi logici delle librerie senza prefisso `lib` ne' estensione `.so`.
         * @return `true` se una libreria e' stata caricata con successo, `false` altrimenti.
         */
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

    /**
     * Restituisce un puntatore valido a `AtlasHandle`, inizializzandolo se necessario.
     *
     * Protetto da `@Synchronized` per impedire che due chiamate concorrenti creino
     * due handle nativi sovrascrivendo e disperdendo in memoria il primo puntatore.
     *
     * @return Indirizzo nativo valido oppure `0L` se la libreria `.so` non e' disponibile.
     */
    @Synchronized
    private fun ensureHandle(): Long {
        if (!nativeLoaded) return 0L
        if (handlePtr == 0L) {
            handlePtr = nativeInit(dataDirPath)
        }
        return handlePtr
    }

    /**
     * Restituisce le schede essenziali e sicure alla guida generate da `atlas-core`.
     *
     * Gestisce in sicurezza due fallback distinti:
     * - modulo nativo assente (`ptr == 0L`): scheda informativa di attesa collegamento;
     * - JSON non valido o eccezione JNI: scheda di errore leggibile senza crash.
     *
     * @return Istanza di [CarCardsResult] sempre utilizzabile dalla UI automotive.
     */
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
                            // Distingue esplicitamente `null` JSON dalla stringa letterale `"null"` di optString.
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

    /**
     * Esegue una richiesta testuale rapida su `atlas-core` restituendo la risposta pulita.
     *
     * Effetti collaterali: operazione bloccante (rete/AI sul `Runtime` Tokio nativo);
     * va invocata esclusivamente su un thread in background.
     *
     * @param prompt Richiesta utente in linguaggio naturale.
     * @return Campo `"risposta"` del JSON se valorizzato, altrimenti `"error"` o messaggio di fallback.
     */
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

    /**
     * Libera esplicitamente la memoria nativa associata ad `AtlasHandle`.
     *
     * Sincronizzato con [ensureHandle] e idempotente: dopo la liberazione resetta
     * `handlePtr = 0L` per scongiurare double-free o use-after-free.
     */
    @Synchronized
    fun close() {
        if (nativeLoaded && handlePtr != 0L) {
            nativeFree(handlePtr)
            handlePtr = 0L
        }
    }
}
