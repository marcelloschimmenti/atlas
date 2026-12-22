#!/usr/bin/env node
/**
 * ATLAS — Launcher Sviluppo Multipiattaforma (`scripts/start/dev.mjs`)
 *
 * Ruolo del file:
 * - Avvia in modo uniforme su Windows, Linux e macOS l'ambiente di sviluppo
 *   di ATLAS scegliendo la modalità richiesta tramite argomento `--mode`.
 *
 * Modalità supportate:
 * - `tauri`   (default): avvia la finestra nativa desktop Tauri 2 (`tauri dev`),
 *                        che avvia automaticamente anche il dev server Vite HMR.
 * - `ui`               : avvia il solo frontend React 19 + Vite (`localhost:5173`).
 * - `preview`          : compila `frontend/dist/` e avvia `vite preview` in locale.
 * - `android`          : avvia l'app Android collegata via `tauri android dev`.
 * - `ios`              : avvia il simulatore/dispositivo iOS via `tauri ios dev`.
 *
 * Vincoli e sicurezza:
 * - Non genera pacchetti di distribuzione in `dists/`.
 * - Usa esclusivamente `spawn` diretto con `shell: false` (eccetto `.cmd` su Windows)
 *   per evitare problemi di quoting sui percorsi con spazi.
 */

// ============================================================================
// 1. Importazioni & Costanti di Configurazione
// ============================================================================

import { spawn } from "node:child_process";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

/** Percorso assoluto della root del repository (`atlas/`). */
const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(SCRIPT_DIR, "..", "..");
const TAURI_CLI = path.join(ROOT_DIR, "frontend", "node_modules", "@tauri-apps", "cli", "tauri.js");
const IS_WIN = process.platform === "win32";
const NPM_BIN = IS_WIN ? "npm.cmd" : "npm";

/** Modalità di avvio ammesse dal launcher. */
const VALID_MODES = new Set(["tauri", "ui", "preview", "android", "ios"]);

// ============================================================================
// 2. Helper Parsing Argomenti & Esecuzione Processi
// ============================================================================

/**
 * Stampa la guida d'uso compatta in italiano e termina il processo.
 * @param {number} exitCode Codice di uscita (0 per `--help`, >0 per errori).
 */
function printHelp(exitCode = 0) {
  console.log(`
ATLAS — Launcher di Sviluppo Multipiattaforma

Uso:
  node scripts/start/dev.mjs [--mode <modalità>] [argomenti extra...]

Modalità disponibili:
  tauri    Avvia l'app nativa desktop Tauri 2 con HMR (predefinita)
  ui       Avvia solo Vite HMR in browser su http://localhost:5173
  preview  Compila frontend/dist e avvia vite preview
  android  Avvia Tauri 2 su dispositivo/emulatore Android
  ios      Avvia Tauri 2 su simulatore/dispositivo iOS (solo macOS)

Esempi:
  node scripts/start/dev.mjs
  node scripts/start/dev.mjs --mode ui
  node scripts/start/dev.mjs --mode preview
`);
  process.exit(exitCode);
}

/**
 * Estrae la modalità (`--mode <valore>` o primo argomento posizionale) e
 * raccoglie eventuali argomenti extra da inoltrare al comando sottostante.
 * @param {string[]} argv Argomenti passati dopo il nome dello script.
 * @returns {{ mode: string, extraArgs: string[] }} Coppia modalità + extra.
 */
function parseArgs(argv) {
  let mode = "tauri";
  const extraArgs = [];

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      printHelp(0);
    }
    if (arg === "--mode" && i + 1 < argv.length) {
      mode = argv[i + 1].trim().toLowerCase();
      i += 1;
      continue;
    }
    if (arg.startsWith("--mode=")) {
      mode = arg.slice("--mode=".length).trim().toLowerCase();
      continue;
    }
    // Consente anche la sintassi breve `node scripts/start/dev.mjs ui`
    if (i === 0 && VALID_MODES.has(arg.trim().toLowerCase())) {
      mode = arg.trim().toLowerCase();
      continue;
    }
    extraArgs.push(arg);
  }

  return { mode, extraArgs };
}

/**
 * Avvia un sottoprocesso ereditando `stdio` interattivo e propaga il codice
 * di uscita o il segnale di terminazione verso il processo padre.
 * @param {string} command Eseguibile da lanciare (`node`, `npm`/`npm.cmd`).
 * @param {string[]} args Elenco degli argomenti del comando.
 * @param {NodeJS.ProcessEnv} [envOverride] Variabili ambiente opzionali.
 * @returns {Promise<number>} Codice di uscita del processo figlio.
 */
function runInteractive(command, args, envOverride = {}) {
  return new Promise((resolve) => {
    const useCmd = IS_WIN && command.endsWith(".cmd");
    const finalBin = useCmd ? process.env.ComSpec || "cmd.exe" : command;
    const finalArgs = useCmd ? ["/d", "/s", "/c", command, ...args] : args;
    const child = spawn(finalBin, finalArgs, {
      cwd: ROOT_DIR,
      stdio: "inherit",
      // Evita il warning DEP0190 di Node 22+/26 passando `cmd.exe /d /s /c` esplicito.
      shell: false,
      env: { ...process.env, ...envOverride },
    });

    child.on("error", (err) => {
      console.error(`[ATLAS] Errore avvio '${command}': ${err.message}`);
      resolve(1);
    });
    child.on("close", (code, signal) => {
      if (signal) {
        console.log(`[ATLAS] Processo terminato dal segnale ${signal}.`);
        resolve(0);
        return;
      }
      resolve(code ?? 1);
    });
  });
}

// ============================================================================
// 3. Logica Principale & Bootstrap
// ============================================================================

async function main() {
  const { mode, extraArgs } = parseArgs(process.argv.slice(2));

  if (!VALID_MODES.has(mode)) {
    console.error(`[ATLAS] Modalità non valida: '${mode}'.`);
    printHelp(1);
  }

  if (mode === "ios" && process.platform !== "darwin") {
    console.error("[ATLAS] La modalità 'ios' richiede macOS con Xcode installato.");
    process.exit(1);
  }

  console.log(`[ATLAS] Avvio ambiente di sviluppo (modalità: ${mode})...`);

  let exitCode = 0;
  if (mode === "ui") {
    exitCode = await runInteractive(NPM_BIN, ["--prefix", "frontend", "run", "dev", "--", ...extraArgs]);
  } else if (mode === "preview") {
    const buildCode = await runInteractive(NPM_BIN, ["run", "build:ui:tauri"]);
    if (buildCode !== 0) {
      process.exit(buildCode);
    }
    exitCode = await runInteractive(
      NPM_BIN,
      ["--prefix", "frontend", "run", "preview", "--", ...extraArgs],
      { ATLAS_E2E_PREVIEW: "1" },
    );
  } else if (mode === "android") {
    exitCode = await runInteractive(process.execPath, [TAURI_CLI, "android", "dev", ...extraArgs]);
  } else if (mode === "ios") {
    exitCode = await runInteractive(process.execPath, [TAURI_CLI, "ios", "dev", ...extraArgs]);
  } else {
    exitCode = await runInteractive(process.execPath, [TAURI_CLI, "dev", ...extraArgs]);
  }

  process.exit(exitCode);
}

void main();
