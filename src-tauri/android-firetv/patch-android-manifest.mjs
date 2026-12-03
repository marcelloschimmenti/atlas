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

const LEANBACK_FEATURES = [
  `<uses-feature android:name="android.software.leanback" android:required="false" />`,
  `<uses-feature android:name="android.hardware.touchscreen" android:required="false" />`,
];

const LEANBACK_CATEGORY = `<category android:name="android.intent.category.LEANBACK_LAUNCHER" />`;

const CAR_APP_META_DATA =
  `<meta-data android:name="com.google.android.gms.car.application" android:resource="@xml/automotive_app_desc" />`;

const CAR_APP_SERVICE_XML = [
  `        <service`,
  `            android:name="com.atlas.assistant.auto.AtlasCarAppService"`,
  `            android:exported="true">`,
  `            <intent-filter>`,
  `                <action android:name="androidx.car.app.CarAppService" />`,
  `                <category android:name="androidx.car.app.category.IOT" />`,
  `            </intent-filter>`,
  `        </service>`,
].join("\n");

const CAR_APP_GRADLE_DEP = `    implementation("androidx.car.app:app:1.4.0")`;

// ============================================================================
// 2. Funzioni Pure di Patching Manifest & Gradle
// ============================================================================

/** Inserisce le feature Leanback e la configurazione Android Auto nel testo XML del manifest. */
export function patchManifestXml(xmlInput) {
  let xml = xmlInput;

  for (const feat of LEANBACK_FEATURES) {
    const featName = feat.match(/android:name="([^"]+)"/)?.[1];
    if (featName && !xml.includes(featName)) {
      xml = xml.replace(/<application\b/, `    ${feat}\n\n    <application`);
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
  for (const needle of [
    "android.software.leanback",
    "android.hardware.touchscreen",
    "android.intent.category.LEANBACK_LAUNCHER",
    "com.google.android.gms.car.application",
    "com.atlas.assistant.auto.AtlasCarAppService",
  ]) {
    if (!patched.includes(needle)) {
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

function applyToGeneratedAndroid() {
  if (!fs.existsSync(ANDROID_GEN_DIR)) {
    throw new Error(
      `Directory '${ANDROID_GEN_DIR}' non trovata. Esegui prima 'npm --prefix frontend run tauri -- android init'.`,
    );
  }

  const manifestPath = path.join(ANDROID_GEN_DIR, "app", "src", "main", "AndroidManifest.xml");
  if (!fs.existsSync(manifestPath)) {
    throw new Error(`Manifest Android non trovato in '${manifestPath}'.`);
  }
  const origXml = fs.readFileSync(manifestPath, "utf-8");
  const nextXml = patchManifestXml(origXml);
  if (nextXml !== origXml) {
    fs.writeFileSync(manifestPath, nextXml, "utf-8");
  }

  // Copia descrittore Android Auto
  const xmlDestDir = path.join(ANDROID_GEN_DIR, "app", "src", "main", "res", "xml");
  fs.mkdirSync(xmlDestDir, { recursive: true });
  fs.copyFileSync(
    path.join(AUTO_SRC_DIR, "res", "xml", "automotive_app_desc.xml"),
    path.join(xmlDestDir, "automotive_app_desc.xml"),
  );

  // Copia sorgenti Kotlin Android Auto
  const ktDestDir = path.join(
    ANDROID_GEN_DIR,
    "app",
    "src",
    "main",
    "java",
    "com",
    "atlas",
    "assistant",
    "auto",
  );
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

  console.log("AndroidManifest, Fire TV Leanback e modulo Android Auto integrati con successo.");
}

const isCheck = process.argv.includes("--check");
if (isCheck) {
  runSelfCheck();
} else {
  applyToGeneratedAndroid();
}
