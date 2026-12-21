// ============================================================================
// ATLAS HUD Frontend - Configurazione Vite + React 19
// Compila il bundle di produzione in ./dist per tutte le shell Tauri 2 e Vega OS.
// ============================================================================

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

// ============================================================================
// 1. Plugin Asset Statici & Guard Proxy Tauri Dev
// ============================================================================

const FRONTEND_DIR = path.dirname(fileURLToPath(import.meta.url));
const STATIC_ROOT = path.resolve(FRONTEND_DIR, "../static");
const TAURI_ICO_PATH = path.resolve(FRONTEND_DIR, "../src-tauri/icons/icon.ico");
const DIST_ROOT = path.resolve(FRONTEND_DIR, "dist");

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
 * Serve `/manifest.json`, `/sw.js`, `/favicon.ico` e `/static/*` direttamente da disco in Vite dev,
 * e copia gli asset statici/PWA essenziali in `frontend/dist/` al termine della build di produzione.
 */
function serveLocalStaticAssets(): Plugin {
  return {
    name: "atlas-local-static-assets",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const rawPath = (req.url || "/").split("?")[0];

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

        let decodedRel = "";
        try {
          decodedRel = decodeURIComponent(targetRel);
        } catch {
          next();
          return;
        }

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
      // Copia favicon, icone e file PWA in `dist/` per allineare produzione e Bridge HTTP a Vite dev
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

export default defineConfig(() => {
  // Disattiva il proxy verso il Web Bridge reale durante la suite E2E isolata
  const disableApiProxy = process.env.ATLAS_E2E_PREVIEW === "1";

  return {
    plugins: [react(), serveLocalStaticAssets()],
    base: "./",
    build: {
      outDir: "dist",
      emptyOutDir: true,
      sourcemap: false,
      rollupOptions: {
        output: {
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
      // Isola `vite preview` (usato da Playwright E2E) dal Web Bridge locale attivo
      proxy: {},
    },
    server: {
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
        allow: [".."],
      },
    },
  };
});
