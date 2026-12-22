/**
 * ATLAS Android Auto - Servizio `CarAppService` & Sessione Auto
 *
 * Ruolo del file:
 *   Entry point Android for Cars (`androidx.car.app`) per esporre l'interfaccia
 *   di ATLAS sul display dell'auto tramite Android Auto.
 *
 * Architettura e flusso dati:
 *   1. L'host Android Auto (es. DHU in sviluppo o head unit del veicolo) si collega
 *      a `AtlasCarAppService`.
 *   2. `createHostValidator()` valida il client host autorizzato a connettersi.
 *   3. `onCreateSession()` crea una `AtlasCarSession` che a sua volta istanzia
 *      la schermata principale `AtlasCarScreen` condividendo `atlas.db` e `vault.enc`
 *      dell'app Tauri tramite il ponte JNI `AtlasCoreBridge`.
 *
 * Dipendenze rilevanti:
 *   `androidx.car.app` (`CarAppService`, `Session`, `Screen`, `HostValidator`).
 *
 * Vincoli di sicurezza e piattaforma:
 *   - Attualmente `createHostValidator()` restituisce `ALLOW_ALL_HOSTS_VALIDATOR`
 *     in entrambi i rami (debug e release) per facilitare test multi-host e
 *     installazione sideload: prima della pubblicazione sul Play Store sara'
 *     opportuno limitare il ramo release con una allowlist firmata.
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

/**
 * Servizio esportato registrato nel manifest Android Auto che gestisce la
 * validazione dell'host automotive e la creazione delle sessioni di guida.
 */
class AtlasCarAppService : CarAppService() {

    /**
     * Definisce la policy di validazione per l'host Android Auto chiamante.
     *
     * @return Istanza di `HostValidator` usata da `androidx.car.app` per accettare
     *         o rifiutare il binding del servizio da parte del cruscotto.
     */
    override fun createHostValidator(): HostValidator {
        // Verifica il flag di debug dell'APK per distinguere ambienti di test e produzione.
        val isDebuggable = (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        return if (isDebuggable) {
            HostValidator.ALLOW_ALL_HOSTS_VALIDATOR
        } else {
            // Scelta compatibile con distribuzioni sideload / DHU; da restringere per Play Store.
            HostValidator.ALLOW_ALL_HOSTS_VALIDATOR
        }
    }

    /**
     * Istanzia una nuova sessione Android Auto per ogni connessione dell'head unit.
     *
     * @return Nuova istanza di [AtlasCarSession].
     */
    override fun onCreateSession(): Session {
        return AtlasCarSession()
    }
}

// ============================================================================
// 2. Sessione Android Auto
// ============================================================================

/**
 * Sessione logica Android Auto che controlla lo stack delle schermate automotive.
 */
class AtlasCarSession : Session() {

    /**
     * Restituisce la schermata iniziale mostrata sul display del veicolo all'avvio.
     *
     * @param intent Intent di avvio ricevuto dall'host Android Auto.
     * @return Istanza di [AtlasCarScreen] collegata al `carContext` corrente.
     */
    override fun onCreateScreen(intent: Intent): Screen {
        return AtlasCarScreen(carContext)
    }
}
