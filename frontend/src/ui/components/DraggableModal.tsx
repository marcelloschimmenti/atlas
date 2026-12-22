/**
 * ATLAS HUD Frontend - Contenitore Modale Trascinabile (Desktop)
 *
 * Fornisce un contenitore modale coerente con l'HUD, supportando:
 * - trascinamento fluido dalla `.card-header` su Desktop (`min-width: 1025px`)
 * - confinamento automatico nei margini viewport e doppio clic per ricentrare
 * - chiusura tramite `Escape` o clic sul backdrop (protetto dopo il drag)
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

export interface DraggableModalProps {
  id: string;
  isOpen: boolean;
  onClose: () => void;
  title: ReactNode;
  headerActions?: ReactNode;
  headerClassName?: string;
  cardClassName?: string;
  cardId?: string;
  children: ReactNode;
}

const DRAG_MARGIN = 12;

// ============================================================================
// 2. Componente DraggableModal
// ============================================================================

/** Renderizza una modale HUD centrata e trascinabile dalla barra del titolo su Desktop. */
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
  const cardRef = useRef<HTMLDivElement | null>(null);
  const offsetRef = useRef<{ x: number; y: number }>({ x: 0, y: 0 });
  const suppressBackdropClickRef = useRef(false);
  const restoreFocusRef = useRef<HTMLElement | null>(null);
  const titleId = useId();
  const [dragging, setDragging] = useState(false);

  const applyOffset = useCallback((x: number, y: number) => {
    offsetRef.current = { x, y };
    const card = cardRef.current;
    if (!card) return;
    card.style.transform = x === 0 && y === 0 ? "" : `translate3d(${Math.round(x)}px, ${Math.round(y)}px, 0)`;
  }, []);

  const resetPosition = useCallback(() => {
    applyOffset(0, 0);
    setDragging(false);
    document.body.classList.remove("modal-dragging");
  }, [applyOffset]);

  const computeBounds = useCallback((baseX: number, baseY: number) => {
    const card = cardRef.current;
    if (!card) return { lowerX: 0, upperX: 0, lowerY: 0, upperY: 0 };
    const rect = card.getBoundingClientRect();
    const left0 = rect.left - baseX;
    const right0 = rect.right - baseX;
    const top0 = rect.top - baseY;
    const bottom0 = rect.bottom - baseY;
    const minX = DRAG_MARGIN - left0;
    const maxX = window.innerWidth - DRAG_MARGIN - right0;
    const minY = DRAG_MARGIN - top0;
    const maxY = window.innerHeight - DRAG_MARGIN - bottom0;
    return {
      lowerX: Math.min(minX, maxX),
      upperX: Math.max(minX, maxX),
      lowerY: Math.min(minY, maxY),
      upperY: Math.max(minY, maxY),
    };
  }, []);

  // Ripristina posizione centrale alla chiusura, gestisce focus trap e ripristino focus
  useEffect(() => {
    if (!isOpen) {
      resetPosition();
      const prev = restoreFocusRef.current;
      restoreFocusRef.current = null;
      if (prev && prev.isConnected) {
        prev.focus({ preventScroll: true });
      }
      return;
    }

    const activeEl = document.activeElement;
    if (activeEl instanceof HTMLElement && !cardRef.current?.contains(activeEl)) {
      restoreFocusRef.current = activeEl;
    }

    const focusTimer = window.setTimeout(() => {
      const card = cardRef.current;
      if (!card || card.contains(document.activeElement)) return;
      const firstFocusable = card.querySelector<HTMLElement>(
        "input:not([disabled]), textarea:not([disabled]), select:not([disabled]), button:not([disabled]), [tabindex]:not([tabindex='-1'])",
      );
      if (firstFocusable) firstFocusable.focus({ preventScroll: true });
      else card.focus({ preventScroll: true });
    }, 0);

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
        return;
      }
      if (e.key === "Tab") {
        const card = cardRef.current;
        if (!card) return;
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
        if (e.shiftKey && (current === first || !card.contains(current))) {
          e.preventDefault();
          last.focus({ preventScroll: true });
        } else if (!e.shiftKey && (current === last || !card.contains(current))) {
          e.preventDefault();
          first.focus({ preventScroll: true });
        }
      }
    };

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
    try {
      headerEl.setPointerCapture?.(e.pointerId);
    } catch { }

    const onPointerMove = (moveEvent: PointerEvent) => {
      const dx = moveEvent.clientX - startX;
      const dy = moveEvent.clientY - startY;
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
        if (suppressBackdropClickRef.current) {
          suppressBackdropClickRef.current = false;
          return;
        }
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
