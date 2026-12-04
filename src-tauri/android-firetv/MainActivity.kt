// ============================================================================
// ATLAS Android - Activity Principale Tauri 2 & Bridge Sensori Nativo
//
// Estende `TauriActivity` per abilitare nella WebView Android:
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
import android.location.Location
import android.location.LocationManager
import android.os.BatteryManager
import android.speech.RecognizerIntent
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.core.content.ContextCompat
import org.json.JSONObject

// ============================================================================
// 1. MainActivity & Configurazione WebView Android
// ============================================================================

/** Activity Android di ATLAS con bridge JavaScript `window.AtlasAndroid`. */
class MainActivity : TauriActivity() {
    private var attachedWebView: WebView? = null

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
