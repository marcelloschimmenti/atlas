/**
 * ATLAS Android - Activity Principale Tauri 2 & Bridge Sensori / Dispositivo
 *
 * Ruolo del file:
 *   Estende `TauriActivity` per integrare la WebView React di ATLAS con le API
 *   native Android e Amazon Fire TV, esponendo l'interfaccia JavaScript
 *   `window.AtlasAndroid`.
 *
 * Architettura e flusso dati:
 *   1. `onCreate()` configura sfondo HUD, contrasto delle barre di sistema e
 *      padding dinamico tramite `WindowInsetsCompat` (system bar, display cutout
 *      e tastiera software IME), crea il canale notifiche e gestisce eventuali
 *      `Intent` di avvio da Assistente digitale o Quick Settings Tile.
 *   2. `onWebViewCreate()` abilita la geolocalizzazione WebView e registra
 *      `AtlasAndroidBridge` sotto il nome globale `AtlasAndroid`.
 *   3. Le chiamate JS verso `window.AtlasAndroid.*` eseguono operazioni native
 *      (GPS, batteria, profilo hardware, app installate, avvio app, tema barre,
 *      dettatura vocale `it-IT`, notifiche OS, apertura URL esterni e inferenza
 *      SLM on-device tramite ML Kit GenAI / MediaPipe).
 *   4. I risultati asincroni (dettatura vocale, permesso notifiche, trigger OS)
 *      vengono notificati alla WebView sul thread UI tramite `evaluateJavascript`
 *      usando `JSONObject.quote` per evitare injection JS.
 *
 * Vincoli di sicurezza e piattaforma:
 *   - Permessi runtime verificati esplicitamente (`ACCESS_FINE_LOCATION` /
 *     `ACCESS_COARSE_LOCATION`, `RECORD_AUDIO`, `POST_NOTIFICATIONS` API 33+).
 *   - `openExternalUrl()` accetta esclusivamente schemi `http://` e `https://`.
 *   - `ML Kit GenAI` e `MediaPipe LlmInference` vengono risolti via reflection
 *     opzionale per mantenere compilazione e avvio leggeri quando gli SDK
 *     non sono inclusi nel bundle APK.
 */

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
import android.content.ClipData
import android.content.ClipboardManager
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
import android.webkit.GeolocationPermissions
import android.webkit.JavascriptInterface
import android.webkit.PermissionRequest
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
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

/**
 * Activity Android principale di ATLAS con gestione edge-to-edge (`WindowInsetsCompat`)
 * e registrazione del bridge JavaScript `window.AtlasAndroid`.
 */
class MainActivity : TauriActivity() {
    /** Riferimento alla WebView creata da Tauri per inoltrare callback asincroni JS. */
    private var attachedWebView: WebView? = null

    /** Trigger di sistema ricevuto prima che la WebView sia pronta (`assist`, `quick_tile`, ecc.). */
    private var pendingSystemTrigger: String? = null

    /**
     * Inizializza aspetto delle barre di sistema, inset dinamici, canale notifiche
     * ed eventuale trigger di avvio presente nell'`Intent` iniziale.
     *
     * Effetti collaterali: applica listener globali su `android.R.id.content`,
     * registra il canale `atlas_proactive` (API 26+) e aggiorna `pendingSystemTrigger`.
     */
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        // Sfondo scuro HUD coerente dietro alle barre di sistema e icone chiare
        window.decorView.setBackgroundColor(Color.parseColor("#04090f"))
        WindowInsetsControllerCompat(window, window.decorView).apply {
            isAppearanceLightStatusBars = false
            isAppearanceLightNavigationBars = false
        }

        // Applica il padding nativo per evitare sovrapposizioni tra controlli HUD/input e barre di sistema.
        // In basso usa il massimo tra barra di navigazione e tastiera IME per evitare doppio padding.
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

    /**
     * Intercetta nuovi `Intent` quando l'Activity viene riutilizzata (`SINGLE_TOP`).
     * Aggiorna l'intent corrente e inoltra eventuali trigger OS alla WebView.
     */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleLaunchIntent(intent)
    }

    /**
     * Estrae un trigger di sistema dall'`Intent` (Assistente vocale o extra `atlas_trigger`)
     * e lo memorizza/notifica alla WebView.
     *
     * @param launchIntent Intent ricevuto in `onCreate` o `onNewIntent`.
     *
     * Sicurezza: serializza la stringa con `JSONObject.quote` prima di passarla a `evaluateJavascript`.
     */
    private fun handleLaunchIntent(launchIntent: Intent?) {
        if (launchIntent == null) return
        val action = launchIntent.action.orEmpty()
        // Mappa le azioni standard Android di assistente/voce al trigger interno `"assist"`.
        val trigger = when {
            action == Intent.ACTION_ASSIST || action == Intent.ACTION_VOICE_COMMAND -> "assist"
            else -> launchIntent.getStringExtra("atlas_trigger")?.trim().orEmpty()
        }
        if (trigger.isEmpty()) return

        pendingSystemTrigger = trigger
        val quoted = JSONObject.quote(trigger)
        // Se la WebView non e' ancora agganciata, il valore resta salvato in pendingSystemTrigger.
        attachedWebView?.let { web ->
            runOnUiThread {
                web.evaluateJavascript(
                    "window.__atlasSystemTrigger && window.__atlasSystemTrigger($quoted);",
                    null,
                )
            }
        }
    }

    /**
     * Crea (in modo idempotente) il canale notifiche `"atlas_proactive"` su Android 8.0+ (API 26+).
     * Effetti collaterali: registra il canale nel `NotificationManager` di sistema.
     */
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

    /**
     * Verifica se l'app possiede il permesso di inviare notifiche (`POST_NOTIFICATIONS` su API 33+).
     *
     * @return `true` sempre sotto Android 13; stato effettivo del permesso da Android 13 in poi.
     */
    private fun hasPostNotificationPermission(): Boolean {
        if (Build.VERSION.SDK_INT < 33) return true
        return ContextCompat.checkSelfPermission(
            applicationContext,
            "android.permission.POST_NOTIFICATIONS",
        ) == PackageManager.PERMISSION_GRANTED
    }

    /**
     * Configura la WebView Tauri appena creata abilitando geolocalizzazione,
     * permessi hardware WebRTC/Camera/Microfono (`WebChromeClient`) e bridge JS.
     *
     * Sicurezza e compatibilità:
     *   - Preserva il `WebChromeClient` precedente creato da Tauri (API 26+)
     *     delegando `onShowFileChooser` affinché il caricamento file/foto resti
     *     pienamente funzionante insieme ai permessi camera/microfono/GPS.
     *   - I permessi `RESOURCE_VIDEO_CAPTURE` e `RESOURCE_AUDIO_CAPTURE` vengono
     *     concessi solo dopo il controllo (o la richiesta runtime) dei relativi
     *     permessi Android `CAMERA` e `RECORD_AUDIO`.
     *
     * Effetti collaterali: salva il riferimento in [attachedWebView] e inietta
     * l'oggetto nativo `window.AtlasAndroid`.
     */
    @SuppressLint("SetJavaScriptEnabled")
    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        attachedWebView = webView
        webView.settings.setGeolocationEnabled(true)
        webView.settings.mediaPlaybackRequiresUserGesture = false

        val prevChrome = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            webView.webChromeClient
        } else {
            null
        }

        webView.webChromeClient = object : WebChromeClient() {
            /**
             * Gestisce richieste WebView (`getUserMedia`) per fotocamera e microfono.
             */
            override fun onPermissionRequest(request: PermissionRequest) {
                runOnUiThread {
                    val neededAndroidPerms = mutableListOf<String>()
                    val grantable = mutableListOf<String>()
                    for (res in request.resources) {
                        when (res) {
                            PermissionRequest.RESOURCE_VIDEO_CAPTURE -> {
                                grantable.add(res)
                                if (ContextCompat.checkSelfPermission(
                                        this@MainActivity,
                                        Manifest.permission.CAMERA,
                                    ) != PackageManager.PERMISSION_GRANTED
                                ) {
                                    neededAndroidPerms.add(Manifest.permission.CAMERA)
                                }
                            }
                            PermissionRequest.RESOURCE_AUDIO_CAPTURE -> {
                                grantable.add(res)
                                if (ContextCompat.checkSelfPermission(
                                        this@MainActivity,
                                        Manifest.permission.RECORD_AUDIO,
                                    ) != PackageManager.PERMISSION_GRANTED
                                ) {
                                    neededAndroidPerms.add(Manifest.permission.RECORD_AUDIO)
                                }
                            }
                        }
                    }

                    if (grantable.isEmpty()) {
                        request.deny()
                        return@runOnUiThread
                    }

                    if (neededAndroidPerms.isEmpty()) {
                        request.grant(grantable.toTypedArray())
                        return@runOnUiThread
                    }

                    requestPermissions(neededAndroidPerms.distinct().toTypedArray()) { granted ->
                        if (granted == true) {
                            request.grant(grantable.toTypedArray())
                        } else {
                            request.deny()
                        }
                    }
                }
            }

            /**
             * Gestisce richieste di geolocalizzazione JS (`navigator.geolocation`)
             * controllando o richiedendo i permessi runtime GPS Android.
             */
            override fun onGeolocationPermissionsShowPrompt(
                origin: String,
                callback: GeolocationPermissions.Callback,
            ) {
                runOnUiThread {
                    val hasFine = ContextCompat.checkSelfPermission(
                        this@MainActivity,
                        Manifest.permission.ACCESS_FINE_LOCATION,
                    ) == PackageManager.PERMISSION_GRANTED
                    val hasCoarse = ContextCompat.checkSelfPermission(
                        this@MainActivity,
                        Manifest.permission.ACCESS_COARSE_LOCATION,
                    ) == PackageManager.PERMISSION_GRANTED
                    if (hasFine || hasCoarse) {
                        callback.invoke(origin, true, false)
                    } else {
                        requestPermissions(
                            arrayOf(
                                Manifest.permission.ACCESS_FINE_LOCATION,
                                Manifest.permission.ACCESS_COARSE_LOCATION,
                            ),
                        ) { granted ->
                            callback.invoke(origin, granted == true, false)
                        }
                    }
                }
            }

            /** Delega la selezione file (`<input type="file">`) al client creato da Tauri. */
            override fun onShowFileChooser(
                wv: WebView?,
                filePathCallback: ValueCallback<Array<Uri>>?,
                fileChooserParams: FileChooserParams?,
            ): Boolean {
                return prevChrome?.onShowFileChooser(wv, filePathCallback, fileChooserParams)
                    ?: super.onShowFileChooser(wv, filePathCallback, fileChooserParams)
            }
        }

        webView.addJavascriptInterface(AtlasAndroidBridge(), "AtlasAndroid")
    }

    /**
     * Libera risorse cache RAM della WebView quando Android segnala pressione di
     * memoria (Fase 29) e notifica il frontend React per eventuali pulizie leggere.
     *
     * Effetti collaterali: invoca `WebView.clearCache(false)` (preserva storage
     * locale, SQLite e cookie) e invia `window.__atlasMemoryPressure(level)`.
     *
     * @param level Livello di pressione memoria riportato da `ComponentCallbacks2`.
     */
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= TRIM_MEMORY_UI_HIDDEN) {
            runOnUiThread {
                attachedWebView?.clearCache(false)
                attachedWebView?.evaluateJavascript(
                    "window.__atlasMemoryPressure && window.__atlasMemoryPressure($level);",
                    null,
                )
            }
        }
    }

    /**
     * Gestisce la callback legacy di memoria critica svuotando subito la cache
     * RAM della WebView senza eliminare i dati utente persistenti.
     */
    @Deprecated("Usare onTrimMemory su API recenti; mantenuto come fallback sicuro.")
    override fun onLowMemory() {
        @Suppress("DEPRECATION")
        super.onLowMemory()
        runOnUiThread {
            attachedWebView?.clearCache(false)
        }
    }

    /**
     * Rimuove il riferimento alla WebView alla distruzione dell'Activity per
     * prevenire memory leak del contesto grafico su ricreazioni/chiusure Android.
     */
    override fun onDestroy() {
        attachedWebView = null
        super.onDestroy()
    }

    /**
     * Intercetta il tasto `BACK` di sistema su smartphone e telecomando Fire TV (v7.0.1):
     * chiede prima al frontend React (`window.__atlasHandleBack()`) se esiste una modale
     * aperta da chiudere; solo se nessuna modale è attiva delega l'uscita all'Activity.
     */
    @Deprecated("Usato per compatibilità uniforme API 24–37 incluse Fire TV / Fire OS 7.")
    override fun onBackPressed() {
        val web = attachedWebView
        if (web == null) {
            @Suppress("DEPRECATION")
            super.onBackPressed()
            return
        }
        web.evaluateJavascript(
            "Boolean(window.__atlasHandleBack && window.__atlasHandleBack())",
        ) { raw ->
            if (raw != "true") {
                @Suppress("DEPRECATION")
                super.onBackPressed()
            }
        }
    }

    // ========================================================================
    // 2. Helper Riconoscimento Vocale & Eventi JS
    // ========================================================================

    /**
     * Inoltra alla WebView sul thread UI il testo riconosciuto dal microfono nativo.
     * Usa `JSONObject.quote` per garantire escaping sicuro di apici e caratteri speciali.
     */
    private fun notifyVoiceResult(text: String) {
        val quoted = JSONObject.quote(text)
        runOnUiThread {
            attachedWebView?.evaluateJavascript(
                "window.__atlasAndroidVoiceResult && window.__atlasAndroidVoiceResult($quoted);",
                null,
            )
        }
    }

    /**
     * Inoltra alla WebView sul thread UI un errore o annullamento del riconoscimento vocale.
     */
    private fun notifyVoiceError(message: String) {
        val quoted = JSONObject.quote(message)
        runOnUiThread {
            attachedWebView?.evaluateJavascript(
                "window.__atlasAndroidVoiceError && window.__atlasAndroidVoiceError($quoted);",
                null,
            )
        }
    }

    /**
     * Avvia l'Activity di riconoscimento vocale di sistema configurata in italiano (`it-IT`).
     *
     * Gestisce assenza di servizio vocale (`ActivityNotFoundException`), annullamento
     * dell'utente e trascrizione vuota inoltrando sempre un esito controllato al frontend.
     */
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
                    // Seleziona la prima ipotesi di trascrizione (la piu' probabile per il motore Android).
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

    /**
     * Espone alla WebView Tauri le API native Android per sensori, telemetria,
     * gestione app, tema barre, voce, notifiche, link esterni e SLM on-device.
     */
    inner class AtlasAndroidBridge {
        /**
         * Restituisce l'ultima posizione GPS/Network/Passive disponibile se il permesso e' concesso.
         *
         * @return JSON `{"lat":...,"lon":...}` oppure `"{}"` se permessi mancanti o nessun fix cached.
         * @note Sceglie la rilevazione piu' recente (`loc.time > best.time`) tra i provider attivi.
         */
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
                // Ordina dal provider piu' preciso al passivo confrontando poi il timestamp.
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

        /**
         * Legge livello percentuale e stato di carica/collegamento della batteria Android.
         *
         * Usa lo sticky broadcast `Intent.ACTION_BATTERY_CHANGED` (nessun receiver persistente registrato).
         * @return JSON con `battery_percent` (0-100) e `battery_plugged` (bool), oppure `{}` se non leggibile.
         */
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

        /**
         * Restituisce il profilo hardware, sistema operativo e categoria del dispositivo
         * (`fire_tv`, `smart_tv`, `tablet`, `smartphone`).
         *
         * @return JSON contenente `device_kind`, `device_label`, `os_name`, `os_version`,
         *         `arch`, `host_name`, `manufacturer`, `cpu_brand`, `cpu_cores`,
         *         RAM/disco espressi in GB (arrotondati a 1 decimale) e `runtime`.
         */
        @JavascriptInterface
        fun getDeviceInfo(): String {
            val obj = JSONObject()
            try {
                val appCtx = applicationContext
                val pm = appCtx.packageManager
                val uiMode = appCtx.getSystemService(Context.UI_MODE_SERVICE) as? UiModeManager
                // Riconosce TV sia tramite modalita' UI sia tramite feature hardware Leanback.
                val isTv = uiMode?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION ||
                    pm.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
                val manufacturer = Build.MANUFACTURER.orEmpty().trim()
                val model = Build.MODEL.orEmpty().trim()
                // I dispositivi Fire TV riportano produttore Amazon o prefisso modello "AFT".
                val isAmazon = manufacturer.equals("Amazon", ignoreCase = true) ||
                    model.startsWith("AFT", ignoreCase = true)
                // Soglia standard Android per distinguere tablet (>= 600dp lato minore) da smartphone.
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

                // Conversione da byte a gibibyte (1024^3) con arrotondamento a 0.1 GB.
                val am = appCtx.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
                val memInfo = ActivityManager.MemoryInfo()
                am?.getMemoryInfo(memInfo)
                val gb = 1024.0 * 1024.0 * 1024.0
                val ramTotalGb = Math.round((memInfo.totalMem / gb) * 10.0) / 10.0
                val ramAvailGb = Math.round((memInfo.availMem / gb) * 10.0) / 10.0

                val statFs = StatFs(Environment.getDataDirectory().path)
                val diskTotalGb = Math.round((statFs.totalBytes / gb) * 10.0) / 10.0
                val diskFreeGb = Math.round((statFs.availableBytes / gb) * 10.0) / 10.0

                // `Build.SOC_MODEL` e' disponibile da Android 12 (API 31); ripiega su HARDWARE/BOARD.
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

        /**
         * Restituisce l'elenco JSON delle app di sistema e installate con icona launcher.
         *
         * Esclude ATLAS stessa e deduplica per package name. Limita il risultato a
         * 250 voci ordinate alfabeticamente per evitare payload eccessivi verso la WebView.
         *
         * @return Array JSON di oggetti `{ id, name, target, category }`.
         */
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

        /**
         * Avvia un'app Android risolvendo `query` tramite ricerca a 3 livelli:
         * 1. corrispondenza esatta su package o nome launcher (case-insensitive);
         * 2. prefisso sul nome visualizzato;
         * 3. sottostringa su nome o package.
         *
         * @param query Nome app o package Android richiesto dall'utente/agente.
         * @return JSON `{ ok, app_name, target?, message }`.
         */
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

                // `FLAG_ACTIVITY_NEW_TASK` garantisce l'apertura corretta in un task separato.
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

        /**
         * Aggiorna il tema chiaro/scuro delle icone di stato/navigazione e il colore
         * di sfondo della finestra dietro alle barre di sistema.
         *
         * @param isLight Se `true`, usa icone scure su barra chiara.
         * @param bgHex Colore esadecimale CSS; se vuoto o invalido ripiega su `#eef4fb`/`#04090f`.
         */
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

        /**
         * Verifica o richiede il permesso runtime `RECORD_AUDIO` e avvia la dettatura vocale nativa.
         * L'esito testuale o l'errore tornano via callback JS `__atlasAndroidVoiceResult`/`Error`.
         */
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

        /**
         * Restituisce lo stato attuale del permesso `POST_NOTIFICATIONS` (`"granted"` o `"prompt"`).
         */
        @JavascriptInterface
        fun getNotificationPermission(): String {
            return if (hasPostNotificationPermission()) "granted" else "prompt"
        }

        /**
         * Richiede all'utente il permesso nativo `POST_NOTIFICATIONS` su Android 13+ (API 33+).
         * Notifica l'esito (`"granted"` / `"denied"`) a `window.__atlasAndroidNotifPermission`.
         */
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

        /**
         * Mostra una notifica OS nativa Android sul canale `atlas_proactive` per briefing o alert.
         *
         * @param title Titolo della notifica (default `"ATLAS"` se vuoto).
         * @param body Testo esteso mostrato anche in modalita' `BigTextStyle`.
         * @param tag Chiave di deduplicazione per aggiornare/sostituire notifiche dello stesso tipo.
         * @return `true` se la notifica e' stata consegnata al `NotificationManager`, `false` altrimenti.
         */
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
                // `FLAG_IMMUTABLE` obbligatorio su Android 12+ per sicurezza dei PendingIntent.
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

                // Converte il tag testuale in un ID intero positivo stabile per la sostituzione.
                val safeTag = tag.trim().ifEmpty { "atlas-proactive" }
                val notifId = (safeTag.hashCode() and 0x7fffffff).coerceAtLeast(1)
                nm.notify(safeTag, notifId, notif)
                true
            } catch (_: Exception) {
                false
            }
        }

        /**
         * Restituisce e azzera (consuma) l'eventuale trigger OS salvato all'avvio.
         * @return Stringa trigger (es. `"assist"`, `"quick_tile"`) oppure `""` se assente.
         */
        @JavascriptInterface
        fun consumePendingTrigger(): String {
            val trig = pendingSystemTrigger.orEmpty()
            pendingSystemTrigger = null
            return trig
        }

        /**
         * Apre la schermata di sistema Android per selezionare ATLAS come assistente digitale.
         * Scorre una lista di Intent candidati per gestire personalizzazioni OEM diverse.
         */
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

        /**
         * Legge in modo nativo il testo corrente dagli appunti di sistema Android
         * tramite `ClipboardManager`, aggirando il blocco `Read permission denied`
         * imposto dalla WebView su `navigator.clipboard.readText()`.
         *
         * @return Testo presente nella clipboard oppure stringa vuota se assente/non leggibile.
         */
        @JavascriptInterface
        fun readClipboard(): String {
            return try {
                val cm = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return ""
                val clip = cm.primaryClip ?: return ""
                if (clip.itemCount <= 0) return ""
                clip.getItemAt(0)?.coerceToText(applicationContext)?.toString().orEmpty()
            } catch (_: Exception) {
                ""
            }
        }

        /**
         * Copia in modo nativo del testo negli appunti di sistema Android.
         *
         * @param text Contenuto testuale da copiare.
         * @return `true` se la copia riesce, `false` in caso di errore.
         */
        @JavascriptInterface
        fun writeClipboard(text: String): Boolean {
            return try {
                val cm = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return false
                cm.setPrimaryClip(ClipData.newPlainText("ATLAS", text))
                true
            } catch (_: Exception) {
                false
            }
        }

        /**
         * Verifica se il permesso Android `CAMERA` e' gia' stato concesso all'app.
         */
        @JavascriptInterface
        fun hasCameraPermission(): Boolean {
            return ContextCompat.checkSelfPermission(
                applicationContext,
                Manifest.permission.CAMERA,
            ) == PackageManager.PERMISSION_GRANTED
        }

        /**
         * Restituisce le capacita' di integrazione OS Android supportate dalla build corrente.
         */
        @JavascriptInterface
        fun getSystemIntegrationInfo(): String {
            return JSONObject()
                .put("is_android", true)
                .put("supports_assist_role", true)
                .put("supports_quick_tile", Build.VERSION.SDK_INT >= Build.VERSION_CODES.N)
                .toString()
        }

        /**
         * Rileva lo stato di supporto wearable e Health Connect sul dispositivo Android (Fase 34).
         * Usa `PackageManager` senza richiedere permessi invasivi o servizi in background.
         *
         * @return JSON `{ notifications_ready, wear_os_app, health_connect }`.
         */
        @JavascriptInterface
        fun getWearableStatus(): String {
            val pm = packageManager
            fun hasPkg(pkg: String): Boolean = try {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    pm.getPackageInfo(pkg, PackageManager.PackageInfoFlags.of(0))
                } else {
                    @Suppress("DEPRECATION")
                    pm.getPackageInfo(pkg, 0)
                }
                true
            } catch (_: Exception) {
                false
            }
            val wearOsInstalled = hasPkg("com.google.android.wearable.app") ||
                hasPkg("com.samsung.android.app.watchmanager")
            val amazfitZeppInstalled = hasPkg("com.huami.watch.hmwatchmanager")
            val gadgetbridgeInstalled = hasPkg("nodomain.freeyourgadget.gadgetbridge")
            val healthConnectInstalled = Build.VERSION.SDK_INT >= 34 ||
                hasPkg("com.google.android.apps.healthdata")

            return JSONObject()
                .put("notifications_ready", hasPostNotificationPermission())
                .put("wear_os_app", wearOsInstalled)
                .put("amazfit_zepp", amazfitZeppInstalled)
                .put("gadgetbridge", gadgetbridgeInstalled)
                .put("health_connect", healthConnectInstalled)
                .toString()
        }

        /**
         * Invia una notifica arricchita per smartwatch e fitness band (Wear OS, Galaxy Watch,
         * Garmin, Amazfit, Huawei, Xiaomi, Fitbit) con azioni rapide (`Briefing`, `Focus`, `Voce`).
         *
         * Sicurezza: tutti i `PendingIntent` usano `FLAG_UPDATE_CURRENT | FLAG_IMMUTABLE`.
         *
         * @param title Titolo breve della notifica.
         * @param body Corpo sintetico ottimizzato per schermi piccoli.
         * @param tag Chiave di deduplica / raggruppamento.
         * @return `true` se la notifica è stata pubblicata con successo.
         */
        @JavascriptInterface
        fun showWearableNotification(title: String, body: String, tag: String): Boolean {
            if (!hasPostNotificationPermission()) return false
            return try {
                ensureNotificationChannel()
                val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
                    ?: return false

                fun actionFor(reqCode: Int, label: String, trigger: String): Notification.Action {
                    val intent = Intent(this@MainActivity, MainActivity::class.java).apply {
                        flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                            Intent.FLAG_ACTIVITY_SINGLE_TOP or
                            Intent.FLAG_ACTIVITY_CLEAR_TOP
                        putExtra("atlas_trigger", trigger)
                    }
                    val pi = PendingIntent.getActivity(
                        this@MainActivity,
                        reqCode,
                        intent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )
                    return Notification.Action.Builder(
                        Icon.createWithResource(this@MainActivity, applicationInfo.icon),
                        label,
                        pi,
                    ).build()
                }

                val briefingAction = actionFor(701, "Briefing", "widget_briefing")
                val focusAction = actionFor(702, "Focus", "widget_focus")
                val voiceAction = actionFor(703, "Voce", "widget_voice")

                val wearableExt = Notification.WearableExtender()
                    .addAction(briefingAction)
                    .addAction(focusAction)
                    .addAction(voiceAction)

                val notif = Notification.Builder(this@MainActivity, "atlas_proactive")
                    .setSmallIcon(applicationInfo.icon)
                    .setContentTitle(title.ifBlank { "ATLAS" })
                    .setContentText(body)
                    .setStyle(Notification.BigTextStyle().bigText(body))
                    .setAutoCancel(true)
                    .addAction(briefingAction)
                    .addAction(focusAction)
                    .addAction(voiceAction)
                    .extend(wearableExt)
                    .build()

                val safeTag = tag.ifBlank { "atlas_wearable" }
                nm.notify(safeTag, safeTag.hashCode(), notif)
                true
            } catch (_: Exception) {
                false
            }
        }

        /**
         * Invia un alert domotico compatto ottimizzato per smartwatch Wear OS,
         * Amazfit/Zepp e Gadgetbridge (testo breve, leggibile anche su schermi piccoli,
         * con azioni rapide immutabili `Briefing`, `Focus`, `Voce`).
         */
        @JavascriptInterface
        fun showWearableSmartHomeAlert(title: String, body: String, tag: String): Boolean {
            val shortTitle = title.ifBlank { "ATLAS Casa" }.take(40)
            val shortBody = body.ifBlank { "Controlla lo stato della casa smart." }.take(160)
            return showWearableNotification(shortTitle, shortBody, tag.ifBlank { "atlas_home_alert" })
        }

        /**
         * Verifica se il dispositivo Android dispone di Google Play Services / handler nativo
         * per la Commissioning API **Matter Multi-Admin** (false su Fire TV o device senza GMS).
         */
        @JavascriptInterface
        fun isMatterCommissioningSupported(): Boolean {
            return try {
                val intent = Intent("com.google.android.gms.home.matter.ACTION_COMMISSION_DEVICE")
                intent.resolveActivity(packageManager) != null
            } catch (_: Exception) {
                false
            }
        }

        /**
         * Avvia il flusso nativo Android **Matter Multi-Admin** (Google Play Services) per
         * condividere un dispositivo gia' abbinato in Google Home / Alexa / Apple Home.
         * Restituisce `false` senza crash su Fire TV o dispositivi privi di supporto GMS.
         */
        @JavascriptInterface
        fun startMatterCommissioning(payload: String, label: String): Boolean {
            val clean = payload.trim()
            if (clean.isEmpty()) return false
            return try {
                val intent = Intent("com.google.android.gms.home.matter.ACTION_COMMISSION_DEVICE").apply {
                    flags = Intent.FLAG_ACTIVITY_NEW_TASK
                    putExtra("com.google.android.gms.home.matter.EXTRA_ONBOARDING_PAYLOAD", clean)
                    if (label.isNotBlank()) {
                        putExtra("com.google.android.gms.home.matter.EXTRA_DEVICE_NAME", label.trim().take(60))
                    }
                }
                if (intent.resolveActivity(packageManager) == null) return false
                startActivity(intent)
                true
            } catch (_: Exception) {
                false
            }
        }

        /**
         * Apre un URL esterno nel browser predefinito di sistema invece che nella WebView.
         *
         * Sicurezza: ammette esclusivamente gli schemi `https://` e `http://` per
         * bloccare tentativi di lancio di schemi `file://`, `javascript:` o `intent://`.
         */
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

        /**
         * Rileva RAM fisica reale, presenza Google AICore (Gemini Nano), classpaths
         * ML Kit GenAI / MediaPipe ed eventuali file modello SLM locali in `filesDir/atlas_slm`.
         *
         * @return JSON con `supported`, `backend`, `ram_total_gb`, `eligible_for_slm`
         *         (soglia >= 5.5 GB), flag SDK e `local_model_path`.
         */
        @JavascriptInterface
        fun getOnDeviceLlmStatus(): String {
            val am = getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
            val memInfo = ActivityManager.MemoryInfo()
            am?.getMemoryInfo(memInfo)
            val totalRamGb = memInfo.totalMem.toDouble() / (1024.0 * 1024.0 * 1024.0)
            // Soglia prudenziale per eseguire modelli quantizzati senza OOM killer Android.
            val eligible = totalRamGb >= 5.5

            val hasAiCore = try {
                packageManager.getPackageInfo("com.google.android.aicore", 0)
                true
            } catch (_: Exception) {
                false
            }

            // Ignora file segnaposto/download incompleti inferiori a 1 MiB.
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

            // Ordine di priorita': ML Kit GenAI + AICore -> MediaPipe locale -> solo AICore -> file GGUF.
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

        /**
         * Esegue inferenza testuale 100% on-device provando prima ML Kit GenAI (Gemini Nano)
         * e ripiegando poi su MediaPipe `LlmInference` con modello locale `.task` / `.bin`.
         *
         * Entrambi i runtime sono invocati via reflection per evitare dipendenze obbligatorie
         * in fase di build quando le librerie GenAI opzionali non sono presenti nel progetto.
         *
         * @param prompt Richiesta dell'utente.
         * @param systemPrompt Istruzioni di sistema anteposte al prompt se non vuote.
         * @return JSON `{ ok, text, backend }` oppure `{ ok: false, reason }`.
         */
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

            // 2. Fallback su MediaPipe LlmInference con file `.task` / `.bin` locale (> 1 MiB)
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
                // Chiude sempre la sessione MediaPipe nativa per liberare RAM e contesto GPU/NPU.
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
