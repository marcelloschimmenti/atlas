/**
 * ATLAS HUD Frontend - Implementazione Trasporto Nativo Amazon Vega OS (Kepler)
 *
 * Ruolo del modulo:
 *   Collega l'interfaccia React 19 al bridge nativo esposto dal TurboModule C++
 *   (`AtlasVegaTurboModule` -> `libatlas_ffi.a`), attivo quando il runtime Amazon
 *   Vega OS inietta `window.__ATLAS_VEGA_BRIDGE__` oppure quando lo User-Agent
 *   identifica l'ambiente `Kepler`/`VegaOS`.
 *
 * Architettura e flusso dati (FFI JSON):
 *   - Tutte le chiamate attraversano il confine JS ↔ C++ ↔ Rust come stringhe JSON
 *     sincrone o `Promise<string>`, poi validate e deserializzate da `resolveBridgeJson<T>()`.
 *   - Se un payload JSON contiene `{ ok: false, error: "..." }`, l'helper converte
 *     l'esito in eccezione JS standard così che la UI possa gestirla uniformemente.
 *   - La chat (`streamChat`) preferisce il metodo opzionale completo `chatJson`,
 *     altrimenti ripiega su `quickAskJson`, simulando la sequenza di eventi
 *     `meta` → `delta` → `done` attesa dallo store frontend.
 *   - L'audio TTS viaggia codificato in Base64 (`synthesizeTtsB64Json`) e viene
 *     riconvertito in `Blob` binario da `decodeBase64ToBytes()`.
 *
 * Vincoli di piattaforma e fallback:
 *   - Molte capacità desktop/mobile (Cloud OAuth, Workspace, Screenshot, File locali,
 *     MQTT, mDNS, SLM GGUF on-device, MCP stdio) non sono esposte sul runtime TV:
 *     i relativi metodi restituiscono stub neutri sicuri o sollevano errori espliciti.
 *   - I metodi opzionali (`?`) di `AtlasVegaBridge` permettono retrocompatibilità con
 *     versioni precedenti del wrapper nativo C++.
 */

import type { AtlasTransport } from "./transport";
import type {
  AgentPlanStep,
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
  FonteWeb,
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
  LocalAiActionResult,
  LocalAiGuide,
  LocalAiProbeResult,
  LocalFileReadResult,
  LocalFileSearchResult,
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
  MessagingContact,
  MessagingState,
  MqttConfig,
  MqttConfigInput,
  MqttPublishResult,
  NetworkMonitorConfig,
  NetworkSecuritySnapshot,
  NotifichePayload,
  NotificationFilterConfig,
  OnDeviceSlmStatus,
  OpenAccountConfig,
  OpenSmtpSendResult,
  OpenStandardsOverview,
  PcMaintenanceReport,
  PendingAction,
  ProactiveEvaluateResponse,
  ProactivePreferences,
  ProactiveState,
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
  WebPageWatch,
  WorkspaceActionResult,
  WorkspaceOverview,
} from "./types";

// ============================================================================
// 1. Contratto Bridge C++ / TurboModule Vega OS & Helper
// ============================================================================

/**
 * Contratto FFI esposto dal TurboModule C++ di Amazon Vega OS su `window.__ATLAS_VEGA_BRIDGE__`.
 * I metodi accettano e restituiscono stringhe JSON (sincrone o Promise) serializzate da `libatlas_ffi.a`.
 * I metodi marcati `?` sono estensioni introdotte progressivamente e gestite con fallback lato TypeScript.
 */
export interface AtlasVegaBridge {
  /** Legge le impostazioni complete; se `forceRefresh` è `true` invalida la cache nativa. */
  getSettingsJson(forceRefresh: boolean): string | Promise<string>;
  /** Salva una patch JSON parziale nelle impostazioni persistenti. */
  saveSettingsJson(patchJson: string): string | Promise<string>;
  /** Aggiorna il catalogo dei modelli AI disponibili sul nodo Vega/Cloud. */
  syncModelsJson(forceRefresh: boolean): string | Promise<string>;
  /** Esegue una domanda rapida legacy priva di contesto meteo e step agentici. */
  quickAskJson(prompt: string): string | Promise<string>;
  /** Recupera meteo corrente e previsioni dato il parametro città/coordinate. */
  getWeatherJson(params: string): string | Promise<string>;
  /** Restituisce l'intero payload memoria (fatti, conversazione, chat salvate). */
  getMemoryJson(): string | Promise<string>;
  /** Inserisce un nuovo appunto testuale nella memoria locale. */
  addMemoryJson(testo: string): string | Promise<string>;
  /** Elimina un appunto identificato dal suo ID numerico. */
  deleteMemoryJson(fattoId: number): string | Promise<string>;
  /** Restituisce la telemetria hardware semplificata del dispositivo TV. */
  getStatsJson(): string | Promise<string>;
  /** Restituisce gli avvisi/notifiche registrati dal core nativo. */
  getNotificationsJson(): string | Promise<string>;
  /** Sintetizza il testo restituendo audio codificato in Base64 nel JSON. */
  synthesizeTtsB64Json(text: string, voiceOpt?: string): string | Promise<string>;
  /** (Opzionale) Elenca le conversazioni archiviate. */
  getSavedChatsJson?(): string | Promise<string>;
  /** (Opzionale) Archivia la conversazione corrente e ne crea una nuova. */
  newChatJson?(): string | Promise<string>;
  /** (Opzionale) Apre una chat salvata per ID. */
  openSavedChatJson?(chatId: string): string | Promise<string>;
  /** (Opzionale) Elimina una chat salvata per ID. */
  deleteSavedChatJson?(chatId: string): string | Promise<string>;
  /** (Opzionale) Svuota la cronologia della chat attiva. */
  clearChat?(): void | Promise<void>;
  /** (Opzionale) Tronca la chat mantenendo `keepCount` messaggi. */
  truncateChat?(keepCount: number): void | Promise<void>;
  /** (Opzionale) Crea un fork dei primi `keepCount` messaggi. */
  forkChat?(keepCount: number): void | Promise<void>;
  /** (Opzionale) Suggerisce località geografiche per il meteo. */
  suggestCitiesJson?(query: string): string | Promise<string>;
  /** (Opzionale) Elenca le voci TTS supportate dal core FFI. */
  getVoicesJson?(): string | Promise<string>;
  /** (Opzionale) Seleziona la voce TTS attiva. */
  selectVoiceJson?(voiceId: string): string | Promise<string>;
  /** (Opzionale) Svuota le notifiche memorizzate. */
  clearNotificationsJson?(): string | Promise<string>;
  /** (Opzionale) Pipeline chat completa con contesto meteo, fonti, pending action e step agentici. */
  chatJson?(message: string, weatherJson?: string): string | Promise<string>;
  /** (Opzionale) Verifica raggiungibilità di un nodo Ollama remoto in LAN. */
  probeLocalAiJson?(url?: string): string | Promise<string>;
  /** (Opzionale) Restituisce la guida hardware/AI locale generata dal core Rust. */
  getLocalAiGuideJson?(): string | Promise<string>;
  /** (Opzionale) Restituisce informazioni di pairing ATLAS Mesh P2P LAN. */
  getMeshInfoJson?(primaryUrl?: string): string | Promise<string>;
  /** (Opzionale) Rigenera il PIN di pairing Mesh LAN. */
  regenerateMeshPinJson?(): string | Promise<string>;
  /** (Opzionale) Scansiona la LAN per candidati ATLAS Mesh o Ollama. */
  discoverMeshLanJson?(): string | Promise<string>;
  /** (Opzionale) Salva o aggiorna un peer Mesh P2P. */
  upsertMeshPeerJson?(inputJson: string): string | Promise<string>;
  /** (Opzionale) Rimuove un peer Mesh per ID. */
  deleteMeshPeerJson?(peerId: string): string | Promise<string>;
  /** (Opzionale) Sincronizza fatti e chat con il peer Mesh specificato. */
  syncMeshPeerJson?(peerId: string): string | Promise<string>;
  /** (Opzionale) Carica lo stato corrente del motore proattivo. */
  getProactiveStateJson?(): string | Promise<string>;
  /** (Opzionale) Salva le preferenze del motore proattivo. */
  saveProactivePrefsJson?(prefsJson: string): string | Promise<string>;
  /** (Opzionale) Esegue valutazione trigger proattivi / briefing mattutino. */
  evaluateProactiveJson?(weatherJson?: string, forceBriefing?: boolean): string | Promise<string>;
  /** (Opzionale) Archivia un avviso proattivo. */
  dismissProactiveAlertJson?(alertId: string): string | Promise<string>;
  /** (Opzionale) Azzera le statistiche abitudini proattive. */
  resetProactiveHabitsJson?(): string | Promise<string>;
}

declare global {
  interface Window {
    /** Riferimento al bridge nativo C++ iniettato da Amazon Vega OS. */
    __ATLAS_VEGA_BRIDGE__?: AtlasVegaBridge;
  }
}

/**
 * Verifica se l'app è in esecuzione all'interno del runtime Amazon Vega OS (Kepler).
 * Controlla prima l'oggetto iniettato `__ATLAS_VEGA_BRIDGE__` e in fallback lo User-Agent.
 */
export function isVegaRuntime(): boolean {
  if (typeof window !== "undefined" && window.__ATLAS_VEGA_BRIDGE__) {
    return true;
  }
  if (typeof navigator !== "undefined") {
    return /\b(Kepler|VegaOS)\b/i.test(navigator.userAgent || "");
  }
  return false;
}

/**
 * Attende e deserializza una risposta JSON proveniente dal bridge C++ Vega OS.
 * Se l'oggetto JSON contiene esplicitamente `ok === false` e una stringa `error`,
 * solleva un `Error` JavaScript per uniformare la gestione errori agli altri trasporti.
 */
async function resolveBridgeJson<T>(res: string | Promise<string>): Promise<T> {
  const raw = await res;
  const parsed = JSON.parse(raw) as T & { ok?: boolean; error?: string };
  if (parsed && typeof parsed === "object" && parsed.ok === false && typeof parsed.error === "string") {
    throw new Error(parsed.error);
  }
  return parsed;
}

/**
 * Decodifica una stringa audio Base64 in un array di byte `Uint8Array<ArrayBuffer>`
 * utilizzabile direttamente dal costruttore `new Blob([bytes], { type })`.
 * Alloca un `ArrayBuffer` esplicito per compatibilità con TypeScript strict / WebView TV.
 */
function decodeBase64ToBytes(b64: string): Uint8Array<ArrayBuffer> {
  const bin = atob(b64);
  const buffer = new ArrayBuffer(bin.length);
  const bytes = new Uint8Array(buffer);
  for (let i = 0; i < bin.length; i += 1) {
    bytes[i] = bin.charCodeAt(i);
  }
  return bytes;
}

// ============================================================================
// 2. Implementazione VegaTransport
// ============================================================================

/**
 * Implementazione di `AtlasTransport` dedicata ad Amazon Vega OS / Fire TV.
 * Traduce ogni operazione del contratto frontend in chiamate FFI JSON verso
 * `AtlasVegaBridge`, fornendo risposte degradate sicure per le funzionalità non TV.
 */
export class VegaTransport implements AtlasTransport {
  /** Getter difensivo: fallisce in modo chiaro se il bridge nativo non è ancora stato iniettato. */
  private get bridge(): AtlasVegaBridge {
    const b = typeof window !== "undefined" ? window.__ATLAS_VEGA_BRIDGE__ : undefined;
    if (!b) {
      throw new Error("Bridge nativo Amazon Vega OS (__ATLAS_VEGA_BRIDGE__) non disponibile.");
    }
    return b;
  }

  /** Un dispositivo Vega OS / Fire TV non è mai un ambiente Desktop nativo. */
  isDesktopNative(): boolean {
    return false;
  }

  async getSettings(forceRefresh = false): Promise<ImpostazioniComplete> {
    return resolveBridgeJson<ImpostazioniComplete>(this.bridge.getSettingsJson(forceRefresh));
  }

  async saveSettings(patch: Record<string, unknown>): Promise<ImpostazioniComplete> {
    return resolveBridgeJson<ImpostazioniComplete>(
      this.bridge.saveSettingsJson(JSON.stringify(patch)),
    );
  }

  async syncModels(forceRefresh = false): Promise<CatalogoModelliAi> {
    return resolveBridgeJson<CatalogoModelliAi>(this.bridge.syncModelsJson(forceRefresh));
  }

  /**
   * Esegue una richiesta di chat tramite il bridge FFI Vega OS.
   *
   * Strategia di compatibilità:
   *   - Se il TurboModule espone `chatJson`, inoltra anche il contesto meteo JSON
   *     e propaga fonti web, `pending_action`, `agent_steps`, tier AI e prompt SLM.
   *   - Altrimenti ricade sul metodo base `quickAskJson`.
   *   - Poiché il bridge FFI corrente è sincrono/one-shot (non SSE), la sequenza di eventi
   *     `meta` → `delta` → `done` viene sintetizzata al completamento della chiamata.
   */
  async streamChat(
    message: string,
    weatherContext: WeatherData | null,
    onEvent: (evt: StreamEvent) => void,
  ): Promise<void> {
    // Percorso completo con contesto meteo e metadati agentici/tier AI.
    if (this.bridge.chatJson) {
      const weatherPayload = weatherContext ? JSON.stringify(weatherContext) : undefined;
      const res = await resolveBridgeJson<{
        ok: boolean;
        risposta: string;
        fonti?: FonteWeb[];
        azione?: string | null;
        pending_action?: PendingAction | null;
        agent_steps?: AgentPlanStep[];
        nome_utente?: string;
        fallback_stage?: string;
        slm_prompt?: string;
        ai_stage?: string;
        ai_provider_label?: string;
      }>(this.bridge.chatJson(message, weatherPayload));

      if ((res.fonti && res.fonti.length > 0) || (res.agent_steps && res.agent_steps.length > 0)) {
        onEvent({ type: "meta", fonti: res.fonti, agent_steps: res.agent_steps });
      }
      if (res.risposta) {
        onEvent({ type: "delta", text: res.risposta });
      }
      onEvent({
        type: "done",
        risposta: res.risposta,
        fonti: res.fonti || [],
        azione: res.azione ?? null,
        pending_action: res.pending_action ?? null,
        agent_steps: res.agent_steps,
        nome_utente: res.nome_utente,
        fallback_stage: res.fallback_stage,
        slm_prompt: res.slm_prompt,
        ai_stage: res.ai_stage,
        ai_provider_label: res.ai_provider_label,
      });
      return;
    }

    // Fallback legacy: usa `quickAskJson` se il wrapper nativo non implementa ancora `chatJson`.
    const res = await resolveBridgeJson<{
      ok: boolean;
      risposta: string;
      fonti?: FonteWeb[];
      azione?: string | null;
      nome_utente?: string;
    }>(this.bridge.quickAskJson(message));

    if (res.fonti && res.fonti.length > 0) {
      onEvent({ type: "meta", fonti: res.fonti });
    }
    if (res.risposta) {
      onEvent({ type: "delta", text: res.risposta });
    }
    onEvent({
      type: "done",
      risposta: res.risposta,
      fonti: res.fonti || [],
      azione: res.azione ?? null,
      nome_utente: res.nome_utente,
    });
  }

  async clearChat(): Promise<void> {
    await this.bridge.clearChat?.();
  }

  async truncateChat(keepCount: number): Promise<void> {
    await this.bridge.truncateChat?.(keepCount);
  }

  async forkChat(keepCount: number): Promise<void> {
    await this.bridge.forkChat?.(keepCount);
  }

  async getSavedChats(): Promise<{ chats: ChatSalvataMeta[]; active_id?: string | null }> {
    if (!this.bridge.getSavedChatsJson) {
      return { chats: [], active_id: null };
    }
    return resolveBridgeJson(this.bridge.getSavedChatsJson());
  }

  async saveCurrentChat(): Promise<boolean> {
    return false;
  }

  async newChat(): Promise<{ ok: boolean; salvata?: ChatSalvataMeta | null }> {
    if (!this.bridge.newChatJson) {
      return { ok: true, salvata: null };
    }
    return resolveBridgeJson(this.bridge.newChatJson());
  }

  async openSavedChat(chatId: string): Promise<{ ok: boolean; chat?: ChatSalvataMeta }> {
    if (!this.bridge.openSavedChatJson) {
      return { ok: false };
    }
    return resolveBridgeJson(this.bridge.openSavedChatJson(chatId));
  }

  async deleteSavedChat(chatId: string): Promise<{ eliminata: boolean }> {
    if (!this.bridge.deleteSavedChatJson) {
      return { eliminata: false };
    }
    return resolveBridgeJson(this.bridge.deleteSavedChatJson(chatId));
  }

  async getMemory(): Promise<MemoriaPayload> {
    return resolveBridgeJson<MemoriaPayload>(this.bridge.getMemoryJson());
  }

  async addMemory(testo: string): Promise<FattoMemoria> {
    return resolveBridgeJson<FattoMemoria>(this.bridge.addMemoryJson(testo));
  }

  async deleteMemory(fattoId: number): Promise<void> {
    await resolveBridgeJson(this.bridge.deleteMemoryJson(fattoId));
  }

  /**
   * Ricostruisce lo stato dello storage locale a partire dai contatori di `getMemory()`
   * poiché il bridge Vega attuale non espone ancora un endpoint FTS5/diagnostica dedicato.
   */
  async getStorageStatus(): Promise<StorageStatus> {
    const mem = await this.getMemory();
    return {
      engine: "SQLite (WAL + FTS5)",
      db_file: "atlas.db",
      vault_backend: "Vault locale cifrato AES-256-GCM",
      encrypted_vault: true,
      migrated_from_json: false,
      facts_count: mem.fatti.length,
      saved_chats_count: mem.chat_salvate?.length ?? 0,
      protected_keys_count: 0,
      schema_version: 1,
    };
  }

  /**
   * Fallback di ricerca locale sulle annotazioni: filtra client-side in memoria
   * in modo case-insensitive rispettando il limite massimo `limit`.
   */
  async searchMemory(query: string, limit = 20): Promise<MemorySearchResult> {
    const q = query.trim().toLowerCase();
    if (!q) return { query, hits: [] };
    const mem = await this.getMemory();
    const hits = mem.fatti
      .filter((f) => f.testo.toLowerCase().includes(q))
      .slice(0, limit)
      .map((f) => ({
        kind: "fact",
        id: String(f.id),
        title: "Annotazione",
        snippet: f.testo.slice(0, 140),
        date: f.data,
      }));
    return { query, hits };
  }

  async exportBackup(): Promise<BackupExportResponse> {
    throw new Error("Esportazione backup non disponibile su Amazon Vega OS.");
  }

  async importBackup(): Promise<BackupImportResponse> {
    throw new Error("Ripristino backup non disponibile su Amazon Vega OS.");
  }

  async getCloudSyncStatus(): Promise<CloudSyncStatus> {
    return {
      provider: "google_drive",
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
      auth_error: "",
      last_sync_at: "",
      last_sync_summary: "",
      has_saved_passphrase: false,
      saved_include_keys: false,
    };
  }

  async configureGoogleOAuth(): Promise<CloudSyncStatus> {
    throw new Error("Cloud Sync non disponibile su Amazon Vega OS.");
  }

  async configureCloudOAuth(): Promise<CloudSyncStatus> {
    throw new Error("Cloud Sync non disponibile su Amazon Vega OS.");
  }

  async startGoogleAuth(): Promise<GoogleAuthStartResponse> {
    throw new Error("Cloud Sync non disponibile su Amazon Vega OS.");
  }

  async startCloudAuth(): Promise<GoogleAuthStartResponse> {
    throw new Error("Cloud Sync non disponibile su Amazon Vega OS.");
  }

  async cancelGoogleAuth(): Promise<boolean> {
    return false;
  }

  async cancelCloudAuth(): Promise<boolean> {
    return false;
  }

  async disconnectGoogle(): Promise<CloudSyncStatus> {
    return this.getCloudSyncStatus();
  }

  async disconnectCloud(): Promise<CloudSyncStatus> {
    return this.getCloudSyncStatus();
  }

  async syncGoogleDrive(): Promise<CloudSyncActionResponse> {
    throw new Error("Cloud Sync non disponibile su Amazon Vega OS.");
  }

  async syncCloud(): Promise<CloudSyncActionResponse> {
    throw new Error("Cloud Sync non disponibile su Amazon Vega OS.");
  }

  async saveCloudPassphrase(): Promise<CloudSyncStatus> {
    throw new Error("Cloud Sync non disponibile su Amazon Vega OS.");
  }

  async setCloudIncludeKeys(): Promise<CloudSyncStatus> {
    throw new Error("Cloud Sync non disponibile su Amazon Vega OS.");
  }

  async getContinuityState(): Promise<ContinuityState> {
    return {
      device_id: "vega-os",
      device_kind: "fire_tv",
      device_label: "Amazon Vega OS / Fire TV",
      session_id: "",
      session_updated_at: "",
      auto_sync_enabled: false,
      auto_sync_provider: "auto",
      auto_sync_ready: false,
      last_auto_sync_at: "",
      last_auto_sync_error: "",
      pending_handoff: null,
    };
  }

  async configureAutoSync(
    _enabled?: boolean,
    _provider?: string | null,
    _options?: Record<string, unknown>,
  ): Promise<ContinuityState> {
    return this.getContinuityState();
  }

  async runAutoSync(): Promise<AutoSyncResponse> {
    return {
      ok: true,
      skipped: true,
      reason: "Auto-sync non disponibile su Amazon Vega OS.",
      providers_synced: [],
      facts_imported: 0,
      chats_imported: 0,
      keys_imported: 0,
      handoff_detected: false,
      continuity: await this.getContinuityState(),
    };
  }

  async acceptSessionHandoff(): Promise<HandoffActionResponse> {
    throw new Error("Handoff non disponibile su Amazon Vega OS.");
  }

  async dismissSessionHandoff(): Promise<ContinuityState> {
    return this.getContinuityState();
  }

  async getWorkspaceOverview(): Promise<WorkspaceOverview> {
    return {
      connected: false,
      google_email: "",
      microsoft_connected: false,
      microsoft_email: "",
      gmail_available: false,
      calendar_events: [],
      tasks: [],
      recent_emails: [],
      calendar_error: null,
      tasks_error: null,
      gmail_error: null,
    };
  }

  async executeWorkspaceAction(_action: PendingAction): Promise<WorkspaceActionResult> {
    throw new Error("Google Workspace non disponibile su Amazon Vega OS.");
  }

  async searchCloudDocuments(query = ""): Promise<CloudDocumentSearchResult> {
    return {
      query,
      total: 0,
      documents: [],
      google_error: null,
      microsoft_error: null,
    };
  }

  async readCloudDocument(_provider: string, fileId: string): Promise<CloudDocumentReadResult> {
    throw new Error(`Documenti cloud non supportati su Amazon Vega OS (${fileId}).`);
  }

  async getStats(): Promise<SystemStats> {
    return resolveBridgeJson<SystemStats>(this.bridge.getStatsJson());
  }

  async getDeviceProfile(_forceRefresh = false): Promise<DeviceProfile> {
    return {
      device_kind: "fire_tv",
      device_label: "Amazon Vega OS / Fire TV",
      os_name: "Vega OS",
      os_version: "Kepler",
      arch: "aarch64",
      host_name: "FireTV",
      manufacturer: "Amazon",
      cpu_brand: "ARM64",
      cpu_cores: typeof navigator !== "undefined" ? Math.max(1, navigator.hardwareConcurrency || 4) : 4,
      ram_total_gb: 0,
      ram_available_gb: 0,
      disk_total_gb: 0,
      disk_free_gb: 0,
      installed_apps_count: 0,
      installed_apps: [],
      runtime: "vega-os",
    };
  }

  async syncDeviceContext(override: DeviceContextOverride): Promise<DeviceProfile> {
    const base = await this.getDeviceProfile(false);
    const apps = override.installed_apps || base.installed_apps;
    return {
      ...base,
      ...override,
      installed_apps: apps,
      installed_apps_count: apps.length,
    };
  }

  async launchApp(query: string): Promise<LaunchAppResponse> {
    return {
      ok: false,
      app_name: query,
      message: "Avvio diretto applicazioni non ancora esposto dal runtime Vega OS.",
      delegated_to_client: false,
    };
  }

  async getDeviceControlState(): Promise<DeviceControlState> {
    return {
      capabilities: {
        media: false,
        brightness: false,
        power: false,
        screenshot: false,
        files: false,
      },
      brightness_percent: null,
      allowed_dirs: [],
      screenshots_dir: "",
      platform: "vega-os",
    };
  }

  async runMediaControl(action: string): Promise<DeviceControlResult> {
    return { ok: false, action, message: "Controllo multimediale non disponibile su Vega OS." };
  }

  async setScreenBrightness(): Promise<DeviceControlResult> {
    return { ok: false, action: "brightness", message: "Luminosità non regolabile su Vega OS." };
  }

  async runPowerAction(action: "lock" | "sleep"): Promise<DeviceControlResult> {
    return { ok: false, action, message: "Alimentazione non controllabile da Vega OS." };
  }

  async captureScreenshot(): Promise<ScreenshotResult> {
    throw new Error("Screenshot non supportato su Amazon Vega OS.");
  }

  async saveAllowedFileDirs(): Promise<string[]> {
    return [];
  }

  async searchLocalFiles(query = ""): Promise<LocalFileSearchResult> {
    return { query, total: 0, files: [], allowed_dirs: [] };
  }

  async readLocalFile(path: string): Promise<LocalFileReadResult> {
    throw new Error(`Lettura file non supportata su Amazon Vega OS (${path}).`);
  }

  async getWeather(params = ""): Promise<WeatherData> {
    return resolveBridgeJson<WeatherData>(this.bridge.getWeatherJson(params));
  }

  async suggestCities(query: string): Promise<WeatherSuggestion[]> {
    if (!this.bridge.suggestCitiesJson) return [];
    return resolveBridgeJson<WeatherSuggestion[]>(this.bridge.suggestCitiesJson(query));
  }

  async getVoices(): Promise<VoicesPayload> {
    if (!this.bridge.getVoicesJson) {
      return {
        current: "Kore",
        voices: [{ id: "Kore", label: "Kore — Donna (Chiara ed elegante, Gemini TTS)" }],
      };
    }
    return resolveBridgeJson<VoicesPayload>(this.bridge.getVoicesJson());
  }

  async selectVoice(voiceId: string): Promise<{ ok: boolean; current: string }> {
    if (!this.bridge.selectVoiceJson) {
      await this.saveSettings({ voce: voiceId });
      return { ok: true, current: voiceId };
    }
    return resolveBridgeJson(this.bridge.selectVoiceJson(voiceId));
  }

  /**
   * Richiede la sintesi audio in Base64 via FFI (`synthesizeTtsB64Json`) e la
   * riconverte in un `Blob` binario riproducibile dall'elemento HTML `<audio>`.
   */
  async synthesizeTts(text: string, voiceId: string | null = null): Promise<Blob> {
    const res = await resolveBridgeJson<{ ok: boolean; mimetype?: string; audio_b64: string }>(
      this.bridge.synthesizeTtsB64Json(text, voiceId || ""),
    );
    const bytes = decodeBase64ToBytes(res.audio_b64);
    return new Blob([bytes], { type: res.mimetype || "audio/wav" });
  }

  async getNotifications(): Promise<NotifichePayload> {
    return resolveBridgeJson<NotifichePayload>(this.bridge.getNotificationsJson());
  }

  async clearNotifications(): Promise<NotifichePayload> {
    if (this.bridge.clearNotificationsJson) {
      return resolveBridgeJson<NotifichePayload>(this.bridge.clearNotificationsJson());
    }
    return { items: [], counts: { error: 0, warning: 0, total: 0 }, level: "ok" };
  }

  async getProactiveState(): Promise<ProactiveState> {
    if (this.bridge.getProactiveStateJson) {
      return resolveBridgeJson<ProactiveState>(this.bridge.getProactiveStateJson());
    }
    return {
      prefs: {
        enabled: false,
        native_notifications: false,
        morning_briefing_enabled: false,
        morning_briefing_hour: 8,
        calendar_weather_alerts: true,
        calendar_lead_minutes: 45,
        quiet_hours_start: 22,
        quiet_hours_end: 7,
        battery_alerts: false,
      },
      habits: {
        total_interactions: 0,
        peak_hour: null,
        typical_active_window: "Non attivo su runtime TV",
        top_topics: [],
        favorite_cities: [],
        last_interaction_at: "",
      },
      alerts: [],
      briefing: null,
      quiet_hours_active: false,
      last_evaluated_at: "",
    };
  }

  async saveProactivePrefs(prefs: ProactivePreferences): Promise<ProactiveState> {
    if (this.bridge.saveProactivePrefsJson) {
      return resolveBridgeJson<ProactiveState>(
        this.bridge.saveProactivePrefsJson(JSON.stringify(prefs)),
      );
    }
    return this.getProactiveState();
  }

  async evaluateProactive(
    forceBriefing = false,
    weatherContext: WeatherData | null = null,
  ): Promise<ProactiveEvaluateResponse> {
    if (this.bridge.evaluateProactiveJson) {
      const weatherPayload = weatherContext ? JSON.stringify(weatherContext) : undefined;
      return resolveBridgeJson<ProactiveEvaluateResponse>(
        this.bridge.evaluateProactiveJson(weatherPayload, forceBriefing),
      );
    }
    return { state: await this.getProactiveState(), new_alerts: [] };
  }

  async dismissProactiveAlert(alertId: string): Promise<ProactiveState> {
    if (this.bridge.dismissProactiveAlertJson) {
      return resolveBridgeJson<ProactiveState>(this.bridge.dismissProactiveAlertJson(alertId));
    }
    return this.getProactiveState();
  }

  async resetProactiveHabits(): Promise<ProactiveState> {
    if (this.bridge.resetProactiveHabitsJson) {
      return resolveBridgeJson<ProactiveState>(this.bridge.resetProactiveHabitsJson());
    }
    return this.getProactiveState();
  }

  async getSmartHomeState(): Promise<SmartHomeState> {
    return {
      config: {
        enabled: false,
        ha_url: "",
        ha_token_saved: false,
        hue_bridge_ip: "",
        hue_key_saved: false,
        require_confirm_critical: true,
        auto_refresh_sec: 15,
        power_limit_watts: 3000,
        energy_price_eur_kwh: 0.25,
        device_temp_warn_c: 75,
      },
      devices: [],
      scenes: [],
      rooms: [],
      ha_connected: false,
      ha_error: "Domotica completa disponibile su Desktop, Mobile e Web.",
      last_sync: null,
    };
  }

  async saveSmartHomeConfig(patch: SmartHomeConfigPatch): Promise<SmartHomeConfig> {
    return {
      enabled: Boolean(patch.enabled),
      ha_url: patch.ha_url || "",
      ha_token_saved: false,
      hue_bridge_ip: patch.hue_bridge_ip || "",
      hue_key_saved: false,
      require_confirm_critical: patch.require_confirm_critical ?? true,
      auto_refresh_sec: patch.auto_refresh_sec ?? 15,
      power_limit_watts: patch.power_limit_watts ?? 3000,
      energy_price_eur_kwh: patch.energy_price_eur_kwh ?? 0.25,
      device_temp_warn_c: patch.device_temp_warn_c ?? 75,
    };
  }

  async pairHueBridge(): Promise<SmartHomeConfig> {
    throw new Error("Pairing Hue disponibile su Desktop, Mobile e Web.");
  }

  async exchangeHaOAuthCode(): Promise<SmartHomeConfig> {
    throw new Error("Login OAuth Home Assistant disponibile su Desktop, Mobile e Web.");
  }

  async saveMatterEntry(): Promise<MatterCommissionEntry> {
    throw new Error("Matter Multi-Admin disponibile su Desktop, Mobile e Web.");
  }

  async listMatterEntries(): Promise<MatterCommissionEntry[]> {
    return [];
  }

  async removeMatterEntry(): Promise<boolean> {
    return false;
  }

  async openRouterStartOAuth(): Promise<OpenRouterAuthStart> {
    throw new Error("Login OAuth OpenRouter disponibile su Desktop, Mobile e Web.");
  }

  async openRouterFinishOAuth(): Promise<OpenRouterStatus> {
    throw new Error("Login OAuth OpenRouter disponibile su Desktop, Mobile e Web.");
  }

  async openRouterStatus(): Promise<OpenRouterStatus> {
    return { connected: false, key_masked: "" };
  }

  async openRouterDisconnect(): Promise<OpenRouterStatus> {
    return { connected: false, key_masked: "" };
  }

  async getPushConfig(): Promise<PushNotifyConfig> {
    return { enabled: false, provider: "ntfy", server_url: "https://ntfy.sh", topic: "", token_saved: false };
  }

  async savePushConfig(input: PushNotifyConfigInput): Promise<PushNotifyConfig> {
    return { enabled: input.enabled, provider: input.provider, server_url: input.server_url, topic: input.topic, token_saved: Boolean(input.token) };
  }

  async testPushNotification(): Promise<boolean> {
    return false;
  }

  async getWebDavConfig(): Promise<WebDavConfig> {
    return { enabled: false, base_url: "", remote_path: "atlas/atlas_backup.atlasbak", username: "", password_saved: false };
  }

  async saveWebDavConfig(input: WebDavConfigInput): Promise<WebDavConfig> {
    return { enabled: input.enabled, base_url: input.base_url, remote_path: input.remote_path, username: input.username, password_saved: Boolean(input.password) };
  }

  async uploadBackupWebDav(): Promise<boolean> {
    throw new Error("Backup WebDAV disponibile su Desktop, Mobile e Web.");
  }

  async restoreBackupWebDav(): Promise<BackupImportResponse> {
    throw new Error("Ripristino WebDAV disponibile su Desktop, Mobile e Web.");
  }

  async getSearxngUrl(): Promise<string> {
    return "";
  }

  async saveSearxngUrl(url: string): Promise<string> {
    return url.trim();
  }

  async inspectObsidianVault(): Promise<[boolean, ObsidianNoteEntry[]]> {
    return [false, []];
  }

  async getObsidianVaultPath(): Promise<string> {
    return "";
  }

  async saveObsidianVaultPath(): Promise<void> {
    // Non persistito sul runtime TV Vega OS.
  }

  async getEnergyLanEndpoints(): Promise<EnergyLanEndpoints> {
    return { fronius_url: "", shelly_3em_url: "" };
  }

  async saveEnergyLanEndpoints(input: EnergyLanEndpoints): Promise<EnergyLanEndpoints> {
    return input;
  }

  async getCommuteCoords(): Promise<CommuteCoords> {
    return { home_lat: 41.9028, home_lon: 12.4964, work_lat: 41.8902, work_lon: 12.4922 };
  }

  async saveCommuteCoords(coords: CommuteCoords): Promise<CommuteCoords> {
    return coords;
  }

  async getTailscaleStatus(): Promise<TailscaleStatusSummary> {
    return { installed: false, backend_state: "NotSupportedOnVega", peers: [] };
  }

  async getExtraAiKeysStatus(): Promise<Record<string, boolean>> {
    return {};
  }

  async saveExtraAiKey(): Promise<boolean> {
    return false;
  }

  async estimateTravelTime(): Promise<TravelEstimate> {
    throw new Error("OSRM disponibile su Desktop, Mobile e Web.");
  }

  async probeSolarFronius(): Promise<SolarPowerFlow> {
    throw new Error("Probe Fronius disponibile su Desktop, Mobile e Web.");
  }

  async probeShelly3em(): Promise<ThreePhaseMeterReading> {
    throw new Error("Probe Shelly 3EM disponibile su Desktop, Mobile e Web.");
  }

  async listPaperlessDocs(): Promise<PaperlessDocSummary[]> {
    return [];
  }

  async controlKodiLan(): Promise<boolean> {
    return false;
  }

  async listJellyfinSessions(): Promise<JellyfinSessionSummary[]> {
    return [];
  }

  async upsertSmartHomeDevice(device: SmartHomeDevice): Promise<SmartHomeDevice> {
    return device;
  }

  async removeSmartHomeDevice(): Promise<boolean> {
    return false;
  }

  async upsertSmartHomeScene(scene: SmartHomeScene): Promise<SmartHomeScene> {
    return scene;
  }

  async removeSmartHomeScene(): Promise<boolean> {
    return false;
  }

  async runSmartHomeCommand(): Promise<SmartHomeCommandResult> {
    return {
      ok: false,
      message: "Controllo domotica non attivo su runtime TV.",
      device: null,
      executed_steps: 0,
    };
  }

  async runSmartHomeScene(): Promise<SmartHomeCommandResult> {
    return {
      ok: false,
      message: "Controllo domotica non attivo su runtime TV.",
      device: null,
      executed_steps: 0,
    };
  }

  async analyzeImage(
    _imageB64: string,
    mimeType: string,
    mode: VisionAnalysisMode = "general",
  ): Promise<ImageAnalysisResult> {
    return {
      ok: false,
      mode,
      mime_type: mimeType,
      analysis: "",
      saved_as_note: false,
      note_id: null,
      screenshot_preview: null,
      message: "Analisi immagini e fotocamera non disponibile su runtime TV.",
    };
  }

  async analyzeScreenContext(mode: VisionAnalysisMode = "error_debug"): Promise<ImageAnalysisResult> {
    return {
      ok: false,
      mode,
      mime_type: "image/png",
      analysis: "",
      saved_as_note: false,
      note_id: null,
      screenshot_preview: null,
      message: "Analisi schermo non disponibile su runtime TV.",
    };
  }

  async readClipboard(): Promise<ClipboardTextResult> {
    return {
      ok: false,
      supported: false,
      text: "",
      chars: 0,
      message: "Clipboard di sistema non disponibile su runtime TV.",
    };
  }

  async processClipboard(
    text: string,
    action: ClipboardActionKind,
  ): Promise<ClipboardProcessResult> {
    return {
      ok: false,
      action,
      source_chars: text.length,
      output: "",
      saved_note_id: null,
      message: "Elaborazione appunti non disponibile su runtime TV.",
    };
  }

  async listSnippets(): Promise<SnippetTemplate[]> {
    return [];
  }

  async upsertSnippet(): Promise<SnippetTemplate[]> {
    return [];
  }

  async deleteSnippet(): Promise<SnippetTemplate[]> {
    return [];
  }

  async generateSnippet(templateId: string): Promise<SnippetGenerateResult> {
    return {
      ok: false,
      template_id: templateId,
      template_title: "",
      rendered: "",
      used_ai: false,
      message: "Generatore snippet non attivo su runtime TV.",
    };
  }

  async getRoutinesFocusOverview(): Promise<RoutinesFocusOverview> {
    return {
      routines: [],
      focus: {
        active: false,
        mode: "",
        label: "",
        started_at: null,
        ends_at: null,
        duration_minutes: 0,
        remaining_seconds: 0,
        silence_notifications: false,
      },
      weekly_report: {
        week_start: "",
        week_end: "",
        total_focus_minutes: 0,
        sessions_completed: 0,
        sessions_total: 0,
        active_days: 0,
        current_streak_days: 0,
        best_hour: null,
        daily_minutes: [],
        top_topics: [],
        summary_text: "Routine & Focus disponibili su Desktop e Mobile.",
      },
      notif_filter: {
        mode: "all",
        auto_shield_in_focus: true,
        urgent_keywords: [],
        muted_sources: [],
        digest_enabled: true,
      },
      notif_digest: {
        effective_mode: "all",
        shield_active: false,
        urgent_count: 0,
        filtered_count: 0,
        urgent_items: [],
        digest_groups: [],
      },
    };
  }

  async upsertRoutine(): Promise<RoutineRule[]> {
    return [];
  }

  async deleteRoutine(): Promise<RoutineRule[]> {
    return [];
  }

  async runRoutine(id: string): Promise<RoutineRunResult> {
    return {
      ok: false,
      routine_id: id,
      routine_name: "",
      executed_steps: [],
      pending_prompts: [],
      delegated_apps: [],
      message: "Routine non disponibili su runtime TV.",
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
    return {
      active: false,
      mode,
      label,
      started_at: null,
      ends_at: null,
      duration_minutes: durationMinutes,
      remaining_seconds: 0,
      silence_notifications: silenceNotifications,
    };
  }

  async stopFocusSession(): Promise<FocusSessionState> {
    return {
      active: false,
      mode: "",
      label: "",
      started_at: null,
      ends_at: null,
      duration_minutes: 0,
      remaining_seconds: 0,
      silence_notifications: false,
    };
  }

  async saveNotificationFilter(
    config: NotificationFilterConfig,
  ): Promise<NotificationFilterConfig> {
    return config;
  }

  async querySemanticMemory(query: string): Promise<SemanticQueryResult> {
    return {
      ok: false,
      query,
      hits: [],
      sources_scanned: [],
      synthesized_answer: "",
      used_ai: false,
      message: "Memoria semantica trasversale non disponibile su runtime TV.",
    };
  }

  async listMeetings(): Promise<MeetingRecord[]> {
    return [];
  }

  async analyzeMeetingTranscript(title: string, transcript: string): Promise<MeetingRecord> {
    return {
      id: "vega-unsupported",
      title,
      created_at: "",
      duration_sec: 0,
      transcript,
      summary: "Riunioni non disponibili su runtime TV.",
      decisions: [],
      action_items: [],
    };
  }

  async deleteMeeting(): Promise<MeetingRecord[]> {
    return [];
  }

  async exportMeetingAction(
    meetingId: string,
    actionId: string,
    target: "note" | "workspace_task",
  ): Promise<MeetingExportResult> {
    return {
      ok: false,
      meeting_id: meetingId,
      action_id: actionId,
      target,
      message: "Esportazione non disponibile su runtime TV.",
    };
  }

  async getMessagingState(): Promise<MessagingState> {
    return {
      config: {
        telegram_enabled: false,
        telegram_token_saved: false,
        telegram_default_chat_id: "",
        whatsapp_default_country_code: "+39",
        require_confirm_send: true,
      },
      contacts: [],
      inbox: [],
      last_sync: null,
      status_message: "Messaggistica non attiva su runtime TV.",
    };
  }

  async saveMessagingConfig(): Promise<MessagingState> {
    return this.getMessagingState();
  }

  async upsertMessagingContact(): Promise<MessagingContact[]> {
    return [];
  }

  async deleteMessagingContact(): Promise<MessagingContact[]> {
    return [];
  }

  async syncTelegramInbox(): Promise<MessagingState> {
    return this.getMessagingState();
  }

  async sendQuickMessage(
    channel: "telegram" | "whatsapp",
    recipient: string,
    text: string,
  ): Promise<SendMessageResult> {
    return {
      ok: false,
      requires_confirmation: false,
      channel,
      recipient,
      preview_text: text,
      external_url: null,
      message: "Messaggistica non attiva su runtime TV.",
    };
  }

  async scanPcMaintenance(): Promise<PcMaintenanceReport> {
    return {
      ok: false,
      scanned_dirs: [],
      scanned_files: 0,
      large_files: [],
      duplicate_groups: [],
      total_reclaimable_mb: 0,
      suggestions: ["Manutenzione PC disponibile su Desktop."],
      scanned_at: "",
    };
  }

  async deleteMaintenanceFile(path: string): Promise<MaintenanceDeleteResult> {
    return {
      ok: false,
      requires_confirmation: false,
      path,
      freed_mb: 0,
      message: "Operazione non supportata su runtime TV.",
    };
  }

  async getNetworkSecuritySnapshot(): Promise<NetworkSecuritySnapshot> {
    return {
      ok: false,
      vpn_detected: false,
      vpn_interfaces: [],
      vpn_disconnected_alert: false,
      interfaces: [],
      top_processes: [],
      alerts: [],
      config: { vpn_watch_enabled: false, cpu_alert_pct: 65, ram_alert_mb: 1536 },
      checked_at: "",
    };
  }

  async saveNetworkMonitorConfig(config: NetworkMonitorConfig): Promise<NetworkMonitorConfig> {
    return config;
  }

  async getAutomationOverview(): Promise<AutomationOverview> {
    return { dev_targets: [], web_watches: [], form_profiles: [] };
  }

  async upsertDevTarget(): Promise<DevWatchTarget[]> {
    return [];
  }

  async deleteDevTarget(): Promise<DevWatchTarget[]> {
    return [];
  }

  async checkDevTarget(id: string): Promise<DevWatchCheckResult> {
    return {
      id,
      name: "",
      kind: "git_repo",
      path: "",
      ok: false,
      branch: null,
      dirty_files: 0,
      last_commit: null,
      output: "Non disponibile su runtime TV.",
      checked_at: "",
    };
  }

  async upsertWebWatch(): Promise<WebPageWatch[]> {
    return [];
  }

  async deleteWebWatch(): Promise<WebPageWatch[]> {
    return [];
  }

  async checkWebWatch(id: string): Promise<WebPageWatch> {
    return {
      id,
      name: "",
      url: "",
      last_hash: "",
      last_excerpt: "",
      last_checked_at: null,
      changed: false,
      last_error: "Non disponibile su runtime TV.",
    };
  }

  async upsertFormProfile(): Promise<FormAutofillProfile[]> {
    return [];
  }

  async deleteFormProfile(): Promise<FormAutofillProfile[]> {
    return [];
  }

  /** Su Vega OS ricarica il bundle WebView corrente come equivalente di riavvio UI. */
  async restartServer(): Promise<void> {
    window.location.reload();
  }

  /** Richiede la chiusura della finestra del runtime TV. */
  async shutdownServer(): Promise<void> {
    window.close();
  }

  // ============================================================================
  // 3. AI Locale Offline-First & RAG Documenti Locali (Fase 15)
  // ============================================================================

  async probeLocalAi(url?: string | null): Promise<LocalAiProbeResult> {
    if (this.bridge.probeLocalAiJson) {
      return resolveBridgeJson<LocalAiProbeResult>(
        this.bridge.probeLocalAiJson(url?.trim() || undefined),
      );
    }
    return {
      ok: false,
      endpoint: (url || "http://localhost:11434").trim(),
      backend_kind: "vega_unavailable",
      models: [],
      embedding_models: [],
      message: "Endpoint AI locale configurato via LAN nelle impostazioni di sistema.",
    };
  }

  async getLocalAiGuide(): Promise<LocalAiGuide> {
    if (this.bridge.getLocalAiGuideJson) {
      const nativeGuide = await resolveBridgeJson<LocalAiGuide>(this.bridge.getLocalAiGuideJson());
      return {
        ...nativeGuide,
        slm_status: nativeGuide.slm_status ?? (await this.getOnDeviceSlmStatus()),
      };
    }
    return {
      platform: "fire_tv",
      is_desktop: false,
      ram_total_gb: 2,
      ram_tier_label: "Vega OS / TV",
      recommended_model: "llama3.2:1b",
      recommended_label: "Usa nodo Ollama Mesh su PC in LAN",
      recommended_embed_model: "nomic-embed-text",
      recommendation_notes: "Su Vega OS / Fire TV esegui Ollama sul PC e abbinalo via ATLAS Mesh LAN.",
      ollama_binary_installed: false,
      ollama_binary_path: null,
      install_script_path: null,
      server_running: false,
      endpoint: "http://localhost:11434",
      backend_kind: "vega_unavailable",
      installed_models: [],
      installed_embedding_models: [],
      mesh_nodes: [],
      slm_status: await this.getOnDeviceSlmStatus(),
    };
  }

  async installLocalOllama(): Promise<LocalAiActionResult> {
    return {
      ok: false,
      action: "install_ollama",
      message: "Su Amazon Vega OS usa un nodo Ollama Desktop su rete ATLAS Mesh LAN.",
    };
  }

  async startLocalOllama(): Promise<LocalAiActionResult> {
    return {
      ok: false,
      action: "start_ollama",
      message: "Su Amazon Vega OS avvia Ollama dal nodo PC Desktop.",
    };
  }

  async pullLocalOllamaModel(model: string): Promise<LocalAiActionResult> {
    return {
      ok: false,
      action: "pull_model",
      model,
      message: "Scarica i modelli dal PC Desktop host.",
    };
  }

  async getOnDeviceSlmStatus(): Promise<OnDeviceSlmStatus> {
    return {
      supported: false,
      embedded_feature_enabled: false,
      backend: "vega_unavailable",
      device_ram_gb: 2,
      eligible_for_slm: false,
      model_ready: false,
      status_message: "SLM on-device non disponibile su Amazon Vega OS: usa Ollama Mesh LAN.",
      catalog: [],
    };
  }

  async downloadOnDeviceSlmModel(modelId: string): Promise<LocalAiActionResult> {
    return {
      ok: false,
      action: "download_slm",
      model: modelId,
      message: "Download GGUF on-device non disponibile su Vega OS.",
    };
  }

  async deleteOnDeviceSlmModel(modelId: string): Promise<LocalAiActionResult> {
    return {
      ok: false,
      action: "delete_slm",
      model: modelId,
      message: "Nessun modello GGUF locale su Vega OS.",
    };
  }

  async getRagStatus(): Promise<RagIndexStatus> {
    return {
      total_docs: 0,
      total_chunks: 0,
      total_vectors: 0,
      allowed_dirs: [],
      auto_inject: false,
      embedding_model: null,
      docs: [],
    };
  }

  async indexRagDocuments(): Promise<RagIndexResult> {
    return {
      ok: false,
      indexed_docs: 0,
      skipped_docs: 0,
      removed_docs: 0,
      total_chunks: 0,
      used_embeddings: false,
      embedding_model: null,
      message: "Indicizzazione documenti RAG locali non supportata su runtime TV.",
    };
  }

  async searchRagDocuments(query: string): Promise<RagSearchResult> {
    return {
      ok: false,
      query,
      hits: [],
      total_indexed_docs: 0,
      used_vectors: false,
      message: "Ricerca RAG locale non disponibile su runtime TV.",
    };
  }

  async clearRagIndex(): Promise<RagIndexStatus> {
    return this.getRagStatus();
  }

  // ============================================================================
  // 4. Client MCP Esterni & Tool Discovery (Fase 16)
  // ============================================================================

  async listMcpServers(): Promise<McpServerConfig[]> {
    return [];
  }

  async upsertMcpServer(_input: McpServerInput): Promise<McpServerConfig[]> {
    return [];
  }

  async deleteMcpServer(): Promise<McpServerConfig[]> {
    return [];
  }

  async syncMcpServerTools(serverId: string): Promise<McpServerConfig> {
    return {
      id: serverId,
      name: serverId,
      transport: "http_sse",
      endpoint: "",
      command: "",
      args: [],
      enabled: false,
      permission_mode: "read_only",
      has_token: false,
      discovered_tools: [],
      last_error: "Client MCP gestito dal nodo host.",
    };
  }

  async callMcpTool(serverId: string, toolName: string): Promise<McpToolCallResult> {
    return {
      ok: false,
      server_id: serverId,
      tool_name: toolName,
      requires_confirmation: false,
      content: "",
      error: "Tool MCP non disponibili su runtime TV standalone.",
    };
  }

  // ============================================================================
  // 5. Standard Aperti & Domotica Real-Time (Fase 18)
  // ============================================================================

  async listOpenAccounts(): Promise<OpenAccountConfig[]> {
    return [];
  }

  async upsertOpenAccount(): Promise<OpenAccountConfig[]> {
    return [];
  }

  async deleteOpenAccount(): Promise<OpenAccountConfig[]> {
    return [];
  }

  async syncOpenStandards(): Promise<OpenStandardsOverview> {
    return {
      accounts: [],
      events: [],
      contacts: [],
      feed_items: [],
      emails: [],
      status_message: "Standard aperti non configurabili su runtime TV standalone.",
    };
  }

  async sendOpenSmtpEmail(): Promise<OpenSmtpSendResult> {
    return { ok: false, requires_confirmation: false, message: "Non disponibile su TV." };
  }

  async getMqttConfig(): Promise<MqttConfig> {
    return {
      enabled: false,
      broker_host: "",
      broker_port: 1883,
      username: "",
      has_password: false,
      topic_prefix: "",
      default_topic: "",
    };
  }

  async saveMqttConfig(input: MqttConfigInput): Promise<MqttConfig> {
    return {
      enabled: input.enabled,
      broker_host: input.broker_host,
      broker_port: input.broker_port,
      username: input.username,
      has_password: false,
      topic_prefix: input.topic_prefix,
      default_topic: input.default_topic,
    };
  }

  async publishMqttMessage(_topic: string): Promise<MqttPublishResult> {
    return { ok: false, topic: _topic, message: "MQTT gestito dall'host Desktop." };
  }

  async discoverLanDevices(): Promise<LanDiscoveryResult> {
    return { ok: false, devices: [], mdns_packets: 0, message: "mDNS non attivo su TV." };
  }

  async syncHomeAssistantRealtime(): Promise<HaRealtimeSyncResult> {
    return { ok: false, transport_used: "none", devices_count: 0, message: "Non attivo su TV." };
  }

  async listSmartHomeConnectors(): Promise<SmartHomeConnectorInfo[]> {
    return [];
  }

  async configureSmartHomeConnector(
    _input: SmartHomeConnectorConfigInput,
  ): Promise<SmartHomeConnectorInfo> {
    throw new Error("Configurazione connettori domotici non disponibile su Vega TV.");
  }

  async syncSmartHomeConnector(connectorId: string): Promise<SmartHomeConnectorSyncResult> {
    return {
      ok: false,
      connector_id: connectorId,
      message: "Sincronizzazione connettori non disponibile su Vega TV.",
      imported_count: 0,
      updated_count: 0,
      devices: [],
      synced_at: new Date().toISOString(),
    };
  }

  async disconnectSmartHomeConnector(_connectorId: string): Promise<SmartHomeConnectorInfo> {
    throw new Error("Disconnessione connettori domotici non disponibile su Vega TV.");
  }

  // ============================================================================
  // 6. ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19)
  // ============================================================================

  async getMeshInfo(): Promise<MeshPairingInfo> {
    if (this.bridge.getMeshInfoJson) {
      return resolveBridgeJson<MeshPairingInfo>(
        this.bridge.getMeshInfoJson(typeof window !== "undefined" ? window.location.origin : ""),
      );
    }
    return {
      pairing_pin: "000000",
      qr_payload: "",
      device_name: "Vega TV",
      peers: [],
      last_sync_message: "Sync Mesh gestito dal nodo host.",
    };
  }

  async regenerateMeshPin(): Promise<MeshPairingInfo> {
    if (this.bridge.regenerateMeshPinJson) {
      return resolveBridgeJson<MeshPairingInfo>(this.bridge.regenerateMeshPinJson());
    }
    return this.getMeshInfo();
  }

  async discoverMeshLanCandidates(): Promise<MeshLanDiscoveryCandidate[]> {
    if (this.bridge.discoverMeshLanJson) {
      return resolveBridgeJson<MeshLanDiscoveryCandidate[]>(this.bridge.discoverMeshLanJson());
    }
    return [];
  }

  async upsertMeshPeer(input: MeshPeerInput): Promise<MeshPeerConfig[]> {
    if (this.bridge.upsertMeshPeerJson) {
      return resolveBridgeJson<MeshPeerConfig[]>(
        this.bridge.upsertMeshPeerJson(JSON.stringify(input)),
      );
    }
    return [];
  }

  async deleteMeshPeer(id: string): Promise<MeshPeerConfig[]> {
    if (this.bridge.deleteMeshPeerJson) {
      return resolveBridgeJson<MeshPeerConfig[]>(this.bridge.deleteMeshPeerJson(id));
    }
    return [];
  }

  async syncMeshPeer(peerId: string): Promise<MeshSyncResult> {
    if (this.bridge.syncMeshPeerJson) {
      return resolveBridgeJson<MeshSyncResult>(this.bridge.syncMeshPeerJson(peerId));
    }
    return {
      ok: false,
      peer_id: peerId,
      peer_name: "",
      imported_facts: 0,
      imported_chats: 0,
      message: "Sync P2P non disponibile su runtime TV.",
    };
  }

  async listUserPlugins(): Promise<UserPluginManifest[]> {
    return [];
  }

  async saveUserPlugin(): Promise<UserPluginManifest[]> {
    return [];
  }

  async deleteUserPlugin(): Promise<UserPluginManifest[]> {
    return [];
  }
}
