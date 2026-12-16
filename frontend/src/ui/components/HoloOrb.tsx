/**
 * ATLAS HUD Frontend - Nucleo Olografico (`Variante 3C: Fluid Orbit`) & Indicatori Stato
 *
 * Mostra il nucleo cristallo-plasma animato avvolto dai due nastri orbitali
 * 3D fluidi ciano e oro con occlusione davanti/dietro la sfera e indicatori
 * espandibili Online/Offline e Pronto!/Attenzione!/Errore ai lati del titolo ATLAS.
 */

import { memo, useEffect, useId, useState } from "react";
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
// 2. Componente SVG Strati Orbitali 3D (Back & Front Occlusion)
// ============================================================================

function FluidOrbitRibbons({
  layer,
  uid,
}: {
  layer: "back" | "front";
  uid: string;
}) {
  const isFront = layer === "front";
  const clipGoldId = `${uid}-clip-gold-${layer}`;
  const clipCyanId = `${uid}-clip-cyan-${layer}`;
  const gradGoldId = `${uid}-grad-gold-${layer}`;
  const gradCyanId = `${uid}-grad-cyan-${layer}`;
  const glowFilterId = `${uid}-ribbon-glow-${layer}`;
  const clipY = isFront ? 150 : 0;

  return (
    <svg
      className={`orb-ribbons orb-ribbons-${layer}`}
      viewBox="0 0 300 300"
      aria-hidden="true"
    >
      <defs>
        <filter id={glowFilterId} x="-35%" y="-35%" width="170%" height="170%">
          <feGaussianBlur stdDeviation={isFront ? "3.2" : "2.6"} result="blur" />
          <feMerge>
            <feMergeNode in="blur" />
            <feMergeNode in="SourceGraphic" />
          </feMerge>
        </filter>

        <linearGradient id={gradGoldId} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stopColor="#fde68a" />
          <stop offset="45%" stopColor="#fbbf24" />
          <stop offset="100%" stopColor="#f59e0b" />
        </linearGradient>

        <linearGradient id={gradCyanId} x1="0%" y1="100%" x2="100%" y2="0%">
          <stop offset="0%" stopColor="#38bdf8" />
          <stop offset="50%" stopColor="#00e5ff" />
          <stop offset="100%" stopColor="#a5f3fc" />
        </linearGradient>

        <clipPath id={clipGoldId}>
          <rect x="0" y={clipY} width="300" height="150" />
        </clipPath>
        <clipPath id={clipCyanId}>
          <rect x="0" y={clipY} width="300" height="150" />
        </clipPath>
      </defs>

      {/* Nastro orbitale oro/ambra (alto-sx -> basso-dx) */}
      <g
        className="orb-ribbon-group orb-ribbon-gold"
        transform="rotate(28 150 150)"
      >
        <g clipPath={`url(#${clipGoldId})`}>
          <ellipse
            className="orb-ribbon-aura orb-ribbon-aura-gold"
            cx="150"
            cy="150"
            rx="126"
            ry="44"
          />
          <ellipse
            className="orb-ribbon-body"
            cx="150"
            cy="150"
            rx="126"
            ry="44"
            stroke={`url(#${gradGoldId})`}
            filter={`url(#${glowFilterId})`}
          />
          <ellipse
            className="orb-ribbon-strand"
            cx="150"
            cy="150"
            rx="123"
            ry="41"
            stroke="#fef3c7"
          />
          <ellipse
            className="orb-ribbon-flow orb-ribbon-flow-gold"
            cx="150"
            cy="150"
            rx="126"
            ry="44"
          />
        </g>
      </g>

      {/* Nastro orbitale ciano elettrico (basso-sx -> alto-dx) */}
      <g
        className="orb-ribbon-group orb-ribbon-cyan"
        transform="rotate(-26 150 150)"
      >
        <g clipPath={`url(#${clipCyanId})`}>
          <ellipse
            className="orb-ribbon-aura orb-ribbon-aura-cyan"
            cx="150"
            cy="150"
            rx="130"
            ry="46"
          />
          <ellipse
            className="orb-ribbon-body"
            cx="150"
            cy="150"
            rx="130"
            ry="46"
            stroke={`url(#${gradCyanId})`}
            filter={`url(#${glowFilterId})`}
          />
          <ellipse
            className="orb-ribbon-strand"
            cx="150"
            cy="150"
            rx="127"
            ry="43"
            stroke="#e0faff"
          />
          <ellipse
            className="orb-ribbon-flow orb-ribbon-flow-cyan"
            cx="150"
            cy="150"
            rx="130"
            ry="46"
          />
        </g>
      </g>
    </svg>
  );
}

// ============================================================================
// 3. Componente Principale HoloOrb
// ============================================================================

/** Renderizza la colonna centrale dell'HUD con nucleo Fluid Orbit 3D, indicatori stato e saluto. */
export const HoloOrb = memo(function HoloOrb({
  orbState,
  orbLabel,
  aiOnline,
  healthLevel,
  greeting = "",
  showGreeting = false,
}: HoloOrbProps) {
  const [expandedSide, setExpandedSide] = useState<"none" | "left" | "right">("none");
  const uid = useId().replace(/:/g, "");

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
          <div className="orb-stardust orb-stardust-far" aria-hidden="true" />
          <div className="orb-stardust orb-stardust-near" aria-hidden="true" />
          <FluidOrbitRibbons layer="back" uid={uid} />
          <div className="orb-sparks" aria-hidden="true">
            <span className="orb-spark orb-spark-1" />
            <span className="orb-spark orb-spark-2" />
            <span className="orb-spark orb-spark-3" />
            <span className="orb-spark orb-spark-4" />
          </div>
          <div className="orb-core" id="orb-core">
            <div className="orb-glass-specular" aria-hidden="true" />
            <div className="orb-inner-ring orb-inner-ring-gold" aria-hidden="true" />
            <div className="orb-inner-ring orb-inner-ring-cyan" aria-hidden="true" />
            <div className="plasma-swirl" />
            <div className="plasma-swirl plasma-swirl-2" />
            <div className="orb-heart-glow" aria-hidden="true" />
            <div className="wave-bars">
              <span /><span /><span /><span /><span />
            </div>
          </div>
          <FluidOrbitRibbons layer="front" uid={uid} />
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
