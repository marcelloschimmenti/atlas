#!/usr/bin/env node
/**
 * ATLAS — Diagnostica Ambiente di Sviluppo (`scripts/maintenance/doctor.mjs`)
 *
 * Ruolo del file:
 * - Controlla rapidamente su Windows, Linux e macOS se tutti gli strumenti
 *   necessari e opzionali per sviluppare, verificare e testare ATLAS sono
 *   installati e raggiungibili nel `PATH`.
 *
 * Strumenti controllati:
 * - Obbligatori: `node`, `npm`, `git`, `rustc`, `cargo`
 * - Consigliati/Opzionali: `gh`, `actionlint`, `adb`, `ollama` (più probe `:11434`),
 *   `xcodebuild` (solo macOS), `java` (per build Android locali).
 */

// ============================================================================
// 1. Importazioni & Utility Probe
// ============================================================================

import { spawnSync } from "node:child_process";
import process from "node:process";

const IS_WIN = process.platform === "win32";

/**
 * Esegue un comando di versione silenzioso e restituisce la prima riga utile.
 * @param {string} bin Nome o percorso del binario da verificare.
 * @param {string[]} args Argomenti tipici (`--version`, `-V`, `version`).
 * @returns {{ ok: boolean, info: string }} Esito e versione rilevata.
 */
function probeCommand(bin, args) {
  const useCmd = IS_WIN && (bin.endsWith(".cmd") || bin === "npm");
  const finalBin = useCmd ? process.env.ComSpec || "cmd.exe" : bin;
  const finalArgs = useCmd ? ["/d", "/s", "/c", bin, ...args] : args;
  const res = spawnSync(finalBin, finalArgs, {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    shell: false,
    timeout: 6000,
  });
  if (res.error || res.status !== 0) {
    return { ok: false, info: "non trovato" };
  }
  const combined = `${res.stdout || ""}\n${res.stderr || ""}`.trim();
  const firstLine = combined.split(/\r?\n/).find((l) => l.trim().length > 0) || "presente";
  return { ok: true, info: firstLine.trim().slice(0, 90) };
}

/**
 * Verifica in modo non bloccante se il server locale Ollama risponde su `:11434`.
 * @returns {Promise<string>} Descrizione stato.
 */
async function probeOllamaHttp() {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 1500);
  try {
    const resp = await fetch("http://127.0.0.1:11434/api/tags", {
      signal: controller.signal,
    });
    if (!resp.ok) return `HTTP ${resp.status}`;
    const data = await resp.json();
    const count = Array.isArray(data?.models) ? data.models.length : 0;
    return `attivo (${count} modelli)`;
  } catch {
    return "non attivo su 127.0.0.1:11434";
  } finally {
    clearTimeout(timer);
  }
}

// ============================================================================
// 2. Esecuzione Diagnostica Completa
// ============================================================================

async function main() {
  console.log(`\nATLAS — Diagnostica Ambiente (${process.platform} / ${process.arch})`);
  console.log("=".repeat(64));

  const requiredChecks = [
    ["Node.js", "node", ["-v"]],
    ["npm", IS_WIN ? "npm.cmd" : "npm", ["-v"]],
    ["Git", "git", ["--version"]],
    ["Rust (rustc)", "rustc", ["--version"]],
    ["Cargo", "cargo", ["--version"]],
  ];

  const optionalChecks = [
    ["GitHub CLI (gh)", "gh", ["--version"]],
    ["actionlint", "actionlint", ["-version"]],
    ["Android ADB", "adb", ["version"]],
    ["Java (JDK)", "java", ["-version"]],
    ["Ollama CLI", "ollama", ["--version"]],
  ];
  if (process.platform === "darwin") {
    optionalChecks.push(["Xcode (xcodebuild)", "xcodebuild", ["-version"]]);
  }

  let missingRequired = 0;
  console.log("\nStrumenti principali:");
  for (const [label, bin, args] of requiredChecks) {
    const res = probeCommand(bin, args);
    if (!res.ok) missingRequired += 1;
    const mark = res.ok ? "[OK]" : "[MANCA]";
    console.log(`  ${mark.padEnd(8)} ${label.padEnd(20)} ${res.info}`);
  }

  console.log("\nStrumenti opzionali / piattaforma:");
  for (const [label, bin, args] of optionalChecks) {
    const res = probeCommand(bin, args);
    const mark = res.ok ? "[OK]" : "[OPT]";
    console.log(`  ${mark.padEnd(8)} ${label.padEnd(20)} ${res.info}`);
  }

  const ollamaStatus = await probeOllamaHttp();
  console.log(`  [INFO]   ${"Ollama API".padEnd(20)} ${ollamaStatus}`);
  console.log("");

  if (missingRequired > 0) {
    console.error(`[ATLAS] Attenzione: mancano ${missingRequired} strumenti principali.`);
    process.exit(1);
  }
  console.log("[ATLAS] Ambiente pronto per lo sviluppo.");
}

void main();
