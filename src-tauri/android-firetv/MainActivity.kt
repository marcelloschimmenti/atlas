// ============================================================================
// ATLAS Android - Activity Principale Tauri 2 & Bridge Sensori Nativo
//
// Estende `TauriActivity` per abilitare nella WebView Android:
// - Gestione sicura delle barre di sistema (edge-to-edge, notch e tastiera IME)
// - Riconoscimento vocale nativo con richiesta permesso runtime `RECORD_AUDIO`
// - Fallback GPS nativo tramite `LocationManager` se WebView non risolve
// - Telemetria batteria reale tramite `Intent.ACTION_BATTERY_CHANGED`
// ============================================================================

package com.atlas.assistant

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.Color
import android.location.Location
import android.location.LocationManager
import android.os.BatteryManager
import android.os.Bundle
import android.speech.RecognizerIntent
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import org.json.JSONObject

// ============================================================================
// 1. MainActivity & Configurazione WebView Android
// ============================================================================

/** Activity Android di ATLAS con gestione WindowInsets e bridge JavaScript `window.AtlasAndroid`. */
class MainActivity : TauriActivity() {
    private var attachedWebView: WebView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        // Sfondo scuro HUD coerente dietro alle barre di sistema e icone chiare
        window.decorView.setBackgroundColor(Color.parseColor("#04090f"))
        WindowInsetsControllerCompat(window, window.decorView).apply {
            isAppearanceLightStatusBars = false
            isAppearanceLightNavigationBars = false
        }

        // Applica il padding nativo per evitare sovrapposizioni tra topbar/input e barre di sistema
        val rootView = findViewById<View>(android.R.id.content)
        ViewCompat.setOnApplyWindowInsetsListener(rootView) { view, insets ->
            val systemBars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout(),
            )
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            view.setPadding(
                systemBars.left,
                systemBars.top,
                systemBars.right,
                maxOf(systemBars.bottom, ime.bottom),
            )
            WindowInsetsCompat.CONSUMED
        }
        ViewCompat.requestApplyInsets(rootView)
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        attachedWebView = webView
        webView.settings.setGeolocationEnabled(true)
        webView.addJavascriptInterface(AtlasAndroidBridge(), "AtlasAndroid")
    }

    // ========================================================================
    // 2. Helper Riconoscimento Vocale & Eventi JS
    // ========================================================================

    private fun notifyVoiceResult(text: String) {
        val quoted = JSONObject.quote(text)
        runOnUiThread {
            attachedWebView?.evaluateJavascript(
                "window.__atlasAndroidVoiceResult && window.__atlasAndroidVoiceResult($quoted);",
                null,
            )
        }
    }

    private fun notifyVoiceError(message: String) {
        val quoted = JSONObject.quote(message)
        runOnUiThread {
            attachedWebView?.evaluateJavascript(
                "window.__atlasAndroidVoiceError && window.__atlasAndroidVoiceError($quoted);",
                null,
            )
        }
    }

    private fun launchNativeSpeechRecognizer() {
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            putExtra(RecognizerIntent.EXTRA_LANGUAGE, "it-IT")
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_PREFERENCE, "it-IT")
            putExtra(RecognizerIntent.EXTRA_PROMPT, "Parla con ATLAS...")
        }
        try {
            launchActivityForResult(intent) { result ->
                if (result?.resultCode == Activity.RESULT_OK) {
                    val matches = result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)
                    val text = matches?.firstOrNull()?.trim().orEmpty()
                    if (text.isNotEmpty()) {
                        notifyVoiceResult(text)
                    } else {
                        notifyVoiceError("Nessun testo riconosciuto dal microfono")
                    }
                } else {
                    notifyVoiceError("Riconoscimento vocale annullato")
                }
            }
        } catch (_: ActivityNotFoundException) {
            notifyVoiceError("Servizio di riconoscimento vocale non disponibile sul dispositivo")
        } catch (_: Exception) {
            notifyVoiceError("Impossibile avviare il riconoscimento vocale")
        }
    }

    // ========================================================================
    // 3. Bridge JavaScript Nativo (`window.AtlasAndroid`)
    // ========================================================================

    /** Espone alla WebView Tauri le API native per GPS, batteria e microfono. */
    inner class AtlasAndroidBridge {
        /** Restituisce l'ultima posizione GPS/Network disponibile se il permesso è concesso. */
        @JavascriptInterface
        fun getLocation(): String {
            val obj = JSONObject()
            try {
                val appCtx = applicationContext
                val hasFine = ContextCompat.checkSelfPermission(
                    appCtx,
                    Manifest.permission.ACCESS_FINE_LOCATION,
                ) == PackageManager.PERMISSION_GRANTED
                val hasCoarse = ContextCompat.checkSelfPermission(
                    appCtx,
                    Manifest.permission.ACCESS_COARSE_LOCATION,
                ) == PackageManager.PERMISSION_GRANTED
                if (!hasFine && !hasCoarse) {
                    return "{}"
                }
                val lm = appCtx.getSystemService(Context.LOCATION_SERVICE) as? LocationManager ?: return "{}"
                var best: Location? = null
                val providers = arrayOf(
                    LocationManager.GPS_PROVIDER,
                    LocationManager.NETWORK_PROVIDER,
                    LocationManager.PASSIVE_PROVIDER,
                )
                for (provider in providers) {
                    try {
                        if (!lm.isProviderEnabled(provider)) continue
                        val loc = lm.getLastKnownLocation(provider)
                        if (loc != null && (best == null || loc.time > best.time)) {
                            best = loc
                        }
                    } catch (_: SecurityException) {
                    }
                }
                if (best != null) {
                    obj.put("lat", best.latitude)
                    obj.put("lon", best.longitude)
                }
            } catch (_: Exception) {
            }
            return obj.toString()
        }

        /** Legge livello e stato ricarica della batteria Android. */
        @JavascriptInterface
        fun getDeviceStats(): String {
            val obj = JSONObject()
            try {
                val battIntent = applicationContext.registerReceiver(
                    null,
                    IntentFilter(Intent.ACTION_BATTERY_CHANGED),
                )
                if (battIntent != null) {
                    val level = battIntent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
                    val scale = battIntent.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
                    val status = battIntent.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
                    if (level >= 0 && scale > 0) {
                        obj.put("battery_percent", Math.round((level * 100f) / scale))
                    }
                    val plugged = status == BatteryManager.BATTERY_STATUS_CHARGING ||
                        status == BatteryManager.BATTERY_STATUS_FULL
                    obj.put("battery_plugged", plugged)
                }
            } catch (_: Exception) {
            }
            return obj.toString()
        }

        /** Aggiorna il tema chiaro/scuro e il colore di sfondo delle barre di sistema Android. */
        @JavascriptInterface
        fun setSystemBarsTheme(isLight: Boolean, bgHex: String) {
            runOnUiThread {
                val fallbackColor = if (isLight) "#eef4fb" else "#04090f"
                val parsedColor = try {
                    Color.parseColor(if (bgHex.isNotBlank()) bgHex.trim() else fallbackColor)
                } catch (_: IllegalArgumentException) {
                    Color.parseColor(fallbackColor)
                }
                window.decorView.setBackgroundColor(parsedColor)
                WindowInsetsControllerCompat(window, window.decorView).apply {
                    isAppearanceLightStatusBars = isLight
                    isAppearanceLightNavigationBars = isLight
                }
            }
        }

        /** Richiede il permesso `RECORD_AUDIO` se necessario e avvia la dettatura vocale nativa. */
        @JavascriptInterface
        fun startVoiceRecognition(): Boolean {
            runOnUiThread {
                val hasAudio = ContextCompat.checkSelfPermission(
                    this@MainActivity,
                    Manifest.permission.RECORD_AUDIO,
                ) == PackageManager.PERMISSION_GRANTED
                if (hasAudio) {
                    launchNativeSpeechRecognizer()
                } else {
                    requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO)) { granted ->
                        if (granted == true) {
                            launchNativeSpeechRecognizer()
                        } else {
                            notifyVoiceError("Permesso microfono negato")
                        }
                    }
                }
            }
            return true
        }
    }
}
