#!/usr/bin/env node
/**
 * ATLAS — Utility Rapida Android ADB (`scripts/maintenance/android-adb.mjs`)
 *
 * Ruolo del file:
 * - Semplifica le operazioni quotidiane di test su smartphone Android, Fire TV
 *   e Android Auto collegati via USB o Debug Wireless senza memorizzare lunghi
 *   comandi `adb shell`.
 *
 * Azioni disponibili:
 * - `devices`          : elenca i dispositivi collegati (`adb devices -l`)
 * - `info`             : mostra versione Android, ABI, package ATLAS e permessi
 * - `install <apk>`    : installa/aggiorna in-place (`adb install -r`) un APK
 * - `start`            : avvia `com.atlas.assistant/.MainActivity` e misura il tempo
 * - `logs`             : mostra gli ultimi log filtrati su ATLAS/Rust/WebView/crash
 * - `screenshot <out>` : cattura uno screenshot PNG pulito sul dispositivo e lo scarica
 */

// ============================================================================
// 1. Importazioni & Costanti Package
// ============================================================================

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import process from "node:process";

const PACKAGE_NAME = "com.atlas.assistant";
const MAIN_ACTIVITY = `${PACKAGE_NAME}/.MainActivity`;

// ============================================================================
// 2. Helper Guida & Invocazione `adb`
// ============================================================================

/**
 * Stampa la guida rapida ed esce.
 * @param {number} code Codice di uscita.
 */
function printHelp(code = 0) {
  console.log(`
ATLAS — Utility Android ADB

Uso:
  node scripts/maintenance/android-adb.mjs <azione> [argomento] [-s <serial>]

Azioni:
  devices            Elenca i dispositivi Android collegati
  info               Mostra versione Android, ABI e stato package ATLAS
  install <file.apk> Installa o aggiorna in-place ATLAS (preserva i dati)
  start              Avvia l'app ATLAS e mostra il tempo di avvio
  logs               Stampa gli ultimi log ATLAS/Chromium/Rust/crash
  screenshot [file]  Salva uno screenshot PNG (default: atlas-android.png)
`);
  process.exit(code);
}

/**
 * Esegue `adb` con eventuale selettore dispositivo `-s <serial>`.
 * @param {string[]} args Argomenti ADB.
 * @param {string|null} serial Seriale opzionale.
 * @returns {number} Codice di uscita.
 */
function runAdb(args, serial = null) {
  const fullArgs = serial ? ["-s", serial, ...args] : args;
  const res = spawnSync("adb", fullArgs, { stdio: "inherit" });
  if (res.error) {
    console.error(`[ATLAS] Impossibile eseguire 'adb': ${res.error.message}`);
    return 1;
  }
  return res.status ?? 1;
}

// ============================================================================
// 3. Dispatch Azioni
// ============================================================================

function main() {
  const raw = process.argv.slice(2);
  if (raw.length === 0 || raw.includes("--help") || raw.includes("-h")) {
    printHelp(0);
  }

  let serial = null;
  const positional = [];
  for (let i = 0; i < raw.length; i += 1) {
    if (raw[i] === "-s" && i + 1 < raw.length) {
      serial = raw[i + 1];
      i += 1;
      continue;
    }
    positional.push(raw[i]);
  }

  const action = positional[0];
  const param = positional[1];

  switch (action) {
    case "devices":
      process.exit(runAdb(["devices", "-l"], null));
      break;
    case "info": {
      const code = runAdb(
        [
          "shell",
          `echo "Android: $(getprop ro.build.version.release) (SDK $(getprop ro.build.version.sdk)) - ABI: $(getprop ro.product.cpu.abi)"; dumpsys package ${PACKAGE_NAME} | grep -E "versionName|versionCode|CarAppService|QuickTile|ACTION_ASSIST"`,
        ],
        serial,
      );
      process.exit(code);
      break;
    }
    case "install": {
      if (!param || !fs.existsSync(param)) {
        console.error("[ATLAS] Specifica un file .apk esistente.");
        process.exit(1);
      }
      process.exit(runAdb(["install", "-r", path.resolve(param)], serial));
      break;
    }
    case "start":
      process.exit(runAdb(["shell", "am", "start", "-W", "-n", MAIN_ACTIVITY], serial));
      break;
    case "logs":
      process.exit(
        runAdb(
          [
            "shell",
            "logcat -d -v time | grep -iE 'atlas|chromium|AndroidRuntime|FATAL|CRASH|CarApp|QuickTile|RUST' | tail -n 100",
          ],
          serial,
        ),
      );
      break;
    case "screenshot": {
      const outPath = path.resolve(param || "atlas-android.png");
      const remote = "/data/local/tmp/atlas_capture.png";
      let code = runAdb(["shell", "screencap", "-p", remote], serial);
      if (code === 0) code = runAdb(["pull", remote, outPath], serial);
      runAdb(["shell", "rm", "-f", remote], serial);
      if (code === 0) console.log(`[ATLAS] Screenshot salvato in: ${outPath}`);
      process.exit(code);
      break;
    }
    default:
      console.error(`[ATLAS] Azione ADB sconosciuta: '${action}'.`);
      printHelp(1);
  }
}

main();
