#!/usr/bin/env node
/**
 * ATLAS iOS — Script Idempotente Copia Bridge Swift SLM (`AtlasIosSlmBridge.swift`)
 *
 * Ruolo del file:
 *   Allinea in modo automatico e idempotente il progetto Xcode generato da
 *   Tauri 2 in `src-tauri/gen/apple`, copiando il modulo nativo
 *   `AtlasIosSlmBridge.swift` (bridge verso Apple Foundation Models / SLM
 *   on-device su iOS 26+) nella cartella sorgenti corretta del target Xcode.
 *
 * Architettura e flusso operativo:
 *   1. Risolve la root del repository in modo multipiattaforma (compatibile
 *      con Windows `file:///C:/...` e POSIX `file:///...`).
 *   2. Verifica l'esistenza fisica di `AtlasIosSlmBridge.swift` e controlla
 *      la presenza dei simboli contrattuali essenziali attesi dal runtime
 *      Tauri/JS (`AtlasIosSlmBridge`, `getOnDeviceLlmStatus`,
 *      `generateOnDeviceLlm`, `FoundationModels`).
 *   3. Se invocato con `--check`, termina subito con esito positivo dopo la
 *      validazione senza toccare il disco (modalita' dry-run per CI).
 *   4. In modalita' reale, individua la cartella `Sources/...` del progetto
 *      Xcode generato e sovrascrive in modo pulito il file di destinazione.
 *
 * Uso:
 *   node src-tauri/ios-assistant/patch-ios-project.mjs         # Applica patch reale
 *   node src-tauri/ios-assistant/patch-ios-project.mjs --check # Verifica dry-run CI
 *
 * Dipendenze:
 *   - Moduli standard Node.js (`node:fs`, `node:path`).
 *   - File sorgente `src-tauri/ios-assistant/AtlasIosSlmBridge.swift`.
 *
 * Vincoli di piattaforma:
 *   - Mantenere line ending `LF` (`\n`) come richiesto da `AGENTS.md`.
 *   - Lo script e' sicuro anche su macchine Windows/Linux prive di Xcode:
 *     se `src-tauri/gen/apple` non esiste, esce con codice 0 informativo.
 */

import fs from "node:fs";
import path from "node:path";

// ============================================================================
// 1. Percorsi Sorgente & Destinazione Xcode
// ============================================================================

/**
 * Calcola la radice del repository risalendo due livelli da `src-tauri/ios-assistant`.
 * La regex `replace(/^\/([A-Za-z]:)/, "$1")` normalizza il pathname generato da
 * `new URL(import.meta.url).pathname` su Windows (rimuovendo lo slash iniziale
 * prima della lettera di unita', es. `/C:/...` -> `C:/...`).
 */
const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "..", "..");

/** Percorso del file sorgente versionato del bridge SLM nativo iOS. */
const swiftSrcPath = path.join(repoRoot, "src-tauri", "ios-assistant", "AtlasIosSlmBridge.swift");

/** Directory generata da `tauri ios init` (assente su runner non-macOS o pre-init). */
const appleGenDir = path.join(repoRoot, "src-tauri", "gen", "apple");

/** Flag CLI `--check`: attiva la verifica dry-run di integrita' senza scritture su disco. */
const isCheckOnly = process.argv.includes("--check");

// ============================================================================
// 2. Validazione & Patch Progetto iOS
// ============================================================================

// Guardia 1: il sorgente Swift deve sempre esistere nel repository prima di procedere.
if (!fs.existsSync(swiftSrcPath)) {
  console.error(`ERRORE: File mancante ${swiftSrcPath}`);
  process.exit(1);
}

// Guardia 2: verifica statica dei simboli pubblici e dell'import `FoundationModels`
// per intercettare subito refusi, rimozioni accidentali o merge rotti lato bridge SLM.
const swiftContent = fs.readFileSync(swiftSrcPath, "utf8");
for (const marker of ["AtlasIosSlmBridge", "getOnDeviceLlmStatus", "generateOnDeviceLlm", "FoundationModels"]) {
  if (!swiftContent.includes(marker)) {
    console.error(`ERRORE: Simbolo atteso mancante in AtlasIosSlmBridge.swift: ${marker}`);
    process.exit(1);
  }
}

// Uscita anticipata in modalita' CI `--check`: non richiede `src-tauri/gen/apple`
// e garantisce che lo script sia privo di effetti collaterali sul filesystem.
if (isCheckOnly) {
  console.log("PATCH_IOS_PROJECT_CHECK_OK");
  process.exit(0);
}

// Tolleranza multipiattaforma: se il progetto Xcode non e' ancora stato generato
// (tipico su ambienti locali Windows/Linux), esce senza errore.
if (!fs.existsSync(appleGenDir)) {
  console.log("INFO: src-tauri/gen/apple non presente localmente; nessuna patch da applicare.");
  process.exit(0);
}

// Individua la directory sorgenti del target Xcode rispettando le varianti di
// capitalizzazione prodotte dalle diverse versioni della CLI Tauri (`ATLAS`, `atlas`
// oppure `Sources` radice come fallback).
const sourcesDirCandidates = [
  path.join(appleGenDir, "Sources", "ATLAS"),
  path.join(appleGenDir, "Sources", "atlas"),
  path.join(appleGenDir, "Sources"),
];

// Se nessuna directory candidata esiste ancora, crea `Sources` e scrive in modo
// idempotente la copia aggiornata di `AtlasIosSlmBridge.swift`.
const targetDir = sourcesDirCandidates.find((d) => fs.existsSync(d)) || path.join(appleGenDir, "Sources");
fs.mkdirSync(targetDir, { recursive: true });
const destSwift = path.join(targetDir, "AtlasIosSlmBridge.swift");
fs.writeFileSync(destSwift, swiftContent, "utf8");
console.log(`PATCH_IOS_PROJECT_APPLIED: ${destSwift}`);
