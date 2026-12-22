/**
 * ATLAS HUD Frontend - Configurazione Vite + React 19
 *
 * Ruolo del modulo:
 * Configura dev server, plugin personalizzato per gli asset statici/PWA e build di
 * produzione in `./dist` condivisa da tutte le shell Tauri 2 (Desktop, Android/Fire TV,
 * iOS) e da Amazon Vega OS.
 *
 * Architettura & flusso:
 * - In sviluppo (`vite dev` su porta 5173):
 *   - il plugin `serveLocalStaticAssets()` espone `/favicon.ico`, `/manifest.json`,
 *     `/sw.js` e `/static/*` leggendoli direttamente dalla cartella `../static/`;
 *   - `/api/*` viene inoltrato via proxy al Web Bridge locale (`127.0.0.1:47821` o
 *     `ATLAS_WEB_BRIDGE_URL`), salvo quando `ATLAS_E2E_PREVIEW=1`.
 * - In build (`vite build`):
 *   - `base: "./"` assicura percorsi relativi compatibili con WebView Tauri e file bundle;
 *   - `manualChunks` separa React e SDK Tauri in chunk vendor stabili per caching migliore;
 *   - `closeBundle()` copia gli asset PWA e la favicon dentro `frontend/dist/`.
 * - In preview (`vite preview`): `proxy: {}` garantisce l'isolamento della suite Playwright E2E.
 *
 * Dipendenze: `node:fs`, `node:path`, `node:url`, `vite`, `@vitejs/plugin-react`.
 * Vincoli di sicurezza:
 * - Il middleware statico valida ogni percorso risolto contro `STATIC_ROOT` per bloccare
 *   tentativi di directory traversal (`../`) restituendo HTTP `403 Forbidden`.
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

// ============================================================================
// 1. Plugin Asset Statici & Guard Proxy Tauri Dev
// ============================================================================

/** Percorso assoluto della directory `frontend/` compatibile con ESM (`import.meta.url`). */
const FRONTEND_DIR = path.dirname(fileURLToPath(import.meta.url));
/** Cartella sorgente condivisa contenente manifest PWA, service worker e icone. */
const STATIC_ROOT = path.resolve(FRONTEND_DIR, "../static");
/** Icona applicativa Windows/Web usata anche come `/favicon.ico`. */
const TAURI_ICO_PATH = path.resolve(FRONTEND_DIR, "../src-tauri/icons/icon.ico");
/** Cartella di output della build di produzione Vite. */
const DIST_ROOT = path.resolve(FRONTEND_DIR, "dist");

/** Mappa estensione -> header `Content-Type` per il middleware statico in modalità dev. */
const MIME_TYPES: Record<string, string> = {
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".json": "application/manifest+json; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".webp": "image/webp",
  ".woff2": "font/woff2",
};

/**
 * Plugin Vite locale per servire e copiare gli asset statici/PWA di ATLAS.
 *
 * - Hook `configureServer`: intercetta `/favicon.ico`, `/manifest.json`, `/sw.js` e `/static/*`
 *   in modalità dev applicando protezione anti-path-traversal.
 * - Hook `closeBundle`: al termine della build copia gli stessi asset essenziali in
 *   `frontend/dist/` affinché Web Bridge HTTP e `vite preview` rispecchino `vite dev`.
 *
 * @returns Oggetto `Plugin` Vite pronto per l'inserimento in `plugins`.
 */
function serveLocalStaticAssets(): Plugin {
  return {
    name: "atlas-local-static-assets",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        // Ignora l'eventuale query string prima di instradare il percorso file.
        const rawPath = (req.url || "/").split("?")[0];

        // Gestione dedicata della favicon direttamente dalle risorse Tauri.
        if (rawPath === "/favicon.ico") {
          if (fs.existsSync(TAURI_ICO_PATH) && !fs.statSync(TAURI_ICO_PATH).isDirectory()) {
            res.statusCode = 200;
            res.setHeader("Content-Type", "image/x-icon");
            fs.createReadStream(TAURI_ICO_PATH).pipe(res);
            return;
          }
          next();
          return;
        }

        // Mappa solo le rotte statiche esplicitamente ammesse verso file relativi a `STATIC_ROOT`.
        let targetRel: string | null = null;
        if (rawPath === "/manifest.json") {
          targetRel = "manifest.json";
        } else if (rawPath === "/sw.js") {
          targetRel = "sw.js";
        } else if (rawPath.startsWith("/static/")) {
          targetRel = rawPath.slice("/static/".length);
        }

        if (!targetRel) {
          next();
          return;
        }

        // Decodifica percent-encoding in `try/catch` per non crashare su URL malformati.
        let decodedRel = "";
        try {
          decodedRel = decodeURIComponent(targetRel);
        } catch {
          next();
          return;
        }

        // Guardia anti-path-traversal: il percorso canonico deve restare dentro `STATIC_ROOT`.
        const resolved = path.resolve(STATIC_ROOT, decodedRel);
        if (
          resolved !== STATIC_ROOT &&
          !resolved.startsWith(STATIC_ROOT + path.sep)
        ) {
          res.statusCode = 403;
          res.end("Forbidden");
          return;
        }

        if (!fs.existsSync(resolved) || fs.statSync(resolved).isDirectory()) {
          next();
          return;
        }

        const ext = path.extname(resolved).toLowerCase();
        res.statusCode = 200;
        res.setHeader(
          "Content-Type",
          MIME_TYPES[ext] || "application/octet-stream",
        );
        fs.createReadStream(resolved).pipe(res);
      });
    },
    closeBundle() {
      // Copia favicon, icone e file PWA in `dist/` per allineare produzione e Bridge HTTP a Vite dev.
      if (!fs.existsSync(DIST_ROOT)) {
        return;
      }
      const distStatic = path.join(DIST_ROOT, "static");
      fs.mkdirSync(distStatic, { recursive: true });

      const copies: Array<[string, string]> = [
        [path.join(STATIC_ROOT, "manifest.json"), path.join(DIST_ROOT, "manifest.json")],
        [path.join(STATIC_ROOT, "sw.js"), path.join(DIST_ROOT, "sw.js")],
        [path.join(STATIC_ROOT, "icon.svg"), path.join(distStatic, "icon.svg")],
        [path.join(STATIC_ROOT, "icon-192.png"), path.join(distStatic, "icon-192.png")],
        [path.join(STATIC_ROOT, "icon-512.png"), path.join(distStatic, "icon-512.png")],
        [TAURI_ICO_PATH, path.join(DIST_ROOT, "favicon.ico")],
      ];

      for (const [src, dst] of copies) {
        if (fs.existsSync(src) && !fs.statSync(src).isDirectory()) {
          fs.copyFileSync(src, dst);
        }
      }
    },
  };
}

// ============================================================================
// 2. Configurazione Principale Vite
// ============================================================================

/**
 * Configurazione esportata per Vite dev/build/preview.
 * Legge `ATLAS_E2E_PREVIEW` e `ATLAS_WEB_BRIDGE_URL` dall'ambiente di esecuzione.
 */
export default defineConfig(() => {
  // Disattiva il proxy verso il Web Bridge reale durante la suite E2E isolata.
  const disableApiProxy = process.env.ATLAS_E2E_PREVIEW === "1";

  return {
    plugins: [react(), serveLocalStaticAssets()],
    // Percorsi relativi obbligatori per compatibilità con schemi interni Tauri/WebView.
    base: "./",
    build: {
      outDir: "dist",
      emptyOutDir: true,
      sourcemap: false,
      rollupOptions: {
        output: {
          // Suddivide le librerie stabili in chunk separati per migliorare cache e caricamento iniziale.
          manualChunks(id) {
            if (
              id.includes("node_modules/react/") ||
              id.includes("node_modules/react-dom/") ||
              id.includes("node_modules/scheduler/")
            ) {
              return "react-vendor";
            }
            if (id.includes("node_modules/@tauri-apps/")) {
              return "tauri-vendor";
            }
            return undefined;
          },
        },
      },
    },
    preview: {
      // Isola `vite preview` (usato da Playwright E2E) dal Web Bridge locale attivo.
      proxy: {},
    },
    server: {
      // Porta fissa attesa da `tauri dev` (`devUrl` in `tauri.conf.json`).
      port: 5173,
      strictPort: true,
      proxy: disableApiProxy
        ? undefined
        : {
            "/api": {
              target: process.env.ATLAS_WEB_BRIDGE_URL || "http://127.0.0.1:47821",
              changeOrigin: false,
            },
          },
      fs: {
        // Consente l'import degli asset CSS condivisi dalla directory genitore (`../static/style.css`).
        allow: [".."],
      },
    },
  };
});
