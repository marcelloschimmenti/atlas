#!/usr/bin/env node
/**
 * ATLAS — Aggiornamento Versione SemVer (`scripts/release/set-version.mjs`)
 *
 * Ruolo del file:
 * - Aggiorna in modo sicuro e deterministico la versione SemVer nei manifest
 *   del progetto, sostituendo gli one-liner inline duplicati nei workflow CI.
 *
 * Modalità d'uso:
 * - `--tauri-only` (usata in CI): aggiorna il solo `src-tauri/tauri.conf.json`.
 * - `--all` (usata in locale al rilascio): aggiorna `package.json`,
 *   `frontend/package.json`, `frontend/package-lock.json`, `src-tauri/tauri.conf.json`,
 *   `src-tauri/Cargo.toml`, `atlas-core/Cargo.toml`, `atlas-ffi/Cargo.toml`,
 *   `src-tauri/Cargo.lock`, `integrations/vega-os/manifest.toml` e il default
 *   di `.github/workflows/release.yml`.
 * - `--github-output`: se impostato e `GITHUB_OUTPUT` è valorizzato, scrive
 *   `version=<X.Y.Z>` per gli step successivi di GitHub Actions.
 */

// ============================================================================
// 1. Importazioni & Validazione SemVer
// ============================================================================

import fs from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(SCRIPT_DIR, "..", "..");
const SEMVER_RE = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;

// ============================================================================
// 2. Helper Aggiornamento File JSON / TOML / YAML
// ============================================================================

/**
 * Stampa la guida rapida ed esce.
 * @param {number} code Codice di uscita.
 */
function printHelp(code = 0) {
  console.log(`
ATLAS — Gestione Versione SemVer

Uso:
  node scripts/release/set-version.mjs --version <X.Y.Z> [--tauri-only | --all] [--github-output]

Esempi:
  node scripts/release/set-version.mjs --version 6.0.0 --tauri-only --github-output
  node scripts/release/set-version.mjs --version 6.0.0 --all
`);
  process.exit(code);
}

/**
 * Aggiorna il campo top-level `version` in un file JSON mantenendo la
 * formattazione con indentazione a 2 spazi.
 * @param {string} relPath Percorso relativo dalla root del repo.
 * @param {string} version Versione SemVer senza prefisso `v`.
 */
function updateJsonVersion(relPath, version) {
  const abs = path.join(ROOT_DIR, relPath);
  const raw = fs.readFileSync(abs, "utf8");
  const eol = raw.includes("\r\n") ? "\r\n" : "\n";
  const parsed = JSON.parse(raw);
  parsed.version = version;
  // Nel lockfile npm v2/v3 aggiorna anche la voce root in `packages[""]`.
  if (parsed.packages && parsed.packages[""]) {
    parsed.packages[""].version = version;
  }
  const serialized = `${JSON.stringify(parsed, null, 2)}\n`.replace(/\n/g, eol);
  fs.writeFileSync(abs, serialized, "utf8");
  console.log(`[ATLAS] Aggiornato ${relPath} -> ${version}`);
}

/**
 * Sostituisce la prima riga `version = "..."` in un file TOML preservando i
 * line ending originali (`LF` o `CRLF`).
 * @param {string} relPath Percorso relativo.
 * @param {string} version Nuova versione SemVer.
 */
function updateTomlVersion(relPath, version) {
  const abs = path.join(ROOT_DIR, relPath);
  const raw = fs.readFileSync(abs, "utf8");
  const updated = raw.replace(/^version\s*=\s*"[^"]*"/m, `version = "${version}"`);
  if (updated === raw) {
    console.warn(`[ATLAS] Avviso: nessuna riga 'version =' aggiornata in ${relPath}`);
    return;
  }
  fs.writeFileSync(abs, updated, "utf8");
  console.log(`[ATLAS] Aggiornato ${relPath} -> ${version}`);
}

/**
 * Aggiorna i soli 3 pacchetti del workspace ATLAS dentro `src-tauri/Cargo.lock`.
 * @param {string} version Nuova versione SemVer.
 */
function updateCargoLock(version) {
  const relPath = "src-tauri/Cargo.lock";
  const abs = path.join(ROOT_DIR, relPath);
  let raw = fs.readFileSync(abs, "utf8");
  for (const pkg of ["atlas-core", "atlas-ffi", "atlas-tauri"]) {
    const re = new RegExp(`(name = "${pkg}"\\r?\\nversion = )"[^"]*"`);
    raw = raw.replace(re, `$1"${version}"`);
  }
  fs.writeFileSync(abs, raw, "utf8");
  console.log(`[ATLAS] Aggiornato ${relPath} (atlas-core/ffi/tauri) -> ${version}`);
}

/**
 * Aggiorna il valore di default del campo `inputs.version` in `release.yml`.
 * @param {string} version Nuova versione SemVer.
 */
function updateReleaseWorkflowDefault(version) {
  const relPath = ".github/workflows/release.yml";
  const abs = path.join(ROOT_DIR, relPath);
  const raw = fs.readFileSync(abs, "utf8");
  const updated = raw.replace(/(\bdefault:\s*")[^"]*(")/, `$1${version}$2`);
  fs.writeFileSync(abs, updated, "utf8");
  console.log(`[ATLAS] Aggiornato ${relPath} (default input) -> ${version}`);
}

// ============================================================================
// 3. Logica Principale
// ============================================================================

function main() {
  const argv = process.argv.slice(2);
  if (argv.includes("--help") || argv.includes("-h")) {
    printHelp(0);
  }

  let version = "";
  let updateAll = false;
  let writeGhOutput = false;

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--version" && i + 1 < argv.length) {
      version = argv[i + 1].trim().replace(/^v/, "");
      i += 1;
    } else if (arg.startsWith("--version=")) {
      version = arg.slice("--version=".length).trim().replace(/^v/, "");
    } else if (arg === "--all") {
      updateAll = true;
    } else if (arg === "--tauri-only") {
      updateAll = false;
    } else if (arg === "--github-output") {
      writeGhOutput = true;
    }
  }

  if (!version) {
    // Fallback automatico da tag GitHub Actions se non fornito esplicitamente.
    const refName = process.env.GITHUB_REF_NAME || "";
    if (refName.startsWith("v")) {
      version = refName.slice(1);
    }
  }

  if (!SEMVER_RE.test(version)) {
    console.error(`[ATLAS] Versione SemVer non valida: '${version}'.`);
    printHelp(1);
  }

  updateJsonVersion("src-tauri/tauri.conf.json", version);

  if (updateAll) {
    updateJsonVersion("package.json", version);
    updateJsonVersion("frontend/package.json", version);
    updateJsonVersion("frontend/package-lock.json", version);
    updateTomlVersion("src-tauri/Cargo.toml", version);
    updateTomlVersion("src-tauri/crates/atlas-core/Cargo.toml", version);
    updateTomlVersion("src-tauri/crates/atlas-ffi/Cargo.toml", version);
    updateTomlVersion("integrations/vega-os/manifest.toml", version);
    updateCargoLock(version);
    updateReleaseWorkflowDefault(version);
  }

  if (writeGhOutput && process.env.GITHUB_OUTPUT) {
    fs.appendFileSync(process.env.GITHUB_OUTPUT, `version=${version}\n`, "utf8");
  }
}

main();
