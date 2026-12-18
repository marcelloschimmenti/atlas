/**
 * ATLAS HUD - Service Worker (PWA)
 *
 * Gestisce il pre-caching delle risorse statiche essenziali e adotta una
 * strategia Network-First con fallback in cache per le richieste non API,
 * preservando il funzionamento offline parziale dell'interfaccia.
 */

// ============================================================================
// 1. Configurazione Cache & Asset Statici
// ============================================================================

const CACHE_NAME = "atlas-hud-v1";
const STATIC_ASSETS = ["/static/icon.svg"];

// ============================================================================
// 2. Ciclo di Vita Service Worker (Install & Activate)
// ============================================================================

self.addEventListener("install", (event) => {
  // Precarica gli asset minimi senza bloccare l'installazione se offline
  event.waitUntil(
    caches.open(CACHE_NAME).then((cache) => cache.addAll(STATIC_ASSETS)).catch(() => {})
  );
  self.skipWaiting();
});

self.addEventListener("activate", (event) => {
  // Rimuove eventuali cache obsolete appartenenti a versioni precedenti
  event.waitUntil(
    caches.keys().then((keys) =>
      Promise.all(keys.filter((k) => k !== CACHE_NAME).map((k) => caches.delete(k)))
    )
  );
  self.clients.claim();
});

// ============================================================================
// 3. Intercettazione Richieste (Network-First, ESCLUSE API)
// ============================================================================

self.addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);
  // Le chiamate API e le richieste non-GET bypassano sempre la cache
  if (event.request.method !== "GET" || url.pathname.startsWith("/api/")) {
    return;
  }
  event.respondWith(
    fetch(event.request).catch(async () => (await caches.match(event.request)) || Response.error())
  );
});
