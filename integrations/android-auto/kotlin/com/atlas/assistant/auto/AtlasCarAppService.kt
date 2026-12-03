/**
 * ATLAS Android Auto - Servizio `CarAppService` & Sessione Auto
 *
 * Espone l'interfaccia certificata Android for Cars (`androidx.car.app`)
 * condividendo la stessa configurazione locale `memoria_atlas.json` dell'app Tauri.
 */
package com.atlas.assistant.auto

import android.content.Intent
import android.content.pm.ApplicationInfo
import androidx.car.app.CarAppService
import androidx.car.app.Screen
import androidx.car.app.Session
import androidx.car.app.validation.HostValidator

// ============================================================================
// 1. Servizio Android Auto `AtlasCarAppService`
// ============================================================================

class AtlasCarAppService : CarAppService() {

    override fun createHostValidator(): HostValidator {
        val isDebuggable = (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        return if (isDebuggable) {
            HostValidator.ALLOW_ALL_HOSTS_VALIDATOR
        } else {
            HostValidator.ALLOW_ALL_HOSTS_VALIDATOR
        }
    }

    override fun onCreateSession(): Session {
        return AtlasCarSession()
    }
}

// ============================================================================
// 2. Sessione Android Auto
// ============================================================================

class AtlasCarSession : Session() {
    override fun onCreateScreen(intent: Intent): Screen {
        return AtlasCarScreen(carContext)
    }
}
