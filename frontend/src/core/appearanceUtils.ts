/**
 * ATLAS HUD Frontend - Utilità & Helper Modalità Tema (Alba / Tramonto)
 *
 * Isola tipi e funzioni pure di calcolo del tema così `App.tsx` può applicare
 * l'aspetto salvato senza importare staticamente il componente modale.
 */

// ============================================================================
// 1. Tipi Configurazione Aspetto & Orari Solari
// ============================================================================

export interface AppearanceConfig {
  modeId: string;
  colorId: string;
  fontId: string;
}

export interface SunSchedule {
  sunrise?: string | null;
  sunset?: string | null;
}

// ============================================================================
// 2. Helper Calcolo Alba / Tramonto & Normalizzazione Tema
// ============================================================================

/** Estrae i minuti dalla mezzanotte da una stringa ISO Open-Meteo (`YYYY-MM-DDTHH:MM`) o `HH:MM`. */
function parseMinutesOfDay(raw?: string | null): number | null {
  if (!raw) return null;
  const match = raw.match(/(?:T|\b)(\d{1,2}):(\d{2})/);
  if (!match) return null;
  const hours = Number(match[1]);
  const mins = Number(match[2]);
  if (!Number.isFinite(hours) || !Number.isFinite(mins)) return null;
  if (hours < 0 || hours > 23 || mins < 0 || mins > 59) return null;
  return hours * 60 + mins;
}

/** Formatta i minuti dalla mezzanotte nel formato leggibile `HH:MM`. */
function formatMinutesHHMM(mins: number): string {
  const clamped = ((Math.round(mins) % 1440) + 1440) % 1440;
  const hh = String(Math.floor(clamped / 60)).padStart(2, "0");
  const mm = String(clamped % 60).padStart(2, "0");
  return `${hh}:${mm}`;
}

/** Calcola la finestra alba/tramonto usando Open-Meteo se disponibile, oppure una stima stagionale locale. */
export function resolveSunWindow(
  sun?: SunSchedule | null,
  now = new Date(),
): { sunriseMin: number; sunsetMin: number; sunriseLabel: string; sunsetLabel: string; isExact: boolean } {
  const parsedSunrise = parseMinutesOfDay(sun?.sunrise);
  const parsedSunset = parseMinutesOfDay(sun?.sunset);
  if (parsedSunrise !== null && parsedSunset !== null && parsedSunrise < parsedSunset) {
    return {
      sunriseMin: parsedSunrise,
      sunsetMin: parsedSunset,
      sunriseLabel: formatMinutesHHMM(parsedSunrise),
      sunsetLabel: formatMinutesHHMM(parsedSunset),
      isExact: true,
    };
  }

  // Fallback stagionale astronomico approssimato (~42°N) in base al giorno dell'anno
  const startOfYear = new Date(now.getFullYear(), 0, 0);
  const dayOfYear = Math.floor((now.getTime() - startOfYear.getTime()) / 86_400_000);
  const cosVal = Math.cos(((dayOfYear - 172) * 2 * Math.PI) / 365);
  const sunriseMin = Math.round(395 - 65 * cosVal);
  const sunsetMin = Math.round(1125 + 100 * cosVal);
  return {
    sunriseMin,
    sunsetMin,
    sunriseLabel: formatMinutesHHMM(sunriseMin),
    sunsetLabel: formatMinutesHHMM(sunsetMin),
    isExact: false,
  };
}

/** Normalizza i valori di `modo_tema` migrando la vecchia opzione `"sistema"` ad `"auto"`. */
export function normalizeThemeModeId(modeId?: string | null): "chiaro" | "scuro" | "auto" {
  if (modeId === "chiaro") return "chiaro";
  if (modeId === "auto" || modeId === "sistema") return "auto";
  return "scuro";
}

/** Determina se la modalità chiara è attiva in base alla scelta utente o alla finestra alba/tramonto. */
export function isLightModeActive(
  modeId: string,
  sun?: SunSchedule | null,
  now = new Date(),
): boolean {
  if (modeId === "chiaro") return true;
  if (modeId === "auto" || modeId === "sistema") {
    const { sunriseMin, sunsetMin } = resolveSunWindow(sun, now);
    const nowMin = now.getHours() * 60 + now.getMinutes();
    return nowMin >= sunriseMin && nowMin < sunsetMin;
  }
  return false;
}
