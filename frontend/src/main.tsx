/**
 * ATLAS HUD Frontend - Bootstrap React 19, Auto-Rilevamento Bridge & Service Worker
 *
 * Monta l'applicazione React sul nodo `#root`, inizializza il trasporto reale
 * (`TauriTransport` / `HttpTransport` / `VegaTransport` / `BrowserPreviewTransport`),
 * gestisce lo sblocco PIN per client LAN e registra il Service Worker PWA.
 */

import { type FormEvent, StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "../../static/style.css";
import { verifyHttpBridgeToken, WEB_AUTH_REQUIRED_EVENT } from "./core/httpTransport";
import { initTransport } from "./core/transport";
import { App } from "./ui/App";
import "./ui/tv.css";

// ============================================================================
// 1. Bootstrap & Gate PIN Web Companion LAN
// ============================================================================

function AtlasBootstrap() {
  const [ready, setReady] = useState(false);
  const [authRequired, setAuthRequired] = useState(false);
  const [pinInput, setPinInput] = useState("");
  const [pinError, setPinError] = useState("");
  const [checking, setChecking] = useState(false);

  useEffect(() => {
    let active = true;
    void initTransport().then((res) => {
      if (!active) return;
      setAuthRequired(res.authRequired);
      setReady(true);
    });

    const onAuthRequired = () => {
      setAuthRequired(true);
      setPinError("Sessione LAN scaduta o PIN rigenerato.");
    };
    window.addEventListener(WEB_AUTH_REQUIRED_EVENT, onAuthRequired);
    return () => {
      active = false;
      window.removeEventListener(WEB_AUTH_REQUIRED_EVENT, onAuthRequired);
    };
  }, []);

  const handleUnlock = async (e: FormEvent) => {
    e.preventDefault();
    const clean = pinInput.trim();
    if (!clean || checking) return;
    setChecking(true);
    setPinError("");
    const res = await verifyHttpBridgeToken(clean);
    setChecking(false);
    if (res.ok) {
      setAuthRequired(false);
      setPinInput("");
    } else {
      setPinError(res.error || "PIN non valido.");
    }
  };

  if (!ready) {
    return (
      <div className="web-auth-gate">
        <div className="web-auth-card">
          <h1 className="web-auth-title">ATLAS</h1>
          <p className="web-auth-sub">Connessione al backend in corso...</p>
        </div>
      </div>
    );
  }

  if (authRequired) {
    return (
      <div className="web-auth-gate">
        <form className="web-auth-card" onSubmit={handleUnlock}>
          <h1 className="web-auth-title">ATLAS WEB COMPANION</h1>
          <p className="web-auth-sub">
            Inserisci il PIN mostrato su ATLAS Desktop in <strong>Sistema &rarr; Info</strong>.
          </p>
          <input
            type="text"
            className="storage-input web-auth-input"
            placeholder="Es. ABCD-2345"
            autoComplete="off"
            autoFocus
            value={pinInput}
            onChange={(e) => setPinInput(e.target.value)}
          />
          {pinError && <div className="web-auth-error">{pinError}</div>}
          <button type="submit" className="send-btn web-auth-submit" disabled={checking || !pinInput.trim()}>
            {checking ? "Verifica..." : "Sblocca ATLAS"}
          </button>
        </form>
      </div>
    );
  }

  return <App />;
}

const rootEl = document.getElementById("root");
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <AtlasBootstrap />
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
