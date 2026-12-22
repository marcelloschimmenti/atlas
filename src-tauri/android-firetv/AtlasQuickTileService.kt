/**
 * ATLAS Android - Quick Settings Tile (`TileService` API 24+)
 *
 * Ruolo del file:
 *   Fornisce un riquadro interattivo "ATLAS" nella tendina delle Impostazioni
 *   Rapide di Android (API 24+ / Nougat), consentendo all'utente di richiamare
 *   l'app principale in modalita' overlay/trigger rapido da qualsiasi schermata.
 *
 * Architettura e flusso dati:
 *   1. Quando l'utente apre la tendina, Android invoca `onStartListening()`, che
 *      imposta stato attivo, etichetta e sottotitolo del tile (API 29+).
 *   2. Al tocco del tile, `onClick()` costruisce un `Intent` diretto a
 *      `MainActivity` con extra `"atlas_trigger" = "quick_tile"`.
 *   3. Su Android 14+ (API 34 / Upside Down Cake) usa la variante sicura con
 *      `PendingIntent` immutabile; sulle versioni precedenti ricorre
 *      all'overload legacy di `startActivityAndCollapse`.
 *
 * Dipendenze rilevanti:
 *   `android.service.quicksettings.TileService`, `PendingIntent`, `MainActivity`.
 *
 * Vincoli di sicurezza e piattaforma:
 *   - `@RequiresApi(Build.VERSION_CODES.N)` per garantire compatibilita' con il servizio.
 *   - `PendingIntent.FLAG_IMMUTABLE` obbligatorio su Android 12+ per impedire
 *     la manipolazione esterna dell'`Intent` di avvio.
 */

package com.atlas.assistant

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import androidx.annotation.RequiresApi

// ============================================================================
// 1. Servizio Quick Settings Tile Android
// ============================================================================

/**
 * Tile rapido nelle Impostazioni Rapide di Android per il richiamo istantaneo di ATLAS.
 *
 * Gestisce sia la rappresentazione visiva del riquadro nella tendina sia l'avvio
 * di `MainActivity` con un trigger dedicato che la WebView consuma all'apertura.
 */
@RequiresApi(Build.VERSION_CODES.N)
class AtlasQuickTileService : TileService() {

    /**
     * Aggiorna aspetto e stato del tile ogni volta che il pannello rapido diventa visibile.
     *
     * Effetti collaterali: modifica `qsTile` in memoria di sistema e richiama `updateTile()`.
     * Se il sistema non fornisce un tile collegato (`qsTile == null`), esce senza errori.
     */
    override fun onStartListening() {
        super.onStartListening()
        val tile = qsTile ?: return
        tile.state = Tile.STATE_ACTIVE
        tile.label = "ATLAS"
        // Il sottotitolo sui Quick Settings Tile e' supportato a partire da Android 10 (API 29).
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            tile.subtitle = "Assistente AI"
        }
        tile.updateTile()
    }

    /**
     * Gestisce il tocco dell'utente sul riquadro "ATLAS", chiude la tendina e apre l'app.
     *
     * Flag dell'`Intent`:
     * - `FLAG_ACTIVITY_NEW_TASK`: necessario per avviare un'Activity da un `Service`.
     * - `FLAG_ACTIVITY_SINGLE_TOP` + `FLAG_ACTIVITY_CLEAR_TOP`: riutilizza l'istanza
     *   gia' aperta consegnando l'extra `atlas_trigger` tramite `onNewIntent`.
     *
     * Effetti collaterali: chiude la tendina di sistema e porta in primo piano `MainActivity`.
     */
    @SuppressLint("StartActivityAndCollapseDeprecated")
    override fun onClick() {
        super.onClick()
        val launchIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_SINGLE_TOP or
                Intent.FLAG_ACTIVITY_CLEAR_TOP
            putExtra("atlas_trigger", "quick_tile")
        }

        // Da Android 14 (API 34) e' obbligatorio usare l'overload con PendingIntent.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            // Request code fisso 505: aggiorna l'eventuale PendingIntent precedente e lo rende immutabile.
            val pi = PendingIntent.getActivity(
                this,
                505,
                launchIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            startActivityAndCollapse(pi)
        } else {
            // Fallback per Android 7.0 - 13 dove la variante Intent e' ancora supportata.
            @Suppress("DEPRECATION")
            startActivityAndCollapse(launchIntent)
        }
    }
}
