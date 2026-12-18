#!/usr/bin/env node
/**
 * ATLAS iOS — Script Idempotente Copia Bridge Swift SLM (`AtlasIosSlmBridge.swift`)
 *
 * Allinea il progetto Xcode generato in `src-tauri/gen/apple` includendo
 * `AtlasIosSlmBridge.swift` nel bundle sorgente e verificandone i simboli attesi.
 * In modalita' `--check` valida integrita' dello script e del modulo Swift senza scrivere.
 */

import fs from "node:fs";
import path from "node:path";

// ============================================================================
// 1. Percorsi Sorgente & Destinazione Xcode
// ============================================================================

const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "..", "..");
const swiftSrcPath = path.join(repoRoot, "src-tauri", "ios-assistant", "AtlasIosSlmBridge.swift");
const appleGenDir = path.join(repoRoot, "src-tauri", "gen", "apple");
const isCheckOnly = process.argv.includes("--check");

// ============================================================================
// 2. Validazione & Patch Progetto iOS
// ============================================================================

if (!fs.existsSync(swiftSrcPath)) {
  console.error(`ERRORE: File mancante ${swiftSrcPath}`);
  process.exit(1);
}

const swiftContent = fs.readFileSync(swiftSrcPath, "utf8");
for (const marker of ["AtlasIosSlmBridge", "getOnDeviceLlmStatus", "generateOnDeviceLlm", "FoundationModels"]) {
  if (!swiftContent.includes(marker)) {
    console.error(`ERRORE: Simbolo atteso mancante in AtlasIosSlmBridge.swift: ${marker}`);
    process.exit(1);
  }
}

if (isCheckOnly) {
  console.log("PATCH_IOS_PROJECT_CHECK_OK");
  process.exit(0);
}

if (!fs.existsSync(appleGenDir)) {
  console.log("INFO: src-tauri/gen/apple non presente localmente; nessuna patch da applicare.");
  process.exit(0);
}

const sourcesDirCandidates = [
  path.join(appleGenDir, "Sources", "ATLAS"),
  path.join(appleGenDir, "Sources", "atlas"),
  path.join(appleGenDir, "Sources"),
];

const targetDir = sourcesDirCandidates.find((d) => fs.existsSync(d)) || path.join(appleGenDir, "Sources");
fs.mkdirSync(targetDir, { recursive: true });
const destSwift = path.join(targetDir, "AtlasIosSlmBridge.swift");
fs.writeFileSync(destSwift, swiftContent, "utf8");
console.log(`PATCH_IOS_PROJECT_APPLIED: ${destSwift}`);
