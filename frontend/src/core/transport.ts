/**
 * ATLAS HUD Frontend - Astrazione Trasporto Dati (Tauri 2 IPC / Vega OS / HTTP Bridge / Browser Preview)
 *
 * Ruolo del modulo:
 *   Definisce il contratto unificato `AtlasTransport` che disaccoppia completamente
 *   i componenti React 19, lo store applicativo e i plugin modulari dal canale di
 *   comunicazione sottostante verso il core Rust (`atlas-core`) o i mock locali.
 *
 * Architettura e catena di auto-rilevamento (in ordine di priorità):
 *   1. `TauriTransport`  — IPC nativo Tauri 2 (`window.__TAURI_INTERNALS__`) su Desktop,
 *      Android/Fire TV e iOS. Nessun limite CORS, accesso diretto ai comandi Rust e agli
 *      eventi asincroni `atlas://chat-stream/<id>`.
 *   2. `VegaTransport`   — Bridge C++ / TurboModule (`window.__ATLAS_VEGA_BRIDGE__` o
 *      User-Agent Kepler/VegaOS) su Amazon Vega OS (`libatlas_ffi.a`).
 *   3. `HttpTransport`   — Bridge HTTP/SSE (`axum` esposto da `atlas-core`) per Web Companion
 *      locale o dispositivi LAN protetti da PIN/Token (`X-Atlas-Token`). Attivato solo dopo
 *      probe positivo su `/api/health`.
 *   4. `BrowserPreviewTransport` — Fallback mock locale persistito su `localStorage` per
 *      sviluppo/test di layout, CSS, modali e selettori in Chrome DevTools senza backend.
 *
 * Vincoli di sicurezza e piattaforma:
 *   - Le chiavi API, i token OAuth e le passphrase di backup non vengono mai esposti in chiaro
 *     nei log né salvati in file `.env`: transitano esclusivamente verso `atlas.db` / `vault.enc`
 *     sui trasporti nativi o restano confinati in `localStorage` nel mock di anteprima.
 *   - In modalità HTTP LAN il token viene verificato via `/api/auth/verify` prima di abilitare
 *     le RPC complete e l'eventuale streaming SSE.
 *   - I metodi opzionali (`?`) identificano capacità non presenti su tutte le piattaforme
 *     (es. hotkey globali desktop, autostart OS, web bridge, ascolto overlay tray).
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
  SmartHomeConnectorConfigInput,
  SmartHomeConnectorInfo,
  SmartHomeConnectorSyncResult,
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

/**
 * Opzioni di configurazione della sincronizzazione automatica cloud e continuità.
 * Tutte le proprietà sono opzionali per consentire patch parziali dal pannello impostazioni.
 */
export interface AutoSyncConfigOptions {
  /** Intervallo di controllo/sync periodico in minuti. */
  interval_minutes?: number;
  /** Sospende la sincronizzazione automatica quando la batteria è bassa. */
  pause_on_low_battery?: boolean;
  /** Consente l'esecuzione della sync anche quando l'app è in background. */
  allow_background?: boolean;
  /** Ora locale (0-23) del backup giornaliero automatico; `null` per disabilitarlo. */
  daily_backup_hour?: number | null;
}

/**
 * Contratto unificato di trasporto dati tra frontend React 19 e backend ATLAS.
 *
 * Raggruppa per dominio tutte le operazioni di lettura/scrittura, streaming AI,
 * persistenza SQLite/Vault, sincronizzazione cloud/Mesh, Workspace, domotica,
 * produttività, AI locale/RAG, client MCP e controllo di sistema.
 *
 * Convenzioni:
 *   - Le firme accettano e restituiscono tipi di dominio definiti in `types.ts`
 *     (payload `snake_case` allineati alla serializzazione Rust `serde`).
 *   - Ogni implementazione converte internamente gli argomenti nel formato atteso
 *     dal proprio canale (es. `camelCase` per Tauri IPC / HTTP RPC, JSON string per Vega FFI).
 *   - I metodi marcati come opzionali (`?`) sono disponibili solo su piattaforme compatibili
 *     (tipicamente Desktop nativo o Web Bridge); la UI deve verificarne la presenza prima della chiamata.
 */
export interface AtlasTransport {
  // --- Impostazioni, Modelli & Chat Streaming ---
  /** Recupera le impostazioni complete (con blocco `resolved`); `forceRefresh` bypassa la cache. */
  getSettings(forceRefresh?: boolean): Promise<ImpostazioniComplete>;
  /** Applica una patch parziale alle impostazioni persistenti e restituisce lo stato risolto. */
  saveSettings(patch: Record<string, unknown>): Promise<ImpostazioniComplete>;
  /** Sincronizza il catalogo modelli AI dei provider configurati (Cloud e/o Ollama locale). */
  syncModels(forceRefresh?: boolean): Promise<CatalogoModelliAi>;
  /**
   * Avvia una richiesta di chat con risposta incrementale via callback `onEvent`.
   * Emette eventi tipizzati (`meta`, `status`, `delta`, `done`, `error`) e può includere
   * metadati sul tier AI utilizzato (`cloud`, `localhost`, `ollama_mesh`, `slm_on_device`, `offline_deterministic`).
   */
  streamChat(
    message: string,
    weatherContext: WeatherData | null,
    onEvent: (evt: StreamEvent) => void,
  ): Promise<void>;
  /** Svuota la cronologia della conversazione attiva corrente. */
  clearChat(): Promise<void>;
  /** Tronca la conversazione attiva mantenendo solo i primi `keepCount` messaggi. */
  truncateChat(keepCount: number): Promise<void>;
  /** Crea una diramazione (fork) salvando i primi `keepCount` messaggi in una nuova chat archiviata. */
  forkChat(keepCount: number): Promise<void>;
  /** Restituisce l'elenco delle chat salvate e l'identificativo dell'eventuale chat attiva. */
  getSavedChats(): Promise<{ chats: ChatSalvataMeta[]; active_id?: string | null }>;
  /** Persiste la conversazione corrente nello storico delle chat salvate. */
  saveCurrentChat(): Promise<boolean>;
  /** Archivia l'eventuale sessione corrente e inizializza una nuova conversazione vuota. */
  newChat(): Promise<{ ok: boolean; salvata?: ChatSalvataMeta | null }>;
  /** Carica nella vista attiva una chat salvata identificata da `chatId`. */
  openSavedChat(chatId: string): Promise<{ ok: boolean; chat?: ChatSalvataMeta }>;
  /** Elimina definitivamente una chat salvata dall'archivio locale. */
  deleteSavedChat(chatId: string): Promise<{ eliminata: boolean }>;

  // --- Memoria Fatti, Storage SQLite/FTS5 & Backup Cifrato ---
  /** Carica fatti memorizzati, conversazione attiva e metadati di sessione/archivio. */
  getMemory(): Promise<MemoriaPayload>;
  /** Aggiunge una nuova annotazione persistente alla memoria utente. */
  addMemory(testo: string): Promise<FattoMemoria>;
  /** Rimuove un'annotazione dalla memoria identificata dal suo ID numerico. */
  deleteMemory(fattoId: number): Promise<void>;
  /** Restituisce telemetria dello storage locale (motore SQLite, stato Vault AES-256-GCM, contatori). */
  getStorageStatus(): Promise<StorageStatus>;
  /** Esegue una ricerca testuale (FTS5 sul backend nativo) tra annotazioni e chat salvate. */
  searchMemory(query: string, limit?: number): Promise<MemorySearchResult>;
  /** Esporta un backup JSON eventualmente cifrato con `passphrase` e opzionalmente comprensivo di chiavi API. */
  exportBackup(passphrase: string | null, includeKeys: boolean): Promise<BackupExportResponse>;
  /** Importa un backup in modalità unione (`merge`) o sostituzione integrale (`replace`). */
  importBackup(
    content: string,
    passphrase: string | null,
    mode: "merge" | "replace",
  ): Promise<BackupImportResponse>;

  // --- Cloud Sync Multi-Provider (Google Drive / OneDrive) & Continuità ---
  /** Recupera lo stato di autenticazione, configurazione OAuth e ultima sync cloud. */
  getCloudSyncStatus(): Promise<CloudSyncStatus>;
  /** Configura Client ID/Secret OAuth personalizzati per Google. */
  configureGoogleOAuth(clientId: string, clientSecret?: string | null): Promise<CloudSyncStatus>;
  /** Configura Client ID/Secret OAuth personalizzati per il provider indicato (`google` o `microsoft`). */
  configureCloudOAuth(
    provider: CloudProviderId,
    clientId: string,
    clientSecret?: string | null,
  ): Promise<CloudSyncStatus>;
  /** Avvia il flusso OAuth Google (`pkce` locale o `device` code per TV/dispositivi senza browser integrato). */
  startGoogleAuth(flow: "pkce" | "device"): Promise<GoogleAuthStartResponse>;
  /** Avvia il flusso OAuth per il provider selezionato (`google` o `microsoft`). */
  startCloudAuth(provider: CloudProviderId, flow: "pkce" | "device"): Promise<GoogleAuthStartResponse>;
  /** Annulla un eventuale flusso OAuth Google in corso. */
  cancelGoogleAuth(): Promise<boolean>;
  /** Annulla un eventuale flusso OAuth cloud attivo. */
  cancelCloudAuth(): Promise<boolean>;
  /** Revoca i token locali dell'account Google collegato. */
  disconnectGoogle(): Promise<CloudSyncStatus>;
  /** Revoca i token locali del provider cloud specificato. */
  disconnectCloud(provider: CloudProviderId): Promise<CloudSyncStatus>;
  /** Esegue la sincronizzazione (`sync`, `push` o `pull`) su Google Drive. */
  syncGoogleDrive(
    action: "sync" | "push" | "pull",
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncActionResponse>;
  /** Esegue la sincronizzazione (`sync`, `push` o `pull`) sul provider cloud specificato. */
  syncCloud(
    provider: CloudProviderId,
    action: "sync" | "push" | "pull",
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncActionResponse>;
  /** Memorizza nel Vault cifrato la passphrase cloud e il flag di inclusione delle chiavi API. */
  saveCloudPassphrase(
    passphrase: string | null,
    includeKeys: boolean,
  ): Promise<CloudSyncStatus>;
  /** Aggiorna nel Vault cifrato locale il solo flag `includeKeys` preservando la passphrase salvata. */
  setCloudIncludeKeys(includeKeys: boolean): Promise<CloudSyncStatus>;
  /** Recupera lo stato di continuità multi-dispositivo (auto-sync, storico e handoff pendente). */
  getContinuityState(): Promise<ContinuityState>;
  /** Aggiorna abilitazione, provider preferito e opzioni della sincronizzazione automatica. */
  configureAutoSync(
    enabled: boolean,
    provider?: string | null,
    options?: AutoSyncConfigOptions,
  ): Promise<ContinuityState>;
  /** Esegue un ciclo di sincronizzazione automatica in base al trigger (`check`, `push`, `startup`, `shutdown`). */
  runAutoSync(reason?: "check" | "push" | "startup" | "shutdown"): Promise<AutoSyncResponse>;
  /** Accetta la sessione remota rilevata (handoff) aggiornando la memoria locale attiva. */
  acceptSessionHandoff(): Promise<HandoffActionResponse>;
  /** Scarta la proposta di handoff di sessione attualmente in attesa. */
  dismissSessionHandoff(): Promise<ContinuityState>;

  // --- Workspace Multi-Provider & Documenti Cloud ---
  /** Restituisce eventi calendario, attività e email recenti da Google/Microsoft collegati. */
  getWorkspaceOverview(): Promise<WorkspaceOverview>;
  /** Esegue un'azione Workspace precedentemente approvata dall'utente (`PendingAction`). */
  executeWorkspaceAction(action: PendingAction): Promise<WorkspaceActionResult>;
  /** Cerca file su Google Drive e/o OneDrive. */
  searchCloudDocuments(
    query?: string,
    provider?: string,
    limit?: number,
  ): Promise<CloudDocumentSearchResult>;
  /** Scarica e legge (con sintesi AI opzionale) il contenuto testuale di un documento cloud. */
  readCloudDocument(
    provider: string,
    fileId: string,
    name?: string,
    mimeType?: string,
    summarize?: boolean,
  ): Promise<CloudDocumentReadResult>;
  /** Apre un URL esterno tramite browser di sistema (Android bridge, Tauri IPC o `window.open`). */
  openExternalUrl?(url: string): Promise<void>;

  // --- Sistema, Profilo Dispositivo & Controllo Locale ---
  /** Recupera telemetria CPU, RAM, disco, batteria e uptime. */
  getStats(): Promise<SystemStats>;
  /** Restituisce il profilo hardware/OS e l'elenco app installate. */
  getDeviceProfile(forceRefresh?: boolean): Promise<DeviceProfile>;
  /** Aggiorna il profilo dispositivo con informazioni rilevate lato client (es. Android/browser). */
  syncDeviceContext(override: DeviceContextOverride): Promise<DeviceProfile>;
  /** Tenta di avviare un'applicazione locale cercandola per nome o alias. */
  launchApp(query: string): Promise<LaunchAppResponse>;
  /** Restituisce capacità disponibili (media, luminosità, alimentazione, screenshot, file) e cartelle consentite. */
  getDeviceControlState(): Promise<DeviceControlState>;
  /** Invia un comando multimediale OS (play/pause, volume, traccia successiva/precedente). */
  runMediaControl(action: string, value?: number): Promise<DeviceControlResult>;
  /** Imposta la luminosità dello schermo in percentuale (0-100). */
  setScreenBrightness(level: number): Promise<DeviceControlResult>;
  /** Esegue un'azione energetica OS (`lock` o `sleep`). */
  runPowerAction(action: "lock" | "sleep"): Promise<DeviceControlResult>;
  /** Acquisisce uno screenshot e opzionalmente lo analizza con AI vision. */
  captureScreenshot(analyze?: boolean, prompt?: string): Promise<ScreenshotResult>;
  /** Salva la whitelist delle cartelle locali accessibili da ricerca file e indicizzazione RAG. */
  saveAllowedFileDirs(dirs: string[]): Promise<string[]>;
  /** Cerca file locali all'interno delle sole cartelle consentite. */
  searchLocalFiles(query?: string, limit?: number): Promise<LocalFileSearchResult>;
  /** Legge in sicurezza il contenuto testuale di un file locale autorizzato (troncato a `maxChars`). */
  readLocalFile(path: string, maxChars?: number): Promise<LocalFileReadResult>;

  // --- Meteo, Voce (TTS Cloud & STT/TTS Offline) & Notifiche ---
  /** Recupera meteo corrente e previsioni usando coordinate/città codificate in `params`. */
  getWeather(params?: string): Promise<WeatherData>;
  /** Restituisce suggerimenti di autocompletamento località geografiche. */
  suggestCities(query: string): Promise<WeatherSuggestion[]>;
  /** Restituisce il catalogo voci TTS disponibili e quella selezionata. */
  getVoices(): Promise<VoicesPayload>;
  /** Imposta la voce TTS predefinita. */
  selectVoice(voiceId: string): Promise<{ ok: boolean; current: string }>;
  /** Sintetizza un testo in audio binario (`Blob` WAV) tramite motore cloud o locale. */
  synthesizeTts(text: string, voiceId?: string | null): Promise<Blob>;
  /** Verifica disponibilità locale di Whisper (STT), Piper e Kokoro (TTS offline). */
  getLocalVoiceStatus?(): Promise<LocalVoiceStatus>;
  /** Salva endpoint, modelli e preferenze della pipeline vocale 100% locale. */
  saveLocalVoiceConfig?(config: LocalVoiceConfig): Promise<LocalVoiceStatus>;
  /** Scarica un modello vocale gratuito allowlisted (`whisper_*` / `piper_*`) in `voice_models/`. */
  downloadLocalVoiceModel?(modelId: string): Promise<LocalVoiceStatus>;
  /** Scarica ed estrae in `voice_bin/` un binario vocale gratuito ufficiale (`whisper` / `piper`). */
  installLocalVoiceEngine?(engine: "whisper" | "piper"): Promise<LocalVoiceStatus>;
  /** Crea e apre la cartella reale `voice_models/` nel file manager OS (solo Desktop). */
  openVoiceModelsDir?(): Promise<string>;
  /** Trascrive audio codificato in Base64 tramite motore STT locale (es. Whisper). */
  transcribeLocalAudio?(
    audioBase64: string,
    filename?: string,
    language?: string,
  ): Promise<LocalSttResult>;
  /** Restituisce il log corrente delle notifiche/avvisi di sistema. */
  getNotifications(): Promise<NotifichePayload>;
  /** Svuota le notifiche di sistema archiviate. */
  clearNotifications(): Promise<NotifichePayload>;

  // --- Motore Proattivo & Smart Home ---
  /** Carica preferenze proattive, statistiche abitudini, avvisi attivi e ultimo briefing. */
  getProactiveState(): Promise<ProactiveState>;
  /** Salva le preferenze del motore proattivo (ore di silenzio, briefing, soglie email). */
  saveProactivePrefs(prefs: ProactivePreferences): Promise<ProactiveState>;
  /** Valuta trigger proattivi e opzionalmente forza la rigenerazione del briefing mattutino. */
  evaluateProactive(
    forceBriefing?: boolean,
    weatherContext?: WeatherData | null,
  ): Promise<ProactiveEvaluateResponse>;
  /** Nasconde/archivia un avviso proattivo specifico. */
  dismissProactiveAlert(alertId: string): Promise<ProactiveState>;
  /** Azzera le metriche di abitudine d'uso raccolte localmente. */
  resetProactiveHabits(): Promise<ProactiveState>;
  /** Recupera configurazione, dispositivi, scene e stanze della sezione domotica. */
  getSmartHomeState(): Promise<SmartHomeState>;
  /** Aggiorna URL, token e opzioni di sicurezza Home Assistant / Philips Hue. */
  saveSmartHomeConfig(patch: SmartHomeConfigPatch): Promise<SmartHomeConfig>;
  /** Esegue il pairing automatico locale con un Philips Hue Bridge (tasto fisico). */
  pairHueBridge(bridgeIp: string): Promise<SmartHomeConfig>;
  /** Scambia il codice OAuth di Home Assistant e salva il token nel Vault locale. */
  exchangeHaOAuthCode(
    haUrl: string,
    clientId: string,
    codeOrUrl: string,
  ): Promise<SmartHomeConfig>;
  /** Valida e salva un codice Matter Multi-Admin (11/21 cifre o QR `MT:`). */
  saveMatterEntry(
    label: string,
    room: string,
    payload: string,
    statusOverride?: string,
  ): Promise<MatterCommissionEntry>;
  /** Elenca i dispositivi Matter Multi-Admin salvati localmente. */
  listMatterEntries(): Promise<MatterCommissionEntry[]>;
  /** Rimuove un dispositivo Matter Multi-Admin salvato. */
  removeMatterEntry(entryId: string): Promise<boolean>;
  /** Avvia il login OAuth 2.0 PKCE S256 su OpenRouter (gratuito, zero Client Secret). */
  openRouterStartOAuth(callbackUrl?: string): Promise<OpenRouterAuthStart>;
  /** Completa il login OAuth PKCE OpenRouter salvando la chiave cifrata nel Vault. */
  openRouterFinishOAuth(codeOrUrl: string): Promise<OpenRouterStatus>;
  /** Stato mascherato della connessione OpenRouter salvata nel Vault. */
  openRouterStatus(): Promise<OpenRouterStatus>;
  /** Disconnette OpenRouter rimuovendo la chiave dal Vault locale. */
  openRouterDisconnect(): Promise<OpenRouterStatus>;
  /** Legge configurazione push remoto (`ntfy.sh` / `Gotify`). */
  getPushConfig(): Promise<PushNotifyConfig>;
  /** Salva configurazione push remoto con token cifrato nel Vault. */
  savePushConfig(input: PushNotifyConfigInput): Promise<PushNotifyConfig>;
  /** Invia una notifica di test verso il server push configurato. */
  testPushNotification(): Promise<boolean>;
  /** Legge configurazione backup E2EE `WebDAV` / `Nextcloud`. */
  getWebDavConfig(): Promise<WebDavConfig>;
  /** Salva configurazione backup E2EE `WebDAV` / `Nextcloud` nel Vault. */
  saveWebDavConfig(input: WebDavConfigInput): Promise<WebDavConfig>;
  /** Esporta e carica subito un backup `.atlasbak` su `WebDAV` / `Nextcloud`. */
  uploadBackupWebDav(passphrase?: string, includeKeys?: boolean): Promise<boolean>;
  /** Scarica e ripristina un backup `.atlasbak` da `WebDAV` / `Nextcloud`. */
  restoreBackupWebDav(passphrase?: string, mode?: string): Promise<BackupImportResponse>;
  /** Restituisce URL base istanza `SearXNG` self-hosted. */
  getSearxngUrl(): Promise<string>;
  /** Salva o disattiva URL base istanza `SearXNG`. */
  saveSearxngUrl(url: string): Promise<string>;
  /** Verifica se una cartella locale è un vault `Obsidian` valido e ne elenca le prime note. */
  inspectObsidianVault(path: string): Promise<[boolean, ObsidianNoteEntry[]]>;
  /** Restituisce l'ultimo percorso Vault `Obsidian` memorizzato in `kv_meta`. */
  getObsidianVaultPath(): Promise<string>;
  /** Salva il percorso Vault `Obsidian` in `kv_meta`. */
  saveObsidianVaultPath(path: string): Promise<void>;
  /** Restituisce gli endpoint LAN salvati per `Fronius` e `Shelly Pro 3EM`. */
  getEnergyLanEndpoints(): Promise<EnergyLanEndpoints>;
  /** Valida e salva gli endpoint LAN per `Fronius` e `Shelly Pro 3EM`. */
  saveEnergyLanEndpoints(input: EnergyLanEndpoints): Promise<EnergyLanEndpoints>;
  /** Restituisce le coordinate Casa ↔ Lavoro salvate per `OSRM`. */
  getCommuteCoords(): Promise<CommuteCoords>;
  /** Valida e salva le coordinate Casa ↔ Lavoro per `OSRM`. */
  saveCommuteCoords(coords: CommuteCoords): Promise<CommuteCoords>;
  /** Interroga lo stato locale della rete privata `Tailscale` (`tailscale status --json`). */
  getTailscaleStatus(): Promise<TailscaleStatusSummary>;
  /** Restituisce stato booleano chiavi Vault per `mistral` e `github_models`. */
  getExtraAiKeysStatus(): Promise<Record<string, boolean>>;
  /** Salva o rimuove nel Vault una chiave API extra (`mistral` / `github_models`). */
  saveExtraAiKey(providerId: string, apiKey: string): Promise<boolean>;
  /** Stima tempo/distanza auto tra due coordinate tramite `OSRM`. */
  estimateTravelTime(fromLat: number, fromLon: number, toLat: number, toLon: number): Promise<TravelEstimate>;
  /** Interroga localmente un inverter fotovoltaico `Fronius`. */
  probeSolarFronius(baseUrl: string): Promise<SolarPowerFlow>;
  /** Interroga localmente un misuratore trifase `Shelly Pro 3EM`. */
  probeShelly3em(baseUrl: string): Promise<ThreePhaseMeterReading>;
  /** Elenca documenti recenti `Paperless-ngx`. */
  listPaperlessDocs(baseUrl: string): Promise<PaperlessDocSummary[]>;
  /** Invia azione rapida (`play_pause`, `stop`, `mute`) a `Kodi` in LAN. */
  controlKodiLan(baseUrl: string, action: string): Promise<boolean>;
  /** Legge sessioni attive `Jellyfin` in LAN. */
  listJellyfinSessions(baseUrl: string): Promise<JellyfinSessionSummary[]>;
  /** Crea o aggiorna un dispositivo domotico locale. */
  upsertSmartHomeDevice(device: SmartHomeDevice): Promise<SmartHomeDevice>;
  /** Rimuove un dispositivo domotico per ID. */
  removeSmartHomeDevice(deviceId: string): Promise<boolean>;
  /** Crea o aggiorna una scena domotica composta da uno o più step. */
  upsertSmartHomeScene(scene: SmartHomeScene): Promise<SmartHomeScene>;
  /** Rimuove una scena domotica per ID. */
  removeSmartHomeScene(sceneId: string): Promise<boolean>;
  /** Invia un comando a un dispositivo; i dispositivi critici richiedono `confirmed=true`. */
  runSmartHomeCommand(
    deviceId: string,
    command: string,
    value?: unknown,
    confirmed?: boolean,
  ): Promise<SmartHomeCommandResult>;
  /** Esegue in sequenza tutti gli step di una scena domotica (con guardia `confirmed`). */
  runSmartHomeScene(sceneId: string, confirmed?: boolean): Promise<SmartHomeCommandResult>;

  // --- Visione, Clipboard, Snippet, Routine & Focus ---
  /** Analizza un'immagine Base64 (OCR, debug errori, estrazione tabelle o prompt libero). */
  analyzeImage(
    imageB64: string,
    mimeType: string,
    mode?: VisionAnalysisMode,
    prompt?: string,
    saveAsNote?: boolean,
  ): Promise<ImageAnalysisResult>;
  /** Cattura e analizza direttamente il contesto dello schermo attivo. */
  analyzeScreenContext(
    mode?: VisionAnalysisMode,
    prompt?: string,
    saveAsNote?: boolean,
  ): Promise<ImageAnalysisResult>;
  /** Legge il testo attualmente presente negli appunti di sistema. */
  readClipboard(): Promise<ClipboardTextResult>;
  /** Trasforma/riassume/traduce il testo degli appunti e opzionalmente lo salva in memoria. */
  processClipboard(
    text: string,
    action: ClipboardActionKind,
    customPrompt?: string,
    saveAsNote?: boolean,
  ): Promise<ClipboardProcessResult>;
  /** Elenca i template di snippet configurati dall'utente e integrati. */
  listSnippets(): Promise<SnippetTemplate[]>;
  /** Crea o aggiorna un template snippet (`id === null` per nuovo inserimento). */
  upsertSnippet(
    id: string | null,
    title: string,
    category: string,
    trigger: string,
    body: string,
  ): Promise<SnippetTemplate[]>;
  /** Elimina uno snippet per ID. */
  deleteSnippet(id: string): Promise<SnippetTemplate[]>;
  /** Compila uno snippet sostituendo variabili o rielaborando il testo via AI. */
  generateSnippet(
    templateId: string,
    notes: string,
    subject?: string,
    useAi?: boolean,
  ): Promise<SnippetGenerateResult>;
  /** Restituisce routine, sessione focus attiva, report settimanale e filtro notifiche. */
  getRoutinesFocusOverview(): Promise<RoutinesFocusOverview>;
  /** Crea o aggiorna una regola di routine contestuale. */
  upsertRoutine(rule: RoutineRule): Promise<RoutineRule[]>;
  /** Rimuove una routine per ID. */
  deleteRoutine(id: string): Promise<RoutineRule[]>;
  /** Esegue manualmente la routine specificata. */
  runRoutine(id: string): Promise<RoutineRunResult>;
  /** Valuta le routine automatiche legate a posizione geografica (`lat`/`lon`) o tipo evento. */
  evaluateContextRoutines(
    lat?: number,
    lon?: number,
    eventKind?: string,
  ): Promise<RoutineRunResult[]>;
  /** Avvia una sessione Focus/Pomodoro e opzionalmente silenzia le notifiche non urgenti. */
  startFocusSession(
    mode: string,
    label: string,
    durationMinutes: number,
    silenceNotifications: boolean,
  ): Promise<FocusSessionState>;
  /** Interrompe o completa la sessione Focus attiva registrando il progresso. */
  stopFocusSession(completed: boolean): Promise<FocusSessionState>;
  /** Salva la configurazione del filtro notifiche intelligente (Focus Shield). */
  saveNotificationFilter(config: NotificationFilterConfig): Promise<NotificationFilterConfig>;

  // --- Memoria Semantica, Riunioni, Messaggistica, Manutenzione & Automazione ---
  /** Interroga trasversalmente note, chat, file locali, riunioni ed email (opzionale). */
  querySemanticMemory(
    query: string,
    includeWorkspace?: boolean,
    useAi?: boolean,
  ): Promise<SemanticQueryResult>;
  /** Restituisce lo storico delle trascrizioni riunione analizzate. */
  listMeetings(): Promise<MeetingRecord[]>;
  /** Analizza una trascrizione riunione estraendo sintesi, decisioni e action item. */
  analyzeMeetingTranscript(
    title: string,
    transcript: string,
    durationSec?: number,
    useAi?: boolean,
  ): Promise<MeetingRecord>;
  /** Rimuove un verbale di riunione per ID. */
  deleteMeeting(id: string): Promise<MeetingRecord[]>;
  /** Esporta un action item di riunione come appunto locale o attività Workspace. */
  exportMeetingAction(
    meetingId: string,
    actionId: string,
    target: "note" | "workspace_task",
  ): Promise<MeetingExportResult>;
  /** Carica configurazione, contatti rapidi e inbox Telegram/WhatsApp. */
  getMessagingState(): Promise<MessagingState>;
  /** Aggiorna impostazioni e token bot della messaggistica rapida. */
  saveMessagingConfig(patch: MessagingConfigPatch): Promise<MessagingState>;
  /** Crea o aggiorna un contatto rapido di messaggistica. */
  upsertMessagingContact(contact: MessagingContact): Promise<MessagingContact[]>;
  /** Rimuove un contatto rapido di messaggistica. */
  deleteMessagingContact(id: string): Promise<MessagingContact[]>;
  /** Scarica gli ultimi messaggi in ingresso dal bot Telegram configurato. */
  syncTelegramInbox(): Promise<MessagingState>;
  /** Prepara o invia un messaggio rapido (richiede `confirmed=true` se protetto). */
  sendQuickMessage(
    channel: "telegram" | "whatsapp",
    recipient: string,
    text: string,
    confirmed: boolean,
  ): Promise<SendMessageResult>;
  /** Scansiona le cartelle consentite per rilevare file voluminosi e duplicati. */
  scanPcMaintenance(minSizeMb?: number): Promise<PcMaintenanceReport>;
  /** Elimina un file segnalato dalla manutenzione solo previa conferma esplicita. */
  deleteMaintenanceFile(path: string, confirmed: boolean): Promise<MaintenanceDeleteResult>;
  /** Acquisisce uno snapshot su VPN, interfacce di rete e processi a elevato consumo. */
  getNetworkSecuritySnapshot(): Promise<NetworkSecuritySnapshot>;
  /** Aggiorna soglie di allerta CPU/RAM e monitoraggio disconnessione VPN. */
  saveNetworkMonitorConfig(config: NetworkMonitorConfig): Promise<NetworkMonitorConfig>;
  /** Carica target dev/Git, monitoraggio pagine web e profili autofill moduli. */
  getAutomationOverview(): Promise<AutomationOverview>;
  /** Crea o aggiorna un target di controllo repository Git o script locale. */
  upsertDevTarget(target: DevWatchTarget): Promise<DevWatchTarget[]>;
  /** Rimuove un target dev/Git per ID. */
  deleteDevTarget(id: string): Promise<DevWatchTarget[]>;
  /** Verifica lo stato del target dev/Git e opzionalmente esegue lo script associato. */
  checkDevTarget(id: string, runScript?: boolean): Promise<DevWatchCheckResult>;
  /** Crea o aggiorna un watcher di variazione contenuto per una pagina web. */
  upsertWebWatch(watch: WebPageWatch): Promise<WebPageWatch[]>;
  /** Rimuove un watcher web per ID. */
  deleteWebWatch(id: string): Promise<WebPageWatch[]>;
  /** Controlla immediatamente hash ed estratto di una pagina web monitorata. */
  checkWebWatch(id: string): Promise<WebPageWatch>;
  /** Crea o aggiorna un profilo di compilazione automatica moduli web. */
  upsertFormProfile(profile: FormAutofillProfile): Promise<FormAutofillProfile[]>;
  /** Rimuove un profilo autofill per ID. */
  deleteFormProfile(id: string): Promise<FormAutofillProfile[]>;

  // --- AI Locale Offline-First, Ollama Multipiattaforma & RAG Documenti Locali (Fasi 15 / v5.1) ---
  /** Interroga un endpoint Ollama / OpenAI-compatible locale per verificarne disponibilità e modelli. */
  probeLocalAi(url?: string | null): Promise<LocalAiProbeResult>;
  /** Calcola la guida hardware-aware per modelli locali consigliati, nodi Mesh e stato SLM. */
  getLocalAiGuide(): Promise<LocalAiGuide>;
  /** Avvia la procedura automatica di installazione di Ollama locale. */
  installLocalOllama(): Promise<LocalAiActionResult>;
  /** Avvia il demone Ollama locale se già installato. */
  startLocalOllama(): Promise<LocalAiActionResult>;
  /** Scarica (`pull`) un modello sul server Ollama locale. */
  pullLocalOllamaModel(model: string): Promise<LocalAiActionResult>;
  /** Recupera compatibilità RAM, catalogo GGUF e stato dell'engine SLM on-device. */
  getOnDeviceSlmStatus(): Promise<OnDeviceSlmStatus>;
  /** Scarica un modello SLM quantizzato on-demand per inferenza offline. */
  downloadOnDeviceSlmModel(modelId: string): Promise<LocalAiActionResult>;
  /** Rimuove dal disco un modello SLM scaricato localmente. */
  deleteOnDeviceSlmModel(modelId: string): Promise<LocalAiActionResult>;
  /** Restituisce statistiche dell'indice RAG locale (documenti, chunk, vettori). */
  getRagStatus(): Promise<RagIndexStatus>;
  /** Indicizza i documenti nelle cartelle consentite; `force=true` ricalcola anche quelli invariati. */
  indexRagDocuments(force?: boolean): Promise<RagIndexResult>;
  /** Esegue ricerca ibrida (FTS5 + eventuale similarità vettoriale) sui chunk indicizzati. */
  searchRagDocuments(query: string, limit?: number): Promise<RagSearchResult>;
  /** Svuota completamente l'indice RAG locale. */
  clearRagIndex(): Promise<RagIndexStatus>;

  // --- Client MCP Esterni & Tool Discovery (Fase 16) ---
  /** Restituisce i server MCP configurati e i tool scoperti. */
  listMcpServers(): Promise<McpServerConfig[]>;
  /** Crea o aggiorna la configurazione di un server MCP (`http_sse` o `stdio`). */
  upsertMcpServer(input: McpServerInput): Promise<McpServerConfig[]>;
  /** Elimina un server MCP configurato. */
  deleteMcpServer(serverId: string): Promise<McpServerConfig[]>;
  /** Interroga il server MCP per aggiornare l'elenco dei tool esposti (`tools/list`). */
  syncMcpServerTools(serverId: string): Promise<McpServerConfig>;
  /** Invoca un tool MCP esterno passando gli argomenti JSON; i tool di scrittura richiedono `confirmed=true`. */
  callMcpTool(
    serverId: string,
    toolName: string,
    argumentsJson: Record<string, unknown>,
    confirmed?: boolean,
  ): Promise<McpToolCallResult>;

  // --- Standard Aperti & Domotica Real-Time (Fase 18) ---
  /** Elenca gli account aperti configurati (CalDAV/ICS, CardDAV, RSS/Atom, IMAP/SMTP). */
  listOpenAccounts(): Promise<OpenAccountConfig[]>;
  /** Crea o aggiorna un account basato su protocolli aperti. */
  upsertOpenAccount(input: OpenAccountInput): Promise<OpenAccountConfig[]>;
  /** Elimina un account aperto configurato. */
  deleteOpenAccount(id: string): Promise<OpenAccountConfig[]>;
  /** Sincronizza eventi, contatti, feed RSS ed email da tutti gli account aperti attivi. */
  syncOpenStandards(): Promise<OpenStandardsOverview>;
  /** Invia una mail via SMTP aperto previa conferma esplicita (`confirmed`). */
  sendOpenSmtpEmail(
    accountId: string,
    to: string,
    subject: string,
    body: string,
    confirmed?: boolean,
  ): Promise<OpenSmtpSendResult>;
  /** Legge la configurazione del broker MQTT locale. */
  getMqttConfig(): Promise<MqttConfig>;
  /** Salva i parametri del broker MQTT (host, porta, credenziali, prefisso topic). */
  saveMqttConfig(input: MqttConfigInput): Promise<MqttConfig>;
  /** Pubblica un messaggio grezzo su un topic MQTT. */
  publishMqttMessage(topic: string, payload: string): Promise<MqttPublishResult>;
  /** Esegue discovery mDNS/LAN per individuare dispositivi domotici compatibili. */
  discoverLanDevices(): Promise<LanDiscoveryResult>;
  /** Sincronizza in tempo reale le entità di Home Assistant tramite WebSocket/fallback HTTP. */
  syncHomeAssistantRealtime(): Promise<HaRealtimeSyncResult>;

  // --- Connettori & Integrazioni Domotica ("Skill" Cloud/OAuth/LAN, Fase 30) ---
  listSmartHomeConnectors(): Promise<SmartHomeConnectorInfo[]>;
  configureSmartHomeConnector(input: SmartHomeConnectorConfigInput): Promise<SmartHomeConnectorInfo>;
  syncSmartHomeConnector(connectorId: string): Promise<SmartHomeConnectorSyncResult>;
  disconnectSmartHomeConnector(connectorId: string): Promise<SmartHomeConnectorInfo>;

  // --- ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19) ---
  /** Restituisce PIN di pairing locale, payload QR e peer Mesh configurati. */
  getMeshInfo(): Promise<MeshPairingInfo>;
  /** Rigenera il PIN di pairing LAN invalidando il precedente. */
  regenerateMeshPin(): Promise<MeshPairingInfo>;
  /** Scansiona la rete locale alla ricerca di altri nodi ATLAS Mesh o istanze Ollama LAN. */
  discoverMeshLanCandidates(): Promise<MeshLanDiscoveryCandidate[]>;
  /** Aggiunge o aggiorna un nodo peer Mesh P2P. */
  upsertMeshPeer(input: MeshPeerInput): Promise<MeshPeerConfig[]>;
  /** Rimuove un nodo peer Mesh dalla rubrica locale. */
  deleteMeshPeer(id: string): Promise<MeshPeerConfig[]>;
  /** Esegue la sincronizzazione cifrata P2P di fatti e chat con il peer selezionato. */
  syncMeshPeer(peerId: string): Promise<MeshSyncResult>;
  /** Elenca i manifest dei plugin utente personalizzati installati localmente. */
  listUserPlugins(): Promise<UserPluginManifest[]>;
  /** Valida e salva un manifest JSON di plugin utente. */
  saveUserPlugin(manifest: UserPluginManifest): Promise<UserPluginManifest[]>;
  /** Elimina un plugin utente per ID. */
  deleteUserPlugin(id: string): Promise<UserPluginManifest[]>;

  // --- Capacità Nativa Desktop / Web Bridge / Ciclo di Vita (opzionali) ---
  /** Invia una notifica nativa del sistema operativo. */
  sendNativeNotification?(title: string, body: string): Promise<boolean>;
  /** Sincronizza tema chiaro/scuro e colore di sfondo della finestra nativa. */
  setWindowTheme?(light: boolean, bgHex?: string): Promise<boolean>;
  /** Riavvia il processo applicativo (o ricarica la pagina su runtime web/TV). */
  restartServer(): Promise<void>;
  /** Termina l'applicazione o chiude la finestra (no-op sul client HTTP LAN per sicurezza). */
  shutdownServer(): Promise<void>;
  /** Indica se l'app gira come binario nativo desktop (esclude mobile/TV/browser). */
  isDesktopNative?(): boolean;
  /** Registra o rimuove la scorciatoia da tastiera globale di sistema. */
  setGlobalShortcut?(
    enabled: boolean,
    shortcut?: string,
  ): Promise<{ ok: boolean; enabled: boolean; shortcut: string; error?: string }>;
  /** Verifica lo stato dell'avvio automatico all'accesso utente. */
  getAutostartStatus?(): Promise<AutostartStatus>;
  /** Abilita o disabilita l'avvio automatico del sistema operativo. */
  setAutostart?(enabled: boolean): Promise<AutostartStatus>;
  /** Restituisce stato, porte, URL LAN e token corrente del Web Bridge HTTP/SSE. */
  getWebBridgeStatus?(): Promise<WebBridgeStatus>;
  /** Configura avvio, esposizione LAN e porta del Web Bridge HTTP/SSE. */
  configureWebBridge?(
    enabled: boolean,
    lanEnabled: boolean,
    port?: number | null,
  ): Promise<WebBridgeStatus>;
  /** Rigenera il token/PIN di accesso del Web Bridge LAN invalidando i client precedenti. */
  regenerateWebBridgeToken?(): Promise<WebBridgeStatus>;
  /** Sottoscrive l'evento di apertura dell'overlay rapido (hotkey/tray); restituisce `unlisten`. */
  listenQuickOverlay?(cb: (source: string) => void): Promise<() => void>;
  /** Sottoscrive la richiesta di reset cache emessa dalla tray nativa; restituisce `unlisten`. */
  listenCacheReset?(cb: (source: string) => void): Promise<() => void>;
  /** Sottoscrive gli aggiornamenti di autostart/scorciatoia emessi dal menu System Tray Desktop. */
  listenDesktopPrefsChanged?(
    cb: (payload: { autostart_enabled?: boolean; hotkey_enabled?: boolean; hotkey_combo?: string }) => void,
  ): Promise<() => void>;
}

// ============================================================================
// 2. Registro Trasporto Attivo & Auto-Rilevamento
// ============================================================================

/**
 * Risultato dell'inizializzazione e dell'auto-rilevamento del trasporto attivo.
 */
export interface TransportInitResult {
  /** Modalità di esecuzione selezionata: nativa Tauri, Vega OS, Bridge HTTP o mock Preview. */
  mode: "tauri" | "vega" | "http" | "preview";
  /** `true` se il Bridge HTTP LAN richiede l'inserimento/verifica di un PIN o Token valido. */
  authRequired: boolean;
}

// Istanza singleton inizializzata in modo sincrono con il miglior runtime leggero
// rilevabile subito (evita errori se qualche hook legge `getTransport()` prima di `initTransport()`).
// `BrowserPreviewTransport` (~3.000 righe di mock) viene caricato dinamicamente solo in fallback.
let activeTransport: AtlasTransport = isTauriRuntime()
  ? new TauriTransport()
  : isVegaRuntime()
    ? new VegaTransport()
    : new HttpTransport();

// Cache del chunk lazy `browserPreviewTransport` per evitare import duplicati in modalità demo.
let previewTransportPromise: Promise<AtlasTransport> | null = null;

/** Carica on-demand `BrowserPreviewTransport` in un chunk Vite separato (ottimizza cold start Fire TV/Mobile). */
async function loadPreviewTransport(): Promise<AtlasTransport> {
  if (!previewTransportPromise) {
    previewTransportPromise = import("./browserPreviewTransport").then(
      (mod) => new mod.BrowserPreviewTransport(),
    );
  }
  return previewTransportPromise;
}

/**
 * Restituisce l'istanza corrente di `AtlasTransport` (Tauri IPC, Bridge Vega OS, HTTP o Preview).
 * Viene chiamata dagli hook e dai plugin per eseguire operazioni senza conoscere il canale fisico.
 */
export function getTransport(): AtlasTransport {
  return activeTransport;
}

/**
 * Sostituisce esplicitamente l'istanza di trasporto attiva (usato per bootstrap manuale o test).
 * @param transport Nuova implementazione conforme al contratto `AtlasTransport`.
 */
export function setTransport(transport: AtlasTransport): void {
  activeTransport = transport;
}

/**
 * Esegue l'auto-rilevamento asincrono del miglior canale dati disponibile all'avvio:
 *   1. Se il runtime nativo Tauri 2 è presente, seleziona `TauriTransport` (no auth LAN).
 *   2. Se il runtime Amazon Vega OS è presente, seleziona `VegaTransport` (no auth LAN).
 *   3. Nel browser esegue una probe HTTP su `/api/health`: se non risponde `atlas-core`,
 *      mantiene il fallback sicuro `BrowserPreviewTransport` su `localStorage`.
 *   4. Se il Bridge HTTP risponde, attiva `HttpTransport` e verifica l'eventuale requisito
 *      di autenticazione (`auth_required`): legge il token da URL/localStorage e lo valida
 *      sul server prima di segnalare `authRequired: false`.
 *
 * @returns Esito del rilevamento con modalità scelta e stato di autenticazione richiesta.
 */
export async function initTransport(): Promise<TransportInitResult> {
  // Priorità 1: WebView nativa Tauri 2 (Desktop, Android/Fire TV, iOS).
  if (isTauriRuntime()) {
    activeTransport = new TauriTransport();
    return { mode: "tauri", authRequired: false };
  }
  // Priorità 2: Runtime nativo Amazon Vega OS (Kepler / Fire TV).
  if (isVegaRuntime()) {
    activeTransport = new VegaTransport();
    return { mode: "vega", authRequired: false };
  }

  // Priorità 3: Verifica presenza del Bridge HTTP/SSE Rust sull'origine corrente.
  const health = await probeHttpBridge();
  if (!health) {
    // Fallback 4: nessun backend raggiungibile → carica il mock locale in un chunk separato.
    activeTransport = await loadPreviewTransport();
    return { mode: "preview", authRequired: false };
  }

  // Il Bridge ha risposto con app === "ATLAS": si passa stabilmente al trasporto HTTP/SSE.
  activeTransport = new HttpTransport();
  if (!health.auth_required) {
    // Accesso loopback autorizzato senza PIN/Token.
    return { mode: "http", authRequired: false };
  }

  // Accesso protetto (es. LAN): cerca un token già salvato o arrivato in query string (`?token=`).
  const token = getStoredWebToken();
  if (!token) {
    // Token assente: la UI deve mostrare la schermata di sblocco PIN/Token.
    return { mode: "http", authRequired: true };
  }

  // Valida lato server che il token memorizzato non sia scaduto o rigenerato.
  const check = await verifyHttpBridgeToken(token);
  return { mode: "http", authRequired: !check.ok };
}
