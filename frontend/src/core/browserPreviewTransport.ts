/**
 * ATLAS HUD Frontend - Trasporto Mock di Anteprima Browser (`localStorage`)
 *
 * Ruolo del modulo:
 *   Implementa integralmente l'interfaccia `AtlasTransport` interamente lato browser,
 *   senza alcuna dipendenza dal backend Rust (`atlas-core`), da Tauri 2 o da Vega OS.
 *   Consente di testare CSS, temi, layout responsive/mobile, selettore modelli, chat
 *   in streaming, domotica, routine, plugin e modali in Chrome DevTools (`localhost:5173`).
 *
 * Architettura e strategia di persistenza:
 *   - Stato principale serializzato in JSON sotto la chiave `localStorage` `atlas_browser_preview_v1`.
 *   - Se `localStorage` non è scrivibile o lancia eccezioni (modalità privata restrittiva,
 *     quota piena), `memoryFallbackState` garantisce comunque continuità per la sessione corrente.
 *   - Ogni lettura (`loadState`) esegue un deep-merge selettivo con `createDefaultState()`
 *     così da tollerare serenamente aggiunte di nuovi campi tra versioni successive dell'app.
 *   - Dati ausiliari demo (voce locale e plugin utente) usano chiavi `localStorage` dedicate.
 *
 * Vincoli di sicurezza:
 *   - NON utilizzare mai chiavi API reali in questa modalità: `localStorage` NON è cifrato
 *     (il Vault AES-256-GCM è disponibile solo sui trasporti nativi Tauri/HTTP Bridge).
 *   - Operazioni potenzialmente distruttive lato OS (eliminazione file, spegnimento, shell)
 *     sono intenzionalmente disabilitate o simulate.
 */

import type { AtlasTransport, AutoSyncConfigOptions } from "./transport";
import type {
  AiExecutionStage,
  AutoSyncResponse,
  AutomationOverview,
  BackupExportResponse,
  BackupImportResponse,
  CatalogoModelliAi,
  ChatSalvataMeta,
  ClipboardActionKind,
  ClipboardProcessResult,
  ClipboardTextResult,
  CloudDocumentReadResult,
  CloudDocumentSearchResult,
  CloudProviderId,
  CloudSyncActionResponse,
  CloudSyncStatus,
  ContinuityState,
  DevWatchCheckResult,
  DevWatchTarget,
  DeviceContextOverride,
  DeviceControlResult,
  DeviceControlState,
  DeviceProfile,
  FattoMemoria,
  FocusSessionState,
  FormAutofillProfile,
  GoogleAuthStartResponse,
  HandoffActionResponse,
  HaRealtimeSyncResult,
  SmartHomeConnectorConfigInput,
  SmartHomeConnectorInfo,
  SmartHomeConnectorSyncResult,
  ImageAnalysisResult,
  ImpostazioniComplete,
  LanDiscoveryResult,
  LaunchAppResponse,
  LocalAiProbeResult,
  LocalFileReadResult,
  LocalFileSearchResult,
  LocalSttResult,
  LocalVoiceConfig,
  LocalVoiceStatus,
  MaintenanceDeleteResult,
  McpServerConfig,
  McpServerInput,
  McpToolCallResult,
  MeetingExportResult,
  MeetingRecord,
  MemoriaPayload,
  MemorySearchResult,
  MeshLanDiscoveryCandidate,
  MeshPairingInfo,
  MeshPeerConfig,
  MeshPeerInput,
  MeshSyncResult,
  MessagingConfigPatch,
  MessagingContact,
  MessagingState,
  MessaggioChat,
  ModelloAi,
  MqttConfig,
  MqttConfigInput,
  MqttPublishResult,
  NetworkMonitorConfig,
  NetworkSecuritySnapshot,
  NotificaSistema,
  NotifichePayload,
  NotificationFilterConfig,
  OnDeviceSlmStatus,
  OpenAccountConfig,
  OpenAccountInput,
  OpenSmtpSendResult,
  OpenStandardsOverview,
  PcMaintenanceReport,
  PendingAction,
  ProactiveEvaluateResponse,
  ProactivePreferences,
  ProactiveState,
  ProviderStato,
  RagIndexResult,
  RagIndexStatus,
  RagSearchResult,
  RoutineRule,
  RoutineRunResult,
  RoutinesFocusOverview,
  ScreenshotResult,
  SemanticQueryResult,
  SendMessageResult,
  SmartHomeCommandResult,
  SmartHomeConfig,
  SmartHomeConfigPatch,
  SmartHomeDevice,
  MatterCommissionEntry,
  OpenRouterAuthStart,
  JellyfinSessionSummary,
  ObsidianNoteEntry,
  OpenRouterStatus,
  PaperlessDocSummary,
  PushNotifyConfig,
  PushNotifyConfigInput,
  SolarPowerFlow,
  ThreePhaseMeterReading,
  CommuteCoords,
  EnergyLanEndpoints,
  TailscaleStatusSummary,
  TravelEstimate,
  WebDavConfig,
  WebDavConfigInput,
  SmartHomeScene,
  SmartHomeState,
  SnippetGenerateResult,
  SnippetTemplate,
  StorageStatus,
  StreamEvent,
  SystemStats,
  UserPluginManifest,
  VisionAnalysisMode,
  VoicesPayload,
  WeatherData,
  WeatherSuggestion,
  WebBridgeStatus,
  WebPageWatch,
  WorkspaceActionResult,
  WorkspaceOverview,
} from "./types";

// ============================================================================
// 1. Costanti di Configurazione & Catalogo Demo
// ============================================================================

/** Chiave principale di persistenza dello stato demo in `window.localStorage`. */
const STORAGE_KEY = "atlas_browser_preview_v1";

/**
 * Catalogo statico di modelli dimostrativi raggruppati per provider.
 * Esposti nella UI solo quando l'utente inserisce una chiave demo (o abilita l'AI locale).
 */
const DEMO_PROVIDER_MODELS: Record<
  "gemini" | "groq" | "openai" | "anthropic" | "local",
  Array<{ id: string; label: string }>
> = {
  gemini: [
    { id: "gemini-2.5-flash", label: "Gemini 2.5 Flash" },
    { id: "gemini-2.5-pro", label: "Gemini 2.5 Pro" },
  ],
  groq: [
    { id: "llama-3.3-70b-versatile", label: "Llama 3.3 70B Versatile" },
    { id: "qwen-qwq-32b", label: "Qwen QwQ 32B" },
  ],
  openai: [
    { id: "gpt-4.1-mini", label: "GPT-4.1 Mini" },
    { id: "o4-mini", label: "o4-mini" },
  ],
  anthropic: [
    { id: "claude-sonnet-4-20250514", label: "Claude Sonnet 4" },
    { id: "claude-3-5-haiku-latest", label: "Claude 3.5 Haiku" },
  ],
  local: [
    { id: "llama3.2:latest", label: "Llama 3.2 (Ollama Locale)" },
    { id: "qwen2.5:14b", label: "Qwen 2.5 14B (Ollama Locale)" },
  ],
};

/** Etichette leggibili dei provider AI mostrate nel selettore modelli e nella telemetria chat. */
const PROVIDER_LABELS: Record<string, string> = {
  gemini: "Google Gemini",
  groq: "Groq",
  openai: "OpenAI",
  anthropic: "Anthropic",
  local: "AI Locale (Ollama / LM Studio)",
};

/** Catalogo ridotto di voci italiane dimostrativo per il pannello audio/voce. */
const DEMO_VOICES = [
  { id: "it-IT-IsabellaNeural", label: "Isabella (Italiano - Naturale)" },
  { id: "it-IT-DiegoNeural", label: "Diego (Italiano - Naturale)" },
  { id: "it-IT-ElsaNeural", label: "Elsa (Italiano - Chiara)" },
];

// ============================================================================
// 2. Interfacce di Stato Locale
// ============================================================================

/**
 * Struttura completa dello stato mock persistito in `localStorage`.
 * Raccoglie impostazioni, memoria, domotica, routine, focus, messaggistica e configurazioni dev.
 */
interface PreviewStoreState {
  settings: ImpostazioniComplete;
  facts: FattoMemoria[];
  conversation: MessaggioChat[];
  savedChats: ChatSalvataMeta[];
  activeChatId: string | null;
  notifications: NotificaSistema[];
  proactivePrefs: ProactivePreferences;
  dismissedAlerts: string[];
  smartHomeConfig: SmartHomeConfig;
  smartHomeDevices: SmartHomeDevice[];
  smartHomeScenes: SmartHomeScene[];
  snippets: SnippetTemplate[];
  routines: RoutineRule[];
  focusSession: FocusSessionState;
  notifFilter: NotificationFilterConfig;
  meetings: MeetingRecord[];
  messaging: MessagingState;
  networkConfig: NetworkMonitorConfig;
  devTargets: DevWatchTarget[];
  webWatches: WebPageWatch[];
  formProfiles: FormAutofillProfile[];
  allowedDirs: string[];
  deviceOverride: DeviceContextOverride;
  autoSyncEnabled: boolean;
  autoSyncProvider: string;
  autoSyncInterval: number;
  autoSyncPauseLowBatt: boolean;
  autoSyncAllowBg: boolean;
  autoSyncDailyHour: number | null;
  lastSavedAt: string;
}

// ============================================================================
// 3. Cache in Memoria
// ============================================================================

// Cache volatile usata come fallback se `window.localStorage` non è accessibile o è pieno.
let memoryFallbackState: PreviewStoreState | null = null;

// ============================================================================
// 4. Funzioni Helper Pure & Gestione Stato
// ============================================================================

/** Formatta l'ora locale corrente come stringa `HH:MM` (24 ore). */
function nowHHMM(): string {
  const d = new Date();
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** Formatta la data odierna UTC come stringa ISO `YYYY-MM-DD`. */
function todayISO(): string {
  return new Date().toISOString().slice(0, 10);
}

/** Attende in modo asincrono `ms` millisecondi (usato per simulare lo streaming chat). */
function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/**
 * Costruisce uno stato iniziale coerente e ricco di dati fittizi per consentire
 * la verifica immediata di ogni vista HUD (chat, domotica, routine, dev watch, meteo).
 */
function createDefaultState(): PreviewStoreState {
  const today = todayISO();
  return {
    settings: {
      voce: "it-IT-IsabellaNeural",
      voce_attiva: false,
      ragionamento_rapido: true,
      hotkey_attiva: false,
      hotkey_combo: "Ctrl+Shift+Space",
      modo_tema: "dark",
      layout: "classic",
      colore: "jarvis",
      tema: "jarvis",
      font: "exo2",
      ai_provider: "gemini",
      ai_model: "gemini-2.5-flash",
      gemini_model: "gemini-2.5-flash",
      gemini_api_key: "",
      groq_api_key: "",
      openai_api_key: "",
      anthropic_api_key: "",
      local_ai_enabled: false,
      local_ai_url: "http://localhost:11434",
      rag_auto_inject: true,
      nome_utente: "Marco",
      citta_default: "Roma",
      meteo: {
        modo: "auto",
        citta: "Roma",
        lat: 41.9028,
        lon: 12.4964,
        nome: "Roma",
      },
    },
    facts: [
      { id: 1, data: today, testo: "Ambiente browser attivo solo per test layout e UX." },
      { id: 2, data: today, testo: "Preferenza modalità compatta su dispositivi mobili." },
    ],
    conversation: [
      {
        role: "model",
        text: "Modalità anteprima browser attiva: i dati sono salvati localmente in `localStorage`.",
        time: nowHHMM(),
        isSystem: true,
      },
    ],
    savedChats: [
      {
        id: "preview-chat-1",
        titolo: "Test interfaccia HUD v4",
        creata_il: new Date().toISOString(),
        aggiornata_il: new Date().toISOString(),
        count: 2,
        appunti_count: 1,
      },
    ],
    activeChatId: null,
    notifications: [
      {
        id: 1,
        livello: "warning",
        sorgente: "Anteprima Browser",
        messaggio: "Stai usando BrowserPreviewTransport (dati demo in localStorage).",
        timestamp: Date.now(),
        ora: nowHHMM(),
      },
    ],
    proactivePrefs: {
      enabled: true,
      native_notifications: false,
      morning_briefing_enabled: true,
      morning_briefing_hour: 8,
      calendar_weather_alerts: true,
      calendar_lead_minutes: 30,
      quiet_hours_start: 23,
      quiet_hours_end: 7,
      battery_alerts: true,
      urgent_email_alerts: true,
      priority_senders: "",
      briefing_refresh_minutes: 60,
    },
    dismissedAlerts: [],
    smartHomeConfig: {
      enabled: true,
      ha_url: "http://homeassistant.local:8123",
      ha_token_saved: false,
      hue_bridge_ip: "",
      hue_key_saved: false,
      require_confirm_critical: true,
      auto_refresh_sec: 30,
      power_limit_watts: 3000,
      energy_price_eur_kwh: 0.25,
      device_temp_warn_c: 75,
    },
    smartHomeDevices: [
      {
        id: "demo-light-living",
        name: "Luce Soggiorno",
        kind: "light",
        protocol: "shelly",
        room: "Soggiorno",
        state: "on",
        online: true,
        controllable: true,
        is_critical: false,
        brightness: 75,
        device_temperature: 41.4,
        power_watts: 11.4,
        model: "Shelly 1PM Gen3",
        updated_at: new Date().toISOString(),
      },
      {
        id: "demo-climate-studio",
        name: "Termostato Studio",
        kind: "climate",
        protocol: "home_assistant",
        room: "Studio",
        state: "heat",
        online: true,
        controllable: true,
        is_critical: false,
        temperature: 20.5,
        target_temperature: 21.5,
        updated_at: new Date().toISOString(),
      },
      {
        id: "demo-lock-ingresso",
        name: "Serratura Ingresso",
        kind: "lock",
        protocol: "home_assistant",
        room: "Ingresso",
        state: "locked",
        online: true,
        controllable: true,
        is_critical: true,
        updated_at: new Date().toISOString(),
      },
    ],
    smartHomeScenes: [
      {
        id: "scene-sera",
        name: "Modalità Sera",
        description: "Attenua le luci del soggiorno al 30%",
        steps: [{ device_id: "demo-light-living", command: "brightness", value: 30 }],
        updated_at: new Date().toISOString(),
      },
    ],
    snippets: [
      {
        id: "snip-followup",
        title: "Follow-up Riunione",
        category: "Email",
        trigger: "/followup",
        body: "Ciao, ecco il riepilogo dei punti chiave e delle prossime azioni concordate.",
        is_builtin: true,
        updated_at: new Date().toISOString(),
      },
    ],
    routines: [
      {
        id: "routine-work",
        name: "Modalità Lavoro",
        description: "Attiva Focus 25 minuti e filtra le notifiche non urgenti.",
        enabled: true,
        trigger: { kind: "manual", days_of_week: [1, 2, 3, 4, 5] },
        actions: [
          { kind: "set_focus", target: "Deep Work", value: "25" },
          { kind: "set_notif_mode", target: "focus_shield" },
        ],
        run_count: 3,
        is_builtin: true,
      },
    ],
    focusSession: {
      active: false,
      mode: "pomodoro",
      label: "Focus",
      started_at: null,
      ends_at: null,
      duration_minutes: 25,
      remaining_seconds: 0,
      silence_notifications: true,
    },
    notifFilter: {
      mode: "all",
      auto_shield_in_focus: true,
      urgent_keywords: ["errore", "urgente", "scadenza"],
      muted_sources: [],
      digest_enabled: true,
    },
    meetings: [],
    messaging: {
      config: {
        telegram_enabled: false,
        telegram_token_saved: false,
        telegram_default_chat_id: "",
        whatsapp_default_country_code: "+39",
        require_confirm_send: true,
      },
      contacts: [
        {
          id: "contact-demo-1",
          name: "Marco Rossi",
          channel: "whatsapp",
          handle: "+393330000000",
          notes: "Contatto demo anteprima",
        },
      ],
      inbox: [],
      last_sync: null,
      status_message: "Modalità anteprima browser.",
    },
    networkConfig: {
      vpn_watch_enabled: true,
      cpu_alert_pct: 85,
      ram_alert_mb: 2048,
    },
    devTargets: [
      {
        id: "dev-atlas",
        name: "Repository ATLAS",
        kind: "git_repo",
        path: "C:/Progetti/atlas",
        last_status: "Pulito (anteprima)",
        last_checked_at: new Date().toISOString(),
      },
    ],
    webWatches: [
      {
        id: "watch-tauri",
        name: "Tauri Releases",
        url: "https://tauri.app",
        last_hash: "preview123",
        last_excerpt: "Snapshot demo monitoraggio pagina.",
        last_checked_at: new Date().toISOString(),
        changed: false,
        last_error: null,
      },
    ],
    formProfiles: [
      {
        id: "form-demo",
        name: "Profilo Aziendale Demo",
        url_hint: "example.com",
        fields: [
          { key: "nome", value: "Marco" },
          { key: "email", value: "marco@example.com" },
        ],
        updated_at: new Date().toISOString(),
      },
    ],
    allowedDirs: ["~/Documenti"],
    deviceOverride: {},
    autoSyncEnabled: false,
    autoSyncProvider: "auto",
    autoSyncInterval: 15,
    autoSyncPauseLowBatt: true,
    autoSyncAllowBg: true,
    autoSyncDailyHour: null,
    lastSavedAt: new Date().toISOString(),
  };
}

/**
 * Carica lo stato dell'anteprima browser da `localStorage` con fallback in memoria.
 *
 * Strategia di migrazione/resilienza:
 *   Esegue il merge di ogni sotto-oggetto principale (`settings`, `meteo`, `proactivePrefs`,
 *   `smartHomeConfig`, `focusSession`, `notifFilter`, `networkConfig`, `messaging`) sopra
 *   `createDefaultState()`, evitando campi `undefined` dopo aggiornamenti dello schema.
 */
function loadState(): PreviewStoreState {
  const defaults = createDefaultState();
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      memoryFallbackState = defaults;
      return defaults;
    }
    const parsed = JSON.parse(raw) as Partial<PreviewStoreState>;
    // Merge profondo mirato sulle sezioni annidate più frequentemente estese.
    const merged: PreviewStoreState = {
      ...defaults,
      ...parsed,
      settings: {
        ...defaults.settings,
        ...(parsed.settings || {}),
        meteo: {
          ...defaults.settings.meteo,
          ...(parsed.settings?.meteo || {}),
        },
      },
      proactivePrefs: { ...defaults.proactivePrefs, ...(parsed.proactivePrefs || {}) },
      smartHomeConfig: { ...defaults.smartHomeConfig, ...(parsed.smartHomeConfig || {}) },
      focusSession: { ...defaults.focusSession, ...(parsed.focusSession || {}) },
      notifFilter: { ...defaults.notifFilter, ...(parsed.notifFilter || {}) },
      networkConfig: { ...defaults.networkConfig, ...(parsed.networkConfig || {}) },
      messaging: {
        ...defaults.messaging,
        ...(parsed.messaging || {}),
        config: {
          ...defaults.messaging.config,
          ...(parsed.messaging?.config || {}),
        },
      },
    };
    memoryFallbackState = merged;
    return merged;
  } catch {
    // Fallback trasparente su JSON corrotto o storage bloccato dal browser.
    if (!memoryFallbackState) memoryFallbackState = defaults;
    return memoryFallbackState;
  }
}

/**
 * Aggiorna `lastSavedAt` e persiste lo stato sia nella cache RAM (`memoryFallbackState`)
 * sia in `window.localStorage` sotto `STORAGE_KEY`.
 */
function persistState(state: PreviewStoreState): void {
  state.lastSavedAt = new Date().toISOString();
  memoryFallbackState = state;
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch {
    // In contesti senza storage scrivibile mantiene la cache in memoria.
  }
}

/**
 * Costruisce il catalogo modelli demo abilitando solo i provider che possiedono
 * una chiave API non vuota (oppure `local_ai_enabled` + `local_ai_url` per Ollama).
 */
function buildCatalog(settings: ImpostazioniComplete): {
  catalog: CatalogoModelliAi;
  providers: { gemini: boolean; groq: boolean; openai: boolean; anthropic: boolean; local: boolean };
} {
  const providers = {
    gemini: Boolean((settings.gemini_api_key || "").trim()),
    groq: Boolean((settings.groq_api_key || "").trim()),
    openai: Boolean((settings.openai_api_key || "").trim()),
    anthropic: Boolean((settings.anthropic_api_key || "").trim()),
    local: Boolean(settings.local_ai_enabled && (settings.local_ai_url || "").trim()),
  };

  const models: ModelloAi[] = [];
  const providers_status: Record<string, ProviderStato> = {};

  (Object.keys(DEMO_PROVIDER_MODELS) as Array<keyof typeof DEMO_PROVIDER_MODELS>).forEach((prov) => {
    const configured = providers[prov];
    const defs = DEMO_PROVIDER_MODELS[prov];
    if (configured) {
      for (const m of defs) {
        models.push({
          uid: `${prov}::${m.id}`,
          provider: prov,
          provider_label: PROVIDER_LABELS[prov],
          id: m.id,
          label: `${m.label} (Demo)`,
        });
      }
    }
    providers_status[prov] = {
      configured,
      source: "browser-preview",
      count: configured ? defs.length : 0,
      error: null,
    };
  });

  const has_api_key = models.length > 0;
  return {
    providers,
    catalog: {
      models,
      providers_status,
      source: "browser-preview",
      has_api_key,
      ai_online: has_api_key,
    },
  };
}

/**
 * Arricchisce le impostazioni grezze con il blocco calcolato `resolved`, replicando
 * la stessa forma restituita dal backend Rust (`ai_uid`, `has_api_key`, `models_catalog`).
 * Se il modello selezionato non è più disponibile, ripiega sul primo modello configurato.
 */
function resolveSettings(state: PreviewStoreState): ImpostazioniComplete {
  const s = { ...state.settings };
  const { catalog, providers } = buildCatalog(s);
  const currentUid = `${s.ai_provider}::${s.ai_model}`;
  const chosen = catalog.models.find((m) => m.uid === currentUid) || catalog.models[0] || null;
  if (chosen) {
    s.ai_provider = chosen.provider;
    s.ai_model = chosen.id;
    if (chosen.provider === "gemini") s.gemini_model = chosen.id;
  }

  return {
    ...s,
    resolved: {
      nome_utente: s.nome_utente || "",
      nome_sistema: "ATLAS",
      nome_richiesto: !(s.nome_utente || "").trim(),
      ai_provider: s.ai_provider,
      ai_model: s.ai_model,
      ai_uid: chosen ? chosen.uid : `${s.ai_provider}::${s.ai_model}`,
      gemini_model: s.gemini_model,
      citta_default: s.citta_default || "Roma",
      meteo_valido: Boolean((s.meteo?.citta || s.citta_default || "").trim()),
      has_api_key: catalog.has_api_key,
      ai_online: catalog.ai_online,
      models_catalog: catalog,
      providers,
    },
  };
}

/**
 * Ricalcola i secondi residui della sessione Focus in base al timestamp `ends_at`.
 * Disattiva automaticamente il flag `active` quando il countdown raggiunge 0.
 */
function refreshFocusSession(state: PreviewStoreState): FocusSessionState {
  const f = { ...state.focusSession };
  if (f.active && f.ends_at) {
    const remaining = Math.max(0, Math.round((Date.parse(f.ends_at) - Date.now()) / 1000));
    f.remaining_seconds = remaining;
    if (remaining === 0) f.active = false;
    state.focusSession = f;
  }
  return f;
}

// ============================================================================
// 5. Implementazione BrowserPreviewTransport
// ============================================================================

/**
 * Trasporto mock locale per eseguire e testare la UI ATLAS direttamente nel browser.
 * Persistenza locale su `localStorage` senza dipendenze dal backend Tauri o di rete.
 */
export class BrowserPreviewTransport implements AtlasTransport {
  async getSettings(): Promise<ImpostazioniComplete> {
    const state = loadState();
    return resolveSettings(state);
  }

  async saveSettings(patch: Record<string, unknown>): Promise<ImpostazioniComplete> {
    const state = loadState();
    const s = state.settings;
    const stringFields: Array<keyof ImpostazioniComplete> = [
      "voce",
      "modo_tema",
      "layout",
      "colore",
      "tema",
      "font",
      "ai_provider",
      "ai_model",
      "gemini_model",
      "gemini_api_key",
      "groq_api_key",
      "openai_api_key",
      "anthropic_api_key",
      "local_ai_url",
      "nome_utente",
      "citta_default",
      "hotkey_combo",
    ];
    for (const key of stringFields) {
      if (typeof patch[key] === "string") {
        (s as unknown as Record<string, unknown>)[key] = patch[key];
      }
    }
    if (typeof patch.voce_attiva === "boolean") s.voce_attiva = patch.voce_attiva;
    if (typeof patch.ragionamento_rapido === "boolean") s.ragionamento_rapido = patch.ragionamento_rapido;
    if (typeof patch.hotkey_attiva === "boolean") s.hotkey_attiva = patch.hotkey_attiva;
    if (typeof patch.local_ai_enabled === "boolean") s.local_ai_enabled = patch.local_ai_enabled;
    if (typeof patch.rag_auto_inject === "boolean") s.rag_auto_inject = patch.rag_auto_inject;
    if (patch.meteo && typeof patch.meteo === "object") {
      s.meteo = { ...s.meteo, ...(patch.meteo as Partial<ImpostazioniComplete["meteo"]>) };
    }
    persistState(state);
    return resolveSettings(state);
  }

  async syncModels(): Promise<CatalogoModelliAi> {
    const state = loadState();
    return buildCatalog(state.settings).catalog;
  }

  /**
   * Simula una risposta AI in streaming token-per-token (gruppi di 4 parole ogni 35 ms).
   * Determina il tier visualizzato (`localhost`, `cloud` oppure `offline_deterministic`)
   * in base alle impostazioni salvate localmente, salvando sia prompt sia risposta in `localStorage`.
   */
  async streamChat(
    message: string,
    _weatherContext: WeatherData | null,
    onEvent: (evt: StreamEvent) => void,
  ): Promise<void> {
    const state = loadState();
    const resolved = resolveSettings(state);
    const activeLabel = resolved.resolved?.ai_uid || `${resolved.ai_provider}::${resolved.ai_model}`;
    const modeLabel = resolved.ragionamento_rapido ? "Rapido" : "Profondo";

    // Registra subito il messaggio utente per mantenere sincronizzata la cronologia su reload.
    state.conversation.push({ role: "user", text: message, time: nowHHMM() });
    persistState(state);

    onEvent({ type: "meta", nome_utente: state.settings.nome_utente || "Utente" });
    onEvent({ type: "status", text: `Anteprima browser (${modeLabel}) con ${activeLabel}...` });

    const reply =
      `[Anteprima Browser — ${activeLabel} | ${modeLabel}]\n` +
      `Ho ricevuto: "${message}". Questa risposta simulata ti consente di verificare stile chat, ` +
      `streaming, selettore modelli e layout mobile in Chrome DevTools.`;

    // Emette chunk di 4 parole con lieve latenza per verificare UI di streaming e autoscroll.
    const words = reply.split(" ");
    let built = "";
    for (let i = 0; i < words.length; i += 4) {
      await delay(35);
      const chunk = (i === 0 ? "" : " ") + words.slice(i, i + 4).join(" ");
      built += chunk;
      onEvent({ type: "delta", text: chunk });
    }

    // Calcola il badge di tier AI mostrato sotto la bolla del modello.
    const provs = resolved.resolved?.providers;
    const previewStage: AiExecutionStage = state.settings.local_ai_enabled
      ? "localhost"
      : provs?.gemini || provs?.groq || provs?.openai || provs?.anthropic
        ? "cloud"
        : "offline_deterministic";
    const previewLabel =
      previewStage === "offline_deterministic"
        ? "Offline · Anteprima Browser"
        : `${resolved.ai_provider} · ${resolved.ai_model}`;

    state.conversation.push({
      role: "model",
      text: built,
      time: nowHHMM(),
      ai_stage: previewStage,
      ai_provider_label: previewLabel,
    });
    persistState(state);
    onEvent({
      type: "done",
      risposta: built,
      nome_utente: state.settings.nome_utente || "Utente",
      ai_stage: previewStage,
      ai_provider_label: previewLabel,
    });
  }

  async clearChat(): Promise<void> {
    const state = loadState();
    state.conversation = [];
    persistState(state);
  }

  async truncateChat(keepCount: number): Promise<void> {
    const state = loadState();
    state.conversation = state.conversation.slice(0, Math.max(0, keepCount));
    persistState(state);
  }

  async forkChat(keepCount: number): Promise<void> {
    const state = loadState();
    const sliced = state.conversation.slice(0, Math.max(0, keepCount));
    const id = `preview-fork-${Date.now()}`;
    state.savedChats.unshift({
      id,
      titolo: `Fork anteprima (${sliced.length} msg)`,
      creata_il: new Date().toISOString(),
      aggiornata_il: new Date().toISOString(),
      count: sliced.length,
      appunti_count: state.facts.length,
      messaggi: sliced,
    });
    persistState(state);
  }

  async getSavedChats(): Promise<{ chats: ChatSalvataMeta[]; active_id?: string | null }> {
    const state = loadState();
    return { chats: state.savedChats, active_id: state.activeChatId };
  }

  async saveCurrentChat(): Promise<boolean> {
    const state = loadState();
    const hasContent = state.conversation.length > 0 || state.facts.length > 0;
    if (!hasContent) {
      return false;
    }
    const nowIso = new Date().toISOString();
    const firstUserMsg = state.conversation.find((m) => m.role === "user")?.text?.trim();
    const title = firstUserMsg ? firstUserMsg.slice(0, 48) : `Sessione ${nowHHMM()}`;
    const existingIdx = state.activeChatId
      ? state.savedChats.findIndex((c) => c.id === state.activeChatId)
      : -1;
    if (existingIdx >= 0) {
      const prev = state.savedChats[existingIdx];
      state.savedChats[existingIdx] = {
        ...prev,
        titolo: prev.titolo || title,
        aggiornata_il: nowIso,
        count: state.conversation.length,
        appunti_count: state.facts.length,
        messaggi: [...state.conversation],
      };
    } else {
      const chatId = state.activeChatId || `preview-chat-${Date.now()}`;
      state.activeChatId = chatId;
      state.savedChats.unshift({
        id: chatId,
        titolo: title,
        creata_il: nowIso,
        aggiornata_il: nowIso,
        count: state.conversation.length,
        appunti_count: state.facts.length,
        messaggi: [...state.conversation],
      });
    }
    persistState(state);
    return true;
  }

  async newChat(): Promise<{ ok: boolean; salvata?: ChatSalvataMeta | null }> {
    const state = loadState();
    const hasContent = state.conversation.length > 0 || state.facts.length > 0;
    if (!hasContent && !state.activeChatId) {
      return { ok: true, salvata: null };
    }
    let saved: ChatSalvataMeta | null = null;
    if (hasContent) {
      saved = {
        id: `preview-chat-${Date.now()}`,
        titolo: `Sessione ${nowHHMM()}`,
        creata_il: new Date().toISOString(),
        aggiornata_il: new Date().toISOString(),
        count: state.conversation.length,
        appunti_count: state.facts.length,
        messaggi: [...state.conversation],
      };
      state.savedChats.unshift(saved);
    }
    state.conversation = [];
    state.facts = [];
    state.activeChatId = null;
    persistState(state);
    return { ok: true, salvata: saved };
  }

  async openSavedChat(chatId: string): Promise<{ ok: boolean; chat?: ChatSalvataMeta }> {
    const state = loadState();
    const chat = state.savedChats.find((c) => c.id === chatId);
    if (!chat) return { ok: false };
    state.activeChatId = chat.id;
    state.conversation = chat.messaggi ? [...chat.messaggi] : [];
    persistState(state);
    return { ok: true, chat };
  }

  async deleteSavedChat(chatId: string): Promise<{ eliminata: boolean }> {
    const state = loadState();
    const before = state.savedChats.length;
    state.savedChats = state.savedChats.filter((c) => c.id !== chatId);
    persistState(state);
    return { eliminata: state.savedChats.length < before };
  }

  async getMemory(): Promise<MemoriaPayload> {
    const state = loadState();
    return {
      fatti: state.facts,
      conversazione: state.conversation,
      chat_salvate: state.savedChats,
      chat_attiva_id: state.activeChatId,
      session_id: "browser-preview",
      session_updated_at: state.lastSavedAt,
    };
  }

  async addMemory(testo: string): Promise<FattoMemoria> {
    const state = loadState();
    const nextId = state.facts.reduce((m, f) => Math.max(m, f.id), 0) + 1;
    const item: FattoMemoria = { id: nextId, data: todayISO(), testo };
    state.facts.unshift(item);
    persistState(state);
    return item;
  }

  async deleteMemory(fattoId: number): Promise<void> {
    const state = loadState();
    state.facts = state.facts.filter((f) => f.id !== fattoId);
    persistState(state);
  }

  async getStorageStatus(): Promise<StorageStatus> {
    const state = loadState();
    const protectedCount = [
      state.settings.gemini_api_key,
      state.settings.groq_api_key,
      state.settings.openai_api_key,
      state.settings.anthropic_api_key,
    ].filter((k) => Boolean(k?.trim())).length;
    return {
      engine: "Browser localStorage (Anteprima)",
      db_file: STORAGE_KEY,
      vault_backend: "Demo locale (non cifrato su browser)",
      encrypted_vault: false,
      migrated_from_json: false,
      facts_count: state.facts.length,
      saved_chats_count: state.savedChats.length,
      protected_keys_count: protectedCount,
      schema_version: 1,
    };
  }

  async searchMemory(query: string, limit = 20): Promise<MemorySearchResult> {
    const state = loadState();
    const q = query.trim().toLowerCase();
    const hits = state.facts
      .filter((f) => !q || f.testo.toLowerCase().includes(q))
      .slice(0, limit)
      .map((f) => ({
        kind: "fact",
        id: String(f.id),
        title: `Appunto #${f.id}`,
        snippet: f.testo,
        date: f.data,
      }));
    return { query, hits };
  }

  async exportBackup(_passphrase: string | null, includeKeys: boolean): Promise<BackupExportResponse> {
    const state = loadState();
    const payload = {
      settings: includeKeys ? state.settings : { ...state.settings, gemini_api_key: "", groq_api_key: "", openai_api_key: "", anthropic_api_key: "" },
      facts: state.facts,
      savedChats: state.savedChats,
    };
    return {
      ok: true,
      filename: `atlas-preview-backup-${todayISO()}.json`,
      content: JSON.stringify(payload, null, 2),
      encrypted: false,
      includes_keys: includeKeys,
    };
  }

  async importBackup(
    content: string,
    _passphrase: string | null,
    mode: "merge" | "replace",
  ): Promise<BackupImportResponse> {
    const parsed = JSON.parse(content) as { facts?: FattoMemoria[]; savedChats?: ChatSalvataMeta[] };
    const state = loadState();
    const importedFacts = Array.isArray(parsed.facts) ? parsed.facts : [];
    const importedChats = Array.isArray(parsed.savedChats) ? parsed.savedChats : [];
    state.facts = mode === "replace" ? importedFacts : [...importedFacts, ...state.facts];
    state.savedChats = mode === "replace" ? importedChats : [...importedChats, ...state.savedChats];
    persistState(state);
    return {
      ok: true,
      mode,
      facts_imported: importedFacts.length,
      chats_imported: importedChats.length,
      keys_imported: 0,
    };
  }

  async getCloudSyncStatus(): Promise<CloudSyncStatus> {
    const state = loadState();
    return {
      provider: state.autoSyncProvider,
      active_provider: "",
      configured: false,
      has_client_secret: false,
      client_id_preview: "",
      connected: false,
      google_email: "",
      google_builtin_available: false,
      google_using_custom_client: false,
      google_gmail_enabled: false,
      microsoft_builtin_available: false,
      microsoft_using_custom_client: false,
      microsoft_configured: false,
      microsoft_client_id_preview: "",
      microsoft_connected: false,
      microsoft_email: "",
      microsoft_last_sync_at: "",
      microsoft_last_sync_summary: "",
      auth_in_progress: false,
      auth_provider: "",
      auth_flow: "",
      verification_url: "",
      user_code: "",
      auth_error: "OAuth cloud disponibile solo nell'app nativa ATLAS.",
      last_sync_at: "",
      last_sync_summary: "Modalità anteprima browser.",
      has_saved_passphrase: false,
      saved_include_keys: false,
      auto_sync_enabled: state.autoSyncEnabled,
      auto_sync_provider: state.autoSyncProvider,
      auto_sync_ready: false,
      device_id: "browser-preview",
      session_id: "browser-preview",
    };
  }

  async configureGoogleOAuth(_clientId: string, _clientSecret?: string | null): Promise<CloudSyncStatus> {
    return this.getCloudSyncStatus();
  }

  async configureCloudOAuth(
    _provider: CloudProviderId,
    _clientId: string,
    _clientSecret?: string | null,
  ): Promise<CloudSyncStatus> {
    return this.getCloudSyncStatus();
  }

  async startGoogleAuth(flow: "pkce" | "device"): Promise<GoogleAuthStartResponse> {
    return { ok: false, flow, auth_url: "", verification_url: "", user_code: "", expires_in: 0 };
  }

  async startCloudAuth(_provider: CloudProviderId, flow: "pkce" | "device"): Promise<GoogleAuthStartResponse> {
    return { ok: false, flow, auth_url: "", verification_url: "", user_code: "", expires_in: 0 };
  }

  async cancelGoogleAuth(): Promise<boolean> {
    return true;
  }

  async cancelCloudAuth(): Promise<boolean> {
    return true;
  }

  async disconnectGoogle(): Promise<CloudSyncStatus> {
    return this.getCloudSyncStatus();
  }

  async disconnectCloud(): Promise<CloudSyncStatus> {
    return this.getCloudSyncStatus();
  }

  async syncGoogleDrive(action: "sync" | "push" | "pull"): Promise<CloudSyncActionResponse> {
    return {
      ok: false,
      action,
      message: "Sync cloud non attiva in anteprima browser.",
      synced_at: new Date().toISOString(),
      facts_imported: 0,
      chats_imported: 0,
      keys_imported: 0,
    };
  }

  async syncCloud(
    _provider: CloudProviderId,
    action: "sync" | "push" | "pull",
  ): Promise<CloudSyncActionResponse> {
    return this.syncGoogleDrive(action);
  }

  async saveCloudPassphrase(): Promise<CloudSyncStatus> {
    return this.getCloudSyncStatus();
  }

  async setCloudIncludeKeys(): Promise<CloudSyncStatus> {
    return this.getCloudSyncStatus();
  }

  async getContinuityState(): Promise<ContinuityState> {
    const state = loadState();
    return {
      device_id: "browser-preview",
      device_kind: "browser",
      device_label: "Chrome DevTools Preview",
      session_id: "browser-preview",
      session_updated_at: state.lastSavedAt,
      auto_sync_enabled: state.autoSyncEnabled,
      auto_sync_provider: state.autoSyncProvider,
      auto_sync_ready: false,
      auto_sync_interval_minutes: state.autoSyncInterval,
      auto_sync_pause_on_low_battery: state.autoSyncPauseLowBatt,
      auto_sync_allow_background: state.autoSyncAllowBg,
      auto_sync_daily_backup_hour: state.autoSyncDailyHour,
      sync_history: [],
      last_auto_sync_at: "",
      last_auto_sync_error: "",
      pending_handoff: null,
    };
  }

  async configureAutoSync(
    enabled: boolean,
    provider?: string | null,
    options?: AutoSyncConfigOptions,
  ): Promise<ContinuityState> {
    const state = loadState();
    state.autoSyncEnabled = enabled;
    if (provider) state.autoSyncProvider = provider;
    if (options?.interval_minutes !== undefined) state.autoSyncInterval = options.interval_minutes;
    if (options?.pause_on_low_battery !== undefined) state.autoSyncPauseLowBatt = options.pause_on_low_battery;
    if (options?.allow_background !== undefined) state.autoSyncAllowBg = options.allow_background;
    if (options?.daily_backup_hour !== undefined) state.autoSyncDailyHour = options.daily_backup_hour;
    persistState(state);
    return this.getContinuityState();
  }

  async runAutoSync(): Promise<AutoSyncResponse> {
    return {
      ok: true,
      skipped: true,
      reason: "browser-preview",
      providers_synced: [],
      facts_imported: 0,
      chats_imported: 0,
      keys_imported: 0,
      handoff_detected: false,
      continuity: await this.getContinuityState(),
    };
  }

  async acceptSessionHandoff(): Promise<HandoffActionResponse> {
    return {
      ok: false,
      applied: false,
      message: "Nessun handoff attivo in anteprima browser.",
      memory: await this.getMemory(),
      continuity: await this.getContinuityState(),
    };
  }

  async dismissSessionHandoff(): Promise<ContinuityState> {
    return this.getContinuityState();
  }

  async getWorkspaceOverview(): Promise<WorkspaceOverview> {
    const baseDate = todayISO();
    return {
      connected: true,
      google_email: "anteprima@atlas.local",
      microsoft_connected: false,
      microsoft_email: "",
      gmail_available: true,
      calendar_events: [
        {
          id: "evt-demo-1",
          provider: "google",
          summary: "Verifica layout HUD Desktop & Mobile",
          start: `${baseDate}T10:00:00`,
          end: `${baseDate}T11:00:00`,
          location: "Postazione locale",
          description: "Evento demo generato da BrowserPreviewTransport",
          html_link: "",
          all_day: false,
        },
        {
          id: "evt-demo-2",
          provider: "google",
          summary: "Revisione UX Menu Sistema",
          start: `${baseDate}T16:30:00`,
          end: `${baseDate}T17:15:00`,
          location: "",
          description: "",
          html_link: "",
          all_day: false,
        },
      ],
      tasks: [
        {
          id: "task-demo-1",
          provider: "google",
          list_id: "default",
          title: "Testare responsive mobile in DevTools",
          notes: "Controllare selettore modelli e tendina Sistema",
          due: baseDate,
          completed: false,
        },
      ],
      recent_emails: [
        {
          id: "mail-demo-1",
          provider: "google",
          thread_id: "th-1",
          from: "ATLAS CI <noreply@atlas.local>",
          subject: "Anteprima Workspace Browser attiva",
          date: nowHHMM(),
          snippet: "Questi dati sono fittizi e servono solo al test grafico della vista Workspace.",
          unread: true,
        },
      ],
      calendar_error: null,
      tasks_error: null,
      gmail_error: null,
    };
  }

  async executeWorkspaceAction(action: PendingAction): Promise<WorkspaceActionResult> {
    return {
      ok: true,
      kind: action.kind,
      message: `Azione demo "${action.title}" simulata in anteprima browser.`,
    };
  }

  async searchCloudDocuments(query = ""): Promise<CloudDocumentSearchResult> {
    return {
      query,
      total: 1,
      documents: [
        {
          id: "doc-demo-1",
          provider: "google",
          name: "Note Architettura ATLAS v4.pdf",
          mime_type: "application/pdf",
          size_bytes: 245760,
          modified_at: new Date().toISOString(),
          web_url: "",
          is_google_workspace: false,
        },
      ],
      google_error: null,
      microsoft_error: null,
    };
  }

  async readCloudDocument(provider: string, fileId: string, name = "Documento Demo"): Promise<CloudDocumentReadResult> {
    return {
      ok: true,
      provider,
      id: fileId,
      name,
      mime_type: "text/plain",
      web_url: "",
      truncated: false,
      content: "Contenuto demo del documento cloud in modalità anteprima browser.",
      summary: "Documento di prova visualizzato tramite BrowserPreviewTransport.",
      message: "Lettura demo completata.",
    };
  }

  async openExternalUrl(url: string): Promise<void> {
    if (url && typeof window !== "undefined") {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  }

  async getStats(): Promise<SystemStats> {
    return {
      cpu: 24,
      cpu_mode: "demo",
      ram_percent: 46,
      ram_used_gb: 7.4,
      ram_total_gb: 16,
      disk_used_gb: 210,
      disk_total_gb: 512,
      battery_percent: 88,
      battery_plugged: true,
      uptime_seconds: 5420,
    };
  }

  async getDeviceProfile(): Promise<DeviceProfile> {
    const state = loadState();
    return {
      device_kind: "browser",
      device_label: "Browser Preview (DevTools)",
      os_name: "Web",
      os_version: navigator.platform || "Browser",
      arch: "web",
      host_name: window.location.hostname || "localhost",
      manufacturer: "Browser",
      cpu_brand: "Web Runtime",
      cpu_cores: navigator.hardwareConcurrency || 4,
      ram_total_gb: 16,
      ram_available_gb: 8.6,
      disk_total_gb: 512,
      disk_free_gb: 302,
      installed_apps_count: 2,
      installed_apps: [
        { id: "notes", name: "Blocco Note", target: "notepad", category: "Produttività" },
        { id: "calc", name: "Calcolatrice", target: "calc", category: "Utilità" },
      ],
      runtime: "BrowserPreview",
      ...state.deviceOverride,
    };
  }

  async syncDeviceContext(override: DeviceContextOverride): Promise<DeviceProfile> {
    const state = loadState();
    state.deviceOverride = { ...state.deviceOverride, ...override };
    persistState(state);
    return this.getDeviceProfile();
  }

  async launchApp(query: string): Promise<LaunchAppResponse> {
    return {
      ok: false,
      app_name: query,
      message: "Avvio app locali disponibile solo nella versione nativa desktop/mobile.",
      delegated_to_client: false,
    };
  }

  async getDeviceControlState(): Promise<DeviceControlState> {
    const state = loadState();
    return {
      capabilities: {
        media: false,
        brightness: false,
        power: false,
        screenshot: false,
        files: false,
      },
      brightness_percent: 80,
      allowed_dirs: state.allowedDirs,
      screenshots_dir: "",
      platform: "Browser Preview",
    };
  }

  async runMediaControl(action: string): Promise<DeviceControlResult> {
    return { ok: true, action, message: `Controllo media "${action}" simulato (anteprima).` };
  }

  async setScreenBrightness(level: number): Promise<DeviceControlResult> {
    return { ok: true, action: "brightness", message: `Luminosità demo impostata al ${level}%.`, brightness_percent: level };
  }

  async runPowerAction(action: "lock" | "sleep"): Promise<DeviceControlResult> {
    return { ok: false, action, message: "Azione energetica disabilitata in anteprima browser." };
  }

  async captureScreenshot(): Promise<ScreenshotResult> {
    return { ok: false, path: "", filename: "", size_kb: 0, message: "Screenshot nativo disponibile solo su app Desktop." };
  }

  async saveAllowedFileDirs(dirs: string[]): Promise<string[]> {
    const state = loadState();
    state.allowedDirs = dirs;
    persistState(state);
    return state.allowedDirs;
  }

  async searchLocalFiles(query = ""): Promise<LocalFileSearchResult> {
    return { query, total: 0, files: [], allowed_dirs: loadState().allowedDirs };
  }

  async readLocalFile(path: string): Promise<LocalFileReadResult> {
    return {
      ok: false,
      path,
      name: path,
      size_bytes: 0,
      truncated: false,
      content: "",
      message: "Accesso file locali non disponibile in anteprima browser.",
    };
  }

  async getWeather(): Promise<WeatherData> {
    const state = loadState();
    const city = state.settings.meteo?.citta || state.settings.citta_default || "Roma";
    const today = new Date();
    const forecast = Array.from({ length: 5 }, (_, idx) => {
      const d = new Date(today.getTime() + idx * 86400000);
      return {
        date: d.toISOString().slice(0, 10),
        min_c: 12 + idx,
        max_c: 20 + idx,
        desc: idx % 2 === 0 ? "Sereno" : "Poco nuvoloso",
        weather_code: idx % 2 === 0 ? "0" : "2",
        rain_chance: idx % 2 === 0 ? 10 : 25,
        wind_kmph: 11,
      };
    });
    return {
      citta: city,
      temp_c: 19,
      feels_like_c: 18,
      humidity: 58,
      wind_kmph: 11,
      desc: "Sereno (Demo)",
      weather_code: "0",
      gps: false,
      manual: true,
      forecast,
      ok: true,
    };
  }

  async suggestCities(query: string): Promise<WeatherSuggestion[]> {
    const q = query.trim();
    if (!q) return [];
    return [
      { name: q, admin1: "Italia", country: "IT", lat: 41.9028, lon: 12.4964 },
      { name: `${q} Centro`, admin1: "Demo", country: "IT", lat: 45.4642, lon: 9.19 },
    ];
  }

  async getVoices(): Promise<VoicesPayload> {
    const state = loadState();
    return { voices: DEMO_VOICES, current: state.settings.voce || DEMO_VOICES[0].id };
  }

  async selectVoice(voiceId: string): Promise<{ ok: boolean; current: string }> {
    const state = loadState();
    state.settings.voce = voiceId;
    persistState(state);
    return { ok: true, current: voiceId };
  }

  async synthesizeTts(): Promise<Blob> {
    throw new Error(
      "Modalità Browser Preview locale attiva: connetti il backend Desktop/LAN per usare Gemini TTS.",
    );
  }

  /** Legge la configurazione demo della voce locale da chiave `localStorage` dedicata. */
  async getLocalVoiceStatus(): Promise<LocalVoiceStatus> {
    const raw = localStorage.getItem("atlas_demo_local_voice_v1");
    const parsed: Partial<LocalVoiceConfig> = raw ? (JSON.parse(raw) as Partial<LocalVoiceConfig>) : {};
    const config: LocalVoiceConfig = {
      whisper_enabled: Boolean(parsed.whisper_enabled),
      whisper_endpoint: parsed.whisper_endpoint || "",
      whisper_model: parsed.whisper_model || "base",
      local_tts_enabled: parsed.local_tts_enabled ?? true,
      local_tts_engine: parsed.local_tts_engine || "auto",
      piper_model_path: parsed.piper_model_path || "",
      kokoro_endpoint: parsed.kokoro_endpoint || "http://127.0.0.1:8880",
      kokoro_voice: parsed.kokoro_voice || "auto",
      kokoro_speed: typeof parsed.kokoro_speed === "number" ? parsed.kokoro_speed : 1.0,
    };
    return {
      config,
      whisper_server_online: false,
      whisper_models: [],
      piper_models: [],
      kokoro_online: false,
      active_tts_engine: "none",
      stt_ready: false,
      tts_ready: false,
      voice_models_dir: "Anteprima Browser (localStorage)",
      voice_bin_dir: "Solo Desktop (voice_bin/)",
      model_catalog: [
        {
          id: "whisper_tiny",
          engine: "whisper",
          label: "Whisper Tiny",
          size_mb: 74,
          filename: "ggml-tiny.bin",
          description: "Ultra-leggero e rapido, multilingua (IT incluso).",
          downloaded: false,
        },
        {
          id: "whisper_base",
          engine: "whisper",
          label: "Whisper Base (Consigliato)",
          size_mb: 141,
          filename: "ggml-base.bin",
          description: "Miglior equilibrio tra velocità e precisione in italiano.",
          downloaded: false,
        },
        {
          id: "whisper_small",
          engine: "whisper",
          label: "Whisper Small",
          size_mb: 465,
          filename: "ggml-small.bin",
          description: "Alta accuratezza in italiano (richiede più spazio/CPU).",
          downloaded: false,
        },
        {
          id: "piper_it_paola",
          engine: "piper",
          label: "Piper Paola (IT Donna)",
          size_mb: 60,
          filename: "it_IT-paola-medium.onnx",
          description: "Voce femminile italiana naturale (medium + config JSON).",
          downloaded: false,
        },
        {
          id: "piper_it_riccardo",
          engine: "piper",
          label: "Piper Riccardo (IT Uomo)",
          size_mb: 27,
          filename: "it_IT-riccardo-x_low.onnx",
          description: "Voce maschile italiana ultra-leggera (+ config JSON).",
          downloaded: false,
        },
      ],
      notes: [
        "Modalità Browser Preview: avvia ATLAS Desktop/Web Bridge per rilevare Whisper, Piper o Kokoro locali.",
      ],
    };
  }

  async saveLocalVoiceConfig(config: LocalVoiceConfig): Promise<LocalVoiceStatus> {
    localStorage.setItem("atlas_demo_local_voice_v1", JSON.stringify(config));
    return this.getLocalVoiceStatus();
  }

  async downloadLocalVoiceModel(): Promise<LocalVoiceStatus> {
    throw new Error("Download modelli vocali disponibile su ATLAS Desktop o Web Bridge.");
  }

  async installLocalVoiceEngine(): Promise<LocalVoiceStatus> {
    throw new Error("Installazione motori vocali disponibile su ATLAS Desktop o Web Bridge.");
  }

  async transcribeLocalAudio(): Promise<LocalSttResult> {
    return {
      ok: false,
      text: "",
      engine: "preview",
      language: "it",
      elapsed_ms: 0,
      error: "Trascrizione Whisper locale disponibile sul backend Desktop/LAN.",
    };
  }

  async getNotifications(): Promise<NotifichePayload> {
    const state = loadState();
    const items = state.notifications;
    const error = items.filter((i) => i.livello === "error").length;
    const warning = items.filter((i) => i.livello !== "error").length;
    return {
      items,
      counts: { error, warning, total: items.length },
      level: error > 0 ? "error" : warning > 0 ? "warning" : "ok",
    };
  }

  async clearNotifications(): Promise<NotifichePayload> {
    const state = loadState();
    state.notifications = [];
    persistState(state);
    return this.getNotifications();
  }

  async getProactiveState(): Promise<ProactiveState> {
    const state = loadState();
    const today = todayISO();
    const alertId = `preview-briefing-${today}`;
    const alerts = state.dismissedAlerts.includes(alertId)
      ? []
      : [
          {
            id: alertId,
            kind: "morning_briefing",
            severity: "info",
            title: "Anteprima Attività Browser",
            body: "Briefing e avvisi simulati per verificare layout HUD e menu notifiche.",
            created_at: new Date().toISOString(),
            action_prompt: "Mostrami il briefing del giorno",
            dismissed: false,
          },
        ];

    return {
      prefs: state.proactivePrefs,
      habits: {
        total_interactions: state.conversation.length,
        peak_hour: new Date().getHours(),
        typical_active_window: "09:00 - 18:00",
        top_topics: ["UI HUD", "Mobile Layout"],
        favorite_cities: [state.settings.citta_default || "Roma"],
        last_interaction_at: state.lastSavedAt,
      },
      alerts,
      briefing: {
        date: today,
        generated_at: new Date().toISOString(),
        greeting: `Ciao ${state.settings.nome_utente || "Utente"}, anteprima browser pronta.`,
        weather_summary: `${state.settings.citta_default || "Roma"} 19°C • Sereno (Demo)`,
        events_count: 2,
        events_summary: ["10:00 Verifica layout HUD", "16:30 Revisione UX"],
        tasks_count: 1,
        tasks_summary: ["Testare responsive mobile in DevTools"],
        unread_emails_count: 1,
        urgent_emails_count: 0,
        urgent_emails: [],
        weather_agenda_advice: ["Condizioni meteo demo stabili per tutta la giornata."],
        spoken_script: "Buona sessione di test in anteprima browser.",
        notes_count: state.facts.length,
        highlights: ["Selettore modelli e menu Widget attivi in localStorage"],
        chat_prompt: "Riassumi le attività di oggi",
      },
      quiet_hours_active: false,
      last_evaluated_at: new Date().toISOString(),
    };
  }

  async saveProactivePrefs(prefs: ProactivePreferences): Promise<ProactiveState> {
    const state = loadState();
    state.proactivePrefs = { ...state.proactivePrefs, ...prefs };
    persistState(state);
    return this.getProactiveState();
  }

  async evaluateProactive(): Promise<ProactiveEvaluateResponse> {
    const proactive = await this.getProactiveState();
    return { state: proactive, new_alerts: proactive.alerts };
  }

  async dismissProactiveAlert(alertId: string): Promise<ProactiveState> {
    const state = loadState();
    if (!state.dismissedAlerts.includes(alertId)) state.dismissedAlerts.push(alertId);
    persistState(state);
    return this.getProactiveState();
  }

  async resetProactiveHabits(): Promise<ProactiveState> {
    const state = loadState();
    state.dismissedAlerts = [];
    persistState(state);
    return this.getProactiveState();
  }

  async getSmartHomeState(): Promise<SmartHomeState> {
    const state = loadState();
    const rooms = Array.from(new Set(state.smartHomeDevices.map((d) => d.room).filter(Boolean)));
    return {
      config: state.smartHomeConfig,
      devices: state.smartHomeDevices,
      scenes: state.smartHomeScenes,
      rooms,
      ha_connected: true,
      ha_error: null,
      last_sync: new Date().toISOString(),
      energy: {
        current_total_watts: 11.4,
        today_kwh: 0.42,
        week_kwh: 3.15,
        estimated_today_eur: 0.11,
        power_limit_watts: state.smartHomeConfig.power_limit_watts ?? 3000,
        energy_price_eur_kwh: state.smartHomeConfig.energy_price_eur_kwh ?? 0.25,
        device_temp_warn_c: state.smartHomeConfig.device_temp_warn_c ?? 75,
        daily: Array.from({ length: 7 }, (_, i) => {
          const d = new Date(Date.now() - (6 - i) * 86400000);
          return {
            date: d.toISOString().slice(0, 10),
            wh: 320 + i * 45,
            peak_watts: 900 + i * 120,
          };
        }),
        top_devices: [
          { device_id: "demo-light-living", name: "Luce Soggiorno", wh_today: 420, current_watts: 11.4 },
        ],
        active_alerts: [],
      },
    };
  }

  async saveSmartHomeConfig(patch: SmartHomeConfigPatch): Promise<SmartHomeConfig> {
    const state = loadState();
    state.smartHomeConfig = {
      ...state.smartHomeConfig,
      ...patch,
      ha_token_saved: Boolean(patch.ha_token?.trim()) || state.smartHomeConfig.ha_token_saved,
      hue_key_saved: Boolean(patch.hue_api_key?.trim()) || state.smartHomeConfig.hue_key_saved,
    };
    persistState(state);
    return state.smartHomeConfig;
  }

  async pairHueBridge(bridgeIp: string): Promise<SmartHomeConfig> {
    const clean = bridgeIp.trim();
    if (!clean) {
      throw new Error("Inserisci o rileva prima l'indirizzo IP del Philips Hue Bridge.");
    }
    return this.saveSmartHomeConfig({ enabled: true, hue_bridge_ip: clean, hue_api_key: "demo-hue-key" });
  }

  async exchangeHaOAuthCode(
    haUrl: string,
    _clientId: string,
    codeOrUrl: string,
  ): Promise<SmartHomeConfig> {
    if (!haUrl.trim() || !codeOrUrl.trim()) {
      throw new Error("Inserisci indirizzo Home Assistant e codice OAuth.");
    }
    return this.saveSmartHomeConfig({ enabled: true, ha_url: haUrl.trim(), ha_token: "demo-ha-oauth" });
  }

  async saveMatterEntry(
    label: string,
    room: string,
    payload: string,
    statusOverride?: string,
  ): Promise<MatterCommissionEntry> {
    const clean = payload.trim();
    if (!clean) {
      throw new Error("Incolla un codice Matter valido.");
    }
    const tail = clean.slice(-4);
    const entry: MatterCommissionEntry = {
      id: `matter_demo_${Date.now()}`,
      label: label.trim() || "Dispositivo Matter",
      room: room.trim() || "Casa",
      code_kind: clean.toUpperCase().startsWith("MT:") ? "qr_mt" : "manual_11",
      code_masked: clean.toUpperCase().startsWith("MT:") ? `MT:••••••${tail}` : `••••-•••-${tail}`,
      status: statusOverride || "queued_desktop",
      created_at: new Date().toISOString(),
    };
    const key = "atlas_demo_matter_entries_v1";
    const list: MatterCommissionEntry[] = JSON.parse(localStorage.getItem(key) || "[]");
    list.push(entry);
    localStorage.setItem(key, JSON.stringify(list));
    return entry;
  }

  async listMatterEntries(): Promise<MatterCommissionEntry[]> {
    try {
      return JSON.parse(localStorage.getItem("atlas_demo_matter_entries_v1") || "[]");
    } catch {
      return [];
    }
  }

  async removeMatterEntry(entryId: string): Promise<boolean> {
    const key = "atlas_demo_matter_entries_v1";
    const list: MatterCommissionEntry[] = JSON.parse(localStorage.getItem(key) || "[]");
    const next = list.filter((e) => e.id !== entryId);
    localStorage.setItem(key, JSON.stringify(next));
    return next.length !== list.length;
  }

  async openRouterStartOAuth(callbackUrl?: string): Promise<OpenRouterAuthStart> {
    const cb = callbackUrl || "http://127.0.0.1:47821/";
    return {
      auth_url: `https://openrouter.ai/auth?callback_url=${encodeURIComponent(cb)}&code_challenge=DEMO&code_challenge_method=S256`,
      callback_url: cb,
    };
  }

  async openRouterFinishOAuth(codeOrUrl: string): Promise<OpenRouterStatus> {
    if (!codeOrUrl.trim()) throw new Error("Inserisci un codice OAuth OpenRouter valido.");
    const st: OpenRouterStatus = { connected: true, key_masked: "sk-or-••••DEMO" };
    localStorage.setItem("atlas_demo_openrouter_status", JSON.stringify(st));
    return st;
  }

  async openRouterStatus(): Promise<OpenRouterStatus> {
    try {
      return (
        JSON.parse(localStorage.getItem("atlas_demo_openrouter_status") || "null") || {
          connected: false,
          key_masked: "",
        }
      );
    } catch {
      return { connected: false, key_masked: "" };
    }
  }

  async openRouterDisconnect(): Promise<OpenRouterStatus> {
    localStorage.removeItem("atlas_demo_openrouter_status");
    return { connected: false, key_masked: "" };
  }

  async getPushConfig(): Promise<PushNotifyConfig> {
    try {
      const saved = JSON.parse(localStorage.getItem("atlas_demo_push_cfg") || "null");
      if (saved) return saved;
    } catch { }
    return { enabled: false, provider: "ntfy", server_url: "https://ntfy.sh", topic: "", token_saved: false };
  }

  async savePushConfig(input: PushNotifyConfigInput): Promise<PushNotifyConfig> {
    const out: PushNotifyConfig = {
      enabled: input.enabled,
      provider: input.provider === "gotify" ? "gotify" : "ntfy",
      server_url: input.server_url.trim() || "https://ntfy.sh",
      topic: input.topic.trim(),
      token_saved: Boolean(input.token?.trim()),
    };
    localStorage.setItem("atlas_demo_push_cfg", JSON.stringify(out));
    return out;
  }

  async testPushNotification(): Promise<boolean> {
    return true;
  }

  async getWebDavConfig(): Promise<WebDavConfig> {
    try {
      const saved = JSON.parse(localStorage.getItem("atlas_demo_webdav_cfg") || "null");
      if (saved) return saved;
    } catch { }
    return { enabled: false, base_url: "", remote_path: "atlas/atlas_backup.atlasbak", username: "", password_saved: false };
  }

  async saveWebDavConfig(input: WebDavConfigInput): Promise<WebDavConfig> {
    const out: WebDavConfig = {
      enabled: input.enabled,
      base_url: input.base_url.trim(),
      remote_path: input.remote_path.trim() || "atlas/atlas_backup.atlasbak",
      username: input.username.trim(),
      password_saved: Boolean(input.password?.trim()),
    };
    localStorage.setItem("atlas_demo_webdav_cfg", JSON.stringify(out));
    return out;
  }

  async uploadBackupWebDav(): Promise<boolean> {
    return true;
  }

  async restoreBackupWebDav(): Promise<BackupImportResponse> {
    return {
      ok: true,
      mode: "merge",
      facts_imported: 0,
      chats_imported: 0,
      keys_imported: 0,
    };
  }

  async getSearxngUrl(): Promise<string> {
    return localStorage.getItem("atlas_demo_searxng_url") || "";
  }

  async saveSearxngUrl(url: string): Promise<string> {
    const clean = url.trim();
    localStorage.setItem("atlas_demo_searxng_url", clean);
    return clean;
  }

  async inspectObsidianVault(path: string): Promise<[boolean, ObsidianNoteEntry[]]> {
    if (!path.trim()) return [false, []];
    return [true, [{ title: "Demo Note", relative_path: "Demo Note.md", tags: ["atlas", "demo"] }]];
  }

  async getObsidianVaultPath(): Promise<string> {
    return localStorage.getItem("atlas_demo_obsidian_vault") || "";
  }

  async saveObsidianVaultPath(path: string): Promise<void> {
    localStorage.setItem("atlas_demo_obsidian_vault", path.trim());
  }

  async getEnergyLanEndpoints(): Promise<EnergyLanEndpoints> {
    try {
      const saved = JSON.parse(localStorage.getItem("atlas_demo_energy_lan_endpoints") || "null");
      if (saved) return saved;
    } catch { }
    return { fronius_url: "", shelly_3em_url: "" };
  }

  async saveEnergyLanEndpoints(input: EnergyLanEndpoints): Promise<EnergyLanEndpoints> {
    const out: EnergyLanEndpoints = {
      fronius_url: input.fronius_url.trim().replace(/\/+$/, ""),
      shelly_3em_url: input.shelly_3em_url.trim().replace(/\/+$/, ""),
    };
    localStorage.setItem("atlas_demo_energy_lan_endpoints", JSON.stringify(out));
    return out;
  }

  async getCommuteCoords(): Promise<CommuteCoords> {
    try {
      const saved = JSON.parse(localStorage.getItem("atlas_demo_commute_coords") || "null");
      if (saved) return saved;
    } catch { }
    return { home_lat: 41.9028, home_lon: 12.4964, work_lat: 41.8902, work_lon: 12.4922 };
  }

  async saveCommuteCoords(coords: CommuteCoords): Promise<CommuteCoords> {
    localStorage.setItem("atlas_demo_commute_coords", JSON.stringify(coords));
    return coords;
  }

  async getTailscaleStatus(): Promise<TailscaleStatusSummary> {
    return {
      installed: true,
      backend_state: "Running (Demo)",
      peers: [
        {
          hostname: "atlas-pc",
          dns_name: "atlas-pc.demo.ts.net",
          os: "windows",
          ip: "100.64.0.1",
          online: true,
          is_self: true,
        },
        {
          hostname: "nas-home",
          dns_name: "nas-home.demo.ts.net",
          os: "linux",
          ip: "100.64.0.2",
          online: true,
          is_self: false,
        },
      ],
    };
  }

  async getExtraAiKeysStatus(): Promise<Record<string, boolean>> {
    try {
      return JSON.parse(localStorage.getItem("atlas_demo_extra_ai_keys") || "{}");
    } catch {
      return {};
    }
  }

  async saveExtraAiKey(providerId: string, apiKey: string): Promise<boolean> {
    const cur = await this.getExtraAiKeysStatus();
    const ok = Boolean(apiKey.trim());
    cur[providerId] = ok;
    localStorage.setItem("atlas_demo_extra_ai_keys", JSON.stringify(cur));
    return ok;
  }

  async estimateTravelTime(): Promise<TravelEstimate> {
    return { duration_min: 18, distance_km: 12.4, summary: "12.4 km · ~18 min in auto (demo)" };
  }

  async probeSolarFronius(): Promise<SolarPowerFlow> {
    return { pv_watts: 3120, grid_watts: -950, load_watts: 2170, battery_soc_pct: 81, self_consumption_pct: 69 };
  }

  async probeShelly3em(): Promise<ThreePhaseMeterReading> {
    return { total_act_power_w: 1185, total_energy_wh: 8420, phase_powers_w: [490, 380, 315] };
  }

  async listPaperlessDocs(): Promise<PaperlessDocSummary[]> {
    return [{ id: 1, title: "Fattura Luce Demo", created: "2026-12-01", url: "#demo" }];
  }

  async controlKodiLan(): Promise<boolean> {
    return true;
  }

  async listJellyfinSessions(): Promise<JellyfinSessionSummary[]> {
    return [{ device_name: "Fire TV", client: "Jellyfin", now_playing: "Demo Movie", is_paused: false }];
  }

  async upsertSmartHomeDevice(device: SmartHomeDevice): Promise<SmartHomeDevice> {
    const state = loadState();
    const idx = state.smartHomeDevices.findIndex((d) => d.id === device.id);
    const updated = { ...device, updated_at: new Date().toISOString() };
    if (idx >= 0) state.smartHomeDevices[idx] = updated;
    else state.smartHomeDevices.push(updated);
    persistState(state);
    return updated;
  }

  async removeSmartHomeDevice(deviceId: string): Promise<boolean> {
    const state = loadState();
    const before = state.smartHomeDevices.length;
    state.smartHomeDevices = state.smartHomeDevices.filter((d) => d.id !== deviceId);
    persistState(state);
    return state.smartHomeDevices.length < before;
  }

  async upsertSmartHomeScene(scene: SmartHomeScene): Promise<SmartHomeScene> {
    const state = loadState();
    const idx = state.smartHomeScenes.findIndex((sc) => sc.id === scene.id);
    const updated = { ...scene, updated_at: new Date().toISOString() };
    if (idx >= 0) state.smartHomeScenes[idx] = updated;
    else state.smartHomeScenes.push(updated);
    persistState(state);
    return updated;
  }

  async removeSmartHomeScene(sceneId: string): Promise<boolean> {
    const state = loadState();
    const before = state.smartHomeScenes.length;
    state.smartHomeScenes = state.smartHomeScenes.filter((sc) => sc.id !== sceneId);
    persistState(state);
    return state.smartHomeScenes.length < before;
  }

  async runSmartHomeCommand(
    deviceId: string,
    command: string,
    value?: unknown,
  ): Promise<SmartHomeCommandResult> {
    const state = loadState();
    const dev = state.smartHomeDevices.find((d) => d.id === deviceId);
    if (!dev) return { ok: false, message: "Dispositivo non trovato.", executed_steps: 0 };
    if (command === "turn_on" || command === "on") dev.state = "on";
    else if (command === "turn_off" || command === "off") dev.state = "off";
    else if (command === "toggle") dev.state = dev.state === "on" ? "off" : "on";
    else if (command === "brightness" && typeof value === "number") dev.brightness = value;
    else if (command === "temperature" && typeof value === "number") dev.target_temperature = value;
    dev.updated_at = new Date().toISOString();
    persistState(state);
    return {
      ok: true,
      message: `Comando demo "${command}" eseguito su ${dev.name}.`,
      device: dev,
      executed_steps: 1,
    };
  }

  async runSmartHomeScene(sceneId: string): Promise<SmartHomeCommandResult> {
    const state = loadState();
    const scene = state.smartHomeScenes.find((sc) => sc.id === sceneId);
    if (!scene) return { ok: false, message: "Scena non trovata.", executed_steps: 0 };
    return {
      ok: true,
      message: `Scena demo "${scene.name}" applicata.`,
      executed_steps: scene.steps.length,
    };
  }

  async analyzeImage(
    _imageB64: string,
    mimeType: string,
    mode: VisionAnalysisMode = "general",
    prompt = "",
  ): Promise<ImageAnalysisResult> {
    return {
      ok: true,
      mode,
      mime_type: mimeType,
      analysis: `[Anteprima Browser] Analisi visiva simulata (${mode})${prompt ? ` per "${prompt}"` : ""}.`,
      saved_as_note: false,
      message: "Analisi visiva demo completata.",
    };
  }

  async analyzeScreenContext(mode: VisionAnalysisMode = "general"): Promise<ImageAnalysisResult> {
    return {
      ok: true,
      mode,
      mime_type: "image/png",
      analysis: `[Anteprima Browser] Analisi contesto schermo simulata (${mode}).`,
      saved_as_note: false,
      message: "Analisi schermo demo completata.",
    };
  }

  async readClipboard(): Promise<ClipboardTextResult> {
    try {
      const text = await navigator.clipboard.readText();
      return { ok: true, supported: true, text, chars: text.length, message: "Appunti letti dal browser." };
    } catch {
      return { ok: true, supported: false, text: "", chars: 0, message: "Incolla manualmente il testo nell'anteprima." };
    }
  }

  async processClipboard(text: string, action: ClipboardActionKind): Promise<ClipboardProcessResult> {
    return {
      ok: true,
      action,
      source_chars: text.length,
      output: `[Anteprima ${action}]\n${text.slice(0, 400)}`,
      message: "Elaborazione appunti demo completata.",
    };
  }

  async listSnippets(): Promise<SnippetTemplate[]> {
    return loadState().snippets;
  }

  async upsertSnippet(
    id: string | null,
    title: string,
    category: string,
    trigger: string,
    body: string,
  ): Promise<SnippetTemplate[]> {
    const state = loadState();
    const targetId = id || `snip-${Date.now()}`;
    const entry: SnippetTemplate = {
      id: targetId,
      title,
      category,
      trigger,
      body,
      is_builtin: false,
      updated_at: new Date().toISOString(),
    };
    const idx = state.snippets.findIndex((s) => s.id === targetId);
    if (idx >= 0) state.snippets[idx] = entry;
    else state.snippets.unshift(entry);
    persistState(state);
    return state.snippets;
  }

  async deleteSnippet(id: string): Promise<SnippetTemplate[]> {
    const state = loadState();
    state.snippets = state.snippets.filter((s) => s.id !== id);
    persistState(state);
    return state.snippets;
  }

  async generateSnippet(templateId: string, notes: string, subject = ""): Promise<SnippetGenerateResult> {
    const state = loadState();
    const tpl = state.snippets.find((s) => s.id === templateId);
    return {
      ok: true,
      template_id: templateId,
      template_title: tpl?.title || "Snippet Demo",
      rendered: `${subject ? `Oggetto: ${subject}\n\n` : ""}${tpl?.body || ""}\n\nNote: ${notes}`,
      used_ai: false,
      message: "Snippet generato in modalità anteprima browser.",
    };
  }

  async getRoutinesFocusOverview(): Promise<RoutinesFocusOverview> {
    const state = loadState();
    const focus = refreshFocusSession(state);
    persistState(state);
    return {
      routines: state.routines,
      focus,
      weekly_report: {
        week_start: todayISO(),
        week_end: todayISO(),
        total_focus_minutes: 125,
        sessions_completed: 5,
        sessions_total: 6,
        active_days: 4,
        current_streak_days: 3,
        best_hour: 10,
        daily_minutes: [
          { date: todayISO(), day_label: "Oggi", minutes: 50, sessions: 2 },
        ],
        top_topics: ["UI HUD", "Tauri 2"],
        summary_text: "Report settimanale demo (anteprima browser).",
      },
      notif_filter: state.notifFilter,
      notif_digest: {
        effective_mode: state.notifFilter.mode,
        shield_active: focus.active && state.notifFilter.auto_shield_in_focus,
        urgent_count: state.notifications.filter((n) => n.livello === "error").length,
        filtered_count: 0,
        urgent_items: state.notifications,
        digest_groups: [],
      },
    };
  }

  async upsertRoutine(rule: RoutineRule): Promise<RoutineRule[]> {
    const state = loadState();
    const idx = state.routines.findIndex((r) => r.id === rule.id);
    if (idx >= 0) state.routines[idx] = rule;
    else state.routines.push(rule);
    persistState(state);
    return state.routines;
  }

  async deleteRoutine(id: string): Promise<RoutineRule[]> {
    const state = loadState();
    state.routines = state.routines.filter((r) => r.id !== id);
    persistState(state);
    return state.routines;
  }

  async runRoutine(id: string): Promise<RoutineRunResult> {
    const state = loadState();
    const rule = state.routines.find((r) => r.id === id);
    if (!rule) {
      return { ok: false, routine_id: id, routine_name: "", executed_steps: [], pending_prompts: [], delegated_apps: [], message: "Routine non trovata." };
    }
    rule.run_count += 1;
    rule.last_triggered_at = new Date().toISOString();
    persistState(state);
    return {
      ok: true,
      routine_id: rule.id,
      routine_name: rule.name,
      executed_steps: rule.actions.map((a) => `${a.kind}: ${a.target}`),
      pending_prompts: [],
      delegated_apps: [],
      message: `Routine "${rule.name}" simulata in anteprima browser.`,
    };
  }

  async evaluateContextRoutines(): Promise<RoutineRunResult[]> {
    return [];
  }

  async startFocusSession(
    mode: string,
    label: string,
    durationMinutes: number,
    silenceNotifications: boolean,
  ): Promise<FocusSessionState> {
    const state = loadState();
    const now = Date.now();
    const totalSec = Math.max(1, durationMinutes) * 60;
    state.focusSession = {
      active: true,
      mode,
      label,
      started_at: new Date(now).toISOString(),
      ends_at: new Date(now + totalSec * 1000).toISOString(),
      duration_minutes: durationMinutes,
      remaining_seconds: totalSec,
      silence_notifications: silenceNotifications,
    };
    persistState(state);
    return state.focusSession;
  }

  async stopFocusSession(): Promise<FocusSessionState> {
    const state = loadState();
    state.focusSession = {
      ...state.focusSession,
      active: false,
      remaining_seconds: 0,
      ends_at: null,
    };
    persistState(state);
    return state.focusSession;
  }

  async saveNotificationFilter(config: NotificationFilterConfig): Promise<NotificationFilterConfig> {
    const state = loadState();
    state.notifFilter = config;
    persistState(state);
    return state.notifFilter;
  }

  async querySemanticMemory(query: string): Promise<SemanticQueryResult> {
    const state = loadState();
    const q = query.trim().toLowerCase();
    const hits = state.facts
      .filter((f) => !q || f.testo.toLowerCase().includes(q))
      .map((f) => ({
        source_kind: "note",
        id: String(f.id),
        title: `Appunto #${f.id}`,
        snippet: f.testo,
        date: f.data,
        score: 0.9,
        origin_detail: "Anteprima localStorage",
      }));
    return {
      ok: true,
      query,
      hits,
      sources_scanned: ["note"],
      synthesized_answer: hits.length > 0
        ? `Trovati ${hits.length} risultati demo in anteprima browser per "${query}".`
        : `Nessun riscontro demo per "${query}".`,
      used_ai: false,
      message: "Ricerca semantica demo completata.",
    };
  }

  async listMeetings(): Promise<MeetingRecord[]> {
    return loadState().meetings;
  }

  async analyzeMeetingTranscript(title: string, transcript: string, durationSec = 0): Promise<MeetingRecord> {
    const state = loadState();
    const record: MeetingRecord = {
      id: `meet-${Date.now()}`,
      title: title || "Riunione Anteprima",
      created_at: new Date().toISOString(),
      duration_sec: durationSec,
      transcript,
      summary: `Sintesi demo per "${title}": ${transcript.slice(0, 140)}`,
      decisions: ["Decisione demo #1"],
      action_items: [
        {
          id: `act-${Date.now()}`,
          text: "Verificare layout finale su browser e desktop",
          owner: state.settings.nome_utente || "Utente",
          due_hint: "Oggi",
          exported_to_task: false,
          saved_as_note: false,
        },
      ],
    };
    state.meetings.unshift(record);
    persistState(state);
    return record;
  }

  async deleteMeeting(id: string): Promise<MeetingRecord[]> {
    const state = loadState();
    state.meetings = state.meetings.filter((m) => m.id !== id);
    persistState(state);
    return state.meetings;
  }

  async exportMeetingAction(
    meetingId: string,
    actionId: string,
    target: "note" | "workspace_task",
  ): Promise<MeetingExportResult> {
    return {
      ok: true,
      meeting_id: meetingId,
      action_id: actionId,
      target,
      message: `Esportazione demo verso ${target} completata.`,
    };
  }

  async getMessagingState(): Promise<MessagingState> {
    return loadState().messaging;
  }

  async saveMessagingConfig(patch: MessagingConfigPatch): Promise<MessagingState> {
    const state = loadState();
    state.messaging.config = {
      ...state.messaging.config,
      ...patch,
      telegram_token_saved: Boolean(patch.telegram_bot_token?.trim()) || state.messaging.config.telegram_token_saved,
    };
    persistState(state);
    return state.messaging;
  }

  async upsertMessagingContact(contact: MessagingContact): Promise<MessagingContact[]> {
    const state = loadState();
    const idx = state.messaging.contacts.findIndex((c) => c.id === contact.id);
    if (idx >= 0) state.messaging.contacts[idx] = contact;
    else state.messaging.contacts.push(contact);
    persistState(state);
    return state.messaging.contacts;
  }

  async deleteMessagingContact(id: string): Promise<MessagingContact[]> {
    const state = loadState();
    state.messaging.contacts = state.messaging.contacts.filter((c) => c.id !== id);
    persistState(state);
    return state.messaging.contacts;
  }

  async syncTelegramInbox(): Promise<MessagingState> {
    return loadState().messaging;
  }

  async sendQuickMessage(
    channel: "telegram" | "whatsapp",
    recipient: string,
    text: string,
  ): Promise<SendMessageResult> {
    return {
      ok: true,
      requires_confirmation: false,
      channel,
      recipient,
      preview_text: text,
      message: `Invio demo su ${channel} verso ${recipient} simulato.`,
    };
  }

  async scanPcMaintenance(): Promise<PcMaintenanceReport> {
    return {
      ok: true,
      scanned_dirs: loadState().allowedDirs,
      scanned_files: 42,
      large_files: [
        { path: "C:/Demo/archivio-log.zip", name: "archivio-log.zip", size_mb: 148.5, modified_at: todayISO() },
      ],
      duplicate_groups: [],
      total_reclaimable_mb: 148.5,
      suggestions: ["Dati demo in anteprima browser: nessuna scansione disco reale eseguita."],
      scanned_at: new Date().toISOString(),
    };
  }

  async deleteMaintenanceFile(path: string): Promise<MaintenanceDeleteResult> {
    return {
      ok: false,
      requires_confirmation: false,
      path,
      freed_mb: 0,
      message: "Eliminazione file disabilitata in anteprima browser.",
    };
  }

  async getNetworkSecuritySnapshot(): Promise<NetworkSecuritySnapshot> {
    return {
      ok: true,
      vpn_detected: false,
      vpn_interfaces: [],
      vpn_disconnected_alert: false,
      interfaces: [{ name: "Browser Loopback", rx_mb: 12.4, tx_mb: 4.1, is_vpn: false }],
      top_processes: [{ pid: 1001, name: "atlas-hud (preview)", cpu_pct: 3.2, ram_mb: 185, high_usage: false }],
      alerts: [],
      config: loadState().networkConfig,
      checked_at: new Date().toISOString(),
    };
  }

  async saveNetworkMonitorConfig(config: NetworkMonitorConfig): Promise<NetworkMonitorConfig> {
    const state = loadState();
    state.networkConfig = config;
    persistState(state);
    return state.networkConfig;
  }

  async getAutomationOverview(): Promise<AutomationOverview> {
    const state = loadState();
    return {
      dev_targets: state.devTargets,
      web_watches: state.webWatches,
      form_profiles: state.formProfiles,
    };
  }

  async upsertDevTarget(target: DevWatchTarget): Promise<DevWatchTarget[]> {
    const state = loadState();
    const idx = state.devTargets.findIndex((t) => t.id === target.id);
    if (idx >= 0) state.devTargets[idx] = target;
    else state.devTargets.push(target);
    persistState(state);
    return state.devTargets;
  }

  async deleteDevTarget(id: string): Promise<DevWatchTarget[]> {
    const state = loadState();
    state.devTargets = state.devTargets.filter((t) => t.id !== id);
    persistState(state);
    return state.devTargets;
  }

  async checkDevTarget(id: string): Promise<DevWatchCheckResult> {
    const target = loadState().devTargets.find((t) => t.id === id);
    return {
      id,
      name: target?.name || "Target Demo",
      kind: target?.kind || "git_repo",
      path: target?.path || ".",
      ok: true,
      branch: "main",
      dirty_files: 0,
      last_commit: "preview",
      output: "Controllo demo eseguito in anteprima browser.",
      checked_at: new Date().toISOString(),
    };
  }

  async upsertWebWatch(watch: WebPageWatch): Promise<WebPageWatch[]> {
    const state = loadState();
    const idx = state.webWatches.findIndex((w) => w.id === watch.id);
    if (idx >= 0) state.webWatches[idx] = watch;
    else state.webWatches.push(watch);
    persistState(state);
    return state.webWatches;
  }

  async deleteWebWatch(id: string): Promise<WebPageWatch[]> {
    const state = loadState();
    state.webWatches = state.webWatches.filter((w) => w.id !== id);
    persistState(state);
    return state.webWatches;
  }

  async checkWebWatch(id: string): Promise<WebPageWatch> {
    const state = loadState();
    const found = state.webWatches.find((w) => w.id === id);
    if (found) {
      found.last_checked_at = new Date().toISOString();
      found.changed = false;
      persistState(state);
      return found;
    }
    return {
      id,
      name: "Watch Demo",
      url: "https://example.com",
      last_hash: "demo",
      last_excerpt: "Anteprima browser.",
      last_checked_at: new Date().toISOString(),
      changed: false,
      last_error: null,
    };
  }

  async upsertFormProfile(profile: FormAutofillProfile): Promise<FormAutofillProfile[]> {
    const state = loadState();
    const idx = state.formProfiles.findIndex((p) => p.id === profile.id);
    if (idx >= 0) state.formProfiles[idx] = profile;
    else state.formProfiles.push(profile);
    persistState(state);
    return state.formProfiles;
  }

  async deleteFormProfile(id: string): Promise<FormAutofillProfile[]> {
    const state = loadState();
    state.formProfiles = state.formProfiles.filter((p) => p.id !== id);
    persistState(state);
    return state.formProfiles;
  }

  async sendNativeNotification(): Promise<boolean> {
    return false;
  }

  async restartServer(): Promise<void> {
    window.location.reload();
  }

  async shutdownServer(): Promise<void> {}

  async getWebBridgeStatus(): Promise<WebBridgeStatus> {
    return {
      supported: false,
      running: false,
      enabled: false,
      lan_enabled: false,
      port: 47821,
      bind_addr: "",
      local_url: "",
      lan_urls: [],
      access_token: "",
      last_error: null,
    };
  }

  isDesktopNative(): boolean {
    return false;
  }

  // ============================================================================
  // 6. AI Locale Offline-First & RAG Documenti Locali (Fase 15)
  // ============================================================================

  async probeLocalAi(url?: string | null): Promise<LocalAiProbeResult> {
    const state = loadState();
    const endpoint = (url || state.settings.local_ai_url || "http://localhost:11434").trim();
    return {
      ok: true,
      endpoint,
      backend_kind: "ollama_preview",
      models: DEMO_PROVIDER_MODELS.local.map((m) => ({
        uid: `local::${m.id}`,
        provider: "local",
        provider_label: PROVIDER_LABELS.local,
        id: m.id,
        label: `${m.label} (Demo)`,
      })),
      embedding_models: ["nomic-embed-text:latest"],
      message: `Anteprima browser connessa a ${endpoint} (2 modelli chat + 1 embedding demo).`,
    };
  }

  async getLocalAiGuide() {
    const state = loadState();
    const probe = await this.probeLocalAi(state.settings.local_ai_url);
    return {
      platform: "desktop",
      is_desktop: true,
      ram_total_gb: 16,
      ram_tier_label: "Desktop 12–16 GB RAM",
      recommended_model: "qwen2.5:7b",
      recommended_label: "Qwen 2.5 7B (Bilanciato Italiano)",
      recommended_embed_model: "nomic-embed-text",
      recommendation_notes: "Equilibrio ottimale tra qualità in italiano, velocità e memoria su PC da 12–16 GB.",
      ollama_binary_installed: true,
      ollama_binary_path: "C:\\Users\\Demo\\AppData\\Local\\Programs\\Ollama\\ollama.exe",
      install_script_path: "integrations/ollama/install.ps1",
      server_running: true,
      endpoint: probe.endpoint,
      backend_kind: probe.backend_kind,
      installed_models: probe.models,
      installed_embedding_models: probe.embedding_models,
      mesh_nodes: [],
      slm_status: await this.getOnDeviceSlmStatus(),
    };
  }

  async installLocalOllama() {
    return {
      ok: true,
      action: "install_ollama",
      message: "Anteprima browser: esegue integrations/ollama/install.ps1 su Windows o install.sh su Linux/macOS.",
    };
  }

  async startLocalOllama() {
    return {
      ok: true,
      action: "start_ollama",
      message: "Anteprima browser: demone Ollama avviato su http://localhost:11434.",
    };
  }

  async pullLocalOllamaModel(model: string) {
    return {
      ok: true,
      action: "pull_model",
      model,
      message: `Anteprima browser: modello ${model} pronto su Ollama.`,
    };
  }

  async getOnDeviceSlmStatus(): Promise<OnDeviceSlmStatus> {
    return {
      supported: true,
      embedded_feature_enabled: false,
      backend: "gguf_on_demand",
      device_ram_gb: 16,
      eligible_for_slm: true,
      active_model_id: null,
      model_ready: false,
      model_path: null,
      status_message: "Dispositivo demo idoneo (16.0 GB RAM): catalogo Q4_K_M on-demand pronto.",
      catalog: [
        {
          id: "llama-3.2-1b-q4",
          name: "Llama 3.2 1B Instruct (Q4_K_M)",
          size_mb: 808,
          min_ram_gb: 5.5,
          file_name: "Llama-3.2-1B-Instruct-Q4_K_M.gguf",
          download_url: "https://huggingface.co/bartowski/Llama-3.2-1B-Instruct-GGUF",
          description: "Modello compatto 1B ideale offline per dispositivi >= 6 GB RAM.",
          downloaded: false,
          local_path: null,
        },
      ],
    };
  }

  async downloadOnDeviceSlmModel(modelId: string) {
    return {
      ok: true,
      action: "download_slm",
      model: modelId,
      message: `Anteprima browser: simulato download SLM ${modelId}.`,
    };
  }

  async deleteOnDeviceSlmModel(modelId: string) {
    return {
      ok: true,
      action: "delete_slm",
      model: modelId,
      message: `Anteprima browser: modello SLM ${modelId} rimosso.`,
    };
  }

  async getRagStatus(): Promise<RagIndexStatus> {
    const state = loadState();
    return {
      total_docs: 2,
      total_chunks: 6,
      total_vectors: state.settings.local_ai_enabled ? 6 : 0,
      allowed_dirs: state.allowedDirs,
      auto_inject: state.settings.rag_auto_inject !== false,
      embedding_model: state.settings.local_ai_enabled ? "nomic-embed-text:latest" : null,
      docs: [
        {
          path: "~/Documenti/Architettura_ATLAS.md",
          name: "Architettura_ATLAS.md",
          ext: "md",
          size_bytes: 4820,
          chunk_count: 3,
          page_count: 1,
          indexed_at: state.lastSavedAt,
        },
        {
          path: "~/Documenti/Note_Operative.pdf",
          name: "Note_Operative.pdf",
          ext: "pdf",
          size_bytes: 19450,
          chunk_count: 3,
          page_count: 3,
          indexed_at: state.lastSavedAt,
        },
      ],
    };
  }

  async indexRagDocuments(): Promise<RagIndexResult> {
    const state = loadState();
    const usedEmb = Boolean(state.settings.local_ai_enabled);
    return {
      ok: true,
      indexed_docs: 2,
      skipped_docs: 0,
      removed_docs: 0,
      total_chunks: 6,
      used_embeddings: usedEmb,
      embedding_model: usedEmb ? "nomic-embed-text:latest" : null,
      message: "Indicizzazione RAG anteprima completata: 2 documenti, 6 chunk.",
    };
  }

  async searchRagDocuments(query: string): Promise<RagSearchResult> {
    const q = query.trim();
    const state = loadState();
    return {
      ok: true,
      query: q,
      hits: q
        ? [
            {
              doc_path: "~/Documenti/Architettura_ATLAS.md",
              doc_name: "Architettura_ATLAS.md",
              page_label: "Sezione 1",
              chunk_index: 0,
              score: 0.91,
              match_kind: state.settings.local_ai_enabled ? "hybrid" : "fts5_tf",
              snippet: `Estratto demo pertinente per "${q}" dai documenti locali indicizzati...`,
              content: `Contenuto completo estratto per la ricerca "${q}" da Architettura_ATLAS.md.`,
            },
          ]
        : [],
      total_indexed_docs: 2,
      used_vectors: Boolean(state.settings.local_ai_enabled),
      message: q ? "Trovato 1 frammento pertinente (anteprima)." : "Inserisci una query di ricerca.",
    };
  }

  async clearRagIndex(): Promise<RagIndexStatus> {
    const state = loadState();
    return {
      total_docs: 0,
      total_chunks: 0,
      total_vectors: 0,
      allowed_dirs: state.allowedDirs,
      auto_inject: state.settings.rag_auto_inject !== false,
      embedding_model: null,
      docs: [],
    };
  }

  // ============================================================================
  // 7. Client MCP Esterni & Tool Discovery (Fase 16)
  // ============================================================================

  async listMcpServers(): Promise<McpServerConfig[]> {
    return [
      {
        id: "mcp-demo-notes",
        name: "Knowledge MCP (Demo)",
        transport: "http_sse",
        endpoint: "http://localhost:8765/mcp",
        command: "",
        args: [],
        enabled: true,
        permission_mode: "ask_write",
        has_token: false,
        discovered_tools: [
          {
            server_id: "mcp-demo-notes",
            server_name: "Knowledge MCP (Demo)",
            name: "read_project_status",
            description: "Legge stato operativo progetto",
            input_schema: {},
            is_write_hint: false,
          },
          {
            server_id: "mcp-demo-notes",
            server_name: "Knowledge MCP (Demo)",
            name: "create_issue_note",
            description: "Crea una nota esterna (richiede conferma)",
            input_schema: {},
            is_write_hint: true,
          },
        ],
        last_sync: new Date().toISOString(),
        last_error: null,
      },
    ];
  }

  async upsertMcpServer(input: McpServerInput): Promise<McpServerConfig[]> {
    const base = await this.listMcpServers();
    const id = input.id || `mcp-${Date.now()}`;
    return [
      ...base.filter((s) => s.id !== id),
      {
        id,
        name: input.name,
        transport: input.transport,
        endpoint: input.endpoint,
        command: input.command,
        args: input.args,
        enabled: input.enabled,
        permission_mode: input.permission_mode,
        has_token: Boolean(input.bearer_token?.trim()),
        discovered_tools: [],
        last_sync: null,
        last_error: null,
      },
    ];
  }

  async deleteMcpServer(): Promise<McpServerConfig[]> {
    return [];
  }

  async syncMcpServerTools(serverId: string): Promise<McpServerConfig> {
    const list = await this.listMcpServers();
    return list.find((s) => s.id === serverId) || list[0];
  }

  async callMcpTool(
    serverId: string,
    toolName: string,
    _argumentsJson: Record<string, unknown>,
    confirmed = false,
  ): Promise<McpToolCallResult> {
    if (toolName.includes("create") && !confirmed) {
      return {
        ok: false,
        server_id: serverId,
        tool_name: toolName,
        requires_confirmation: true,
        content: "",
        error: "Conferma richiesta in anteprima per tool di scrittura.",
      };
    }
    return {
      ok: true,
      server_id: serverId,
      tool_name: toolName,
      requires_confirmation: false,
      content: `Risultato demo dal tool MCP '${toolName}'.`,
      error: null,
    };
  }

  // ============================================================================
  // 8. Standard Aperti & Domotica Real-Time (Fase 18)
  // ============================================================================

  async listOpenAccounts(): Promise<OpenAccountConfig[]> {
    return [
      {
        id: "demo-ical",
        name: "Calendario Open (Nextcloud Demo)",
        kind: "caldav_ics",
        endpoint: "https://cloud.example.org/remote.php/dav/calendars/marco/personal?export",
        smtp_endpoint: "",
        username: "marco",
        enabled: true,
        has_password: true,
        last_sync: new Date().toISOString(),
        last_error: null,
      },
      {
        id: "demo-rss",
        name: "Feed Tech RSS",
        kind: "rss_atom",
        endpoint: "https://tauri.app/rss.xml",
        smtp_endpoint: "",
        username: "",
        enabled: true,
        has_password: false,
        last_sync: new Date().toISOString(),
        last_error: null,
      },
    ];
  }

  async upsertOpenAccount(input: OpenAccountInput): Promise<OpenAccountConfig[]> {
    const base = await this.listOpenAccounts();
    return [
      ...base,
      {
        id: input.id || `open-${Date.now()}`,
        name: input.name,
        kind: input.kind,
        endpoint: input.endpoint,
        smtp_endpoint: input.smtp_endpoint,
        username: input.username,
        enabled: input.enabled,
        has_password: Boolean(input.password?.trim()),
        last_sync: null,
        last_error: null,
      },
    ];
  }

  async deleteOpenAccount(): Promise<OpenAccountConfig[]> {
    return [];
  }

  async syncOpenStandards(): Promise<OpenStandardsOverview> {
    return {
      accounts: await this.listOpenAccounts(),
      events: [
        {
          account_name: "Calendario Open (Nextcloud Demo)",
          uid: "ev-demo-1",
          summary: "Allineamento ATLAS Open Standards",
          start: "2026-12-17T10:00:00",
          end: "2026-12-17T11:00:00",
          location: "Locale",
        },
      ],
      contacts: [
        {
          account_name: "CardDAV Demo",
          full_name: "Elena Verdi",
          email: "elena@example.org",
          phone: "+39 333 112233",
          org: "ATLAS Lab",
        },
      ],
      feed_items: [
        {
          account_name: "Feed Tech RSS",
          title: "Aggiornamento Protocolli Aperti & Local-First",
          link: "https://tauri.app",
          published: "16 Dec 2026",
          summary: "Esempio di articolo letto in anteprima RSS senza tracciamento.",
        },
      ],
      emails: [],
      status_message: "Sincronizzati 1 evento, 1 contatto e 1 feed (anteprima).",
    };
  }

  async sendOpenSmtpEmail(
    _accountId: string,
    to: string,
    _subject: string,
    _body: string,
    confirmed = false,
  ): Promise<OpenSmtpSendResult> {
    if (!confirmed) {
      return {
        ok: false,
        requires_confirmation: true,
        message: `Confermi invio email via SMTP demo a ${to}?`,
      };
    }
    return { ok: true, requires_confirmation: false, message: `Email demo inviata a ${to}.` };
  }

  async getMqttConfig(): Promise<MqttConfig> {
    return {
      enabled: false,
      broker_host: "192.168.1.10",
      broker_port: 1883,
      username: "",
      has_password: false,
      topic_prefix: "atlas/home",
      default_topic: "atlas/home/command",
    };
  }

  async saveMqttConfig(input: MqttConfigInput): Promise<MqttConfig> {
    return {
      enabled: input.enabled,
      broker_host: input.broker_host,
      broker_port: input.broker_port,
      username: input.username,
      has_password: Boolean(input.password?.trim()),
      topic_prefix: input.topic_prefix,
      default_topic: input.default_topic,
    };
  }

  async publishMqttMessage(topic: string): Promise<MqttPublishResult> {
    return { ok: true, topic, message: `Messaggio MQTT demo pubblicato su ${topic}.` };
  }

  async discoverLanDevices(): Promise<LanDiscoveryResult> {
    return {
      ok: true,
      devices: [
        {
          ip: "192.168.1.77",
          name: "Shelly mDNS Demo",
          protocol: "shelly",
          endpoint_url: "http://192.168.1.77",
          detail: "shelly1pm._http._tcp.local",
        },
      ],
      mdns_packets: 2,
      message: "Individuato 1 dispositivo mDNS demo in LAN.",
    };
  }

  async syncHomeAssistantRealtime(): Promise<HaRealtimeSyncResult> {
    return {
      ok: true,
      transport_used: "websocket",
      devices_count: 6,
      message: "Home Assistant WebSocket anteprima attivo (6 entità).",
    };
  }

  async listSmartHomeConnectors(): Promise<SmartHomeConnectorInfo[]> {
    return [
      {
        id: "shelly_cloud",
        name: "Shelly Cloud",
        vendor: "Shelly (Allterco)",
        badge: "API Ufficiale Cloud",
        badge_kind: "official_cloud",
        description: "Relè, luci, dimmer, tapparelle e misuratori energia (W/kWh) via Control API v2.",
        docs_url: "https://control.shelly.cloud",
        setup_steps: ["Accedi a control.shelly.cloud e copia Server URI e Auth Key."],
        free_note: "100% gratuito (1 richiesta/sec).",
        rate_limit_ms: 1100,
        fields: [
          {
            key: "server_uri",
            label: "Server URI Shelly",
            placeholder: "https://shelly-xx-eu.shelly.cloud",
            kind: "url",
            required: true,
            secret: false,
            help: "Host assegnato al tuo account.",
            options: [],
            value: "",
            saved: false,
          },
          {
            key: "auth_key",
            label: "Authorization Cloud Key",
            placeholder: "Auth Key Shelly",
            kind: "password",
            required: true,
            secret: true,
            help: "Salvata cifrata nel Vault locale.",
            options: [],
            value: "",
            saved: false,
          },
        ],
        enabled: false,
        configured: false,
        status: "disconnected",
        last_sync: null,
        last_message: "",
        device_count: 0,
        live_implemented: false,
      },
      {
        id: "lg_thinq",
        name: "LG ThinQ",
        vendor: "LG Electronics",
        badge: "API Ufficiale Cloud",
        badge_kind: "official_cloud",
        description: "Lavatrice, asciugatrice, lavastoviglie, frigorifero e clima con stato ciclo.",
        docs_url: "https://connect-pat.lgthinq.com",
        setup_steps: ["Genera un Personal Access Token su connect-pat.lgthinq.com."],
        free_note: "100% gratuito via ThinQ Connect.",
        rate_limit_ms: 1500,
        fields: [
          {
            key: "pat_token",
            label: "Personal Access Token (PAT)",
            placeholder: "Token LG ThinQ",
            kind: "password",
            required: true,
            secret: true,
            help: "Mostrato una sola volta da LG.",
            options: [],
            value: "",
            saved: false,
          },
          {
            key: "country_code",
            label: "Codice Paese Account",
            placeholder: "IT",
            kind: "select",
            required: true,
            secret: false,
            help: "Regione account LG.",
            options: ["IT", "DE", "FR", "ES", "GB", "US"],
            value: "IT",
            saved: false,
          },
        ],
        enabled: false,
        configured: false,
        status: "disconnected",
        last_sync: null,
        last_message: "",
        device_count: 0,
        live_implemented: false,
      },
    ];
  }

  async configureSmartHomeConnector(
    input: SmartHomeConnectorConfigInput,
  ): Promise<SmartHomeConnectorInfo> {
    const list = await this.listSmartHomeConnectors();
    const base = list.find((c) => c.id === input.connector_id) ?? list[0];
    return {
      ...base,
      enabled: input.enabled,
      configured: true,
      status: input.enabled ? "ready" : "disconnected",
      last_message: "Modalità anteprima browser: configurazione simulata.",
    };
  }

  async syncSmartHomeConnector(connectorId: string): Promise<SmartHomeConnectorSyncResult> {
    return {
      ok: true,
      connector_id: connectorId,
      message: "Modalità anteprima browser: usa app nativa per sincronizzare i connettori.",
      imported_count: 0,
      updated_count: 0,
      devices: [],
      synced_at: new Date().toISOString(),
    };
  }

  async disconnectSmartHomeConnector(connectorId: string): Promise<SmartHomeConnectorInfo> {
    const list = await this.listSmartHomeConnectors();
    const base = list.find((c) => c.id === connectorId) ?? list[0];
    return { ...base, enabled: false, configured: false, status: "disconnected", device_count: 0 };
  }

  // ============================================================================
  // 9. ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19)
  // ============================================================================

  async getMeshInfo(): Promise<MeshPairingInfo> {
    return {
      pairing_pin: "482910",
      qr_payload: "atlas-mesh://pair?url=http%3A%2F%2F192.168.1.10%3A47821&pin=482910&name=ATLAS-Desktop",
      device_name: "ATLAS Preview",
      peers: [
        {
          id: "peer-demo-phone",
          name: "Smartphone Android (Demo)",
          endpoint_url: "http://192.168.1.42:47821",
          has_pin: true,
          last_sync: new Date().toISOString(),
          last_status: "Allineato (anteprima).",
        },
      ],
      last_sync_message: "Canale Mesh P2P LAN cifrato pronto (anteprima).",
    };
  }

  async regenerateMeshPin(): Promise<MeshPairingInfo> {
    const info = await this.getMeshInfo();
    return { ...info, pairing_pin: "739104" };
  }

  async discoverMeshLanCandidates(): Promise<MeshLanDiscoveryCandidate[]> {
    return [];
  }

  async upsertMeshPeer(input: MeshPeerInput): Promise<MeshPeerConfig[]> {
    const base = (await this.getMeshInfo()).peers;
    return [
      ...base,
      {
        id: input.id || `peer-${Date.now()}`,
        name: input.name,
        endpoint_url: input.endpoint_url,
        has_pin: Boolean(input.pairing_pin?.trim()),
        last_sync: null,
        last_status: "Salvato (anteprima).",
      },
    ];
  }

  async deleteMeshPeer(): Promise<MeshPeerConfig[]> {
    return [];
  }

  async syncMeshPeer(peerId: string): Promise<MeshSyncResult> {
    return {
      ok: true,
      peer_id: peerId,
      peer_name: "Smartphone Android (Demo)",
      imported_facts: 1,
      imported_chats: 1,
      message: "Sync Mesh P2P demo completata (+1 appunto, +1 chat).",
    };
  }

  /** Carica i manifest JSON dei plugin utente demo dalla chiave dedicata in `localStorage`. */
  async listUserPlugins(): Promise<UserPluginManifest[]> {
    try {
      const raw = window.localStorage.getItem("atlas_preview_user_plugins_v1");
      if (raw) return JSON.parse(raw) as UserPluginManifest[];
    } catch { }
    return [];
  }

  /** Normalizza lo slug ID e salva/aggiorna un plugin utente demo in `localStorage`. */
  async saveUserPlugin(manifest: UserPluginManifest): Promise<UserPluginManifest[]> {
    const cur = await this.listUserPlugins();
    const id = (manifest.id || manifest.title).toLowerCase().replace(/[^a-z0-9_-]+/g, "-") || `plug-${Date.now()}`;
    const next = [...cur.filter((p) => p.id !== id), { ...manifest, id, source_file: `${id}.json` }];
    try {
      window.localStorage.setItem("atlas_preview_user_plugins_v1", JSON.stringify(next));
    } catch { }
    return next;
  }

  /** Rimuove il plugin utente demo identificato da `id` e aggiorna `localStorage`. */
  async deleteUserPlugin(id: string): Promise<UserPluginManifest[]> {
    const next = (await this.listUserPlugins()).filter((p) => p.id !== id);
    try {
      window.localStorage.setItem("atlas_preview_user_plugins_v1", JSON.stringify(next));
    } catch { }
    return next;
  }
}
