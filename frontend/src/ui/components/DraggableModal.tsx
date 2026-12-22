/**
 * ATLAS HUD Frontend — Contenitore Modale Trascinabile (Desktop) & Accessibile (WCAG)
 *
 * @module ui/components/DraggableModal
 *
 * @description
 * Contenitore riutilizzabile per tutte le finestre modali di sistema e dei plugin ATLAS.
 * Funzionalità principali:
 * - **Trascinamento fluido su Desktop** (`min-width: 1025px`) tramite la barra `.card-header`,
 *   con accelerazione GPU (`translate3d`) e pointer capture per evitare perdite di drag.
 * - **Confinamento nei margini della viewport** (`DRAG_MARGIN = 12 px`) sia durante il drag
 *   sia in seguito a ridimensionamento della finestra (`resize`).
 * - **Doppio clic sulla barra del titolo** per ripristinare la centratura predefinita.
 * - **Chiusura sicura** tramite tasto `Escape`, pulsante `IconClose` o clic sul backdrop
 *   (protetta dal flag `suppressBackdropClickRef` per evitare chiusure accidentali a fine drag).
 * - **Accessibilità WCAG 2.1 AA**:
 *   - Semantica `role="dialog"`, `aria-modal="true"` e `aria-labelledby` associato al titolo via `useId()`.
 *   - Focus automatico al primo controllo interattivo all'apertura.
 *   - **Focus trap circolare** sul tasto `Tab` / `Shift+Tab` limitato agli elementi visibili e abilitati.
 *   - Ripristino automatico del focus all'elemento sorgente (`restoreFocusRef`) alla chiusura.
 *
 * Flusso dati e vincoli piattaforma:
 * - Non mantiene stato di dominio; delega interamente apertura/chiusura tramite `isOpen` e `onClose`.
 * - Su smartphone, tablet e TV (`< 1025px`), il trascinamento viene disattivato e la posizione
 *   viene azzerata automaticamente per rispettare i layout fullscreen / bottom-sheet e i margini safe-area.
 */

import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import { IconClose } from "../icons";

// ============================================================================
// 1. Tipi & Costanti Modale
// ============================================================================

/**
 * Proprietà del contenitore modale {@link DraggableModal}.
 */
export interface DraggableModalProps {
  /** Identificativo DOM del backdrop esterno (`.modal-backdrop`). */
  id: string;
  /** Determina se la modale è montata/visibile nel DOM. */
  isOpen: boolean;
  /** Callback invocata alla chiusura (pulsante X, tasto `Escape` o clic sul backdrop). */
  onClose: () => void;
  /** Contenuto del titolo nella `.card-header`, collegato a `aria-labelledby`. */
  title: ReactNode;
  /** Eventuali pulsanti o badge aggiuntivi posizionati a sinistra del pulsante di chiusura. */
  headerActions?: ReactNode;
  /** Classi CSS extra applicate alla barra `.card-header`. */
  headerClassName?: string;
  /** Classi CSS extra applicate alla scheda modale `.modal-card`. */
  cardClassName?: string;
  /** Identificativo DOM opzionale applicato al contenitore `.modal-card`. */
  cardId?: string;
  /** Contenuto interno della modale. */
  children: ReactNode;
}

/** Margine minimo di sicurezza (in pixel CSS) mantenuto tra la modale e i bordi del viewport. */
const DRAG_MARGIN = 12;

// ============================================================================
// 2. Componente DraggableModal
// ============================================================================

/**
 * Renderizza una modale HUD accessibile, centrata e trascinabile dalla barra del titolo su Desktop.
 *
 * @param props Configurazione identità, stato visibilità, intestazione e contenuto figlio.
 * @returns Albero JSX della modale con backdrop oppure `null` quando `isOpen` è `false`.
 *
 * @remarks
 * Effetti collaterali:
 * - Manipola `document.body.classList` aggiungendo/rimuovendo `modal-dragging` durante il trascinamento.
 * - Scrive direttamente `card.style.transform` per evitare re-render React a 60/120 Hz durante il drag.
 * - Sposta e ripristina il focus tastiera tramite `HTMLElement.focus({ preventScroll: true })`.
 */
export function DraggableModal({
  id,
  isOpen,
  onClose,
  title,
  headerActions,
  headerClassName = "",
  cardClassName = "",
  cardId,
  children,
}: DraggableModalProps) {
  // Riferimento DOM alla scheda interna (`.modal-card`) su cui applichiamo transform e focus trap.
  const cardRef = useRef<HTMLDivElement | null>(null);
  // Spostamento corrente (px) rispetto alla posizione centrata di default; tenuto in ref per fluidità drag.
  const offsetRef = useRef<{ x: number; y: number }>({ x: 0, y: 0 });
  // Flag anti-ghost-click: se il rilascio del puntatore dopo un drag cade sul backdrop, blocca la chiusura.
  const suppressBackdropClickRef = useRef(false);
  // Elemento che aveva il focus prima dell'apertura della modale, per ripristinarlo alla chiusura (WCAG).
  const restoreFocusRef = useRef<HTMLElement | null>(null);
  // ID univoco per associare in modo accessibile `aria-labelledby` all'elemento titolo.
  const titleId = useId();
  // Stato booleano usato solo per aggiungere la classe CSS `.is-dragging` durante il trascinamento.
  const [dragging, setDragging] = useState(false);

  /**
   * Applica direttamente uno spostamento `translate3d` alla scheda modale arrotondando ai pixel interi
   * per evitare sfocature sub-pixel del testo sui monitor 1x e mantenere il lavoro sul compositor GPU.
   */
  const applyOffset = useCallback((x: number, y: number) => {
    offsetRef.current = { x, y };
    const card = cardRef.current;
    if (!card) return;
    card.style.transform = x === 0 && y === 0 ? "" : `translate3d(${Math.round(x)}px, ${Math.round(y)}px, 0)`;
  }, []);

  /** Riporta la modale al centro esatto rimuovendo eventuali stili e stati di drag attivi. */
  const resetPosition = useCallback(() => {
    applyOffset(0, 0);
    setDragging(false);
    document.body.classList.remove("modal-dragging");
  }, [applyOffset]);

  /**
   * Calcola i limiti min/max consentiti (`lowerX`, `upperX`, `lowerY`, `upperY`) rispetto
   * all'offset corrente in modo che la scheda resti sempre dentro i margini `DRAG_MARGIN`
   * anche se il viewport è più piccolo della scheda stessa.
   *
   * @param baseX Offset X attualmente applicato in pixel.
   * @param baseY Offset Y attualmente applicato in pixel.
   */
  const computeBounds = useCallback((baseX: number, baseY: number) => {
    const card = cardRef.current;
    if (!card) return { lowerX: 0, upperX: 0, lowerY: 0, upperY: 0 };
    const rect = card.getBoundingClientRect();
    // Ricava le coordinate "a riposo" (offset 0) sottraendo la traslazione attualmente applicata.
    const left0 = rect.left - baseX;
    const right0 = rect.right - baseX;
    const top0 = rect.top - baseY;
    const bottom0 = rect.bottom - baseY;
    const minX = DRAG_MARGIN - left0;
    const maxX = window.innerWidth - DRAG_MARGIN - right0;
    const minY = DRAG_MARGIN - top0;
    const maxY = window.innerHeight - DRAG_MARGIN - bottom0;
    // L'uso di Math.min/max gestisce in sicurezza il caso in cui la modale ecceda la larghezza/altezza viewport.
    return {
      lowerX: Math.min(minX, maxX),
      upperX: Math.max(minX, maxX),
      lowerY: Math.min(minY, maxY),
      upperY: Math.max(minY, maxY),
    };
  }, []);

  // Gestisce ciclo di vita apertura/chiusura: reset posizione, focus trap WCAG, Escape e resize viewport.
  useEffect(() => {
    if (!isOpen) {
      resetPosition();
      // Ripristina il focus sull'elemento di origine solo se è ancora connesso al DOM.
      const prev = restoreFocusRef.current;
      restoreFocusRef.current = null;
      if (prev && prev.isConnected) {
        prev.focus({ preventScroll: true });
      }
      return;
    }

    // Memorizza l'elemento precedentemente attivo (es. pulsante che ha aperto la modale).
    const activeEl = document.activeElement;
    if (activeEl instanceof HTMLElement && !cardRef.current?.contains(activeEl)) {
      restoreFocusRef.current = activeEl;
    }

    // Sposta il focus al primo controllo interattivo nel tick successivo al montaggio DOM.
    const focusTimer = window.setTimeout(() => {
      const card = cardRef.current;
      if (!card || card.contains(document.activeElement)) return;
      const firstFocusable = card.querySelector<HTMLElement>(
        "input:not([disabled]), textarea:not([disabled]), select:not([disabled]), button:not([disabled]), [tabindex]:not([tabindex='-1'])",
      );
      if (firstFocusable) firstFocusable.focus({ preventScroll: true });
      else card.focus({ preventScroll: true });
    }, 0);

    // Gestore tastiera globale: chiusura con Escape e confinamento Tab/Shift+Tab dentro la modale.
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
        return;
      }
      if (e.key === "Tab") {
        const card = cardRef.current;
        if (!card) return;
        // Raccoglie solo controlli interattivi visibili (`offsetParent !== null`) o attualmente focalizzati.
        const focusables = Array.from(
          card.querySelectorAll<HTMLElement>(
            "a[href], button:not([disabled]), input:not([disabled]), textarea:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex='-1'])",
          ),
        ).filter((el) => el.offsetParent !== null || el === document.activeElement);
        if (focusables.length === 0) {
          e.preventDefault();
          card.focus({ preventScroll: true });
          return;
        }
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        const current = document.activeElement;
        // Wrap-around circolare: indietro dal primo va all'ultimo; avanti dall'ultimo torna al primo.
        if (e.shiftKey && (current === first || !card.contains(current))) {
          e.preventDefault();
          last.focus({ preventScroll: true });
        } else if (!e.shiftKey && (current === last || !card.contains(current))) {
          e.preventDefault();
          first.focus({ preventScroll: true });
        }
      }
    };

    // Su resize: se si passa a layout mobile/tablet ricentra subito, altrimenti ri-confina la modale nei bordi.
    const onResize = () => {
      if (!window.matchMedia("(min-width: 1025px)").matches) {
        resetPosition();
        return;
      }
      const { x, y } = offsetRef.current;
      if (x !== 0 || y !== 0) {
        const b = computeBounds(x, y);
        applyOffset(
          Math.min(b.upperX, Math.max(b.lowerX, x)),
          Math.min(b.upperY, Math.max(b.lowerY, y)),
        );
      }
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", onResize);
    return () => {
      window.clearTimeout(focusTimer);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", onResize);
    };
  }, [isOpen, onClose, resetPosition, computeBounds, applyOffset]);

  /**
   * Avvia il trascinamento della modale su puntatore primario (tasto sinistro) da Desktop.
   * Ignora i clic su controlli interattivi interni all'intestazione (pulsanti, link, input).
   */
  const handlePointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!window.matchMedia("(min-width: 1025px)").matches || e.button !== 0) return;
    const target = e.target as HTMLElement | null;
    if (target && target.closest("button, a, input, select, textarea")) return;

    const headerEl = e.currentTarget;
    const baseX = offsetRef.current.x;
    const baseY = offsetRef.current.y;
    const startX = e.clientX;
    const startY = e.clientY;
    const bounds = computeBounds(baseX, baseY);
    let moved = false;

    setDragging(true);
    document.body.classList.add("modal-dragging");
    // Acquisisce la cattura del puntatore per continuare a ricevere eventi anche fuori dall'header.
    try {
      headerEl.setPointerCapture?.(e.pointerId);
    } catch { }

    const onPointerMove = (moveEvent: PointerEvent) => {
      const dx = moveEvent.clientX - startX;
      const dy = moveEvent.clientY - startY;
      // Soglia di isteresi (2 px) per distinguere un clic fermo da un trascinamento reale.
      if (Math.abs(dx) > 2 || Math.abs(dy) > 2) moved = true;
      const nextX = Math.min(bounds.upperX, Math.max(bounds.lowerX, baseX + dx));
      const nextY = Math.min(bounds.upperY, Math.max(bounds.lowerY, baseY + dy));
      applyOffset(nextX, nextY);
    };

    const onPointerEnd = (endEvent: PointerEvent) => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerEnd);
      window.removeEventListener("pointercancel", onPointerEnd);
      try {
        headerEl.releasePointerCapture?.(endEvent.pointerId);
      } catch { }
      setDragging(false);
      document.body.classList.remove("modal-dragging");
      // Se c'è stato un trascinamento effettivo, sopprime l'immediato evento `click` sul backdrop.
      if (moved) {
        suppressBackdropClickRef.current = true;
        setTimeout(() => {
          suppressBackdropClickRef.current = false;
        }, 0);
      }
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerEnd);
    window.addEventListener("pointercancel", onPointerEnd);
  };

  /** Doppio clic sull'header su Desktop: riporta la modale alla posizione centrale predefinita. */
  const handleHeaderDoubleClick = (e: ReactMouseEvent<HTMLDivElement>) => {
    if (!window.matchMedia("(min-width: 1025px)").matches) return;
    const target = e.target as HTMLElement | null;
    if (target && target.closest("button, a, input, select, textarea")) return;
    resetPosition();
  };

  if (!isOpen) return null;

  return (
    <div
      className="modal-backdrop"
      id={id}
      onClick={(e) => {
        // Ignora il clic sintetico immediatamente successivo a un trascinamento terminato sul backdrop.
        if (suppressBackdropClickRef.current) {
          suppressBackdropClickRef.current = false;
          return;
        }
        // Chiude solo se il clic è avvenuto esattamente sul backdrop esterno (non dentro la scheda).
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={cardRef}
        id={cardId}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        className={`hud-card modal-card ${cardClassName} ${dragging ? "is-dragging" : ""}`.trim()}
      >
        {/* Barra del titolo: funge da maniglia di trascinamento (Desktop) e ospita azioni + chiusura */}
        <div
          className={`card-header ${headerClassName}`.trim()}
          onPointerDown={handlePointerDown}
          onDoubleClick={handleHeaderDoubleClick}
        >
          <span
            id={titleId}
            style={{ display: "inline-flex", alignItems: "center", gap: "6px", minWidth: 0 }}
          >
            {title}
          </span>
          <div style={{ display: "inline-flex", alignItems: "center", gap: "5px", flexShrink: 0 }}>
            {headerActions}
            <button type="button" className="small-btn" onClick={onClose} title="Chiudi" aria-label="Chiudi">
              <IconClose />
            </button>
          </div>
        </div>
        {children}
      </div>
    </div>
  );
}
