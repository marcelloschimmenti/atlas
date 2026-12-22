/**
 * ATLAS Android Auto - Schermata Principale & Risposta Rapida alla Guida
 *
 * Ruolo del file:
 *   Implementa le due schermate conformi alle linee guida Android for Cars
 *   (`androidx.car.app`) dedicate all'interazione sicura durante la guida.
 *
 * Architettura e flusso dati:
 *   1. `AtlasCarScreen` interroga in modo sincrono `AtlasCoreBridge.getCarCards()`
 *      e costruisce un `ListTemplate` limitato a un massimo di 6 schede rapide
 *      per rispettare i vincoli anti-distrazione di Android Auto.
 *   2. Se una scheda contiene un `prompt` o l'utente tocca "Briefing", apre
 *      `AtlasCarReplyScreen`, che esegue `quickAsk` su un `ExecutorService`
 *      singolo in background evitando di bloccare il thread UI del veicolo.
 *   3. Al termine della richiesta, `AtlasCarReplyScreen` aggiorna il
 *      `MessageTemplate` via `invalidate()` e avvia la lettura vocale automatica
 *      tramite `TextToSpeech` in lingua italiana (`Locale.ITALIAN`).
 *
 * Componenti principali:
 *   - `AtlasCarScreen`: menu principale a lista con azioni strip ("Briefing", "Aggiorna").
 *   - `AtlasCarReplyScreen`: vista di caricamento/risposta con controllo TTS ("Ascolta"/"Ferma Voce").
 *
 * Dipendenze rilevanti:
 *   `androidx.car.app.model.*`, `android.speech.tts.TextToSpeech`,
 *   `androidx.lifecycle.DefaultLifecycleObserver`, `AtlasCoreBridge`.
 *
 * Vincoli di sicurezza e ciclo di vita:
 *   - `bridge.close()` e `executor.shutdownNow()` in `AtlasCarScreen.onDestroy`.
 *   - `tts.stop()` e `tts.shutdown()` in `AtlasCarReplyScreen.onDestroy`.
 *   - Stato condiviso tra thread background e UI marcato `@Volatile`.
 */
package com.atlas.assistant.auto

import android.speech.tts.TextToSpeech
import androidx.car.app.CarContext
import androidx.car.app.Screen
import androidx.car.app.model.Action
import androidx.car.app.model.ActionStrip
import androidx.car.app.model.ItemList
import androidx.car.app.model.ListTemplate
import androidx.car.app.model.MessageTemplate
import androidx.car.app.model.Row
import androidx.car.app.model.Template
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import java.util.Locale
import java.util.concurrent.Executors

// ============================================================================
// 1. Schermata Lista Azioni Rapide `AtlasCarScreen`
// ============================================================================

/**
 * Schermata principale di Android Auto basata su `ListTemplate`.
 *
 * Mantiene la proprieta' dell'istanza [AtlasCoreBridge] e dell'executor a singolo
 * thread condivisi con le schermate figlio [AtlasCarReplyScreen] aperte nello stack.
 */
class AtlasCarScreen(carContext: CarContext) : Screen(carContext) {
    /** Bridge JNI condiviso verso `atlas-core` sulla directory dati dell'app. */
    private val bridge = AtlasCoreBridge(carContext)

    /** Executor seriale dedicato alle chiamate di rete/AI per non bloccare il thread UI auto. */
    private val executor = Executors.newSingleThreadExecutor()

    init {
        // Libera handle nativo Rust e thread pool quando la schermata viene distrutta definitivamente.
        lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onDestroy(owner: LifecycleOwner) {
                bridge.close()
                executor.shutdownNow()
            }
        })
    }

    /**
     * Costruisce il `ListTemplate` aggiornato con fino a 6 schede rapide di `atlas-core`.
     *
     * Le righe dotate di `prompt` non vuoto aprono [AtlasCarReplyScreen] con lettura
     * vocale automatica (`autoSpeak = true`). L'`ActionStrip` superiore espone
     * inoltre l'azione rapida "Briefing" e il pulsante manuale "Aggiorna".
     */
    override fun onGetTemplate(): Template {
        val result = bridge.getCarCards()
        val listBuilder = ItemList.Builder()

        // Limite di 6 elementi imposto dalle norme UX anti-distrazione di Android Auto.
        for (card in result.cards.take(6)) {
            val rowBuilder = Row.Builder()
                .setTitle(card.titolo)
                .addText(card.sottotitolo)

            val promptText = card.prompt
            if (!promptText.isNullOrBlank()) {
                rowBuilder.setOnClickListener {
                    screenManager.push(
                        AtlasCarReplyScreen(carContext, bridge, card.titolo, promptText, executor, autoSpeak = true),
                    )
                }
            }
            listBuilder.addItem(rowBuilder.build())
        }

        return ListTemplate.Builder()
            .setSingleList(listBuilder.build())
            .setTitle("ATLAS · Guida")
            .setHeaderAction(Action.APP_ICON)
            .setActionStrip(
                ActionStrip.Builder()
                    .addAction(
                        Action.Builder()
                            .setTitle("Briefing")
                            .setOnClickListener {
                                screenManager.push(
                                    AtlasCarReplyScreen(
                                        carContext,
                                        bridge,
                                        "Briefing Rapido",
                                        "Dammi un briefing rapido di meteo, impegni e avvisi importanti per chi sta guidando.",
                                        executor,
                                        autoSpeak = true,
                                    ),
                                )
                            }
                            .build(),
                    )
                    .addAction(
                        Action.Builder()
                            .setTitle("Aggiorna")
                            .setOnClickListener { invalidate() }
                            .build(),
                    )
                    .build(),
            )
            .build()
    }
}

// ============================================================================
// 2. Schermata Risposta Vocale / Testo `AtlasCarReplyScreen`
// ============================================================================

/**
 * Schermata `MessageTemplate` che esegue un prompt rapido e legge la risposta ad alta voce.
 *
 * @param carContext Contesto Android Auto fornito dalla sessione.
 * @param bridge Ponte JNI condiviso (non viene chiuso qui: la ownership resta a [AtlasCarScreen]).
 * @param title Titolo mostrato nella barra superiore della schermata.
 * @param prompt Richiesta testuale inviata a `atlas-core` tramite `quickAsk`.
 * @param executor Executor condiviso per eseguire la chiamata bloccante in background.
 * @param autoSpeak Se `true`, avvia automaticamente la sintesi vocale italiana appena disponibile.
 */
class AtlasCarReplyScreen(
    carContext: CarContext,
    private val bridge: AtlasCoreBridge,
    private val title: String,
    private val prompt: String,
    private val executor: java.util.concurrent.ExecutorService,
    private val autoSpeak: Boolean = false,
) : Screen(carContext) {

    /** Indica se la richiesta `quickAsk` e' ancora in esecuzione in background. */
    @Volatile
    private var loading = true

    /** Testo visualizzato nel `MessageTemplate` e passato al motore TTS italiano. */
    @Volatile
    private var answerText = "Elaborazione ATLAS in corso..."

    /** Flag di stato UI per alternare il pulsante tra "Ascolta" e "Ferma Voce". */
    @Volatile
    private var speaking = false

    /** Istanza Android `TextToSpeech` legata al ciclo di vita della schermata. */
    private var tts: TextToSpeech? = null

    /** Diventa `true` solo dopo il callback di inizializzazione `TextToSpeech.SUCCESS`. */
    private var ttsReady = false

    init {
        // Inizializzazione asincrona TTS con lingua italiana; se la risposta e' gia' arrivata, avvia la voce.
        tts = TextToSpeech(carContext.applicationContext) { status ->
            if (status == TextToSpeech.SUCCESS) {
                tts?.language = Locale.ITALIAN
                ttsReady = true
                if (!loading && autoSpeak) {
                    speakAnswer()
                }
            }
        }

        // Ferma e rilascia le risorse audio del motore TTS uscendo dalla schermata.
        lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onDestroy(owner: LifecycleOwner) {
                tts?.stop()
                tts?.shutdown()
                tts = null
            }
        })

        // Esegue subito la query AI fuori dal thread UI e richiede il ridisegno del template.
        executor.execute {
            answerText = bridge.quickAsk(prompt)
            loading = false
            if (autoSpeak && ttsReady) {
                speakAnswer()
            }
            invalidate()
        }
    }

    /**
     * Avvia la lettura vocale di [answerText] sostituendo eventuali frasi in coda (`QUEUE_FLUSH`).
     *
     * No-op sicuro se il motore TTS non e' pronto o se il testo e' vuoto.
     * Effetti collaterali: invia audio allo stream di sistema e aggiorna la UI via `invalidate()`.
     */
    private fun speakAnswer() {
        val engine = tts ?: return
        if (!ttsReady || answerText.isBlank()) return
        speaking = true
        engine.speak(answerText, TextToSpeech.QUEUE_FLUSH, null, "atlas_car_reply")
        invalidate()
    }

    /**
     * Interrompe immediatamente la sintesi vocale corrente e aggiorna l'etichetta del pulsante.
     */
    private fun stopSpeaking() {
        tts?.stop()
        speaking = false
        invalidate()
    }

    /**
     * Costruisce il `MessageTemplate` in stato di caricamento oppure con le azioni finali.
     *
     * A caricamento concluso espone:
     * - "Ascolta" / "Ferma Voce" per controllare manualmente la lettura TTS;
     * - "Aggiorna" per rilanciare lo stesso prompt in background.
     */
    override fun onGetTemplate(): Template {
        val builder = MessageTemplate.Builder(answerText)
            .setTitle(title)
            .setHeaderAction(Action.BACK)

        if (loading) {
            builder.setLoading(true)
        } else {
            builder.addAction(
                Action.Builder()
                    .setTitle(if (speaking) "Ferma Voce" else "Ascolta")
                    .setOnClickListener {
                        if (speaking) stopSpeaking() else speakAnswer()
                    }
                    .build(),
            )
            builder.addAction(
                Action.Builder()
                    .setTitle("Aggiorna")
                    .setOnClickListener {
                        stopSpeaking()
                        loading = true
                        answerText = "Aggiornamento in corso..."
                        invalidate()
                        executor.execute {
                            answerText = bridge.quickAsk(prompt)
                            loading = false
                            if (autoSpeak && ttsReady) {
                                speakAnswer()
                            }
                            invalidate()
                        }
                    }
                    .build(),
            )
        }

        return builder.build()
    }
}
