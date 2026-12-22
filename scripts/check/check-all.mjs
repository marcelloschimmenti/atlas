#!/usr/bin/env node
/**
 * ATLAS — Runner Unificato Verifiche & Test (`scripts/check/check-all.mjs`)
 *
 * Ruolo del file:
 * - Esegue in modo identico su Windows, Linux e macOS le verifiche locali di
 *   qualità e regressione di ATLAS prima di un commit o di una release.
 *
 * Flag disponibili:
 * - `--all`      (default): esegue frontend + rust + e2e
 * - `--frontend` : solo TypeScript lint, build UI Tauri e dry-run Android/iOS
 * - `--rust`     : solo `cargo clippy`, check `embedded-slm` e `cargo test`
 * - `--e2e`      : solo suite Playwright E2E (assume/genera `frontend/dist/`)
 * - `--skip-slm` : salta il check della feature opzionale `embedded-slm`
 * - `--install`  : esegue `npm --prefix frontend ci` prima dei check
 */

// ============================================================================
// 1. Importazioni & Costanti
// ============================================================================

import { spawn } from "node:child_process";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(SCRIPT_DIR, "..", "..");
const IS_WIN = process.platform === "win32";
const NPM_BIN = IS_WIN ? "npm.cmd" : "npm";

// ============================================================================
// 2. Parsing Argomenti & Esecuzione Step
// ============================================================================

/**
 * Stampa la guida rapida ed esce con il codice indicato.
 * @param {number} code Codice di uscita.
 */
function printHelp(code = 0) {
  console.log(`
ATLAS — Runner Verifiche Multipiattaforma

Uso:
  node scripts/check/check-all.mjs [--all|--frontend|--rust|--e2e] [--install] [--skip-slm]

Opzioni:
  --all       Esegue frontend, Rust ed E2E (predefinito se non si specifica altro)
  --frontend  Solo lint TypeScript, build UI Tauri e dry-run Android/iOS
  --rust      Solo clippy strict, feature embedded-slm e cargo test --workspace
  --e2e       Solo Playwright E2E (Desktop + Mobile Chromium)
  --install   Esegue anche \`npm --prefix frontend ci\`
  --skip-slm  Salta \`cargo check --features embedded-slm\`
`);
  process.exit(code);
}

/**
 * Esegue un comando mostrando un'intestazione chiara e fallendo rapidamente
 * qualora il codice di uscita sia diverso da `0`.
 * @param {string} label Titolo leggibile dello step.
 * @param {string} command Eseguibile da avviare.
 * @param {string[]} args Argomenti da passare.
 * @returns {Promise<number>} Codice di uscita.
 */
function runStep(label, command, args) {
  console.log(`\n[ATLAS] === ${label} ===`);
  return new Promise((resolve) => {
    const useCmd = IS_WIN && command.endsWith(".cmd");
    const finalBin = useCmd ? process.env.ComSpec || "cmd.exe" : command;
    const finalArgs = useCmd ? ["/d", "/s", "/c", command, ...args] : args;
    const child = spawn(finalBin, finalArgs, {
      cwd: ROOT_DIR,
      stdio: "inherit",
      shell: false,
    });
    child.on("error", (err) => {
      console.error(`[ATLAS] Errore avvio '${command}': ${err.message}`);
      resolve(1);
    });
    child.on("close", (code) => resolve(code ?? 1));
  });
}

// ============================================================================
// 3. Logica Principale
// ============================================================================

async function main() {
  const args = new Set(process.argv.slice(2));
  if (args.has("--help") || args.has("-h")) {
    printHelp(0);
  }

  const explicitSelection = args.has("--frontend") || args.has("--rust") || args.has("--e2e");
  const runAll = args.has("--all") || !explicitSelection;
  const runFrontend = runAll || args.has("--frontend");
  const runRust = runAll || args.has("--rust");
  const runE2e = runAll || args.has("--e2e");
  const doInstall = args.has("--install");
  const skipSlm = args.has("--skip-slm");

  /** Sequenza ordinata di verifiche da eseguire. */
  const steps = [];

  if (doInstall) {
    steps.push(["Installazione dipendenze frontend", NPM_BIN, ["--prefix", "frontend", "ci", "--no-audit", "--no-fund"]]);
  }

  if (runFrontend) {
    steps.push(["Lint TypeScript", NPM_BIN, ["run", "lint"]]);
    steps.push(["Build UI Tauri", NPM_BIN, ["run", "build:ui:tauri"]]);
    steps.push([
      "Dry-run Android / Fire TV / Auto",
      process.execPath,
      [path.join("src-tauri", "android-firetv", "patch-android-manifest.mjs"), "--check"],
    ]);
    steps.push([
      "Dry-run iOS SLM Bridge",
      process.execPath,
      [path.join("src-tauri", "ios-assistant", "patch-ios-project.mjs"), "--check"],
    ]);
  }

  if (runRust) {
    steps.push([
      "Cargo Clippy (strict -D warnings)",
      "cargo",
      ["clippy", "--manifest-path", "src-tauri/Cargo.toml", "--all-targets", "--", "-D", "warnings"],
    ]);
    if (!skipSlm) {
      steps.push([
        "Check feature embedded-slm",
        "cargo",
        ["check", "--manifest-path", "src-tauri/Cargo.toml", "-p", "atlas-core", "--features", "embedded-slm"],
      ]);
    }
    steps.push([
      "Unit Test Workspace Rust",
      "cargo",
      ["test", "--manifest-path", "src-tauri/Cargo.toml", "--workspace"],
    ]);
  }

  if (runE2e) {
    // Se il frontend non è stato appena compilato, lo generiamo prima di Playwright.
    if (!runFrontend) {
      steps.push(["Build UI Tauri per E2E", NPM_BIN, ["run", "build:ui:tauri"]]);
    }
    steps.push(["Playwright E2E (Desktop + Mobile)", NPM_BIN, ["run", "test:e2e"]]);
  }

  const startedAt = Date.now();
  for (const [label, command, cmdArgs] of steps) {
    const code = await runStep(label, command, cmdArgs);
    if (code !== 0) {
      console.error(`\n[ATLAS] Verifica fallita allo step: ${label} (exit ${code}).`);
      process.exit(code);
    }
  }

  const elapsedSec = ((Date.now() - startedAt) / 1000).toFixed(1);
  console.log(`\n[ATLAS] Tutte le verifiche selezionate sono riuscite (${elapsedSec}s).`);
}

void main();
