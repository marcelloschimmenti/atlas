/**
 * ATLAS HUD Frontend — Orchestratore Principale React 19
 *
 * @module ui/App
 *
 * @description
 * Componente radice dell'intera interfaccia olografica HUD di ATLAS. Coordina in modo
 * centralizzato e reattivo tutti i sottosistemi client:
 * - **Trasporto dati multipiattaforma** (`getTransport()`): IPC Tauri 2 (Desktop, Android/Fire TV,
 *   iOS) e fallback web/Vega OS, con code-splitting `React.lazy` + `Suspense` per tutte le modali
 *   secondarie al fine di minimizzare il tempo di avvio (TTI).
 * - **Pipeline AI & Streaming SSE**: catalogo modelli multi-provider deduplicato, toggle
 *   ragionamento rapido/profondo, streaming SSE con `agent_steps`, azioni sensibili con conferma
 *   esplicita (`pending_action`) e fallback locale SLM On-Device prima della risposta offline.
 * - **Voce a bassa latenza**: motore Wake Word continuo ("Hey ATLAS"), coda `StreamingTtsQueue`
 *   frase-per-frase su risposte SSE e supporto **Barge-in** immediato (interruzione TTS quando
 *   l'utente pronuncia un nuovo comando o invia un messaggio).
 * - **Continuità cross-device E2EE & Persistenza**: auto-salvataggio chat ogni 30 s, flush di
 *   sicurezza su `visibilitychange`/`pagehide`, auto-sync schedulabile con **handoff trasparente**
 *   delle sessioni remote senza banner invasivi.
 * - **Meteo & Proattività**: refresh resiliente ogni 10 min (con retry rapido 45 s e recupero su
 *   ritorno in focus/rete online), timeout esplicito GPS WebView2, Briefing giornaliero e
 *   pop-up temporanei rispettosi dello Scudo Focus.
 * - **Routine Contestuali & Modalità Focus**: valutazione periodica ogni 60 s con prompt automatici
 *   e countdown live 1 s nella pillola superiore.
 * - **Estensibilità & Piattaforma**: registro plugin built-in + plugin dichiarativi utente,
 *   tema Chiaro/Scuro/`auto` sincronizzato su alba/tramonto e barre di sistema Android/Tauri,
 *   navigazione TV D-pad, scorciatoia `Ctrl+K` / globale Desktop e trigger nativi Android (Assist/Tile).
 *
 * Prestazioni & Fluidità Mobile:
 * - Imposta la classe `body.has-open-modal` quando almeno una modale è aperta per mettere in pausa
 *   il rendering GPU continuo dell'orb Canvas (`fluidOrbitRenderer`), preservando batteria e framerate.
 * - Le modali secondarie sono caricate on-demand con `lazy()` per ridurre il bundle iniziale.
 *
 * Sicurezza:
 * - Nessuna chiave API viene salvata in `.env` o `localStorage`: tutto passa dal trasporto sicuro
 *   verso SQLite locale (`atlas.db`) e Vault cifrato (`vault.enc`).
 */

import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  isLightModeActive,
  normalizeThemeModeId,
  type AppearanceConfig,
  type SunSchedule,
} from "../core/appearanceUtils";
import { AtlasPluginContext, type AtlasPluginDataContext } from "../core/atlasContext";
import { COLORI_HUD, DEFAULT_AI_UID, FONT_HUD } from "../core/constants";
import { dispatchNativeNotification } from "../core/nativeNotifications";
import { tryGenerateOnDeviceSlm } from "../core/onDeviceSlm";
import { pluginRegistry } from "../core/pluginRegistry";
import { createUserPluginComponent } from "./modals/UserPluginModal";
import { getTransport } from "../core/transport";
import { applyTvMode, detectTvEnvironment, getSavedTvMode, installTvNavigation } from "../core/tvNavigation";
import {
  WAKEWORD_EVENT_NAME,
  WakeWordEngine,
  loadWakeWordConfig,
  saveWakeWordConfig,
  type WakeWordConfig,
  type WakeWordStatus,
} from "../core/voiceWakeWord";
import {
  StreamingTtsQueue,
  extractReadySentences,
  recordRecentCommand,
} from "../core/streamingTts";
import type {
  CatalogoModelliAi,
  ContinuityState,
  DeviceContextOverride,
  DeviceProfile,
  FattoMemoria,
  FonteWeb,
  ImpostazioniComplete,
  InstalledApp,
  LaunchAppResponse,
  LivelloNotifica,
  MessaggioChat,
  ModelloAi,
  NotificaSistema,
  OrbState,
  ProactivePreferences,
  ProactiveState,
  RoutinesFocusOverview,
  SystemStats,
  WeatherData,
  WeatherSuggestion,
} from "../core/types";
import { ChatPanel } from "./components/ChatPanel";
import { HoloOrb } from "./components/HoloOrb";
import { HudControls, type BriefingToastData } from "./components/HudControls";
import { registerBuiltinPlugins } from "./plugins";

// Caricamento on-demand (code-splitting) delle modali secondarie di sistema
const ApiKeysModal = lazy(() =>
  import("./modals/ApiKeysModal").then((m) => ({ default: m.ApiKeysModal })),
);
const AppearanceModal = lazy(() =>
  import("./modals/AppearanceModal").then((m) => ({ default: m.AppearanceModal })),
);
const QuickOverlayModal = lazy(() =>
  import("./modals/QuickOverlayModal").then((m) => ({ default: m.QuickOverlayModal })),
);
const SavedChatsModal = lazy(() =>
  import("./modals/SavedChatsModal").then((m) => ({ default: m.SavedChatsModal })),
);
const StorageModal = lazy(() =>
  import("./modals/StorageModal").then((m) => ({ default: m.StorageModal })),
);
const VoicesModal = lazy(() =>
  import("./modals/VoicesModal").then((m) => ({ default: m.VoicesModal })),
);
const OnboardingModal = lazy(() =>
  import("./modals/OnboardingModal").then((m) => ({ default: m.OnboardingModal })),
);
const ONBOARDING_DONE_KEY = "atlas_onboarding_done";

// ============================================================================
// 1. Costanti & Helper Stato Iniziale
// ============================================================================

/** Messaggio canonico deduplicato nel Centro Notifiche quando nessuna chiave AI è attiva. */
const MSG_CHIAVI_API_OFFLINE =
  "Chiavi API mancanti o non valide: inserire o verificare le chiavi API salvate nel sistema";

/** Intervallo standard di aggiornamento automatico del meteo in background (10 minuti). */
const WEATHER_REFRESH_INTERVAL_MS = 10 * 60 * 1000;
/** Intervallo di retry rapido in caso di assenza di dati meteo validi (45 secondi). */
const WEATHER_RETRY_INTERVAL_MS = 45 * 1000;
/** Tempo minimo tra due tentativi meteo al ritorno in focus/visibilità (30 secondi). */
const WEATHER_MIN_RESUME_GAP_MS = 30 * 1000;
/** Timeout richiesto all'API `navigator.geolocation` prima del fallback (4 secondi). */
const WEATHER_GPS_TIMEOUT_MS = 4000;

/**
 * Contratto opzionale del bridge nativo Android (`window.AtlasAndroid`) esposto dalla
 * WebView Tauri/Android per geolocalizzazione, batteria, app installate, barre di sistema,
 * riconoscimento vocale, notifiche native e deep-link assistente.
 */
interface AtlasAndroidBridge {
  getLocation?: () => string;
  getDeviceStats?: () => string;
  getDeviceInfo?: () => string;
  getInstalledApps?: () => string;
  launchApp?: (query: string) => string;
  setSystemBarsTheme?: (isLight: boolean, bgHex: string) => void;
  startVoiceRecognition?: () => boolean;
  getNotificationPermission?: () => string;
  requestNotificationPermission?: () => boolean;
  showNotification?: (title: string, body: string, tag: string) => boolean;
  consumePendingTrigger?: () => string;
  openAssistantSettings?: () => boolean;
  getSystemIntegrationInfo?: () => string;
  openExternalUrl?: (url: string) => boolean;
}

/** Restituisce il bridge nativo Android se presente sul contesto globale `window`. */
function getAtlasAndroidBridge(): AtlasAndroidBridge | undefined {
  return (window as unknown as { AtlasAndroid?: AtlasAndroidBridge }).AtlasAndroid;
}

/**
 * Raccoglie metadati sul dispositivo client per arricchire il profilo contestuale inviato al backend.
 *
 * Priorità di rilevamento:
 * 1. Bridge nativo Android (`getDeviceInfo` + `getInstalledApps`).
 * 2. Euristiche User-Agent per ambiente TV (`fire_tv` / `smart_tv`).
 * 3. Euristiche User-Agent per browser/PWA mobile (`smartphone` / `tablet`).
 *
 * @returns Override parziale del contesto dispositivo oppure `null` su desktop standard.
 */
function collectClientDeviceOverride(): DeviceContextOverride | null {
  const bridge = getAtlasAndroidBridge();
  if (bridge?.getDeviceInfo) {
    try {
      const infoRaw = bridge.getDeviceInfo();
      const info = infoRaw ? (JSON.parse(infoRaw) as DeviceContextOverride) : {};
      let apps: InstalledApp[] = [];
      if (bridge.getInstalledApps) {
        const appsRaw = bridge.getInstalledApps();
        const parsedApps = appsRaw ? (JSON.parse(appsRaw) as InstalledApp[]) : [];
        if (Array.isArray(parsedApps)) apps = parsedApps;
      }
      return {
        ...info,
        installed_apps: apps.length > 0 ? apps : undefined,
      };
    } catch {
      return null;
    }
  }
  if (typeof navigator === "undefined") return null;
  const ua = navigator.userAgent || "";
  if (detectTvEnvironment()) {
    const isFire = /\b(AFT\w*|FireTV)\b/i.test(ua);
    return {
      device_kind: isFire ? "fire_tv" : "smart_tv",
      device_label: isFire ? "Amazon Fire TV" : "Smart TV",
      runtime: "web-tv",
    };
  }
  if (/Android|iPhone|iPad|iPod|Mobile/i.test(ua)) {
    const isTablet = /iPad|Tablet/i.test(ua);
    return {
      device_kind: isTablet ? "tablet" : "smartphone",
      device_label: /iPhone/i.test(ua)
        ? "iPhone (Web/PWA)"
        : /iPad/i.test(ua)
          ? "iPad (Web/PWA)"
          : "Smartphone Android (Web/PWA)",
      runtime: "web-mobile",
    };
  }
  return null;
}

/**
 * Legge le coordinate GPS finite dal bridge nativo Android, se disponibili.
 *
 * @returns Oggetto `{ lat, lon }` validato con `Number.isFinite` oppure `null`.
 */
function readAndroidLocation(): { lat: number; lon: number } | null {
  try {
    const raw = getAtlasAndroidBridge()?.getLocation?.();
    if (!raw) return null;
    const data = JSON.parse(raw) as { lat?: unknown; lon?: unknown };
    if (typeof data.lat === "number" && typeof data.lon === "number" && Number.isFinite(data.lat) && Number.isFinite(data.lon)) {
      return { lat: data.lat, lon: data.lon };
    }
  } catch { }
  return null;
}

/**
 * Legge percentuale di carica e stato alimentazione dal bridge Android come integrazione
 * quando il backend non espone la telemetria batteria del dispositivo.
 */
function readAndroidDeviceStats(): { battery_percent?: number; battery_plugged?: boolean } | null {
  try {
    const raw = getAtlasAndroidBridge()?.getDeviceStats?.();
    if (!raw) return null;
    const data = JSON.parse(raw) as { battery_percent?: unknown; battery_plugged?: unknown };
    const out: { battery_percent?: number; battery_plugged?: boolean } = {};
    if (typeof data.battery_percent === "number" && Number.isFinite(data.battery_percent)) {
      out.battery_percent = data.battery_percent;
    }
    if (typeof data.battery_plugged === "boolean") {
      out.battery_plugged = data.battery_plugged;
    }
    return out;
  } catch { }
  return null;
}

/** Pool di frasi brevi di benvenuto suddivise per fascia oraria e generiche. */
const GREETING_TIME_TEMPLATES = {
  morning: [
    "Buongiorno! Come posso aiutarti?",
    "Buongiorno! Da dove iniziamo?",
    "Buongiorno! Su cosa lavoriamo oggi?",
  ],
  afternoon: [
    "Buon pomeriggio! Come posso aiutarti?",
    "Buon pomeriggio! Da dove iniziamo?",
    "Buon pomeriggio! Su cosa lavoriamo oggi?",
  ],
  evening: [
    "Buonasera! Come posso aiutarti?",
    "Buonasera! Da dove iniziamo?",
    "Buonasera! Cosa vuoi fare stasera?",
  ],
  anytime: [
    "Ciao! Cosa vogliamo fare oggi?",
    "Ciao! Come posso darti una mano?",
    "Ehi! Chiedimi pure qualsiasi cosa.",
  ],
};

/**
 * Seleziona un saluto breve e casuale per la schermata iniziale in base all'ora locale,
 * evitando se possibile di ripetere lo stesso saluto precedente (`prev`).
 */
function pickRandomGreeting(prev?: string): string {
  const ora = new Date().getHours();
  const timeList =
    ora >= 5 && ora < 13
      ? GREETING_TIME_TEMPLATES.morning
      : ora >= 13 && ora < 18
        ? GREETING_TIME_TEMPLATES.afternoon
        : GREETING_TIME_TEMPLATES.evening;
  const pool = [...timeList, ...GREETING_TIME_TEMPLATES.anytime];
  const candidates = prev && pool.length > 1 ? pool.filter((g) => g !== prev) : pool;
  return candidates[Math.floor(Math.random() * candidates.length)] || pool[0];
}

/** Formatta l'ora locale corrente in formato compatto `HH:MM` per i timestamp dei messaggi chat. */
function nowTimeHHMM(): string {
  return new Date().toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" });
}

/** Formatta l'ora locale corrente in formato `HH:MM:SS` per le notifiche di sistema. */
function nowTimeHHMMSS(): string {
  return new Date().toTimeString().slice(0, 8);
}

/**
 * Applica tema (`scuro`/`chiaro`/`auto` risolto tramite `sun`), palette colore e font al DOM,
 * aggiornando `<meta name="theme-color">`, le barre di sistema Android e la finestra nativa Tauri.
 *
 * @param cfg Configurazione estetica (`modeId`, `colorId`, `fontId`).
 * @param sun Eventuali orari di alba/tramonto usati quando `modeId === "auto"`.
 */
function applyAppearanceToDom(cfg: AppearanceConfig, sun?: SunSchedule | null): void {
  const isLight = isLightModeActive(cfg.modeId, sun);
  document.body.classList.toggle("mode-light", isLight);
  COLORI_HUD.forEach((c) => document.body.classList.remove(`color-${c.id}`));
  FONT_HUD.forEach((f) => document.body.classList.remove(`font-${f.id}`));
  if (cfg.colorId && cfg.colorId !== "holo-cyan") {
    document.body.classList.add(`color-${cfg.colorId}`);
  }
  if (cfg.fontId && cfg.fontId !== "holo-hud") {
    document.body.classList.add(`font-${cfg.fontId}`);
  }
  const bgHex =
    window.getComputedStyle(document.body).getPropertyValue("--bg-dark").trim() ||
    (isLight ? "#eef4fb" : "#04090f");
  let metaTheme = document.querySelector('meta[name="theme-color"]');
  if (!metaTheme) {
    metaTheme = document.createElement("meta");
    metaTheme.setAttribute("name", "theme-color");
    document.head.appendChild(metaTheme);
  }
  metaTheme.setAttribute("content", bgHex);
  // Propaga colore e polarità icone alle status/navigation bar native su Android e finestra Tauri Desktop.
  const androidBridge = (window as unknown as {
    AtlasAndroid?: { setSystemBarsTheme?: (light: boolean, bg: string) => void };
  }).AtlasAndroid;
  androidBridge?.setSystemBarsTheme?.(isLight, bgHex);
  void getTransport().setWindowTheme?.(isLight, bgHex)?.catch(() => {});
}

// ============================================================================
// 2. Componente Principale App
// ============================================================================

/**
 * Componente radice dell'interfaccia olografica HUD di ATLAS.
 *
 * Mantiene lo stato globale dell'app, orchestra gli scheduler di background (statistiche,
 * meteo, briefing proattivo, auto-sync E2EE, autosave chat 30 s, routine contestuali)
 * ed espone i dati condivisi ai plugin tramite `AtlasPluginContext`.
 */
export function App() {
  // Registrazione idempotente dei plugin built-in (sidebar e modali widget) prima del primo lookup.
  registerBuiltinPlugins();

  // Stato AI & Modelli (parte sempre da elenco vuoto fino a sync completato)
  const [aiControlsEnabled, setAiControlsEnabled] = useState(false);
  const [aiOnline, setAiOnline] = useState(false);
  const [aiStatusChecked, setAiStatusChecked] = useState(false);
  const [models, setModels] = useState<ModelloAi[]>([]);
  const [modelsTitle, setModelsTitle] = useState("Sincronizzazione modelli in corso...");
  const [selectedModelUid, setSelectedModelUid] = useState(DEFAULT_AI_UID);
  const [fastThinking, setFastThinking] = useState(true);

  // Stato Nucleo & Voce
  const [orbState, setOrbState] = useState<OrbState>("idle");
  const [orbLabel, setOrbLabel] = useState("Pronto!");
  const currentAudioRef = useRef<HTMLAudioElement | null>(null);
  const [wakeWordCfg, setWakeWordCfg] = useState<WakeWordConfig>(() => loadWakeWordConfig());
  const [wakeWordStatus, setWakeWordStatus] = useState<WakeWordStatus>("idle");
  const wakeEngineRef = useRef<WakeWordEngine | null>(null);
  const speakNextReplyRef = useRef(false);
  const ttsQueueRef = useRef<StreamingTtsQueue | null>(null);
  const ttsEmittedLenRef = useRef(0);
  const aiControlsEnabledRef = useRef(false);
  aiControlsEnabledRef.current = aiControlsEnabled;

  // Stato Notifiche & Log
  const [serverNotifs, setServerNotifs] = useState<NotificaSistema[]>([]);
  const [clientNotifs, setClientNotifs] = useState<NotificaSistema[]>([]);
  const [offlineNotifDismissed, setOfflineNotifDismissed] = useState(false);
  const [briefingNotifDismissed, setBriefingNotifDismissed] = useState(false);
  const offlineSinceRef = useRef<{ ts: number; ora: string }>({ ts: Date.now(), ora: nowTimeHHMMSS() });
  const clientSeqRef = useRef(0);

  // Stato Chat & Annotazioni
  const [messages, setMessages] = useState<MessaggioChat[]>([]);
  const [chatMinimized, setChatMinimized] = useState(false);
  const [idleGreeting, setIdleGreeting] = useState<string>(() => pickRandomGreeting());
  const [isStreaming, setIsStreaming] = useState(false);
  const [streamStatus, setStreamStatus] = useState("");
  const [facts, setFacts] = useState<FattoMemoria[]>([]);

  // Stato Telemetria, Profilo Dispositivo & Meteo
  const [stats, setStats] = useState<SystemStats | null>(null);
  const [deviceProfile, setDeviceProfile] = useState<DeviceProfile | null>(null);
  const [weather, setWeather] = useState<WeatherData | null>(null);
  const [weatherRefreshing, setWeatherRefreshing] = useState(false);
  const [weatherLastUpdated, setWeatherLastUpdated] = useState<number | null>(null);
  const [weatherError, setWeatherError] = useState<string | null>(null);
  const weatherModeRef = useRef<"auto" | "manual">("auto");
  const lastWeatherParamsRef = useRef("");
  const weatherRefreshingRef = useRef(false);
  const weatherGpsRef = useRef(false);
  const lastWeatherAttemptTsRef = useRef(0);
  const lastWeatherSuccessTsRef = useRef(0);

  // Stato Modali & Plugin Aperti
  const [activePluginModal, setActivePluginModal] = useState<string | null>(null);
  const [themesOpen, setThemesOpen] = useState(false);
  const [voicesOpen, setVoicesOpen] = useState(false);
  const [chatsOpen, setChatsOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [storageOpen, setStorageOpen] = useState(false);
  const [onboardingOpen, setOnboardingOpen] = useState(false);
  const [settingsInfoMsg, setSettingsInfoMsg] = useState("");
  const [ttsNotice, setTtsNotice] = useState<{ kind: "ok" | "warn"; text: string } | null>(null);
  const [ttsSpeaking, setTtsSpeaking] = useState(false);
  const [continuity, setContinuity] = useState<ContinuityState | null>(null);
  const autoSyncDebounceRef = useRef<number | null>(null);
  const lastAutoCheckTsRef = useRef(0);
  const lastShutdownFlushTsRef = useRef(0);
  const [proactiveState, setProactiveState] = useState<ProactiveState | null>(null);
  const [proactiveBusy, setProactiveBusy] = useState(false);
  const [routinesOverview, setRoutinesOverview] = useState<RoutinesFocusOverview | null>(null);
  const [briefingToast, setBriefingToast] = useState<BriefingToastData | null>(null);
  const shownToastIdsRef = useRef<Set<string>>(new Set());
  const weatherRef = useRef<WeatherData | null>(null);
  weatherRef.current = weather;
  const isStreamingRef = useRef(false);
  isStreamingRef.current = isStreaming;
  const messagesRef = useRef<MessaggioChat[]>([]);
  messagesRef.current = messages;
  const factsRef = useRef<FattoMemoria[]>([]);
  factsRef.current = facts;

  // Aspetto & Modalita' TV D-pad
  const [savedAppearance, setSavedAppearance] = useState<AppearanceConfig>({
    modeId: "scuro",
    colorId: "holo-cyan",
    fontId: "holo-hud",
  });
  const [tvMode, setTvMode] = useState<boolean>(() => getSavedTvMode());
  const tvModeRef = useRef(tvMode);
  tvModeRef.current = tvMode;
  const [hotkeyEnabled, setHotkeyEnabled] = useState(false);
  const [hotkeyCombo, setHotkeyCombo] = useState("CommandOrControl+Shift+Space");
  const [autostartEnabled, setAutostartEnabled] = useState(false);
  const [quickOverlayOpen, setQuickOverlayOpen] = useState(false);
  const [quickOverlaySource, setQuickOverlaySource] = useState("");
  const [externalPluginsRev, setExternalPluginsRev] = useState(0);
  const isDesktopNative = useMemo(() => Boolean(getTransport().isDesktopNative?.()), []);

  // Carica e registra nel `pluginRegistry` eventuali plugin dichiarativi creati dall'utente.
  const refreshExternalUserPlugins = useCallback(async () => {
    try {
      const manifests = await getTransport().listUserPlugins();
      pluginRegistry.syncExternalPlugins(
        manifests.map((m, i) => ({
          id: `ext-${m.id}`,
          title: m.title,
          description: m.description || "Plugin utente dichiarativo",
          slot: "modal",
          order: 90 + i,
          showInWidgetsMenu: true,
          icon: <span aria-hidden="true">{m.icon_emoji || "🧩"}</span>,
          render: createUserPluginComponent(m),
        })),
      );
      setExternalPluginsRev((v) => v + 1);
    } catch {
      // Ignora su trasporto non pronto
    }
  }, []);

  useEffect(() => {
    void refreshExternalUserPlugins();
    const onUpdated = () => {
      void refreshExternalUserPlugins();
    };
    window.addEventListener("atlas:user-plugins-updated", onUpdated);
    return () => window.removeEventListener("atlas:user-plugins-updated", onUpdated);
  }, [refreshExternalUserPlugins]);

  // Ricalcola gli elenchi plugin solo al variare della revisione dei plugin esterni.
  const sidebarPlugins = useMemo(() => pluginRegistry.getBySlot("sidebar"), []);
  const menuPlugins = useMemo(
    () => pluginRegistry.getMenuPlugins().filter((p) => p.id !== "system"),
    [externalPluginsRev],
  );
  const modalPlugins = useMemo(
    () => pluginRegistry.getBySlot("modal"),
    [externalPluginsRev],
  );
  // Chiude la modale più in alto su pressione `BACK` nativo Android / telecomando Fire TV (v7.0.1).
  useEffect(() => {
    const win = window as unknown as { __atlasHandleBack?: () => boolean };
    win.__atlasHandleBack = () => {
      if (onboardingOpen) {
        setOnboardingOpen(false);
        return true;
      }
      if (quickOverlayOpen) {
        setQuickOverlayOpen(false);
        return true;
      }
      if (activePluginModal) {
        setActivePluginModal(null);
        return true;
      }
      if (storageOpen) {
        setStorageOpen(false);
        return true;
      }
      if (settingsOpen) {
        setSettingsOpen(false);
        return true;
      }
      if (chatsOpen) {
        setChatsOpen(false);
        return true;
      }
      if (voicesOpen) {
        setVoicesOpen(false);
        return true;
      }
      if (themesOpen) {
        setThemesOpen(false);
        return true;
      }
      return false;
    };
    return () => {
      delete win.__atlasHandleBack;
    };
  }, [
    onboardingOpen,
    quickOverlayOpen,
    activePluginModal,
    storageOpen,
    settingsOpen,
    chatsOpen,
    voicesOpen,
    themesOpen,
  ]);

  // True quando una qualsiasi modale è visibile (usato per mettere in pausa il loop Canvas 2D).
  const anyModalOpen = Boolean(
    activePluginModal || themesOpen || voicesOpen || chatsOpen || settingsOpen || storageOpen || quickOverlayOpen || onboardingOpen,
  );

  // Registra una notifica client deduplicando quelle identiche consecutive
  const addClientNotification = useCallback((livello: LivelloNotifica, sorgente: string, messaggio: string) => {
    const clean = String(messaggio || "").trim();
    if (!clean) return;
    setClientNotifs((prev) => {
      const idx = prev.findIndex((n) => n.livello === livello && n.sorgente === sorgente && n.messaggio === clean);
      const ora = nowTimeHHMMSS();
      const ts = Date.now();
      if (idx !== -1) {
        const copy = [...prev];
        const [item] = copy.splice(idx, 1);
        return [{ ...item, timestamp: ts, ora }, ...copy];
      }
      clientSeqRef.current += 1;
      return [{ id: clientSeqRef.current, livello, sorgente, messaggio: clean, timestamp: ts, ora }, ...prev].slice(0, 50);
    });
  }, []);

  const updateOnlineIndicator = useCallback((online: boolean) => {
    setAiStatusChecked(true);
    setAiOnline((prev) => {
      if (!online && prev) {
        setOfflineNotifDismissed(false);
        offlineSinceRef.current = { ts: Date.now(), ora: nowTimeHHMMSS() };
      } else if (online) {
        setOfflineNotifDismissed(false);
      }
      return online;
    });
  }, []);

  const refreshNotifications = useCallback(async () => {
    try {
      const data = await getTransport().getNotifications();
      setServerNotifs(Array.isArray(data.items) ? data.items : []);
    } catch { }
  }, []);

  const clearAllNotifications = useCallback(async () => {
    setOfflineNotifDismissed(true);
    setBriefingNotifDismissed(true);
    setBriefingToast(null);
    setClientNotifs([]);
    setServerNotifs([]);
    // Scarta anche tutti gli alert proattivi attivi così "Svuota" pulisce davvero l'intero pannello.
    const activeAlerts = proactiveState?.alerts ?? [];
    if (activeAlerts.length > 0) {
      setProactiveState((prev) => (prev ? { ...prev, alerts: [] } : prev));
      await Promise.allSettled(
        activeAlerts.map((a) => getTransport().dismissProactiveAlert(a.id)),
      );
    }
    try {
      await getTransport().clearNotifications();
    } catch { }
  }, [proactiveState?.alerts]);

  // Combina notifiche server + client + avviso Offline se mancano chiavi API
  const mergedNotifications = useMemo(() => {
    const merged = [...serverNotifs, ...clientNotifs];
    if (aiStatusChecked && !aiOnline && !offlineNotifDismissed && !merged.some((n) => n.messaggio === MSG_CHIAVI_API_OFFLINE)) {
      merged.push({
        id: 0,
        livello: "error",
        sorgente: "Chiavi API",
        messaggio: MSG_CHIAVI_API_OFFLINE,
        timestamp: offlineSinceRef.current.ts,
        ora: offlineSinceRef.current.ora,
      });
    }
    merged.sort((a, b) => b.timestamp - a.timestamp || b.id - a.id);
    return merged;
  }, [serverNotifs, clientNotifs, aiStatusChecked, aiOnline, offlineNotifDismissed]);

  const healthLevel: "ok" | "warning" | "error" = useMemo(() => {
    if (aiStatusChecked && !aiOnline) return "error";
    if (mergedNotifications.some((n) => n.livello === "error")) return "error";
    if (mergedNotifications.some((n) => n.livello !== "error")) return "warning";
    return "ok";
  }, [aiStatusChecked, aiOnline, mergedNotifications]);

  // Applica il catalogo modelli ricevuto ripartendo sempre da stato pulito
  const applyModelsCatalog = useCallback(
    (data: CatalogoModelliAi, preferredUid = "") => {
      const list = data.models || [];
      const hasKey = Boolean(data.has_api_key);
      if (!hasKey) {
        setAiControlsEnabled(false);
      }
      if (!hasKey || list.length === 0) {
        setModels([]);
        setModelsTitle(
          !hasKey
            ? "Inserisci almeno una chiave API per selezionare un modello"
            : "Nessun modello sincronizzato: verifica le chiavi API",
        );
        updateOnlineIndicator(false);
        refreshNotifications();
        return;
      }

      const unique: ModelloAi[] = [];
      const seen = new Set<string>();
      for (const m of list) {
        const uid = m.uid || `gemini::${m.id}`;
        if (seen.has(uid)) continue;
        seen.add(uid);
        unique.push({ ...m, uid });
      }
      setModels(unique);

      const normalized = preferredUid && !preferredUid.includes("::") ? `gemini::${preferredUid}` : preferredUid;
      const targetUid =
        normalized && seen.has(normalized)
          ? normalized
          : seen.has(DEFAULT_AI_UID)
            ? DEFAULT_AI_UID
            : unique[0]?.uid || "";
      setSelectedModelUid(targetUid);
      setModelsTitle(
        data.source === "api"
          ? `Modello AI attivo (${unique.length} modelli disponibili)`
          : "Nessun modello sincronizzato: verifica le chiavi API",
      );
      updateOnlineIndicator(Boolean(data.ai_online));
      refreshNotifications();
    },
    [refreshNotifications, updateOnlineIndicator],
  );

  const loadAiModels = useCallback(
    async (preferredUid = "", preloadedCatalog: CatalogoModelliAi | null = null, forceRefresh = false) => {
      setModels([]);
      setModelsTitle("Sincronizzazione modelli in corso...");
      try {
        const data = preloadedCatalog || (await getTransport().syncModels(forceRefresh));
        applyModelsCatalog(data, preferredUid);
      } catch {
        setModels([]);
        setModelsTitle("Impossibile sincronizzare l'elenco dei modelli online");
        updateOnlineIndicator(false);
        addClientNotification("warning", "Modelli AI", "Impossibile aggiornare l'elenco dei modelli online.");
      }
    },
    [applyModelsCatalog, addClientNotification, updateOnlineIndicator],
  );

  // Interruzione vocale immediata ("Barge-in"): svuota la coda TTS streaming, ferma l'audio HTML5
  // corrente e cancella l'eventuale sintesi `speechSynthesis` locale.
  const stopAllSpeech = useCallback((silent = false) => {
    ttsQueueRef.current?.interrupt(silent);
    if (currentAudioRef.current) {
      try {
        currentAudioRef.current.pause();
      } catch { }
      currentAudioRef.current = null;
    }
    if (typeof window !== "undefined" && "speechSynthesis" in window) {
      try {
        window.speechSynthesis.cancel();
      } catch { }
    }
    if (!silent) {
      setOrbState((prev) => (prev === "active" ? "idle" : prev));
    }
  }, []);

  // Inizializza la coda TTS streaming a bassa latenza e collega gli hook di stato all'orb centrale.
  useEffect(() => {
    const queue = new StreamingTtsQueue({
      onStart: () => {
        setTtsSpeaking(true);
        setOrbState("active");
        setOrbLabel("ATLAS sta parlando (parla per interrompere)...");
      },
      onIdle: () => {
        setTtsSpeaking(false);
        setOrbState((prev) => (prev === "active" ? "idle" : prev));
        setOrbLabel("Pronto!");
      },
      onGeminiPlayed: (voiceId) => {
        setTtsNotice({
          kind: "ok",
          text: `Sintesi neurale Gemini TTS attiva (${voiceId || "predefinita"}).`,
        });
      },
      onFallback: (reason, voiceId) => {
        setTtsNotice({
          kind: "warn",
          text: `Fallback voce locale (${voiceId || "predefinita"}): ${reason}`,
        });
      },
    });
    ttsQueueRef.current = queue;
    return () => {
      queue.interrupt();
      ttsQueueRef.current = null;
    };
  }, []);

  // Sintesi vocale unificata: coda streaming TTS -> bridge standalone -> fetch TTS -> Web Speech fallback.
  const speakText = useCallback(async (text: string, voiceId: string | null = null) => {
    if (!text) return;
    stopAllSpeech(true);
    if (ttsQueueRef.current) {
      ttsQueueRef.current.enqueue(text, voiceId);
      return;
    }
    const win = window as unknown as {
      ATLAS_SPEAK_STANDALONE?: (t: string, onStart: () => void, onEnd: () => void) => void;
    };
    if (typeof win.ATLAS_SPEAK_STANDALONE === "function") {
      win.ATLAS_SPEAK_STANDALONE(
        text,
        () => {
          setOrbState("active");
          setOrbLabel("ATLAS sta parlando...");
        },
        () => setOrbState("idle"),
      );
      return;
    }

    const speakFallback = () => {
      if (!("speechSynthesis" in window)) {
        setOrbState("idle");
        return;
      }
      try {
        window.speechSynthesis.cancel();
        const u = new SpeechSynthesisUtterance(text);
        u.lang = "it-IT";
        u.onend = () => setOrbState("idle");
        u.onerror = () => setOrbState("idle");
        window.speechSynthesis.speak(u);
      } catch {
        setOrbState("idle");
      }
    };

    try {
      setOrbState("active");
      setOrbLabel("ATLAS sta parlando...");
      const blob = await getTransport().synthesizeTts(text, voiceId);
      const url = URL.createObjectURL(blob);
      const audio = new Audio(url);
      currentAudioRef.current = audio;
      audio.preload = "auto";
      audio.onended = () => {
        URL.revokeObjectURL(url);
        setOrbState("idle");
      };
      await new Promise<void>((resolve) => {
        audio.addEventListener("canplaythrough", () => resolve(), { once: true });
        setTimeout(() => resolve(), 400);
      });
      await audio.play();
    } catch {
      speakFallback();
    }
  }, [stopAllSpeech]);

  // Caricamento memoria & conversazione iniziale
  const loadMemory = useCallback(async (renderChat = false) => {
    try {
      const data = await getTransport().getMemory();
      setFacts(data.fatti || []);
      if (renderChat) {
        const conv = data.conversazione || [];
        setMessages(conv);
      }
    } catch { }
  }, []);

  // Aggiorna la telemetria di sistema integrando i dati batteria Android quando mancanti dal backend.
  const refreshStats = useCallback(async () => {
    try {
      const s = await getTransport().getStats();
      if (s.battery_percent == null) {
        const nativeStats = readAndroidDeviceStats();
        if (nativeStats?.battery_percent !== undefined) {
          s.battery_percent = nativeStats.battery_percent;
        }
        if (nativeStats?.battery_plugged !== undefined) {
          s.battery_plugged = nativeStats.battery_plugged;
        }
      }
      setStats(s);
    } catch { }
  }, []);

  const refreshDeviceProfile = useCallback(async (forceRefresh = false) => {
    try {
      const ov = collectClientDeviceOverride();
      const prof = ov
        ? await getTransport().syncDeviceContext(ov)
        : await getTransport().getDeviceProfile(forceRefresh);
      setDeviceProfile(prof);
    } catch { }
  }, []);

  const launchApp = useCallback(async (query: string): Promise<LaunchAppResponse> => {
    const nativeBridge = getAtlasAndroidBridge();
    if (nativeBridge?.launchApp) {
      try {
        const res = JSON.parse(nativeBridge.launchApp(query)) as LaunchAppResponse;
        return { ...res, delegated_to_client: true };
      } catch { }
    }
    return getTransport().launchApp(query);
  }, []);

  // Meteo & Geolocation
  const fetchWeather = useCallback(
    async (
      params = "",
      options?: { preserveValidOnError?: boolean; notifyOnError?: boolean },
    ): Promise<WeatherData | null> => {
      if (params) lastWeatherParamsRef.current = params;
      lastWeatherAttemptTsRef.current = Date.now();
      try {
        const w = await getTransport().getWeather(params);
        if (params.includes("nome=") && !w.gps) w.manual = true;
        if (w.ok) {
          const now = Date.now();
          lastWeatherSuccessTsRef.current = now;
          weatherGpsRef.current = Boolean(w.gps);
          setWeather(w);
          setWeatherLastUpdated(now);
          setWeatherError(null);
          return w;
        }
        const errMsg = w.cached
          ? `Modalità offline: mostrato ultimo meteo in cache${w.cached_at ? ` (${w.cached_at})` : ""}.`
          : `Impossibile recuperare il meteo per ${w.citta || "la località selezionata"}.`;
        setWeatherError(errMsg);
        if (!(options?.preserveValidOnError && weatherRef.current?.ok)) {
          weatherGpsRef.current = Boolean(w.gps);
          setWeather(w);
        }
        if (options?.notifyOnError) {
          addClientNotification("warning", "Meteo", errMsg);
        }
        return w;
      } catch (err) {
        const msg =
          err instanceof Error && err.message
            ? `Errore aggiornamento meteo: ${err.message}`
            : "Servizio meteo temporaneamente non raggiungibile.";
        setWeatherError(msg);
        if (options?.notifyOnError) {
          addClientNotification("warning", "Meteo", msg);
        }
        return null;
      }
    },
    [addClientNotification],
  );

  const loadWeatherByGpsOrDefault = useCallback(
    async (
      isRefresh = false,
      options?: { preserveValidOnError?: boolean; notifyOnError?: boolean },
    ) => {
      if (!isRefresh) await fetchWeather("", options);
      const tryNativeLocation = async () => {
        const nativeLoc = readAndroidLocation();
        if (nativeLoc) {
          await fetchWeather(
            `lat=${encodeURIComponent(nativeLoc.lat.toFixed(4))}&lon=${encodeURIComponent(nativeLoc.lon.toFixed(4))}`,
            options,
          );
          return true;
        }
        return false;
      };
      if (await tryNativeLocation()) {
        return;
      }
      // Su refresh desktop/web senza GPS precedentemente agganciato aggiorna subito la città attiva senza attendere timeout WebView2
      if ((isRefresh && !weatherGpsRef.current) || !("geolocation" in navigator)) {
        if (isRefresh || !weatherRef.current?.ok) {
          await fetchWeather(lastWeatherParamsRef.current || "", options);
        }
        return;
      }
      await new Promise<void>((resolve) => {
        let settled = false;
        const finish = () => {
          if (settled) return true;
          settled = true;
          window.clearTimeout(hardTimer);
          return false;
        };
        const fallbackFetch = async () => {
          if (isRefresh || !weatherRef.current?.ok) {
            await fetchWeather(lastWeatherParamsRef.current || "", options);
          }
          resolve();
        };
        // Hard timeout di sicurezza per WebView2/browser in background che non invocano callback geolocation
        const hardTimer = window.setTimeout(() => {
          if (!finish()) {
            void fallbackFetch();
          }
        }, WEATHER_GPS_TIMEOUT_MS + 400);

        try {
          navigator.geolocation.getCurrentPosition(
            async (pos) => {
              if (finish()) return;
              await fetchWeather(
                `lat=${encodeURIComponent(pos.coords.latitude.toFixed(4))}&lon=${encodeURIComponent(pos.coords.longitude.toFixed(4))}`,
                options,
              );
              resolve();
            },
            async () => {
              if (finish()) return;
              await fallbackFetch();
            },
            {
              enableHighAccuracy: false,
              timeout: WEATHER_GPS_TIMEOUT_MS,
              maximumAge: isRefresh ? 60_000 : 300_000,
            },
          );
        } catch {
          if (!finish()) {
            void fallbackFetch();
          }
        }
      });
    },
    [fetchWeather],
  );

  const loadWeatherFromSettings = useCallback(
    async (meteoRaw?: ImpostazioniComplete["meteo"] | null) => {
      if (!meteoRaw || meteoRaw.modo !== "manuale") {
        weatherModeRef.current = "auto";
        await loadWeatherByGpsOrDefault(false);
        return;
      }
      weatherModeRef.current = "manual";
      if (meteoRaw.lat !== null && meteoRaw.lon !== null) {
        await fetchWeather(
          `lat=${encodeURIComponent(meteoRaw.lat)}&lon=${encodeURIComponent(meteoRaw.lon)}&nome=${encodeURIComponent(meteoRaw.nome || meteoRaw.citta || "")}`,
        );
      } else if (meteoRaw.citta) {
        await fetchWeather(`citta=${encodeURIComponent(meteoRaw.citta)}`);
      } else {
        await fetchWeather("citta=Palermo");
      }
    },
    [fetchWeather, loadWeatherByGpsOrDefault],
  );

  const runWeatherRefresh = useCallback(
    async (background = false) => {
      if (weatherRefreshingRef.current) return;
      weatherRefreshingRef.current = true;
      setWeatherRefreshing(true);
      const opts = {
        preserveValidOnError: background,
        notifyOnError: !background,
      };
      try {
        if (weatherModeRef.current === "auto" || weatherGpsRef.current) {
          await loadWeatherByGpsOrDefault(true, opts);
        } else {
          await fetchWeather(lastWeatherParamsRef.current || "citta=Palermo", opts);
        }
      } finally {
        weatherRefreshingRef.current = false;
        setWeatherRefreshing(false);
      }
    },
    [loadWeatherByGpsOrDefault, fetchWeather],
  );

  const refreshWeather = useCallback(async () => {
    await runWeatherRefresh(false);
  }, [runWeatherRefresh]);

  // Ref stabile per timer periodico e resume da background/rete senza alterare il bootstrap
  const refreshWeatherRef = useRef((background = false) => runWeatherRefresh(background));
  refreshWeatherRef.current = (background = false) => runWeatherRefresh(background);

  const refreshContinuity = useCallback(async () => {
    try {
      const state = await getTransport().getContinuityState();
      setContinuity(state);
    } catch { }
  }, []);

  /**
   * Esegue un ciclo di sincronizzazione E2EE cross-device (`startup` / `check` / `push` / `shutdown`).
   *
   * Comportamento handoff trasparente:
   * - Se il server segnala `pending_handoff` e non c'è uno streaming locale in corso, applica
   *   immediatamente memoria e conversazione remota aprendo la chat senza chiedere click di conferma.
   * - In caso contrario importa eventuali nuovi fatti/chat (solo se la conversazione locale è vuota)
   *   e ricarica i modelli AI qualora siano state importate nuove chiavi API dal Vault remoto.
   */
  const triggerAutoSync = useCallback(
    async (reason: "check" | "push" | "startup" | "shutdown") => {
      if ((reason === "check" || reason === "startup") && isStreamingRef.current) return;
      try {
        const res = await getTransport().runAutoSync(reason);
        setContinuity(res.continuity);
        if (!res.skipped) {
          // Continuità cross-device trasparente: applica subito l'handoff remoto senza banner né click
          if (res.continuity.pending_handoff && !isStreamingRef.current) {
            try {
              const handoff = await getTransport().acceptSessionHandoff();
              setContinuity(handoff.continuity);
              if (handoff.applied) {
                setFacts(handoff.memory.fatti || []);
                if (handoff.memory.conversazione && handoff.memory.conversazione.length > 0) {
                  setMessages(handoff.memory.conversazione);
                  setChatMinimized(false);
                }
              }
            } catch { }
          } else if (res.facts_imported > 0 || res.chats_imported > 0) {
            const isIdleConversation = messagesRef.current.length === 0;
            await loadMemory(isIdleConversation);
          }
          if (res.keys_imported > 0) {
            setOfflineNotifDismissed(false);
            setAiControlsEnabled(true);
            await loadAiModels("", null, true);
          }
        }
      } catch { }
    },
    [loadAiModels, loadMemory],
  );

  // Debounce di 3,5 s per accorpare più modifiche ravvicinate (messaggi, note, fork) in un unico push E2EE.
  const scheduleAutoSyncPush = useCallback(() => {
    if (autoSyncDebounceRef.current !== null) {
      window.clearTimeout(autoSyncDebounceRef.current);
    }
    autoSyncDebounceRef.current = window.setTimeout(() => {
      autoSyncDebounceRef.current = null;
      if (!isStreamingRef.current) {
        void triggerAutoSync("push");
      }
    }, 3500);
  }, [triggerAutoSync]);

  const loadProactiveState = useCallback(async () => {
    try {
      const next = await getTransport().getProactiveState();
      setProactiveState(next);
    } catch { }
  }, []);

  // Aggiorna Briefing e alert proattivi inviando fino a 2 notifiche native fuori dalla fascia silenziosa.
  const refreshProactive = useCallback(async (forceBriefing = false) => {
    setProactiveBusy(true);
    try {
      const res = await getTransport().evaluateProactive(forceBriefing, weatherRef.current);
      setProactiveState(res.state);
      if (forceBriefing) {
        setBriefingNotifDismissed(false);
      }
      if (
        res.state.prefs.native_notifications &&
        !res.state.quiet_hours_active &&
        res.new_alerts.length > 0
      ) {
        for (const alert of res.new_alerts.slice(0, 2)) {
          await dispatchNativeNotification(alert.title, alert.body, alert.id);
        }
      }
    } catch { } finally {
      setProactiveBusy(false);
    }
  }, []);

  const saveProactivePrefs = useCallback(async (prefs: ProactivePreferences) => {
    setProactiveBusy(true);
    try {
      const next = await getTransport().saveProactivePrefs(prefs);
      setProactiveState(next);
    } catch { } finally {
      setProactiveBusy(false);
    }
  }, []);

  const dismissProactiveAlert = useCallback(async (alertId: string) => {
    try {
      const next = await getTransport().dismissProactiveAlert(alertId);
      setProactiveState(next);
    } catch { }
  }, []);

  const resetProactiveHabits = useCallback(async () => {
    try {
      const next = await getTransport().resetProactiveHabits();
      setProactiveState(next);
    } catch { }
  }, []);

  // Apre il pannello rapido (Ctrl+K / hotkey / Tray / Tile o Assistente Android) etichettando la sorgente.
  const openQuickOverlay = useCallback((source = "menu") => {
    setQuickOverlaySource(
      source === "hotkey"
        ? "Scorciatoia globale"
        : source === "tray"
          ? "System Tray"
          : source === "quick_tile"
            ? "Tile Android"
            : source === "widget_voice"
              ? "Widget Android"
              : source === "assist"
                ? "Assistente Android"
                : source === "kbd"
                  ? "Ctrl+K"
                  : "",
    );
    setQuickOverlayOpen(true);
  }, []);

  // Attiva/disattiva la scorciatoia globale OS su Desktop e persiste la scelta nelle impostazioni.
  const toggleHotkey = useCallback(async () => {
    const next = !hotkeyEnabled;
    try {
      const res = await getTransport().setGlobalShortcut?.(next, hotkeyCombo);
      if (res && !res.ok) {
        addClientNotification("warning", "Scorciatoia", res.error || "Scorciatoia globale occupata o non disponibile.");
        setHotkeyEnabled(Boolean(res.enabled));
        return;
      }
      const actualEnabled = res ? res.enabled : next;
      setHotkeyEnabled(actualEnabled);
      await getTransport().saveSettings({ hotkey_attiva: actualEnabled, hotkey_combo: res?.shortcut || hotkeyCombo });
    } catch (err) {
      const msg = err instanceof Error ? err.message : "Impossibile aggiornare la scorciatoia globale.";
      addClientNotification("warning", "Scorciatoia", msg);
    }
  }, [hotkeyEnabled, hotkeyCombo, addClientNotification]);

  // Attiva/disattiva l'avvio automatico in background all'accensione del sistema Desktop.
  const toggleAutostart = useCallback(async () => {
    const next = !autostartEnabled;
    try {
      const res = await getTransport().setAutostart?.(next);
      if (res && !res.ok) {
        addClientNotification("warning", "Avvio automatico", res.error || "Impossibile aggiornare avvio automatico.");
        setAutostartEnabled(Boolean(res.enabled));
        return;
      }
      setAutostartEnabled(res ? Boolean(res.enabled) : next);
    } catch (err) {
      const msg = err instanceof Error ? err.message : "Errore avvio automatico sistema.";
      addClientNotification("warning", "Avvio automatico", msg);
    }
  }, [autostartEnabled, addClientNotification]);

  // Intercettore log client e navigazione TV D-pad
  useEffect(() => {
    applyTvMode(tvMode);
    const uninstallTv = installTvNavigation(() => tvModeRef.current);

    const origWarn = console.warn;
    const origError = console.error;
    let insideHook = false;
    const fmt = (args: unknown[]) =>
      args.map((a) => (a instanceof Error ? a.message : typeof a === "string" ? a : JSON.stringify(a))).join(" ");

    console.warn = (...args: unknown[]) => {
      if (!insideHook) {
        insideHook = true;
        try {
          addClientNotification("warning", "Browser", fmt(args));
        } finally {
          insideHook = false;
        }
      }
      origWarn.apply(console, args);
    };
    console.error = (...args: unknown[]) => {
      if (!insideHook) {
        insideHook = true;
        try {
          addClientNotification("error", "Browser", fmt(args));
        } finally {
          insideHook = false;
        }
      }
      origError.apply(console, args);
    };

    const onWinErr = (ev: ErrorEvent) => {
      addClientNotification("error", "Frontend", ev.message || "Errore JavaScript non gestito");
    };
    const onRej = (ev: PromiseRejectionEvent) => {
      const r = ev.reason;
      addClientNotification("error", "Frontend", r instanceof Error ? r.message : String(r || "Promise non gestita"));
    };
    window.addEventListener("error", onWinErr);
    window.addEventListener("unhandledrejection", onRej);

    return () => {
      uninstallTv();
      console.warn = origWarn;
      console.error = origError;
      window.removeEventListener("error", onWinErr);
      window.removeEventListener("unhandledrejection", onRej);
    };
  }, [addClientNotification, tvMode]);

  // Bootstrap iniziale orchestrato di ATLAS:
  // 1. Legge le impostazioni con fino a 5 retry (400 ms) per attendere l'avvio del backend locale.
  // 2. Applica aspetto (tema/colore/font), lancia il fetch meteo iniziale e sincronizza il catalogo modelli AI.
  // 3. Se mancano chiavi AI apre l'Onboarding al primo avvio, altrimenti la modale Chiavi API.
  // 4. Carica telemetria, profilo dispositivo, autostart Desktop, nuova sessione chat, memoria e stato E2EE.
  // 5. Esegue `triggerAutoSync("startup")` e passa il meteo già scaricato al motore proattivo (timeout 2,5 s)
  //    così da evitare una doppia chiamata HTTP meteo al boot.
  useEffect(() => {
    let active = true;
    const init = async () => {
      setModels([]);
      setModelsTitle("Sincronizzazione modelli in corso...");

      let imp: ImpostazioniComplete | null = null;
      for (let i = 0; i < 5; i += 1) {
        try {
          imp = await getTransport().getSettings(true);
          break;
        } catch {
          if (i < 4) await new Promise((r) => setTimeout(r, 400));
        }
      }
      if (!active) return;

      let bootWeatherPromise: Promise<void> = Promise.resolve();
      if (imp) {
        if (imp.resolved) {
          (window as unknown as { NOME_UTENTE?: string }).NOME_UTENTE = imp.resolved.nome_utente || "";
        }
        setFastThinking(imp.ragionamento_rapido !== false);
        setHotkeyEnabled(Boolean(imp.hotkey_attiva));
        if (imp.hotkey_combo) setHotkeyCombo(imp.hotkey_combo);
        const appCfg: AppearanceConfig = {
          modeId: normalizeThemeModeId(imp.modo_tema),
          colorId: imp.colore || imp.tema || "holo-cyan",
          fontId: imp.font || "holo-hud",
        };
        setSavedAppearance(appCfg);
        applyAppearanceToDom(
          appCfg,
          weatherRef.current ? { sunrise: weatherRef.current.sunrise, sunset: weatherRef.current.sunset } : null,
        );
        bootWeatherPromise = loadWeatherFromSettings(imp.meteo || null);

        const hasKey = Boolean(imp.resolved?.has_api_key) || Boolean(imp.resolved?.ai_online);
        setAiControlsEnabled(hasKey);
        const activeUid =
          imp.resolved?.ai_uid
          || (imp.ai_provider && imp.ai_model ? `${imp.ai_provider}::${imp.ai_model}` : "")
          || (imp.gemini_model ? `gemini::${imp.gemini_model}` : DEFAULT_AI_UID);

        const syncedCatalog = imp.resolved?.models_catalog || null;
        await loadAiModels(activeUid, syncedCatalog, !syncedCatalog);
        updateOnlineIndicator(Boolean(imp.resolved?.ai_online));

        if (!hasKey) {
          let done = false;
          try {
            done = window.localStorage.getItem(ONBOARDING_DONE_KEY) === "1";
          } catch { }
          if (!done) {
            setOnboardingOpen(true);
          } else {
            setSettingsInfoMsg("Configura almeno la chiave Google Gemini (o un altro provider) per iniziare.");
            setSettingsOpen(true);
          }
        }
      } else {
        setAiControlsEnabled(false);
        bootWeatherPromise = fetchWeather().then(() => undefined);
        await loadAiModels(DEFAULT_AI_UID, null, true);
        updateOnlineIndicator(false);
      }

      refreshStats();
      await refreshDeviceProfile(false);
      if (isDesktopNative) {
        try {
          const autoRes = await getTransport().getAutostartStatus?.();
          if (autoRes?.supported) {
            setAutostartEnabled(Boolean(autoRes.enabled));
          }
        } catch { }
      }
      try {
        await getTransport().newChat();
      } catch { }
      await loadMemory(true);
      refreshNotifications();
      await refreshContinuity();
      await loadProactiveState();
      lastAutoCheckTsRef.current = Date.now();
      if (active) {
        void triggerAutoSync("startup");
        // Handoff automatico del meteo di avvio verso ProactiveService evitando doppie chiamate di rete
        void Promise.race([
          bootWeatherPromise.catch(() => undefined),
          new Promise<void>((r) => window.setTimeout(r, 2500)),
        ]).then(() => {
          if (active) void refreshProactive(false);
        });
      }
    };

    init();

    const statsTimer = window.setInterval(() => {
      refreshStats();
      refreshNotifications();
    }, 4000);

    return () => {
      active = false;
      window.clearInterval(statsTimer);
      if (autoSyncDebounceRef.current !== null) {
        window.clearTimeout(autoSyncDebounceRef.current);
      }
    };
  }, [fetchWeather, loadAiModels, loadMemory, loadProactiveState, loadWeatherFromSettings, refreshContinuity, refreshDeviceProfile, refreshNotifications, refreshProactive, refreshStats, triggerAutoSync, updateOnlineIndicator]);

  // Scheduler meteo resiliente:
  // - Controllo ogni 60 s: se il meteo è valido aggiorna ogni 10 min (`WEATHER_REFRESH_INTERVAL_MS`).
  // - Se manca o è fallito ritenta ogni 45 s (`WEATHER_RETRY_INTERVAL_MS`).
  // - Su ritorno in focus/visibilità (con gap >= 30 s) o ripristino rete (`online`, gap 2 s) forza il recupero.
  useEffect(() => {
    const maybeRefreshWeather = (forceOnlineRecovery = false) => {
      if (weatherRefreshingRef.current) return;
      const now = Date.now();
      const hasValidWeather = Boolean(weatherRef.current?.ok);
      if (!hasValidWeather) {
        const minGap = forceOnlineRecovery ? 2000 : WEATHER_RETRY_INTERVAL_MS;
        if (now - lastWeatherAttemptTsRef.current >= minGap) {
          void refreshWeatherRef.current(true);
        }
        return;
      }
      if (now - lastWeatherSuccessTsRef.current >= WEATHER_REFRESH_INTERVAL_MS) {
        void refreshWeatherRef.current(true);
      }
    };

    const weatherTicker = window.setInterval(() => {
      maybeRefreshWeather(false);
    }, 60_000);

    const onVisibilityOrFocus = () => {
      if (document.visibilityState && document.visibilityState !== "visible") return;
      if (Date.now() - lastWeatherAttemptTsRef.current < WEATHER_MIN_RESUME_GAP_MS) return;
      maybeRefreshWeather(false);
    };

    const onNetworkOnline = () => {
      maybeRefreshWeather(true);
    };

    document.addEventListener("visibilitychange", onVisibilityOrFocus);
    window.addEventListener("focus", onVisibilityOrFocus);
    window.addEventListener("online", onNetworkOnline);
    return () => {
      window.clearInterval(weatherTicker);
      document.removeEventListener("visibilitychange", onVisibilityOrFocus);
      window.removeEventListener("focus", onVisibilityOrFocus);
      window.removeEventListener("online", onNetworkOnline);
    };
  }, []);

  // Aggiornamento periodico automatico di Briefing e alert proattivi (clamp tra 5 e 10 minuti).
  useEffect(() => {
    const enabled = proactiveState?.prefs?.enabled !== false;
    const refreshMin = proactiveState?.prefs?.briefing_refresh_minutes ?? 30;
    const pollMinutes = refreshMin > 0 ? Math.min(10, Math.max(5, refreshMin)) : enabled ? 10 : 0;
    if (pollMinutes <= 0) return;

    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible" && !isStreamingRef.current) {
        void refreshProactive(false);
      }
    }, pollMinutes * 60_000);

    return () => {
      window.clearInterval(timer);
    };
  }, [proactiveState?.prefs?.enabled, proactiveState?.prefs?.briefing_refresh_minutes, refreshProactive]);

  // Modalità Auto: sincronizza Chiaro/Scuro in tempo reale agli orari di alba e tramonto
  useEffect(() => {
    if (savedAppearance.modeId !== "auto" || themesOpen) return;
    const sun: SunSchedule | null = weather?.sunrise || weather?.sunset
      ? { sunrise: weather.sunrise, sunset: weather.sunset }
      : null;
    applyAppearanceToDom(savedAppearance, sun);
    const timer = window.setInterval(() => {
      applyAppearanceToDom(savedAppearance, sun);
    }, 60_000);
    return () => {
      window.clearInterval(timer);
    };
  }, [savedAppearance, themesOpen, weather?.sunrise, weather?.sunset]);

  // Scheduler auto-sync E2EE configurabile:
  // - Rispetta l'intervallo scelto dall'utente (min 1 min); se disattivo ma c'è backup giornaliero controlla ogni 15 min.
  // - Mette in pausa i check in background se `auto_sync_allow_background === false`.
  // - Al ritorno in scheda visibile esegue un check rapido se sono passati almeno 45 s dall'ultimo controllo.
  useEffect(() => {
    const intervalMin = continuity?.auto_sync_interval_minutes ?? 2;
    const allowBg = continuity?.auto_sync_allow_background !== false;
    const hasDailyBackup = continuity?.auto_sync_daily_backup_hour !== null && continuity?.auto_sync_daily_backup_hour !== undefined;

    const runIfAllowed = () => {
      if (isStreamingRef.current) return;
      if (!allowBg && document.visibilityState !== "visible") return;
      lastAutoCheckTsRef.current = Date.now();
      void triggerAutoSync("check");
    };

    const pollMs =
      intervalMin > 0
        ? Math.max(1, intervalMin) * 60_000
        : hasDailyBackup
          ? 15 * 60_000
          : 0;
    const continuityTimer = pollMs > 0 ? window.setInterval(runIfAllowed, pollMs) : null;

    const onVisibilityChange = () => {
      if (intervalMin <= 0 && !hasDailyBackup) return;
      if (document.visibilityState === "visible" && !isStreamingRef.current) {
        const now = Date.now();
        if (now - lastAutoCheckTsRef.current >= 45000) {
          lastAutoCheckTsRef.current = now;
          void triggerAutoSync("check");
        }
      }
    };
    document.addEventListener("visibilitychange", onVisibilityChange);

    return () => {
      if (continuityTimer !== null) {
        window.clearInterval(continuityTimer);
      }
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [
    continuity?.auto_sync_interval_minutes,
    continuity?.auto_sync_allow_background,
    continuity?.auto_sync_daily_backup_hour,
    triggerAutoSync,
  ]);

  // Auto-salvataggio chat ogni 30 s + flush e sync E2EE in chiusura/background (`visibilitychange`/`pagehide`).
  // Un guard anti-duplicato da 4 s evita di eseguire due flush consecutivi su eventi ravvicinati.
  useEffect(() => {
    const flushAndSyncExit = () => {
      if (isStreamingRef.current) return;
      const now = Date.now();
      if (now - lastShutdownFlushTsRef.current < 4000) return;
      lastShutdownFlushTsRef.current = now;
      void getTransport().saveCurrentChat().catch(() => false);
      void triggerAutoSync("shutdown");
    };

    const autoSaveTimer = window.setInterval(() => {
      if (isStreamingRef.current) return;
      const hasUserContent =
        messagesRef.current.some((m) => !m.isSystem && m.role === "user") || factsRef.current.length > 0;
      if (hasUserContent) {
        void getTransport().saveCurrentChat().catch(() => false);
      }
    }, 30_000);

    const onVisibilityHide = () => {
      if (document.visibilityState === "hidden") {
        flushAndSyncExit();
      }
    };
    const onPageHide = () => {
      flushAndSyncExit();
    };

    document.addEventListener("visibilitychange", onVisibilityHide);
    window.addEventListener("pagehide", onPageHide);
    return () => {
      window.clearInterval(autoSaveTimer);
      document.removeEventListener("visibilitychange", onVisibilityHide);
      window.removeEventListener("pagehide", onPageHide);
    };
  }, [triggerAutoSync]);

  // Pop-up temporaneo non invasivo per nuovo Briefing o alert Attività.
  // Deduplica via `shownToastIdsRef` e rispetta lo Scudo Focus (lascia passare solo alert `critical`).
  useEffect(() => {
    const topAlert = proactiveState?.alerts?.[0] ?? null;
    const briefing = proactiveState?.briefing ?? null;
    let candidate: BriefingToastData | null = null;
    if (topAlert) {
      candidate = {
        id: `alert:${topAlert.id}`,
        title: topAlert.title,
        body: topAlert.body,
        severity: topAlert.severity,
      };
    } else if (briefing) {
      const briefKey = `briefing:${briefing.generated_at || briefing.greeting}`;
      candidate = {
        id: briefKey,
        title: "Briefing di Oggi",
        body: briefing.weather_summary || briefing.highlights[0] || briefing.greeting,
        severity: "info",
      };
    }
    if (!candidate || shownToastIdsRef.current.has(candidate.id)) return;
    if (routinesOverview?.notif_digest?.shield_active && candidate.severity !== "critical") {
      return;
    }
    shownToastIdsRef.current.add(candidate.id);
    setBriefingToast(candidate);
  }, [proactiveState, routinesOverview?.notif_digest?.shield_active]);

  // Routine Contestuali, Modalità Focus live & Notifiche Intelligenti (Fase 12):
  // valuta ogni 60 s i trigger automatici ed esegue gli eventuali prompt pendenti in chat.
  const refreshRoutinesOverview = useCallback(async () => {
    try {
      const data = await getTransport().getRoutinesFocusOverview();
      setRoutinesOverview(data);
    } catch {
      // Ignora su trasporti senza modulo routine
    }
  }, []);

  useEffect(() => {
    void refreshRoutinesOverview();
    const onUpdated = () => {
      void refreshRoutinesOverview();
    };
    window.addEventListener("atlas:routines-updated", onUpdated);

    const evalTimer = window.setInterval(() => {
      if (isStreamingRef.current) return;
      void getTransport()
        .evaluateContextRoutines()
        .then((runs) => {
          for (const run of runs) {
            for (const p of run.pending_prompts) {
              if (p.trim()) void sendMessageRef.current(p);
            }
          }
          return refreshRoutinesOverview();
        })
        .catch(() => {});
    }, 60_000);

    return () => {
      window.removeEventListener("atlas:routines-updated", onUpdated);
      window.clearInterval(evalTimer);
    };
  }, [refreshRoutinesOverview]);

  // Countdown locale 1 Hz della pillola Focus; a zero richiede subito il refresh completo dal backend.
  useEffect(() => {
    if (!routinesOverview?.focus.active) return;
    const tick = window.setInterval(() => {
      setRoutinesOverview((prev) => {
        if (!prev || !prev.focus.active) return prev;
        const nextRem = Math.max(0, (prev.focus.remaining_seconds || 0) - 1);
        if (nextRem === 0) {
          void refreshRoutinesOverview();
        }
        return {
          ...prev,
          focus: {
            ...prev.focus,
            remaining_seconds: nextRem,
          },
        };
      });
    }, 1000);
    return () => window.clearInterval(tick);
  }, [routinesOverview?.focus.active, refreshRoutinesOverview]);

  // Chiusura automatica del toast Briefing dopo 7 secondi di visualizzazione.
  useEffect(() => {
    if (!briefingToast) return;
    const timer = window.setTimeout(() => {
      setBriefingToast(null);
    }, 7000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [briefingToast]);

  // Mette in pausa le animazioni GPU pesanti dell'orb quando una modale è aperta (fluidità mobile)
  useEffect(() => {
    document.body.classList.toggle("has-open-modal", anyModalOpen);
    return () => {
      document.body.classList.remove("has-open-modal");
    };
  }, [anyModalOpen]);

  // Invio messaggio in streaming SSE con gestione di 4 eventi:
  // - `status`: aggiorna stato testuale dell'orb e del thinking indicator.
  // - `meta`: salva fonti web e traccia `agent_steps` del motore agentico.
  // - `delta`: accoda progressivamente il testo e, se attivato dal Wake Word, alimenta la coda TTS
  //            estraendo le frasi già complete (`extractReadySentences`) per latenza minima.
  // - `done`: finalizza messaggio, eventuale azione pendente Workspace, fallback SLM On-Device (Livello 3),
  //           azioni client (`APRI_APP`, `APRI_URL`, `MEMORIZZA`), flush TTS finale e push auto-sync.
  const sendMessage = useCallback(
    async (rawText: string) => {
      const text = rawText.trim();
      if (!text || !aiControlsEnabled || isStreaming) return;
      stopAllSpeech();
      recordRecentCommand(text);
      ttsEmittedLenRef.current = 0;
      const userMsg: MessaggioChat = { role: "user", text, time: nowTimeHHMM() };
      const streamId = `stream-${Date.now()}`;
      setChatMinimized(false);
      setMessages((prev) => [
        ...prev,
        userMsg,
        { id: streamId, role: "model", text: "", time: nowTimeHHMM() },
      ]);
      setIsStreaming(true);
      setStreamStatus("Sto elaborando...");
      setOrbState("thinking");
      setOrbLabel("Sto elaborando...");

      let fontiMeta: FonteWeb[] = [];
      let agentStepsMeta: NonNullable<typeof evtStepsHolder> = [];
      const evtStepsHolder = undefined as unknown as MessaggioChat["agent_steps"];
      let fullReply = "";
      try {
        await getTransport().streamChat(text, weather, (evt) => {
          if (evt.type === "status" && evt.text) {
            setStreamStatus(evt.text);
            setOrbLabel(evt.text);
          } else if (evt.type === "meta") {
            if (evt.fonti) fontiMeta = evt.fonti;
            if (evt.agent_steps && evt.agent_steps.length > 0) {
              agentStepsMeta = evt.agent_steps;
              const lastStep = evt.agent_steps[evt.agent_steps.length - 1];
              const stepLabel = `${lastStep.phase}: ${lastStep.description}`;
              setStreamStatus(stepLabel);
              setOrbLabel(stepLabel);
              setMessages((prev) =>
                prev.map((m) => (m.id === streamId ? { ...m, agent_steps: agentStepsMeta } : m)),
              );
            } else if (fontiMeta.length > 0) {
              setStreamStatus("Sintesi delle fonti web...");
              setOrbLabel("Sintesi delle fonti web...");
            }
          } else if (evt.type === "delta" && evt.text) {
            fullReply += evt.text;
            setMessages((prev) =>
              prev.map((m) => (m.id === streamId ? { ...m, text: fullReply } : m)),
            );
            if (speakNextReplyRef.current && ttsQueueRef.current) {
              const { sentences, nextLen } = extractReadySentences(fullReply, ttsEmittedLenRef.current);
              ttsEmittedLenRef.current = nextLen;
              for (const sent of sentences) {
                ttsQueueRef.current.enqueue(sent, null);
              }
            }
          } else if (evt.type === "done") {
            fullReply = evt.risposta ?? fullReply;
            const finalFonti = evt.fonti || fontiMeta;
            const finalSteps = evt.agent_steps && evt.agent_steps.length > 0 ? evt.agent_steps : agentStepsMeta;
            const pending = evt.pending_action ?? null;
            const replyTime = nowTimeHHMM();
            const slmCandidatePrompt =
              evt.fallback_stage && evt.slm_prompt ? evt.slm_prompt : null;
            const resolvedAiStage = evt.ai_stage;
            const resolvedAiLabel = evt.ai_provider_label;
            setMessages((prev) =>
              prev.map((m) =>
                m.id === streamId
                  ? {
                      id: undefined,
                      role: "model",
                      text: fullReply,
                      time: replyTime,
                      fonti: finalFonti,
                      agent_steps: finalSteps.length > 0 ? finalSteps : undefined,
                      pending_action: pending,
                      pending_action_status: pending ? "pending" : undefined,
                      ai_stage: resolvedAiStage,
                      ai_provider_label: resolvedAiLabel,
                    }
                  : m,
              ),
            );
            // Livello 3: se i livelli Cloud/Localhost/Mesh falliscono, tenta SLM On-Device OS prima del fallback deterministico
            if (slmCandidatePrompt) {
              void tryGenerateOnDeviceSlm(slmCandidatePrompt).then((slmRes) => {
                if (!slmRes.ok || !slmRes.text) return;
                const slmStageLabel = `SLM On-Device · ${slmRes.backend || "OS"}`;
                const decorated = `${slmRes.text}\n\n_(Risposta offline on-device via ${slmRes.backend || "SLM"})_`;
                setMessages((prev) =>
                  prev.map((m) =>
                    m.role === "model" && m.time === replyTime && m.text === fullReply
                      ? {
                          ...m,
                          text: decorated,
                          ai_stage: "slm_on_device",
                          ai_provider_label: slmStageLabel,
                        }
                      : m,
                  ),
                );
                if (speakNextReplyRef.current) {
                  void speakText(slmRes.text);
                }
              });
            }
            if (evt.azione?.startsWith("MEMORIZZA")) loadMemory(false);
            if (evt.azione?.startsWith("APRI_APP:")) {
              const appTarget = evt.azione.slice("APRI_APP:".length).trim();
              const nativeBridge = getAtlasAndroidBridge();
              if (appTarget && nativeBridge?.launchApp) {
                try {
                  nativeBridge.launchApp(appTarget);
                } catch { }
              }
            } else if (evt.azione?.startsWith("APRI_URL:")) {
              const targetUrl = evt.azione.slice("APRI_URL:".length).trim();
              if (/^https?:\/\//i.test(targetUrl)) {
                void getTransport().openExternalUrl?.(targetUrl);
              }
            }
            if (evt.nome_utente !== undefined) {
              (window as unknown as { NOME_UTENTE?: string }).NOME_UTENTE = evt.nome_utente;
            }
            setOrbState("idle");
            setOrbLabel("Pronto!");
            scheduleAutoSyncPush();
            void loadProactiveState();
            if (speakNextReplyRef.current && fullReply.trim()) {
              speakNextReplyRef.current = false;
              if (ttsQueueRef.current && ttsEmittedLenRef.current > 0) {
                ttsQueueRef.current.flushRemainder(fullReply, ttsEmittedLenRef.current, null);
              } else {
                void speakText(fullReply);
              }
            }
          } else if (evt.type === "error") {
            throw new Error(evt.message || "Errore risposta AI");
          }
        });
      } catch (err) {
        speakNextReplyRef.current = false;
        const msg = err instanceof Error ? err.message : "Errore di connessione con il server di ATLAS.";
        setMessages((prev) =>
          prev.map((m) =>
            m.id === streamId ? { id: undefined, role: "model", text: msg, time: nowTimeHHMM() } : m,
          ),
        );
        addClientNotification("error", "Chat AI", msg);
      } finally {
        setIsStreaming(false);
        setStreamStatus("");
        setOrbState("idle");
        setOrbLabel("Pronto!");
      }
    },
    [aiControlsEnabled, isStreaming, weather, loadMemory, addClientNotification, speakText, stopAllSpeech],
  );
  const sendMessageRef = useRef(sendMessage);
  sendMessageRef.current = sendMessage;

  // Sincronizza configurazione Wake Word ed eventi aggiornamento memoria da modali/plugin
  useEffect(() => {
    const onWakeCfgChanged = (evt: Event) => {
      const detail = (evt as CustomEvent<WakeWordConfig>).detail;
      if (detail) setWakeWordCfg(detail);
    };
    const onMemoryUpdated = () => {
      void loadMemory(false);
    };
    window.addEventListener(WAKEWORD_EVENT_NAME, onWakeCfgChanged);
    window.addEventListener("atlas:memory-updated", onMemoryUpdated);
    return () => {
      window.removeEventListener(WAKEWORD_EVENT_NAME, onWakeCfgChanged);
      window.removeEventListener("atlas:memory-updated", onMemoryUpdated);
    };
  }, [loadMemory]);

  // Ciclo di vita motore Wake Word ("Hey ATLAS"): avvia in ascolto continuo se abilitato e
  // implementa il Barge-in immediato (interrompe il TTS in corso appena riconosce la parola di attivazione).
  useEffect(() => {
    const engine = new WakeWordEngine(wakeWordCfg, {
      onWakeWord: (command) => {
        if (!aiControlsEnabledRef.current) return;
        // Barge-in: se ATLAS sta parlando o caricando voce, interrompe istantaneamente l'audio.
        stopAllSpeech();
        if (command) {
          speakNextReplyRef.current = wakeWordCfg.autoSpeakReply;
          setOrbLabel("Comando vocale ricevuto...");
          void sendMessageRef.current(command);
        } else {
          setOrbState("active");
          setOrbLabel("Dimmi pure, ti ascolto...");
          const inputEl = document.getElementById("chat-input") as HTMLInputElement | null;
          inputEl?.focus();
        }
      },
      onStatusChange: (status, errMsg) => {
        setWakeWordStatus(status);
        if (errMsg && (status === "blocked" || status === "unsupported")) {
          addClientNotification("warning", "Wake Word", errMsg);
        }
      },
    });
    wakeEngineRef.current = engine;
    if (wakeWordCfg.enabled) engine.start();
    return () => {
      engine.stop();
      wakeEngineRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    wakeEngineRef.current?.updateConfig(wakeWordCfg);
  }, [wakeWordCfg]);

  useEffect(() => {
    // In modalità Live ("Hey ATLAS") lasciamo attivo l'ascolto durante il TTS per supportare il Barge-in.
    wakeEngineRef.current?.setPaused(isStreaming || voicesOpen);
  }, [isStreaming, voicesOpen]);

  const openSavedChatById = useCallback(async (chatId: string) => {
    const data = await getTransport().openSavedChat(chatId);
    const conv = data.chat?.messaggi || [];
    setMessages(conv.length > 0 ? conv : [{ role: "model", text: "Chat caricata. Come posso aiutarti?", time: nowTimeHHMM() }]);
    setChatMinimized(false);
    if (data.chat?.appunti) {
      setFacts(data.chat.appunti);
    }
    await loadMemory(false);
    scheduleAutoSyncPush();
  }, [loadMemory, scheduleAutoSyncPush]);

  const startNewChat = useCallback(async () => {
    try {
      await getTransport().newChat();
      setFacts([]);
      await loadMemory(false);
      setMessages([]);
      setChatMinimized(false);
      setIdleGreeting((prev) => pickRandomGreeting(prev));
      scheduleAutoSyncPush();
    } catch { }
  }, [loadMemory, scheduleAutoSyncPush]);

  // Context dati condivisi per tutti i plugin modulari
  const pluginDataContext = useMemo<AtlasPluginDataContext>(
    () => ({
      stats,
      refreshStats,
      deviceProfile,
      refreshDeviceProfile,
      launchApp,
      facts,
      addFact: async (testo: string) => {
        await getTransport().addMemory(testo);
        await loadMemory(false);
        scheduleAutoSyncPush();
      },
      deleteFact: async (id: number) => {
        await getTransport().deleteMemory(id);
        await loadMemory(false);
        scheduleAutoSyncPush();
      },
      weather,
      weatherRefreshing,
      weatherLastUpdated,
      weatherError,
      refreshWeather,
      selectWeatherCity: async (city: string) => {
        weatherModeRef.current = "manual";
        await getTransport().saveSettings({ meteo: { modo: "manuale", citta: city, lat: null, lon: null, nome: city } });
        await fetchWeather(`citta=${encodeURIComponent(city)}`);
      },
      selectWeatherSuggestion: async (item: WeatherSuggestion) => {
        weatherModeRef.current = "manual";
        await getTransport().saveSettings({
          meteo: { modo: "manuale", citta: item.name, lat: item.lat, lon: item.lon, nome: item.name },
        });
        await fetchWeather(
          `lat=${encodeURIComponent(item.lat)}&lon=${encodeURIComponent(item.lon)}&nome=${encodeURIComponent(item.name)}`,
        );
      },
      useWeatherGps: async () => {
        weatherModeRef.current = "auto";
        await getTransport().saveSettings({ meteo: { modo: "auto", citta: "", lat: null, lon: null, nome: "" } });
        await loadWeatherByGpsOrDefault(false);
      },
      suggestWeatherCities: (q: string) => getTransport().suggestCities(q),
      proactiveState,
      proactiveBusy,
      refreshProactive,
      saveProactivePrefs,
      dismissProactiveAlert,
      resetProactiveHabits,
      askAtlasPrompt: (prompt: string) => {
        void sendMessage(prompt);
      },
      speakText: (text: string) => {
        void speakText(text);
      },
      isDesktopNative,
      autostartEnabled,
      toggleAutostart,
      hotkeyEnabled,
      hotkeyCombo,
      toggleHotkey,
      openQuickOverlay: () => openQuickOverlay("system"),
    }),
    [stats, refreshStats, deviceProfile, refreshDeviceProfile, launchApp, facts, loadMemory, scheduleAutoSyncPush, weather, weatherRefreshing, weatherLastUpdated, weatherError, refreshWeather, fetchWeather, loadWeatherByGpsOrDefault, proactiveState, proactiveBusy, refreshProactive, saveProactivePrefs, dismissProactiveAlert, resetProactiveHabits, sendMessage, speakText, isDesktopNative, autostartEnabled, toggleAutostart, hotkeyEnabled, hotkeyCombo, toggleHotkey, openQuickOverlay],
  );

  // Riporta l'elenco modelli/meteo/telemetria al volo su reset cache Tauri e ascolta `Ctrl+K` / trigger Android.
  // Listener scorciatoia Ctrl+K, evento Tauri Overlay Rapido e trigger nativi Android (Assist / Tile)
  useEffect(() => {
    const win = window as unknown as {
      __atlasSystemTrigger?: (trigger: string) => void;
    };
    const handleSystemTrigger = (trigger: string) => {
      if (trigger === "quick_tile" || trigger === "assist" || trigger === "widget_voice") {
        openQuickOverlay(trigger);
      } else if (trigger === "widget_briefing") {
        setActivePluginModal("proactive");
      } else if (trigger === "widget_focus") {
        setActivePluginModal("routines");
      }
    };
    win.__atlasSystemTrigger = handleSystemTrigger;
    try {
      const pending = getAtlasAndroidBridge()?.consumePendingTrigger?.();
      if (pending) {
        handleSystemTrigger(pending);
      }
    } catch { }

    const onKeyDown = (ev: KeyboardEvent) => {
      if ((ev.ctrlKey || ev.metaKey) && !ev.shiftKey && !ev.altKey && ev.key.toLowerCase() === "k") {
        ev.preventDefault();
        setQuickOverlaySource("Ctrl+K");
        setQuickOverlayOpen((cur) => !cur);
      }
    };
    window.addEventListener("keydown", onKeyDown);

    let unlistenOverlay: (() => void) | null = null;
    if (getTransport().listenQuickOverlay) {
      void getTransport()
        .listenQuickOverlay?.((src) => {
          openQuickOverlay(src);
        })
        .then((fn) => {
          unlistenOverlay = fn;
        })
        .catch(() => {});
    }

    let unlistenCacheReset: (() => void) | null = null;
    if (getTransport().listenCacheReset) {
      void getTransport()
        .listenCacheReset?.(() => {
          void (async () => {
            try {
              const imp = await getTransport().getSettings(true);
              setFastThinking(imp.ragionamento_rapido !== false);
              setHotkeyEnabled(Boolean(imp.hotkey_attiva));
              if (imp.hotkey_combo) setHotkeyCombo(imp.hotkey_combo);
              const activeUid =
                imp.resolved?.ai_uid
                || (imp.ai_provider && imp.ai_model ? `${imp.ai_provider}::${imp.ai_model}` : "")
                || DEFAULT_AI_UID;
              await loadAiModels(activeUid, null, true);
            } catch {
              await loadAiModels("", null, true);
            }
            refreshWeatherRef.current();
            void refreshStats();
            void refreshNotifications();
            setBriefingToast({
              id: `cache-reset-${Date.now()}`,
              title: "Sistema",
              body: "Cache azzerata e servizi riavviati.",
              severity: "info",
            });
          })();
        })
        .then((fn) => {
          unlistenCacheReset = fn;
        })
        .catch(() => {});
    }

    let unlistenDesktopPrefs: (() => void) | null = null;
    if (getTransport().listenDesktopPrefsChanged) {
      void getTransport()
        .listenDesktopPrefsChanged?.((payload) => {
          if (typeof payload.autostart_enabled === "boolean") {
            setAutostartEnabled(payload.autostart_enabled);
          }
          if (typeof payload.hotkey_enabled === "boolean") {
            setHotkeyEnabled(payload.hotkey_enabled);
          }
          if (payload.hotkey_combo) {
            setHotkeyCombo(payload.hotkey_combo);
          }
        })
        .then((fn) => {
          unlistenDesktopPrefs = fn;
        })
        .catch(() => {});
    }

    return () => {
      delete win.__atlasSystemTrigger;
      window.removeEventListener("keydown", onKeyDown);
      unlistenOverlay?.();
      unlistenCacheReset?.();
      unlistenDesktopPrefs?.();
    };
  }, [openQuickOverlay, loadAiModels, refreshNotifications, refreshStats]);

  return (
    <AtlasPluginContext.Provider value={pluginDataContext}>
      <div className="hud-bg-grid" />

      <main
        className={`hud-grid hud-stage${sidebarPlugins.length === 0 ? " no-sidebar" : ""}${
          messages.length > 0 && !chatMinimized ? " has-active-chat" : " is-idle-stage"
        }${routinesOverview?.focus?.active ? " has-focus-pill" : ""}`}
      >
        <HudControls
          notifications={mergedNotifications}
          proactiveAlerts={proactiveState?.alerts ?? []}
          briefingSummary={briefingNotifDismissed ? null : (proactiveState?.briefing ?? null)}
          briefingToast={briefingToast}
          menuPlugins={menuPlugins}
          tvMode={tvMode}
          isDesktopNative={isDesktopNative}
          focusState={routinesOverview?.focus ?? null}
          notifDigest={routinesOverview?.notif_digest ?? null}
          models={models}
          modelsTitle={modelsTitle}
          selectedUid={selectedModelUid}
          aiControlsEnabled={aiControlsEnabled}
          fastThinking={fastThinking}
          weather={weather}
          notesCount={facts.length}
          canSaveChat={messages.some((m) => !m.isSystem && m.role === "user") || facts.length > 0}
          onNewChat={startNewChat}
          onOpenSavedChats={() => setChatsOpen(true)}
          onSaveChat={async () => {
            try {
              const saved = await getTransport().saveCurrentChat();
              if (saved) {
                scheduleAutoSyncPush();
                setMessages((prev) => [
                  ...prev,
                  { role: "model", text: "Chat corrente salvata.", time: nowTimeHHMM(), isSystem: true },
                ]);
              } else {
                setMessages((prev) => [
                  ...prev,
                  { role: "model", text: "Nessun contenuto da salvare nella chat corrente.", time: nowTimeHHMM(), isSystem: true },
                ]);
              }
            } catch (err) {
              addClientNotification(
                "error",
                "Chat",
                err instanceof Error ? err.message : "Errore durante il salvataggio della chat.",
              );
            }
          }}
          onOpenNotes={() => setActivePluginModal("annotations")}
          onSelectModel={async (uid) => {
            setSelectedModelUid(uid);
            const sep = uid.indexOf("::");
            const provider = sep !== -1 ? uid.slice(0, sep) : "gemini";
            const model = sep !== -1 ? uid.slice(sep + 2) : uid;
            try {
              await getTransport().saveSettings({ ai_provider: provider, ai_model: model });
            } catch { }
          }}
          onToggleThinking={async () => {
            if (!aiControlsEnabled) return;
            const next = !fastThinking;
            setFastThinking(next);
            try {
              await getTransport().saveSettings({ ragionamento_rapido: next });
            } catch { }
          }}
          onOpenWeather={() => setActivePluginModal("weather")}
          onRefreshNotifications={refreshNotifications}
          onClearNotifications={clearAllNotifications}
          onDismissProactiveAlert={(id) => {
            void dismissProactiveAlert(id);
          }}
          onDismissBriefingToast={() => setBriefingToast(null)}
          onOpenPlugin={(id) => setActivePluginModal(id)}
          onOpenThemes={() => setThemesOpen(true)}
          onOpenVoices={() => setVoicesOpen(true)}
          onOpenSettings={() => {
            setSettingsInfoMsg("");
            setSettingsOpen(true);
          }}
          onOpenStorage={() => setStorageOpen(true)}
          onOpenOnboarding={() => setOnboardingOpen(true)}
          onToggleTvMode={() => {
            const next = !tvMode;
            setTvMode(next);
            applyTvMode(next);
          }}
          wakeWordEnabled={wakeWordCfg.enabled}
          wakeWordStatus={wakeWordStatus}
          onToggleWakeWord={() => {
            const next = saveWakeWordConfig({ ...wakeWordCfg, enabled: !wakeWordCfg.enabled });
            setWakeWordCfg(next);
          }}
        />
        {sidebarPlugins.length > 0 && (
          <section className="panel-col left-col" id="left-col">
            {sidebarPlugins.map((plugin) => {
              const PluginComp = plugin.render;
              return (
                <PluginComp
                  key={plugin.id}
                  isOpen={true}
                  onClose={() => {}}
                  onOpenPlugin={(id) => setActivePluginModal(id)}
                />
              );
            })}
          </section>
        )}

        <HoloOrb
          orbState={orbState}
          orbLabel={orbLabel}
          aiOnline={aiOnline}
          healthLevel={healthLevel}
          greeting={idleGreeting}
          showGreeting={messages.length === 0}
        />

        <ChatPanel
          messages={messages}
          aiControlsEnabled={aiControlsEnabled}
          isStreaming={isStreaming}
          streamStatus={streamStatus}
          isMinimized={chatMinimized}
          onMinimizeChat={() => setChatMinimized(true)}
          onRestoreChat={() => setChatMinimized(false)}
          onCloseChat={startNewChat}
          onSendMessage={sendMessage}
          onEditMessage={async (idx, newText) => {
            const keepCount = messages.slice(0, idx).filter((m) => !m.isSystem).length;
            setMessages((prev) => prev.slice(0, idx));
            try {
              await getTransport().truncateChat(keepCount);
            } catch { }
            await sendMessage(newText);
          }}
          onRegenerateMessage={async (idx) => {
            let userIdx = idx - 1;
            while (userIdx >= 0 && messages[userIdx].role !== "user") userIdx -= 1;
            if (userIdx < 0) return;
            const promptText = messages[userIdx].text;
            const keepCount = messages.slice(0, userIdx).filter((m) => !m.isSystem).length;
            setMessages((prev) => prev.slice(0, userIdx));
            try {
              await getTransport().truncateChat(keepCount);
            } catch { }
            await sendMessage(promptText);
          }}
          onForkFromMessage={async (idx) => {
            const keepCount = messages.slice(0, idx + 1).filter((m) => !m.isSystem).length;
            try {
              await getTransport().forkChat(keepCount);
              setMessages((prev) => [
                ...prev.slice(0, idx + 1),
                {
                  role: "model",
                  text: "Nuova chat creata da questo punto. Puoi continuare la conversazione qui.",
                  time: nowTimeHHMM(),
                  isSystem: true,
                },
              ]);
              scheduleAutoSyncPush();
            } catch { }
          }}
          onSaveToNotes={async (text) => {
            try {
              await getTransport().addMemory(text);
              await loadMemory(false);
              scheduleAutoSyncPush();
            } catch { }
          }}
          onSpeakText={(t) => speakText(t)}
          autoSyncActive={Boolean(continuity?.auto_sync_ready)}
          onOpenStudioVision={() => setActivePluginModal("studio")}
          onConfirmPendingAction={async (idx) => {
            const targetMsg = messages[idx];
            const action = targetMsg?.pending_action;
            if (!action) return;
            setMessages((prev) =>
              prev.map((m, i) => (i === idx ? { ...m, pending_action_status: "executing", pending_action_result: "" } : m)),
            );
            try {
              const res = await getTransport().executeWorkspaceAction(action);
              setMessages((prev) =>
                prev.map((m, i) =>
                  i === idx
                    ? {
                        ...m,
                        pending_action_status: res.ok ? "confirmed" : "error",
                        pending_action_result: res.message,
                      }
                    : m,
                ),
              );
            } catch (err) {
              const errMsg = err instanceof Error ? err.message : "Errore esecuzione azione Workspace.";
              setMessages((prev) =>
                prev.map((m, i) =>
                  i === idx ? { ...m, pending_action_status: "error", pending_action_result: errMsg } : m,
                ),
              );
              addClientNotification("error", "Google Workspace", errMsg);
            }
          }}
          onCancelPendingAction={(idx) => {
            setMessages((prev) =>
              prev.map((m, i) =>
                i === idx
                  ? {
                      ...m,
                      pending_action_status: "cancelled",
                      pending_action_result: "Operazione annullata dall'utente.",
                    }
                  : m,
              ),
            );
          }}
          onVoiceStatus={(state, label) => {
            setOrbState(state);
            setOrbLabel(label);
          }}
        />
      </main>

      {/* Plugin Modali e Modali di Sistema (caricati on-demand tramite code-splitting) */}
      <Suspense fallback={null}>
        {modalPlugins
          .filter((plugin) => activePluginModal === plugin.id)
          .map((plugin) => {
            const ModalComp = plugin.render;
            return (
              <ModalComp
                key={plugin.id}
                isOpen={true}
                onClose={() => setActivePluginModal((cur) => (cur === plugin.id ? null : cur))}
                onOpenPlugin={(id) => setActivePluginModal(id)}
              />
            );
          })}

        {themesOpen && (
          <AppearanceModal
            isOpen={true}
            saved={savedAppearance}
            sunSchedule={weather ? { sunrise: weather.sunrise, sunset: weather.sunset } : null}
            onPreview={(cfg) =>
              applyAppearanceToDom(
                cfg,
                weather ? { sunrise: weather.sunrise, sunset: weather.sunset } : null,
              )
            }
            onCancel={() => {
              applyAppearanceToDom(
                savedAppearance,
                weather ? { sunrise: weather.sunrise, sunset: weather.sunset } : null,
              );
              setThemesOpen(false);
            }}
            onSave={async (cfg) => {
              setSavedAppearance(cfg);
              applyAppearanceToDom(
                cfg,
                weather ? { sunrise: weather.sunrise, sunset: weather.sunset } : null,
              );
              await getTransport().saveSettings({
                modo_tema: cfg.modeId,
                colore: cfg.colorId,
                font: cfg.fontId,
              });
              setThemesOpen(false);
            }}
          />
        )}

        {voicesOpen && (
          <VoicesModal
            isOpen={true}
            onClose={() => {
              stopAllSpeech();
              setVoicesOpen(false);
            }}
            onPreviewVoice={(voiceId) => {
              setTtsNotice({
                kind: "ok",
                text: `Sintesi anteprima "${voiceId}" con Gemini TTS in corso...`,
              });
              void speakText("Sistemi ATLAS operativi. Come posso aiutarti oggi?", voiceId);
            }}
            onStopVoice={() => stopAllSpeech(false)}
            ttsNotice={ttsNotice}
            isSpeaking={ttsSpeaking}
          />
        )}

        {chatsOpen && (
          <SavedChatsModal
            isOpen={true}
            onClose={() => setChatsOpen(false)}
            onOpenChat={openSavedChatById}
            onChatDeleted={() => scheduleAutoSyncPush()}
          />
        )}

        {storageOpen && (
          <StorageModal
            isOpen={true}
            onClose={() => setStorageOpen(false)}
            onOpenSavedChat={openSavedChatById}
            onRestored={async (keysImported) => {
              await loadMemory(false);
              if (keysImported > 0) {
                setOfflineNotifDismissed(false);
                setAiControlsEnabled(true);
                await loadAiModels("", null, true);
              }
              await refreshNotifications();
              await refreshContinuity();
            }}
            onContinuityChanged={() => {
              void refreshContinuity();
              void triggerAutoSync("push");
            }}
          />
        )}

        {settingsOpen && (
          <ApiKeysModal
            isOpen={true}
            initialMessage={settingsInfoMsg}
            onClose={() => {
              setSettingsOpen(false);
              setSettingsInfoMsg("");
            }}
            onSaved={async (imp) => {
              setOfflineNotifDismissed(false);
              setAiControlsEnabled(Boolean(imp.resolved?.has_api_key));
              const activeUid = imp.resolved?.ai_uid || selectedModelUid || DEFAULT_AI_UID;
              const syncedCatalog = imp.resolved?.models_catalog || null;
              await loadAiModels(activeUid, syncedCatalog, !syncedCatalog);
              await refreshNotifications();
            }}
          />
        )}

        {onboardingOpen && (
          <OnboardingModal
            isOpen={true}
            currentMode={savedAppearance.modeId}
            hasAiConfigured={aiControlsEnabled}
            weatherCity={weather?.citta || ""}
            onChangeMode={(mode) => {
              const nextCfg: AppearanceConfig = { ...savedAppearance, modeId: mode };
              setSavedAppearance(nextCfg);
              applyAppearanceToDom(
                nextCfg,
                weather ? { sunrise: weather.sunrise, sunset: weather.sunset } : null,
              );
              void getTransport().saveSettings({ modo_tema: mode });
            }}
            onEnableLocalAi={async () => {
              const imp = await getTransport().saveSettings({
                local_ai_enabled: true,
                local_ai_url: "http://localhost:11434",
              });
              const hasKey = Boolean(imp.resolved?.has_api_key) || Boolean(imp.resolved?.ai_online);
              setAiControlsEnabled(hasKey);
              const activeUid = imp.resolved?.ai_uid || selectedModelUid || DEFAULT_AI_UID;
              await loadAiModels(activeUid, imp.resolved?.models_catalog || null, true);
              updateOnlineIndicator(Boolean(imp.resolved?.ai_online));
            }}
            onSelectWeatherCity={async (city) => {
              weatherModeRef.current = "manual";
              await getTransport().saveSettings({ meteo: { modo: "manuale", citta: city, lat: null, lon: null, nome: city } });
              await fetchWeather(`citta=${encodeURIComponent(city)}`);
            }}
            onOpenApiKeys={() => {
              setSettingsInfoMsg("");
              setSettingsOpen(true);
            }}
            onOpenVoices={() => setVoicesOpen(true)}
            onOpenStorage={() => setStorageOpen(true)}
            onComplete={() => {
              try {
                window.localStorage.setItem(ONBOARDING_DONE_KEY, "1");
              } catch { }
              setOnboardingOpen(false);
            }}
            onSkip={() => {
              try {
                window.localStorage.setItem(ONBOARDING_DONE_KEY, "1");
              } catch { }
              setOnboardingOpen(false);
            }}
          />
        )}

        {quickOverlayOpen && (
          <QuickOverlayModal
            isOpen={true}
            sourceLabel={quickOverlaySource}
            aiControlsEnabled={aiControlsEnabled}
            isStreaming={isStreaming}
            installedApps={deviceProfile?.installed_apps ?? []}
            topAlert={proactiveState?.alerts?.[0] ?? null}
            onClose={() => setQuickOverlayOpen(false)}
            onSendPrompt={(prompt) => {
              void sendMessage(prompt);
            }}
            onLaunchApp={launchApp}
            onOpenPlugin={(id) => setActivePluginModal(id)}
          />
        )}
      </Suspense>
    </AtlasPluginContext.Provider>
  );
}
