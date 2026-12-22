/**
 * ATLAS HUD Frontend - Implementazione Trasporto Nativo Tauri 2 (IPC Rust)
 *
 * Connette direttamente l'interfaccia React 19 al crate Rust `atlas-core`
 * tramite comandi `invoke` ed eventi asincroni `atlas://chat-stream/<id>`,
 * su Desktop, Android/Fire TV e iOS senza limiti CORS.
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

/** Verifica se l'app è in esecuzione dentro una WebView nativa Tauri 2. */
export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

// ============================================================================
// 2. Implementazione TauriTransport
// ============================================================================

export class TauriTransport implements AtlasTransport {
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

  async streamChat(
    message: string,
    weatherContext: WeatherData | null,
    onEvent: (evt: StreamEvent) => void,
  ): Promise<void> {
    const streamId =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? crypto.randomUUID()
        : `stream-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;

    let unlisten: UnlistenFn | null = null;
    try {
      unlisten = await listen<StreamEvent>(`atlas://chat-stream/${streamId}`, (event) => {
        if (event.payload) {
          onEvent(event.payload);
        }
      });
      await invoke("stream_chat", { streamId, message, weatherContext });
    } finally {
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

  async getContinuityState(): Promise<ContinuityState> {
    return invoke("get_continuity_state");
  }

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

  async openExternalUrl(url: string): Promise<void> {
    if (typeof window !== "undefined") {
      const androidBridge = (window as unknown as {
        AtlasAndroid?: { openExternalUrl?: (target: string) => boolean };
      }).AtlasAndroid;
      if (androidBridge?.openExternalUrl) {
        try {
          if (androidBridge.openExternalUrl(url)) {
            return;
          }
        } catch { }
      }
    }
    try {
      const opened = await invoke<boolean>("open_external_url", { url });
      if (!opened && typeof window !== "undefined") {
        window.open(url, "_blank", "noopener,noreferrer");
      }
    } catch {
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

  async restartServer(): Promise<void> {
    await invoke("restart_app");
  }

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

  async listenQuickOverlay(cb: (source: string) => void): Promise<() => void> {
    const unlisten = await listen<{ source?: string }>("atlas://quick-overlay", (evt) => {
      cb(String(evt.payload?.source || "hotkey"));
    });
    return unlisten;
  }

  async listenCacheReset(cb: (source: string) => void): Promise<() => void> {
    const unlisten = await listen<{ source?: string }>("atlas://cache-reset", (evt) => {
      cb(String(evt.payload?.source || "tray"));
    });
    return unlisten;
  }

  // --- AI Locale Offline-First & RAG Documenti Locali (Fase 15) ---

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

  // --- Client MCP Esterni & Tool Discovery (Fase 16) ---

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

  // --- Standard Aperti & Domotica Real-Time (Fase 18) ---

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

  // --- ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19) ---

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
