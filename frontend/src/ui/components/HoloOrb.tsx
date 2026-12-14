/**
 * ATLAS HUD Frontend - Nucleo Olografico, Indicatori Stato & Selettore Modelli
 *
 * Mostra l'orb centrale animato, gli indicatori espandibili Online/Offline e
 * Pronto!/Attenzione!/Errore ai lati del titolo ATLAS, il banner meteo
 * cliccabile, il selettore modelli sincronizzato e il toggle ragionamento.
 */

import { memo, useEffect, useMemo, useRef, useState } from "react";
import type { ModelloAi, OrbState, WeatherData } from "../../core/types";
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
  models: ModelloAi[];
  modelsTitle: string;
  selectedUid: string;
  aiControlsEnabled: boolean;
  fastThinking: boolean;
  onOpenWeather: () => void;
  onSelectModel: (uid: string) => void;
  onToggleThinking: () => void;
}

// ============================================================================
// 2. Componente HoloOrb
// ============================================================================

/** Renderizza la colonna centrale dell'HUD con nucleo, stato e selettore AI. */
export const HoloOrb = memo(function HoloOrb({
  orbState,
  orbLabel,
  aiOnline,
  healthLevel,
  weather,
  models,
  modelsTitle,
  selectedUid,
  aiControlsEnabled,
  fastThinking,
  onOpenWeather,
  onSelectModel,
  onToggleThinking,
}: HoloOrbProps) {
  const [expandedSide, setExpandedSide] = useState<"none" | "left" | "right">("none");
  const [modelMenuOpen, setModelMenuOpen] = useState(false);
  const [menuStyle, setMenuStyle] = useState<React.CSSProperties>({});

  const pickerRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);

  const canEnablePicker = aiControlsEnabled && models.length > 0;

  // Raggruppa i modelli sincronizzati per provider preservando l'ordine
  const groupedModels = useMemo(() => {
    const map = new Map<string, { label: string; items: ModelloAi[] }>();
    for (const m of models) {
      const prov = m.provider || "gemini";
      const provLabel = m.provider_label || prov;
      if (!map.has(prov)) map.set(prov, { label: provLabel, items: [] });
      map.get(prov)!.items.push(m);
    }
    return Array.from(map.entries());
  }, [models]);

  const activeModel = useMemo(
    () => models.find((m) => m.uid === selectedUid) || models[0] || null,
    [models, selectedUid],
  );

  const selectedLabel = canEnablePicker && activeModel
    ? (activeModel.label && activeModel.label !== activeModel.id ? activeModel.label : activeModel.id)
    : "";

  const updateMenuPosition = () => {
    const trigger = triggerRef.current;
    if (!trigger) return;
    const rect = trigger.getBoundingClientRect();
    const margin = 10;
    const width = Math.min(Math.max(rect.width, 270), window.innerWidth - margin * 2);
    const spaceBelow = Math.max(0, window.innerHeight - rect.bottom - margin);
    const spaceAbove = Math.max(0, rect.top - margin);
    const openUpward = spaceBelow < 180 && spaceAbove > spaceBelow;
    const maxHeight = Math.max(120, Math.min(340, openUpward ? spaceAbove : spaceBelow));
    const left = Math.min(Math.max(margin, rect.left), Math.max(margin, window.innerWidth - width - margin));

    setMenuStyle({
      width: `${width}px`,
      left: `${left}px`,
      maxHeight: `${maxHeight}px`,
      top: openUpward ? "auto" : `${rect.bottom + 6}px`,
      bottom: openUpward ? `${window.innerHeight - rect.top + 6}px` : "auto",
    });
  };

  useEffect(() => {
    if (!canEnablePicker) setModelMenuOpen(false);
  }, [canEnablePicker]);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      const t = e.target as HTMLElement | null;
      if (t && !t.closest(".orb-indicator")) setExpandedSide("none");
      if (pickerRef.current && t && !pickerRef.current.contains(t)) {
        setModelMenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setExpandedSide("none");
        setModelMenuOpen(false);
      }
    };
    const onViewportChange = () => {
      if (modelMenuOpen) updateMenuPosition();
    };
    document.addEventListener("click", onDocClick);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", onViewportChange);
    window.addEventListener("scroll", onViewportChange, true);
    return () => {
      document.removeEventListener("click", onDocClick);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", onViewportChange);
      window.removeEventListener("scroll", onViewportChange, true);
    };
  }, [modelMenuOpen]);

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

        <div className="core-model-wrap">
          <div className={`model-picker${!canEnablePicker ? " is-disabled" : ""}${modelMenuOpen ? " open" : ""}`} id="model-picker" ref={pickerRef}>
            <button
              ref={triggerRef}
              type="button"
              className="model-picker-trigger"
              id="model-picker-trigger"
              aria-haspopup="listbox"
              aria-expanded={modelMenuOpen}
              aria-controls="model-picker-menu"
              title={modelsTitle}
              disabled={!canEnablePicker}
              onClick={(e) => {
                e.stopPropagation();
                if (!canEnablePicker) return;
                if (!modelMenuOpen) updateMenuPosition();
                setModelMenuOpen((prev) => !prev);
              }}
            >
              <span className="model-picker-label" id="model-picker-label">{selectedLabel}</span>
              <svg className="ui-ico model-picker-chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <polyline points="6 9 12 15 18 9" />
              </svg>
            </button>

            {modelMenuOpen && canEnablePicker && (
              <div
                ref={menuRef}
                className="model-picker-menu"
                id="model-picker-menu"
                role="listbox"
                aria-label="Modelli linguistici disponibili"
                style={menuStyle}
              >
                {groupedModels.map(([prov, group]) => (
                  <div key={prov} className="model-group" role="group" aria-label={group.label}>
                    <div className="model-group-header">{group.label}</div>
                    {group.items.map((m) => {
                      const displayName = m.label && m.label !== m.id ? m.label : m.id;
                      const isSel = m.uid === (activeModel?.uid || "");
                      return (
                        <button
                          key={m.uid}
                          type="button"
                          className={`model-option${isSel ? " selected" : ""}`}
                          role="option"
                          aria-selected={isSel}
                          onClick={(e) => {
                            e.stopPropagation();
                            setModelMenuOpen(false);
                            onSelectModel(m.uid);
                          }}
                        >
                          <span className="model-option-info">
                            <span className="model-option-name">{displayName}</span>
                            {m.label && m.label !== m.id && (
                              <span className="model-option-id">{m.id}</span>
                            )}
                          </span>
                          <svg className="model-option-check" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                            <polyline points="20 6 9 17 4 12" />
                          </svg>
                        </button>
                      );
                    })}
                  </div>
                ))}
              </div>
            )}
          </div>

          <button
            type="button"
            className={`small-btn thinking-toggle-btn${fastThinking ? "" : " deep-mode"}`}
            id="btn-thinking-mode"
            disabled={!aiControlsEnabled}
            title={
              !aiControlsEnabled
                ? "Inserisci almeno una chiave API per selezionare la modalità di ragionamento"
                : fastThinking
                  ? "Risposta rapida (clicca per passare a ragionamento profondo)"
                  : "Ragionamento profondo (clicca per passare a risposta rapida)"
            }
            aria-label="Alterna modalità risposta rapida o ragionamento profondo"
            onClick={onToggleThinking}
          >
            {fastThinking ? (
              <>
                <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                  <polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2" />
                </svg>
                <span className="btn-label">Rapido</span>
              </>
            ) : (
              <>
                <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                  <path d="M12 4.5a2.5 2.5 0 0 0-4.96-.46 2.5 2.5 0 0 0-1.98 3 2.5 2.5 0 0 0-1.32 4.24 3 3 0 0 0 .34 5.58 2.5 2.5 0 0 0 2.96 3.08A2.5 2.5 0 0 0 12 19.5V4.5Z" />
                  <path d="M12 4.5a2.5 2.5 0 0 1 4.96-.46 2.5 2.5 0 0 1 1.98 3 2.5 2.5 0 0 1 1.32 4.24 3 3 0 0 1-.34 5.58 2.5 2.5 0 0 1-2.96 3.08A2.5 2.5 0 0 1 12 19.5V4.5Z" />
                </svg>
                <span className="btn-label">Profondo</span>
              </>
            )}
          </button>
        </div>
      </div>
    </section>
  );
});
