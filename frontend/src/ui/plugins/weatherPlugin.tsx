/**
 * ATLAS HUD Plugin - Modale Meteo & Previsioni Integrate (`METEO`)
 *
 * Mostra condizioni meteo correnti, ricerca citta' con completamento automatico,
 * geolocalizzazione GPS, aggiornamento manuale e previsioni dei prossimi giorni
 * integrate direttamente nello stesso pannello modale.
 */

import { useEffect, useRef, useState, type FormEvent } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import type { WeatherSuggestion } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconMapPin, IconWeatherSun, WeatherSvgIcon, classifyWeatherCondition, getWeatherPhase } from "../icons";

// ============================================================================
// 1. Helper Formattazione Date Previsioni
// ============================================================================

function formatForecastDate(dateStr: string, idx: number): string {
  if (!dateStr) return `Giorno ${idx + 1}`;
  const parts = dateStr.split("-");
  if (parts.length !== 3) return dateStr;
  const d = new Date(Number(parts[0]), Number(parts[1]) - 1, Number(parts[2]));
  const ddmm = `${parts[2]}/${parts[1]}`;
  if (idx === 0) return `Oggi · ${ddmm}`;
  if (idx === 1) return `Domani · ${ddmm}`;
  const giorni = ["Dom", "Lun", "Mar", "Mer", "Gio", "Ven", "Sab"];
  return `${giorni[d.getDay()] || ""} · ${ddmm}`;
}

// ============================================================================
// 2. Componente Plugin Meteo
// ============================================================================

function WeatherModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  const {
    weather,
    weatherRefreshing,
    weatherLastUpdated,
    weatherError,
    refreshWeather,
    selectWeatherCity,
    selectWeatherSuggestion,
    useWeatherGps,
    suggestWeatherCities,
  } = useAtlasPluginData();

  const [searchOpen, setSearchOpen] = useState(false);
  const [cityQuery, setCityQuery] = useState("");
  const [suggestions, setSuggestions] = useState<WeatherSuggestion[]>([]);
  const timerRef = useRef<number | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const weatherOkRef = useRef(false);
  weatherOkRef.current = Boolean(weather?.ok);
  const refreshWeatherRef = useRef(refreshWeather);
  refreshWeatherRef.current = refreshWeather;

  useEffect(() => {
    if (!isOpen) {
      setSearchOpen(false);
      setSuggestions([]);
      return;
    }
    // Ritenta al massimo una volta all'apertura se mancano dati validi, evitando loop reattivi su weather.ok === false
    if (!weatherOkRef.current) {
      void refreshWeatherRef.current();
    }
  }, [isOpen]);

  useEffect(() => {
    if (searchOpen) {
      searchInputRef.current?.focus();
    }
  }, [searchOpen]);

  const handleQueryChange = (val: string) => {
    setCityQuery(val);
    if (timerRef.current) window.clearTimeout(timerRef.current);
    const q = val.trim();
    if (q.length < 2) {
      setSuggestions([]);
      return;
    }
    timerRef.current = window.setTimeout(async () => {
      try {
        const list = await suggestWeatherCities(q);
        setSuggestions(list || []);
      } catch {
        setSuggestions([]);
      }
    }, 280);
  };

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const city = cityQuery.trim();
    if (!city) return;
    setCityQuery("");
    setSuggestions([]);
    setSearchOpen(false);
    await selectWeatherCity(city);
  };

  const phase = getWeatherPhase();
  const condition = classifyWeatherCondition(weather?.weather_code, weather?.desc || "");
  const cityLabel = weather?.citta || "--";
  const isGpsLocation = Boolean(weather?.gps);
  const forecast = weather?.forecast || [];

  const updatedLabel = weatherLastUpdated
    ? new Date(weatherLastUpdated).toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" })
    : null;

  return (
    <DraggableModal
      id="weather-modal"
      cardId="weather-card"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="card-weather"
      headerClassName="weather-card-header"
      title={
        <div className="weather-title-group">
          <span className="card-title-ico">
            <IconWeatherSun />
            METEO
          </span>
          <span className="weather-city-sub" id="weather-city">
            {isGpsLocation && <IconMapPin className="ui-ico weather-gps-ico" />}
            <span>{cityLabel}</span>
          </span>
        </div>
      }
      headerActions={
        <div className="weather-header-actions">
          <button
            type="button"
            className={`small-btn${weatherRefreshing ? " is-refreshing" : ""}`}
            id="btn-weather-refresh"
            title="Aggiorna meteo"
            disabled={weatherRefreshing}
            onClick={() => {
              void refreshWeather();
            }}
          >
            <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
              <path d="M21 12a9 9 0 1 1-2.64-6.36" />
              <polyline points="21 3 21 9 15 9" />
            </svg>
          </button>
          <button
            type="button"
            className="small-btn"
            id="btn-weather-gps"
            title="Usa posizione GPS"
            onClick={() => {
              setSuggestions([]);
              setSearchOpen(false);
              useWeatherGps();
            }}
          >
            <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
              <path d="M20 10c0 6-8 12-8 12s-8-6-8-12a8 8 0 0 1 16 0Z" />
              <circle cx="12" cy="10" r="3" />
            </svg>
          </button>
          <button
            type="button"
            className="small-btn"
            id="btn-toggle-weather-search"
            title="Cambia località"
            onClick={() => {
              setSearchOpen((prev) => !prev);
              setSuggestions([]);
            }}
          >
            <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
              <circle cx="11" cy="11" r="8" />
              <line x1="21" y1="21" x2="16.65" y2="16.65" />
            </svg>
          </button>
        </div>
      }
    >
      <div className="weather-modal-body">
        {searchOpen && (
          <div className="weather-search-wrapper" id="weather-search-wrapper">
            <form className="weather-search-row" id="weather-search-form" onSubmit={handleSubmit}>
              <input
                ref={searchInputRef}
                type="text"
                id="weather-city-input"
                placeholder="Cerca città (es. Milano)..."
                value={cityQuery}
                onChange={(e) => handleQueryChange(e.target.value)}
                autoComplete="off"
              />
              <button type="submit" className="small-btn">OK</button>
            </form>
            {suggestions.length > 0 && (
              <ul className="weather-suggestions" id="weather-suggestions">
                {suggestions.map((item, idx) => {
                  const dettagli = [item.admin1, item.country].filter(Boolean).join(", ");
                  const updatedLabel = weatherLastUpdated
    ? new Date(weatherLastUpdated).toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" })
    : null;

  return (
                    <li
                      key={`${item.name}-${item.lat}-${item.lon}-${idx}`}
                      onClick={() => {
                        setCityQuery("");
                        setSuggestions([]);
                        setSearchOpen(false);
                        selectWeatherSuggestion(item);
                      }}
                    >
                      <strong>{item.name}</strong>
                      {dettagli && <small>{dettagli}</small>}
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
        )}

        <div className="weather-main">
          <div className="weather-main-left">
            <div className="weather-icon" id="weather-icon">
              <WeatherSvgIcon condition={condition} isNight={phase.isNight} />
            </div>
            <div className="weather-temp" id="weather-temp">
              {weather ? `${weather.temp_c}°C` : "--°C"}
            </div>
          </div>
          <div className="weather-desc-wrap">
            <div className="weather-desc" id="weather-desc">{weather?.desc || "Caricamento..."}</div>
            <div className="weather-phase-badge" id="weather-phase-badge">
              {updatedLabel ? `${phase.label} · Agg. ${updatedLabel}` : phase.label}
            </div>
          </div>
        </div>

        {(weatherError || (weather && !weather.ok)) && (
          <div className="settings-status err" role="status">
            {weatherError || "Servizio meteo temporaneamente non disponibile: verifica la connessione o premi Aggiorna."}
          </div>
        )}

        <div className="mini-metrics">
          <div className="mini-box">
            <small className="mini-lbl-ico">PERCEPITA</small>
            <strong id="weather-feels">{weather ? `${weather.feels_like_c}°C` : "--°C"}</strong>
          </div>
          <div className="mini-box">
            <small className="mini-lbl-ico">UMIDITÀ</small>
            <strong id="weather-hum">{weather ? `${weather.humidity}%` : "--%"}</strong>
          </div>
          <div className="mini-box">
            <small className="mini-lbl-ico">VENTO</small>
            <strong id="weather-wind">{weather ? `${weather.wind_kmph} km/h` : "-- km/h"}</strong>
          </div>
        </div>

        <div className="weather-forecast-section">
          <div className="weather-forecast-title">PREVISIONI PROSSIMI GIORNI</div>
          <ul className="voice-list weather-forecast-list" id="forecast-list">
            {forecast.length === 0 ? (
              <li className="memory-empty">
                {weather ? "Previsioni non disponibili al momento." : "Caricamento previsioni in corso..."}
              </li>
            ) : (
              forecast.map((day, idx) => (
                <li key={`${day.date}-${idx}`} className="voice-item forecast-item">
                  <div className="forecast-icon">
                    <WeatherSvgIcon condition={classifyWeatherCondition(day.weather_code, day.desc)} isNight={false} />
                  </div>
                  <div className="saved-chat-info">
                    <span className="saved-chat-title">{formatForecastDate(day.date, idx)}</span>
                    <small className="saved-chat-meta">
                      {`${day.desc || "--"} · 💧 ${day.rain_chance || 0}% · 💨 ${day.wind_kmph || "--"} km/h`}
                    </small>
                  </div>
                  <div className="forecast-temps">{`${day.min_c}° / ${day.max_c}°`}</div>
                </li>
              ))
            )}
          </ul>
        </div>
      </div>
    </DraggableModal>
  );
}

// ============================================================================
// 3. Definizione Plugin
// ============================================================================

export const weatherPlugin: AtlasPluginDefinition = {
  id: "weather",
  title: "Meteo",
  description: "Condizioni meteo correnti, GPS e previsioni estese",
  slot: "modal",
  order: 30,
  showInWidgetsMenu: true,
  icon: <IconWeatherSun />,
  render: WeatherModalPlugin,
};
