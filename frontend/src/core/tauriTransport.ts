/**
 * ATLAS HUD Frontend - Implementazione Trasporto Nativo Tauri 2 (IPC Rust)
 *
 * Ruolo del modulo:
 *   Connette direttamente l'interfaccia React 19 al backend Rust (`atlas-core`)
 *   esposto dalla shell Tauri 2 tramite `invoke` (chiamate RPC asincrone) e
 *   `listen` (eventi push emessi da Rust verso la WebView).
 *
 * Architettura e flusso dati:
 *   - Operazioni request/response → `invoke("<comando_snake_case>", { ...camelCase })`.
 *     Tauri 2 converte automaticamente i nomi degli argomenti da `camelCase` (JS)
 *     a `snake_case` (parametri delle funzioni Rust `#[tauri::command]`), mentre
 *     i payload di ritorno restano in `snake_case` (serializzazione `serde`).
 *   - Chat streaming → ogni richiesta genera uno `streamId` univoco, apre un listener
 *     temporaneo sul canale `atlas://chat-stream/<streamId>`, invoca `stream_chat`
 *     e rilascia sempre il listener nel blocco `finally` per evitare leak di memoria.
 *   - Eventi globali Desktop → `listenQuickOverlay` e `listenCacheReset` espongono
 *     i trigger nativi di scorciatoia globale e menu tray.
 *
 * Vincoli di piattaforma e sicurezza:
 *   - Attivo su Desktop (Windows/macOS/Linux), Android/Fire TV e iOS senza limiti CORS.
 *   - `openExternalUrl` usa prima l'eventuale bridge Kotlin `window.AtlasAndroid`
 *     su mobile Android, poi il comando IPC Rust `open_external_url`, e infine il
 *     fallback `window.open(..., "_blank", "noopener,noreferrer")`.
 *   - I segreti restano gestiti nel Vault AES-256-GCM e in SQLite sul lato Rust;
 *     il frontend non accede direttamente al filesystem.
 */

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AtlasTransport } from "./transport";
import type {
  AutoSyncResponse,
  AutostartStatus,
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
  MqttConfig,
  MqttConfigInput,
  MqttPublishResult,
  NetworkMonitorConfig,
  NetworkSecuritySnapshot,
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
// 1. Rilevamento Runtime Tauri 2
// ============================================================================

/**
 * Verifica se l'app è in esecuzione dentro una WebView nativa Tauri 2.
 * Controlla in sicurezza la presenza dell'oggetto iniettato `__TAURI_INTERNALS__`
 * (compatibile con SSR/contesti senza `window`).
 */
export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

// ============================================================================
// 2. Implementazione TauriTransport
// ============================================================================

/**
 * Implementazione nativa di `AtlasTransport` basata su IPC Tauri 2.
 * Ogni metodo delega direttamente al corrispondente comando `#[tauri::command]`
 * del backend Rust, convertendo gli argomenti opzionali `undefined` in `null`
 * ove richiesto da `Option<T>` in Serde.
 */
export class TauriTransport implements AtlasTransport {
  /**
   * Restituisce `true` solo su build Tauri Desktop (Windows/macOS/Linux),
   * escludendo WebView mobili Android/iOS tramite euristica su User-Agent.
   */
  isDesktopNative(): boolean {
    if (!isTauriRuntime()) return false;
    const ua = typeof navigator !== "undefined" ? navigator.userAgent || "" : "";
    return !/Android|iPhone|iPad|iPod/i.test(ua);
  }

  async getSettings(forceRefresh = false): Promise<ImpostazioniComplete> {
    return invoke<ImpostazioniComplete>("get_settings", { forceRefresh });
  }

  async saveSettings(patch: Record<string, unknown>): Promise<ImpostazioniComplete> {
    return invoke<ImpostazioniComplete>("save_settings", { patch });
  }

  async syncModels(forceRefresh = false): Promise<CatalogoModelliAi> {
    return invoke<CatalogoModelliAi>("sync_models", { forceRefresh });
  }

  /**
   * Avvia uno stream chat su canale IPC dedicato `atlas://chat-stream/<streamId>`.
   *
   * Ciclo di vita:
   *   1. Genera un ID univoco (`crypto.randomUUID()` con fallback timestamp+random).
   *   2. Registra il listener Tauri PRIMA di invocare `stream_chat` per non perdere
   *      gli eventi iniziali (`meta` / `status`).
   *   3. Inoltra ogni payload `StreamEvent` al chiamante via `onEvent`.
   *   4. Rimuove sempre la sottoscrizione in `finally`, anche in caso di errore.
   */
  async streamChat(
    message: string,
    weatherContext: WeatherData | null,
    onEvent: (evt: StreamEvent) => void,
  ): Promise<void> {
    // ID univoco per isolare stream concorrenti sullo stesso bus eventi Tauri.
    const streamId =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? crypto.randomUUID()
        : `stream-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;

    let unlisten: UnlistenFn | null = null;
    try {
      // Il listener viene attivato prima di `invoke` per evitare race condition sui primi chunk.
      unlisten = await listen<StreamEvent>(`atlas://chat-stream/${streamId}`, (event) => {
        if (event.payload) {
          onEvent(event.payload);
        }
      });
      await invoke("stream_chat", { streamId, message, weatherContext });
    } finally {
      // Garantisce il rilascio del listener lato WebView e Rust a fine stream o eccezione.
      if (unlisten) {
        unlisten();
      }
    }
  }

  async clearChat(): Promise<void> {
    await invoke("clear_chat");
  }

  async truncateChat(keepCount: number): Promise<void> {
    await invoke("truncate_chat", { keepCount });
  }

  async forkChat(keepCount: number): Promise<void> {
    await invoke("fork_chat", { keepCount });
  }

  async getSavedChats(): Promise<{ chats: ChatSalvataMeta[]; active_id?: string | null }> {
    return invoke("get_saved_chats");
  }

  async saveCurrentChat(): Promise<boolean> {
    return invoke("save_current_chat");
  }

  async newChat(): Promise<{ ok: boolean; salvata?: ChatSalvataMeta | null }> {
    return invoke("new_chat");
  }

  async openSavedChat(chatId: string): Promise<{ ok: boolean; chat?: ChatSalvataMeta }> {
    return invoke("open_saved_chat", { chatId });
  }

  async deleteSavedChat(chatId: string): Promise<{ eliminata: boolean }> {
    return invoke("delete_saved_chat", { chatId });
  }

  async getMemory(): Promise<MemoriaPayload> {
    return invoke("get_memory");
  }

  async addMemory(testo: string): Promise<FattoMemoria> {
    return invoke("add_memory", { testo });
  }

  async deleteMemory(fattoId: number): Promise<void> {
    await invoke("delete_memory", { fattoId });
  }

  async getStorageStatus(): Promise<StorageStatus> {
    return invoke("get_storage_status");
  }

  async searchMemory(query: string, limit = 20): Promise<MemorySearchResult> {
    return invoke("search_memory", { query, limit });
  }

  async exportBackup(passphrase: string | null, includeKeys: boolean): Promise<BackupExportResponse> {
    return invoke("export_backup", { passphrase, includeKeys });
  }

  async importBackup(
    content: string,
    passphrase: string | null,
    mode: "merge" | "replace",
  ): Promise<BackupImportResponse> {
    return invoke("import_backup", { content, passphrase, mode });
  }

  async getCloudSyncStatus(): Promise<CloudSyncStatus> {
    return invoke("get_cloud_sync_status");
  }

  async configureGoogleOAuth(
    clientId: string,
    clientSecret: string | null = null,
  ): Promise<CloudSyncStatus> {
    return invoke("configure_google_oauth", { clientId, clientSecret });
  }

  async configureCloudOAuth(
    provider: "google" | "microsoft",
    clientId: string,
    clientSecret: string | null = null,
  ): Promise<CloudSyncStatus> {
    return invoke("configure_cloud_oauth", { provider, clientId, clientSecret });
  }

  async startGoogleAuth(flow: "pkce" | "device"): Promise<GoogleAuthStartResponse> {
    return invoke("start_google_auth", { flow });
  }

  async startCloudAuth(
    provider: "google" | "microsoft",
    flow: "pkce" | "device",
  ): Promise<GoogleAuthStartResponse> {
    return invoke("start_cloud_auth", { provider, flow });
  }

  async cancelGoogleAuth(): Promise<boolean> {
    return invoke("cancel_google_auth");
  }

  async cancelCloudAuth(): Promise<boolean> {
    return invoke("cancel_cloud_auth");
  }

  async disconnectGoogle(): Promise<CloudSyncStatus> {
    return invoke("disconnect_google");
  }

  async disconnectCloud(provider: "google" | "microsoft"): Promise<CloudSyncStatus> {
    return invoke("disconnect_cloud", { provider });
  }

  async syncGoogleDrive(
    action: "sync" | "push" | "pull",
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncActionResponse> {
    return invoke("sync_google_drive", { action, passphrase, includeKeys });
  }

  async syncCloud(
    provider: "google" | "microsoft",
    action: "sync" | "push" | "pull",
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncActionResponse> {
    return invoke("sync_cloud", { provider, action, passphrase, includeKeys });
  }

  async saveCloudPassphrase(
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncStatus> {
    return invoke("save_cloud_passphrase", { passphrase, includeKeys });
  }

  async setCloudIncludeKeys(includeKeys: boolean): Promise<CloudSyncStatus> {
    return invoke("set_cloud_include_keys", { includeKeys });
  }

  async getContinuityState(): Promise<ContinuityState> {
    return invoke("get_continuity_state");
  }

  /**
   * Configura le opzioni di sincronizzazione automatica cloud.
   * Esegue il mapping esplicito da `snake_case` (contratto `AtlasTransport`)
   * a `camelCase` (argomenti del comando Tauri `configure_auto_sync`).
   */
  async configureAutoSync(
    enabled: boolean,
    provider: string | null = null,
    options: {
      interval_minutes?: number;
      pause_on_low_battery?: boolean;
      allow_background?: boolean;
      daily_backup_hour?: number | null;
    } = {},
  ): Promise<ContinuityState> {
    // Serde/Tauri mappa `camelCase` → parametri `snake_case` lato Rust.
    return invoke("configure_auto_sync", {
      enabled,
      provider,
      intervalMinutes: options.interval_minutes ?? null,
      pauseOnLowBattery: options.pause_on_low_battery ?? null,
      allowBackground: options.allow_background ?? null,
      dailyBackupHour: options.daily_backup_hour ?? null,
    });
  }

  async runAutoSync(
    reason: "check" | "push" | "startup" | "shutdown" = "check",
  ): Promise<AutoSyncResponse> {
    return invoke("run_auto_sync", { reason });
  }

  async acceptSessionHandoff(): Promise<HandoffActionResponse> {
    return invoke("accept_session_handoff");
  }

  async dismissSessionHandoff(): Promise<ContinuityState> {
    return invoke("dismiss_session_handoff");
  }

  async getWorkspaceOverview(): Promise<WorkspaceOverview> {
    return invoke("get_workspace_overview");
  }

  async executeWorkspaceAction(action: PendingAction): Promise<WorkspaceActionResult> {
    return invoke("execute_workspace_action", { action });
  }

  async searchCloudDocuments(
    query = "",
    provider?: string,
    limit = 20,
  ): Promise<CloudDocumentSearchResult> {
    return invoke("search_cloud_documents", {
      query,
      provider: provider && provider !== "all" ? provider : null,
      limit,
    });
  }

  async readCloudDocument(
    provider: string,
    fileId: string,
    name = "",
    mimeType = "",
    summarize = false,
  ): Promise<CloudDocumentReadResult> {
    return invoke("read_cloud_document", {
      provider,
      fileId,
      name,
      mimeType,
      summarize,
    });
  }

  /**
   * Apre un URL esterno con catena di fallback multipiattaforma:
   *   1. Bridge nativo Android (`window.AtlasAndroid.openExternalUrl`) per Intent di sistema.
   *   2. Comando IPC Rust `open_external_url` (Desktop/iOS).
   *   3. Fallback browser `window.open` con flag di sicurezza `noopener,noreferrer`.
   */
  async openExternalUrl(url: string): Promise<void> {
    if (typeof window !== "undefined") {
      // Su Android/Fire TV si preferisce il bridge Java/Kotlin per aprire app o browser di sistema.
      const androidBridge = (window as unknown as {
        AtlasAndroid?: { openExternalUrl?: (target: string) => boolean };
      }).AtlasAndroid;
      if (androidBridge?.openExternalUrl) {
        try {
          if (androidBridge.openExternalUrl(url)) {
            return;
          }
        } catch (err) {
          console.debug("[ATLAS TauriTransport] openExternalUrl Android bridge error:", err);
        }
      }
    }
    try {
      // Chiamata al comando nativo Rust (es. shell opener).
      const opened = await invoke<boolean>("open_external_url", { url });
      if (!opened && typeof window !== "undefined") {
        window.open(url, "_blank", "noopener,noreferrer");
      }
    } catch (err) {
      // Traccia in console per diagnosticare eventuali rifiuti della allowlist Rust.
      console.debug("[ATLAS TauriTransport] open_external_url IPC fallback:", err);
      // Fallback di ultima istanza se il comando IPC fallisce o non è disponibile.
      if (typeof window !== "undefined") {
        window.open(url, "_blank", "noopener,noreferrer");
      }
    }
  }

  async getStats(): Promise<SystemStats> {
    return invoke("get_stats");
  }

  async getDeviceProfile(forceRefresh = false): Promise<DeviceProfile> {
    return invoke("get_device_profile", { forceRefresh });
  }

  async syncDeviceContext(context: DeviceContextOverride): Promise<DeviceProfile> {
    return invoke("sync_device_context", { context });
  }

  async launchApp(query: string): Promise<LaunchAppResponse> {
    return invoke("launch_app", { query });
  }

  async getDeviceControlState(): Promise<DeviceControlState> {
    return invoke("get_device_control_state");
  }

  async runMediaControl(action: string, value?: number): Promise<DeviceControlResult> {
    return invoke("run_media_control", { action, value: value ?? null });
  }

  async setScreenBrightness(level: number): Promise<DeviceControlResult> {
    return invoke("set_screen_brightness", { level });
  }

  async runPowerAction(action: "lock" | "sleep"): Promise<DeviceControlResult> {
    return invoke("run_power_action", { action });
  }

  async captureScreenshot(analyze = false, prompt?: string): Promise<ScreenshotResult> {
    return invoke("capture_screenshot", { analyze, prompt: prompt ?? null });
  }

  async saveAllowedFileDirs(dirs: string[]): Promise<string[]> {
    return invoke("save_allowed_file_dirs", { dirs });
  }

  async searchLocalFiles(query = "", limit = 40): Promise<LocalFileSearchResult> {
    return invoke("search_local_files", { query, limit });
  }

  async readLocalFile(path: string, maxChars?: number): Promise<LocalFileReadResult> {
    return invoke("read_local_file", { path, maxChars: maxChars ?? null });
  }

  async getWeather(params = ""): Promise<WeatherData> {
    return invoke("get_weather", { params });
  }

  async suggestCities(query: string): Promise<WeatherSuggestion[]> {
    return invoke("suggest_cities", { query });
  }

  async getVoices(): Promise<VoicesPayload> {
    return invoke("get_voices");
  }

  async selectVoice(voiceId: string): Promise<{ ok: boolean; current: string }> {
    return invoke("select_voice", { voiceId });
  }

  /**
   * Sintetizza il testo via backend Rust e converte il vettore di byte grezzi
   * (`number[]` serializzato da Tauri IPC) in un `Blob` `audio/wav` riproducibile.
   */
  async synthesizeTts(text: string, voiceId: string | null = null): Promise<Blob> {
    const bytes = await invoke<number[]>("synthesize_tts", { text, voiceId });
    return new Blob([new Uint8Array(bytes)], { type: "audio/wav" });
  }

  async getLocalVoiceStatus(): Promise<LocalVoiceStatus> {
    return invoke("get_local_voice_status");
  }

  async saveLocalVoiceConfig(config: LocalVoiceConfig): Promise<LocalVoiceStatus> {
    return invoke("save_local_voice_config", { config });
  }

  async downloadLocalVoiceModel(modelId: string): Promise<LocalVoiceStatus> {
    return invoke("download_local_voice_model", { modelId });
  }

  async installLocalVoiceEngine(engine: "whisper" | "piper"): Promise<LocalVoiceStatus> {
    return invoke("install_local_voice_engine", { engine });
  }

  async openVoiceModelsDir(): Promise<string> {
    return invoke("open_voice_models_dir");
  }

  async transcribeLocalAudio(
    audioBase64: string,
    filename = "recording.wav",
    language = "it",
  ): Promise<LocalSttResult> {
    return invoke("transcribe_local_audio", { audioBase64, filename, language });
  }

  async getNotifications(): Promise<NotifichePayload> {
    return invoke("get_notifications");
  }

  async clearNotifications(): Promise<NotifichePayload> {
    return invoke("clear_notifications");
  }

  async getProactiveState(): Promise<ProactiveState> {
    return invoke("get_proactive_state");
  }

  async saveProactivePrefs(prefs: ProactivePreferences): Promise<ProactiveState> {
    return invoke("save_proactive_prefs", { prefs });
  }

  async evaluateProactive(
    forceBriefing = false,
    weatherContext: WeatherData | null = null,
  ): Promise<ProactiveEvaluateResponse> {
    return invoke("evaluate_proactive", {
      weatherContext,
      forceBriefing,
    });
  }

  async dismissProactiveAlert(alertId: string): Promise<ProactiveState> {
    return invoke("dismiss_proactive_alert", { alertId });
  }

  async resetProactiveHabits(): Promise<ProactiveState> {
    return invoke("reset_proactive_habits");
  }

  async getSmartHomeState(): Promise<SmartHomeState> {
    return invoke("get_smarthome_state");
  }

  async saveSmartHomeConfig(patch: SmartHomeConfigPatch): Promise<SmartHomeConfig> {
    return invoke("save_smarthome_config", { patch });
  }

  async pairHueBridge(bridgeIp: string): Promise<SmartHomeConfig> {
    return invoke("pair_hue_bridge", { bridgeIp });
  }

  async exchangeHaOAuthCode(
    haUrl: string,
    clientId: string,
    codeOrUrl: string,
  ): Promise<SmartHomeConfig> {
    return invoke("exchange_ha_oauth_code", { haUrl, clientId, codeOrUrl });
  }

  async saveMatterEntry(
    label: string,
    room: string,
    payload: string,
    statusOverride?: string,
  ): Promise<MatterCommissionEntry> {
    return invoke("save_matter_entry", { label, room, payload, statusOverride });
  }

  async listMatterEntries(): Promise<MatterCommissionEntry[]> {
    return invoke("list_matter_entries");
  }

  async removeMatterEntry(entryId: string): Promise<boolean> {
    return invoke("remove_matter_entry", { entryId });
  }

  async openRouterStartOAuth(callbackUrl?: string): Promise<OpenRouterAuthStart> {
    return invoke("openrouter_start_oauth", { callbackUrl });
  }

  async openRouterFinishOAuth(codeOrUrl: string): Promise<OpenRouterStatus> {
    return invoke("openrouter_finish_oauth", { codeOrUrl });
  }

  async openRouterStatus(): Promise<OpenRouterStatus> {
    return invoke("openrouter_status");
  }

  async openRouterDisconnect(): Promise<OpenRouterStatus> {
    return invoke("openrouter_disconnect");
  }

  async getPushConfig(): Promise<PushNotifyConfig> {
    return invoke("get_push_config");
  }

  async savePushConfig(input: PushNotifyConfigInput): Promise<PushNotifyConfig> {
    return invoke("save_push_config", { input });
  }

  async testPushNotification(): Promise<boolean> {
    return invoke("test_push_notification");
  }

  async getWebDavConfig(): Promise<WebDavConfig> {
    return invoke("get_webdav_config");
  }

  async saveWebDavConfig(input: WebDavConfigInput): Promise<WebDavConfig> {
    return invoke("save_webdav_config", { input });
  }

  async uploadBackupWebDav(passphrase?: string, includeKeys = false): Promise<boolean> {
    return invoke("upload_backup_webdav", { passphrase: passphrase || null, includeKeys });
  }

  async restoreBackupWebDav(passphrase?: string, mode = "merge"): Promise<BackupImportResponse> {
    return invoke("restore_backup_webdav", { passphrase: passphrase || null, mode });
  }

  async getSearxngUrl(): Promise<string> {
    return invoke("get_searxng_url");
  }

  async saveSearxngUrl(url: string): Promise<string> {
    return invoke("save_searxng_url", { url });
  }

  async inspectObsidianVault(path: string): Promise<[boolean, ObsidianNoteEntry[]]> {
    return invoke("inspect_obsidian_vault", { path });
  }

  async getObsidianVaultPath(): Promise<string> {
    return invoke("get_obsidian_vault_path");
  }

  async saveObsidianVaultPath(path: string): Promise<void> {
    await invoke("save_obsidian_vault_path", { path });
  }

  async getEnergyLanEndpoints(): Promise<EnergyLanEndpoints> {
    return invoke("get_energy_lan_endpoints");
  }

  async saveEnergyLanEndpoints(input: EnergyLanEndpoints): Promise<EnergyLanEndpoints> {
    return invoke("save_energy_lan_endpoints", { input });
  }

  async getCommuteCoords(): Promise<CommuteCoords> {
    return invoke("get_commute_coords");
  }

  async saveCommuteCoords(coords: CommuteCoords): Promise<CommuteCoords> {
    return invoke("save_commute_coords", { coords });
  }

  async getTailscaleStatus(): Promise<TailscaleStatusSummary> {
    return invoke("get_tailscale_status");
  }

  async getExtraAiKeysStatus(): Promise<Record<string, boolean>> {
    return invoke("get_extra_ai_keys_status");
  }

  async saveExtraAiKey(providerId: string, apiKey: string): Promise<boolean> {
    return invoke("save_extra_ai_key", { providerId, apiKey });
  }

  async estimateTravelTime(fromLat: number, fromLon: number, toLat: number, toLon: number): Promise<TravelEstimate> {
    return invoke("estimate_travel_time", { fromLat, fromLon, toLat, toLon });
  }

  async probeSolarFronius(baseUrl: string): Promise<SolarPowerFlow> {
    return invoke("probe_solar_fronius", { baseUrl });
  }

  async probeShelly3em(baseUrl: string): Promise<ThreePhaseMeterReading> {
    return invoke("probe_shelly_3em", { baseUrl });
  }

  async listPaperlessDocs(baseUrl: string): Promise<PaperlessDocSummary[]> {
    return invoke("list_paperless_docs", { baseUrl });
  }

  async controlKodiLan(baseUrl: string, action: string): Promise<boolean> {
    return invoke("control_kodi_lan", { baseUrl, action });
  }

  async listJellyfinSessions(baseUrl: string): Promise<JellyfinSessionSummary[]> {
    return invoke("list_jellyfin_sessions", { baseUrl });
  }

  async upsertSmartHomeDevice(device: SmartHomeDevice): Promise<SmartHomeDevice> {
    return invoke("upsert_smarthome_device", { device });
  }

  async removeSmartHomeDevice(deviceId: string): Promise<boolean> {
    return invoke("remove_smarthome_device", { deviceId });
  }

  async upsertSmartHomeScene(scene: SmartHomeScene): Promise<SmartHomeScene> {
    return invoke("upsert_smarthome_scene", { scene });
  }

  async removeSmartHomeScene(sceneId: string): Promise<boolean> {
    return invoke("remove_smarthome_scene", { sceneId });
  }

  async runSmartHomeCommand(
    deviceId: string,
    command: string,
    value?: unknown,
    confirmed = false,
  ): Promise<SmartHomeCommandResult> {
    return invoke("run_smarthome_command", {
      deviceId,
      command,
      value: value ?? null,
      confirmed,
    });
  }

  async runSmartHomeScene(
    sceneId: string,
    confirmed = false,
  ): Promise<SmartHomeCommandResult> {
    return invoke("run_smarthome_scene", { sceneId, confirmed });
  }

  async analyzeImage(
    imageB64: string,
    mimeType: string,
    mode: VisionAnalysisMode = "general",
    prompt?: string,
    saveAsNote = false,
  ): Promise<ImageAnalysisResult> {
    return invoke("analyze_image", {
      imageB64,
      mimeType,
      mode,
      prompt: prompt ?? null,
      saveAsNote,
    });
  }

  async analyzeScreenContext(
    mode: VisionAnalysisMode = "error_debug",
    prompt?: string,
    saveAsNote = false,
  ): Promise<ImageAnalysisResult> {
    return invoke("analyze_screen_context", {
      mode,
      prompt: prompt ?? null,
      saveAsNote,
    });
  }

  async readClipboard(): Promise<ClipboardTextResult> {
    return invoke("read_clipboard");
  }

  async processClipboard(
    text: string,
    action: ClipboardActionKind,
    customPrompt?: string,
    saveAsNote = false,
  ): Promise<ClipboardProcessResult> {
    return invoke("process_clipboard", {
      text,
      action,
      customPrompt: customPrompt ?? null,
      saveAsNote,
    });
  }

  async listSnippets(): Promise<SnippetTemplate[]> {
    return invoke("list_snippets");
  }

  async upsertSnippet(
    id: string | null,
    title: string,
    category: string,
    trigger: string,
    body: string,
  ): Promise<SnippetTemplate[]> {
    return invoke("upsert_snippet", { id, title, category, trigger, body });
  }

  async deleteSnippet(id: string): Promise<SnippetTemplate[]> {
    return invoke("delete_snippet", { id });
  }

  async generateSnippet(
    templateId: string,
    notes: string,
    subject?: string,
    useAi = false,
  ): Promise<SnippetGenerateResult> {
    return invoke("generate_snippet", {
      templateId,
      notes,
      subject: subject ?? null,
      useAi,
    });
  }

  async getRoutinesFocusOverview(): Promise<RoutinesFocusOverview> {
    return invoke("get_routines_focus_overview");
  }

  async upsertRoutine(rule: RoutineRule): Promise<RoutineRule[]> {
    return invoke("upsert_routine", { rule });
  }

  async deleteRoutine(id: string): Promise<RoutineRule[]> {
    return invoke("delete_routine", { id });
  }

  async runRoutine(id: string): Promise<RoutineRunResult> {
    return invoke("run_routine", { id });
  }

  async evaluateContextRoutines(
    lat?: number,
    lon?: number,
    eventKind?: string,
  ): Promise<RoutineRunResult[]> {
    return invoke("evaluate_context_routines", {
      lat: lat ?? null,
      lon: lon ?? null,
      eventKind: eventKind ?? null,
    });
  }

  async startFocusSession(
    mode: string,
    label: string,
    durationMinutes: number,
    silenceNotifications: boolean,
  ): Promise<FocusSessionState> {
    return invoke("start_focus_session", {
      mode,
      label,
      durationMinutes,
      silenceNotifications,
    });
  }

  async stopFocusSession(completed: boolean): Promise<FocusSessionState> {
    return invoke("stop_focus_session", { completed });
  }

  async saveNotificationFilter(
    config: NotificationFilterConfig,
  ): Promise<NotificationFilterConfig> {
    return invoke("save_notification_filter", { config });
  }

  async querySemanticMemory(
    query: string,
    includeWorkspace = false,
    useAi = true,
  ): Promise<SemanticQueryResult> {
    return invoke("query_semantic_memory", { query, includeWorkspace, useAi });
  }

  async listMeetings(): Promise<MeetingRecord[]> {
    return invoke("list_meetings");
  }

  async analyzeMeetingTranscript(
    title: string,
    transcript: string,
    durationSec = 0,
    useAi = true,
  ): Promise<MeetingRecord> {
    return invoke("analyze_meeting_transcript", {
      title,
      transcript,
      durationSec,
      useAi,
    });
  }

  async deleteMeeting(id: string): Promise<MeetingRecord[]> {
    return invoke("delete_meeting", { id });
  }

  async exportMeetingAction(
    meetingId: string,
    actionId: string,
    target: "note" | "workspace_task",
  ): Promise<MeetingExportResult> {
    return invoke("export_meeting_action", { meetingId, actionId, target });
  }

  async getMessagingState(): Promise<MessagingState> {
    return invoke("get_messaging_state");
  }

  async saveMessagingConfig(patch: MessagingConfigPatch): Promise<MessagingState> {
    return invoke("save_messaging_config", { patch });
  }

  async upsertMessagingContact(contact: MessagingContact): Promise<MessagingContact[]> {
    return invoke("upsert_messaging_contact", { contact });
  }

  async deleteMessagingContact(id: string): Promise<MessagingContact[]> {
    return invoke("delete_messaging_contact", { id });
  }

  async syncTelegramInbox(): Promise<MessagingState> {
    return invoke("sync_telegram_inbox");
  }

  async sendQuickMessage(
    channel: "telegram" | "whatsapp",
    recipient: string,
    text: string,
    confirmed: boolean,
  ): Promise<SendMessageResult> {
    return invoke("send_quick_message", { channel, recipient, text, confirmed });
  }

  async scanPcMaintenance(minSizeMb = 50): Promise<PcMaintenanceReport> {
    return invoke("scan_pc_maintenance", { minSizeMb });
  }

  async deleteMaintenanceFile(
    path: string,
    confirmed: boolean,
  ): Promise<MaintenanceDeleteResult> {
    return invoke("delete_maintenance_file", { path, confirmed });
  }

  async getNetworkSecuritySnapshot(): Promise<NetworkSecuritySnapshot> {
    return invoke("get_network_security_snapshot");
  }

  async saveNetworkMonitorConfig(config: NetworkMonitorConfig): Promise<NetworkMonitorConfig> {
    return invoke("save_network_monitor_config", { config });
  }

  async getAutomationOverview(): Promise<AutomationOverview> {
    return invoke("get_automation_overview");
  }

  async upsertDevTarget(target: DevWatchTarget): Promise<DevWatchTarget[]> {
    return invoke("upsert_dev_target", { target });
  }

  async deleteDevTarget(id: string): Promise<DevWatchTarget[]> {
    return invoke("delete_dev_target", { id });
  }

  async checkDevTarget(id: string, runScript = false): Promise<DevWatchCheckResult> {
    return invoke("check_dev_target", { id, runScript });
  }

  async upsertWebWatch(watch: WebPageWatch): Promise<WebPageWatch[]> {
    return invoke("upsert_web_watch", { watch });
  }

  async deleteWebWatch(id: string): Promise<WebPageWatch[]> {
    return invoke("delete_web_watch", { id });
  }

  async checkWebWatch(id: string): Promise<WebPageWatch> {
    return invoke("check_web_watch", { id });
  }

  async upsertFormProfile(profile: FormAutofillProfile): Promise<FormAutofillProfile[]> {
    return invoke("upsert_form_profile", { profile });
  }

  async deleteFormProfile(id: string): Promise<FormAutofillProfile[]> {
    return invoke("delete_form_profile", { id });
  }

  async sendNativeNotification(title: string, body: string): Promise<boolean> {
    return invoke("send_native_notification", { title, body });
  }

  async setWindowTheme(light: boolean, bgHex?: string): Promise<boolean> {
    return invoke("set_window_theme", { light, bgHex: bgHex ?? null });
  }

  /** Riavvia l'intera applicazione nativa desktop tramite comando Rust `restart_app`. */
  async restartServer(): Promise<void> {
    await invoke("restart_app");
  }

  /** Chiude in modo pulito il processo nativo ATLAS tramite comando Rust `shutdown_app`. */
  async shutdownServer(): Promise<void> {
    await invoke("shutdown_app");
  }

  async setGlobalShortcut(
    enabled: boolean,
    shortcut?: string,
  ): Promise<{ ok: boolean; enabled: boolean; shortcut: string; error?: string }> {
    return invoke("set_global_shortcut", { enabled, shortcut: shortcut ?? null });
  }

  async getAutostartStatus(): Promise<AutostartStatus> {
    return invoke("get_autostart_status");
  }

  async setAutostart(enabled: boolean): Promise<AutostartStatus> {
    return invoke("set_autostart", { enabled });
  }

  async getWebBridgeStatus(): Promise<WebBridgeStatus> {
    return invoke("get_web_bridge_status");
  }

  async configureWebBridge(
    enabled: boolean,
    lanEnabled: boolean,
    port?: number | null,
  ): Promise<WebBridgeStatus> {
    return invoke("configure_web_bridge", {
      enabled,
      lanEnabled,
      port: port ?? null,
    });
  }

  async regenerateWebBridgeToken(): Promise<WebBridgeStatus> {
    return invoke("regenerate_web_bridge_token");
  }

  /**
   * Sottoscrive l'evento nativo `atlas://quick-overlay` (emesso da hotkey globale o tray).
   * Restituisce la funzione `unlisten` per rimuovere l'hook alla smontatura del componente React.
   */
  async listenQuickOverlay(cb: (source: string) => void): Promise<() => void> {
    const unlisten = await listen<{ source?: string }>("atlas://quick-overlay", (evt) => {
      cb(String(evt.payload?.source || "hotkey"));
    });
    return unlisten;
  }

  /**
   * Sottoscrive l'evento nativo `atlas://cache-reset` (emesso dalla voce reset nella tray).
   * Restituisce la funzione `unlisten` per cleanup React.
   */
  async listenCacheReset(cb: (source: string) => void): Promise<() => void> {
    const unlisten = await listen<{ source?: string }>("atlas://cache-reset", (evt) => {
      cb(String(evt.payload?.source || "tray"));
    });
    return unlisten;
  }

  /**
   * Sottoscrive l'evento nativo `atlas://desktop-prefs-changed` (emesso dal menu System Tray
   * quando l'utente modifica avvio automatico o scorciatoia globale).
   */
  async listenDesktopPrefsChanged(
    cb: (payload: { autostart_enabled?: boolean; hotkey_enabled?: boolean; hotkey_combo?: string }) => void,
  ): Promise<() => void> {
    const unlisten = await listen<{
      autostart_enabled?: boolean;
      hotkey_enabled?: boolean;
      hotkey_combo?: string;
    }>("atlas://desktop-prefs-changed", (evt) => {
      cb(evt.payload || {});
    });
    return unlisten;
  }

  // ============================================================================
  // 3. AI Locale Offline-First & RAG Documenti Locali (Fase 15)
  // ============================================================================

  async probeLocalAi(url?: string | null): Promise<LocalAiProbeResult> {
    return invoke("probe_local_ai", { url: url ?? null });
  }

  async getLocalAiGuide(): Promise<LocalAiGuide> {
    return invoke("get_local_ai_guide");
  }

  async installLocalOllama(): Promise<LocalAiActionResult> {
    return invoke("install_local_ollama");
  }

  async startLocalOllama(): Promise<LocalAiActionResult> {
    return invoke("start_local_ollama");
  }

  async pullLocalOllamaModel(model: string): Promise<LocalAiActionResult> {
    return invoke("pull_local_ollama_model", { model });
  }

  async getOnDeviceSlmStatus(): Promise<OnDeviceSlmStatus> {
    return invoke("get_on_device_slm_status");
  }

  async downloadOnDeviceSlmModel(modelId: string): Promise<LocalAiActionResult> {
    return invoke("download_on_device_slm_model", { modelId });
  }

  async deleteOnDeviceSlmModel(modelId: string): Promise<LocalAiActionResult> {
    return invoke("delete_on_device_slm_model", { modelId });
  }

  async getRagStatus(): Promise<RagIndexStatus> {
    return invoke("get_rag_status");
  }

  async indexRagDocuments(force = false): Promise<RagIndexResult> {
    return invoke("index_rag_documents", { force });
  }

  async searchRagDocuments(query: string, limit?: number): Promise<RagSearchResult> {
    return invoke("search_rag_documents", { query, limit: limit ?? null });
  }

  async clearRagIndex(): Promise<RagIndexStatus> {
    return invoke("clear_rag_index");
  }

  // ============================================================================
  // 4. Client MCP Esterni & Tool Discovery (Fase 16)
  // ============================================================================

  async listMcpServers(): Promise<McpServerConfig[]> {
    return invoke("list_mcp_servers");
  }

  async upsertMcpServer(input: McpServerInput): Promise<McpServerConfig[]> {
    return invoke("upsert_mcp_server", { input });
  }

  async deleteMcpServer(serverId: string): Promise<McpServerConfig[]> {
    return invoke("delete_mcp_server", { serverId });
  }

  async syncMcpServerTools(serverId: string): Promise<McpServerConfig> {
    return invoke("sync_mcp_server_tools", { serverId });
  }

  /**
   * Invoca un tool MCP esterno via comando Rust `call_mcp_tool`.
   * Nota di mapping: il parametro TypeScript `argumentsJson` viene inoltrato con chiave
   * `arguments` per rispecchiare esattamente la firma attesa dal comando Tauri.
   */
  async callMcpTool(
    serverId: string,
    toolName: string,
    argumentsJson: Record<string, unknown>,
    confirmed = false,
  ): Promise<McpToolCallResult> {
    return invoke("call_mcp_tool", {
      serverId,
      toolName,
      arguments: argumentsJson,
      confirmed,
    });
  }

  // ============================================================================
  // 5. Standard Aperti & Domotica Real-Time (Fase 18)
  // ============================================================================

  async listOpenAccounts(): Promise<OpenAccountConfig[]> {
    return invoke("list_open_accounts");
  }

  async upsertOpenAccount(input: OpenAccountInput): Promise<OpenAccountConfig[]> {
    return invoke("upsert_open_account", { input });
  }

  async deleteOpenAccount(id: string): Promise<OpenAccountConfig[]> {
    return invoke("delete_open_account", { id });
  }

  async syncOpenStandards(): Promise<OpenStandardsOverview> {
    return invoke("sync_open_standards");
  }

  async sendOpenSmtpEmail(
    accountId: string,
    to: string,
    subject: string,
    body: string,
    confirmed = false,
  ): Promise<OpenSmtpSendResult> {
    return invoke("send_open_smtp_email", { accountId, to, subject, body, confirmed });
  }

  async getMqttConfig(): Promise<MqttConfig> {
    return invoke("get_mqtt_config");
  }

  async saveMqttConfig(input: MqttConfigInput): Promise<MqttConfig> {
    return invoke("save_mqtt_config", { input });
  }

  async publishMqttMessage(topic: string, payload: string): Promise<MqttPublishResult> {
    return invoke("publish_mqtt_message", { topic, payload });
  }

  async discoverLanDevices(): Promise<LanDiscoveryResult> {
    return invoke("discover_lan_devices");
  }

  async syncHomeAssistantRealtime(): Promise<HaRealtimeSyncResult> {
    return invoke("sync_home_assistant_realtime");
  }

  async listSmartHomeConnectors(): Promise<SmartHomeConnectorInfo[]> {
    return invoke("list_smarthome_connectors");
  }

  async configureSmartHomeConnector(
    input: SmartHomeConnectorConfigInput,
  ): Promise<SmartHomeConnectorInfo> {
    return invoke("configure_smarthome_connector", { input });
  }

  async syncSmartHomeConnector(connectorId: string): Promise<SmartHomeConnectorSyncResult> {
    return invoke("sync_smarthome_connector", { connectorId });
  }

  async disconnectSmartHomeConnector(connectorId: string): Promise<SmartHomeConnectorInfo> {
    return invoke("disconnect_smarthome_connector", { connectorId });
  }

  // ============================================================================
  // 6. ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19)
  // ============================================================================

  async getMeshInfo(): Promise<MeshPairingInfo> {
    return invoke("get_mesh_info");
  }

  async regenerateMeshPin(): Promise<MeshPairingInfo> {
    return invoke("regenerate_mesh_pin");
  }

  async discoverMeshLanCandidates(): Promise<MeshLanDiscoveryCandidate[]> {
    return invoke("discover_mesh_lan_candidates");
  }

  async upsertMeshPeer(input: MeshPeerInput): Promise<MeshPeerConfig[]> {
    return invoke("upsert_mesh_peer", { input });
  }

  async deleteMeshPeer(id: string): Promise<MeshPeerConfig[]> {
    return invoke("delete_mesh_peer", { id });
  }

  async syncMeshPeer(peerId: string): Promise<MeshSyncResult> {
    return invoke("sync_mesh_peer", { peerId });
  }

  async listUserPlugins(): Promise<UserPluginManifest[]> {
    return invoke("list_user_plugins");
  }

  async saveUserPlugin(manifest: UserPluginManifest): Promise<UserPluginManifest[]> {
    return invoke("save_user_plugin", { manifest });
  }

  async deleteUserPlugin(id: string): Promise<UserPluginManifest[]> {
    return invoke("delete_user_plugin", { id });
  }
}
