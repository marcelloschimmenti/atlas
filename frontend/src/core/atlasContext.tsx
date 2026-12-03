/**
 * ATLAS HUD Frontend - Contesto Condiviso Dati per Plugin & Widget
 *
 * Espone ai plugin registrati lo stato di telemetria, meteo e annotazioni
 * senza accoppiarli ai componenti padre o al trasporto sottostante.
 */

import { createContext, useContext } from "react";
import type { FattoMemoria, SystemStats, WeatherData, WeatherSuggestion } from "./types";

// ============================================================================
// 1. Interfaccia Contesto Plugin
// ============================================================================

export interface AtlasPluginDataContext {
  stats: SystemStats | null;
  refreshStats: () => Promise<void>;
  facts: FattoMemoria[];
  addFact: (text: string) => Promise<void>;
  deleteFact: (id: number) => Promise<void>;
  weather: WeatherData | null;
  weatherRefreshing: boolean;
  refreshWeather: () => Promise<void>;
  selectWeatherCity: (query: string) => Promise<void>;
  selectWeatherSuggestion: (item: WeatherSuggestion) => Promise<void>;
  useWeatherGps: () => Promise<void>;
  suggestWeatherCities: (query: string) => Promise<WeatherSuggestion[]>;
}

const defaultCtx: AtlasPluginDataContext = {
  stats: null,
  refreshStats: async () => {},
  facts: [],
  addFact: async () => {},
  deleteFact: async () => {},
  weather: null,
  weatherRefreshing: false,
  refreshWeather: async () => {},
  selectWeatherCity: async () => {},
  selectWeatherSuggestion: async () => {},
  useWeatherGps: async () => {},
  suggestWeatherCities: async () => [],
};

export const AtlasPluginContext = createContext<AtlasPluginDataContext>(defaultCtx);

/** Hook per accedere ai dati condivisi di ATLAS all'interno di qualsiasi plugin. */
export function useAtlasPluginData(): AtlasPluginDataContext {
  return useContext(AtlasPluginContext);
}
