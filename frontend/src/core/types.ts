/**
 * ATLAS HUD Frontend - Tipi e Interfacce di Dominio
 *
 * Definisce i modelli dati condivisi tra trasporto backend/Tauri,
 * store applicativo, plugin modulari e componenti React 19.
 */

// ============================================================================
// 1. Tipi Conversazione, Memoria & AI
// ============================================================================

export type AiExecutionStage =
  | "cloud"
  | "localhost"
  | "ollama_mesh"
  | "slm_on_device"
  | "offline_deterministic";

export interface FonteWeb {
  title: string;
  url: string;
}

export interface MessaggioChat {
  id?: string;
  role: "user" | "model";
  text: string;
  time: string;
  fonti?: FonteWeb[];
  isSystem?: boolean;
  pending_action?: PendingAction | null;
  pending_action_status?: "pending" | "executing" | "confirmed" | "cancelled" | "error";
  pending_action_result?: string;
  agent_steps?: AgentPlanStep[];
  ai_stage?: AiExecutionStage | string;
  ai_provider_label?: string;
}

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

export interface FattoMemoria {
  id: number;
  data: string;
  testo: string;
}

export interface MemoriaPayload {
  fatti: FattoMemoria[];
  conversazione: MessaggioChat[];
  chat_salvate?: ChatSalvataMeta[];
  chat_attiva_id?: string | null;
  session_id?: string;
  session_updated_at?: string;
}

export interface ModelloAi {
  uid: string;
  provider: string;
  provider_label: string;
  id: string;
  label: string;
}

export interface ProviderStato {
  configured: boolean;
  source?: string;
  count: number;
  error: string | null;
}

export interface CatalogoModelliAi {
  models: ModelloAi[];
  providers_status?: Record<string, ProviderStato>;
  source: string;
  has_api_key: boolean;
  ai_online: boolean;
}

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

export interface MeteoSetting {
  modo: "auto" | "manuale";
  citta: string;
  lat: number | null;
  lon: number | null;
  nome: string;
}

export interface WeatherForecastDay {
  date: string;
  min_c: number | string;
  max_c: number | string;
  desc: string;
  weather_code: string;
  rain_chance: number;
  wind_kmph: number | string;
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

export type ApiKeyFieldId = "gemini_api_key" | "groq_api_key" | "openai_api_key" | "anthropic_api_key";
export type KeyValidationState = "empty" | "valid" | "invalid";
export type OrbState = "idle" | "active" | "thinking";

// ============================================================================
// 4. Tipi Storage SQLite, Ricerca FTS5 & Backup Cifrato
// ============================================================================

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

export type CloudProviderId = "google" | "microsoft";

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
  temperature?: number | null;
  target_temperature?: number | null;
  power_watts?: number | null;
  endpoint_url?: string | null;
  entity_id?: string | null;
  webhook_on_url?: string | null;
  webhook_off_url?: string | null;
  unit?: string | null;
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
}

export interface SmartHomeConfigPatch {
  enabled?: boolean;
  ha_url?: string;
  ha_token?: string;
  hue_bridge_ip?: string;
  hue_api_key?: string;
  require_confirm_critical?: boolean;
  auto_refresh_sec?: number;
}

export interface SmartHomeState {
  config: SmartHomeConfig;
  devices: SmartHomeDevice[];
  scenes: SmartHomeScene[];
  rooms: string[];
  ha_connected: boolean;
  ha_error: string | null;
  last_sync: string | null;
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
// 10. Tipi AI Locale Offline-First & RAG Documenti Locali (Fase 15)
// ============================================================================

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
// 11. Tipi Motore Agentico Multi-Step & Client MCP (Fase 16)
// ============================================================================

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

export interface AgentPlanStep {
  step_index: number;
  phase: "Pianifica" | "Esegui" | "Verifica" | string;
  action_tag: string;
  description: string;
  status: "completed" | "awaiting_approval" | "error" | string;
  result_excerpt: string;
}

// ============================================================================
// 12. Tipi Standard Aperti: CalDAV/CardDAV, IMAP/SMTP, RSS/iCal (Fase 18)
// ============================================================================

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
// 13. Tipi Domotica Real-Time: WebSocket HA, MQTT & Auto-Discovery mDNS (Fase 18)
// ============================================================================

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
// 14. Tipi ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19)
// ============================================================================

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
// 11. Tipi Voce Locale 100% Offline (Whisper STT / Piper & Kokoro TTS — Fase 24)
// ============================================================================

export interface LocalVoiceConfig {
  whisper_enabled: boolean;
  whisper_endpoint: string;
  whisper_model: string;
  local_tts_enabled: boolean;
  local_tts_engine: "auto" | "kokoro" | "piper" | "off" | string;
  piper_model_path: string;
  kokoro_endpoint: string;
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
