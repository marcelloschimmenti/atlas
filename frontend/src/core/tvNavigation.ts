/**
 * ATLAS HUD Frontend - Modalita' TV (10-foot) & Navigazione Spaziale D-pad
 *
 * Abilita la navigazione con telecomando/tastiera direzionale su Fire TV,
 * Amazon Vega OS e Android TV, concentrando il focus geometrico sugli elementi
 * visibili della modale attiva o della plancia principale.
 */

import { isVegaRuntime } from "./vegaTransport";

// ============================================================================
// 1. Persistenza Preferenza & Rilevamento Dispositivi TV / Fire TV / Vega
// ============================================================================

const TV_MODE_STORAGE_KEY = "atlas_tv_mode";

/** Rileva automaticamente ambienti TV 10-foot (Amazon Fire TV, Android TV, Vega OS). */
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

/** Legge la preferenza salvata per la modalita' TV (o auto-rileva TV Android/Fire/Vega). */
export function getSavedTvMode(): boolean {
  try {
    const raw = localStorage.getItem(TV_MODE_STORAGE_KEY);
    if (raw === "1") return true;
    if (raw === "0") return false;
  } catch { }
  return detectTvEnvironment();
}

/** Applica o rimuove la classe `mode-tv` sul documento e salva la scelta in localStorage. */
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

type Direction = "up" | "down" | "left" | "right";

const FOCUSABLE_SELECTOR = [
  "button:not([disabled])",
  "a[href]",
  "input:not([disabled]):not([type='hidden'])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "[tabindex]:not([tabindex='-1'])",
].join(",");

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

function getActiveScopeRoot(): HTMLElement {
  const openModals = Array.from(document.querySelectorAll<HTMLElement>(".modal-backdrop:not(.hidden)"));
  if (openModals.length > 0) {
    return openModals[openModals.length - 1];
  }
  return document.body;
}

function findNextFocusable(current: HTMLElement | null, dir: Direction): HTMLElement | null {
  const scope = getActiveScopeRoot();
  const candidates = Array.from(scope.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (el) => el !== current && isElementVisible(el),
  );
  if (candidates.length === 0) return null;
  if (!current || !scope.contains(current)) return candidates[0];

  const cur = current.getBoundingClientRect();
  const cx = cur.left + cur.width / 2;
  const cy = cur.top + cur.height / 2;

  let bestEl: HTMLElement | null = null;
  let bestScore = Number.POSITIVE_INFINITY;

  for (const cand of candidates) {
    const r = cand.getBoundingClientRect();
    const tx = r.left + r.width / 2;
    const ty = r.top + r.height / 2;
    const dx = tx - cx;
    const dy = ty - cy;

    const valid =
      (dir === "left" && dx < -4)
      || (dir === "right" && dx > 4)
      || (dir === "up" && dy < -4)
      || (dir === "down" && dy > 4);
    if (!valid) continue;

    const primary = dir === "left" || dir === "right" ? Math.abs(dx) : Math.abs(dy);
    const ortho = dir === "left" || dir === "right" ? Math.abs(dy) : Math.abs(dx);
    const score = primary + ortho * 2.2;
    if (score < bestScore) {
      bestScore = score;
      bestEl = cand;
    }
  }
  return bestEl;
}

/**
 * Installa l'ascolto degli eventi freccia D-pad quando la modalita' TV e' attiva
 * o quando l'utente naviga via telecomando senza modificare input testuali attivi.
 */
export function installTvNavigation(isTvModeActive: () => boolean): () => void {
  const onKeyDown = (e: KeyboardEvent) => {
    const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const isTextInput =
      active instanceof HTMLInputElement
      || active instanceof HTMLTextAreaElement;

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
    if (isTextInput && (dir === "left" || dir === "right")) {
      return;
    }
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
