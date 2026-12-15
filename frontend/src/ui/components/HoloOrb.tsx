/**
 * ATLAS HUD Frontend - Nucleo Olografico & Indicatori di Stato
 *
 * Mostra l'orb centrale animato e gli indicatori espandibili Online/Offline e
 * Pronto!/Attenzione!/Errore ai lati del titolo ATLAS.
 */

import { memo, useEffect, useState } from "react";
import type { OrbState } from "../../core/types";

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
// 2. Componente HoloOrb
// ============================================================================

/** Renderizza la colonna centrale dell'HUD con nucleo, indicatori di stato e saluto iniziale. */
export const HoloOrb = memo(function HoloOrb({
  orbState,
  orbLabel,
  aiOnline,
  healthLevel,
  greeting = "",
  showGreeting = false,
}: HoloOrbProps) {
  const [expandedSide, setExpandedSide] = useState<"none" | "left" | "right">("none");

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
          <div className="orb-glow-aura" aria-hidden="true" />
          <div className="orb-glow-ring orb-glow-ring-1" aria-hidden="true" />
          <div className="orb-glow-ring orb-glow-ring-2" aria-hidden="true" />
          <div className="orb-glow-ring orb-glow-ring-3" aria-hidden="true" />
          <div className="orb-stardust orb-stardust-far" aria-hidden="true" />
          <div className="orb-stardust orb-stardust-near" aria-hidden="true" />
          <div className="orb-sparks" aria-hidden="true">
            <span className="orb-spark orb-spark-1" />
            <span className="orb-spark orb-spark-2" />
            <span className="orb-spark orb-spark-3" />
            <span className="orb-spark orb-spark-4" />
            <span className="orb-spark orb-spark-5" />
            <span className="orb-spark orb-spark-6" />
          </div>
          <div className="gas-shell gas-shell-outer" aria-hidden="true" />
          <div className="gas-shell gas-shell-mid" aria-hidden="true" />
          <div className="gas-shell gas-shell-inner" aria-hidden="true" />
          <div className="orb-core" id="orb-core">
            <div className="plasma-swirl" />
            <div className="plasma-swirl plasma-swirl-2" />
            <div className="orb-heart-glow" aria-hidden="true" />
            <div className="wave-bars">
              <span /><span /><span /><span /><span />
            </div>
          </div>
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
