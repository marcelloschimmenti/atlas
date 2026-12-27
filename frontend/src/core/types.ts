/**
 * ATLAS HUD Frontend - Tipi e Interfacce di Dominio
 *
 * Ruolo del modulo:
 *   Definisce l'intero contratto dati TypeScript condiviso tra i trasporti
 *   (`TauriTransport`, `HttpTransport`, `VegaTransport`, `BrowserPreviewTransport`),
 *   lo store applicativo, i plugin modulari e i componenti React 19.
 *
 * Convenzioni architetturali:
 *   - I nomi dei campi delle interfacce rispecchiano fedelmente lo schema `snake_case`
 *     serializzato da `serde` nel core Rust (`atlas-core`) per evitare traduzioni inutili
 *     sui payload ricevuti da IPC, HTTP RPC o FFI JSON.
 *   - I campi di data/ora usano stringhe ISO-8601 (`YYYY-MM-DD` o timestamp completi)
 *     salvo diversa indicazione (es. `ora` in `HH:MM`, `timestamp` in ms epoch).
 *   - Le informazioni sensibili (token OAuth, chiavi domotica, token MCP/Telegram)
 *     compaiono nelle strutture di stato solo come flag booleani `*_saved` / `has_*`,
 *     restando custodite nel Vault cifrato AES-256-GCM lato backend.
 *
 * Indice sezioni:
 *   1. Conversazione, Memoria & AI
 *   2. Meteo, Sistema, Voci & Notifiche
 *   3. Impostazioni & Personalizzazione HUD
 *   4. Storage SQLite, Ricerca FTS5 & Backup Cifrato
 *   5. Sincronizzazione Cloud Multi-Provider (Google + Microsoft)
 *   6. Workspace Multi-Provider (Calendar, Tasks, Mail) & Conferma Azioni
 *   7. Motore Proattivo, Abitudini & Briefing
 *   8. Controllo Multimediale, Screenshot & File Locali
 *   9. Documenti Cloud (Google Drive & OneDrive)
 *   10. Domotica & Smart Home
 *   11. Produttività, Visione Webcam/Schermo, Clipboard & Snippet
 *   12. Routine Contestuali, Modalità Focus & Notifiche Intelligenti
 *   13. Memoria Semantica, Riunioni & Messaggistica Istantanea
 *   14. Manutenzione PC, Rete/VPN, Script/Git & Automazione Browser
 *   15. AI Locale Offline-First & RAG Documenti Locali
 *   16. Motore Agentico Multi-Step & Client MCP
 *   17. Standard Aperti (CalDAV/CardDAV, IMAP/SMTP, RSS/iCal)
 *   18. Domotica Real-Time (WebSocket HA, MQTT & mDNS)
 *   19. ATLAS Mesh P2P LAN & Plugin Utente Esterni
 *   20. Voce Locale 100% Offline (Whisper STT / Piper & Kokoro TTS)
 */

// ============================================================================
// 1. Tipi Conversazione, Memoria & AI
// ============================================================================

/**
 * Stadio/tier del motore AI che ha effettivamente elaborato una risposta:
 * dal provider cloud fino ai fallback locali/on-device e deterministico offline.
 */
export type AiExecutionStage =
  | "cloud"
  | "localhost"
  | "ollama_mesh"
  | "slm_on_device"
  | "offline_deterministic";

/** Riferimento a una fonte web citata nella risposta AI (titolo e URL cliccabile). */
export interface FonteWeb {
  title: string;
  url: string;
}

/** Singolo messaggio visualizzato nella cronologia chat (utente, modello o nota di sistema). */
export interface MessaggioChat {
  id?: string;
  role: "user" | "model";
  text: string;
  time: string;
  fonti?: FonteWeb[];
  isSystem?: boolean;
  /** Eventuale azione proposta dall'AI in attesa di conferma esplicita utente. */
  pending_action?: PendingAction | null;
  pending_action_status?: "pending" | "executing" | "confirmed" | "cancelled" | "error";
  pending_action_result?: string;
  /** Passi eseguiti dal motore agentico multi-step associati a questa risposta. */
  agent_steps?: AgentPlanStep[];
  ai_stage?: AiExecutionStage | string;
  ai_provider_label?: string;
}

/** Metadati (e contenuto opzionale) di una conversazione archiviata nello storico. */
export interface ChatSalvataMeta {
  id: string;
  titolo: string;
  creata_il?: string;
  aggiornata_il?: string;
  count?: number;
  appunti_count?: number;
  messaggi?: MessaggioChat[];
  appunti?: FattoMemoria[];
}

/** Singolo fatto/appunto persistente memorizzato nella memoria a lungo termine. */
export interface FattoMemoria {
  id: number;
  data: string;
  testo: string;
}

/** Payload completo della memoria utente restituito al bootstrap e dopo handoff/sync. */
export interface MemoriaPayload {
  fatti: FattoMemoria[];
  conversazione: MessaggioChat[];
  chat_salvate?: ChatSalvataMeta[];
  chat_attiva_id?: string | null;
  session_id?: string;
  session_updated_at?: string;
}

/** Singolo modello AI selezionabile dall'utente (identificato da `uid = "<provider>::<id>"`). */
export interface ModelloAi {
  uid: string;
  provider: string;
  provider_label: string;
  id: string;
  label: string;
}

/** Stato di configurazione e disponibilità modelli per ciascun provider AI. */
export interface ProviderStato {
  configured: boolean;
  source?: string;
  count: number;
  error: string | null;
}

/** Catalogo aggregato di tutti i modelli AI pronti e stato connettività. */
export interface CatalogoModelliAi {
  models: ModelloAi[];
  providers_status?: Record<string, ProviderStato>;
  source: string;
  has_api_key: boolean;
  ai_online: boolean;
}

/**
 * Singolo evento emesso durante `streamChat` (IPC Tauri, SSE HTTP o sintesi Vega/Preview).
 * - `meta`: nome utente, fonti o piano agentico iniziali;
 * - `status`: aggiornamento testuale transitorio (es. ricerca web o RAG in corso);
 * - `delta`: frammento incrementale di testo della risposta;
 * - `done`: chiusura stream con testo finale e metadati di esecuzione;
 * - `error`: segnalazione errore recuperabile o fatale.
 */
export interface StreamEvent {
  type: "meta" | "status" | "delta" | "done" | "error";
  text?: string;
  risposta?: string;
  fonti?: FonteWeb[];
  azione?: string | null;
  pending_action?: PendingAction | null;
  agent_steps?: AgentPlanStep[];
  nome_utente?: string;
  message?: string;
  fallback_stage?: string;
  slm_prompt?: string;
  ai_stage?: AiExecutionStage | string;
  ai_provider_label?: string;
}

// ============================================================================
// 2. Tipi Meteo, Sistema, Voci & Notifiche
// ============================================================================

/** Preferenza di rilevamento località meteo (automatica GPS/IP o manuale). */
export interface MeteoSetting {
  modo: "auto" | "manuale";
  citta: string;
  lat: number | null;
  lon: number | null;
  nome: string;
}

/** Previsione meteorologica giornaliera sintetica. */
export interface WeatherForecastDay {
  date: string;
  min_c: number | string;
  max_c: number | string;
  desc: string;
  weather_code: string;
  rain_chance: number;
  wind_kmph: number | string;
}

/** Payload completo del meteo corrente, metadati cache e previsioni multi-giorno. */
export interface AirQualityData {
  european_aqi?: number;
  label: string;
  pm2_5?: number;
  pm10?: number;
  ozone?: number;
  pollen_label: string;
  alder_pollen?: number;
  birch_pollen?: number;
  grass_pollen?: number;
  olive_pollen?: number;
  ragweed_pollen?: number;
}

/** Configurazione notifiche push remote (`ntfy.sh` / `Gotify`) esposta alla UI (Fase 45/49). */
export interface PushNotifyConfig {
  enabled: boolean;
  provider: "ntfy" | "gotify" | string;
  server_url: string;
  topic: string;
  token_saved: boolean;
}

export interface PushNotifyConfigInput {
  enabled: boolean;
  provider: string;
  server_url: string;
  topic: string;
  token?: string | null;
}

/** Configurazione backup sync E2EE `WebDAV` / `Nextcloud` (Fase 46/49). */
export interface WebDavConfig {
  enabled: boolean;
  base_url: string;
  remote_path: string;
  username: string;
  password_saved: boolean;
}

export interface WebDavConfigInput {
  enabled: boolean;
  base_url: string;
  remote_path: string;
  username: string;
  password?: string | null;
}

/** Voce nota Markdown rilevata in un vault Obsidian locale (Fase 47/49). */
export interface ObsidianNoteEntry {
  title: string;
  relative_path: string;
  tags: string[];
}

/** Stima percorso restituita da OSRM (Fase 47/51). */
export interface TravelEstimate {
  duration_min: number;
  distance_km: number;
  summary: string;
}

/** Telemetria istantanea inverter fotovoltaico Fronius (Fase 44/51). */
export interface SolarPowerFlow {
  pv_watts: number;
  grid_watts: number;
  load_watts: number;
  battery_soc_pct?: number;
  self_consumption_pct?: number;
}

/** Lettura trifase locale Shelly Pro 3EM / EM (Fase 44/51). */
export interface ThreePhaseMeterReading {
  total_act_power_w: number;
  total_energy_wh?: number;
  phase_powers_w: [number, number, number];
}

/** Documento restituito da Paperless-ngx (Fase 47/51). */
export interface PaperlessDocSummary {
  id: number;
  title: string;
  created: string;
  url: string;
}

/** Sessione attiva Jellyfin LAN (Fase 47/51). */
export interface JellyfinSessionSummary {
  device_name: string;
  client: string;
  now_playing: string;
  is_paused: boolean;
}

/** Endpoint LAN salvati per fotovoltaico Fronius e misuratore Shelly Pro 3EM (v9.0.0). */
export interface EnergyLanEndpoints {
  fronius_url: string;
  shelly_3em_url: string;
}

/** Coordinate geografiche Casa ↔ Lavoro persistite per OSRM (v9.0.0). */
export interface CommuteCoords {
  home_lat: number;
  home_lon: number;
  work_lat: number;
  work_lon: number;
}

/** Singolo nodo rilevato da `tailscale status --json` (v9.0.0). */
export interface TailscalePeerSummary {
  hostname: string;
  dns_name: string;
  os: string;
  ip: string;
  online: boolean;
  is_self: boolean;
}

/** Riepilogo dello stato locale della rete privata Tailscale (v9.0.0). */
export interface TailscaleStatusSummary {
  installed: boolean;
  backend_state: string;
  peers: TailscalePeerSummary[];
}

export interface WeatherData {
  citta: string;
  temp_c: number | string;
  feels_like_c: number | string;
  humidity: number | string;
  wind_kmph: number | string;
  desc: string;
  weather_code?: string;
  gps: boolean;
  manual?: boolean;
  sunrise?: string;
  sunset?: string;
  forecast: WeatherForecastDay[];
  air_quality?: AirQualityData;
  ok: boolean;
  cached?: boolean;
  cached_at?: string;
}

export interface WeatherSuggestion {
  name: string;
  admin1: string;
  country: string;
  lat: number;
  lon: number;
}

/** Istantanea telemetrica delle risorse di sistema (CPU, RAM, disco, batteria, uptime). */
export interface SystemStats {
  cpu: number;
  cpu_mode?: string;
  ram_percent: number;
  ram_used_gb: number;
  ram_total_gb: number;
  disk_used_gb: number;
  disk_total_gb: number;
  battery_percent: number | null;
  battery_plugged: boolean;
  uptime_seconds?: number;
}

export interface InstalledApp {
  id: string;
  name: string;
  target: string;
  category: string;
}

/** Profilo hardware/OS e inventario applicazioni installate del dispositivo ospite. */
export interface DeviceProfile {
  device_kind: string;
  device_label: string;
  os_name: string;
  os_version: string;
  arch: string;
  host_name: string;
  manufacturer: string;
  cpu_brand: string;
  cpu_cores: number;
  ram_total_gb: number;
  ram_available_gb: number;
  disk_total_gb: number;
  disk_free_gb: number;
  installed_apps_count: number;
  installed_apps: InstalledApp[];
  runtime: string;
}

/** Patch parziale inviata dal client per integrare il profilo dispositivo lato OS/browser. */
export type DeviceContextOverride = Partial<Omit<DeviceProfile, "installed_apps_count">>;

export interface LaunchAppResponse {
  ok: boolean;
  app_name: string;
  message: string;
  target?: string;
  delegated_to_client: boolean;
}

export interface VoiceItem {
  id: string;
  label: string;
}

export interface VoicesPayload {
  voices: VoiceItem[];
  current: string;
}

export type LivelloNotifica = "warning" | "error";

/** Singola voce/avviso di sistema generata dal backend o da un'integrazione. */
export interface NotificaSistema {
  id: number;
  livello: LivelloNotifica;
  sorgente: string;
  messaggio: string;
  timestamp: number;
  ora: string;
}

export interface NotifichePayload {
  items: NotificaSistema[];
  counts: {
    error: number;
    warning: number;
    total: number;
  };
  level: "ok" | "warning" | "error";
}

// ============================================================================
// 3. Tipi Impostazioni & Personalizzazione HUD
// ============================================================================

/** Riepilogo risolto dal backend pronto per il consumo diretto da parte della UI. */
export interface ImpostazioniRisolte {
  nome_utente: string;
  nome_sistema: string;
  nome_richiesto: boolean;
  ai_provider: string;
  ai_model: string;
  ai_uid: string;
  gemini_model: string;
  citta_default: string;
  meteo_valido: boolean;
  has_api_key: boolean;
  ai_online: boolean;
  models_catalog?: CatalogoModelliAi;
  providers: {
    gemini: boolean;
    groq: boolean;
    openai: boolean;
    anthropic: boolean;
    local?: boolean;
  };
}

/** Struttura completa delle impostazioni utente persistenti (aspetto, AI, meteo, chiavi). */
export interface ImpostazioniComplete {
  voce: string;
  voce_attiva: boolean;
  ragionamento_rapido: boolean;
  hotkey_attiva?: boolean;
  hotkey_combo?: string;
  modo_tema: string;
  layout: string;
  colore: string;
  tema?: string;
  font: string;
  ai_provider: string;
  ai_model: string;
  gemini_model: string;
  gemini_api_key: string;
  groq_api_key: string;
  openai_api_key: string;
  anthropic_api_key: string;
  local_ai_enabled?: boolean;
  local_ai_url?: string;
  rag_auto_inject?: boolean;
  nome_utente: string;
  citta_default: string;
  meteo: MeteoSetting;
  resolved?: ImpostazioniRisolte;
}

/** Identificatori dei campi chiave API cloud supportati dalla modale Chiavi. */
export type ApiKeyFieldId = "gemini_api_key" | "groq_api_key" | "openai_api_key" | "anthropic_api_key";
/** Stato visivo della validazione di una chiave API nel form. */
export type KeyValidationState = "empty" | "valid" | "invalid";
/** Stato animato dell'orb centrale dell'HUD. */
export type OrbState = "idle" | "active" | "thinking";

// ============================================================================
// 4. Tipi Storage SQLite, Ricerca FTS5 & Backup Cifrato
// ============================================================================

/** Stato diagnostico del database locale SQLite e del Vault cifrato AES-256-GCM. */
export interface StorageStatus {
  engine: string;
  db_file: string;
  vault_backend: string;
  encrypted_vault: boolean;
  migrated_from_json: boolean;
  facts_count: number;
  saved_chats_count: number;
  protected_keys_count: number;
  schema_version: number;
}

export interface MemorySearchHit {
  kind: "fact" | "chat" | string;
  id: string;
  title: string;
  snippet: string;
  date: string;
}

export interface MemorySearchResult {
  query: string;
  hits: MemorySearchHit[];
}

export interface BackupExportResponse {
  ok: boolean;
  filename: string;
  content: string;
  encrypted: boolean;
  includes_keys: boolean;
}

export interface BackupImportResponse {
  ok: boolean;
  mode: "merge" | "replace" | string;
  facts_imported: number;
  chats_imported: number;
  keys_imported: number;
}

// ============================================================================
// 5. Tipi Sincronizzazione Cloud Multi-Provider (Google + Microsoft)
// ============================================================================

/** Provider cloud supportati per backup cifrato e continuità multi-dispositivo. */
export type CloudProviderId = "google" | "microsoft";

/** Stato aggregato OAuth, device flow e cronologia sincronizzazione per Google e Microsoft. */
export interface CloudSyncStatus {
  provider: string;
  active_provider: "" | "google" | "microsoft" | string;
  configured: boolean;
  has_client_secret: boolean;
  client_id_preview: string;
  connected: boolean;
  google_email: string;
  google_builtin_available: boolean;
  google_using_custom_client: boolean;
  google_gmail_enabled: boolean;
  microsoft_builtin_available: boolean;
  microsoft_using_custom_client: boolean;
  microsoft_configured: boolean;
  microsoft_client_id_preview: string;
  microsoft_connected: boolean;
  microsoft_email: string;
  microsoft_last_sync_at: string;
  microsoft_last_sync_summary: string;
  auth_in_progress: boolean;
  auth_provider: "" | "google" | "microsoft" | string;
  auth_flow: "" | "pkce" | "device" | string;
  verification_url: string;
  user_code: string;
  auth_error: string;
  last_sync_at: string;
  last_sync_summary: string;
  has_saved_passphrase: boolean;
  saved_include_keys: boolean;
  auto_sync_enabled?: boolean;
  auto_sync_provider?: string;
  auto_sync_ready?: boolean;
  device_id?: string;
  session_id?: string;
}

/** Proposta di ripresa sessione proveniente da un altro dispositivo dello stesso account. */
export interface SessionHandoffCandidate {
  session_id: string;
  chat_id: string | null;
  title: string;
  updated_at: string;
  device_id: string;
  device_kind: string;
  device_label: string;
  provider: string;
  preview: string;
  messages_count: number;
  notes_count: number;
}

export interface SyncHistoryEntry {
  timestamp: string;
  provider: string;
  action: string;
  ok: boolean;
  summary: string;
}

/** Stato completo della continuità cross-device (auto-sync, policy energetiche, handoff). */
export interface ContinuityState {
  device_id: string;
  device_kind: string;
  device_label: string;
  session_id: string;
  session_updated_at: string;
  auto_sync_enabled: boolean;
  auto_sync_provider: string;
  auto_sync_ready: boolean;
  auto_sync_interval_minutes?: number;
  auto_sync_pause_on_low_battery?: boolean;
  auto_sync_allow_background?: boolean;
  auto_sync_daily_backup_hour?: number | null;
  sync_history?: SyncHistoryEntry[];
  last_auto_sync_at: string;
  last_auto_sync_error: string;
  pending_handoff: SessionHandoffCandidate | null;
}

export interface AutoSyncResponse {
  ok: boolean;
  skipped: boolean;
  reason: string;
  providers_synced: string[];
  facts_imported: number;
  chats_imported: number;
  keys_imported: number;
  handoff_detected: boolean;
  continuity: ContinuityState;
}

export interface HandoffActionResponse {
  ok: boolean;
  applied: boolean;
  message: string;
  memory: MemoriaPayload;
  continuity: ContinuityState;
}

export interface GoogleAuthStartResponse {
  ok: boolean;
  flow: "pkce" | "device" | string;
  auth_url: string;
  verification_url: string;
  user_code: string;
  expires_in: number;
}

export interface CloudSyncActionResponse {
  ok: boolean;
  action: "sync" | "push" | "pull" | string;
  message: string;
  synced_at: string;
  facts_imported: number;
  chats_imported: number;
  keys_imported: number;
}

// ============================================================================
// 6. Tipi Workspace Multi-Provider (Calendar, Tasks, Mail) & Conferma Azioni
// ============================================================================

export interface CalendarEvent {
  id: string;
  provider?: "google" | "microsoft" | string;
  summary: string;
  start: string;
  end: string;
  location: string;
  description: string;
  html_link: string;
  all_day: boolean;
}

export interface GoogleTaskItem {
  id: string;
  provider?: "google" | "microsoft" | string;
  list_id: string;
  title: string;
  notes: string;
  due: string;
  completed: boolean;
}

export interface GmailSummary {
  id: string;
  provider?: "google" | "microsoft" | string;
  thread_id: string;
  from: string;
  subject: string;
  date: string;
  snippet: string;
  unread: boolean;
}

/** Panoramica unificata di calendario, attività ed email recenti multi-provider. */
export interface WorkspaceOverview {
  connected: boolean;
  google_email: string;
  microsoft_connected: boolean;
  microsoft_email: string;
  gmail_available: boolean;
  calendar_events: CalendarEvent[];
  tasks: GoogleTaskItem[];
  recent_emails: GmailSummary[];
  calendar_error: string | null;
  tasks_error: string | null;
  gmail_error: string | null;
}

/** Azione sensibile proposta dall'AI che richiede approvazione esplicita prima dell'esecuzione. */
export interface PendingAction {
  id: string;
  kind: string;
  title: string;
  summary: string;
  payload: Record<string, unknown>;
}

export interface WorkspaceActionResult {
  ok: boolean;
  kind: string;
  message: string;
  item_id?: string;
  html_link?: string;
}

// ============================================================================
// 7. Tipi Motore Proattivo, Abitudini & Briefing
// ============================================================================

export interface ProactivePreferences {
  enabled: boolean;
  native_notifications: boolean;
  morning_briefing_enabled: boolean;
  morning_briefing_hour: number;
  calendar_weather_alerts: boolean;
  calendar_lead_minutes: number;
  quiet_hours_start: number;
  quiet_hours_end: number;
  battery_alerts: boolean;
  urgent_email_alerts?: boolean;
  priority_senders?: string;
  briefing_refresh_minutes?: number;
}

export interface UrgentEmailItem {
  id: string;
  provider: string;
  from: string;
  subject: string;
  reason: string;
}

export interface UserHabitsSummary {
  total_interactions: number;
  peak_hour: number | null;
  typical_active_window: string;
  top_topics: string[];
  favorite_cities: string[];
  last_interaction_at: string;
}

export interface ProactiveAlert {
  id: string;
  kind: "morning_briefing" | "calendar_weather" | "calendar_upcoming" | "task_due" | "battery_low" | string;
  severity: "info" | "warning" | string;
  title: string;
  body: string;
  created_at: string;
  action_prompt: string;
  dismissed: boolean;
}

export interface MorningBriefingSnapshot {
  date: string;
  generated_at: string;
  greeting: string;
  weather_summary: string;
  events_count: number;
  events_summary: string[];
  tasks_count: number;
  tasks_summary: string[];
  unread_emails_count: number;
  urgent_emails_count?: number;
  urgent_emails?: UrgentEmailItem[];
  weather_agenda_advice?: string[];
  spoken_script?: string;
  notes_count: number;
  highlights: string[];
  chat_prompt: string;
}

/** Stato completo del motore proattivo (preferenze, abitudini, avvisi attivi e briefing). */
export interface ProactiveState {
  prefs: ProactivePreferences;
  habits: UserHabitsSummary;
  alerts: ProactiveAlert[];
  briefing: MorningBriefingSnapshot | null;
  quiet_hours_active: boolean;
  last_evaluated_at: string;
}

export interface ProactiveEvaluateResponse {
  state: ProactiveState;
  new_alerts: ProactiveAlert[];
}

export interface AutostartStatus {
  ok: boolean;
  enabled: boolean;
  supported: boolean;
  error?: string;
}

// ============================================================================
// 8. Tipi Controllo Multimediale, Screenshot & File Locali (Fase 7)
// ============================================================================

export interface DeviceControlCapabilities {
  media: boolean;
  brightness: boolean;
  power: boolean;
  screenshot: boolean;
  files: boolean;
}

/** Stato e capacità hardware di controllo dispositivo e cartelle consentite. */
export interface DeviceControlState {
  capabilities: DeviceControlCapabilities;
  brightness_percent: number | null;
  allowed_dirs: string[];
  screenshots_dir: string;
  platform: string;
}

export interface DeviceControlResult {
  ok: boolean;
  action: string;
  message: string;
  brightness_percent?: number | null;
}

export interface ScreenshotResult {
  ok: boolean;
  path: string;
  filename: string;
  size_kb: number;
  data_url_preview?: string | null;
  analysis?: string | null;
  message: string;
}

export interface LocalFileEntry {
  path: string;
  name: string;
  ext: string;
  size_bytes: number;
  modified_at: string;
  parent_dir: string;
  readable_text: boolean;
}

export interface LocalFileSearchResult {
  query: string;
  total: number;
  files: LocalFileEntry[];
  allowed_dirs: string[];
}

export interface LocalFileReadResult {
  ok: boolean;
  path: string;
  name: string;
  size_bytes: number;
  truncated: boolean;
  content: string;
  message: string;
}

// ============================================================================
// 9. Tipi Documenti Cloud (Google Drive & Microsoft OneDrive — Fase 8)
// ============================================================================

export interface CloudDocumentItem {
  id: string;
  provider: "google" | "microsoft" | string;
  name: string;
  mime_type: string;
  size_bytes: number;
  modified_at: string;
  web_url: string;
  is_google_workspace: boolean;
}

/** Risultato della ricerca documenti su Google Drive e Microsoft OneDrive. */
export interface CloudDocumentSearchResult {
  query: string;
  total: number;
  documents: CloudDocumentItem[];
  google_error: string | null;
  microsoft_error: string | null;
}

export interface CloudDocumentReadResult {
  ok: boolean;
  provider: string;
  id: string;
  name: string;
  mime_type: string;
  web_url: string;
  truncated: boolean;
  content: string;
  summary?: string | null;
  message: string;
}

// ============================================================================
// 10. Tipi Domotica & Smart Home (Fase 9)
// ============================================================================

/** Rappresentazione unificata di un dispositivo domotico (Home Assistant, Shelly, Hue, WLED, Tasmota, Webhook). */
export interface SmartHomeDevice {
  id: string;
  name: string;
  kind:
    | "light"
    | "switch"
    | "plug"
    | "climate"
    | "cover"
    | "fan"
    | "lock"
    | "alarm"
    | "sensor"
    | "scene"
    | "media"
    | string;
  protocol: "home_assistant" | "shelly" | "hue" | "wled" | "tasmota" | "webhook" | string;
  room: string;
  state: string;
  online: boolean;
  controllable: boolean;
  is_critical: boolean;
  brightness?: number | null;
  /** Temperatura ambientale rilevata da un sensore o termostato (°C). */
  temperature?: number | null;
  /** Temperatura interna del dispositivo/chip (es. PCB Shelly, protezione a 95°C). */
  device_temperature?: number | null;
  target_temperature?: number | null;
  power_watts?: number | null;
  /** Contatore cumulativo energia in Watt-ora (Wh), se esposto dal dispositivo. */
  energy_wh?: number | null;
  endpoint_url?: string | null;
  entity_id?: string | null;
  webhook_on_url?: string | null;
  webhook_off_url?: string | null;
  unit?: string | null;
  /** Marca e modello leggibili rilevati dal connettore (es. "Shelly 1PM Gen3"). */
  model?: string | null;
  updated_at: string;
}

export interface SmartHomeSceneStep {
  device_id: string;
  command: string;
  value?: unknown;
}

export interface SmartHomeScene {
  id: string;
  name: string;
  description: string;
  steps: SmartHomeSceneStep[];
  updated_at: string;
}

export interface SmartHomeConfig {
  enabled: boolean;
  ha_url: string;
  ha_token_saved: boolean;
  hue_bridge_ip: string;
  hue_key_saved: boolean;
  require_confirm_critical: boolean;
  auto_refresh_sec: number;
  /** Soglia contatore domestico in Watt per alert carico eccessivo (`0` = disabilitata). */
  power_limit_watts?: number;
  /** Tariffa energia elettrica (€/kWh) per stimare la spesa giornaliera. */
  energy_price_eur_kwh?: number;
  /** Soglia temperatura interna chip (°C) per avviso surriscaldamento dispositivo. */
  device_temp_warn_c?: number;
}

export interface SmartHomeConfigPatch {
  enabled?: boolean;
  ha_url?: string;
  ha_token?: string;
  hue_bridge_ip?: string;
  hue_api_key?: string;
  require_confirm_critical?: boolean;
  auto_refresh_sec?: number;
  power_limit_watts?: number;
  energy_price_eur_kwh?: number;
  device_temp_warn_c?: number;
}

export interface SmartHomeEnergyPoint {
  date: string;
  wh: number;
  peak_watts: number;
}

export interface SmartHomeDeviceEnergy {
  device_id: string;
  name: string;
  wh_today: number;
  current_watts: number;
}

export interface SmartHomeEnergyAlert {
  id: string;
  level: "warning" | "critical" | string;
  message: string;
  triggered_at: string;
}

export interface SmartHomeEnergySummary {
  current_total_watts: number;
  today_kwh: number;
  week_kwh: number;
  estimated_today_eur: number;
  power_limit_watts: number;
  energy_price_eur_kwh: number;
  device_temp_warn_c: number;
  daily: SmartHomeEnergyPoint[];
  top_devices: SmartHomeDeviceEnergy[];
  active_alerts: SmartHomeEnergyAlert[];
  arera_band?: "F1" | "F2" | "F3" | string;
  arera_label?: string;
  arera_tip?: string;
}

/** Stato aggregato della domotica (configurazione, dispositivi, scene e stato HA). */
export interface SmartHomeState {
  config: SmartHomeConfig;
  devices: SmartHomeDevice[];
  scenes: SmartHomeScene[];
  rooms: string[];
  ha_connected: boolean;
  ha_error: string | null;
  last_sync: string | null;
  energy?: SmartHomeEnergySummary;
}

/** Voce persistita di abbinamento Matter Multi-Admin (Fase 41, codice sempre mascherato). */
export interface MatterCommissionEntry {
  id: string;
  label: string;
  room: string;
  code_kind: "manual_11" | "manual_21" | "qr_mt" | string;
  code_masked: string;
  discriminator_hint?: number | null;
  vendor_id?: number | null;
  product_id?: number | null;
  status: "ready" | "commissioned_android" | "queued_desktop" | string;
  created_at: string;
}

/** Avvio flusso OAuth 2.0 PKCE S256 OpenRouter (Fase 42, zero Client Secret). */
export interface OpenRouterAuthStart {
  auth_url: string;
  callback_url: string;
}

/** Stato mascherato della connessione OpenRouter salvata nel Vault locale. */
export interface OpenRouterStatus {
  connected: boolean;
  key_masked: string;
}

export interface SmartHomeCommandResult {
  ok: boolean;
  message: string;
  device?: SmartHomeDevice | null;
  executed_steps: number;
}

// ============================================================================
// 11. Tipi Produttività, Visione Webcam/Schermo, Clipboard & Snippet (Fase 11)
// ============================================================================

/** Modalità di analisi visiva supportate per webcam, upload immagini o screenshot. */
export type VisionAnalysisMode = "general" | "ocr" | "error_debug" | "table_extract" | "custom";

export interface ImageAnalysisResult {
  ok: boolean;
  mode: string;
  mime_type: string;
  analysis: string;
  saved_as_note: boolean;
  note_id?: number | null;
  screenshot_preview?: string | null;
  message: string;
}

export interface ClipboardTextResult {
  ok: boolean;
  supported: boolean;
  text: string;
  chars: number;
  message: string;
}

export type ClipboardActionKind =
  | "summarize"
  | "translate_it"
  | "translate_en"
  | "fix_grammar"
  | "extract_actions"
  | "explain_code"
  | "save_note"
  | "custom";

export interface ClipboardProcessResult {
  ok: boolean;
  action: string;
  source_chars: number;
  output: string;
  saved_note_id?: number | null;
  message: string;
}

export interface SnippetTemplate {
  id: string;
  title: string;
  category: string;
  trigger: string;
  body: string;
  is_builtin: boolean;
  updated_at: string;
}

export interface SnippetGenerateResult {
  ok: boolean;
  template_id: string;
  template_title: string;
  rendered: string;
  used_ai: boolean;
  message: string;
}

// ============================================================================
// 12. Tipi Routine Contestuali, Modalità Focus & Notifiche Intelligenti (Fase 12)
// ============================================================================

export type RoutineTriggerKind = "manual" | "schedule" | "geofence" | "event";

export interface RoutineTrigger {
  kind: RoutineTriggerKind | string;
  time_hhmm?: string | null;
  days_of_week: number[];
  geo_label?: string | null;
  geo_lat?: number | null;
  geo_lon?: number | null;
  geo_radius_m?: number | null;
  event_kind?: string | null;
  weather_condition?: string | null;
  voice_phrase?: string | null;
  require_all_conditions?: boolean;
  /** Condizione domotica opzionale (Fase 38): power_gt | temp_amb_gt | temp_amb_lt | temp_disp_gt | cycle_done. */
  smarthome_metric?: string | null;
  /** Soglia numerica (W o °C) associata a `smarthome_metric`. */
  smarthome_threshold?: number | null;
  /** ID dispositivo opzionale cui applicare il trigger domotico. */
  smarthome_device_id?: string | null;
}

export type RoutineActionKind =
  | "launch_app"
  | "set_focus"
  | "set_notif_mode"
  | "smarthome_scene"
  | "chat_prompt"
  | "set_brightness";

export interface RoutineAction {
  kind: RoutineActionKind | string;
  target: string;
  value?: string | null;
}

/** Regola di automazione contestuale (trigger + sequenza di azioni). */
export interface RoutineRule {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  trigger: RoutineTrigger;
  actions: RoutineAction[];
  last_triggered_at?: string | null;
  run_count: number;
  is_builtin: boolean;
}

export interface RoutineRunResult {
  ok: boolean;
  routine_id: string;
  routine_name: string;
  executed_steps: string[];
  pending_prompts: string[];
  delegated_apps: string[];
  message: string;
}

export interface FocusSessionState {
  active: boolean;
  mode: string;
  label: string;
  started_at?: string | null;
  ends_at?: string | null;
  duration_minutes: number;
  remaining_seconds: number;
  silence_notifications: boolean;
}

export interface DailyFocusStat {
  date: string;
  day_label: string;
  minutes: number;
  sessions: number;
}

export interface WeeklyHabitsReport {
  week_start: string;
  week_end: string;
  total_focus_minutes: number;
  sessions_completed: number;
  sessions_total: number;
  active_days: number;
  current_streak_days: number;
  best_hour?: number | null;
  daily_minutes: DailyFocusStat[];
  top_topics: string[];
  summary_text: string;
}

export type NotificationFilterMode = "all" | "urgent_only" | "focus_shield";

export interface NotificationFilterConfig {
  mode: NotificationFilterMode | string;
  auto_shield_in_focus: boolean;
  urgent_keywords: string[];
  muted_sources: string[];
  digest_enabled: boolean;
}

export interface NotificationDigestGroup {
  source: string;
  count: number;
  latest_ora: string;
  latest_message: string;
  level: string;
}

export interface NotificationDigestSummary {
  effective_mode: string;
  shield_active: boolean;
  urgent_count: number;
  filtered_count: number;
  urgent_items: NotificaSistema[];
  digest_groups: NotificationDigestGroup[];
}

/** Snapshot completo della sezione Routine, sessione Focus, report settimanale e filtro notifiche. */
export interface RoutinesFocusOverview {
  routines: RoutineRule[];
  focus: FocusSessionState;
  weekly_report: WeeklyHabitsReport;
  notif_filter: NotificationFilterConfig;
  notif_digest: NotificationDigestSummary;
}

// ============================================================================
// 13. Tipi Memoria Semantica, Riunioni & Messaggistica Istantanea (Fase 13)
// ============================================================================

export type SemanticSourceKind = "note" | "chat" | "local_file" | "email" | "meeting";

export interface SemanticMemoryHit {
  source_kind: SemanticSourceKind | string;
  id: string;
  title: string;
  snippet: string;
  date: string;
  score: number;
  origin_detail: string;
}

/** Risultato della ricerca semantica trasversale (note, chat, file, email, riunioni). */
export interface SemanticQueryResult {
  ok: boolean;
  query: string;
  hits: SemanticMemoryHit[];
  sources_scanned: string[];
  synthesized_answer: string;
  used_ai: boolean;
  message: string;
}

export interface MeetingActionItem {
  id: string;
  text: string;
  owner: string;
  due_hint: string;
  exported_to_task: boolean;
  saved_as_note: boolean;
}

export interface MeetingRecord {
  id: string;
  title: string;
  created_at: string;
  duration_sec: number;
  transcript: string;
  summary: string;
  decisions: string[];
  action_items: MeetingActionItem[];
}

export interface MeetingExportResult {
  ok: boolean;
  meeting_id: string;
  action_id: string;
  target: string;
  message: string;
}

export interface MessagingConfig {
  telegram_enabled: boolean;
  telegram_token_saved: boolean;
  telegram_default_chat_id: string;
  whatsapp_default_country_code: string;
  require_confirm_send: boolean;
}

export interface MessagingConfigPatch {
  telegram_enabled?: boolean;
  telegram_bot_token?: string;
  telegram_default_chat_id?: string;
  whatsapp_default_country_code?: string;
  require_confirm_send?: boolean;
}

export interface MessagingContact {
  id: string;
  name: string;
  channel: "telegram" | "whatsapp" | string;
  handle: string;
  notes: string;
}

export interface IncomingMessageItem {
  id: string;
  channel: string;
  sender_name: string;
  chat_id: string;
  text: string;
  timestamp: string;
  reply_draft?: string | null;
}

export interface MessagingState {
  config: MessagingConfig;
  contacts: MessagingContact[];
  inbox: IncomingMessageItem[];
  last_sync?: string | null;
  status_message: string;
}

export interface SendMessageResult {
  ok: boolean;
  requires_confirmation: boolean;
  channel: string;
  recipient: string;
  preview_text: string;
  external_url?: string | null;
  message: string;
}

// ============================================================================
// 14. Tipi Manutenzione PC, Rete/VPN, Script/Git & Automazione Browser (Fase 14)
// ============================================================================

export interface LargeFileItem {
  path: string;
  name: string;
  size_mb: number;
  modified_at: string;
}

export interface DuplicateFileGroup {
  hash_short: string;
  size_mb: number;
  reclaimable_mb: number;
  files: string[];
}

/** Report della scansione di manutenzione PC (file grandi e duplicati). */
export interface PcMaintenanceReport {
  ok: boolean;
  scanned_dirs: string[];
  scanned_files: number;
  large_files: LargeFileItem[];
  duplicate_groups: DuplicateFileGroup[];
  total_reclaimable_mb: number;
  suggestions: string[];
  scanned_at: string;
}

export interface MaintenanceDeleteResult {
  ok: boolean;
  requires_confirmation: boolean;
  path: string;
  freed_mb: number;
  message: string;
}

export interface NetworkMonitorConfig {
  vpn_watch_enabled: boolean;
  cpu_alert_pct: number;
  ram_alert_mb: number;
}

export interface NetworkInterfaceInfo {
  name: string;
  rx_mb: number;
  tx_mb: number;
  is_vpn: boolean;
}

export interface ProcessResourceInfo {
  pid: number;
  name: string;
  cpu_pct: number;
  ram_mb: number;
  high_usage: boolean;
}

export interface NetworkSecuritySnapshot {
  ok: boolean;
  vpn_detected: boolean;
  vpn_interfaces: string[];
  vpn_disconnected_alert: boolean;
  interfaces: NetworkInterfaceInfo[];
  top_processes: ProcessResourceInfo[];
  alerts: string[];
  config: NetworkMonitorConfig;
  checked_at: string;
}

export interface DevWatchTarget {
  id: string;
  name: string;
  kind: "git_repo" | "script" | string;
  path: string;
  last_status: string;
  last_checked_at?: string | null;
}

export interface DevWatchCheckResult {
  id: string;
  name: string;
  kind: string;
  path: string;
  ok: boolean;
  branch?: string | null;
  dirty_files: number;
  last_commit?: string | null;
  output: string;
  checked_at: string;
}

export interface WebPageWatch {
  id: string;
  name: string;
  url: string;
  last_hash: string;
  last_excerpt: string;
  last_checked_at?: string | null;
  changed: boolean;
  last_error?: string | null;
}

export interface FormFieldEntry {
  key: string;
  value: string;
}

export interface FormAutofillProfile {
  id: string;
  name: string;
  url_hint: string;
  fields: FormFieldEntry[];
  updated_at: string;
}

export interface AutomationOverview {
  dev_targets: DevWatchTarget[];
  web_watches: WebPageWatch[];
  form_profiles: FormAutofillProfile[];
}

/** Stato operativo del Web Bridge HTTP/SSE integrato (`axum`) per accesso Web/LAN. */
export interface WebBridgeStatus {
  supported: boolean;
  running: boolean;
  enabled: boolean;
  lan_enabled: boolean;
  port: number;
  bind_addr: string;
  local_url: string;
  lan_urls: string[];
  access_token: string;
  last_error?: string | null;
}

// ============================================================================
// 15. Tipi AI Locale Offline-First & RAG Documenti Locali (Fase 15)
// ============================================================================

/** Esito della probe verso un server AI locale (Ollama / OpenAI-compatible). */
export interface LocalAiProbeResult {
  ok: boolean;
  endpoint: string;
  backend_kind: string;
  models: ModelloAi[];
  embedding_models: string[];
  message: string;
}

export interface MeshLocalAiNode {
  peer_id: string;
  peer_name: string;
  endpoint_url: string;
  ok: boolean;
  models: ModelloAi[];
  embedding_models: string[];
  message: string;
}

export interface OnDeviceSlmCatalogItem {
  id: string;
  name: string;
  size_mb: number;
  min_ram_gb: number;
  file_name: string;
  download_url: string;
  description: string;
  downloaded: boolean;
  local_path?: string | null;
}

export interface OnDeviceSlmStatus {
  supported: boolean;
  embedded_feature_enabled: boolean;
  backend: string;
  device_ram_gb: number;
  eligible_for_slm: boolean;
  active_model_id?: string | null;
  model_ready: boolean;
  model_path?: string | null;
  status_message: string;
  catalog: OnDeviceSlmCatalogItem[];
}

/** Guida hardware-aware per scegliere e installare Ollama, nodi Mesh o modelli SLM locali. */
export interface LocalAiGuide {
  platform: string;
  is_desktop: boolean;
  ram_total_gb: number;
  ram_tier_label: string;
  recommended_model: string;
  recommended_label: string;
  recommended_embed_model: string;
  recommendation_notes: string;
  ollama_binary_installed: boolean;
  ollama_binary_path?: string | null;
  install_script_path?: string | null;
  server_running: boolean;
  endpoint: string;
  backend_kind: string;
  installed_models: ModelloAi[];
  installed_embedding_models: string[];
  mesh_nodes: MeshLocalAiNode[];
  slm_status: OnDeviceSlmStatus;
}

export interface LocalAiActionResult {
  ok: boolean;
  action: string;
  message: string;
  model?: string | null;
}

export interface RagDocumentInfo {
  path: string;
  name: string;
  ext: string;
  size_bytes: number;
  chunk_count: number;
  page_count: number;
  indexed_at: string;
}

export interface RagChunkHit {
  doc_path: string;
  doc_name: string;
  page_label: string;
  chunk_index: number;
  score: number;
  match_kind: string;
  snippet: string;
  content: string;
}

/** Stato dell'indice RAG locale sui documenti nelle cartelle autorizzate. */
export interface RagIndexStatus {
  total_docs: number;
  total_chunks: number;
  total_vectors: number;
  allowed_dirs: string[];
  auto_inject: boolean;
  embedding_model?: string | null;
  docs: RagDocumentInfo[];
}

export interface RagIndexResult {
  ok: boolean;
  indexed_docs: number;
  skipped_docs: number;
  removed_docs: number;
  total_chunks: number;
  used_embeddings: boolean;
  embedding_model?: string | null;
  message: string;
}

export interface RagSearchResult {
  ok: boolean;
  query: string;
  hits: RagChunkHit[];
  total_indexed_docs: number;
  used_vectors: boolean;
  message: string;
}

// ============================================================================
// 16. Tipi Motore Agentico Multi-Step & Client MCP (Fase 16)
// ============================================================================

/** Specifica di un tool scoperto dinamicamente da un server MCP esterno. */
export interface McpToolSpec {
  server_id: string;
  server_name: string;
  name: string;
  description: string;
  input_schema: Record<string, unknown>;
  is_write_hint: boolean;
}

export interface McpServerConfig {
  id: string;
  name: string;
  transport: "http_sse" | "stdio" | string;
  endpoint: string;
  command: string;
  args: string[];
  enabled: boolean;
  permission_mode: "read_only" | "ask_write" | "trusted" | string;
  has_token: boolean;
  discovered_tools: McpToolSpec[];
  last_sync?: string | null;
  last_error?: string | null;
}

export interface McpServerInput {
  id?: string | null;
  name: string;
  transport: string;
  endpoint: string;
  command: string;
  args: string[];
  bearer_token?: string | null;
  enabled: boolean;
  permission_mode: string;
}

export interface McpToolCallResult {
  ok: boolean;
  server_id: string;
  tool_name: string;
  requires_confirmation: boolean;
  content: string;
  error?: string | null;
}

/** Singolo step tracciato dal motore agentico multi-step (`Pianifica` / `Esegui` / `Verifica`). */
export interface AgentPlanStep {
  step_index: number;
  phase: "Pianifica" | "Esegui" | "Verifica" | string;
  action_tag: string;
  description: string;
  status: "completed" | "awaiting_approval" | "error" | string;
  result_excerpt: string;
}

// ============================================================================
// 17. Tipi Standard Aperti: CalDAV/CardDAV, IMAP/SMTP, RSS/iCal (Fase 18)
// ============================================================================

/** Configurazione di un account basato su protocolli aperti (senza password in chiaro). */
export interface OpenAccountConfig {
  id: string;
  name: string;
  kind: "caldav_ics" | "carddav" | "rss_atom" | "imap_smtp" | string;
  endpoint: string;
  smtp_endpoint: string;
  username: string;
  enabled: boolean;
  has_password: boolean;
  last_sync?: string | null;
  last_error?: string | null;
}

export interface OpenAccountInput {
  id?: string | null;
  name: string;
  kind: string;
  endpoint: string;
  smtp_endpoint: string;
  username: string;
  password?: string | null;
  enabled: boolean;
}

export interface OpenCalendarEvent {
  account_name: string;
  uid: string;
  summary: string;
  start: string;
  end: string;
  location: string;
}

export interface OpenContactEntry {
  account_name: string;
  full_name: string;
  email: string;
  phone: string;
  org: string;
}

export interface OpenFeedItem {
  account_name: string;
  title: string;
  link: string;
  published: string;
  summary: string;
}

export interface OpenEmailItem {
  account_name: string;
  uid: string;
  from: string;
  subject: string;
  date: string;
  unseen: boolean;
}

export interface OpenStandardsOverview {
  accounts: OpenAccountConfig[];
  events: OpenCalendarEvent[];
  contacts: OpenContactEntry[];
  feed_items: OpenFeedItem[];
  emails: OpenEmailItem[];
  status_message: string;
}

export interface OpenSmtpSendResult {
  ok: boolean;
  requires_confirmation: boolean;
  message: string;
}

// ============================================================================
// 18. Tipi Domotica Real-Time: WebSocket HA, MQTT & Auto-Discovery mDNS (Fase 18)
// ============================================================================

/** Parametri del broker MQTT locale (`has_password` indica solo la presenza del segreto nel Vault). */
export interface MqttConfig {
  enabled: boolean;
  broker_host: string;
  broker_port: number;
  username: string;
  has_password: boolean;
  topic_prefix: string;
  default_topic: string;
}

export interface MqttConfigInput {
  enabled: boolean;
  broker_host: string;
  broker_port: number;
  username: string;
  password?: string | null;
  topic_prefix: string;
  default_topic: string;
}

export interface MqttPublishResult {
  ok: boolean;
  topic: string;
  message: string;
}

export interface DiscoveredLanDevice {
  ip: string;
  name: string;
  protocol: string;
  endpoint_url: string;
  detail: string;
}

export interface LanDiscoveryResult {
  ok: boolean;
  devices: DiscoveredLanDevice[];
  mdns_packets: number;
  message: string;
}

export interface HaRealtimeSyncResult {
  ok: boolean;
  transport_used: string;
  devices_count: number;
  message: string;
}

// ============================================================================
// 18b. Tipi Connettori & Integrazioni Domotica ("Skill" Cloud/OAuth/LAN, Fase 30)
// ============================================================================

/** Definizione dichiarativa di un campo nel modulo credenziali di un connettore domotico. */
export interface SmartHomeConnectorField {
  key: string;
  label: string;
  placeholder: string;
  kind: "text" | "password" | "url" | "select" | string;
  required: boolean;
  secret: boolean;
  help: string;
  options: string[];
  /** Valore corrente per campi non segreti (i segreti arrivano sempre vuoti). */
  value: string;
  /** `true` quando il segreto risulta già cifrato nel Vault locale. */
  saved: boolean;
}

/** Scheda pubblica di un connettore nel catalogo "Skill Domotica" di ATLAS. */
export interface SmartHomeConnectorInfo {
  id: string;
  name: string;
  vendor: string;
  badge: string;
  badge_kind:
    | "official_cloud"
    | "official_oauth"
    | "lan_local"
    | "trial_cloud"
    | "byo_token"
    | "community_optin"
    | string;
  description: string;
  docs_url: string;
  setup_steps: string[];
  free_note: string;
  rate_limit_ms: number;
  fields: SmartHomeConnectorField[];
  enabled: boolean;
  configured: boolean;
  status: "disconnected" | "ready" | "connected" | "error" | string;
  last_sync: string | null;
  last_message: string;
  device_count: number;
  live_implemented: boolean;
}

/** Payload inviato al backend per salvare credenziali/stato di un connettore. */
export interface SmartHomeConnectorConfigInput {
  connector_id: string;
  enabled: boolean;
  values: Record<string, string>;
}

/** Esito di sincronizzazione su un singolo connettore domotico. */
export interface SmartHomeConnectorSyncResult {
  ok: boolean;
  connector_id: string;
  message: string;
  imported_count: number;
  updated_count: number;
  devices: SmartHomeDevice[];
  synced_at: string;
}

// ============================================================================
// 19. Tipi ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19)
// ============================================================================

/** Configurazione di un dispositivo peer ATLAS abbinato sulla rete locale LAN. */
export interface MeshPeerConfig {
  id: string;
  name: string;
  endpoint_url: string;
  has_pin: boolean;
  last_sync?: string | null;
  last_status?: string | null;
}

export interface MeshPeerInput {
  id?: string | null;
  name: string;
  endpoint_url: string;
  pairing_pin?: string | null;
}

export interface MeshPairingInfo {
  pairing_pin: string;
  qr_payload: string;
  device_name: string;
  peers: MeshPeerConfig[];
  last_sync_message: string;
}

export interface MeshLanDiscoveryCandidate {
  name: string;
  kind: "atlas_mesh" | "ollama_lan" | string;
  endpoint_url: string;
  ip: string;
  port: number;
  detail: string;
}

export interface MeshSyncResult {
  ok: boolean;
  peer_id: string;
  peer_name: string;
  imported_facts: number;
  imported_chats: number;
  message: string;
}

export interface UserPluginField {
  key: string;
  label: string;
  placeholder: string;
  default_value: string;
}

export interface UserPluginAction {
  label: string;
  kind: "prompt" | "url" | string;
  template: string;
}

/** Manifest JSON di un plugin personalizzato creato dall'utente e salvato localmente. */
export interface UserPluginManifest {
  id: string;
  title: string;
  description: string;
  icon_emoji: string;
  version: string;
  fields: UserPluginField[];
  actions: UserPluginAction[];
  source_file: string;
}

// ============================================================================
// 20. Tipi Voce Locale 100% Offline (Whisper STT / Piper & Kokoro TTS — Fase 24)
// ============================================================================

/** Configurazione della pipeline vocale interamente locale (Whisper STT, Kokoro/Piper TTS). */
export interface LocalVoiceConfig {
  whisper_enabled: boolean;
  whisper_endpoint: string;
  whisper_model: string;
  local_tts_enabled: boolean;
  local_tts_engine: "auto" | "kokoro" | "piper" | "off" | string;
  piper_model_path: string;
  kokoro_endpoint: string;
  /** Voce Kokoro esplicita (`auto` | `if_sara` | `im_nicola` | `af_heart` | `am_adam`). */
  kokoro_voice?: string;
  /** Velocità di lettura Kokoro (`0.5`–`2.0`, default `1.0`). */
  kokoro_speed?: number;
}

/** Singolo modello vocale gratuito allowlisted scaricabile in 1 clic da Hugging Face (v9.1.0). */
export interface LocalVoiceCatalogItem {
  id: string;
  engine: "whisper" | "piper" | string;
  label: string;
  size_mb: number;
  filename: string;
  description: string;
  downloaded: boolean;
}

export interface LocalVoiceStatus {
  config: LocalVoiceConfig;
  whisper_binary?: string;
  whisper_server_online: boolean;
  whisper_models: string[];
  piper_binary?: string;
  piper_models: string[];
  kokoro_online: boolean;
  active_tts_engine: "kokoro" | "piper" | "none" | string;
  stt_ready: boolean;
  tts_ready: boolean;
  /** Percorso reale della cartella modelli (`<data_dir>/voice_models`). */
  voice_models_dir?: string;
  /** Percorso reale della cartella binari locali (`<data_dir>/voice_bin`). */
  voice_bin_dir?: string;
  /** Catalogo modelli gratuiti `whisper.cpp` e `Piper` italiano scaricabili in 1 clic. */
  model_catalog?: LocalVoiceCatalogItem[];
  notes: string[];
}

export interface LocalSttResult {
  ok: boolean;
  text: string;
  engine: string;
  language: string;
  elapsed_ms: number;
  error?: string;
}
