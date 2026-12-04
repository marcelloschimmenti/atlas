// ============================================================================
// ATLAS HUD Frontend - Configurazione Vite + React 19
// Compila il bundle di produzione in ../static/dist per il server Express
// oppure in ./dist quando invocato per la shell nativa Tauri 2 (--mode tauri).
// ============================================================================

import fs from "node:fs";
import path from "node:path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

// ============================================================================
// 1. Plugin Asset Statici & Guard Proxy Tauri Dev
// ============================================================================

const STATIC_ROOT = path.resolve(__dirname, "../static");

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
 * Serve `/manifest.json` e `/static/*` direttamente da disco in Vite dev,
 * evitando dipendenze dal server Express `:3000` durante `npm run tauri:dev`.
 */
function serveLocalStaticAssets(isTauri: boolean): Plugin {
  return {
    name: "atlas-local-static-assets",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const rawPath = (req.url || "/").split("?")[0];

        if (isTauri && rawPath.startsWith("/api/")) {
          res.statusCode = 503;
          res.setHeader("Content-Type", "application/json; charset=utf-8");
          res.end(
            JSON.stringify({
              errore: "Modalità Tauri dev attiva: usa la finestra nativa ATLAS.",
            }),
          );
          return;
        }

        let targetRel: string | null = null;
        if (rawPath === "/manifest.json") {
          targetRel = "manifest.json";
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
  };
}

// ============================================================================
// 2. Configurazione Principale Vite
// ============================================================================

export default defineConfig(({ mode }) => {
  const isTauri = mode === "tauri" || Boolean(process.env.TAURI_ENV_PLATFORM);

  return {
    plugins: [react(), serveLocalStaticAssets(isTauri)],
    base: isTauri ? "./" : "/static/dist/",
    build: {
      outDir: isTauri ? "dist" : "../static/dist",
      emptyOutDir: true,
      sourcemap: false,
    },
    server: {
      port: 5173,
      strictPort: true,
      fs: {
        allow: [".."],
      },
      proxy: isTauri
        ? undefined
        : {
            "/api": "http://127.0.0.1:3000",
          },
    },
  };
});
