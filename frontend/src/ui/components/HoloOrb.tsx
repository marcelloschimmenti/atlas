/**
 * ATLAS HUD Frontend - Nucleo Olografico (`Variante 3C: Fluid Orbit`) & Indicatori Stato
 *
 * Mostra il nucleo cristallo-plasma animato su Canvas 2D ad alta fedeltà (`fluidOrbitRenderer`)
 * avvolto dai nastri orbitali 3D fluidi ciano/oro, con barre vocali visibili solo in
 * stato `active` e indicatori espandibili ai lati del titolo ATLAS.
 */

import { memo, useEffect, useRef, useState } from "react";
import type { OrbState } from "../../core/types";
import { mountFluidOrbitCanvas } from "./fluidOrbitRenderer";

// ============================================================================
// 1. Tipi Props HoloOrb
// ============================================================================

export interface HoloOrbProps {
  orbState: OrbState;
  orbLabel: string;
  aiOnline: boolean;
  healthLevel: "ok" | "warning" | "error";
  greeting?: string;
  showGreeting?: boolean;
}

// ============================================================================
// 2. Componente Principale HoloOrb
// ============================================================================

/** Renderizza la colonna centrale dell'HUD con nucleo Canvas Fluid Orbit 3C, indicatori stato e saluto. */
export const HoloOrb = memo(function HoloOrb({
  orbState,
  orbLabel,
  aiOnline,
  healthLevel,
  greeting = "",
  showGreeting = false,
}: HoloOrbProps) {
  const [expandedSide, setExpandedSide] = useState<"none" | "left" | "right">("none");
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const orbStateRef = useRef<OrbState>(orbState);
  orbStateRef.current = orbState;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    return mountFluidOrbitCanvas(canvas, {
      getOrbState: () => orbStateRef.current,
    });
  }, []);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      const t = e.target as HTMLElement | null;
      if (t && !t.closest(".orb-indicator")) setExpandedSide("none");
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setExpandedSide("none");
      }
    };
    document.addEventListener("click", onDocClick);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("click", onDocClick);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  const effectiveHealth = !aiOnline ? "error" : healthLevel;
  const idleHealthText =
    effectiveHealth === "error" ? "Errore" : effectiveHealth === "warning" ? "Attenzione!" : "Pronto!";
  const statusText = orbState === "idle" ? idleHealthText : orbLabel;
  const healthClass =
    effectiveHealth === "error" ? "health-error" : effectiveHealth === "warning" ? "health-warning" : "health-ok";

  return (
    <section className="center-col">
      <div className="orb-brand-group">
        <div
          className={`orb-wrapper${orbState === "active" ? " active" : orbState === "thinking" ? " thinking active" : ""}`}
          id="orb-wrapper"
        >
          <canvas ref={canvasRef} className="orb-canvas" aria-hidden="true" />
          {orbState === "active" && (
            <div className="wave-bars" aria-hidden="true">
              <span /><span /><span /><span /><span />
            </div>
          )}
        </div>

        <div className="orb-title-row">
          <button
            type="button"
            className={`orb-indicator orb-indicator-left status-pill ${aiOnline ? "online" : "offline"}${expandedSide === "left" ? " expanded" : ""}`}
            id="online-status"
            aria-label={`Stato connessione: ${aiOnline ? "Online" : "Offline"}`}
            aria-expanded={expandedSide === "left"}
            title={aiOnline ? "Online" : "Offline"}
            onClick={(e) => {
              e.stopPropagation();
              setExpandedSide((prev) => (prev === "left" ? "none" : "left"));
            }}
          >
            <span className="orb-indicator-text" id="online-status-text">
              {aiOnline ? "Online" : "Offline"}
            </span>
            <span className="dot" />
          </button>

          <h1 className="orb-title">ATLAS</h1>

          <button
            type="button"
            className={`orb-indicator orb-indicator-right orb-status ${healthClass}${orbState !== "idle" ? " auto-expanded" : ""}${expandedSide === "right" ? " expanded" : ""}`}
            id="orb-status"
            aria-live="polite"
            aria-label={statusText}
            aria-expanded={expandedSide === "right"}
            title={statusText}
            onClick={(e) => {
              e.stopPropagation();
              setExpandedSide((prev) => (prev === "right" ? "none" : "right"));
            }}
          >
            <span className="dot" />
            <span className="orb-indicator-text" id="orb-status-text">{statusText}</span>
          </button>
        </div>

        {greeting && (
          <p
            className={`orb-greeting${showGreeting ? " is-visible" : " is-hidden"}`}
            id="orb-greeting"
            aria-hidden={!showGreeting}
          >
            {greeting}
          </p>
        )}
      </div>
    </section>
  );
});
