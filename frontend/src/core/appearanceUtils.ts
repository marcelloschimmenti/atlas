/**
 * ATLAS HUD Frontend - Utilità & Helper Modalità Tema (Alba / Tramonto)
 *
 * Ruolo del modulo:
 * Isola i tipi di configurazione estetica e le funzioni pure di calcolo solare
 * utilizzate per stabilire automaticamente il tema chiaro/scuro in modalità `"auto"`.
 * Separando questa logica da `AppearanceModal`, `App.tsx` può applicare il tema
 * salvato già al boot dell'HUD senza importare staticamente la modale pesante,
 * mantenendo il bundle iniziale leggero e il code-splitting efficace.
 *
 * Flusso dati:
 * 1. `SunSchedule` arriva tipicamente da Open-Meteo (orari `sunrise`/`sunset`).
 * 2. `parseMinutesOfDay` converte le stringhe orarie in minuti dalla mezzanotte.
 * 3. `resolveSunWindow` restituisce la finestra reale oppure una stima stagionale
 *    locale centrata su ~42°N qualora i dati astronomici non siano disponibili.
 * 4. `isLightModeActive` valuta se il tema corrente deve essere chiaro o scuro.
 *
 * Dipendenze: nessuna (modulo puro TypeScript privo di side effect o I/O).
 * Vincoli & fallback:
 * - Gestisce anche il vecchio identificativo legacy `"sistema"` mappandolo su `"auto"`.
 * - In caso di orari invalidi, nulli o invertiti (`sunrise >= sunset`), ripiega
 *   sempre sul modello coseno stagionale così l'UI non entra mai in stato inconsistente.
 */

// ============================================================================
// 1. Tipi Configurazione Aspetto & Orari Solari
// ============================================================================

/**
 * Configurazione estetica persistita per l'HUD di ATLAS.
 * @property modeId - Identificativo modalità tema (`"chiaro"`, `"scuro"`, `"auto"` o legacy `"sistema"`).
 * @property colorId - Identificativo della palette cromatica definita in `COLORI_HUD`.
 * @property fontId - Identificativo della coppia tipografica definita in `FONT_HUD`.
 */
export interface AppearanceConfig {
  modeId: string;
  colorId: string;
  fontId: string;
}

/**
 * Orari solari opzionali forniti dal servizio meteo (es. Open-Meteo).
 * @property sunrise - Stringa ISO (`YYYY-MM-DDTHH:MM`) o orario locale (`HH:MM`) dell'alba.
 * @property sunset - Stringa ISO (`YYYY-MM-DDTHH:MM`) o orario locale (`HH:MM`) del tramonto.
 */
export interface SunSchedule {
  sunrise?: string | null;
  sunset?: string | null;
}

// ============================================================================
// 2. Helper Calcolo Alba / Tramonto & Normalizzazione Tema
// ============================================================================

/**
 * Estrae i minuti trascorsi dalla mezzanotte (`0..1439`) da una stringa oraria.
 *
 * Accetta sia timestamp ISO restituiti da Open-Meteo (`YYYY-MM-DDTHH:MM`) sia
 * orari semplici (`HH:MM`). Restituisce `null` se la stringa è assente, malformata
 * o fuori dai limiti validi (ore `0..23`, minuti `0..59`).
 *
 * @param raw - Stringa oraria grezza opzionale.
 * @returns Numero intero di minuti dalla mezzanotte, oppure `null` se non interpretabile.
 */
function parseMinutesOfDay(raw?: string | null): number | null {
  if (!raw) return null;
  // Cerca il separatore ISO `T` oppure un confine di parola seguito da `H:MM` o `HH:MM`.
  const match = raw.match(/(?:T|\b)(\d{1,2}):(\d{2})/);
  if (!match) return null;
  const hours = Number(match[1]);
  const mins = Number(match[2]);
  // Difesa contro valori non numerici o fuori intervallo astronomico/orologio (24h).
  if (!Number.isFinite(hours) || !Number.isFinite(mins)) return null;
  if (hours < 0 || hours > 23 || mins < 0 || mins > 59) return null;
  return hours * 60 + mins;
}

/**
 * Formatta un valore espresso in minuti dalla mezzanotte nella stringa `HH:MM`.
 *
 * Applica arrotondamento e modulo positivo su `1440` minuti (24 ore) per gestire
 * senza errori anche eventuali valori negativi o superiori a una giornata intera.
 *
 * @param mins - Minuti dalla mezzanotte (anche frazionari o fuori intervallo `0..1439`).
 * @returns Etichetta oraria con padding a due cifre nel formato `HH:MM`.
 */
function formatMinutesHHMM(mins: number): string {
  // Doppio modulo per garantire sempre un resto non negativo in `[0, 1439]`.
  const clamped = ((Math.round(mins) % 1440) + 1440) % 1440;
  const hh = String(Math.floor(clamped / 60)).padStart(2, "0");
  const mm = String(clamped % 60).padStart(2, "0");
  return `${hh}:${mm}`;
}

/**
 * Calcola la finestra giornaliera alba/tramonto per decidere il tema automatico.
 *
 * Se `sun` contiene sia alba sia tramonto validi e coerenti (`sunrise < sunset`),
 * restituisce i valori esatti di Open-Meteo (`isExact: true`). In caso contrario
 * applica una curva stagionale sinusoidale/cosinusoidale approssimata alla
 * latitudine media italiana (~42°N) usando il giorno dell'anno corrente (`isExact: false`).
 *
 * @param sun - Orari solari opzionali provenienti dal provider meteo.
 * @param now - Data/ora di riferimento (default: istante corrente del sistema).
 * @returns Oggetto con minuti (`sunriseMin`, `sunsetMin`), etichette `HH:MM` e flag `isExact`.
 */
export function resolveSunWindow(
  sun?: SunSchedule | null,
  now = new Date(),
): { sunriseMin: number; sunsetMin: number; sunriseLabel: string; sunsetLabel: string; isExact: boolean } {
  const parsedSunrise = parseMinutesOfDay(sun?.sunrise);
  const parsedSunset = parseMinutesOfDay(sun?.sunset);
  // Usa i dati reali solo se entrambi presenti e cronologicamente ordinati.
  if (parsedSunrise !== null && parsedSunset !== null && parsedSunrise < parsedSunset) {
    return {
      sunriseMin: parsedSunrise,
      sunsetMin: parsedSunset,
      sunriseLabel: formatMinutesHHMM(parsedSunrise),
      sunsetLabel: formatMinutesHHMM(parsedSunset),
      isExact: true,
    };
  }

  // Fallback stagionale astronomico approssimato (~42°N) in base al giorno dell'anno:
  // - giorno 0 = 31 dicembre dell'anno precedente, quindi `dayOfYear` cade circa in `1..366`;
  // - 86_400_000 ms = durata nominale di 24 ore;
  // - fase centrata sul giorno 172 (~21 giugno, solstizio d'estate): `cosVal = +1` -> alba più
  //   presto (~330 min = 05:30) e tramonto più tardi (~1225 min = 20:25);
  // - al solstizio d'inverno (~`cosVal = -1`): alba ~460 min (07:40) e tramonto ~1025 min (17:05).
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

/**
 * Normalizza il valore salvato di `modo_tema` nel dominio canonico supportato.
 *
 * Esegue la migrazione trasparente della vecchia opzione `"sistema"` verso `"auto"`.
 * Qualsiasi altro valore (nullo, vuoto o sconosciuto) ripiega in sicurezza su `"scuro"`,
 * tema ad alto contrasto predefinito dell'HUD ATLAS.
 *
 * @param modeId - Valore grezzo della preferenza modalità tema.
 * @returns Valore normalizzato: `"chiaro"`, `"scuro"` oppure `"auto"`.
 */
export function normalizeThemeModeId(modeId?: string | null): "chiaro" | "scuro" | "auto" {
  if (modeId === "chiaro") return "chiaro";
  // Compatibilità retroattiva con configurazioni precedenti alla modalità alba/tramonto.
  if (modeId === "auto" || modeId === "sistema") return "auto";
  return "scuro";
}

/**
 * Determina se l'interfaccia deve attivare la modalità chiara (`body.mode-light`).
 *
 * In modalità `"chiaro"` restituisce sempre `true`; in modalità `"auto"` (o legacy
 * `"sistema"`) confronta l'ora locale corrente in minuti con la finestra `[sunriseMin, sunsetMin)`.
 * Al tramonto esatto (`nowMin === sunsetMin`) il tema passa allo scuro; altrimenti restituisce `false`.
 *
 * @param modeId - Identificativo modalità tema corrente.
 * @param sun - Orari alba/tramonto opzionali per il calcolo esatto in modalità automatica.
 * @param now - Data/ora di valutazione (default: istante corrente).
 * @returns `true` se va applicato il tema chiaro, `false` per il tema scuro.
 */
export function isLightModeActive(
  modeId: string,
  sun?: SunSchedule | null,
  now = new Date(),
): boolean {
  if (modeId === "chiaro") return true;
  if (modeId === "auto" || modeId === "sistema") {
    const { sunriseMin, sunsetMin } = resolveSunWindow(sun, now);
    const nowMin = now.getHours() * 60 + now.getMinutes();
    // Intervallo semi-aperto: incluso l'istante dell'alba, escluso quello del tramonto.
    return nowMin >= sunriseMin && nowMin < sunsetMin;
  }
  return false;
}
