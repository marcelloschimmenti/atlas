/**
 * ATLAS Mobile & TV — Configurazione Post-Init Android, Amazon Fire TV & Android Auto
 *
 * Ruolo del file:
 *   Applica automaticamente e in modo idempotente tutte le personalizzazioni
 *   native sopra il progetto Android generato da Tauri 2 in
 *   `src-tauri/gen/android`, evitando modifiche manuali sui file rigenerabili:
 *   1. `AndroidManifest.xml`: permessi (posizione, microfono, notifiche,
 *      elenco app installate), feature hardware opzionali, blocco `<queries>`
 *      per Android 11+, categoria Leanback per Fire TV / Android TV, intent
 *      filter assistente di sistema (`ASSIST` / `VOICE_COMMAND`), servizio
 *      Android Auto (`AtlasCarAppService`) e Quick Settings Tile
 *      (`AtlasQuickTileService`).
 *   2. Risorse icona adattiva ATLAS (`mipmap-*`, `mipmap-anydpi-v26`,
 *      `values/ic_launcher_background.xml`) con rimozione dei file default
 *      di Tauri che andrebbero in conflitto di risorsa.
 *   3. Sorgenti Kotlin: `MainActivity.kt` (bridge sensori, `WindowInsets`,
 *      launcher app, notifiche, assistente) e `AtlasQuickTileService.kt`,
 *      piu' i sorgenti e il descrittore XML del modulo Android Auto.
 *   4. `app/build.gradle.kts`: iniezione della dipendenza Jetpack Car App
 *      (`androidx.car.app:app:1.4.0`).
 *
 * Uso:
 *   node src-tauri/android-firetv/patch-android-manifest.mjs         # Applica patch reale
 *   node src-tauri/android-firetv/patch-android-manifest.mjs --check # Verifica dry-run CI
 *
 * Dipendenze:
 *   - Moduli standard Node.js (`node:fs`, `node:path`, `node:url`).
 *   - Sorgenti versionati in `src-tauri/android-firetv/` e
 *     `integrations/android-auto/`.
 *
 * Vincoli di piattaforma:
 *   - Mantenere line ending `LF` (`\n`) come richiesto da `AGENTS.md`.
 *   - Tutte le funzioni di patch (`patchManifestXml`, `patchAppGradle`) sono
 *     pure e rigorosamente idempotenti: applicarle due volte produce identico output.
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// ============================================================================
// 1. Percorsi & Costanti XML / Gradle
// ============================================================================

/** Percorso assoluto del file corrente e directory padre (`src-tauri/android-firetv`). */
const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

/** Radice del repository e directory sorgente/destinazione usate dal patcher. */
const ROOT_DIR = path.resolve(__dirname, "../..");
const ANDROID_GEN_DIR = path.join(ROOT_DIR, "src-tauri", "gen", "android");
const AUTO_SRC_DIR = path.join(ROOT_DIR, "integrations", "android-auto");
const MAIN_ACTIVITY_SRC = path.join(__dirname, "MainActivity.kt");
const QUICK_TILE_SRC = path.join(__dirname, "AtlasQuickTileService.kt");
const HOME_WIDGET_SRC = path.join(__dirname, "AtlasHomeWidgetProvider.kt");
const ANDROID_RES_SRC_DIR = path.join(__dirname, "res");

/** Risorse XML e layout del Widget Home Android rapido (Briefing / Focus / Voce). */
const HOME_WIDGET_RES_FILES = [
  "xml/atlas_home_widget_info.xml",
  "layout/atlas_home_widget.xml",
  "drawable/atlas_widget_bg.xml",
  "drawable/atlas_widget_btn.xml",
];

/**
 * Permessi Android dichiarati nel manifest:
 * - `ACCESS_COARSE_LOCATION` / `ACCESS_FINE_LOCATION`: meteo e contesto locale.
 * - `CAMERA`: acquisizione foto/webcam in Studio Produttività (WebRTC `getUserMedia`).
 * - `RECORD_AUDIO` / `MODIFY_AUDIO_SETTINGS`: STT vocale, live voice e audio routing.
 * - `QUERY_ALL_PACKAGES`: launcher e ricerca app installate sul dispositivo.
 * - `POST_NOTIFICATIONS`: notifiche runtime su Android 13+ (API 33+).
 */
const ANDROID_PERMISSIONS = [
  `<uses-permission android:name="android.permission.ACCESS_COARSE_LOCATION" />`,
  `<uses-permission android:name="android.permission.ACCESS_FINE_LOCATION" />`,
  `<uses-permission android:name="android.permission.CAMERA" />`,
  `<uses-permission android:name="android.permission.RECORD_AUDIO" />`,
  `<uses-permission android:name="android.permission.MODIFY_AUDIO_SETTINGS" />`,
  `<uses-permission android:name="android.permission.QUERY_ALL_PACKAGES" />`,
  `<uses-permission android:name="android.permission.POST_NOTIFICATIONS" />`,
];

/**
 * Feature marcate `android:required="false"` affinche' un unico APK sia
 * installabile sia su smartphone/tablet che su TV box Fire TV / Android TV
 * privi di touchscreen, GPS, fotocamera o microfono integrato.
 */
const OPTIONAL_FEATURES = [
  `<uses-feature android:name="android.software.leanback" android:required="false" />`,
  `<uses-feature android:name="android.hardware.touchscreen" android:required="false" />`,
  `<uses-feature android:name="android.hardware.location.gps" android:required="false" />`,
  `<uses-feature android:name="android.hardware.camera" android:required="false" />`,
  `<uses-feature android:name="android.hardware.camera.autofocus" android:required="false" />`,
  `<uses-feature android:name="android.hardware.microphone" android:required="false" />`,
];

/**
 * Azioni di sistema dichiarate in `<queries>` per rispettare la package
 * visibility introdotta da Android 11 (API 30+): sintesi vocale (TTS) e
 * riconoscimento vocale (STT).
 */
const ANDROID_QUERY_ACTIONS = [
  "android.intent.action.TTS_SERVICE",
  "android.speech.RecognitionService",
];

/** Densita' bitmap standard generate per l'icona adattiva Android. */
const ICON_DENSITIES = [
  "mipmap-mdpi",
  "mipmap-hdpi",
  "mipmap-xhdpi",
  "mipmap-xxhdpi",
  "mipmap-xxxhdpi",
];

/** File PNG copiati in ogni cartella di densita' (`mipmap-*`). */
const ICON_FILES_PER_DENSITY = [
  "ic_launcher.png",
  "ic_launcher_round.png",
  "ic_launcher_foreground.png",
];

/** XML statici che definiscono sfondo e livelli dell'icona adattiva (API 26+). */
const STATIC_ICON_FILES = [
  "values/ic_launcher_background.xml",
  "mipmap-anydpi-v26/ic_launcher.xml",
  "mipmap-anydpi-v26/ic_launcher_round.xml",
];

/**
 * Risorse legacy generate di default da `tauri android init` che vanno
 * rimosse per evitare shadowing o conflitti di compilazione AAPT con
 * l'icona adattiva personalizzata di ATLAS.
 */
const STALE_TAURI_ICON_FILES = [
  "drawable/ic_launcher_background.xml",
  "drawable-v24/ic_launcher_foreground.xml",
  "drawable/ic_launcher_foreground.xml",
];

/** Categoria intent che rende l'app visibile nella Home di Fire TV / Android TV. */
const LEANBACK_CATEGORY = `<category android:name="android.intent.category.LEANBACK_LAUNCHER" />`;

/** Meta-data richiesti dal runtime Android Auto per individuare il descrittore e la API minima. */
const CAR_APP_META_DATA =
  `<meta-data android:name="com.google.android.gms.car.application" android:resource="@xml/automotive_app_desc" />`;
const CAR_APP_MIN_API_META_DATA =
  `<meta-data android:name="androidx.car.app.minCarApiLevel" android:value="1" />`;

/**
 * Dichiarazione XML del servizio Android Auto (`AtlasCarAppService`).
 * Espone la categoria `androidx.car.app.category.IOT` ed e' esportato (`exported="true"`)
 * per consentire all'host Android Auto di effettuare il bind del servizio.
 */
const CAR_APP_SERVICE_XML = [
  `        <service`,
  `            android:name="com.atlas.assistant.auto.AtlasCarAppService"`,
  `            android:label="@string/app_name"`,
  `            android:icon="@mipmap/ic_launcher"`,
  `            android:exported="true">`,
  `            <intent-filter>`,
  `                <action android:name="androidx.car.app.CarAppService" />`,
  `                <category android:name="androidx.car.app.category.IOT" />`,
  `            </intent-filter>`,
  `        </service>`,
].join("\n");

/** Dipendenza Gradle ufficiale della libreria Jetpack Car App per Android Auto. */
const CAR_APP_GRADLE_DEP = `    implementation("androidx.car.app:app:1.4.0")`;

/**
 * Intent filter su `MainActivity` per consentire la selezione di ATLAS come
 * assistente digitale predefinito del dispositivo o via comando vocale/pulsante Home.
 */
const ASSIST_INTENT_FILTER_XML = [
  `            <intent-filter>`,
  `                <action android:name="android.intent.action.ASSIST" />`,
  `                <category android:name="android.intent.category.DEFAULT" />`,
  `            </intent-filter>`,
  `            <intent-filter>`,
  `                <action android:name="android.intent.action.VOICE_COMMAND" />`,
  `                <category android:name="android.intent.category.DEFAULT" />`,
  `            </intent-filter>`,
].join("\n");

/**
 * Dichiarazione XML della Quick Settings Tile di ATLAS nel pannello rapido di
 * Android. Protetta dal permesso di sistema `BIND_QUICK_SETTINGS_TILE`.
 */
const QUICK_TILE_SERVICE_XML = [
  `        <service`,
  `            android:name="com.atlas.assistant.AtlasQuickTileService"`,
  `            android:label="ATLAS"`,
  `            android:icon="@mipmap/ic_launcher"`,
  `            android:permission="android.permission.BIND_QUICK_SETTINGS_TILE"`,
  `            android:exported="true">`,
  `            <intent-filter>`,
  `                <action android:name="android.service.quicksettings.action.QS_TILE" />`,
  `            </intent-filter>`,
  `        </service>`,
].join("\n");

/**
 * Dichiarazione XML del Widget Home Android rapido (`AtlasHomeWidgetProvider`).
 * Espone azioni dirette verso Briefing, Focus e Richiamo Vocale senza servizi in background.
 */
const HOME_WIDGET_RECEIVER_XML = [
  `        <receiver`,
  `            android:name="com.atlas.assistant.AtlasHomeWidgetProvider"`,
  `            android:label="ATLAS — Azioni Rapide"`,
  `            android:exported="false">`,
  `            <intent-filter>`,
  `                <action android:name="android.appwidget.action.APPWIDGET_UPDATE" />`,
  `            </intent-filter>`,
  `            <meta-data`,
  `                android:name="android.appwidget.provider"`,
  `                android:resource="@xml/atlas_home_widget_info" />`,
  `        </receiver>`,
].join("\n");

// ============================================================================
// 2. Funzioni Pure di Patching Manifest & Gradle
// ============================================================================

/**
 * Patcha in modo puro e idempotente il contenuto di `AndroidManifest.xml`.
 *
 * Operazioni effettuate (solo se mancanti):
 *   1. Inserisce i permessi runtime in `ANDROID_PERMISSIONS` prima di `<application>`.
 *   2. Inserisce le feature opzionali in `OPTIONAL_FEATURES` prima di `<application>`.
 *   3. Aggiorna o crea il blocco `<queries>` con TTS, STT, launcher app e browser HTTPS.
 *   4. Aggiunge la categoria `LEANBACK_LAUNCHER` vicino a `LAUNCHER` per TV/Fire TV.
 *   5. Aggiunge meta-data e `<service>` di Android Auto (`AtlasCarAppService`).
 *   6. Aggiunge `minCarApiLevel` richiesto da `androidx.car.app`.
 *   7. Registra gli intent `ASSIST` e `VOICE_COMMAND` sull'activity principale.
 *   8. Registra il servizio `AtlasQuickTileService` per i Quick Settings di sistema.
 *
 * @param {string} xmlInput Contenuto originale di `AndroidManifest.xml`.
 * @returns {string} Contenuto patchato (uguale a `xmlInput` se gia' allineato).
 */
export function patchManifestXml(xmlInput) {
  let xml = xmlInput;

  // Passo 1: iniezione permessi prima del tag <application>
  for (const perm of ANDROID_PERMISSIONS) {
    const permName = perm.match(/android:name="([^"]+)"/)?.[1];
    if (permName && !xml.includes(permName)) {
      xml = xml.replace(/<application\b/, `    ${perm}\n    <application`);
    }
  }

  // Passo 2: iniezione feature hardware/software opzionali (Leanback, touch, GPS, mic)
  for (const feat of OPTIONAL_FEATURES) {
    const featName = feat.match(/android:name="([^"]+)"/)?.[1];
    if (featName && !xml.includes(featName)) {
      xml = xml.replace(/<application\b/, `    ${feat}\n    <application`);
    }
  }

  // Passo 3: gestione blocco <queries> (sia in append a blocco esistente sia ex-novo)
  // per Android 11+ (package visibility su TTS, STT, app installate e browser HTTPS).
  const queriesSection = xml.match(/<queries>[\s\S]*?<\/queries>/)?.[0] || "";
  const missingActions = ANDROID_QUERY_ACTIONS.filter((act) => !queriesSection.includes(act));
  const launcherQueryBlock = `        <intent>\n            <action android:name="android.intent.action.MAIN" />\n            <category android:name="android.intent.category.LAUNCHER" />\n        </intent>`;
  const browserQueryBlock = `        <intent>\n            <action android:name="android.intent.action.VIEW" />\n            <category android:name="android.intent.category.BROWSABLE" />\n            <data android:scheme="https" />\n        </intent>`;
  const needsLauncherQuery = !queriesSection.includes("android.intent.category.LAUNCHER");
  const needsBrowserQuery = !queriesSection.includes("android.intent.category.BROWSABLE");
  if (missingActions.length > 0 || needsLauncherQuery || needsBrowserQuery) {
    const blocks = missingActions.map(
      (act) =>
        `        <intent>\n            <action android:name="${act}" />\n        </intent>`,
    );
    if (needsLauncherQuery) {
      blocks.push(launcherQueryBlock);
    }
    if (needsBrowserQuery) {
      blocks.push(browserQueryBlock);
    }
    const intentsBlock = blocks.join("\n");
    if (/<\/queries>/.test(xml)) {
      xml = xml.replace(/<\/queries>/, `${intentsBlock}\n    </queries>`);
    } else {
      xml = xml.replace(
        /<application\b/,
        `    <queries>\n${intentsBlock}\n    </queries>\n\n    <application`,
      );
    }
  }

  // Passo 4: categoria Leanback per esporre ATLAS nella dashboard Fire TV / Android TV
  if (!xml.includes("android.intent.category.LEANBACK_LAUNCHER")) {
    xml = xml.replace(
      /(<category\s+android:name="android\.intent\.category\.LAUNCHER"\s*\/>)/,
      `$1\n                ${LEANBACK_CATEGORY}`,
    );
  }

  // Passo 5: descrittore XML e service Android Auto prima della chiusura </application>
  if (!xml.includes("com.google.android.gms.car.application")) {
    xml = xml.replace(
      /<\/application>/,
      `        ${CAR_APP_META_DATA}\n${CAR_APP_SERVICE_XML}\n    </application>`,
    );
  }

  // Passo 6: livello minimo API richiesto da Jetpack Car App
  if (!xml.includes("androidx.car.app.minCarApiLevel")) {
    xml = xml.replace(
      /<\/application>/,
      `        ${CAR_APP_MIN_API_META_DATA}\n    </application>`,
    );
  }

  // Passo 7: registrazione come assistente digitale/vocale su MainActivity
  if (!xml.includes("android.intent.action.ASSIST")) {
    xml = xml.replace(
      /<\/activity>/,
      `${ASSIST_INTENT_FILTER_XML}\n        </activity>`,
    );
  }

  // Passo 8: registrazione Quick Settings Tile nel pannello rapido di Android
  if (!xml.includes("com.atlas.assistant.AtlasQuickTileService")) {
    xml = xml.replace(
      /<\/application>/,
      `${QUICK_TILE_SERVICE_XML}\n    </application>`,
    );
  }

  // Passo 9: registrazione Widget Home Android rapido (Briefing / Focus / Voce)
  if (!xml.includes("com.atlas.assistant.AtlasHomeWidgetProvider")) {
    xml = xml.replace(
      /<\/application>/,
      `${HOME_WIDGET_RECEIVER_XML}\n    </application>`,
    );
  }

  return xml;
}

/**
 * Aggiunge in modo idempotente la dipendenza `androidx.car.app:app:1.4.0`
 * al blocco `dependencies { ... }` di `app/build.gradle.kts`, se assente.
 *
 * @param {string} gradleInput Contenuto originale di `app/build.gradle.kts`.
 * @returns {string} Contenuto Gradle aggiornato.
 */
export function patchAppGradle(gradleInput) {
  if (gradleInput.includes("androidx.car.app:app")) {
    return gradleInput;
  }
  return gradleInput.replace(/dependencies\s*\{/, `dependencies {\n${CAR_APP_GRADLE_DEP}`);
}

// ============================================================================
// 3. Esecuzione Dry-Run (--check) o Patch Reale su `src-tauri/gen/android`
// ============================================================================

/**
 * Esegue la suite di auto-verifica dry-run (`--check`) pensata per la CI:
 *   - controlla l'idempotenza di `patchManifestXml` sia su manifest vuoto sia
 *     su manifest con blocco `<queries>` preesistente;
 *   - verifica la presenza di tutti i permessi, feature, query, intent e
 *     servizi richiesti (inclusi Leanback, Android Auto e Quick Tile);
 *   - controlla applicazione e idempotenza di `patchAppGradle`;
 *   - verifica esistenza e simboli chiave in `MainActivity.kt` (incluso
 *     `setOnApplyWindowInsetsListener` per `WindowInsets` edge-to-edge),
 *     `AtlasQuickTileService.kt`, tutte le icone adattive per densita' e tutti
 *     i file di integrazione Android Auto.
 *
 * Lancia un `Error` esplicativo alla prima anomalia; altrimenti stampa
 * `PATCH_ANDROID_MANIFEST_CHECK_OK`.
 */
function runSelfCheck() {
  const sampleManifest = `<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="android.permission.INTERNET" />
    <application android:label="ATLAS">
        <activity android:name=".MainActivity">
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>
</manifest>`;

  // Verifica idempotenza su manifest base (senza <queries>)
  const patched = patchManifestXml(sampleManifest);
  const patchedTwice = patchManifestXml(patched);
  if (patched !== patchedTwice) {
    throw new Error("patchManifestXml non e' idempotente.");
  }

  // Verifica idempotenza su manifest con <queries> gia' presente (caso tipico Tauri)
  const manifestWithQueries = sampleManifest.replace(
    "<application",
    `<queries>\n        <intent>\n            <action android:name="android.intent.action.VIEW" />\n        </intent>\n    </queries>\n    <application`,
  );
  const patchedWithQueries = patchManifestXml(manifestWithQueries);
  if (patchManifestXml(patchedWithQueries) !== patchedWithQueries) {
    throw new Error("patchManifestXml con <queries> preesistente non e' idempotente.");
  }

  // Controlla che ogni token critico compaia in entrambi gli scenari patchati
  for (const needle of [
    "android.permission.ACCESS_COARSE_LOCATION",
    "android.permission.ACCESS_FINE_LOCATION",
    "android.permission.RECORD_AUDIO",
    "android.permission.MODIFY_AUDIO_SETTINGS",
    "android.permission.QUERY_ALL_PACKAGES",
    "android.permission.POST_NOTIFICATIONS",
    "android.software.leanback",
    "android.hardware.touchscreen",
    "android.hardware.location.gps",
    "android.hardware.microphone",
    "android.intent.action.TTS_SERVICE",
    "android.speech.RecognitionService",
    "android.intent.category.BROWSABLE",
    "android.intent.category.LEANBACK_LAUNCHER",
    "com.google.android.gms.car.application",
    "androidx.car.app.minCarApiLevel",
    "com.atlas.assistant.auto.AtlasCarAppService",
    "android.intent.action.ASSIST",
    "android.intent.action.VOICE_COMMAND",
    "com.atlas.assistant.AtlasQuickTileService",
    "android.permission.BIND_QUICK_SETTINGS_TILE",
    "android.service.quicksettings.action.QS_TILE",
    "com.atlas.assistant.AtlasHomeWidgetProvider",
    "android.appwidget.action.APPWIDGET_UPDATE",
    "@xml/atlas_home_widget_info",
  ]) {
    if (!patched.includes(needle) || !patchedWithQueries.includes(needle)) {
      throw new Error(`Patch manifest incompleta: manca '${needle}'.`);
    }
  }

  // Verifica applicazione e idempotenza della patch Gradle Car App
  const sampleGradle = `dependencies {\n    implementation("androidx.appcompat:appcompat:1.7.0")\n}`;
  const patchedGradle = patchAppGradle(sampleGradle);
  if (!patchedGradle.includes("androidx.car.app:app:1.4.0")) {
    throw new Error("Patch build.gradle.kts non applicata.");
  }
  if (patchAppGradle(patchedGradle) !== patchedGradle) {
    throw new Error("patchAppGradle non e' idempotente.");
  }

  // Verifica contrattuale di MainActivity.kt: gestione WindowInsets, bridge sensori,
  // elenco/avvio app, notifiche, impostazioni assistente, trigger pendenti e URL esterni.
  if (!fs.existsSync(MAIN_ACTIVITY_SRC)) {
    throw new Error(`MainActivity.kt mancante: ${MAIN_ACTIVITY_SRC}`);
  }
  const mainActivitySource = fs.readFileSync(MAIN_ACTIVITY_SRC, "utf-8");
  for (const symbol of [
    "setOnApplyWindowInsetsListener",
    "getDeviceInfo",
    "getInstalledApps",
    "launchApp",
    "showNotification",
    "requestNotificationPermission",
    "openAssistantSettings",
    "consumePendingTrigger",
    "onNewIntent",
    "openExternalUrl",
  ]) {
    if (!mainActivitySource.includes(symbol)) {
      throw new Error(`MainActivity.kt deve implementare '${symbol}'.`);
    }
  }

  // Verifica contrattuale della Quick Settings Tile nativa Android
  if (!fs.existsSync(QUICK_TILE_SRC)) {
    throw new Error(`AtlasQuickTileService.kt mancante: ${QUICK_TILE_SRC}`);
  }
  const quickTileSource = fs.readFileSync(QUICK_TILE_SRC, "utf-8");
  for (const symbol of ["TileService", "onStartListening", "onClick"]) {
    if (!quickTileSource.includes(symbol)) {
      throw new Error(`AtlasQuickTileService.kt deve implementare '${symbol}'.`);
    }
  }

  // Verifica contrattuale del Widget Home Android rapido e delle relative risorse XML
  if (!fs.existsSync(HOME_WIDGET_SRC)) {
    throw new Error(`AtlasHomeWidgetProvider.kt mancante: ${HOME_WIDGET_SRC}`);
  }
  const widgetSource = fs.readFileSync(HOME_WIDGET_SRC, "utf-8");
  for (const symbol of ["AppWidgetProvider", "onUpdate", "widget_briefing", "widget_focus", "widget_voice"]) {
    if (!widgetSource.includes(symbol)) {
      throw new Error(`AtlasHomeWidgetProvider.kt deve implementare '${symbol}'.`);
    }
  }
  for (const rel of HOME_WIDGET_RES_FILES) {
    const full = path.join(ANDROID_RES_SRC_DIR, rel);
    if (!fs.existsSync(full)) {
      throw new Error(`Risorsa Widget Home Android mancante: ${full}`);
    }
  }

  // Verifica gestione pressione RAM Android (Fase 29), notifiche wearable (Fase 34) e BACK Fire TV (v7.0.1) in MainActivity.kt
  for (const symbol of ["onTrimMemory", "onLowMemory", "onDestroy", "onBackPressed", "getWearableStatus", "showWearableNotification"]) {
    if (!mainActivitySource.includes(symbol)) {
      throw new Error(`MainActivity.kt deve implementare '${symbol}'.`);
    }
  }

  // Verifica completezza degli XML e di tutti i PNG dell'icona adattiva per densita'
  for (const rel of STATIC_ICON_FILES) {
    const full = path.join(ANDROID_RES_SRC_DIR, rel);
    if (!fs.existsSync(full)) {
      throw new Error(`Risorsa icona adattiva mancante: ${full}`);
    }
  }
  for (const density of ICON_DENSITIES) {
    for (const fileName of ICON_FILES_PER_DENSITY) {
      const full = path.join(ANDROID_RES_SRC_DIR, density, fileName);
      if (!fs.existsSync(full)) {
        throw new Error(`Icona Android mancante: ${full}`);
      }
    }
  }

  // Verifica presenza di descrittore XML e sorgenti Kotlin Android Auto
  for (const rel of [
    "res/xml/automotive_app_desc.xml",
    "kotlin/com/atlas/assistant/auto/AtlasCoreBridge.kt",
    "kotlin/com/atlas/assistant/auto/AtlasCarAppService.kt",
    "kotlin/com/atlas/assistant/auto/AtlasCarScreen.kt",
  ]) {
    const full = path.join(AUTO_SRC_DIR, rel);
    if (!fs.existsSync(full)) {
      throw new Error(`File integrazione Android Auto mancante: ${full}`);
    }
  }

  console.log("PATCH_ANDROID_MANIFEST_CHECK_OK");
}

/**
 * Copia le risorse dell'icona adattiva ATLAS nella directory `res/` del
 * progetto Android generato e rimuove eventuali residui XML di default Tauri.
 *
 * @param {string} resDestDir Percorso assoluto a `app/src/main/res`.
 */
function copyAdaptiveIcons(resDestDir) {
  for (const rel of STATIC_ICON_FILES) {
    const src = path.join(ANDROID_RES_SRC_DIR, rel);
    const dst = path.join(resDestDir, rel);
    fs.mkdirSync(path.dirname(dst), { recursive: true });
    fs.copyFileSync(src, dst);
  }
  for (const density of ICON_DENSITIES) {
    const dstDir = path.join(resDestDir, density);
    fs.mkdirSync(dstDir, { recursive: true });
    for (const fileName of ICON_FILES_PER_DENSITY) {
      fs.copyFileSync(
        path.join(ANDROID_RES_SRC_DIR, density, fileName),
        path.join(dstDir, fileName),
      );
    }
  }
  // Rimuove eventuali XML default di Tauri che sovrascriverebbero le risorse icone ATLAS
  for (const rel of STALE_TAURI_ICON_FILES) {
    const stalePath = path.join(resDestDir, rel);
    if (fs.existsSync(stalePath)) {
      fs.rmSync(stalePath, { force: true });
    }
  }
}

/**
 * Applica tutte le patch reali alla directory generata `src-tauri/gen/android`:
 * manifest XML, icone adattive, descrittore Android Auto, `MainActivity.kt`,
 * `AtlasQuickTileService.kt`, classi Kotlin Android Auto e `build.gradle.kts`.
 * Effettua la scrittura su file solo quando il contenuto cambia realmente.
 */
function applyToGeneratedAndroid() {
  if (!fs.existsSync(ANDROID_GEN_DIR)) {
    throw new Error(
      `Directory '${ANDROID_GEN_DIR}' non trovata. Esegui prima 'npm --prefix frontend run tauri -- android init'.`,
    );
  }

  const mainDir = path.join(ANDROID_GEN_DIR, "app", "src", "main");
  const manifestPath = path.join(mainDir, "AndroidManifest.xml");
  if (!fs.existsSync(manifestPath)) {
    throw new Error(`Manifest Android non trovato in '${manifestPath}'.`);
  }
  const origXml = fs.readFileSync(manifestPath, "utf-8");
  const nextXml = patchManifestXml(origXml);
  if (nextXml !== origXml) {
    fs.writeFileSync(manifestPath, nextXml, "utf-8");
  }

  // Copia icone adattive ATLAS e pulisce residui default Tauri
  const resDestDir = path.join(mainDir, "res");
  copyAdaptiveIcons(resDestDir);

  // Copia risorse XML/layout/drawable del Widget Home Android rapido
  for (const rel of HOME_WIDGET_RES_FILES) {
    const src = path.join(ANDROID_RES_SRC_DIR, rel);
    const dst = path.join(resDestDir, rel);
    fs.mkdirSync(path.dirname(dst), { recursive: true });
    fs.copyFileSync(src, dst);
  }

  // Copia descrittore Android Auto
  const xmlDestDir = path.join(resDestDir, "xml");
  fs.mkdirSync(xmlDestDir, { recursive: true });
  fs.copyFileSync(
    path.join(AUTO_SRC_DIR, "res", "xml", "automotive_app_desc.xml"),
    path.join(xmlDestDir, "automotive_app_desc.xml"),
  );

  // Copia MainActivity.kt (bridge sensori GPS/microfono/batteria), Quick Settings Tile, Widget Home e modulo Kotlin Android Auto
  const appKtDir = path.join(mainDir, "java", "com", "atlas", "assistant");
  fs.mkdirSync(appKtDir, { recursive: true });
  fs.copyFileSync(MAIN_ACTIVITY_SRC, path.join(appKtDir, "MainActivity.kt"));
  fs.copyFileSync(QUICK_TILE_SRC, path.join(appKtDir, "AtlasQuickTileService.kt"));
  fs.copyFileSync(HOME_WIDGET_SRC, path.join(appKtDir, "AtlasHomeWidgetProvider.kt"));

  const ktDestDir = path.join(appKtDir, "auto");
  fs.mkdirSync(ktDestDir, { recursive: true });
  for (const ktFile of ["AtlasCoreBridge.kt", "AtlasCarAppService.kt", "AtlasCarScreen.kt"]) {
    fs.copyFileSync(
      path.join(AUTO_SRC_DIR, "kotlin", "com", "atlas", "assistant", "auto", ktFile),
      path.join(ktDestDir, ktFile),
    );
  }

  // Aggiorna Gradle app module
  const gradleKtsPath = path.join(ANDROID_GEN_DIR, "app", "build.gradle.kts");
  if (fs.existsSync(gradleKtsPath)) {
    const origGradle = fs.readFileSync(gradleKtsPath, "utf-8");
    const nextGradle = patchAppGradle(origGradle);
    if (nextGradle !== origGradle) {
      fs.writeFileSync(gradleKtsPath, nextGradle, "utf-8");
    }
  }

  console.log("AndroidManifest, icone ATLAS, sensori MainActivity, Fire TV e Android Auto integrati.");
}

// Punto di ingresso CLI: `--check` esegue solo il self-check dry-run, altrimenti patch reale.
const isCheck = process.argv.includes("--check");
if (isCheck) {
  runSelfCheck();
} else {
  applyToGeneratedAndroid();
}
