/**
 * ATLAS HUD Frontend - Implementazione Trasporto HTTP (`server.ts`)
 *
 * Implementa AtlasTransport tramite chiamate `fetch` senza cache (`no-store`)
 * e lettura incrementale dello stream SSE per la chat in tempo reale.
 */

import type { AtlasTransport } from "./transport";
import type {
  AutoSyncResponse,
  BackupExportResponse,
  BackupImportResponse,
  CatalogoModelliAi,
  ChatSalvataMeta,
  CloudDocumentReadResult,
  CloudDocumentSearchResult,
  CloudSyncActionResponse,
  CloudSyncStatus,
  ContinuityState,
  DeviceContextOverride,
  DeviceControlResult,
  DeviceControlState,
  DeviceProfile,
  FattoMemoria,
  GoogleAuthStartResponse,
  HandoffActionResponse,
  ImpostazioniComplete,
  LaunchAppResponse,
  LocalFileReadResult,
  LocalFileSearchResult,
  MemoriaPayload,
  MemorySearchResult,
  NotifichePayload,
  PendingAction,
  ProactiveEvaluateResponse,
  ProactivePreferences,
  ProactiveState,
  ScreenshotResult,
  SmartHomeCommandResult,
  SmartHomeConfig,
  SmartHomeConfigPatch,
  SmartHomeDevice,
  SmartHomeScene,
  SmartHomeState,
  StorageStatus,
  StreamEvent,
  SystemStats,
  VoicesPayload,
  WeatherData,
  WeatherSuggestion,
  WorkspaceActionResult,
  WorkspaceOverview,
} from "./types";

// ============================================================================
// 1. Helper Richieste JSON Anti-Cache
// ============================================================================

async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, {
    cache: "no-store",
    ...init,
    headers: {
      ...(init?.body ? { "Content-Type": "application/json" } : {}),
      ...(init?.headers || {}),
    },
  });
  if (!resp.ok) {
    let msg = `Errore HTTP ${resp.status}`;
    try {
      const errBody = await resp.json();
      if (errBody && typeof errBody.errore === "string") msg = errBody.errore;
    } catch { }
    throw new Error(msg);
  }
  return (await resp.json()) as T;
}

// ============================================================================
// 2. Implementazione HttpTransport
// ============================================================================

export class HttpTransport implements AtlasTransport {
  isDesktopNative(): boolean {
    return false;
  }

  async getSettings(forceRefresh = false): Promise<ImpostazioniComplete> {
    const url = forceRefresh ? "/api/settings?force_refresh=1" : "/api/settings";
    return requestJson<ImpostazioniComplete>(url);
  }

  async saveSettings(patch: Record<string, unknown>): Promise<ImpostazioniComplete> {
    return requestJson<ImpostazioniComplete>("/api/settings", {
      method: "POST",
      body: JSON.stringify(patch),
    });
  }

  async syncModels(forceRefresh = false): Promise<CatalogoModelliAi> {
    return requestJson<CatalogoModelliAi>("/api/ai/models", {
      method: "POST",
      body: JSON.stringify({ force_refresh: forceRefresh }),
    });
  }

  async streamChat(
    message: string,
    weatherContext: WeatherData | null,
    onEvent: (evt: StreamEvent) => void,
  ): Promise<void> {
    const resp = await fetch("/api/chat/stream", {
      method: "POST",
      cache: "no-store",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ message, weather_context: weatherContext }),
    });
    if (!resp.ok || !resp.body) {
      throw new Error("Errore connessione stream AI");
    }
    const reader = resp.body.getReader();
    const decoder = new TextDecoder("utf-8");
    let buffer = "";

    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const lines = buffer.split("\n\n");
      buffer = lines.pop() || "";
      for (const chunk of lines) {
        const trimmed = chunk.trim();
        if (!trimmed.startsWith("data:")) continue;
        try {
          const evt = JSON.parse(trimmed.slice(5).trim()) as StreamEvent;
          onEvent(evt);
        } catch { }
      }
    }
  }

  async clearChat(): Promise<void> {
    await requestJson("/api/chat/clear", { method: "POST" });
  }

  async truncateChat(keepCount: number): Promise<void> {
    await requestJson("/api/chat/truncate", {
      method: "POST",
      body: JSON.stringify({ keep_count: keepCount }),
    });
  }

  async forkChat(keepCount: number): Promise<void> {
    await requestJson("/api/chat/fork", {
      method: "POST",
      body: JSON.stringify({ keep_count: keepCount }),
    });
  }

  async getSavedChats(): Promise<{ chats: ChatSalvataMeta[]; active_id?: string | null }> {
    return requestJson("/api/chats");
  }

  async newChat(): Promise<{ ok: boolean; salvata?: ChatSalvataMeta | null }> {
    return requestJson("/api/chats/new", { method: "POST" });
  }

  async openSavedChat(chatId: string): Promise<{ ok: boolean; chat?: ChatSalvataMeta }> {
    return requestJson(`/api/chats/${encodeURIComponent(chatId)}/open`, { method: "POST" });
  }

  async deleteSavedChat(chatId: string): Promise<{ eliminata: boolean }> {
    return requestJson(`/api/chats/${encodeURIComponent(chatId)}`, { method: "DELETE" });
  }

  async getMemory(): Promise<MemoriaPayload> {
    return requestJson("/api/memory");
  }

  async addMemory(testo: string): Promise<FattoMemoria> {
    return requestJson("/api/memory", {
      method: "POST",
      body: JSON.stringify({ testo }),
    });
  }

  async deleteMemory(fattoId: number): Promise<void> {
    await requestJson(`/api/memory/${fattoId}`, { method: "DELETE" });
  }

  async getStorageStatus(): Promise<StorageStatus> {
    return requestJson("/api/storage/status");
  }

  async searchMemory(query: string, limit = 20): Promise<MemorySearchResult> {
    return requestJson(`/api/memory/search?q=${encodeURIComponent(query)}&limit=${encodeURIComponent(limit)}`);
  }

  async exportBackup(passphrase: string | null, includeKeys: boolean): Promise<BackupExportResponse> {
    return requestJson("/api/backup/export", {
      method: "POST",
      body: JSON.stringify({ passphrase, include_keys: includeKeys }),
    });
  }

  async importBackup(
    content: string,
    passphrase: string | null,
    mode: "merge" | "replace",
  ): Promise<BackupImportResponse> {
    return requestJson("/api/backup/import", {
      method: "POST",
      body: JSON.stringify({ content, passphrase, mode }),
    });
  }

  async getCloudSyncStatus(): Promise<CloudSyncStatus> {
    return requestJson("/api/cloud/status");
  }

  async configureGoogleOAuth(
    clientId: string,
    clientSecret: string | null = null,
  ): Promise<CloudSyncStatus> {
    return this.configureCloudOAuth("google", clientId, clientSecret);
  }

  async configureCloudOAuth(
    provider: "google" | "microsoft",
    clientId: string,
    clientSecret: string | null = null,
  ): Promise<CloudSyncStatus> {
    return requestJson("/api/cloud/oauth/config", {
      method: "POST",
      body: JSON.stringify({ provider, client_id: clientId, client_secret: clientSecret }),
    });
  }

  async startGoogleAuth(flow: "pkce" | "device"): Promise<GoogleAuthStartResponse> {
    return this.startCloudAuth("google", flow);
  }

  async startCloudAuth(
    provider: "google" | "microsoft",
    flow: "pkce" | "device",
  ): Promise<GoogleAuthStartResponse> {
    return requestJson("/api/cloud/oauth/start", {
      method: "POST",
      body: JSON.stringify({ provider, flow }),
    });
  }

  async cancelGoogleAuth(): Promise<boolean> {
    return this.cancelCloudAuth();
  }

  async cancelCloudAuth(): Promise<boolean> {
    const res = await requestJson<{ ok: boolean }>("/api/cloud/oauth/cancel", { method: "POST" });
    return Boolean(res.ok);
  }

  async disconnectGoogle(): Promise<CloudSyncStatus> {
    return this.disconnectCloud("google");
  }

  async disconnectCloud(provider: "google" | "microsoft"): Promise<CloudSyncStatus> {
    return requestJson("/api/cloud/oauth/disconnect", {
      method: "POST",
      body: JSON.stringify({ provider }),
    });
  }

  async syncGoogleDrive(
    action: "sync" | "push" | "pull",
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncActionResponse> {
    return this.syncCloud("google", action, passphrase, includeKeys);
  }

  async syncCloud(
    provider: "google" | "microsoft",
    action: "sync" | "push" | "pull",
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncActionResponse> {
    return requestJson("/api/cloud/sync", {
      method: "POST",
      body: JSON.stringify({ provider, action, passphrase, include_keys: includeKeys }),
    });
  }

  async saveCloudPassphrase(
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncStatus> {
    return requestJson("/api/cloud/passphrase", {
      method: "POST",
      body: JSON.stringify({ passphrase, include_keys: includeKeys }),
    });
  }

  async getContinuityState(): Promise<ContinuityState> {
    return requestJson("/api/continuity/state");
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
    return requestJson("/api/continuity/config", {
      method: "POST",
      body: JSON.stringify({
        enabled,
        provider,
        interval_minutes: options.interval_minutes,
        pause_on_low_battery: options.pause_on_low_battery,
        allow_background: options.allow_background,
        daily_backup_hour: options.daily_backup_hour,
      }),
    });
  }

  async runAutoSync(reason: "check" | "push" = "check"): Promise<AutoSyncResponse> {
    return requestJson("/api/continuity/sync", {
      method: "POST",
      body: JSON.stringify({ reason }),
    });
  }

  async acceptSessionHandoff(): Promise<HandoffActionResponse> {
    return requestJson("/api/continuity/handoff/accept", { method: "POST" });
  }

  async dismissSessionHandoff(): Promise<ContinuityState> {
    return requestJson("/api/continuity/handoff/dismiss", { method: "POST" });
  }

  async getWorkspaceOverview(): Promise<WorkspaceOverview> {
    return requestJson("/api/workspace/overview");
  }

  async executeWorkspaceAction(action: PendingAction): Promise<WorkspaceActionResult> {
    return requestJson("/api/workspace/action", {
      method: "POST",
      body: JSON.stringify(action),
    });
  }

  async searchCloudDocuments(
    query = "",
    provider?: string,
    limit = 20,
  ): Promise<CloudDocumentSearchResult> {
    const qs = new URLSearchParams();
    if (query.trim()) qs.set("q", query.trim());
    if (provider && provider !== "all") qs.set("provider", provider);
    qs.set("limit", String(limit));
    return requestJson(`/api/workspace/documents?${qs.toString()}`);
  }

  async readCloudDocument(
    provider: string,
    fileId: string,
    name = "",
    mimeType = "",
    summarize = false,
  ): Promise<CloudDocumentReadResult> {
    return requestJson("/api/workspace/documents/read", {
      method: "POST",
      body: JSON.stringify({
        provider,
        file_id: fileId,
        name,
        mime_type: mimeType,
        summarize,
      }),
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
      window.open(url, "_blank", "noopener,noreferrer");
    }
  }

  async getStats(): Promise<SystemStats> {
    return requestJson("/api/status");
  }

  async getDeviceProfile(forceRefresh = false): Promise<DeviceProfile> {
    return requestJson(forceRefresh ? "/api/device?refresh=1" : "/api/device");
  }

  async syncDeviceContext(override: DeviceContextOverride): Promise<DeviceProfile> {
    return requestJson("/api/device/context", {
      method: "POST",
      body: JSON.stringify(override),
    });
  }

  async launchApp(query: string): Promise<LaunchAppResponse> {
    return requestJson("/api/apps/launch", {
      method: "POST",
      body: JSON.stringify({ query }),
    });
  }

  async getDeviceControlState(): Promise<DeviceControlState> {
    return requestJson("/api/device/controls");
  }

  async runMediaControl(action: string, value?: number): Promise<DeviceControlResult> {
    return requestJson("/api/device/media", {
      method: "POST",
      body: JSON.stringify({ action, value }),
    });
  }

  async setScreenBrightness(level: number): Promise<DeviceControlResult> {
    return requestJson("/api/device/brightness", {
      method: "POST",
      body: JSON.stringify({ level }),
    });
  }

  async runPowerAction(action: "lock" | "sleep"): Promise<DeviceControlResult> {
    return requestJson("/api/device/power", {
      method: "POST",
      body: JSON.stringify({ action }),
    });
  }

  async captureScreenshot(analyze = false, prompt?: string): Promise<ScreenshotResult> {
    return requestJson("/api/device/screenshot", {
      method: "POST",
      body: JSON.stringify({ analyze, prompt }),
    });
  }

  async saveAllowedFileDirs(dirs: string[]): Promise<string[]> {
    return requestJson("/api/files/dirs", {
      method: "POST",
      body: JSON.stringify({ dirs }),
    });
  }

  async searchLocalFiles(query = "", limit = 40): Promise<LocalFileSearchResult> {
    return requestJson(`/api/files/search?q=${encodeURIComponent(query)}&limit=${limit}`);
  }

  async readLocalFile(path: string, maxChars?: number): Promise<LocalFileReadResult> {
    return requestJson("/api/files/read", {
      method: "POST",
      body: JSON.stringify({ path, max_chars: maxChars }),
    });
  }

  async getWeather(params = ""): Promise<WeatherData> {
    const url = params ? `/api/weather?${params}` : "/api/weather";
    return requestJson<WeatherData>(url);
  }

  async suggestCities(query: string): Promise<WeatherSuggestion[]> {
    return requestJson(`/api/weather/suggest?q=${encodeURIComponent(query)}`);
  }

  async getVoices(): Promise<VoicesPayload> {
    return requestJson("/api/voices");
  }

  async selectVoice(voiceId: string): Promise<{ ok: boolean; current: string }> {
    return requestJson("/api/voices/select", {
      method: "POST",
      body: JSON.stringify({ voice: voiceId }),
    });
  }

  async synthesizeTts(text: string, voiceId: string | null = null): Promise<Blob> {
    const payload = voiceId ? { text, voice: voiceId } : { text };
    const resp = await fetch("/api/tts", {
      method: "POST",
      cache: "no-store",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    if (!resp.ok) {
      throw new Error(`Errore TTS HTTP ${resp.status}`);
    }
    return await resp.blob();
  }

  async getNotifications(): Promise<NotifichePayload> {
    return requestJson("/api/notifications");
  }

  async clearNotifications(): Promise<NotifichePayload> {
    return requestJson("/api/notifications/clear", { method: "POST" });
  }

  async getProactiveState(): Promise<ProactiveState> {
    return requestJson("/api/proactive/state");
  }

  async saveProactivePrefs(prefs: ProactivePreferences): Promise<ProactiveState> {
    return requestJson("/api/proactive/prefs", {
      method: "POST",
      body: JSON.stringify(prefs),
    });
  }

  async evaluateProactive(
    forceBriefing = false,
    weatherContext: WeatherData | null = null,
  ): Promise<ProactiveEvaluateResponse> {
    return requestJson("/api/proactive/evaluate", {
      method: "POST",
      body: JSON.stringify({ force_briefing: forceBriefing, weather_context: weatherContext }),
    });
  }

  async dismissProactiveAlert(alertId: string): Promise<ProactiveState> {
    return requestJson("/api/proactive/dismiss", {
      method: "POST",
      body: JSON.stringify({ alert_id: alertId }),
    });
  }

  async resetProactiveHabits(): Promise<ProactiveState> {
    return requestJson("/api/proactive/habits/reset", { method: "POST" });
  }

  async getSmartHomeState(): Promise<SmartHomeState> {
    return requestJson("/api/smarthome/state");
  }

  async saveSmartHomeConfig(patch: SmartHomeConfigPatch): Promise<SmartHomeConfig> {
    return requestJson("/api/smarthome/config", {
      method: "POST",
      body: JSON.stringify(patch),
    });
  }

  async upsertSmartHomeDevice(device: SmartHomeDevice): Promise<SmartHomeDevice> {
    return requestJson("/api/smarthome/devices", {
      method: "POST",
      body: JSON.stringify(device),
    });
  }

  async removeSmartHomeDevice(deviceId: string): Promise<boolean> {
    const res = await requestJson<{ ok: boolean }>(
      `/api/smarthome/devices/${encodeURIComponent(deviceId)}`,
      { method: "DELETE" },
    );
    return Boolean(res.ok);
  }

  async upsertSmartHomeScene(scene: SmartHomeScene): Promise<SmartHomeScene> {
    return requestJson("/api/smarthome/scenes", {
      method: "POST",
      body: JSON.stringify(scene),
    });
  }

  async removeSmartHomeScene(sceneId: string): Promise<boolean> {
    const res = await requestJson<{ ok: boolean }>(
      `/api/smarthome/scenes/${encodeURIComponent(sceneId)}`,
      { method: "DELETE" },
    );
    return Boolean(res.ok);
  }

  async runSmartHomeCommand(
    deviceId: string,
    command: string,
    value?: unknown,
    confirmed = false,
  ): Promise<SmartHomeCommandResult> {
    return requestJson("/api/smarthome/command", {
      method: "POST",
      body: JSON.stringify({ device_id: deviceId, command, value, confirmed }),
    });
  }

  async runSmartHomeScene(
    sceneId: string,
    confirmed = false,
  ): Promise<SmartHomeCommandResult> {
    return requestJson("/api/smarthome/scene/run", {
      method: "POST",
      body: JSON.stringify({ scene_id: sceneId, confirmed }),
    });
  }

  async restartServer(): Promise<void> {
    await fetch("/api/restart", { method: "POST", cache: "no-store" });
  }

  async shutdownServer(): Promise<void> {
    await fetch("/api/shutdown", { method: "POST", cache: "no-store" });
  }
}
