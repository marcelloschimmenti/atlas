/**
 * ATLAS HUD Frontend - Astrazione Trasporto Dati (Tauri 2 IPC / Vega OS / Browser Preview)
 *
 * Isola la UI e gli hook React 19 dal canale nativo sottostante:
 * usa `TauriTransport` (IPC Rust su Desktop, Android/Fire TV e iOS),
 * `VegaTransport` (bridge C++ su Amazon Vega OS) oppure `BrowserPreviewTransport`
 * (mock locale su `localStorage` per anteprima CSS/layout in Chrome DevTools).
 */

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
  ImageAnalysisResult,
  ImpostazioniComplete,
  LanDiscoveryResult,
  LaunchAppResponse,
  LocalAiActionResult,
  LocalAiGuide,
  LocalFileReadResult,
  LocalFileSearchResult,
  LocalAiProbeResult,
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
import { BrowserPreviewTransport } from "./browserPreviewTransport";
import {
  getStoredWebToken,
  HttpTransport,
  probeHttpBridge,
  verifyHttpBridgeToken,
} from "./httpTransport";
import { isTauriRuntime, TauriTransport } from "./tauriTransport";
import { isVegaRuntime, VegaTransport } from "./vegaTransport";

// ============================================================================
// 1. Contratto Unificato AtlasTransport
// ============================================================================

export interface AutoSyncConfigOptions {
  interval_minutes?: number;
  pause_on_low_battery?: boolean;
  allow_background?: boolean;
  daily_backup_hour?: number | null;
}

export interface AtlasTransport {
  getSettings(forceRefresh?: boolean): Promise<ImpostazioniComplete>;
  saveSettings(patch: Record<string, unknown>): Promise<ImpostazioniComplete>;
  syncModels(forceRefresh?: boolean): Promise<CatalogoModelliAi>;
  streamChat(
    message: string,
    weatherContext: WeatherData | null,
    onEvent: (evt: StreamEvent) => void,
  ): Promise<void>;
  clearChat(): Promise<void>;
  truncateChat(keepCount: number): Promise<void>;
  forkChat(keepCount: number): Promise<void>;
  getSavedChats(): Promise<{ chats: ChatSalvataMeta[]; active_id?: string | null }>;
  saveCurrentChat(): Promise<boolean>;
  newChat(): Promise<{ ok: boolean; salvata?: ChatSalvataMeta | null }>;
  openSavedChat(chatId: string): Promise<{ ok: boolean; chat?: ChatSalvataMeta }>;
  deleteSavedChat(chatId: string): Promise<{ eliminata: boolean }>;
  getMemory(): Promise<MemoriaPayload>;
  addMemory(testo: string): Promise<FattoMemoria>;
  deleteMemory(fattoId: number): Promise<void>;
  getStorageStatus(): Promise<StorageStatus>;
  searchMemory(query: string, limit?: number): Promise<MemorySearchResult>;
  exportBackup(passphrase: string | null, includeKeys: boolean): Promise<BackupExportResponse>;
  importBackup(
    content: string,
    passphrase: string | null,
    mode: "merge" | "replace",
  ): Promise<BackupImportResponse>;
  getCloudSyncStatus(): Promise<CloudSyncStatus>;
  configureGoogleOAuth(clientId: string, clientSecret?: string | null): Promise<CloudSyncStatus>;
  configureCloudOAuth(
    provider: CloudProviderId,
    clientId: string,
    clientSecret?: string | null,
  ): Promise<CloudSyncStatus>;
  startGoogleAuth(flow: "pkce" | "device"): Promise<GoogleAuthStartResponse>;
  startCloudAuth(provider: CloudProviderId, flow: "pkce" | "device"): Promise<GoogleAuthStartResponse>;
  cancelGoogleAuth(): Promise<boolean>;
  cancelCloudAuth(): Promise<boolean>;
  disconnectGoogle(): Promise<CloudSyncStatus>;
  disconnectCloud(provider: CloudProviderId): Promise<CloudSyncStatus>;
  syncGoogleDrive(
    action: "sync" | "push" | "pull",
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncActionResponse>;
  syncCloud(
    provider: CloudProviderId,
    action: "sync" | "push" | "pull",
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncActionResponse>;
  saveCloudPassphrase(
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncStatus>;
  getContinuityState(): Promise<ContinuityState>;
  configureAutoSync(
    enabled: boolean,
    provider?: string | null,
    options?: AutoSyncConfigOptions,
  ): Promise<ContinuityState>;
  runAutoSync(reason?: "check" | "push" | "startup" | "shutdown"): Promise<AutoSyncResponse>;
  acceptSessionHandoff(): Promise<HandoffActionResponse>;
  dismissSessionHandoff(): Promise<ContinuityState>;
  getWorkspaceOverview(): Promise<WorkspaceOverview>;
  executeWorkspaceAction(action: PendingAction): Promise<WorkspaceActionResult>;
  searchCloudDocuments(
    query?: string,
    provider?: string,
    limit?: number,
  ): Promise<CloudDocumentSearchResult>;
  readCloudDocument(
    provider: string,
    fileId: string,
    name?: string,
    mimeType?: string,
    summarize?: boolean,
  ): Promise<CloudDocumentReadResult>;
  openExternalUrl?(url: string): Promise<void>;
  getStats(): Promise<SystemStats>;
  getDeviceProfile(forceRefresh?: boolean): Promise<DeviceProfile>;
  syncDeviceContext(override: DeviceContextOverride): Promise<DeviceProfile>;
  launchApp(query: string): Promise<LaunchAppResponse>;
  getDeviceControlState(): Promise<DeviceControlState>;
  runMediaControl(action: string, value?: number): Promise<DeviceControlResult>;
  setScreenBrightness(level: number): Promise<DeviceControlResult>;
  runPowerAction(action: "lock" | "sleep"): Promise<DeviceControlResult>;
  captureScreenshot(analyze?: boolean, prompt?: string): Promise<ScreenshotResult>;
  saveAllowedFileDirs(dirs: string[]): Promise<string[]>;
  searchLocalFiles(query?: string, limit?: number): Promise<LocalFileSearchResult>;
  readLocalFile(path: string, maxChars?: number): Promise<LocalFileReadResult>;
  getWeather(params?: string): Promise<WeatherData>;
  suggestCities(query: string): Promise<WeatherSuggestion[]>;
  getVoices(): Promise<VoicesPayload>;
  selectVoice(voiceId: string): Promise<{ ok: boolean; current: string }>;
  synthesizeTts(text: string, voiceId?: string | null): Promise<Blob>;
  getLocalVoiceStatus?(): Promise<LocalVoiceStatus>;
  saveLocalVoiceConfig?(config: LocalVoiceConfig): Promise<LocalVoiceStatus>;
  transcribeLocalAudio?(
    audioBase64: string,
    filename?: string,
    language?: string,
  ): Promise<LocalSttResult>;
  getNotifications(): Promise<NotifichePayload>;
  clearNotifications(): Promise<NotifichePayload>;
  getProactiveState(): Promise<ProactiveState>;
  saveProactivePrefs(prefs: ProactivePreferences): Promise<ProactiveState>;
  evaluateProactive(
    forceBriefing?: boolean,
    weatherContext?: WeatherData | null,
  ): Promise<ProactiveEvaluateResponse>;
  dismissProactiveAlert(alertId: string): Promise<ProactiveState>;
  resetProactiveHabits(): Promise<ProactiveState>;
  getSmartHomeState(): Promise<SmartHomeState>;
  saveSmartHomeConfig(patch: SmartHomeConfigPatch): Promise<SmartHomeConfig>;
  upsertSmartHomeDevice(device: SmartHomeDevice): Promise<SmartHomeDevice>;
  removeSmartHomeDevice(deviceId: string): Promise<boolean>;
  upsertSmartHomeScene(scene: SmartHomeScene): Promise<SmartHomeScene>;
  removeSmartHomeScene(sceneId: string): Promise<boolean>;
  runSmartHomeCommand(
    deviceId: string,
    command: string,
    value?: unknown,
    confirmed?: boolean,
  ): Promise<SmartHomeCommandResult>;
  runSmartHomeScene(sceneId: string, confirmed?: boolean): Promise<SmartHomeCommandResult>;
  analyzeImage(
    imageB64: string,
    mimeType: string,
    mode?: VisionAnalysisMode,
    prompt?: string,
    saveAsNote?: boolean,
  ): Promise<ImageAnalysisResult>;
  analyzeScreenContext(
    mode?: VisionAnalysisMode,
    prompt?: string,
    saveAsNote?: boolean,
  ): Promise<ImageAnalysisResult>;
  readClipboard(): Promise<ClipboardTextResult>;
  processClipboard(
    text: string,
    action: ClipboardActionKind,
    customPrompt?: string,
    saveAsNote?: boolean,
  ): Promise<ClipboardProcessResult>;
  listSnippets(): Promise<SnippetTemplate[]>;
  upsertSnippet(
    id: string | null,
    title: string,
    category: string,
    trigger: string,
    body: string,
  ): Promise<SnippetTemplate[]>;
  deleteSnippet(id: string): Promise<SnippetTemplate[]>;
  generateSnippet(
    templateId: string,
    notes: string,
    subject?: string,
    useAi?: boolean,
  ): Promise<SnippetGenerateResult>;
  getRoutinesFocusOverview(): Promise<RoutinesFocusOverview>;
  upsertRoutine(rule: RoutineRule): Promise<RoutineRule[]>;
  deleteRoutine(id: string): Promise<RoutineRule[]>;
  runRoutine(id: string): Promise<RoutineRunResult>;
  evaluateContextRoutines(
    lat?: number,
    lon?: number,
    eventKind?: string,
  ): Promise<RoutineRunResult[]>;
  startFocusSession(
    mode: string,
    label: string,
    durationMinutes: number,
    silenceNotifications: boolean,
  ): Promise<FocusSessionState>;
  stopFocusSession(completed: boolean): Promise<FocusSessionState>;
  saveNotificationFilter(config: NotificationFilterConfig): Promise<NotificationFilterConfig>;
  querySemanticMemory(
    query: string,
    includeWorkspace?: boolean,
    useAi?: boolean,
  ): Promise<SemanticQueryResult>;
  listMeetings(): Promise<MeetingRecord[]>;
  analyzeMeetingTranscript(
    title: string,
    transcript: string,
    durationSec?: number,
    useAi?: boolean,
  ): Promise<MeetingRecord>;
  deleteMeeting(id: string): Promise<MeetingRecord[]>;
  exportMeetingAction(
    meetingId: string,
    actionId: string,
    target: "note" | "workspace_task",
  ): Promise<MeetingExportResult>;
  getMessagingState(): Promise<MessagingState>;
  saveMessagingConfig(patch: MessagingConfigPatch): Promise<MessagingState>;
  upsertMessagingContact(contact: MessagingContact): Promise<MessagingContact[]>;
  deleteMessagingContact(id: string): Promise<MessagingContact[]>;
  syncTelegramInbox(): Promise<MessagingState>;
  sendQuickMessage(
    channel: "telegram" | "whatsapp",
    recipient: string,
    text: string,
    confirmed: boolean,
  ): Promise<SendMessageResult>;
  scanPcMaintenance(minSizeMb?: number): Promise<PcMaintenanceReport>;
  deleteMaintenanceFile(path: string, confirmed: boolean): Promise<MaintenanceDeleteResult>;
  getNetworkSecuritySnapshot(): Promise<NetworkSecuritySnapshot>;
  saveNetworkMonitorConfig(config: NetworkMonitorConfig): Promise<NetworkMonitorConfig>;
  getAutomationOverview(): Promise<AutomationOverview>;
  upsertDevTarget(target: DevWatchTarget): Promise<DevWatchTarget[]>;
  deleteDevTarget(id: string): Promise<DevWatchTarget[]>;
  checkDevTarget(id: string, runScript?: boolean): Promise<DevWatchCheckResult>;
  upsertWebWatch(watch: WebPageWatch): Promise<WebPageWatch[]>;
  deleteWebWatch(id: string): Promise<WebPageWatch[]>;
  checkWebWatch(id: string): Promise<WebPageWatch>;
  upsertFormProfile(profile: FormAutofillProfile): Promise<FormAutofillProfile[]>;
  deleteFormProfile(id: string): Promise<FormAutofillProfile[]>;
  // AI Locale Offline-First, Ollama Multipiattaforma & RAG Documenti Locali (Fasi 15 / v5.1)
  probeLocalAi(url?: string | null): Promise<LocalAiProbeResult>;
  getLocalAiGuide(): Promise<LocalAiGuide>;
  installLocalOllama(): Promise<LocalAiActionResult>;
  startLocalOllama(): Promise<LocalAiActionResult>;
  pullLocalOllamaModel(model: string): Promise<LocalAiActionResult>;
  getOnDeviceSlmStatus(): Promise<OnDeviceSlmStatus>;
  downloadOnDeviceSlmModel(modelId: string): Promise<LocalAiActionResult>;
  deleteOnDeviceSlmModel(modelId: string): Promise<LocalAiActionResult>;
  getRagStatus(): Promise<RagIndexStatus>;
  indexRagDocuments(force?: boolean): Promise<RagIndexResult>;
  searchRagDocuments(query: string, limit?: number): Promise<RagSearchResult>;
  clearRagIndex(): Promise<RagIndexStatus>;
  // Client MCP Esterni & Tool Discovery (Fase 16)
  listMcpServers(): Promise<McpServerConfig[]>;
  upsertMcpServer(input: McpServerInput): Promise<McpServerConfig[]>;
  deleteMcpServer(serverId: string): Promise<McpServerConfig[]>;
  syncMcpServerTools(serverId: string): Promise<McpServerConfig>;
  callMcpTool(
    serverId: string,
    toolName: string,
    argumentsJson: Record<string, unknown>,
    confirmed?: boolean,
  ): Promise<McpToolCallResult>;
  // Standard Aperti & Domotica Real-Time (Fase 18)
  listOpenAccounts(): Promise<OpenAccountConfig[]>;
  upsertOpenAccount(input: OpenAccountInput): Promise<OpenAccountConfig[]>;
  deleteOpenAccount(id: string): Promise<OpenAccountConfig[]>;
  syncOpenStandards(): Promise<OpenStandardsOverview>;
  sendOpenSmtpEmail(
    accountId: string,
    to: string,
    subject: string,
    body: string,
    confirmed?: boolean,
  ): Promise<OpenSmtpSendResult>;
  getMqttConfig(): Promise<MqttConfig>;
  saveMqttConfig(input: MqttConfigInput): Promise<MqttConfig>;
  publishMqttMessage(topic: string, payload: string): Promise<MqttPublishResult>;
  discoverLanDevices(): Promise<LanDiscoveryResult>;
  syncHomeAssistantRealtime(): Promise<HaRealtimeSyncResult>;
  // ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19)
  getMeshInfo(): Promise<MeshPairingInfo>;
  regenerateMeshPin(): Promise<MeshPairingInfo>;
  discoverMeshLanCandidates(): Promise<MeshLanDiscoveryCandidate[]>;
  upsertMeshPeer(input: MeshPeerInput): Promise<MeshPeerConfig[]>;
  deleteMeshPeer(id: string): Promise<MeshPeerConfig[]>;
  syncMeshPeer(peerId: string): Promise<MeshSyncResult>;
  listUserPlugins(): Promise<UserPluginManifest[]>;
  saveUserPlugin(manifest: UserPluginManifest): Promise<UserPluginManifest[]>;
  deleteUserPlugin(id: string): Promise<UserPluginManifest[]>;
  sendNativeNotification?(title: string, body: string): Promise<boolean>;
  setWindowTheme?(light: boolean, bgHex?: string): Promise<boolean>;
  restartServer(): Promise<void>;
  shutdownServer(): Promise<void>;
  isDesktopNative?(): boolean;
  setGlobalShortcut?(
    enabled: boolean,
    shortcut?: string,
  ): Promise<{ ok: boolean; enabled: boolean; shortcut: string; error?: string }>;
  getAutostartStatus?(): Promise<AutostartStatus>;
  setAutostart?(enabled: boolean): Promise<AutostartStatus>;
  getWebBridgeStatus?(): Promise<WebBridgeStatus>;
  configureWebBridge?(
    enabled: boolean,
    lanEnabled: boolean,
    port?: number | null,
  ): Promise<WebBridgeStatus>;
  regenerateWebBridgeToken?(): Promise<WebBridgeStatus>;
  listenQuickOverlay?(cb: (source: string) => void): Promise<() => void>;
  listenCacheReset?(cb: (source: string) => void): Promise<() => void>;
}

// ============================================================================
// 2. Registro Trasporto Attivo & Auto-Rilevamento
// ============================================================================

export interface TransportInitResult {
  mode: "tauri" | "vega" | "http" | "preview";
  authRequired: boolean;
}

let activeTransport: AtlasTransport = isTauriRuntime()
  ? new TauriTransport()
  : isVegaRuntime()
    ? new VegaTransport()
    : new BrowserPreviewTransport();

/** Restituisce l'istanza corrente di AtlasTransport (Tauri IPC, Bridge Vega OS, HTTP o Preview). */
export function getTransport(): AtlasTransport {
  return activeTransport;
}

/** Sostituisce il trasporto attivo (usato da Tauri 2, HTTP Bridge o Vega OS). */
export function setTransport(transport: AtlasTransport): void {
  activeTransport = transport;
}

/**
 * Rileva il miglior canale disponibile all'avvio browser:
 * se il Bridge HTTP/SSE Rust risponde su `/api/health`, attiva `HttpTransport`,
 * altrimenti mantiene `BrowserPreviewTransport` mock in `localStorage`.
 */
export async function initTransport(): Promise<TransportInitResult> {
  if (isTauriRuntime()) {
    activeTransport = new TauriTransport();
    return { mode: "tauri", authRequired: false };
  }
  if (isVegaRuntime()) {
    activeTransport = new VegaTransport();
    return { mode: "vega", authRequired: false };
  }

  const health = await probeHttpBridge();
  if (!health) {
    activeTransport = new BrowserPreviewTransport();
    return { mode: "preview", authRequired: false };
  }

  activeTransport = new HttpTransport();
  if (!health.auth_required) {
    return { mode: "http", authRequired: false };
  }

  const token = getStoredWebToken();
  if (!token) {
    return { mode: "http", authRequired: true };
  }

  const check = await verifyHttpBridgeToken(token);
  return { mode: "http", authRequired: !check.ok };
}
