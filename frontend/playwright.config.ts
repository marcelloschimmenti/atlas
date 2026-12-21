/**
 * ATLAS HUD Frontend - Configurazione Playwright End-to-End (Fase 19)
 *
 * Avvia automaticamente `vite preview` sul bundle compilato in `dist/` ed esegue
 * i test E2E su Chromium Desktop e Mobile usando `BrowserPreviewTransport`.
 */

import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, devices } from "@playwright/test";

const FRONTEND_DIR = path.dirname(fileURLToPath(import.meta.url));

// ============================================================================
// 1. Configurazione Esecuzione & WebServer Locale
// ============================================================================

export default defineConfig({
  testDir: "./e2e",
  fullyParallel: false,
  forbidOnly: Boolean(process.env.CI),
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
    command: "node node_modules/vite/bin/vite.js preview --host 127.0.0.1 --port 4173 --strictPort",
    cwd: FRONTEND_DIR,
    url: "http://127.0.0.1:4173",
    reuseExistingServer: !process.env.CI,
    timeout: 60_000,
    env: {
      ...process.env,
      // Forza l'isolamento su `BrowserPreviewTransport` anche con ATLAS avviato in locale
      ATLAS_E2E_PREVIEW: "1",
    },
  },
});
