/**
 * ATLAS Mobile & TV - Configurazione Post-Init Android, Amazon Fire TV & Android Auto
 *
 * Integra automaticamente in `src-tauri/gen/android` il supporto opzionale
 * Leanback per telecomando Fire TV / Android TV, i descrittori e le classi
 * `CarAppService` per Android Auto senza toccare manualmente i file generati.
 *
 * Uso:
 *   node src-tauri/android-firetv/patch-android-manifest.mjs         # Applica patch reale
 *   node src-tauri/android-firetv/patch-android-manifest.mjs --check # Verifica dry-run CI
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// ============================================================================
// 1. Percorsi & Costanti XML / Gradle
// ============================================================================

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT_DIR = path.resolve(__dirname, "../..");
const ANDROID_GEN_DIR = path.join(ROOT_DIR, "src-tauri", "gen", "android");
const AUTO_SRC_DIR = path.join(ROOT_DIR, "integrations", "android-auto");
const MAIN_ACTIVITY_SRC = path.join(__dirname, "MainActivity.kt");
const QUICK_TILE_SRC = path.join(__dirname, "AtlasQuickTileService.kt");
const ANDROID_RES_SRC_DIR = path.join(__dirname, "res");

const ANDROID_PERMISSIONS = [
  `<uses-permission android:name="android.permission.ACCESS_COARSE_LOCATION" />`,
  `<uses-permission android:name="android.permission.ACCESS_FINE_LOCATION" />`,
  `<uses-permission android:name="android.permission.RECORD_AUDIO" />`,
  `<uses-permission android:name="android.permission.MODIFY_AUDIO_SETTINGS" />`,
  `<uses-permission android:name="android.permission.QUERY_ALL_PACKAGES" />`,
  `<uses-permission android:name="android.permission.POST_NOTIFICATIONS" />`,
];

const OPTIONAL_FEATURES = [
  `<uses-feature android:name="android.software.leanback" android:required="false" />`,
  `<uses-feature android:name="android.hardware.touchscreen" android:required="false" />`,
  `<uses-feature android:name="android.hardware.location.gps" android:required="false" />`,
  `<uses-feature android:name="android.hardware.microphone" android:required="false" />`,
];

const ANDROID_QUERY_ACTIONS = [
  "android.intent.action.TTS_SERVICE",
  "android.speech.RecognitionService",
];

const ICON_DENSITIES = [
  "mipmap-mdpi",
  "mipmap-hdpi",
  "mipmap-xhdpi",
  "mipmap-xxhdpi",
  "mipmap-xxxhdpi",
];

const ICON_FILES_PER_DENSITY = [
  "ic_launcher.png",
  "ic_launcher_round.png",
  "ic_launcher_foreground.png",
];

const STATIC_ICON_FILES = [
  "values/ic_launcher_background.xml",
  "mipmap-anydpi-v26/ic_launcher.xml",
  "mipmap-anydpi-v26/ic_launcher_round.xml",
];

const STALE_TAURI_ICON_FILES = [
  "drawable/ic_launcher_background.xml",
  "drawable-v24/ic_launcher_foreground.xml",
  "drawable/ic_launcher_foreground.xml",
];

const LEANBACK_CATEGORY = `<category android:name="android.intent.category.LEANBACK_LAUNCHER" />`;

const CAR_APP_META_DATA =
  `<meta-data android:name="com.google.android.gms.car.application" android:resource="@xml/automotive_app_desc" />`;
const CAR_APP_MIN_API_META_DATA =
  `<meta-data android:name="androidx.car.app.minCarApiLevel" android:value="1" />`;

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

const CAR_APP_GRADLE_DEP = `    implementation("androidx.car.app:app:1.4.0")`;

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

// ============================================================================
// 2. Funzioni Pure di Patching Manifest & Gradle
// ============================================================================

/** Inserisce permessi sensori, feature opzionali, queries, Leanback e Android Auto nel manifest XML. */
export function patchManifestXml(xmlInput) {
  let xml = xmlInput;

  for (const perm of ANDROID_PERMISSIONS) {
    const permName = perm.match(/android:name="([^"]+)"/)?.[1];
    if (permName && !xml.includes(permName)) {
      xml = xml.replace(/<application\b/, `    ${perm}\n    <application`);
    }
  }

  for (const feat of OPTIONAL_FEATURES) {
    const featName = feat.match(/android:name="([^"]+)"/)?.[1];
    if (featName && !xml.includes(featName)) {
      xml = xml.replace(/<application\b/, `    ${feat}\n    <application`);
    }
  }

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

  if (!xml.includes("android.intent.category.LEANBACK_LAUNCHER")) {
    xml = xml.replace(
      /(<category\s+android:name="android\.intent\.category\.LAUNCHER"\s*\/>)/,
      `$1\n                ${LEANBACK_CATEGORY}`,
    );
  }

  if (!xml.includes("com.google.android.gms.car.application")) {
    xml = xml.replace(
      /<\/application>/,
      `        ${CAR_APP_META_DATA}\n${CAR_APP_SERVICE_XML}\n    </application>`,
    );
  }

  if (!xml.includes("androidx.car.app.minCarApiLevel")) {
    xml = xml.replace(
      /<\/application>/,
      `        ${CAR_APP_MIN_API_META_DATA}\n    </application>`,
    );
  }

  if (!xml.includes("android.intent.action.ASSIST")) {
    xml = xml.replace(
      /<\/activity>/,
      `${ASSIST_INTENT_FILTER_XML}\n        </activity>`,
    );
  }

  if (!xml.includes("com.atlas.assistant.AtlasQuickTileService")) {
    xml = xml.replace(
      /<\/application>/,
      `${QUICK_TILE_SERVICE_XML}\n    </application>`,
    );
  }

  return xml;
}

/** Aggiunge la dipendenza `androidx.car.app:app` in `build.gradle.kts` se mancante. */
export function patchAppGradle(gradleInput) {
  if (gradleInput.includes("androidx.car.app:app")) {
    return gradleInput;
  }
  return gradleInput.replace(/dependencies\s*\{/, `dependencies {\n${CAR_APP_GRADLE_DEP}`);
}

// ============================================================================
// 3. Esecuzione Dry-Run (--check) o Patch Reale su `src-tauri/gen/android`
// ============================================================================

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

  const patched = patchManifestXml(sampleManifest);
  const patchedTwice = patchManifestXml(patched);
  if (patched !== patchedTwice) {
    throw new Error("patchManifestXml non e' idempotente.");
  }

  const manifestWithQueries = sampleManifest.replace(
    "<application",
    `<queries>\n        <intent>\n            <action android:name="android.intent.action.VIEW" />\n        </intent>\n    </queries>\n    <application`,
  );
  const patchedWithQueries = patchManifestXml(manifestWithQueries);
  if (patchManifestXml(patchedWithQueries) !== patchedWithQueries) {
    throw new Error("patchManifestXml con <queries> preesistente non e' idempotente.");
  }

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
  ]) {
    if (!patched.includes(needle) || !patchedWithQueries.includes(needle)) {
      throw new Error(`Patch manifest incompleta: manca '${needle}'.`);
    }
  }

  const sampleGradle = `dependencies {\n    implementation("androidx.appcompat:appcompat:1.7.0")\n}`;
  const patchedGradle = patchAppGradle(sampleGradle);
  if (!patchedGradle.includes("androidx.car.app:app:1.4.0")) {
    throw new Error("Patch build.gradle.kts non applicata.");
  }
  if (patchAppGradle(patchedGradle) !== patchedGradle) {
    throw new Error("patchAppGradle non e' idempotente.");
  }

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

  if (!fs.existsSync(QUICK_TILE_SRC)) {
    throw new Error(`AtlasQuickTileService.kt mancante: ${QUICK_TILE_SRC}`);
  }
  const quickTileSource = fs.readFileSync(QUICK_TILE_SRC, "utf-8");
  for (const symbol of ["TileService", "onStartListening", "onClick"]) {
    if (!quickTileSource.includes(symbol)) {
      throw new Error(`AtlasQuickTileService.kt deve implementare '${symbol}'.`);
    }
  }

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

  for (const rel of [
    "res/xml/automotive_app_desc.xml",
    "jni/atlas_jni.c",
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

  // Copia descrittore Android Auto
  const xmlDestDir = path.join(resDestDir, "xml");
  fs.mkdirSync(xmlDestDir, { recursive: true });
  fs.copyFileSync(
    path.join(AUTO_SRC_DIR, "res", "xml", "automotive_app_desc.xml"),
    path.join(xmlDestDir, "automotive_app_desc.xml"),
  );

  // Copia MainActivity.kt (bridge sensori GPS/microfono/batteria), Quick Settings Tile e modulo Kotlin Android Auto
  const appKtDir = path.join(mainDir, "java", "com", "atlas", "assistant");
  fs.mkdirSync(appKtDir, { recursive: true });
  fs.copyFileSync(MAIN_ACTIVITY_SRC, path.join(appKtDir, "MainActivity.kt"));
  fs.copyFileSync(QUICK_TILE_SRC, path.join(appKtDir, "AtlasQuickTileService.kt"));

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

const isCheck = process.argv.includes("--check");
if (isCheck) {
  runSelfCheck();
} else {
  applyToGeneratedAndroid();
}
