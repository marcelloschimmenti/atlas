#!/usr/bin/env node
/**
 * ATLAS — Pulizia Sicura Artefatti & Cache Locali (`scripts/maintenance/clean.mjs`)
 *
 * Ruolo del file:
 * - Rimuove solo cartelle di build/cache rigenerabili senza toccare mai dati
 *   utente (`atlas.db`, `vault.enc`, `.atlas_device.key`), chiavi di firma o
 *   file sorgente del repository.
 *
 * Flag disponibili:
 * - `--dry-run` : mostra cosa verrebbe eliminato senza cancellare nulla
 * - `--target`  : include anche `src-tauri/target/` (molto pesante, forza ricompilazione Rust)
 * - `--deps`    : include anche `frontend/node_modules/`
 * - `--all`     : equivale a `--target --deps`
 */

// ============================================================================
// 1. Importazioni & Liste Cartelle Rigenerabili
// ============================================================================

import fs from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(SCRIPT_DIR, "..", "..");

/** Cartelle temporanee e di output sicure da rimuovere sempre. */
const BASE_TARGETS = [
  "frontend/dist",
  "frontend/test-results",
  "frontend/playwright-report",
  "dists",
  "build_ipa",
  "build_vega_tmp",
];

/** Cartelle opzionali pesanti (solo su richiesta esplicita). */
const RUST_TARGETS = ["src-tauri/target"];
const DEPS_TARGETS = ["frontend/node_modules"];

// ============================================================================
// 2. Helper Rimozione & Dimensione
// ============================================================================

/**
 * Stampa la guida rapida del comando di pulizia.
 * @param {number} code Codice di uscita.
 */
function printHelp(code = 0) {
  console.log(`
ATLAS — Pulizia Sicura Build e Cache Locali

Uso:
  node scripts/maintenance/clean.mjs [--dry-run] [--target] [--deps] [--all]

Opzioni:
  --dry-run  Simula l'operazione elencando solo i percorsi trovati
  --target   Include src-tauri/target/ (libera molti GB di cache Rust)
  --deps     Include frontend/node_modules/
  --all      Equivale a --target --deps
`);
  process.exit(code);
}

/**
 * Verifica che il percorso risolto rimanga strettamente dentro la root del
 * repository (`ROOT_DIR`) per impedire cancellazioni accidentali esterne.
 * @param {string} relPath Percorso relativo da eliminare.
 * @returns {string} Percorso assoluto validato.
 */
function resolveSafeTarget(relPath) {
  const abs = path.resolve(ROOT_DIR, relPath);
  const rootWithSep = ROOT_DIR.endsWith(path.sep) ? ROOT_DIR : `${ROOT_DIR}${path.sep}`;
  if (!abs.startsWith(rootWithSep)) {
    throw new Error(`Percorso fuori dal repository rifiutato: ${relPath}`);
  }
  return abs;
}

// ============================================================================
// 3. Logica Principale
// ============================================================================

function main() {
  const args = new Set(process.argv.slice(2));
  if (args.has("--help") || args.has("-h")) {
    printHelp(0);
  }

  const dryRun = args.has("--dry-run");
  const includeTarget = args.has("--target") || args.has("--all");
  const includeDeps = args.has("--deps") || args.has("--all");

  const targets = [...BASE_TARGETS];
  if (includeTarget) targets.push(...RUST_TARGETS);
  if (includeDeps) targets.push(...DEPS_TARGETS);

  let removedCount = 0;
  for (const rel of targets) {
    const abs = resolveSafeTarget(rel);
    if (!fs.existsSync(abs)) {
      continue;
    }
    if (dryRun) {
      console.log(`[dry-run] Rimuoverei: ${rel}`);
    } else {
      fs.rmSync(abs, { recursive: true, force: true });
      console.log(`[ATLAS] Rimosso: ${rel}`);
    }
    removedCount += 1;
  }

  if (removedCount === 0) {
    console.log("[ATLAS] Nulla da pulire: workspace già ordinato.");
  } else if (dryRun) {
    console.log(`[ATLAS] Dry-run completato (${removedCount} percorsi individuati).`);
  } else {
    console.log(`[ATLAS] Pulizia completata (${removedCount} percorsi rimossi).`);
  }
}

main();
