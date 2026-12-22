/**
 * ATLAS HUD Frontend — Libreria Icone Vettoriali SVG & Helper Atmosfera Meteo
 *
 * @module ui/icons
 *
 * @description
 * Centralizza tutti i simboli grafici vettoriali inline dell'HUD senza dipendere
 * da icon-font o CDN esterni (garantendo funzionamento 100% offline, zero layout shift
 * e adattamento cromatico automatico tramite `currentColor` su temi Scuro/Chiaro).
 *
 * Sezioni organizzate:
 * 1. **Helper & Icona Meteo**: classificazione dei codici World Weather Online (WWO)
 *    e descrizioni testuali italiane/inglesi, determinazione fase del giorno (`alba`..`notte`),
 *    emoji compatta per `#weather-mini` e componente SVG multi-gradiente `WeatherSvgIcon`.
 * 2. **Icone HUD Riutilizzabili**: navigazione menu Widget/Sistema, notifiche, controlli
 *    finestra, hardware, backup e modalità TV.
 * 3. **Icone Azioni Messaggi Chat**: toolbar inline e menu contestuale (`...`) per copia,
 *    modifica, feedback, fork conversazione, sintesi TTS, export Markdown/PDF e badge
 *    provider/dispositivo.
 *
 * Accessibilità (WCAG) & Sicurezza SVG:
 * - Le icone puramente decorative usano `aria-hidden="true"` poiché l'etichetta semantica
 *   è fornita dal pulsante genitore (`title` / `aria-label` o testo visibile).
 * - `WeatherSvgIcon` genera ID univoci per `<radialGradient>` e `<linearGradient>` via
 *   `React.useId()` (depurato dai `:`), evitando collisioni DOM quando più icone meteo
 *   sono montate contemporaneamente.
 */

import { useId } from "react";

// ============================================================================
// 1. Helper Classificazione & Fase Giorno Meteo
// ============================================================================

/** Categoria grafica normalizzata usata per selezionare icona SVG ed emoji meteo. */
export type WeatherCondition =
  | "clear"
  | "partly-cloudy"
  | "cloudy"
  | "rain"
  | "storm"
  | "snow"
  | "fog";

/** Fascia oraria della giornata usata per commutare variante diurna/notturna (sole vs luna). */
export interface WeatherPhase {
  /** Identificativo della fascia oraria (`alba`, `mattina`, `pomeriggio`, `sera`, `notte`). */
  id: "alba" | "mattina" | "pomeriggio" | "sera" | "notte";
  /** Etichetta leggibile in italiano. */
  label: string;
  /** `true` durante sera/notte (dalle 17:30 alle 05:29 ora locale). */
  isNight: boolean;
}

/**
 * Determina la fascia oraria locale corrente per adattare la resa grafica sole/luna.
 *
 * Soglie in minuti dalla mezzanotte:
 * - `05:30–08:29` → alba (giorno)
 * - `08:30–12:29` → mattina (giorno)
 * - `12:30–17:29` → pomeriggio (giorno)
 * - `17:30–20:29` → sera (notte)
 * - `20:30–05:29` → notte (notte)
 *
 * @param date Istante di riferimento (default: ora locale corrente).
 * @returns Oggetto {@link WeatherPhase} con id, etichetta e flag `isNight`.
 */
export function getWeatherPhase(date = new Date()): WeatherPhase {
  const mins = date.getHours() * 60 + date.getMinutes();
  if (mins >= 330 && mins < 510) return { id: "alba", label: "Alba", isNight: false };
  if (mins >= 510 && mins < 750) return { id: "mattina", label: "Mattina", isNight: false };
  if (mins >= 750 && mins < 1050) return { id: "pomeriggio", label: "Pomeriggio", isNight: false };
  if (mins >= 1050 && mins < 1230) return { id: "sera", label: "Sera", isNight: true };
  return { id: "notte", label: "Notte", isNight: true };
}

/**
 * Classifica il codice numerico WWO (World Weather Online) o, in fallback, la descrizione
 * testuale italiana/inglese in una delle 7 condizioni grafiche supportate dall'HUD.
 *
 * L'ordine di valutazione va dal fenomeno più critico/specifico (`storm` → `snow` → `rain`
 * → `fog` → `cloudy` → `partly-cloudy`) fino al caso predefinito `clear`.
 *
 * @param weatherCode Codice WWO numerico o stringa numerica opzionale.
 * @param desc Descrizione testuale del meteo fornita dal provider.
 * @returns Categoria grafica {@link WeatherCondition}.
 */
export function classifyWeatherCondition(weatherCode?: string | number, desc = ""): WeatherCondition {
  const code = Number(weatherCode);
  const d = (desc || "").toLowerCase();
  if ([200, 386, 389, 392, 395].includes(code) || d.includes("temporal") || d.includes("thunder")) {
    return "storm";
  }
  if (
    [179, 227, 230, 323, 326, 329, 332, 335, 338, 368, 371, 374, 377].includes(code)
    || d.includes("neve")
    || d.includes("snow")
  ) {
    return "snow";
  }
  if (
    [176, 263, 266, 281, 284, 293, 296, 299, 302, 305, 308, 311, 314, 317, 320, 353, 356, 359, 362, 365].includes(code)
    || d.includes("piogg")
    || d.includes("rovesc")
    || d.includes("rain")
    || d.includes("drizzle")
  ) {
    return "rain";
  }
  if ([143, 248, 260].includes(code) || d.includes("nebbi") || d.includes("foschi") || d.includes("fog") || d.includes("mist")) {
    return "fog";
  }
  if ([119, 122].includes(code) || d.includes("nuvolos") || d.includes("copert") || d.includes("overcast")) {
    return "cloudy";
  }
  if (code === 116 || d.includes("poco nuvol") || d.includes("parzial") || d.includes("partly")) {
    return "partly-cloudy";
  }
  return "clear";
}

/**
 * Restituisce l'emoji sintetica mostrata nella pillola meteo compatta `#weather-mini`.
 *
 * @param condition Categoria atmosferica classificata.
 * @param isNight `true` per sostituire sole/parzialmente nuvoloso con variante notturna.
 * @returns Singola emoji rappresentativa.
 */
export function getWeatherMiniEmoji(condition: WeatherCondition, isNight: boolean): string {
  if (condition === "clear") return isNight ? "🌙" : "☀️";
  if (condition === "partly-cloudy") return isNight ? "☁️" : "⛅";
  if (condition === "cloudy") return "☁️";
  if (condition === "rain") return "🌧️";
  if (condition === "storm") return "⛈️";
  if (condition === "snow") return "❄️";
  return "🌫️";
}

/**
 * Renderizza l'icona meteo SVG vettoriale ad alta definizione (viewBox `64×64`)
 * utilizzando ID gradiente univoci generati via `useId()` per istanza.
 *
 * @param props Condizione atmosferica e flag notturno.
 */
export function WeatherSvgIcon({ condition, isNight }: { condition: WeatherCondition; isNight: boolean }) {
  // Rimozione dei `:` generati da React 19 `useId()` per garantire compatibilità con i selettori CSS `url(#...)`.
  const uid = useId().replace(/:/g, "");
  const sunId = `sun-${uid}`;
  const cloudId = `cloud-${uid}`;
  const darkCloudId = `dcloud-${uid}`;

  // Sagoma nuvola riutilizzata per le varianti nuvoloso, pioggia, temporale, neve e nebbia.
  const cloudPath = (fill: string) => (
    <path d="M18 46h28a10 10 0 0 0 1-20 13 13 0 0 0-25-3 9 9 0 0 0-4 23z" fill={fill} />
  );

  return (
    <svg viewBox="0 0 64 64" aria-hidden="true">
      <defs>
        <radialGradient id={sunId} cx="40%" cy="35%">
          <stop offset="0%" stopColor="#fef08a" />
          <stop offset="60%" stopColor="#f59e0b" />
          <stop offset="100%" stopColor="#d97706" />
        </radialGradient>
        <linearGradient id={cloudId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="#f8fafc" />
          <stop offset="100%" stopColor="#94a3b8" />
        </linearGradient>
        <linearGradient id={darkCloudId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="#94a3b8" />
          <stop offset="100%" stopColor="#475569" />
        </linearGradient>
      </defs>

      {condition === "clear" && isNight && (
        <>
          <path d="M36 14a16 16 0 1 0 18 22 13 13 0 0 1-18-22z" fill="#e2e8f0" stroke="#bae6fd" strokeWidth="1" />
          <circle cx="48" cy="16" r="1.6" fill="#fff" />
          <circle cx="16" cy="20" r="1.2" fill="#bae6fd" />
        </>
      )}

      {condition === "clear" && !isNight && (
        <>
          <g stroke="#fbbf24" strokeWidth="2.4" strokeLinecap="round">
            <line x1="32" y1="9" x2="32" y2="14" />
            <line x1="32" y1="50" x2="32" y2="55" />
            <line x1="9" y1="32" x2="14" y2="32" />
            <line x1="50" y1="32" x2="55" y2="32" />
            <line x1="16" y1="16" x2="20" y2="20" />
            <line x1="44" y1="44" x2="48" y2="48" />
            <line x1="48" y1="16" x2="44" y2="20" />
            <line x1="20" y1="44" x2="16" y2="48" />
          </g>
          <circle cx="32" cy="32" r="13" fill={`url(#${sunId})`} />
        </>
      )}

      {condition === "partly-cloudy" && (
        <>
          {isNight
            ? <path d="M40 10a11 11 0 1 0 12 15 9 9 0 0 1-12-15z" fill="#e2e8f0" />
            : <circle cx="42" cy="22" r="9.5" fill={`url(#${sunId})`} />}
          {cloudPath(`url(#${cloudId})`)}
        </>
      )}

      {condition === "cloudy" && (
        <>
          {cloudPath(`url(#${darkCloudId})`)}
          <g transform="translate(4,4)">{cloudPath(`url(#${cloudId})`)}</g>
        </>
      )}

      {condition === "rain" && (
        <>
          {cloudPath(`url(#${darkCloudId})`)}
          <g stroke="#38bdf8" strokeWidth="2.5" strokeLinecap="round">
            <line x1="22" y1="49" x2="19" y2="57" />
            <line x1="32" y1="49" x2="29" y2="57" />
            <line x1="42" y1="49" x2="39" y2="57" />
          </g>
        </>
      )}

      {condition === "storm" && (
        <>
          {cloudPath(`url(#${darkCloudId})`)}
          <polygon points="33,44 25,54 31,54 28,62 39,50 33,50" fill="#facc15" />
        </>
      )}

      {condition === "snow" && (
        <>
          {cloudPath(`url(#${cloudId})`)}
          <g fill="#e0f2fe">
            <circle cx="22" cy="52" r="2.3" />
            <circle cx="32" cy="55" r="2.5" />
            <circle cx="42" cy="52" r="2.3" />
          </g>
        </>
      )}

      {condition === "fog" && (
        <>
          {cloudPath(`url(#${darkCloudId})`)}
          <g stroke="#cbd5e1" strokeWidth="2.4" strokeLinecap="round">
            <line x1="14" y1="51" x2="50" y2="51" />
            <line x1="18" y1="57" x2="46" y2="57" />
          </g>
        </>
      )}
    </svg>
  );
}

// ============================================================================
// 2. Icone SVG HUD Riutilizzabili (Navigazione, Controlli & Sistema)
// ============================================================================
// Tutte le icone di questa sezione usano viewBox 24×24, stroke in `currentColor`
// e classe `.ui-ico` per dimensionamento uniforme tramite variabili CSS HUD.

/** Icona di chiusura (`X`) usata in modali, toast e pulsante chiusura chat/finestra. */
export function IconClose() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <line x1="18" y1="6" x2="6" y2="18" />
      <line x1="6" y1="6" x2="18" y2="18" />
    </svg>
  );
}

/** Icona campana notifiche per il trigger del Centro Notifiche & Briefing. */
export function IconBell() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9" />
      <path d="M13.73 21a2 2 0 0 1-3.46 0" />
    </svg>
  );
}

/** Icona griglia 2×2 per il menu principale Widget & Sistema. */
export function IconWidgetsGrid() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="3" y="3" width="7" height="7" rx="1.5" />
      <rect x="14" y="3" width="7" height="7" rx="1.5" />
      <rect x="14" y="14" width="7" height="7" rx="1.5" />
      <rect x="3" y="14" width="7" height="7" rx="1.5" />
    </svg>
  );
}

/** Icona hamburger (tre barre orizzontali) per menu compatti e drawer laterali. */
export function IconMenuLines() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <line x1="4" y1="6" x2="20" y2="6" />
      <line x1="4" y1="12" x2="20" y2="12" />
      <line x1="4" y1="18" x2="20" y2="18" />
    </svg>
  );
}

/** Icona tracciato elettrocardiogramma/impulso per telemetria e monitoraggio sistema. */
export function IconPulse() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <polyline points="22 12 18 12 15 21 9 3 6 12 2 12" />
    </svg>
  );
}

/** Icona sole e nuvola monocromatica per voci di menu e intestazioni Meteo. */
export function IconWeatherSun() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <path d="M12 2v2M4.93 4.93l1.41 1.41M20 12h2M19.07 4.93l-1.41 1.41M15.947 12.65a4 4 0 0 0-5.925-4.128" />
      <path d="M13 22H7a5 5 0 1 1 4.9-6H13a3 3 0 0 1 0 6Z" />
    </svg>
  );
}

/** Icona documento/foglio con righe per Appunti e Annotazioni di memoria. */
export function IconNotes() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z" />
      <polyline points="14 2 14 8 20 8" />
      <line x1="8" y1="13" x2="16" y2="13" />
      <line x1="8" y1="17" x2="13" y2="17" />
    </svg>
  );
}

/** Icona tavolozza colori per il pannello Aspetto e personalizzazione tema HUD. */
export function IconPalette() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <circle cx="13.5" cy="6.5" r=".5" fill="currentColor" />
      <circle cx="17.5" cy="10.5" r=".5" fill="currentColor" />
      <circle cx="8.5" cy="7.5" r=".5" fill="currentColor" />
      <circle cx="6.5" cy="12.5" r=".5" fill="currentColor" />
      <path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.926 0 1.648-.746 1.648-1.688 0-.437-.18-.835-.437-1.125-.29-.289-.438-.652-.438-1.125a1.64 1.64 0 0 1 1.668-1.668h1.996c3.051 0 5.555-2.503 5.555-5.554C21.965 6.012 17.461 2 12 2z" />
    </svg>
  );
}

/** Icona microfono per impostazioni Voci TTS e attivazione dettatura. */
export function IconMic() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z" />
      <path d="M19 10v2a7 7 0 0 1-14 0v-2" />
      <line x1="12" y1="19" x2="12" y2="22" />
    </svg>
  );
}

/** Icona chiave per configurazione Chiavi API e segreti Vault. */
export function IconKey() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <circle cx="7.5" cy="15.5" r="5.5" />
      <path d="m21 2-9.6 9.6" />
      <path d="m15.5 7.5 3 3L22 7l-3-3" />
    </svg>
  );
}

/** Icona televisore con antenne per il toggle della modalità TV D-pad. */
export function IconTv() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <rect x="2" y="7" width="20" height="14" rx="2" />
      <polyline points="17 2 12 7 7 2" />
    </svg>
  );
}

/** Icona freccia circolare per rigenerazione risposta, refresh e avvio automatico. */
export function IconRefresh() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
      <path d="M21 12a9 9 0 1 1-2.64-6.36" />
      <polyline points="21 3 21 9 15 9" />
    </svg>
  );
}

/** Icona interruttore alimentazione per controlli stato/chiusura sessione. */
export function IconPower() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
      <path d="M18.36 6.64a9 9 0 1 1-12.73 0" />
      <line x1="12" y1="2" x2="12" y2="12" />
    </svg>
  );
}

/** Icona cestino per svuotamento notifiche o eliminazione elementi salvati. */
export function IconTrash() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <polyline points="3 6 5 6 21 6" />
      <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
    </svg>
  );
}

/** Icona tastiera per configurazione scorciatoia globale da tastiera Desktop. */
export function IconKeyboard() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="2" y="5" width="20" height="14" rx="2" />
      <line x1="6" y1="9" x2="6.01" y2="9" />
      <line x1="10" y1="9" x2="10.01" y2="9" />
      <line x1="14" y1="9" x2="14.01" y2="9" />
      <line x1="18" y1="9" x2="18.01" y2="9" />
      <line x1="6" y1="13" x2="6.01" y2="13" />
      <line x1="10" y1="13" x2="10.01" y2="13" />
      <line x1="14" y1="13" x2="14.01" y2="13" />
      <line x1="18" y1="13" x2="18.01" y2="13" />
      <line x1="7" y1="16" x2="17" y2="16" />
    </svg>
  );
}

/** Icona database cilindrico per la modale Memoria, Backup & Continuità E2EE. */
export function IconDatabase() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <ellipse cx="12" cy="5" rx="9" ry="3" />
      <path d="M3 5v14a9 3 0 0 0 18 0V5" />
      <path d="M3 12a9 3 0 0 0 18 0" />
    </svg>
  );
}

// ============================================================================
// 3. Icone Azioni Messaggi Chat & Integrazioni (Outline Minimal + Brand)
// ============================================================================
// Nota: le icone di brand Google e Microsoft mantengono i colori ufficiali RGB;
// tutte le altre ereditano `currentColor` dal tema attivo.

/** Icona copia negli appunti (due rettangoli sovrapposti). */
export function IconCopy() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="9" y="9" width="13" height="13" rx="2" />
      <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
    </svg>
  );
}

/** Icona spunta di conferma (es. testo copiato o invio modifica prompt). */
export function IconCheck() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <polyline points="20 6 9 17 4 12" />
    </svg>
  );
}

/** Icona matita per modifica inline di un prompt utente. */
export function IconEdit() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M12 20h9" />
      <path d="M16.5 3.5a2.12 2.12 0 1 1 3 3L7 19l-4 1 1-4Z" />
    </svg>
  );
}

/** Icona pollice in su per feedback positivo sulla risposta AI. */
export function IconThumbUp() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M7 10v12" />
      <path d="M15 5.88 14 10h5.83a2 2 0 0 1 1.92 2.56l-2.33 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.76a2 2 0 0 0 1.79-1.11L12 2a3.13 3.13 0 0 1 3 3.88Z" />
    </svg>
  );
}

/** Icona pollice in giù per feedback negativo/migliorabile sulla risposta AI. */
export function IconThumbDown() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M17 14V2" />
      <path d="M9 18.12 10 14H4.17a2 2 0 0 1-1.92-2.56l2.33-8A2 2 0 0 1 6.5 2H20a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-2.76a2 2 0 0 0-1.79 1.11L12 22a3.13 3.13 0 0 1-3-3.88Z" />
    </svg>
  );
}

/** Icona ellissi orizzontali (`...`) per aprire il menu azioni secondarie del messaggio. */
export function IconMoreHorizontal() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <circle cx="5" cy="12" r="1.8" />
      <circle cx="12" cy="12" r="1.8" />
      <circle cx="19" cy="12" r="1.8" />
    </svg>
  );
}

/** Icona diramazione/branch per la creazione di una nuova chat dal messaggio selezionato (`fork`). */
export function IconBranch() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="6" cy="6" r="3" />
      <circle cx="6" cy="18" r="3" />
      <circle cx="18" cy="9" r="3" />
      <path d="M6 9v6" />
      <path d="M9 18c4.5 0 6-2 9-6" />
    </svg>
  );
}

/** Icona altoparlante per la riproduzione vocale (TTS) del messaggio. */
export function IconSpeaker() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
      <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
      <path d="M19.07 4.93a10 10 0 0 1 0 14.14" />
    </svg>
  );
}

/** Icona busta email per condivisione rapida o bozza `mailto:`. */
export function IconMail() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="2" y="4" width="20" height="16" rx="2" />
      <path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7" />
    </svg>
  );
}

/** Icona collegamento per fonti web citate e visibilità link. */
export function IconLink() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" />
      <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />
    </svg>
  );
}

/** Icona download per esportare una risposta come file Markdown (`.md`). */
export function IconDownload() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
      <polyline points="7 10 12 15 17 10" />
      <line x1="12" y1="15" x2="12" y2="3" />
    </svg>
  );
}

/** Icona stampante per conversione/stampa della risposta in PDF. */
export function IconPrinter() {
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <polyline points="6 9 6 2 18 2 18 9" />
      <path d="M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2" />
      <rect x="6" y="14" width="12" height="8" />
    </svg>
  );
}

// ============================================================================
// 4. Icone Contestuali, Provider & Plugin (Supporto `className` Opzionale)
// ============================================================================

/** Icona segnaposto geografico per posizione GPS e città meteo. */
export function IconMapPin({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M20 10c0 6-8 12-8 12s-8-6-8-12a8 8 0 0 1 16 0Z" />
      <circle cx="12" cy="10" r="3" />
    </svg>
  );
}

/** Icona calendario per eventi, agenda Workspace e briefing giornaliero. */
export function IconCalendar({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="3" y="4" width="18" height="18" rx="2" />
      <line x1="16" y1="2" x2="16" y2="6" />
      <line x1="8" y1="2" x2="8" y2="6" />
      <line x1="3" y1="10" x2="21" y2="10" />
    </svg>
  );
}

/** Logo vettoriale ufficiale Google policromatico per integrazioni OAuth Workspace. */
export function IconGoogle({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M21.8 12.23c0-.72-.06-1.41-.19-2.08H12v3.94h5.5a4.7 4.7 0 0 1-2.04 3.08v2.56h3.3c1.93-1.78 3.04-4.4 3.04-7.5Z"
        fill="#4285F4"
      />
      <path
        d="M12 22c2.76 0 5.07-.91 6.76-2.47l-3.3-2.56c-.91.61-2.08.98-3.46.98-2.66 0-4.92-1.8-5.73-4.22H2.86v2.64A10.2 10.2 0 0 0 12 22Z"
        fill="#34A853"
      />
      <path
        d="M6.27 13.73A6.13 6.13 0 0 1 5.95 12c0-.6.11-1.18.32-1.73V7.63H2.86A10.2 10.2 0 0 0 1.8 12c0 1.65.4 3.2 1.06 4.37l3.41-2.64Z"
        fill="#FBBC05"
      />
      <path
        d="M12 6.05c1.5 0 2.84.52 3.9 1.53l2.92-2.92C17.06 2.99 14.75 2 12 2A10.2 10.2 0 0 0 2.86 7.63l3.41 2.64C7.08 7.85 9.34 6.05 12 6.05Z"
        fill="#EA4335"
      />
    </svg>
  );
}

/** Logo vettoriale ufficiale Microsoft a 4 quadranti per integrazioni OAuth 365. */
export function IconMicrosoft({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <rect x="2.5" y="2.5" width="9" height="9" rx="1.2" fill="#F25022" />
      <rect x="12.5" y="2.5" width="9" height="9" rx="1.2" fill="#7FBA00" />
      <rect x="2.5" y="12.5" width="9" height="9" rx="1.2" fill="#00A4EF" />
      <rect x="12.5" y="12.5" width="9" height="9" rx="1.2" fill="#FFB900" />
    </svg>
  );
}

/** Icona smartphone per identificazione dispositivi mobili in continuità/handoff. */
export function IconSmartphone({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="6" y="2" width="12" height="20" rx="2.5" />
      <line x1="11" y1="18" x2="13" y2="18" />
    </svg>
  );
}

/** Icona computer portatile per identificazione dispositivi desktop. */
export function IconLaptop({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="3" y="4" width="18" height="12" rx="2" />
      <line x1="2" y1="20" x2="22" y2="20" />
    </svg>
  );
}

/** Icona scintille AI per Briefing, Guida iniziale e Richiamo rapido (`Ctrl+K`). */
export function IconSparkles({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z" />
      <path d="M5 19l.8 2.2L8 22l-2.2.8L5 25l-.8-2.2L2 22l2.2-.8L5 19z" transform="translate(0 -3) scale(0.75)" />
      <path d="M19 3l.7 1.8L21.5 5.5l-1.8.7L19 8l-.7-1.8-1.8-.7 1.8-.7L19 3z" />
    </svg>
  );
}

/** Icona casa per controlli Domotica e smart home. */
export function IconHome({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3 10.5L12 3l9 7.5" />
      <path d="M5 9.5V20a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V9.5" />
      <path d="M9.5 21v-6a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v6" />
    </svg>
  );
}

/** Icona ingranaggio per il sottomenu Sistema e preferenze globali. */
export function IconSettings({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z" />
    </svg>
  );
}

/** Icona informazione (`i` in un cerchio) per pannello Info di sistema. */
export function IconInfo({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="10" />
      <line x1="12" y1="16" x2="12" y2="12" />
      <line x1="12" y1="8" x2="12.01" y2="8" />
    </svg>
  );
}

/** Icona freccia destra (`>`) usata come indicatore di apertura sottomenu/flyout. */
export function IconChevronRight({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <polyline points="9 18 15 12 9 6" />
    </svg>
  );
}

/** Icona fotocamera per accesso rapido a Studio (fotocamera, OCR schermo e snippet). */
export function IconCamera({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z" />
      <circle cx="12" cy="13" r="4" />
    </svg>
  );
}

/** Icona cartellina con clip per gestione clipboard e snippet. */
export function IconClipboard({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2" />
      <rect x="8" y="2" width="8" height="4" rx="1" ry="1" />
    </svg>
  );
}

/** Icona cronometro per la pillola e le sessioni Modalità Focus. */
export function IconTimer({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="12" cy="13" r="8" />
      <path d="M12 9v4l2.5 2.5" />
      <path d="M9 2h6" />
      <line x1="12" y1="2" x2="12" y2="5" />
    </svg>
  );
}

/** Icona fumetto con righe per conversazioni, riepiloghi e messaggi. */
export function IconMessageSquare({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
      <line x1="8" y1="9" x2="16" y2="9" />
      <line x1="8" y1="13" x2="13" y2="13" />
    </svg>
  );
}

/** Icona scudo con spunta per sicurezza Vault, E2EE e Scudo Notifiche Focus. */
export function IconShield({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
      <polyline points="9 12 11 14 15 10" />
    </svg>
  );
}

/** Icona onde radio / segnale vocale continuo per il pulsante HUD "Live" (`Hey ATLAS`). */
export function IconLive({ className = "ui-ico" }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="2.2" fill="currentColor" stroke="none" />
      <path d="M8.5 15.5a5 5 0 0 1 0-7" />
      <path d="M15.5 8.5a5 5 0 0 1 0 7" />
      <path d="M5.6 18.4a9 9 0 0 1 0-12.8" />
      <path d="M18.4 5.6a9 9 0 0 1 0 12.8" />
    </svg>
  );
}
