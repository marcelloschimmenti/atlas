/**
 * ATLAS Android - Widget Home Rapido (`AppWidgetProvider`, Fase 29)
 *
 * Ruolo del file:
 *   Implementa il widget per la schermata Home di Android con tre azioni rapide
 *   immediate:
 *     1. `Briefing` (`atlas_trigger = "widget_briefing"`): apre la modale
 *        Briefing & Timeline giornaliera;
 *     2. `Focus` (`atlas_trigger = "widget_focus"`): apre la modale Routine &
 *        Focus per avviare o controllare il timer di concentrazione;
 *     3. `Voce` (`atlas_trigger = "widget_voice"`): apre il Richiamo Rapido
 *        di ATLAS per inviare comandi o domande vocali.
 *
 * Architettura e flusso dati:
 *   - Ogni pulsante del layout `R.layout.atlas_home_widget` viene associato a
 *     un `PendingIntent` immutabile diretto a `MainActivity` con `requestCode`
 *     distinto (601, 602, 603) così Android mantiene separati i tre intent.
 *   - L'Activity riceve l'extra `atlas_trigger` in `onCreate` oppure `onNewIntent`
 *     (`FLAG_ACTIVITY_SINGLE_TOP | FLAG_ACTIVITY_CLEAR_TOP`) e lo inoltra alla
 *     WebView React (`window.__atlasSystemTrigger` / `consumePendingTrigger`).
 *
 * Vincoli di sicurezza e piattaforma:
 *   - Nessun servizio in background o polling: impronta RAM quasi nulla.
 *   - `PendingIntent.FLAG_IMMUTABLE` obbligatorio su Android 12+ (API 31+).
 *   - `updatePeriodMillis="0"` nel descrittore XML per evitare risvegli inutili
 *     della CPU e consumo batteria.
 */

package com.atlas.assistant

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.widget.RemoteViews

// ============================================================================
// 1. Provider Widget Home Android
// ============================================================================

/**
 * Widget Home leggero di ATLAS con scorciatoie verso Briefing, Focus e Voce.
 */
class AtlasHomeWidgetProvider : AppWidgetProvider() {

    /**
     * Aggiorna tutte le istanze attive del widget nella schermata Home collegando
     * i tre pulsanti rapidi ai rispettivi `PendingIntent` verso `MainActivity`.
     *
     * @param context Contesto Android del receiver.
     * @param appWidgetManager Gestore di sistema dei widget.
     * @param appWidgetIds Array degli ID di istanza da aggiornare.
     */
    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        for (appWidgetId in appWidgetIds) {
            val views = RemoteViews(context.packageName, R.layout.atlas_home_widget)

            // Collega ogni pulsante al trigger corrispondente con requestCode univoco.
            views.setOnClickPendingIntent(
                R.id.atlas_widget_btn_briefing,
                buildTriggerPendingIntent(context, 601, "widget_briefing"),
            )
            views.setOnClickPendingIntent(
                R.id.atlas_widget_btn_focus,
                buildTriggerPendingIntent(context, 602, "widget_focus"),
            )
            views.setOnClickPendingIntent(
                R.id.atlas_widget_btn_voice,
                buildTriggerPendingIntent(context, 603, "widget_voice"),
            )

            appWidgetManager.updateAppWidget(appWidgetId, views)
        }
    }

    /**
     * Costruisce un `PendingIntent` immutabile che avvia o porta in primo piano
     * `MainActivity` passando il trigger richiesto nell'extra `"atlas_trigger"`.
     *
     * @param context Contesto applicativo.
     * @param requestCode Codice univoco per distinguere i pulsanti del widget.
     * @param trigger Identificativo simbolico consumato dal frontend React.
     * @return `PendingIntent` pronto per `RemoteViews.setOnClickPendingIntent`.
     */
    private fun buildTriggerPendingIntent(
        context: Context,
        requestCode: Int,
        trigger: String,
    ): PendingIntent {
        val intent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_SINGLE_TOP or
                Intent.FLAG_ACTIVITY_CLEAR_TOP
            putExtra("atlas_trigger", trigger)
        }
        return PendingIntent.getActivity(
            context,
            requestCode,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }
}
