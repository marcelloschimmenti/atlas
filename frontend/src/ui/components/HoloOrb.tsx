/**
 * ATLAS HUD Frontend - Nucleo Olografico, Indicatori Stato & Meteo
 *
 * Mostra l'orb centrale animato, gli indicatori espandibili Online/Offline e
 * Pronto!/Attenzione!/Errore ai lati del titolo ATLAS e il banner meteo
 * cliccabile.
 */

import { memo, useEffect, useState } from "react";
import type { OrbState, WeatherData } from "../../core/types";
import { classifyWeatherCondition, getWeatherMiniEmoji, getWeatherPhase } from "../icons";

// ============================================================================
// 1. Tipi Props HoloOrb
// ============================================================================

export interface HoloOrbProps {
  orbState: OrbState;
  orbLabel: string;
  aiOnline: boolean;
  healthLevel: "ok" | "warning" | "error";
  weather: WeatherData | null;
  onOpenWeather: () => void;
}

// ============================================================================
// 2. Componente HoloOrb
// ============================================================================

/** Renderizza la colonna centrale dell'HUD con nucleo, stato e meteo. */
export const HoloOrb = memo(function HoloOrb({
  orbState,
  orbLabel,
  aiOnline,
  healthLevel,
  weather,
  onOpenWeather,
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

  const weatherPhase = getWeatherPhase();
  const weatherCond = classifyWeatherCondition(weather?.weather_code, weather?.desc || "");
  const miniEmoji = getWeatherMiniEmoji(weatherCond, weatherPhase.isNight);
  const weatherMiniText = weather && weather.citta
    ? `${miniEmoji} ${weather.temp_c}°C ${weather.citta}`
    : "🌡️ --°C";

  return (
    <section className="center-col">
      <div className="orb-brand-group">
        <div
          className={`orb-wrapper${orbState === "active" ? " active" : orbState === "thinking" ? " thinking active" : ""}`}
          id="orb-wrapper"
        >
          <div className="ring ring-outer" />
          <div className="ring ring-mid" />
          <div className="ring ring-amber" />
          <div className="ring ring-inner" />
          <div className="orb-core" id="orb-core">
            <div className="plasma-swirl" />
            <div className="plasma-swirl plasma-swirl-2" />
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
      </div>

      <div className="core-info-group">
        <button
          type="button"
          className="weather-mini"
          id="weather-mini"
          title="Apri dettagli meteo e previsioni"
          onClick={onOpenWeather}
        >
          {weatherMiniText}
        </button>
      </div>
    </section>
  );
});
