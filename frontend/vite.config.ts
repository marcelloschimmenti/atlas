// ============================================================================
// ATLAS HUD Frontend - Configurazione Vite + React 19
// Compila il bundle di produzione in ../static/dist per il server Express
// oppure in ./dist quando invocato per la shell nativa Tauri 2 (--mode tauri).
// ============================================================================

import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig(({ mode }) => {
  const isTauri = mode === "tauri" || Boolean(process.env.TAURI_ENV_PLATFORM);

  return {
    plugins: [react()],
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
      proxy: {
        "/api": "http://127.0.0.1:3000",
        "/static": "http://127.0.0.1:3000",
        "/manifest.json": "http://127.0.0.1:3000",
      },
    },
  };
});
