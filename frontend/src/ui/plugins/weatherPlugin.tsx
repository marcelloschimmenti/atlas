/**
 * ATLAS HUD Plugin — Modale Meteo & Previsioni Integrate (`METEO`)
 *
 * Ruolo del file:
 *   Registra nello slot `modal` del `PluginRegistry` il pannello meteo completo
 *   di ATLAS: condizioni attuali, temperatura percepita, umidità, vento, ricerca
 *   località con completamento automatico (debounced), acquisizione coordinate
 *   GPS, refresh manuale e previsioni multi-giorno.
 *
 * Architettura e flusso dati:
 *   - Tutto lo stato meteo persistito/cache (`weather`, `weatherRefreshing`,
 *     `weatherLastUpdated`, `weatherError`) e le relative azioni provengono da
 *     `useAtlasPluginData()`. Il plugin mantiene localmente solo lo stato effimero
 *     della barra di ricerca (`searchOpen`, `cityQuery`, `suggestions`).
 *   - All'apertura della modale, se la cache corrente non contiene dati validi
 *     (`weather.ok` falso o assente), esegue un solo tentativo automatico di
 *     refresh tramite ref stabilizzati così da evitare loop reattivi in caso di
 *     errore di rete persistente.
 *   - L'autocomplete invoca `suggestWeatherCities` con debounce di 280 ms per
 *     contenere le chiamate API esterne durante la digitazione.
 *
 * Dipendenze principali:
 *   - `DraggableModal`, iconografia SVG meteo (`WeatherSvgIcon`), classificatore
 *     codici WMO (`classifyWeatherCondition`) e fase giorno/notte (`getWeatherPhase`).
 *
 * Fallback e casi limite:
 *   - In assenza di risposta o con `weather.ok === false` mostra placeholder `--`
 *     e un banner di errore esplicito senza bloccare l'interazione.
 *   - Eventuali fallimenti nei suggerimenti di ricerca vengono silenziati
 *     svuotando semplicemente la tendina per non interrompere l'inserimento manuale.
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

/**
 * Formatta la data ISO (`YYYY-MM-DD`) di una voce di previsione in un'etichetta
 * leggibile in italiano per la lista multi-giorno.
 *
 * @param dateStr Data nel formato atteso `YYYY-MM-DD`.
 * @param idx Indice posizionale nella lista previsioni (`0` = Oggi, `1` = Domani).
 * @returns Etichetta formattata (es. `"Oggi · 22/12"`, `"Mar · 24/12"`), oppure
 *          un ripiego sicuro (`"Giorno N"` o la stringa originale) se il formato
 *          non è riconosciuto.
 */
function formatForecastDate(dateStr: string, idx: number): string {
  // Se manca la stringa data usa una numerazione progressiva 1-based.
  if (!dateStr) return `Giorno ${idx + 1}`;
  const parts = dateStr.split("-");
  // Accetta solo stringhe ISO a 3 segmenti; altrimenti restituisce il valore grezzo.
  if (parts.length !== 3) return dateStr;
  // In JavaScript il mese di `Date` è 0-based: sottrae 1 dal numero ISO.
  const d = new Date(Number(parts[0]), Number(parts[1]) - 1, Number(parts[2]));
  const ddmm = `${parts[2]}/${parts[1]}`;
  if (idx === 0) return `Oggi · ${ddmm}`;
  if (idx === 1) return `Domani · ${ddmm}`;
  // Array allineato alla convenzione `Date.getDay()` (0 = Domenica ... 6 = Sabato).
  const giorni = ["Dom", "Lun", "Mar", "Mer", "Gio", "Ven", "Sab"];
  return `${giorni[d.getDay()] || ""} · ${ddmm}`;
}

// ============================================================================
// 2. Componente Plugin Meteo
// ============================================================================

/**
 * Pannello modale principale per consultare e gestire il meteo corrente e futuro.
 *
 * @param props Proprietà standard iniettate dal `PluginRegistry`.
 * @param props.isOpen Indica se la modale è aperta.
 * @param props.onClose Callback per chiudere la modale.
 * @returns Elemento React della `DraggableModal` meteo.
 *
 * Effetti collaterali:
 *   - Al passaggio `isOpen -> true`, può innescare `refreshWeather()` se non vi è
 *     ancora un dato meteo valido in cache.
 *   - Al cambiamento del testo di ricerca pianifica un timer `window.setTimeout`
 *     per interrogare l'endpoint di suggerimento città.
 */
function WeatherModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  // Stato meteo condiviso (cache locale + errori + indicatori refresh) e azioni dal context ATLAS.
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

  // Stato UI effimero della ricerca località con tendina di autocompletamento.
  const [searchOpen, setSearchOpen] = useState(false);
  const [cityQuery, setCityQuery] = useState("");
  const [suggestions, setSuggestions] = useState<WeatherSuggestion[]>([]);
  // Timer di debounce per la ricerca città (evita richieste ad ogni tasto premuto).
  const timerRef = useRef<number | null>(null);
  // Riferimento all'input testo per assegnare il focus automatico all'apertura della barra.
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  // Ref sincronizzati a ogni render per leggere lo stato meteo e la funzione refresh
  // dentro l'effetto di apertura senza includerli nelle dipendenze (previene loop infiniti).
  const weatherOkRef = useRef(false);
  weatherOkRef.current = Boolean(weather?.ok);
  const refreshWeatherRef = useRef(refreshWeather);
  refreshWeatherRef.current = refreshWeather;

  useEffect(() => {
    if (!isOpen) {
      // Chiudendo la modale ripulisce lo stato temporaneo della barra di ricerca.
      setSearchOpen(false);
      setSuggestions([]);
      return;
    }
    // Ritenta al massimo una volta all'apertura se mancano dati validi, evitando loop reattivi su weather.ok === false
    if (!weatherOkRef.current) {
      void refreshWeatherRef.current();
    }
  }, [isOpen]);

  // Sposta il focus tastiera sull'input non appena la barra di ricerca viene aperta.
  useEffect(() => {
    if (searchOpen) {
      searchInputRef.current?.focus();
    }
  }, [searchOpen]);

  /**
   * Aggiorna la query di ricerca città e pianifica la richiesta di autocompletamento
   * con un debounce di 280 ms.
   * Per query più corte di 2 caratteri non effettua chiamate e svuota i suggerimenti.
   *
   * @param val Valore attuale del campo di testo città.
   */
  const handleQueryChange = (val: string) => {
    setCityQuery(val);
    // Annulla eventuale richiesta precedente ancora in attesa.
    if (timerRef.current) window.clearTimeout(timerRef.current);
    const q = val.trim();
    if (q.length < 2) {
      setSuggestions([]);
      return;
    }
    // Interroga il backend solo dopo una breve pausa nella digitazione.
    timerRef.current = window.setTimeout(async () => {
      try {
        const list = await suggestWeatherCities(q);
        setSuggestions(list || []);
      } catch {
        // Fallback silenzioso: in caso di errore mostra semplicemente nessun suggerimento.
        setSuggestions([]);
      }
    }, 280);
  };

  /**
   * Invia manualmente la città digitata (tasto OK o Invio) senza selezionare
   * una voce dalla tendina, richiude la ricerca e aggiorna il meteo.
   *
   * @param e Evento submit del form di ricerca.
   */
  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const city = cityQuery.trim();
    if (!city) return;
    setCityQuery("");
    setSuggestions([]);
    setSearchOpen(false);
    await selectWeatherCity(city);
  };

  // Deriva icona, fase giorno/notte (per resa visiva coerente) e campi di ripiego per la UI.
  const phase = getWeatherPhase();
  const condition = classifyWeatherCondition(weather?.weather_code, weather?.desc || "");
  const cityLabel = weather?.citta || "--";
  const isGpsLocation = Boolean(weather?.gps);
  const forecast = weather?.forecast || [];

  // Converte il timestamp dell'ultimo aggiornamento riuscito in orario locale HH:MM.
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
          {/* Azione 1: aggiornamento manuale immediato della cache meteo */}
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
          {/* Azione 2: richiede le coordinate GPS correnti e chiude eventuale ricerca aperta */}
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
          {/* Azione 3: apre/chiude il box di ricerca città manuale */}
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
        {/* Barra di ricerca località con elenco suggerimenti geocodificati */}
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
                  // Compone la riga secondaria (regione, nazione) omettendo eventuali campi assenti.
                  const dettagli = [item.admin1, item.country].filter(Boolean).join(", ");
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

        {/* Riepilogo principale: icona SVG animata/tematica, temperatura e badge fase/aggiornamento */}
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

        {/* Avviso inline se il servizio meteo restituisce errore o la cache risulta non valida */}
        {(weatherError || (weather && !weather.ok)) && (
          <div className="settings-status err" role="status">
            {weatherError || "Servizio meteo temporaneamente non disponibile: verifica la connessione o premi Aggiorna."}
          </div>
        )}

        {/* Metriche secondarie rapide: percepita, umidità relativa e velocità del vento */}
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

        {/* Qualità dell'aria e pollini (Open-Meteo Air Quality API, 100% gratuito, zero chiavi) */}
        {weather?.air_quality && (
          <div className="mini-metrics" id="weather-air-quality-box" style={{ marginTop: 8 }}>
            <div className="mini-box">
              <small className="mini-lbl-ico">ARIA (AQI EU)</small>
              <strong>
                {weather.air_quality.european_aqi != null
                  ? `${weather.air_quality.european_aqi} · ${weather.air_quality.label}`
                  : weather.air_quality.label}
              </strong>
            </div>
            <div className="mini-box">
              <small className="mini-lbl-ico">PM2.5 / PM10</small>
              <strong>
                {`${weather.air_quality.pm2_5?.toFixed(1) ?? "--"} / ${weather.air_quality.pm10?.toFixed(1) ?? "--"}`}
              </strong>
            </div>
            <div className="mini-box">
              <small className="mini-lbl-ico">POLLINI</small>
              <strong>{weather.air_quality.pollen_label}</strong>
            </div>
          </div>
        )}

        {/* Previsioni estese giornaliere integrate (usa sempre icona diurna `isNight={false}`) */}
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

/**
 * Definizione del plugin "Meteo" registrata nel `PluginRegistry`.
 * - `slot: "modal"`: aperto come pannello draggabile.
 * - `order: 30`: ordinamento nel catalogo widget/modali.
 * - `showInWidgetsMenu: true`: esposto direttamente nel menu widget dell'HUD.
 */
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
