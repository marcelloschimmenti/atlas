/**
 * ATLAS HUD — Service Worker (PWA)
 *
 * Ruolo del file:
 *   Gestisce il ciclo di vita offline/PWA dell'interfaccia ATLAS occupandosi
 *   di tre compiti chiave:
 *   1. Pre-caching delle risorse statiche essenziali (`STATIC_ASSETS`) durante
 *      l'installazione del Service Worker.
 *   2. Pulizia automatica delle cache appartenenti a versioni precedenti
 *      quando una nuova versione del Service Worker viene attivata.
 *   3. Intercettazione delle richieste GET non-API con strategia Network-First:
 *      prova sempre prima la rete per servire asset aggiornati, e solo in caso
 *      di errore di rete ripiega sulla risposta memorizzata in cache oppure su
 *      `Response.error()` per segnalare pulitamente l'assenza di connettivita'.
 *
 * Architettura e flusso dati:
 *   Browser/WebView -> evento `fetch` ->
 *     - metodi != GET o path `/api/*` -> bypass completo verso la rete (dati live)
 *     - altre GET statiche -> `fetch(request)` -> OK: risposta live
 *                                              -> errore: `caches.match(request)`
 *                                                         -> trovata: copia cache
 *                                                         -> assente: `Response.error()`
 *
 * Note di sicurezza e vincoli:
 *   - Le chiamate `/api/*` NON vengono mai messe in cache per evitare dati
 *     sensibili stantii (stato chat, credenziali, telemetria, meteo live).
 *   - `CACHE_NAME` va incrementato manualmente (es. `atlas-hud-v2`) quando
 *     si desidera invalidare in blocco le risorse pre-memorizzate nei client.
 *   - Nota operativa: la strategia attuale NON effettua un pre-popolamento
 *     dinamico runtime di nuove risposte di rete; solo gli asset presenti in
 *     `STATIC_ASSETS` (o gia' salvati in cache) sono garantiti offline.
 */

// ============================================================================
// 1. Configurazione Cache & Asset Statici
// ============================================================================

/**
 * Identificatore versionato della cache CacheStorage utilizzata da ATLAS.
 * Cambiare il suffisso numerico forza l'evento `activate` a rimuovere le
 * cache obsolete delle release precedenti.
 */
const CACHE_NAME = "atlas-hud-v1";

/**
 * Elenco minimale degli asset statici da pre-caricare in cache al momento
 * dell'installazione (logica equivalente a un Cache-First garantito offline
 * per gli elementi base dell'app shell).
 */
const STATIC_ASSETS = ["/static/icon.svg"];

// ============================================================================
// 2. Ciclo di Vita Service Worker (Install & Activate)
// ============================================================================

/**
 * Fase `install`:
 * - Apre la cache `CACHE_NAME` e pre-carica tutti i file in `STATIC_ASSETS`.
 * - Il `.catch(() => {})` intenzionale evita che l'installazione del Service
 *   Worker fallisca se il dispositivo e' temporaneamente offline o un asset
 *   non e' raggiungibile in quel momento.
 * - `self.skipWaiting()` promuove subito il nuovo worker senza attendere la
 *   chiusura di tutte le schede/finestre aperte con la versione precedente.
 */
self.addEventListener("install", (event) => {
  // Precarica gli asset minimi senza bloccare l'installazione se offline
  event.waitUntil(
    caches.open(CACHE_NAME).then((cache) => cache.addAll(STATIC_ASSETS)).catch(() => {})
  );
  self.skipWaiting();
});

/**
 * Fase `activate`:
 * - Enumera tutte le cache presenti in CacheStorage ed elimina quelle il cui
 *   nome differisce da `CACHE_NAME`, evitando crescita incontrollata di spazio
 *   e conflitti con asset appartenenti a versioni superate.
 * - `self.clients.claim()` fa assumere immediatamente al nuovo worker il
 *   controllo delle pagine aperte compatibili nello stesso scope.
 */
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

/**
 * Fase `fetch`:
 * Adotta una strategia **Network-First con fallback in cache**:
 * 1. Le richieste non-GET (POST, PUT, DELETE, PATCH, ecc.) e tutti gli
 *    endpoint `/api/*` bypassano completamente il Service Worker (`return`),
 *    lasciando la gestione nativa al browser per non interferire con mutazioni
 *    o risposte dinamiche in tempo reale.
 * 2. Per le restanti richieste GET (asset statici, icone, file shell),
 *    tenta prima il recupero fresco dalla rete tramite `fetch(event.request)`.
 * 3. In caso di fallimento di rete (es. modalita' aereo, backend offline, DNS
 *    assente), cerca una copia corrispondente in cache tramite
 *    `caches.match(event.request)`.
 * 4. Se nemmeno in cache esiste una voce compatibile, restituisce
 *    `Response.error()`: una risposta di errore di rete standard che permette
 *    al codice chiamante di gestire il fallback applicativo senza restituire
 *    `undefined` (che causerebbe un `TypeError` nel runtime Service Worker).
 */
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
