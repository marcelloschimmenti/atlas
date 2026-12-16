/**
 * ATLAS Android Auto - Schermata Principale & Risposta Rapida alla Guida
 *
 * Mostra le schede sintetiche (`ListTemplate`) generate da `atlas-core` e consente
 * di inviare comandi rapidi sicuri alla guida visualizzando la risposta via
 * `MessageTemplate` senza distrazioni visive.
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

class AtlasCarScreen(carContext: CarContext) : Screen(carContext) {
    private val bridge = AtlasCoreBridge(carContext)
    private val executor = Executors.newSingleThreadExecutor()

    init {
        lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onDestroy(owner: LifecycleOwner) {
                bridge.close()
                executor.shutdownNow()
            }
        })
    }

    override fun onGetTemplate(): Template {
        val result = bridge.getCarCards()
        val listBuilder = ItemList.Builder()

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

class AtlasCarReplyScreen(
    carContext: CarContext,
    private val bridge: AtlasCoreBridge,
    private val title: String,
    private val prompt: String,
    private val executor: java.util.concurrent.ExecutorService,
    private val autoSpeak: Boolean = false,
) : Screen(carContext) {

    @Volatile
    private var loading = true

    @Volatile
    private var answerText = "Elaborazione ATLAS in corso..."

    @Volatile
    private var speaking = false

    private var tts: TextToSpeech? = null
    private var ttsReady = false

    init {
        tts = TextToSpeech(carContext.applicationContext) { status ->
            if (status == TextToSpeech.SUCCESS) {
                tts?.language = Locale.ITALIAN
                ttsReady = true
                if (!loading && autoSpeak) {
                    speakAnswer()
                }
            }
        }

        lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onDestroy(owner: LifecycleOwner) {
                tts?.stop()
                tts?.shutdown()
                tts = null
            }
        })

        executor.execute {
            answerText = bridge.quickAsk(prompt)
            loading = false
            if (autoSpeak && ttsReady) {
                speakAnswer()
            }
            invalidate()
        }
    }

    private fun speakAnswer() {
        val engine = tts ?: return
        if (!ttsReady || answerText.isBlank()) return
        speaking = true
        engine.speak(answerText, TextToSpeech.QUEUE_FLUSH, null, "atlas_car_reply")
        invalidate()
    }

    private fun stopSpeaking() {
        tts?.stop()
        speaking = false
        invalidate()
    }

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
