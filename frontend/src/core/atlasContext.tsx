/**
 * ATLAS HUD Frontend - Contesto Condiviso Dati per Plugin & Widget
 *
 * Espone ai plugin registrati lo stato di telemetria, profilo dispositivo,
 * app installate, meteo e appunti senza accoppiarli ai componenti padre.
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

export interface AtlasPluginDataContext {
  stats: SystemStats | null;
  refreshStats: () => Promise<void>;
  deviceProfile: DeviceProfile | null;
  refreshDeviceProfile: (forceRefresh?: boolean) => Promise<void>;
  launchApp: (query: string) => Promise<LaunchAppResponse>;
  facts: FattoMemoria[];
  addFact: (text: string) => Promise<void>;
  deleteFact: (id: number) => Promise<void>;
  weather: WeatherData | null;
  weatherRefreshing: boolean;
  weatherLastUpdated: number | null;
  weatherError: string | null;
  refreshWeather: () => Promise<void>;
  selectWeatherCity: (query: string) => Promise<void>;
  selectWeatherSuggestion: (item: WeatherSuggestion) => Promise<void>;
  useWeatherGps: () => Promise<void>;
  suggestWeatherCities: (query: string) => Promise<WeatherSuggestion[]>;
  proactiveState: ProactiveState | null;
  proactiveBusy: boolean;
  refreshProactive: (forceBriefing?: boolean) => Promise<void>;
  saveProactivePrefs: (prefs: ProactivePreferences) => Promise<void>;
  dismissProactiveAlert: (alertId: string) => Promise<void>;
  resetProactiveHabits: () => Promise<void>;
  askAtlasPrompt: (prompt: string) => void;
  speakText: (text: string) => void;
  isDesktopNative: boolean;
  autostartEnabled: boolean;
  toggleAutostart: () => Promise<void>;
  hotkeyEnabled: boolean;
  hotkeyCombo: string;
  toggleHotkey: () => Promise<void>;
  openQuickOverlay: () => void;
}

const defaultCtx: AtlasPluginDataContext = {
  stats: null,
  refreshStats: async () => {},
  deviceProfile: null,
  refreshDeviceProfile: async () => {},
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

export const AtlasPluginContext = createContext<AtlasPluginDataContext>(defaultCtx);

/** Hook per accedere ai dati condivisi di ATLAS all'interno di qualsiasi plugin. */
export function useAtlasPluginData(): AtlasPluginDataContext {
  return useContext(AtlasPluginContext);
}
