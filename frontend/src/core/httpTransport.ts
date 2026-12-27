/**
 * ATLAS HUD Frontend - Implementazione Trasporto HTTP/SSE (Bridge Rust / Web Companion)
 *
 * Ruolo del modulo:
 *   Connette il frontend React 19 al backend condiviso `atlas-core` esposto tramite
 *   `axum` (`WebBridgeManager`) su loopback `127.0.0.1:47821` (o tramite proxy Vite
 *   durante `npm run dev`) oppure da altri dispositivi sulla rete locale LAN.
 *
 * Architettura e flusso dati:
 *   - Rilevamento → `probeHttpBridge()` interroga `GET /api/health` con timeout breve
 *     (1400 ms) per evitare ritardi all'avvio se il server non è attivo.
 *   - Autenticazione LAN → il token/PIN può arrivare in query string (`?token=...`),
 *     viene subito spostato in `localStorage` (`atlas_web_bridge_token`) e rimosso
 *     dall'URL tramite `history.replaceState` per non lasciarlo nella cronologia.
 *     Ogni richiesta invia l'header `X-Atlas-Token`; su HTTP `401` viene emesso
 *     l'evento DOM globale `atlas-web-auth-required`.
 *   - RPC generiche → `POST /api/rpc/<metodo>` con payload JSON (`camelCase`).
 *   - Streaming chat → `POST /api/chat/stream` con `Accept: text/event-stream` e parser
 *     SSE manuale su `ReadableStream` (supporta sia `\r\n\r\n` sia `\n\n` e righe `data:` multiple).
 *   - Sintesi vocale → `POST /api/tts` restituisce direttamente il flusso binario `Blob`.
 *
 * Vincoli di sicurezza:
 *   - `shutdownServer()` è intenzionalmente disabilitato (no-op) per impedire che un client
 *     browser remoto spenga accidentalmente l'host desktop principale.
 *   - `isDesktopNative()` restituisce sempre `false` perché il client gira in un browser.
 */

import type { AtlasTransport, AutoSyncConfigOptions } from "./transport";
import type {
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
// 1. Costanti, Gestione Token LAN & Probe Health
// ============================================================================

/** Chiave `localStorage` usata per persistere il PIN/Token del Bridge HTTP LAN. */
const WEB_TOKEN_STORAGE_KEY = "atlas_web_bridge_token";
/** Evento DOM globale emesso quando il Bridge risponde `401 Unauthorized` per aprire la schermata PIN. */
export const WEB_AUTH_REQUIRED_EVENT = "atlas-web-auth-required";

/**
 * Payload restituito dall'endpoint di diagnostica `GET /api/health` del Web Bridge Rust.
 */
export interface HttpBridgeHealth {
  /** `true` quando il server HTTP `axum` è operativo. */
  ok: boolean;
  /** Identificativo fisso dell'applicazione (`"ATLAS"`) per evitare falsi positivi su altri server. */
  app: string;
  /** Versione SemVer del backend in esecuzione. */
  version: string;
  /** `true` se l'esposizione sulla rete locale LAN è abilitata dall'host. */
  lan_enabled: boolean;
  /** `true` se la richiesta corrente proviene dall'interfaccia di loopback locale. */
  is_loopback: boolean;
  /** `true` se le chiamate RPC/SSE richiedono un header `X-Atlas-Token` valido. */
  auth_required: boolean;
}

/**
 * Legge l'eventuale PIN/Token salvato in `localStorage` o passato nell'URL (`?token=`).
 *
 * Comportamento di sicurezza:
 *   Se il token è presente nella query string (es. scansione QR dal dispositivo mobile),
 *   viene immediatamente memorizzato in `localStorage` e ripulito dalla barra degli
 *   indirizzi via `history.replaceState` così da non esporlo in screenshot, referer o cronologia.
 *
 * @returns Token ripulito da spazi iniziali/finali, oppure stringa vuota se assente o inaccessibile.
 */
export function getStoredWebToken(): string {
  if (typeof window === "undefined") return "";
  try {
    const url = new URL(window.location.href);
    const fromQuery = (url.searchParams.get("token") || "").trim();
    if (fromQuery) {
      // Sposta il segreto dalla URL allo storage locale per evitare leak via Referer/cronologia.
      window.localStorage.setItem(WEB_TOKEN_STORAGE_KEY, fromQuery);
      url.searchParams.delete("token");
      window.history.replaceState({}, "", url.toString());
      return fromQuery;
    }
    return (window.localStorage.getItem(WEB_TOKEN_STORAGE_KEY) || "").trim();
  } catch {
    return "";
  }
}

/**
 * Salva o rimuove il PIN/Token LAN per le successive richieste HTTP verso il bridge.
 * Passando una stringa vuota o composta solo da spazi, il token viene cancellato.
 */
export function setStoredWebToken(token: string): void {
  if (typeof window === "undefined") return;
  try {
    const clean = token.trim();
    if (clean) {
      window.localStorage.setItem(WEB_TOKEN_STORAGE_KEY, clean);
    } else {
      window.localStorage.removeItem(WEB_TOKEN_STORAGE_KEY);
    }
  } catch {
    // Storage non scrivibile (es. navigazione privata restrittiva o quota esaurita).
  }
}

/**
 * Esegue una verifica rapida (`GET /api/health`) per stabilire se il Bridge HTTP/SSE
 * di ATLAS è raggiungibile sull'origine specificata.
 *
 * Dettagli tecnici:
 *   - Timeout rigido di 1400 ms tramite `AbortController` per non rallentare il boot in modalità preview.
 *   - `cache: "no-store"` garantisce che il risultato rifletta sempre lo stato reale del server.
 *   - Verifica `data.app === "ATLAS" && data.ok === true` per ignorare eventuali altri servizi locali.
 *
 * @param baseUrl Origine opzionale del server (vuota per usare la stessa origine del frontend).
 * @returns Oggetto `HttpBridgeHealth` normalizzato, oppure `null` se irraggiungibile/non valido.
 */
export async function probeHttpBridge(baseUrl = ""): Promise<HttpBridgeHealth | null> {
  if (typeof fetch === "undefined") return null;
  const ctrl = new AbortController();
  // Timeout breve: se nessun server ATLAS risponde, il frontend ricade subito su BrowserPreviewTransport.
  const timer = window.setTimeout(() => ctrl.abort(), 1400);
  try {
    const res = await fetch(`${baseUrl}/api/health`, {
      method: "GET",
      cache: "no-store",
      signal: ctrl.signal,
    });
    if (!res.ok) return null;
    const data = (await res.json()) as Partial<HttpBridgeHealth>;
    if (data && data.app === "ATLAS" && data.ok === true) {
      return {
        ok: true,
        app: data.app,
        version: String(data.version || ""),
        lan_enabled: Boolean(data.lan_enabled),
        is_loopback: Boolean(data.is_loopback),
        auth_required: Boolean(data.auth_required),
      };
    }
    return null;
  } catch (err) {
    // Errori di rete, CORS o timeout scaduto portano al fallback preview senza bloccare la UI.
    console.debug("[ATLAS HttpTransport] Bridge HTTP non raggiungibile, fallback preview:", err);
    return null;
  } finally {
    window.clearTimeout(timer);
  }
}

/**
 * Verifica la validità di un PIN/Token sul bridge HTTP tramite `POST /api/auth/verify`.
 * Se la verifica va a buon fine e il token non è vuoto, lo persiste automaticamente
 * in `localStorage` per tutte le chiamate RPC e SSE successive.
 *
 * @param token PIN o token inserito dall'utente.
 * @param baseUrl Origine opzionale del bridge (default stessa origine).
 * @returns Esito booleano e, in caso negativo, messaggio d'errore leggibile per la UI.
 */
export async function verifyHttpBridgeToken(
  token: string,
  baseUrl = "",
): Promise<{ ok: boolean; error?: string }> {
  try {
    const clean = token.trim();
    const res = await fetch(`${baseUrl}/api/auth/verify`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        // Invia il token sia nell'header standard sia nel body per massima compatibilità handler.
        ...(clean ? { "X-Atlas-Token": clean } : {}),
      },
      body: JSON.stringify({ token: clean }),
    });
    if (res.ok) {
      if (clean) setStoredWebToken(clean);
      return { ok: true };
    }
    const errPayload = (await res.json().catch(() => ({}))) as { error?: string };
    return { ok: false, error: errPayload.error || "PIN o Token non valido." };
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : "Errore di connessione al bridge." };
  }
}

// ============================================================================
// 2. Implementazione HttpTransport
// ============================================================================

/**
 * Trasporto reale via HTTP/SSE verso `WebBridgeManager` (`axum` su `atlas-core`).
 * Replica integralmente il contratto di `TauriTransport` usando endpoint REST/SSE.
 */
export class HttpTransport implements AtlasTransport {
  /** URL base normalizzato privo di slash finali (es. `""` per same-origin o `"http://host:47821"`). */
  private readonly baseUrl: string;

  /** @param baseUrl Eventuale origine esplicita del bridge HTTP ATLAS. */
  constructor(baseUrl = "") {
    this.baseUrl = baseUrl.replace(/\/+$/, "");
  }

  /**
   * Costruisce gli header HTTP comuni allegando automaticamente `X-Atlas-Token`
   * se un token LAN è presente in `localStorage` o nella query iniziale.
   */
  private buildHeaders(extra?: Record<string, string>): Record<string, string> {
    const headers: Record<string, string> = {
      "Content-Type": "application/json",
      ...(extra || {}),
    };
    const token = getStoredWebToken();
    if (token) {
      headers["X-Atlas-Token"] = token;
    }
    return headers;
  }

  /**
   * Esegue una chiamata RPC tipizzata verso `POST /api/rpc/<method>`.
   *
   * Gestione errori:
   *   - HTTP `401`: emette `WEB_AUTH_REQUIRED_EVENT` per consentire alla UI di richiedere
   *     nuovamente il PIN LAN e lancia un'eccezione descrittiva.
   *   - Altri codici non-2xx: estrae l'eventuale campo JSON `error` restituito da Rust.
   */
  private async rpc<T>(method: string, params: Record<string, unknown> = {}): Promise<T> {
    const res = await fetch(`${this.baseUrl}/api/rpc/${encodeURIComponent(method)}`, {
      method: "POST",
      headers: this.buildHeaders(),
      body: JSON.stringify(params),
    });

    if (res.status === 401) {
      // Notifica i componenti globali di mostrare il prompt di autenticazione LAN.
      if (typeof window !== "undefined") {
        window.dispatchEvent(new CustomEvent(WEB_AUTH_REQUIRED_EVENT));
      }
      throw new Error("Autenticazione richiesta per accedere al bridge ATLAS.");
    }

    if (!res.ok) {
      const payload = (await res.json().catch(() => ({}))) as { error?: string };
      throw new Error(payload.error || `Errore HTTP ${res.status} (${method})`);
    }

    return (await res.json()) as T;
  }

  /** Il trasporto HTTP è sempre eseguito da un client browser, mai come finestra desktop nativa. */
  isDesktopNative(): boolean {
    return false;
  }

  async getSettings(forceRefresh = false): Promise<ImpostazioniComplete> {
    return this.rpc("get_settings", { forceRefresh });
  }

  async saveSettings(patch: Record<string, unknown>): Promise<ImpostazioniComplete> {
    return this.rpc("save_settings", { patch });
  }

  async syncModels(forceRefresh = false): Promise<CatalogoModelliAi> {
    return this.rpc("sync_models", { forceRefresh });
  }

  /**
   * Avvia una chat in streaming via Server-Sent Events (`POST /api/chat/stream`).
   *
   * Nota sul perché si usa `fetch` + `ReadableStream` invece di `EventSource`:
   *   `EventSource` supporta solo richieste `GET` e non permette header personalizzati
   *   come `X-Atlas-Token` né body JSON con messaggio e contesto meteo.
   *
   * Parsing SSE incrementale:
   *   - I chunk binari UTF-8 vengono decodificati con `{ stream: true }` per non spezzare
   *     caratteri multibyte (accenti italiani, emoji) tra pacchetti TCP.
   *   - I frame sono separati da doppia newline (`\r\n\r\n` o `\n\n`).
   *   - Ogni frame raccoglie le righe che iniziano con `data:`, le unisce con `\n`,
   *     effettua il parsing JSON in `StreamEvent` e invoca `onEvent`.
   *   - Keepalive vuoti o commenti SSE non JSON vengono ignorati silenziosamente.
   */
  async streamChat(
    message: string,
    weatherContext: WeatherData | null,
    onEvent: (evt: StreamEvent) => void,
  ): Promise<void> {
    const res = await fetch(`${this.baseUrl}/api/chat/stream`, {
      method: "POST",
      headers: this.buildHeaders({ Accept: "text/event-stream" }),
      body: JSON.stringify({ message, weatherContext }),
    });

    if (res.status === 401) {
      // Anche sullo stream SSE un 401 attiva la richiesta globale di nuovo PIN/Token.
      if (typeof window !== "undefined") {
        window.dispatchEvent(new CustomEvent(WEB_AUTH_REQUIRED_EVENT));
      }
      throw new Error("Autenticazione richiesta.");
    }
    if (!res.ok || !res.body) {
      const payload = (await res.json().catch(() => ({}))) as { error?: string };
      throw new Error(payload.error || `Errore streaming HTTP ${res.status}`);
    }

    const reader = res.body.getReader();
    const decoder = new TextDecoder("utf-8");
    let buffer = "";

    // Estrae e decodifica tutte le righe `data:` contenute in un singolo frame SSE completo.
    const dispatchChunk = (frame: string) => {
      const dataLines: string[] = [];
      for (const rawLine of frame.split(/\r?\n/)) {
        if (rawLine.startsWith("data:")) {
          // Rimozione dello spazio opzionale dopo `data:` prevista dalla specifica SSE.
          dataLines.push(rawLine.slice(5).trimStart());
        }
      }
      if (dataLines.length === 0) return;
      const jsonText = dataLines.join("\n").trim();
      if (!jsonText) return;
      try {
        const evt = JSON.parse(jsonText) as StreamEvent;
        onEvent(evt);
      } catch {
        // Ignora keepalive o frame parziali non JSON
      }
    };

    // Ciclo di lettura finché il server chiude lo stream (`done === true`).
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      // `{ stream: true }` preserva eventuali sequenze UTF-8 incomplete fino al chunk successivo.
      buffer += decoder.decode(value, { stream: true });
      // Consuma tutti i frame completi delimitati da riga vuota (`\r\n\r\n` o `\n\n`).
      let sepIdx = buffer.search(/\r?\n\r?\n/);
      while (sepIdx !== -1) {
        const frame = buffer.slice(0, sepIdx);
        const delimLen = buffer.slice(sepIdx).startsWith("\r\n\r\n") ? 4 : 2;
        buffer = buffer.slice(sepIdx + delimLen);
        dispatchChunk(frame);
        sepIdx = buffer.search(/\r?\n\r?\n/);
      }
    }
    // Eventuale ultimo frame rimasto nel buffer senza riga vuota conclusiva.
    if (buffer.trim()) {
      dispatchChunk(buffer);
    }
  }

  async clearChat(): Promise<void> {
    await this.rpc("clear_chat");
  }

  async truncateChat(keepCount: number): Promise<void> {
    await this.rpc("truncate_chat", { keepCount });
  }

  async forkChat(keepCount: number): Promise<void> {
    await this.rpc("fork_chat", { keepCount });
  }

  async getSavedChats(): Promise<{ chats: ChatSalvataMeta[]; active_id?: string | null }> {
    return this.rpc("get_saved_chats");
  }

  async saveCurrentChat(): Promise<boolean> {
    return this.rpc("save_current_chat");
  }

  async newChat(): Promise<{ ok: boolean; salvata?: ChatSalvataMeta | null }> {
    return this.rpc("new_chat");
  }

  async openSavedChat(chatId: string): Promise<{ ok: boolean; chat?: ChatSalvataMeta }> {
    return this.rpc("open_saved_chat", { chatId });
  }

  async deleteSavedChat(chatId: string): Promise<{ eliminata: boolean }> {
    return this.rpc("delete_saved_chat", { chatId });
  }

  async getMemory(): Promise<MemoriaPayload> {
    return this.rpc("get_memory");
  }

  async addMemory(testo: string): Promise<FattoMemoria> {
    return this.rpc("add_memory", { testo });
  }

  async deleteMemory(fattoId: number): Promise<void> {
    await this.rpc("delete_memory", { fattoId });
  }

  async getStorageStatus(): Promise<StorageStatus> {
    return this.rpc("get_storage_status");
  }

  async searchMemory(query: string, limit = 20): Promise<MemorySearchResult> {
    return this.rpc("search_memory", { query, limit });
  }

  async exportBackup(passphrase: string | null, includeKeys: boolean): Promise<BackupExportResponse> {
    return this.rpc("export_backup", { passphrase, includeKeys });
  }

  async importBackup(
    content: string,
    passphrase: string | null,
    mode: "merge" | "replace",
  ): Promise<BackupImportResponse> {
    return this.rpc("import_backup", { content, passphrase, mode });
  }

  async getCloudSyncStatus(): Promise<CloudSyncStatus> {
    return this.rpc("get_cloud_sync_status");
  }

  async configureGoogleOAuth(clientId: string, clientSecret?: string | null): Promise<CloudSyncStatus> {
    return this.rpc("configure_google_oauth", { clientId, clientSecret: clientSecret ?? null });
  }

  async configureCloudOAuth(
    provider: CloudProviderId,
    clientId: string,
    clientSecret?: string | null,
  ): Promise<CloudSyncStatus> {
    return this.rpc("configure_cloud_oauth", {
      provider,
      clientId,
      clientSecret: clientSecret ?? null,
    });
  }

  async startGoogleAuth(flow: "pkce" | "device"): Promise<GoogleAuthStartResponse> {
    return this.rpc("start_google_auth", { flow });
  }

  async startCloudAuth(provider: CloudProviderId, flow: "pkce" | "device"): Promise<GoogleAuthStartResponse> {
    return this.rpc("start_cloud_auth", { provider, flow });
  }

  async cancelGoogleAuth(): Promise<boolean> {
    return this.rpc("cancel_google_auth");
  }

  async cancelCloudAuth(): Promise<boolean> {
    return this.rpc("cancel_cloud_auth");
  }

  async disconnectGoogle(): Promise<CloudSyncStatus> {
    return this.rpc("disconnect_google");
  }

  async disconnectCloud(provider: CloudProviderId): Promise<CloudSyncStatus> {
    return this.rpc("disconnect_cloud", { provider });
  }

  async syncGoogleDrive(
    action: "sync" | "push" | "pull",
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncActionResponse> {
    return this.rpc("sync_google_drive", { action, passphrase, includeKeys });
  }

  async syncCloud(
    provider: CloudProviderId,
    action: "sync" | "push" | "pull",
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncActionResponse> {
    return this.rpc("sync_cloud", { provider, action, passphrase, includeKeys });
  }

  async saveCloudPassphrase(passphrase: string | null, includeKeys: boolean): Promise<CloudSyncStatus> {
    return this.rpc("save_cloud_passphrase", { passphrase, includeKeys });
  }

  async setCloudIncludeKeys(includeKeys: boolean): Promise<CloudSyncStatus> {
    return this.rpc("set_cloud_include_keys", { includeKeys });
  }

  async getContinuityState(): Promise<ContinuityState> {
    return this.rpc("get_continuity_state");
  }

  /**
   * Configura l'auto-sync cloud convertendo i campi opzionali da `snake_case`
   * a `camelCase` per coerenza con la firma del handler Rust sul Web Bridge.
   */
  async configureAutoSync(
    enabled: boolean,
    provider?: string | null,
    options?: AutoSyncConfigOptions,
  ): Promise<ContinuityState> {
    return this.rpc("configure_auto_sync", {
      enabled,
      provider: provider ?? null,
      intervalMinutes: options?.interval_minutes ?? null,
      pauseOnLowBattery: options?.pause_on_low_battery ?? null,
      allowBackground: options?.allow_background ?? null,
      dailyBackupHour: options?.daily_backup_hour ?? null,
    });
  }

  async runAutoSync(reason: "check" | "push" | "startup" | "shutdown" = "check"): Promise<AutoSyncResponse> {
    return this.rpc("run_auto_sync", { reason });
  }

  async acceptSessionHandoff(): Promise<HandoffActionResponse> {
    return this.rpc("accept_session_handoff");
  }

  async dismissSessionHandoff(): Promise<ContinuityState> {
    return this.rpc("dismiss_session_handoff");
  }

  async getWorkspaceOverview(): Promise<WorkspaceOverview> {
    return this.rpc("get_workspace_overview");
  }

  async executeWorkspaceAction(action: PendingAction): Promise<WorkspaceActionResult> {
    return this.rpc("execute_workspace_action", { action });
  }

  async searchCloudDocuments(
    query = "",
    provider?: string,
    limit = 20,
  ): Promise<CloudDocumentSearchResult> {
    return this.rpc("search_cloud_documents", {
      query,
      provider: provider ?? null,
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
    return this.rpc("read_cloud_document", {
      provider,
      fileId,
      name,
      mimeType,
      summarize,
    });
  }

  /**
   * Apre un link esterno in una nuova scheda isolata (`noopener,noreferrer`)
   * per prevenire l'accesso a `window.opener` da pagine di terze parti.
   */
  async openExternalUrl(url: string): Promise<void> {
    if (url && typeof window !== "undefined") {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  }

  async getStats(): Promise<SystemStats> {
    return this.rpc("get_stats");
  }

  async getDeviceProfile(forceRefresh = false): Promise<DeviceProfile> {
    return this.rpc("get_device_profile", { forceRefresh });
  }

  async syncDeviceContext(context: DeviceContextOverride): Promise<DeviceProfile> {
    return this.rpc("sync_device_context", { context });
  }

  async launchApp(query: string): Promise<LaunchAppResponse> {
    return this.rpc("launch_app", { query });
  }

  async getDeviceControlState(): Promise<DeviceControlState> {
    return this.rpc("get_device_control_state");
  }

  async runMediaControl(action: string, value?: number): Promise<DeviceControlResult> {
    return this.rpc("run_media_control", { action, value: value ?? null });
  }

  async setScreenBrightness(level: number): Promise<DeviceControlResult> {
    return this.rpc("set_screen_brightness", { level });
  }

  async runPowerAction(action: "lock" | "sleep"): Promise<DeviceControlResult> {
    return this.rpc("run_power_action", { action });
  }

  async captureScreenshot(analyze = false, prompt?: string): Promise<ScreenshotResult> {
    return this.rpc("capture_screenshot", { analyze, prompt: prompt ?? null });
  }

  async saveAllowedFileDirs(dirs: string[]): Promise<string[]> {
    return this.rpc("save_allowed_file_dirs", { dirs });
  }

  async searchLocalFiles(query = "", limit = 40): Promise<LocalFileSearchResult> {
    return this.rpc("search_local_files", { query, limit });
  }

  async readLocalFile(path: string, maxChars?: number): Promise<LocalFileReadResult> {
    return this.rpc("read_local_file", { path, maxChars: maxChars ?? null });
  }

  async getWeather(params = ""): Promise<WeatherData> {
    return this.rpc("get_weather", { params });
  }

  async suggestCities(query: string): Promise<WeatherSuggestion[]> {
    return this.rpc("suggest_cities", { query });
  }

  async getVoices(): Promise<VoicesPayload> {
    return this.rpc("get_voices");
  }

  async selectVoice(voiceId: string): Promise<{ ok: boolean; current: string }> {
    return this.rpc("select_voice", { voiceId });
  }

  /**
   * Sintetizza il testo tramite l'endpoint binario dedicato `POST /api/tts`.
   * A differenza delle RPC JSON, restituisce direttamente lo stream audio come `Blob`.
   */
  async synthesizeTts(text: string, voiceId?: string | null): Promise<Blob> {
    const res = await fetch(`${this.baseUrl}/api/tts`, {
      method: "POST",
      headers: this.buildHeaders(),
      body: JSON.stringify({ text, voiceId: voiceId ?? null }),
    });
    if (!res.ok) {
      throw new Error(`Errore sintesi vocale HTTP ${res.status}`);
    }
    return await res.blob();
  }

  async getLocalVoiceStatus(): Promise<LocalVoiceStatus> {
    return this.rpc("get_local_voice_status");
  }

  async saveLocalVoiceConfig(config: LocalVoiceConfig): Promise<LocalVoiceStatus> {
    return this.rpc("save_local_voice_config", { config });
  }

  async downloadLocalVoiceModel(modelId: string): Promise<LocalVoiceStatus> {
    return this.rpc("download_local_voice_model", { modelId });
  }

  async installLocalVoiceEngine(engine: "whisper" | "piper"): Promise<LocalVoiceStatus> {
    return this.rpc("install_local_voice_engine", { engine });
  }

  async transcribeLocalAudio(
    audioBase64: string,
    filename = "recording.wav",
    language = "it",
  ): Promise<LocalSttResult> {
    return this.rpc("transcribe_local_audio", { audioBase64, filename, language });
  }

  async getNotifications(): Promise<NotifichePayload> {
    return this.rpc("get_notifications");
  }

  async clearNotifications(): Promise<NotifichePayload> {
    return this.rpc("clear_notifications");
  }

  async getProactiveState(): Promise<ProactiveState> {
    return this.rpc("get_proactive_state");
  }

  async saveProactivePrefs(prefs: ProactivePreferences): Promise<ProactiveState> {
    return this.rpc("save_proactive_prefs", { prefs });
  }

  async evaluateProactive(
    forceBriefing = false,
    weatherContext: WeatherData | null = null,
  ): Promise<ProactiveEvaluateResponse> {
    return this.rpc("evaluate_proactive", { weatherContext, forceBriefing });
  }

  async dismissProactiveAlert(alertId: string): Promise<ProactiveState> {
    return this.rpc("dismiss_proactive_alert", { alertId });
  }

  async resetProactiveHabits(): Promise<ProactiveState> {
    return this.rpc("reset_proactive_habits");
  }

  async getSmartHomeState(): Promise<SmartHomeState> {
    return this.rpc("get_smarthome_state");
  }

  async saveSmartHomeConfig(patch: SmartHomeConfigPatch): Promise<SmartHomeConfig> {
    return this.rpc("save_smarthome_config", { patch });
  }

  async pairHueBridge(bridgeIp: string): Promise<SmartHomeConfig> {
    return this.rpc("pair_hue_bridge", { bridgeIp });
  }

  async exchangeHaOAuthCode(
    haUrl: string,
    clientId: string,
    codeOrUrl: string,
  ): Promise<SmartHomeConfig> {
    return this.rpc("exchange_ha_oauth_code", { haUrl, clientId, codeOrUrl });
  }

  async saveMatterEntry(
    label: string,
    room: string,
    payload: string,
    statusOverride?: string,
  ): Promise<MatterCommissionEntry> {
    return this.rpc("save_matter_entry", { label, room, payload, statusOverride });
  }

  async listMatterEntries(): Promise<MatterCommissionEntry[]> {
    return this.rpc("list_matter_entries");
  }

  async removeMatterEntry(entryId: string): Promise<boolean> {
    return this.rpc("remove_matter_entry", { entryId });
  }

  async openRouterStartOAuth(callbackUrl?: string): Promise<OpenRouterAuthStart> {
    return this.rpc("openrouter_start_oauth", { callbackUrl });
  }

  async openRouterFinishOAuth(codeOrUrl: string): Promise<OpenRouterStatus> {
    return this.rpc("openrouter_finish_oauth", { codeOrUrl });
  }

  async openRouterStatus(): Promise<OpenRouterStatus> {
    return this.rpc("openrouter_status");
  }

  async openRouterDisconnect(): Promise<OpenRouterStatus> {
    return this.rpc("openrouter_disconnect");
  }

  async getPushConfig(): Promise<PushNotifyConfig> {
    return this.rpc("get_push_config");
  }

  async savePushConfig(input: PushNotifyConfigInput): Promise<PushNotifyConfig> {
    return this.rpc("save_push_config", { input });
  }

  async testPushNotification(): Promise<boolean> {
    return this.rpc("test_push_notification");
  }

  async getWebDavConfig(): Promise<WebDavConfig> {
    return this.rpc("get_webdav_config");
  }

  async saveWebDavConfig(input: WebDavConfigInput): Promise<WebDavConfig> {
    return this.rpc("save_webdav_config", { input });
  }

  async uploadBackupWebDav(passphrase?: string, includeKeys = false): Promise<boolean> {
    return this.rpc("upload_backup_webdav", { passphrase: passphrase || null, includeKeys });
  }

  async restoreBackupWebDav(passphrase?: string, mode = "merge"): Promise<BackupImportResponse> {
    return this.rpc("restore_backup_webdav", { passphrase: passphrase || null, mode });
  }

  async getSearxngUrl(): Promise<string> {
    return this.rpc("get_searxng_url");
  }

  async saveSearxngUrl(url: string): Promise<string> {
    return this.rpc("save_searxng_url", { url });
  }

  async inspectObsidianVault(path: string): Promise<[boolean, ObsidianNoteEntry[]]> {
    return this.rpc("inspect_obsidian_vault", { path });
  }

  async getObsidianVaultPath(): Promise<string> {
    return this.rpc("get_obsidian_vault_path");
  }

  async saveObsidianVaultPath(path: string): Promise<void> {
    await this.rpc("save_obsidian_vault_path", { path });
  }

  async getEnergyLanEndpoints(): Promise<EnergyLanEndpoints> {
    return this.rpc("get_energy_lan_endpoints");
  }

  async saveEnergyLanEndpoints(input: EnergyLanEndpoints): Promise<EnergyLanEndpoints> {
    return this.rpc("save_energy_lan_endpoints", { input });
  }

  async getCommuteCoords(): Promise<CommuteCoords> {
    return this.rpc("get_commute_coords");
  }

  async saveCommuteCoords(coords: CommuteCoords): Promise<CommuteCoords> {
    return this.rpc("save_commute_coords", { coords });
  }

  async getTailscaleStatus(): Promise<TailscaleStatusSummary> {
    return this.rpc("get_tailscale_status");
  }

  async getExtraAiKeysStatus(): Promise<Record<string, boolean>> {
    return this.rpc("get_extra_ai_keys_status");
  }

  async saveExtraAiKey(providerId: string, apiKey: string): Promise<boolean> {
    return this.rpc("save_extra_ai_key", { providerId, apiKey });
  }

  async estimateTravelTime(fromLat: number, fromLon: number, toLat: number, toLon: number): Promise<TravelEstimate> {
    return this.rpc("estimate_travel_time", { fromLat, fromLon, toLat, toLon });
  }

  async probeSolarFronius(baseUrl: string): Promise<SolarPowerFlow> {
    return this.rpc("probe_solar_fronius", { baseUrl });
  }

  async probeShelly3em(baseUrl: string): Promise<ThreePhaseMeterReading> {
    return this.rpc("probe_shelly_3em", { baseUrl });
  }

  async listPaperlessDocs(baseUrl: string): Promise<PaperlessDocSummary[]> {
    return this.rpc("list_paperless_docs", { baseUrl });
  }

  async controlKodiLan(baseUrl: string, action: string): Promise<boolean> {
    return this.rpc("control_kodi_lan", { baseUrl, action });
  }

  async listJellyfinSessions(baseUrl: string): Promise<JellyfinSessionSummary[]> {
    return this.rpc("list_jellyfin_sessions", { baseUrl });
  }

  async upsertSmartHomeDevice(device: SmartHomeDevice): Promise<SmartHomeDevice> {
    return this.rpc("upsert_smarthome_device", { device });
  }

  async removeSmartHomeDevice(deviceId: string): Promise<boolean> {
    return this.rpc("remove_smarthome_device", { deviceId });
  }

  async upsertSmartHomeScene(scene: SmartHomeScene): Promise<SmartHomeScene> {
    return this.rpc("upsert_smarthome_scene", { scene });
  }

  async removeSmartHomeScene(sceneId: string): Promise<boolean> {
    return this.rpc("remove_smarthome_scene", { sceneId });
  }

  async runSmartHomeCommand(
    deviceId: string,
    command: string,
    value?: unknown,
    confirmed = false,
  ): Promise<SmartHomeCommandResult> {
    return this.rpc("run_smarthome_command", {
      deviceId,
      command,
      value: value ?? null,
      confirmed,
    });
  }

  async runSmartHomeScene(sceneId: string, confirmed = false): Promise<SmartHomeCommandResult> {
    return this.rpc("run_smarthome_scene", { sceneId, confirmed });
  }

  async analyzeImage(
    imageB64: string,
    mimeType: string,
    mode: VisionAnalysisMode = "general",
    prompt?: string,
    saveAsNote = false,
  ): Promise<ImageAnalysisResult> {
    return this.rpc("analyze_image", {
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
    return this.rpc("analyze_screen_context", {
      mode,
      prompt: prompt ?? null,
      saveAsNote,
    });
  }

  async readClipboard(): Promise<ClipboardTextResult> {
    return this.rpc("read_clipboard");
  }

  async processClipboard(
    text: string,
    action: ClipboardActionKind,
    customPrompt?: string,
    saveAsNote = false,
  ): Promise<ClipboardProcessResult> {
    return this.rpc("process_clipboard", {
      text,
      action,
      customPrompt: customPrompt ?? null,
      saveAsNote,
    });
  }

  async listSnippets(): Promise<SnippetTemplate[]> {
    return this.rpc("list_snippets");
  }

  async upsertSnippet(
    id: string | null,
    title: string,
    category: string,
    trigger: string,
    body: string,
  ): Promise<SnippetTemplate[]> {
    return this.rpc("upsert_snippet", { id, title, category, trigger, body });
  }

  async deleteSnippet(id: string): Promise<SnippetTemplate[]> {
    return this.rpc("delete_snippet", { id });
  }

  async generateSnippet(
    templateId: string,
    notes: string,
    subject?: string,
    useAi = false,
  ): Promise<SnippetGenerateResult> {
    return this.rpc("generate_snippet", {
      templateId,
      notes,
      subject: subject ?? null,
      useAi,
    });
  }

  async getRoutinesFocusOverview(): Promise<RoutinesFocusOverview> {
    return this.rpc("get_routines_focus_overview");
  }

  async upsertRoutine(rule: RoutineRule): Promise<RoutineRule[]> {
    return this.rpc("upsert_routine", { rule });
  }

  async deleteRoutine(id: string): Promise<RoutineRule[]> {
    return this.rpc("delete_routine", { id });
  }

  async runRoutine(id: string): Promise<RoutineRunResult> {
    return this.rpc("run_routine", { id });
  }

  async evaluateContextRoutines(
    lat?: number,
    lon?: number,
    eventKind?: string,
  ): Promise<RoutineRunResult[]> {
    return this.rpc("evaluate_context_routines", {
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
    return this.rpc("start_focus_session", {
      mode,
      label,
      durationMinutes,
      silenceNotifications,
    });
  }

  async stopFocusSession(completed: boolean): Promise<FocusSessionState> {
    return this.rpc("stop_focus_session", { completed });
  }

  async saveNotificationFilter(config: NotificationFilterConfig): Promise<NotificationFilterConfig> {
    return this.rpc("save_notification_filter", { config });
  }

  async querySemanticMemory(
    query: string,
    includeWorkspace = false,
    useAi = true,
  ): Promise<SemanticQueryResult> {
    return this.rpc("query_semantic_memory", { query, includeWorkspace, useAi });
  }

  async listMeetings(): Promise<MeetingRecord[]> {
    return this.rpc("list_meetings");
  }

  async analyzeMeetingTranscript(
    title: string,
    transcript: string,
    durationSec = 0,
    useAi = true,
  ): Promise<MeetingRecord> {
    return this.rpc("analyze_meeting_transcript", {
      title,
      transcript,
      durationSec,
      useAi,
    });
  }

  async deleteMeeting(id: string): Promise<MeetingRecord[]> {
    return this.rpc("delete_meeting", { id });
  }

  async exportMeetingAction(
    meetingId: string,
    actionId: string,
    target: "note" | "workspace_task",
  ): Promise<MeetingExportResult> {
    return this.rpc("export_meeting_action", { meetingId, actionId, target });
  }

  async getMessagingState(): Promise<MessagingState> {
    return this.rpc("get_messaging_state");
  }

  async saveMessagingConfig(patch: MessagingConfigPatch): Promise<MessagingState> {
    return this.rpc("save_messaging_config", { patch });
  }

  async upsertMessagingContact(contact: MessagingContact): Promise<MessagingContact[]> {
    return this.rpc("upsert_messaging_contact", { contact });
  }

  async deleteMessagingContact(id: string): Promise<MessagingContact[]> {
    return this.rpc("delete_messaging_contact", { id });
  }

  async syncTelegramInbox(): Promise<MessagingState> {
    return this.rpc("sync_telegram_inbox");
  }

  async sendQuickMessage(
    channel: "telegram" | "whatsapp",
    recipient: string,
    text: string,
    confirmed: boolean,
  ): Promise<SendMessageResult> {
    return this.rpc("send_quick_message", { channel, recipient, text, confirmed });
  }

  async scanPcMaintenance(minSizeMb?: number): Promise<PcMaintenanceReport> {
    return this.rpc("scan_pc_maintenance", { minSizeMb: minSizeMb ?? null });
  }

  async deleteMaintenanceFile(path: string, confirmed: boolean): Promise<MaintenanceDeleteResult> {
    return this.rpc("delete_maintenance_file", { path, confirmed });
  }

  async getNetworkSecuritySnapshot(): Promise<NetworkSecuritySnapshot> {
    return this.rpc("get_network_security_snapshot");
  }

  async saveNetworkMonitorConfig(config: NetworkMonitorConfig): Promise<NetworkMonitorConfig> {
    return this.rpc("save_network_monitor_config", { config });
  }

  async getAutomationOverview(): Promise<AutomationOverview> {
    return this.rpc("get_automation_overview");
  }

  async upsertDevTarget(target: DevWatchTarget): Promise<DevWatchTarget[]> {
    return this.rpc("upsert_dev_target", { target });
  }

  async deleteDevTarget(id: string): Promise<DevWatchTarget[]> {
    return this.rpc("delete_dev_target", { id });
  }

  async checkDevTarget(id: string, runScript = false): Promise<DevWatchCheckResult> {
    return this.rpc("check_dev_target", { id, runScript });
  }

  async upsertWebWatch(watch: WebPageWatch): Promise<WebPageWatch[]> {
    return this.rpc("upsert_web_watch", { watch });
  }

  async deleteWebWatch(id: string): Promise<WebPageWatch[]> {
    return this.rpc("delete_web_watch", { id });
  }

  async checkWebWatch(id: string): Promise<WebPageWatch> {
    return this.rpc("check_web_watch", { id });
  }

  async upsertFormProfile(profile: FormAutofillProfile): Promise<FormAutofillProfile[]> {
    return this.rpc("upsert_form_profile", { profile });
  }

  async deleteFormProfile(id: string): Promise<FormAutofillProfile[]> {
    return this.rpc("delete_form_profile", { id });
  }

  async getWebBridgeStatus(): Promise<WebBridgeStatus> {
    return this.rpc("get_web_bridge_status");
  }

  /** Richiede il riavvio dell'host backend attraverso l'endpoint RPC `restart_app`. */
  async restartServer(): Promise<void> {
    await this.rpc("restart_app");
  }

  /** No-op intenzionale per sicurezza: impedisce spegnimenti remoti dell'host desktop via browser LAN. */
  async shutdownServer(): Promise<void> {
    // Disabilitato dal client browser per evitare chiusure accidentali dell'host desktop.
  }

  // ============================================================================
  // 3. AI Locale Offline-First & RAG Documenti Locali (Fase 15)
  // ============================================================================

  async probeLocalAi(url?: string | null): Promise<LocalAiProbeResult> {
    return this.rpc("probe_local_ai", { url: url ?? null });
  }

  async getLocalAiGuide(): Promise<LocalAiGuide> {
    return this.rpc("get_local_ai_guide");
  }

  async installLocalOllama(): Promise<LocalAiActionResult> {
    return this.rpc("install_local_ollama");
  }

  async startLocalOllama(): Promise<LocalAiActionResult> {
    return this.rpc("start_local_ollama");
  }

  async pullLocalOllamaModel(model: string): Promise<LocalAiActionResult> {
    return this.rpc("pull_local_ollama_model", { model });
  }

  async getOnDeviceSlmStatus(): Promise<OnDeviceSlmStatus> {
    return this.rpc("get_on_device_slm_status");
  }

  async downloadOnDeviceSlmModel(modelId: string): Promise<LocalAiActionResult> {
    return this.rpc("download_on_device_slm_model", { modelId });
  }

  async deleteOnDeviceSlmModel(modelId: string): Promise<LocalAiActionResult> {
    return this.rpc("delete_on_device_slm_model", { modelId });
  }

  async getRagStatus(): Promise<RagIndexStatus> {
    return this.rpc("get_rag_status");
  }

  async indexRagDocuments(force = false): Promise<RagIndexResult> {
    return this.rpc("index_rag_documents", { force });
  }

  async searchRagDocuments(query: string, limit?: number): Promise<RagSearchResult> {
    return this.rpc("search_rag_documents", { query, limit: limit ?? null });
  }

  async clearRagIndex(): Promise<RagIndexStatus> {
    return this.rpc("clear_rag_index");
  }

  // ============================================================================
  // 4. Client MCP Esterni & Tool Discovery (Fase 16)
  // ============================================================================

  async listMcpServers(): Promise<McpServerConfig[]> {
    return this.rpc("list_mcp_servers");
  }

  async upsertMcpServer(input: McpServerInput): Promise<McpServerConfig[]> {
    return this.rpc("upsert_mcp_server", { input });
  }

  async deleteMcpServer(serverId: string): Promise<McpServerConfig[]> {
    return this.rpc("delete_mcp_server", { serverId });
  }

  async syncMcpServerTools(serverId: string): Promise<McpServerConfig> {
    return this.rpc("sync_mcp_server_tools", { serverId });
  }

  /**
   * Invoca un tool MCP esterno sull'host desktop.
   * Mappa `argumentsJson` sulla chiave `arguments` attesa dallo schema RPC backend.
   */
  async callMcpTool(
    serverId: string,
    toolName: string,
    argumentsJson: Record<string, unknown>,
    confirmed = false,
  ): Promise<McpToolCallResult> {
    return this.rpc("call_mcp_tool", {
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
    return this.rpc("list_open_accounts");
  }

  async upsertOpenAccount(input: OpenAccountInput): Promise<OpenAccountConfig[]> {
    return this.rpc("upsert_open_account", { input });
  }

  async deleteOpenAccount(id: string): Promise<OpenAccountConfig[]> {
    return this.rpc("delete_open_account", { id });
  }

  async syncOpenStandards(): Promise<OpenStandardsOverview> {
    return this.rpc("sync_open_standards");
  }

  async sendOpenSmtpEmail(
    accountId: string,
    to: string,
    subject: string,
    body: string,
    confirmed = false,
  ): Promise<OpenSmtpSendResult> {
    return this.rpc("send_open_smtp_email", { accountId, to, subject, body, confirmed });
  }

  async getMqttConfig(): Promise<MqttConfig> {
    return this.rpc("get_mqtt_config");
  }

  async saveMqttConfig(input: MqttConfigInput): Promise<MqttConfig> {
    return this.rpc("save_mqtt_config", { input });
  }

  async publishMqttMessage(topic: string, payload: string): Promise<MqttPublishResult> {
    return this.rpc("publish_mqtt_message", { topic, payload });
  }

  async discoverLanDevices(): Promise<LanDiscoveryResult> {
    return this.rpc("discover_lan_devices");
  }

  async syncHomeAssistantRealtime(): Promise<HaRealtimeSyncResult> {
    return this.rpc("sync_home_assistant_realtime");
  }

  async listSmartHomeConnectors(): Promise<SmartHomeConnectorInfo[]> {
    return this.rpc("list_smarthome_connectors");
  }

  async configureSmartHomeConnector(
    input: SmartHomeConnectorConfigInput,
  ): Promise<SmartHomeConnectorInfo> {
    return this.rpc("configure_smarthome_connector", { input });
  }

  async syncSmartHomeConnector(connectorId: string): Promise<SmartHomeConnectorSyncResult> {
    return this.rpc("sync_smarthome_connector", { connector_id: connectorId });
  }

  async disconnectSmartHomeConnector(connectorId: string): Promise<SmartHomeConnectorInfo> {
    return this.rpc("disconnect_smarthome_connector", { connector_id: connectorId });
  }

  // ============================================================================
  // 6. ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19)
  // ============================================================================

  async getMeshInfo(): Promise<MeshPairingInfo> {
    return this.rpc("get_mesh_info");
  }

  async regenerateMeshPin(): Promise<MeshPairingInfo> {
    return this.rpc("regenerate_mesh_pin");
  }

  async discoverMeshLanCandidates(): Promise<MeshLanDiscoveryCandidate[]> {
    return this.rpc("discover_mesh_lan_candidates");
  }

  async upsertMeshPeer(input: MeshPeerInput): Promise<MeshPeerConfig[]> {
    return this.rpc("upsert_mesh_peer", { input });
  }

  async deleteMeshPeer(id: string): Promise<MeshPeerConfig[]> {
    return this.rpc("delete_mesh_peer", { id });
  }

  async syncMeshPeer(peerId: string): Promise<MeshSyncResult> {
    return this.rpc("sync_mesh_peer", { peerId });
  }

  async listUserPlugins(): Promise<UserPluginManifest[]> {
    return this.rpc("list_user_plugins");
  }

  async saveUserPlugin(manifest: UserPluginManifest): Promise<UserPluginManifest[]> {
    return this.rpc("save_user_plugin", { manifest });
  }

  async deleteUserPlugin(id: string): Promise<UserPluginManifest[]> {
    return this.rpc("delete_user_plugin", { id });
  }
}
