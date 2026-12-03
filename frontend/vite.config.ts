// ============================================================================
// ATLAS HUD Frontend - Configurazione Vite + React 19
// Compila il bundle di produzione in ../static/dist mantenendo compatibilita'
// con il server Node.js/Express e la futura shell Tauri 2.
// ============================================================================

import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  base: "/static/dist/",
  build: {
    outDir: "../static/dist",
    emptyOutDir: true,
    sourcemap: false,
  },
  server: {
    port: 5173,
    proxy: {
      "/api": "http://127.0.0.1:3000",
      "/static": "http://127.0.0.1:3000",
      "/manifest.json": "http://127.0.0.1:3000",
    },
  },
});
