/**
 * ATLAS HUD Frontend - Bootstrap React 19 & Service Worker
 *
 * Monta l'applicazione React sul nodo `#root`, carica gli stili TV
 * aggiuntivi e gestisce la registrazione/pulizia del Service Worker PWA.
 */

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../../static/style.css";
import { App } from "./ui/App";
import "./ui/tv.css";

// ============================================================================
// 1. Mount React 19
// ============================================================================

const rootEl = document.getElementById("root");
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

// ============================================================================
// 2. Service Worker PWA (disabilitato su localhost per sviluppo pulito)
// ============================================================================

if ("serviceWorker" in navigator && (location.protocol === "http:" || location.protocol === "https:")) {
  const isLocal = ["localhost", "127.0.0.1", "::1"].includes(location.hostname);
  if (isLocal) {
    navigator.serviceWorker
      .getRegistrations()
      .then((regs) => {
        regs.forEach((reg) => reg.unregister());
      })
      .catch(() => {});
  } else {
    navigator.serviceWorker.register("/sw.js").catch(() => {});
  }
}
