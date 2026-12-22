/**
 * ATLAS HUD Frontend - Contesto Condiviso Dati per Plugin & Widget
 *
 * Ruolo del modulo:
 * Definisce il contratto React Context (`AtlasPluginContext`) tramite cui `App.tsx`
 * inietta in modo disaccoppiato lo stato globale e le azioni operative verso tutti
 * i plugin registrati nel `PluginRegistry` (Info sistema, Meteo, Appunti, Attività
 * proattive, avvio applicazioni, voce e funzioni desktop native).
 *
 * Flusso dati:
 * - Il provider viene montato da `App.tsx` con i valori reali collegati al trasporto attivo.
 * - Qualsiasi plugin (anche caricato in lazy-loading) legge i dati tramite `useAtlasPluginData()`.
 *
 * Dipendenze: `react` (`createContext`, `useContext`) e tipi di dominio in `./types`.
 * Vincoli & fallback:
 * - Se un componente chiama l'hook fuori dal provider, riceve `defaultCtx` con callback
 *   no-op sicure e `launchApp` che ritorna `ok: false`, evitando crash a runtime.
 * - Nessun side effect di rete, storage o DOM avviene direttamente in questo file.
 */

import { createContext, useContext } from "react";
import type {
  DeviceProfile,
  FattoMemoria,
  LaunchAppResponse,
  ProactivePreferences,
  ProactiveState,
  SystemStats,
  WeatherData,
  WeatherSuggestion,
} from "./types";

// ============================================================================
// 1. Interfaccia Contesto Plugin
// ============================================================================

/**
 * Contratto completo dei dati e delle callback condivise con i plugin dell'HUD.
 *
 * Raggruppa 6 aree funzionali:
 * - Telemetria e profilo dispositivo (`stats`, `deviceProfile`, `launchApp`);
 * - Memoria/appunti utente (`facts`, `addFact`, `deleteFact`);
 * - Meteo e ricerca città/GPS (`weather*`, `refreshWeather`, `selectWeather*`, `useWeatherGps`);
 * - Motore proattivo e briefing (`proactive*`, `saveProactivePrefs`, `dismissProactiveAlert`);
 * - Integrazione conversazionale/vocale (`askAtlasPrompt`, `speakText`);
 * - Controlli nativi desktop (`isDesktopNative`, `autostart*`, `hotkey*`, `openQuickOverlay`).
 */
export interface AtlasPluginDataContext {
  /** Ultimo snapshot di telemetria CPU/RAM/Disco/Batteria, oppure `null` se non ancora caricato. */
  stats: SystemStats | null;
  /** Forza un aggiornamento della telemetria dal trasporto attivo. */
  refreshStats: () => Promise<void>;
  /** Profilo hardware/OS e applicazioni installate rilevate sul dispositivo. */
  deviceProfile: DeviceProfile | null;
  /** Aggiorna il profilo dispositivo; con `forceRefresh = true` bypassa l'eventuale cache backend. */
  refreshDeviceProfile: (forceRefresh?: boolean) => Promise<void>;
  /** Richiede l'avvio di un'applicazione tramite nome o query testuale libera. */
  launchApp: (query: string) => Promise<LaunchAppResponse>;
  /** Elenco dei fatti/appunti memorizzati localmente nel database o nella memoria condivisa. */
  facts: FattoMemoria[];
  /** Salva un nuovo appunto/fatto persistente in memoria. */
  addFact: (text: string) => Promise<void>;
  /** Elimina un appunto esistente dato il suo identificativo numerico. */
  deleteFact: (id: number) => Promise<void>;
  /** Ultimi dati meteo validi ricevuti dal provider configurato. */
  weather: WeatherData | null;
  /** Indica se è attualmente in corso una richiesta di aggiornamento meteo. */
  weatherRefreshing: boolean;
  /** Timestamp Epoch (ms) dell'ultimo aggiornamento meteo completato, o `null`. */
  weatherLastUpdated: number | null;
  /** Messaggio di errore meteo user-friendly, o `null` se non ci sono errori. */
  weatherError: string | null;
  /** Riesegue il fetch delle condizioni meteo per la località salvata. */
  refreshWeather: () => Promise<void>;
  /** Imposta e carica il meteo a partire da una ricerca testuale di città. */
  selectWeatherCity: (query: string) => Promise<void>;
  /** Seleziona una città precisa dai suggerimenti di autocompletamento meteo. */
  selectWeatherSuggestion: (item: WeatherSuggestion) => Promise<void>;
  /** Attiva la geolocalizzazione GPS/dispositivo per aggiornare il meteo locale. */
  useWeatherGps: () => Promise<void>;
  /** Restituisce una lista di città candidate per l'autocompletamento della barra di ricerca meteo. */
  suggestWeatherCities: (query: string) => Promise<WeatherSuggestion[]>;
  /** Stato aggregato del motore proattivo (briefing del giorno, alert e abitudini). */
  proactiveState: ProactiveState | null;
  /** Flag di occupazione durante operazioni asincrone del motore proattivo. */
  proactiveBusy: boolean;
  /** Ricarica lo stato proattivo; con `forceBriefing = true` rigenera il briefing giornaliero. */
  refreshProactive: (forceBriefing?: boolean) => Promise<void>;
  /** Salva le preferenze proattive (orari, soglie alert, canali notifica). */
  saveProactivePrefs: (prefs: ProactivePreferences) => Promise<void>;
  /** Archivia/scarta un singolo alert proattivo tramite il suo ID univoco. */
  dismissProactiveAlert: (alertId: string) => Promise<void>;
  /** Azzera i pattern e le abitudini apprese localmente dal motore proattivo. */
  resetProactiveHabits: () => Promise<void>;
  /** Invia un prompt precompilato direttamente alla chat principale di ATLAS. */
  askAtlasPrompt: (prompt: string) => void;
  /** Avvia la sintesi vocale del testo fornito tramite il motore TTS attivo. */
  speakText: (text: string) => void;
  /** `true` quando l'app gira in shell desktop nativa Tauri 2 (Windows/macOS/Linux). */
  isDesktopNative: boolean;
  /** Stato corrente dell'avvio automatico all'accesso al sistema operativo. */
  autostartEnabled: boolean;
  /** Attiva/disattiva l'avvio automatico desktop. */
  toggleAutostart: () => Promise<void>;
  /** Stato corrente della scorciatoia globale OS per richiamare l'Overlay Rapido. */
  hotkeyEnabled: boolean;
  /** Combinazione di tasti globale registrata (es. `"CommandOrControl+Shift+Space"`). */
  hotkeyCombo: string;
  /** Attiva/disattiva la scorciatoia globale OS. */
  toggleHotkey: () => Promise<void>;
  /** Apre la finestra/modalità Overlay Rapido contestuale di ATLAS. */
  openQuickOverlay: () => void;
}

/**
 * Valore di default difensivo del contesto plugin.
 *
 * Previene eccezioni di tipo `undefined` qualora un componente venga montato isolatamente
 * (es. in test unitari o preview) senza un `<AtlasPluginContext.Provider>` antenato.
 */
const defaultCtx: AtlasPluginDataContext = {
  stats: null,
  refreshStats: async () => {},
  deviceProfile: null,
  refreshDeviceProfile: async () => {},
  // Restituisce sempre un esito esplicito di errore anziché sollevare eccezioni.
  launchApp: async (query: string) => ({
    ok: false,
    app_name: query,
    message: "Contesto dispositivo non inizializzato.",
    delegated_to_client: false,
  }),
  facts: [],
  addFact: async () => {},
  deleteFact: async () => {},
  weather: null,
  weatherRefreshing: false,
  weatherLastUpdated: null,
  weatherError: null,
  refreshWeather: async () => {},
  selectWeatherCity: async () => {},
  selectWeatherSuggestion: async () => {},
  useWeatherGps: async () => {},
  suggestWeatherCities: async () => [],
  proactiveState: null,
  proactiveBusy: false,
  refreshProactive: async () => {},
  saveProactivePrefs: async () => {},
  dismissProactiveAlert: async () => {},
  resetProactiveHabits: async () => {},
  askAtlasPrompt: () => {},
  speakText: () => {},
  isDesktopNative: false,
  autostartEnabled: false,
  toggleAutostart: async () => {},
  hotkeyEnabled: false,
  hotkeyCombo: "CommandOrControl+Shift+Space",
  toggleHotkey: async () => {},
  openQuickOverlay: () => {},
};

/**
 * Istanza del React Context condivisa tra `App.tsx` e tutti i plugin registrati.
 */
export const AtlasPluginContext = createContext<AtlasPluginDataContext>(defaultCtx);

/**
 * Hook React per accedere allo stato condiviso e alle azioni globali di ATLAS
 * all'interno di qualsiasi plugin o widget dell'HUD.
 *
 * @returns Oggetto `AtlasPluginDataContext` proveniente dal provider più vicino (o `defaultCtx`).
 */
export function useAtlasPluginData(): AtlasPluginDataContext {
  return useContext(AtlasPluginContext);
}
