// ============================================================================
// ATLAS Android - Quick Settings Tile (`TileService` API 24+)
//
// Consente di aggiungere un riquadro rapido "ATLAS" nella tendina delle
// Impostazioni Rapide Android per aprire immediatamente l'Overlay Rapido
// ovunque ci si trovi sul dispositivo.
// ============================================================================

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

/** Tile rapido nelle impostazioni di sistema Android per il richiamo istantaneo di ATLAS. */
@RequiresApi(Build.VERSION_CODES.N)
class AtlasQuickTileService : TileService() {

    override fun onStartListening() {
        super.onStartListening()
        val tile = qsTile ?: return
        tile.state = Tile.STATE_ACTIVE
        tile.label = "ATLAS"
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            tile.subtitle = "Assistente AI"
        }
        tile.updateTile()
    }

    @SuppressLint("StartActivityAndCollapseDeprecated")
    override fun onClick() {
        super.onClick()
        val launchIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_SINGLE_TOP or
                Intent.FLAG_ACTIVITY_CLEAR_TOP
            putExtra("atlas_trigger", "quick_tile")
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val pi = PendingIntent.getActivity(
                this,
                505,
                launchIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            startActivityAndCollapse(pi)
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(launchIntent)
        }
    }
}
