/**
 * ATLAS HUD Frontend - Bootstrap React 19, Auto-Rilevamento Bridge & Service Worker
 *
 * Ruolo del modulo:
 * Entry point principale dell'applicazione frontend condivisa da tutte le piattaforme
 * (Tauri 2 Desktop, Android/Fire TV, iOS, Amazon Vega OS e Web Companion PWA).
 *
 * Architettura & flusso di avvio:
 * 1. Carica i fogli di stile globali (`static/style.css` e `ui/tv.css`).
 * 2. Monta `<AtlasBootstrap>` dentro `#root` avvolto in `<StrictMode>`.
 * 3. `initTransport()` rileva automaticamente il trasporto disponibile:
 *    `TauriTransport`, `HttpTransport` (Web Bridge LAN), `VegaTransport` oppure
 *    `BrowserPreviewTransport` (fallback isolato usato anche da Playwright E2E).
 * 4. Se il Web Bridge richiede autenticazione LAN (`authRequired`), mostra la schermata
 *    PIN prima di montare `<App />`; reagisce anche a `WEB_AUTH_REQUIRED_EVENT` se la
 *    sessione scade o il PIN viene rigenerato mentre l'app è già aperta.
 * 5. Registra il Service Worker PWA `/sw.js` solo fuori da `localhost`/`127.0.0.1`/`::1`
 *    per evitare problemi di caching stantio durante lo sviluppo locale e i test E2E.
 *
 * Dipendenze: `react`, `react-dom/client`, `./core/httpTransport`, `./core/transport`, `./ui/App`.
 * Vincoli di sicurezza:
 * - Nessun token LAN viene mai hardcoded nel client: il PIN viene verificato tramite
 *   `verifyHttpBridgeToken()` contro il backend Desktop.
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

/**
 * Componente radice di inizializzazione dell'HUD ATLAS.
 *
 * Gestisce tre stati mutually exclusive:
 * - `!ready`: schermata di attesa durante il probing asincrono del trasporto;
 * - `authRequired`: form modale di inserimento PIN per sbloccare il Web Companion LAN;
 * - pronto e autenticato: monta il componente principale `<App />`.
 */
function AtlasBootstrap() {
  const [ready, setReady] = useState(false);
  const [authRequired, setAuthRequired] = useState(false);
  const [pinInput, setPinInput] = useState("");
  const [pinError, setPinError] = useState("");
  const [checking, setChecking] = useState(false);

  useEffect(() => {
    // Guardia anti-update su componente smontato (rilevante con React 19 StrictMode).
    let active = true;
    void initTransport().then((res) => {
      if (!active) return;
      setAuthRequired(res.authRequired);
      setReady(true);
    });

    // Rimette l'utente al gate PIN se il backend risponde 401 durante l'uso (es. rotazione PIN).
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

  /**
   * Verifica il PIN inserito dal client LAN contro il Web Bridge desktop.
   * Previene invii multipli tramite il flag `checking`.
   */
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

// Montaggio sicuro: evita errori se lo script viene valutato senza il contenitore `#root`.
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

// Registra il Service Worker solo in contesti HTTP(S) non locali.
// Su `localhost` / `127.0.0.1` / `::1` deregistra eventuali SW residui affinché
// hot-reload di Vite e suite E2E Playwright servano sempre il bundle più recente.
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
