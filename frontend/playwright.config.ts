/**
 * ATLAS HUD Frontend - Configurazione Playwright End-to-End (Fase 19)
 *
 * Ruolo del modulo:
 * Configura la suite di test browser end-to-end (E2E) eseguita su Chromium sia in
 * formato Desktop (`1280x800`) sia in formato Mobile (`390x844`, profilo Pixel 7).
 *
 * Architettura & flusso:
 * - Avvia automaticamente `vite preview` sul bundle già compilato in `frontend/dist/`
 *   legandolo a `127.0.0.1:4173` con `--strictPort`.
 * - Imposta `ATLAS_E2E_PREVIEW=1` per disabilitare ogni proxy verso eventuali istanze
 *   locali di ATLAS in esecuzione sulla macchina, forzando l'uso deterministico di
 *   `BrowserPreviewTransport`.
 * - Salva le tracce (`trace: "retain-on-failure"`) solo per i test falliti così da
 *   agevolare il debug in CI senza appesantire le esecuzioni verdi.
 *
 * Dipendenze: `node:path`, `node:url`, `@playwright/test`.
 * Vincoli: eseguire prima `npm run build` se si desidera testare modifiche recenti al frontend.
 */

import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, devices } from "@playwright/test";

/** Directory radice `frontend/` usata come `cwd` per lanciare `vite preview`. */
const FRONTEND_DIR = path.dirname(fileURLToPath(import.meta.url));

// ============================================================================
// 1. Configurazione Esecuzione & WebServer Locale
// ============================================================================

/**
 * Configurazione principale del runner Playwright per ATLAS.
 * Usa `workers: 1` e `fullyParallel: false` per mantenere stabilità deterministica
 * e limitare il carico CPU/RAM in CI.
 */
export default defineConfig({
  testDir: "./e2e",
  fullyParallel: false,
  // Blocca in CI eventuali `.only` dimenticati nei file di spec.
  forbidOnly: Boolean(process.env.CI),
  // In CI concede 1 retry per assorbire eventuali micro-ritardi di rendering browser.
  retries: process.env.CI ? 1 : 0,
  workers: 1,
  reporter: "list",
  use: {
    baseURL: "http://127.0.0.1:4173",
    trace: "retain-on-failure",
  },
  projects: [
    {
      name: "desktop-chromium",
      use: { ...devices["Desktop Chrome"], viewport: { width: 1280, height: 800 } },
    },
    {
      name: "mobile-chromium",
      use: { ...devices["Pixel 7"], viewport: { width: 390, height: 844 } },
    },
  ],
  webServer: {
    // Invoca direttamente il binario Node di Vite per compatibilità uniforme Windows/Linux/macOS.
    command: "node node_modules/vite/bin/vite.js preview --host 127.0.0.1 --port 4173 --strictPort",
    cwd: FRONTEND_DIR,
    url: "http://127.0.0.1:4173",
    // In locale riusa un server preview già acceso; in CI avvia sempre un'istanza pulita.
    reuseExistingServer: !process.env.CI,
    timeout: 60_000,
    env: {
      ...process.env,
      // Forza l'isolamento su `BrowserPreviewTransport` anche con ATLAS avviato in locale.
      ATLAS_E2E_PREVIEW: "1",
    },
  },
});
