/**
 * ATLAS HUD Frontend - Modalità TV (10-foot) & Navigazione Spaziale D-pad
 *
 * Ruolo del modulo:
 * Rileva gli ambienti televisivi (Amazon Fire TV, Amazon Vega OS / Kepler, Android TV)
 * e implementa un motore di navigazione spaziale a 4 direzioni basato sulla geometria
 * visiva (`getBoundingClientRect`) per spostare il focus con telecomando o tastiera.
 *
 * Flusso dati:
 * 1. `getSavedTvMode()` legge l'override utente in `localStorage` o ripiega su
 *    `detectTvEnvironment()`.
 * 2. `applyTvMode()` sincronizza la classe CSS `body.mode-tv` (stile 10-foot) e salva la scelta.
 * 3. `installTvNavigation()` registra un listener globale `keydown` che intercetta
 *    frecce direzionali e tasto Indietro (`Backspace`/`BrowserBack`), limitando il
 *    focus alla modale attiva (focus trapping geometrico).
 *
 * Dipendenze: `isVegaRuntime` da `./vegaTransport`.
 * Vincoli & accessibilità:
 * - Non ruba le frecce sinistra/destra quando l'utente sta editando un `<input>` o `<textarea>`.
 * - Non interferisce con la navigazione interna del menu `.model-picker-menu`.
 * - Tutte le operazioni su `localStorage` sono protette da `try/catch`.
 */

import { isVegaRuntime } from "./vegaTransport";

// ============================================================================
// 1. Persistenza Preferenza & Rilevamento Dispositivi TV / Fire TV / Vega
// ============================================================================

/** Chiave `localStorage` per l'override esplicito della modalità TV (`"1"` o `"0"`). */
const TV_MODE_STORAGE_KEY = "atlas_tv_mode";

/**
 * Rileva automaticamente ambienti TV 10-foot (Amazon Fire TV, Android TV, Vega OS).
 *
 * Controlla prima il runtime dedicato Vega/Kepler tramite `isVegaRuntime()`, quindi
 * ispeziona `navigator.userAgent` alla ricerca di firme tipiche di dispositivi TV
 * (`AFT*` per Fire TV, `BRAVIA`, `SHIELD`, `SmartTV`, `Kepler`, `VegaOS`).
 *
 * @returns `true` se il dispositivo corrente appare come ambiente televisivo.
 */
export function detectTvEnvironment(): boolean {
  if (isVegaRuntime()) {
    return true;
  }
  if (typeof navigator !== "undefined") {
    return /\b(AFT\w*|FireTV|Android TV|BRAVIA|SHIELD|SmartTV|Kepler|VegaOS)\b/i.test(
      navigator.userAgent || "",
    );
  }
  return false;
}

/**
 * Legge la preferenza utente salvata per la modalità TV, oppure esegue auto-rilevamento.
 *
 * @returns `true` se la modalità 10-foot deve essere attiva all'avvio.
 */
export function getSavedTvMode(): boolean {
  try {
    const raw = localStorage.getItem(TV_MODE_STORAGE_KEY);
    if (raw === "1") return true;
    if (raw === "0") return false;
  } catch { }
  return detectTvEnvironment();
}

/**
 * Applica o rimuove la classe CSS `mode-tv` su `document.body` e persiste la scelta.
 *
 * Effetti collaterali: modifica le classi del DOM e scrive `"1"`/`"0"` in `localStorage`.
 *
 * @param enabled - `true` per attivare il layout 10-foot TV, `false` per disattivarlo.
 */
export function applyTvMode(enabled: boolean): void {
  if (typeof document !== "undefined") {
    document.body.classList.toggle("mode-tv", enabled);
  }
  try {
    localStorage.setItem(TV_MODE_STORAGE_KEY, enabled ? "1" : "0");
  } catch { }
}

// ============================================================================
// 2. Motore Navigazione Spaziale D-pad
// ============================================================================

/** Direzioni logiche supportate dal telecomando/D-pad. */
type Direction = "up" | "down" | "left" | "right";

/** Selettore CSS di tutti gli elementi interattivi realmente focalizzabili dal D-pad. */
const FOCUSABLE_SELECTOR = [
  "button:not([disabled])",
  "a[href]",
  "input:not([disabled]):not([type='hidden'])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "[tabindex]:not([tabindex='-1'])",
].join(",");

/**
 * Verifica che un elemento HTML sia effettivamente visibile a schermo e dotato di area > 0.
 *
 * Nota su `offsetParent === null`: restituisce `null` non solo per nodi nascosti, ma anche
 * per elementi con `position: fixed`; per questo motivo il fallback controlla `getComputedStyle`.
 */
function isElementVisible(el: HTMLElement): boolean {
  if (!el || el.offsetParent === null) {
    const style = window.getComputedStyle(el);
    if (style.position !== "fixed" || style.display === "none" || style.visibility === "hidden") {
      return false;
    }
  }
  const rect = el.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0;
}

/**
 * Restituisce la radice DOM entro cui limitare la ricerca del prossimo elemento focalizzabile.
 * Se ci sono modali aperte (`.modal-backdrop:not(.hidden)`), seleziona la più recente
 * (stack superiore) evitando che il telecomando sposti il focus sugli elementi oscurati dietro.
 */
function getActiveScopeRoot(): HTMLElement {
  const openModals = Array.from(document.querySelectorAll<HTMLElement>(".modal-backdrop:not(.hidden)"));
  if (openModals.length > 0) {
    return openModals[openModals.length - 1];
  }
  return document.body;
}

/**
 * Seleziona il candidato focalizzabile spazialmente migliore nella direzione `dir`.
 *
 * Algoritmo euristico:
 * 1. Calcola il centro geometrico dell'elemento corrente `(cx, cy)` e di ogni candidato `(tx, ty)`.
 * 2. Scarta i candidati che non si trovano nel semipiano coerente con `dir` (con tolleranza
 *    minima di `4px` per evitare auto-cicli su elementi quasi allineati o sovrapposti).
 * 3. Calcola il punteggio pesato `primary + ortho * 2.2`: la penalità `2.2` sullo scostamento
 *    ortogonale privilegia fortemente gli elementi allineati lungo la stessa riga o colonna
 *    rispetto a elementi più vicini ma molto disassati diagonalmente.
 *
 * @param current - Elemento attualmente focalizzato, oppure `null`.
 * @param dir - Direzione D-pad premuta.
 * @returns Il prossimo `HTMLElement` da focalizzare, oppure `null` se non esistono candidati validi.
 */
function findNextFocusable(current: HTMLElement | null, dir: Direction): HTMLElement | null {
  const scope = getActiveScopeRoot();
  const candidates = Array.from(scope.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (el) => el !== current && isElementVisible(el),
  );
  if (candidates.length === 0) return null;
  // Se non c'è ancora un focus valido dentro lo scope attivo, parte dal primo elemento disponibile.
  if (!current || !scope.contains(current)) return candidates[0];

  const cur = current.getBoundingClientRect();
  const cx = cur.left + cur.width / 2;
  const cy = cur.top + cur.height / 2;

  let bestAlignedEl: HTMLElement | null = null;
  let bestAlignedScore = Number.POSITIVE_INFINITY;
  let bestEl: HTMLElement | null = null;
  let bestScore = Number.POSITIVE_INFINITY;

  for (const cand of candidates) {
    const r = cand.getBoundingClientRect();
    const tx = r.left + r.width / 2;
    const ty = r.top + r.height / 2;
    const dx = tx - cx;
    const dy = ty - cy;

    // Margine morto di 4px lungo l'asse primario per ignorare jitter sub-pixel del layout.
    const valid =
      (dir === "left" && dx < -4)
      || (dir === "right" && dx > 4)
      || (dir === "up" && dy < -4)
      || (dir === "down" && dy > 4);
    if (!valid) continue;

    const primary = dir === "left" || dir === "right" ? Math.abs(dx) : Math.abs(dy);
    const ortho = dir === "left" || dir === "right" ? Math.abs(dy) : Math.abs(dx);
    // Verifica sovrapposizione reale sulla stessa riga (left/right) o colonna (up/down).
    const isAligned =
      dir === "left" || dir === "right"
        ? Math.min(cur.bottom, r.bottom) - Math.max(cur.top, r.top) > 6
        : Math.min(cur.right, r.right) - Math.max(cur.left, r.left) > 6;
    // Penalizza lo scostamento ortogonale (×2.2) e privilegia candidati realmente allineati.
    const score = primary + ortho * 2.2;
    if (isAligned && score < bestAlignedScore) {
      bestAlignedScore = score;
      bestAlignedEl = cand;
    }
    if (score < bestScore) {
      bestScore = score;
      bestEl = cand;
    }
  }
  return bestAlignedEl ?? bestEl;
}

/**
 * Installa il listener globale `keydown` per la navigazione D-pad e il tasto Indietro TV.
 *
 * Effetti collaterali: aggiunge un gestore su `window` (`"keydown"`).
 *
 * @param isTvModeActive - Callback reattiva che indica se la modalità TV è attualmente abilitata.
 * @returns Funzione di cleanup per rimuovere il listener allo smontaggio del componente React.
 */
export function installTvNavigation(isTvModeActive: () => boolean): () => void {
  const onKeyDown = (e: KeyboardEvent) => {
    const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const isTextInput =
      active instanceof HTMLInputElement
      || active instanceof HTMLTextAreaElement;

    // Gestione tasto Indietro del telecomando Fire TV / Android TV: chiude la modale superiore.
    if ((e.key === "Backspace" || e.key === "BrowserBack") && !isTextInput) {
      if (isTvModeActive() || document.body.classList.contains("mode-tv")) {
        const openModals = Array.from(document.querySelectorAll<HTMLElement>(".modal-backdrop:not(.hidden)"));
        const topModal = openModals[openModals.length - 1];
        const closeBtn = topModal?.querySelector<HTMLButtonElement>("button[aria-label*='Chiudi'], .modal-close");
        if (closeBtn) {
          e.preventDefault();
          closeBtn.click();
          return;
        }
      }
    }

    const dirMap: Record<string, Direction> = {
      ArrowUp: "up",
      ArrowDown: "down",
      ArrowLeft: "left",
      ArrowRight: "right",
    };
    const dir = dirMap[e.key];
    if (!dir) return;

    if (!isTvModeActive() && !document.body.classList.contains("mode-tv")) {
      return;
    }
    // Mentre l'utente scrive, lascia muovere liberamente il cursore con frecce sinistra/destra.
    if (isTextInput && (dir === "left" || dir === "right")) {
      return;
    }
    // Preserva la navigazione nativa del menu selettore modelli AI quando è aperto.
    if (active && active.closest(".model-picker-menu:not(.hidden)")) {
      return;
    }

    const next = findNextFocusable(active, dir);
    if (next) {
      e.preventDefault();
      next.focus({ preventScroll: false });
    }
  };

  window.addEventListener("keydown", onKeyDown);
  return () => window.removeEventListener("keydown", onKeyDown);
}
