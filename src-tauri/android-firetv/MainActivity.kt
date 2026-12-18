// ============================================================================
// ATLAS Android - Activity Principale Tauri 2 & Bridge Sensori / Dispositivo
//
// Estende `TauriActivity` per abilitare nella WebView Android:
// - Gestione sicura delle barre di sistema (edge-to-edge, notch e tastiera IME)
// - Rilevamento hardware/OS, tipo dispositivo (Smartphone/Tablet/TV) & app installate
// - Avvio nativo di applicazioni di sistema o installate (`launchApp`)
// - Riconoscimento vocale nativo con richiesta permesso runtime `RECORD_AUDIO`
// - Fallback GPS nativo tramite `LocationManager` se WebView non risolve
// - Telemetria batteria reale tramite `Intent.ACTION_BATTERY_CHANGED`
// ============================================================================

package com.atlas.assistant

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.ActivityManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.UiModeManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.Icon
import android.location.Location
import android.location.LocationManager
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.StatFs
import android.provider.Settings
import android.speech.RecognizerIntent
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// ============================================================================
// 1. MainActivity & Configurazione WebView Android
// ============================================================================

/** Activity Android di ATLAS con gestione WindowInsets e bridge JavaScript `window.AtlasAndroid`. */
class MainActivity : TauriActivity() {
    private var attachedWebView: WebView? = null
    private var pendingSystemTrigger: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        // Sfondo scuro HUD coerente dietro alle barre di sistema e icone chiare
        window.decorView.setBackgroundColor(Color.parseColor("#04090f"))
        WindowInsetsControllerCompat(window, window.decorView).apply {
            isAppearanceLightStatusBars = false
            isAppearanceLightNavigationBars = false
        }

        // Applica il padding nativo per evitare sovrapposizioni tra controlli HUD/input e barre di sistema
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
        ensureNotificationChannel()
        handleLaunchIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleLaunchIntent(intent)
    }

    private fun handleLaunchIntent(launchIntent: Intent?) {
        if (launchIntent == null) return
        val action = launchIntent.action.orEmpty()
        val trigger = when {
            action == Intent.ACTION_ASSIST || action == Intent.ACTION_VOICE_COMMAND -> "assist"
            else -> launchIntent.getStringExtra("atlas_trigger")?.trim().orEmpty()
        }
        if (trigger.isEmpty()) return

        pendingSystemTrigger = trigger
        val quoted = JSONObject.quote(trigger)
        attachedWebView?.let { web ->
            runOnUiThread {
                web.evaluateJavascript(
                    "window.__atlasSystemTrigger && window.__atlasSystemTrigger($quoted);",
                    null,
                )
            }
        }
    }

    private fun ensureNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
            val channel = NotificationChannel(
                "atlas_proactive",
                "Avvisi Proattivi ATLAS",
                NotificationManager.IMPORTANCE_DEFAULT,
            ).apply {
                description = "Briefing mattutini, promemoria impegni e alert meteo intelligenti"
            }
            nm.createNotificationChannel(channel)
        }
    }

    private fun hasPostNotificationPermission(): Boolean {
        if (Build.VERSION.SDK_INT < 33) return true
        return ContextCompat.checkSelfPermission(
            applicationContext,
            "android.permission.POST_NOTIFICATIONS",
        ) == PackageManager.PERMISSION_GRANTED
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

        /** Restituisce profilo hardware, sistema operativo e tipo dispositivo Android / Fire TV. */
        @JavascriptInterface
        fun getDeviceInfo(): String {
            val obj = JSONObject()
            try {
                val appCtx = applicationContext
                val pm = appCtx.packageManager
                val uiMode = appCtx.getSystemService(Context.UI_MODE_SERVICE) as? UiModeManager
                val isTv = uiMode?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION ||
                    pm.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
                val manufacturer = Build.MANUFACTURER.orEmpty().trim()
                val model = Build.MODEL.orEmpty().trim()
                val isAmazon = manufacturer.equals("Amazon", ignoreCase = true) ||
                    model.startsWith("AFT", ignoreCase = true)
                val isTablet = (resources.configuration.smallestScreenWidthDp >= 600)

                val deviceKind = when {
                    isTv && isAmazon -> "fire_tv"
                    isTv -> "smart_tv"
                    isTablet -> "tablet"
                    else -> "smartphone"
                }
                val deviceLabel = when (deviceKind) {
                    "fire_tv" -> if (model.isNotBlank()) "Amazon Fire TV ($model)" else "Amazon Fire TV"
                    "smart_tv" -> if (model.isNotBlank()) "Smart TV ($manufacturer $model)".trim() else "Smart TV Android"
                    "tablet" -> "Tablet $manufacturer $model".trim()
                    else -> "$manufacturer $model".trim().ifEmpty { "Smartphone Android" }
                }

                val am = appCtx.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
                val memInfo = ActivityManager.MemoryInfo()
                am?.getMemoryInfo(memInfo)
                val gb = 1024.0 * 1024.0 * 1024.0
                val ramTotalGb = Math.round((memInfo.totalMem / gb) * 10.0) / 10.0
                val ramAvailGb = Math.round((memInfo.availMem / gb) * 10.0) / 10.0

                val statFs = StatFs(Environment.getDataDirectory().path)
                val diskTotalGb = Math.round((statFs.totalBytes / gb) * 10.0) / 10.0
                val diskFreeGb = Math.round((statFs.availableBytes / gb) * 10.0) / 10.0

                val socModel = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    Build.SOC_MODEL.orEmpty().takeIf { it.isNotBlank() && it != Build.UNKNOWN }
                } else {
                    null
                }
                val cpuBrand = socModel ?: Build.HARDWARE.orEmpty().ifBlank { Build.BOARD.orEmpty() }

                obj.put("device_kind", deviceKind)
                obj.put("device_label", deviceLabel)
                obj.put("os_name", "Android")
                obj.put("os_version", "Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})")
                obj.put("arch", Build.SUPPORTED_ABIS?.firstOrNull() ?: "aarch64")
                obj.put("host_name", model)
                obj.put("manufacturer", manufacturer)
                obj.put("cpu_brand", cpuBrand)
                obj.put("cpu_cores", Runtime.getRuntime().availableProcessors().coerceAtLeast(1))
                if (ramTotalGb > 0) obj.put("ram_total_gb", ramTotalGb)
                if (ramAvailGb >= 0) obj.put("ram_available_gb", ramAvailGb)
                if (diskTotalGb > 0) obj.put("disk_total_gb", diskTotalGb)
                if (diskFreeGb >= 0) obj.put("disk_free_gb", diskFreeGb)
                obj.put("runtime", if (isTv) "android-tv" else "tauri-android")
            } catch (_: Exception) {
            }
            return obj.toString()
        }

        /** Restituisce l'elenco JSON delle app di sistema e installate con icona launcher. */
        @JavascriptInterface
        fun getInstalledApps(): String {
            val arr = JSONArray()
            try {
                val pm = applicationContext.packageManager
                val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
                val resolved = pm.queryIntentActivities(intent, 0)
                val entries = mutableListOf<Triple<String, String, String>>()
                val seenPkg = HashSet<String>()

                for (info in resolved) {
                    val act = info.activityInfo ?: continue
                    val pkg = act.packageName ?: continue
                    if (pkg == applicationContext.packageName || !seenPkg.add(pkg)) continue
                    val label = info.loadLabel(pm)?.toString()?.trim().orEmpty()
                    if (label.isEmpty()) continue
                    val isSys = (act.applicationInfo.flags and ApplicationInfo.FLAG_SYSTEM) != 0
                    entries.add(Triple(pkg, label, if (isSys) "system" else "installed"))
                }

                entries.sortBy { it.second.lowercase() }
                for ((pkg, label, cat) in entries.take(250)) {
                    arr.put(
                        JSONObject().apply {
                            put("id", pkg)
                            put("name", label)
                            put("target", pkg)
                            put("category", cat)
                        },
                    )
                }
            } catch (_: Exception) {
            }
            return arr.toString()
        }

        /** Avvia un'app Android per package o nome visualizzato. */
        @JavascriptInterface
        fun launchApp(query: String): String {
            val res = JSONObject()
            val clean = query.trim()
            if (clean.isEmpty()) {
                return res.put("ok", false).put("app_name", "").put("message", "Nome applicazione vuoto.").toString()
            }
            try {
                val pm = applicationContext.packageManager
                val mainIntent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
                val resolved = pm.queryIntentActivities(mainIntent, 0)
                val lowerQ = clean.lowercase()

                var matchedPkg: String? = null
                var matchedName = clean

                // 1. Package esatto o nome esatto
                for (info in resolved) {
                    val pkg = info.activityInfo?.packageName ?: continue
                    val label = info.loadLabel(pm)?.toString()?.trim().orEmpty()
                    if (pkg.equals(clean, ignoreCase = true) || label.equals(clean, ignoreCase = true)) {
                        matchedPkg = pkg
                        matchedName = label.ifEmpty { pkg }
                        break
                    }
                }
                // 2. Prefisso sul nome
                if (matchedPkg == null) {
                    for (info in resolved) {
                        val pkg = info.activityInfo?.packageName ?: continue
                        val label = info.loadLabel(pm)?.toString()?.trim().orEmpty()
                        if (label.lowercase().startsWith(lowerQ)) {
                            matchedPkg = pkg
                            matchedName = label
                            break
                        }
                    }
                }
                // 3. Sottostringa su nome o package
                if (matchedPkg == null) {
                    for (info in resolved) {
                        val pkg = info.activityInfo?.packageName ?: continue
                        val label = info.loadLabel(pm)?.toString()?.trim().orEmpty()
                        if (label.lowercase().contains(lowerQ) || pkg.lowercase().contains(lowerQ)) {
                            matchedPkg = pkg
                            matchedName = label.ifEmpty { pkg }
                            break
                        }
                    }
                }

                if (matchedPkg == null) {
                    return res
                        .put("ok", false)
                        .put("app_name", clean)
                        .put("message", "Applicazione '$clean' non trovata sul dispositivo.")
                        .toString()
                }

                val launchIntent = pm.getLaunchIntentForPackage(matchedPkg)
                    ?: return res
                        .put("ok", false)
                        .put("app_name", matchedName)
                        .put("message", "Impossibile avviare $matchedName.")
                        .toString()

                launchIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                startActivity(launchIntent)
                return res
                    .put("ok", true)
                    .put("app_name", matchedName)
                    .put("target", matchedPkg)
                    .put("message", "Applicazione $matchedName avviata.")
                    .toString()
            } catch (e: Exception) {
                return res
                    .put("ok", false)
                    .put("app_name", clean)
                    .put("message", e.message ?: "Errore avvio applicazione")
                    .toString()
            }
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

        /** Restituisce lo stato attuale del permesso `POST_NOTIFICATIONS` su Android. */
        @JavascriptInterface
        fun getNotificationPermission(): String {
            return if (hasPostNotificationPermission()) "granted" else "prompt"
        }

        /** Richiede all'utente il permesso nativo per le notifiche su Android 13+. */
        @JavascriptInterface
        fun requestNotificationPermission(): Boolean {
            if (hasPostNotificationPermission()) return true
            if (Build.VERSION.SDK_INT >= 33) {
                runOnUiThread {
                    requestPermissions(arrayOf("android.permission.POST_NOTIFICATIONS")) { granted ->
                        val state = if (granted == true) "granted" else "denied"
                        attachedWebView?.evaluateJavascript(
                            "window.__atlasAndroidNotifPermission && window.__atlasAndroidNotifPermission('$state');",
                            null,
                        )
                    }
                }
                return true
            }
            return true
        }

        /** Mostra una notifica OS nativa Android per briefing o alert proattivi ATLAS. */
        @JavascriptInterface
        fun showNotification(title: String, body: String, tag: String): Boolean {
            if (!hasPostNotificationPermission()) return false
            return try {
                ensureNotificationChannel()
                val appCtx = applicationContext
                val nm = appCtx.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
                    ?: return false

                val launchIntent = Intent(appCtx, MainActivity::class.java).apply {
                    flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
                }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) PendingIntent.FLAG_IMMUTABLE else 0
                val pendingIntent = PendingIntent.getActivity(appCtx, 404, launchIntent, flags)

                val cleanTitle = title.trim().ifEmpty { "ATLAS" }
                val cleanBody = body.trim()
                val iconRes = appCtx.applicationInfo.icon.takeIf { it != 0 }
                    ?: android.R.drawable.ic_dialog_info

                val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    Notification.Builder(appCtx, "atlas_proactive")
                } else {
                    @Suppress("DEPRECATION")
                    Notification.Builder(appCtx)
                }

                val notifBuilder = builder
                    .setSmallIcon(iconRes)
                    .setContentTitle(cleanTitle)
                    .setContentText(cleanBody)
                    .setStyle(Notification.BigTextStyle().bigText(cleanBody))
                    .setAutoCancel(true)
                    .setContentIntent(pendingIntent)

                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && appCtx.applicationInfo.icon != 0) {
                    notifBuilder.setLargeIcon(Icon.createWithResource(appCtx, iconRes))
                }

                val notif = notifBuilder.build()

                val safeTag = tag.trim().ifEmpty { "atlas-proactive" }
                val notifId = (safeTag.hashCode() and 0x7fffffff).coerceAtLeast(1)
                nm.notify(safeTag, notifId, notif)
                true
            } catch (_: Exception) {
                false
            }
        }

        /** Restituisce e azzera l'eventuale trigger di avvio da Assistente Android o Quick Tile. */
        @JavascriptInterface
        fun consumePendingTrigger(): String {
            val trig = pendingSystemTrigger.orEmpty()
            pendingSystemTrigger = null
            return trig
        }

        /** Apre le impostazioni di sistema Android per impostare ATLAS come assistente digitale predefinito. */
        @JavascriptInterface
        fun openAssistantSettings(): Boolean {
            val candidates = arrayOf(
                Settings.ACTION_VOICE_INPUT_SETTINGS,
                Settings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS,
                Settings.ACTION_SETTINGS,
            )
            for (action in candidates) {
                try {
                    val intent = Intent(action).apply {
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    }
                    startActivity(intent)
                    return true
                } catch (_: Exception) {
                }
            }
            return false
        }

        /** Restituisce i metadati di integrazione OS Android (Assistente + Quick Settings Tile). */
        @JavascriptInterface
        fun getSystemIntegrationInfo(): String {
            return JSONObject()
                .put("is_android", true)
                .put("supports_assist_role", true)
                .put("supports_quick_tile", Build.VERSION.SDK_INT >= Build.VERSION_CODES.N)
                .toString()
        }

        /** Apre un URL esterno HTTP/HTTPS nel browser predefinito di sistema invece che nella WebView. */
        @JavascriptInterface
        fun openExternalUrl(url: String): Boolean {
            val clean = url.trim()
            if (!clean.startsWith("https://") && !clean.startsWith("http://")) {
                return false
            }
            return try {
                val viewIntent = Intent(Intent.ACTION_VIEW, Uri.parse(clean)).apply {
                    addCategory(Intent.CATEGORY_BROWSABLE)
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                startActivity(viewIntent)
                true
            } catch (_: Exception) {
                false
            }
        }

        // ====================================================================
        // 3. Bridge Livello 3: SLM On-Device Offline (AICore / MediaPipe / GGUF)
        // ====================================================================

        /** Rileva RAM fisica reale, presenza Google AICore (Gemini Nano) ed eventuali modelli SLM locali. */
        @JavascriptInterface
        fun getOnDeviceLlmStatus(): String {
            val am = getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
            val memInfo = ActivityManager.MemoryInfo()
            am?.getMemoryInfo(memInfo)
            val totalRamGb = memInfo.totalMem.toDouble() / (1024.0 * 1024.0 * 1024.0)
            val eligible = totalRamGb >= 5.5

            val hasAiCore = try {
                packageManager.getPackageInfo("com.google.android.aicore", 0)
                true
            } catch (_: Exception) {
                false
            }

            val slmDir = File(filesDir, "atlas_slm")
            val localTaskModel = slmDir.listFiles()?.firstOrNull { f ->
                f.isFile && (f.name.endsWith(".task") || f.name.endsWith(".bin") || f.name.endsWith(".gguf")) && f.length() > 1_048_576
            }

            val hasMediaPipe = try {
                Class.forName("com.google.mediapipe.tasks.genai.llminference.LlmInference")
                true
            } catch (_: Exception) {
                false
            }

            val hasMlKitGenAi = try {
                Class.forName("com.google.mlkit.genai.prompt.Generation")
                true
            } catch (_: Exception) {
                false
            }

            val backend = when {
                hasMlKitGenAi && hasAiCore -> "android_mlkit_genai_gemini_nano"
                hasMediaPipe && localTaskModel != null -> "android_mediapipe_llm"
                hasAiCore -> "android_aicore_gemini_nano"
                localTaskModel != null -> "android_local_gguf"
                else -> "unavailable"
            }

            return JSONObject()
                .put("supported", hasMlKitGenAi || hasAiCore || hasMediaPipe || localTaskModel != null)
                .put("backend", backend)
                .put("ram_total_gb", Math.round(totalRamGb * 10.0) / 10.0)
                .put("eligible_for_slm", eligible)
                .put("has_aicore", hasAiCore)
                .put("has_mediapipe", hasMediaPipe)
                .put("has_mlkit_genai", hasMlKitGenAi)
                .put("local_model_path", localTaskModel?.absolutePath ?: JSONObject.NULL)
                .toString()
        }

        /** Tenta l'inferenza 100% on-device tramite ML Kit GenAI (Gemini Nano) o MediaPipe LlmInference. */
        @JavascriptInterface
        fun generateOnDeviceLlm(prompt: String, systemPrompt: String): String {
            val fullPrompt = if (systemPrompt.isBlank()) prompt else "$systemPrompt\n\nUtente: $prompt\nATLAS:"

            // 1. Tentativo ML Kit GenAI Prompt API (Gemini Nano / AICore via reflection opzionale)
            try {
                val genCls = Class.forName("com.google.mlkit.genai.prompt.Generation")
                val client = genCls.getMethod("getClient").invoke(null)
                val reqCls = Class.forName("com.google.mlkit.genai.prompt.GenerateContentRequest\$Builder")
                val reqBuilder = reqCls.getConstructor(String::class.java).newInstance(fullPrompt)
                val req = reqCls.getMethod("build").invoke(reqBuilder)
                val taskOrFuture = client.javaClass.getMethod("generateContent", req.javaClass).invoke(client, req)
                val respObj = try {
                    taskOrFuture?.javaClass?.getMethod("get")?.invoke(taskOrFuture)
                } catch (_: Exception) {
                    null
                }
                val mlkitText = respObj?.javaClass?.getMethod("getText")?.invoke(respObj) as? String
                if (!mlkitText.isNullOrBlank()) {
                    return JSONObject()
                        .put("ok", true)
                        .put("text", mlkitText.trim())
                        .put("backend", "android_mlkit_genai_gemini_nano")
                        .toString()
                }
            } catch (_: Exception) {
            }

            // 2. Fallback su MediaPipe LlmInference con file `.task` / `.bin` locale
            val slmDir = File(filesDir, "atlas_slm")
            val localTaskModel = slmDir.listFiles()?.firstOrNull { f ->
                f.isFile && (f.name.endsWith(".task") || f.name.endsWith(".bin")) && f.length() > 1_048_576
            }
            if (localTaskModel == null) {
                return JSONObject()
                    .put("ok", false)
                    .put("reason", "Modello MediaPipe/AICore on-device non ancora scaricato.")
                    .toString()
            }
            return try {
                val llmCls = Class.forName("com.google.mediapipe.tasks.genai.llminference.LlmInference")
                val optsCls = Class.forName("com.google.mediapipe.tasks.genai.llminference.LlmInference\$LlmInferenceOptions")
                val builderMethod = optsCls.getMethod("builder")
                val builder = builderMethod.invoke(null)
                builder.javaClass.getMethod("setModelPath", String::class.java).invoke(builder, localTaskModel.absolutePath)
                val opts = builder.javaClass.getMethod("build").invoke(builder)
                val instance = llmCls.getMethod("createFromOptions", Context::class.java, optsCls).invoke(null, applicationContext, opts)
                val result = llmCls.getMethod("generateResponse", String::class.java).invoke(instance, fullPrompt) as? String
                try {
                    llmCls.getMethod("close").invoke(instance)
                } catch (_: Exception) {
                }
                JSONObject()
                    .put("ok", !result.isNullOrBlank())
                    .put("text", result ?: "")
                    .put("backend", "android_mediapipe_llm")
                    .toString()
            } catch (e: Exception) {
                JSONObject()
                    .put("ok", false)
                    .put("reason", e.message ?: "Runtime SLM nativo non inizializzato.")
                    .toString()
            }
        }
    }
}
