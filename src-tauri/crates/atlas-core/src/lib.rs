//! ATLAS Core - Facciata Unificata Backend Condiviso
//!
//! Espone la struct thread-safe `AtlasCore` condivisa da Tauri 2 (Desktop/Android/Fire TV)
//! e predisposta per i futuri binding nativi (Android Auto UniFFI e Amazon Vega OS FFI).

pub mod ai;
pub mod cloud_sync;
pub mod device_control;
pub mod models;
pub mod notifications;
pub mod proactive;
pub mod smarthome;
pub mod storage;
pub mod system;
pub mod types;
pub mod vault;
pub mod weather;
pub mod workspace;

use crate::ai::AiService;
use crate::cloud_sync::CloudSyncService;
use crate::device_control::DeviceControlService;
use crate::models::ModelliService;
use crate::notifications::RegistroNotifiche;
use crate::proactive::ProactiveService;
use crate::smarthome::SmartHomeService;
use crate::storage::{
    chiave_valida, normalize_voice_id, ottieni_voci_disponibili, valida_nodo_meteo, MemoriaStore,
};
use crate::system::SistemaService;
use crate::types::{
    AtlasResult, AutoSyncResponse, BackupExportResponse, BackupImportResponse, CarCardItem,
    CarCardsPayload, CatalogoModelliAi, CloudDocumentReadResult, CloudDocumentSearchResult,
    CloudSyncActionResponse, CloudSyncStatus, ContinuityState,
    DeleteChatResponse, DeviceContextOverride, DeviceControlResult, DeviceControlState,
    DeviceProfile, FattoMemoria, GoogleAuthStartResponse, HandoffActionResponse,
    ImpostazioniComplete, ImpostazioniRisolte, LaunchAppResponse, LocalFileReadResult,
    LocalFileSearchResult, MemoriaPayload, MemorySearchResult, NewChatResponse, NotifichePayload,
    OpenSavedChatResponse, PendingAction, ProactiveEvaluateResponse, ProactivePreferences,
    ProactiveState, ProvidersFlag, QuickAskResponse, SavedChatsResponse, ScreenshotResult,
    SelectVoiceResponse, SmartHomeCommandResult, SmartHomeConfig, SmartHomeConfigPatch,
    SmartHomeDevice, SmartHomeScene, SmartHomeState, StorageStatus, StreamEvent, SystemStats,
    VoicesPayload, WeatherData, WeatherSuggestion, WorkspaceActionResult, WorkspaceOverview,
    DEFAULT_GEMINI_MODEL,
};
use crate::weather::MeteoService;
use crate::workspace::WorkspaceService;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

// ============================================================================
// 1. Facciata Principale AtlasCore
// ============================================================================

pub struct AtlasCore {
    store: Arc<MemoriaStore>,
    notifiche: Arc<RegistroNotifiche>,
    modelli: ModelliService,
    meteo: MeteoService,
    sistema: SistemaService,
    device_control: DeviceControlService,
    ai: AiService,
    cloud_sync: CloudSyncService,
    workspace: WorkspaceService,
    proactive: ProactiveService,
    smarthome: SmartHomeService,
}

impl AtlasCore {
    /** Inizializza l'istanza condivisa di ATLAS salvando i dati utente in `data_dir`. */
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        let client = reqwest::Client::builder()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            store: Arc::new(MemoriaStore::new(data_dir)),
            notifiche: Arc::new(RegistroNotifiche::new()),
            modelli: ModelliService::new(client.clone()),
            meteo: MeteoService::new(client.clone()),
            sistema: SistemaService::new(),
            device_control: DeviceControlService::new(),
            ai: AiService::new(client.clone()),
            cloud_sync: CloudSyncService::new(client.clone()),
            smarthome: SmartHomeService::new(client.clone()),
            workspace: WorkspaceService::new(client),
            proactive: ProactiveService::new(),
        }
    }

    /** Restituisce tutte le impostazioni salvate arricchite dallo stato risolto dei provider. */
    pub async fn get_settings(&self, force_refresh: bool) -> ImpostazioniComplete {
        let imp = self.store.impostazioni();
        let meteo_valido = valida_nodo_meteo(&imp.meteo).is_some();
        let catalog = self.sync_models(force_refresh).await;
        let (active_provider, active_model) = self
            .modelli
            .modello_attivo(&self.store, &self.notifiche, Some(&catalog.models))
            .await;

        let nome_utente = imp.nome_utente.trim().to_string();
        let has_gemini = chiave_valida(&imp.gemini_api_key);
        let has_groq = chiave_valida(&imp.groq_api_key);
        let has_openai = chiave_valida(&imp.openai_api_key);
        let has_anthropic = chiave_valida(&imp.anthropic_api_key);
        let has_api_key = has_gemini || has_groq || has_openai || has_anthropic;

        let ai_uid = if !catalog.models.is_empty() {
            format!("{active_provider}::{active_model}")
        } else {
            String::new()
        };
        let gemini_model = if active_provider == "gemini" {
            active_model.clone()
        } else {
            DEFAULT_GEMINI_MODEL.to_string()
        };
        let ai_online = catalog.ai_online;

        ImpostazioniComplete {
            base: imp,
            resolved: ImpostazioniRisolte {
                nome_utente: nome_utente.clone(),
                nome_sistema: String::new(),
                nome_richiesto: nome_utente.is_empty(),
                ai_provider: active_provider,
                ai_model: active_model,
                ai_uid,
                gemini_model,
                citta_default: self.store.citta_default(),
                meteo_valido,
                has_api_key,
                ai_online,
                models_catalog: catalog,
                providers: ProvidersFlag {
                    gemini: has_gemini,
                    groq: has_groq,
                    openai: has_openai,
                    anthropic: has_anthropic,
                },
            },
        }
    }

    /** Aggiorna le impostazioni persistenti e forza la risincronizzazione se cambiano le chiavi. */
    pub async fn save_settings(&self, patch: Value) -> ImpostazioniComplete {
        let (_, keys_changed) = self.store.aggiorna_impostazioni(&patch);
        if keys_changed {
            self.modelli.reset_cache().await;
            self.notifiche.reset_stato_ai();
        }
        self.get_settings(keys_changed).await
    }

    /** Sincronizza l'elenco modelli reali da tutti i provider configurati. */
    pub async fn sync_models(&self, force_refresh: bool) -> CatalogoModelliAi {
        self.modelli
            .sync_all(&self.store, &self.notifiche, force_refresh)
            .await
    }

    /** Elabora un messaggio utente in streaming SSE emettendo chunk e stato finale. */
    pub async fn stream_chat(
        &self,
        message: &str,
        weather_context: Option<WeatherData>,
        emit: impl FnMut(StreamEvent) + Send,
    ) {
        self.proactive.record_interaction(&self.store, message);
        self.ai
            .ragiona_e_rispondi_stream(
                &self.store,
                &self.modelli,
                &self.sistema,
                &self.device_control,
                &self.meteo,
                &self.cloud_sync,
                &self.workspace,
                &self.smarthome,
                &self.notifiche,
                message,
                weather_context,
                emit,
            )
            .await;
    }

    pub fn clear_chat(&self) {
        self.store.cancella_conversazione();
    }

    pub fn truncate_chat(&self, keep_count: usize) {
        self.store.tronca_conversazione(keep_count);
    }

    pub fn fork_chat(&self, keep_count: usize) {
        self.store.biforca_chat(keep_count);
    }

    pub fn get_saved_chats(&self) -> SavedChatsResponse {
        self.store.ottieni_chat_salvate()
    }

    pub fn new_chat(&self) -> NewChatResponse {
        self.store.nuova_chat()
    }

    pub fn open_saved_chat(&self, chat_id: &str) -> OpenSavedChatResponse {
        self.store.apri_chat_salvata(chat_id)
    }

    pub fn delete_saved_chat(&self, chat_id: &str) -> DeleteChatResponse {
        DeleteChatResponse {
            eliminata: self.store.elimina_chat_salvata(chat_id),
        }
    }

    /** Salva o aggiorna la chat attiva corrente in SQLite evitando duplicati. */
    pub fn save_current_chat(&self) -> bool {
        self.store.salva_chat_attiva()
    }

    pub fn get_memory(&self) -> MemoriaPayload {
        self.store.get_memory_payload()
    }

    pub fn add_memory(&self, testo: &str) -> FattoMemoria {
        self.store.aggiungi_fatto(testo)
    }

    pub fn delete_memory(&self, fatto_id: u64) {
        self.store.elimina_fatto(fatto_id);
    }

    /** Restituisce stato del database SQLite e del Vault cifrato. */
    pub fn get_storage_status(&self) -> StorageStatus {
        self.store.storage_status()
    }

    /** Esegue una ricerca full-text FTS5 su annotazioni e chat salvate. */
    pub fn search_memory(&self, query: &str, limit: usize) -> MemorySearchResult {
        self.store.search_memory(query, limit)
    }

    /** Esporta i dati locali (e le chiavi se protette da passphrase) in formato `.atlasbak`. */
    pub fn export_backup(
        &self,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<BackupExportResponse> {
        self.store.export_backup(passphrase, include_keys)
    }

    /** Ripristina un backup `.atlasbak` aggiornando eventualmente la cache modelli. */
    pub async fn import_backup(
        &self,
        content: &str,
        passphrase: Option<&str>,
        mode: &str,
    ) -> AtlasResult<BackupImportResponse> {
        let res = self.store.import_backup(content, passphrase, mode)?;
        if res.keys_imported > 0 {
            self.modelli.reset_cache().await;
            self.notifiche.reset_stato_ai();
        }
        Ok(res)
    }

    /** Restituisce lo stato della configurazione e sincronizzazione Google Drive. */
    pub fn get_cloud_sync_status(&self) -> CloudSyncStatus {
        self.cloud_sync.get_status(&self.store)
    }

    /** Salva nel Vault il Client ID ed eventuale Client Secret Google OAuth 2.0. */
    pub fn configure_google_oauth(
        &self,
        client_id: &str,
        client_secret: Option<&str>,
    ) -> AtlasResult<CloudSyncStatus> {
        self.cloud_sync
            .configure_oauth(&self.store, client_id, client_secret)
    }

    /** Configura (o ripristina se vuoto) OAuth BYO per Google o Microsoft. */
    pub fn configure_cloud_oauth(
        &self,
        provider: &str,
        client_id: &str,
        client_secret: Option<&str>,
    ) -> AtlasResult<CloudSyncStatus> {
        self.cloud_sync
            .configure_provider_oauth(&self.store, provider, client_id, client_secret)
    }

    /** Avvia il flusso Google OAuth (`"pkce"` desktop o `"device"` per TV/mobile). */
    pub async fn start_google_auth(&self, flow: &str) -> AtlasResult<GoogleAuthStartResponse> {
        self.cloud_sync
            .start_auth(Arc::clone(&self.store), flow)
            .await
    }

    /** Avvia il login OAuth per `provider` (`"google"` | `"microsoft"`) con `flow` (`"pkce"` | `"device"`). */
    pub async fn start_cloud_auth(
        &self,
        provider: &str,
        flow: &str,
    ) -> AtlasResult<GoogleAuthStartResponse> {
        self.cloud_sync
            .start_provider_auth(Arc::clone(&self.store), provider, flow)
            .await
    }

    /** Annulla l'autenticazione OAuth eventualmente in corso. */
    pub fn cancel_google_auth(&self) -> bool {
        self.cloud_sync.cancel_auth()
    }

    /** Disconnette Google Drive rimuovendo refresh token ed email dal Vault. */
    pub fn disconnect_google(&self) -> AtlasResult<CloudSyncStatus> {
        self.cloud_sync.disconnect(&self.store)
    }

    /** Disconnette Google o Microsoft rimuovendo refresh token ed email dal Vault. */
    pub fn disconnect_cloud(&self, provider: &str) -> AtlasResult<CloudSyncStatus> {
        self.cloud_sync.disconnect_provider(&self.store, provider)
    }

    /** Sincronizza snapshot E2EE con Google Drive (`sync`, `push`, `pull`). */
    pub async fn sync_google_drive(
        &self,
        action: &str,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<CloudSyncActionResponse> {
        self.sync_cloud("google", action, passphrase, include_keys)
            .await
    }

    /** Salva o rimuove nel Vault cifrato locale la passphrase E2EE per la sync cloud. */
    pub fn save_cloud_passphrase(
        &self,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<CloudSyncStatus> {
        self.cloud_sync
            .save_sync_passphrase(&self.store, passphrase, include_keys)
    }

    /** Sincronizza snapshot E2EE con Google Drive o Microsoft OneDrive (`sync`, `push`, `pull`). */
    pub async fn sync_cloud(
        &self,
        provider: &str,
        action: &str,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<CloudSyncActionResponse> {
        let profile = self.sistema.ottieni_profilo_dispositivo(false);
        let (res, _) = self
            .cloud_sync
            .sync_provider_with_context(
                &self.store,
                provider,
                action,
                passphrase,
                include_keys,
                &profile.device_kind,
                &profile.device_label,
            )
            .await?;
        if res.keys_imported > 0 {
            self.modelli.reset_cache().await;
            self.notifiche.reset_stato_ai();
        }
        Ok(res)
    }

    /** Restituisce lo stato attuale della continuità cross-device e dell'eventuale handoff pendente. */
    pub fn get_continuity_state(&self) -> ContinuityState {
        let profile = self.sistema.ottieni_profilo_dispositivo(false);
        self.cloud_sync.get_continuity_state(
            &self.store,
            &profile.device_kind,
            &profile.device_label,
        )
    }

    /** Salva le preferenze e lo scheduler di auto-sync E2EE e restituisce lo stato aggiornato. */
    pub fn configure_auto_sync(
        &self,
        enabled: bool,
        provider: Option<&str>,
        interval_minutes: Option<u32>,
        pause_on_low_battery: Option<bool>,
        allow_background: Option<bool>,
        daily_backup_hour: Option<i32>,
    ) -> AtlasResult<ContinuityState> {
        let profile = self.sistema.ottieni_profilo_dispositivo(false);
        self.cloud_sync.configure_auto_sync(
            &self.store,
            enabled,
            provider,
            interval_minutes,
            pause_on_low_battery,
            allow_background,
            daily_backup_hour,
            &profile.device_kind,
            &profile.device_label,
        )
    }

    /** Esegue un ciclo automatico di verifica o push E2EE se abilitato e con passphrase nel Vault. */
    pub async fn run_auto_sync(&self, reason: &str) -> AutoSyncResponse {
        let _ = self.store.salva_chat_attiva();
        let profile = self.sistema.ottieni_profilo_dispositivo(false);
        let stats = self.sistema.ottieni_stato();
        let low_battery = stats
            .battery_percent
            .map(|pct| pct <= 20.0 && stats.battery_plugged == Some(false))
            .unwrap_or(false);
        let res = self
            .cloud_sync
            .run_auto_sync(
                &self.store,
                reason,
                &profile.device_kind,
                &profile.device_label,
                low_battery,
            )
            .await;
        if res.keys_imported > 0 {
            self.modelli.reset_cache().await;
            self.notifiche.reset_stato_ai();
        }
        res
    }

    /** Accetta l'handoff da un altro dispositivo caricando la sessione remota e salvando quella locale. */
    pub fn accept_session_handoff(&self) -> AtlasResult<HandoffActionResponse> {
        let (applied, message, memory) = self.store.accept_pending_handoff()?;
        let continuity = self.get_continuity_state();
        Ok(HandoffActionResponse {
            ok: true,
            applied,
            message,
            memory,
            continuity,
        })
    }

    /** Ignora il banner di handoff corrente e restituisce lo stato aggiornato. */
    pub fn dismiss_session_handoff(&self) -> ContinuityState {
        self.store.dismiss_pending_handoff();
        self.get_continuity_state()
    }

    /** Restituisce la panoramica di Google Calendar, Tasks e Gmail per l'account connesso. */
    pub async fn get_workspace_overview(&self) -> WorkspaceOverview {
        self.workspace
            .get_overview(&self.store, &self.cloud_sync)
            .await
    }

    /** Esegue una scrittura Workspace o un'azione dispositivo locale solo dopo conferma esplicita dell'utente. */
    pub async fn execute_workspace_action(
        &self,
        action: &PendingAction,
    ) -> AtlasResult<WorkspaceActionResult> {
        if action.kind.starts_with("system_") || action.kind.starts_with("file_") {
            return self
                .device_control
                .execute_confirmed_action(&self.store, action);
        }
        if action.kind == "smarthome_command" {
            return self
                .smarthome
                .execute_confirmed_action(&self.store, action)
                .await;
        }
        self.workspace
            .execute_action(&self.store, &self.cloud_sync, action)
            .await
    }

    /** Cerca documenti su Google Drive e Microsoft OneDrive in sola lettura. */
    pub async fn search_cloud_documents(
        &self,
        query: &str,
        provider: Option<&str>,
        limit: usize,
    ) -> CloudDocumentSearchResult {
        self.workspace
            .search_documents(&self.store, &self.cloud_sync, query, provider, limit)
            .await
    }

    /** Legge ed estrae il testo di un documento Google Drive / OneDrive con riassunto AI opzionale. */
    pub async fn read_cloud_document(
        &self,
        provider: &str,
        file_id: &str,
        name: &str,
        mime_type: &str,
        summarize: bool,
    ) -> AtlasResult<CloudDocumentReadResult> {
        let (mut doc, bin_for_ai) = self
            .workspace
            .read_document(&self.store, &self.cloud_sync, provider, file_id, name, mime_type)
            .await?;
        if summarize {
            if let Some((b64, mime)) = bin_for_ai {
                match self
                    .ai
                    .analizza_immagine(
                        &self.store,
                        &self.modelli,
                        &self.notifiche,
                        &b64,
                        &mime,
                        &format!(
                            "Riassumi in italiano in 4-7 punti chiari i contenuti principali del documento '{}'.",
                            doc.name
                        ),
                    )
                    .await
                {
                    Ok(sum) => {
                        doc.summary = Some(sum);
                    }
                    Err(e) => {
                        doc.summary = Some(format!("Riassunto AI non disponibile: {e}"));
                    }
                }
            } else if !doc.content.trim().is_empty() {
                match self
                    .ai
                    .riassumi_testo_breve(&self.store, &self.modelli, &self.notifiche, &doc.name, &doc.content)
                    .await
                {
                    Ok(sum) => {
                        doc.summary = Some(sum);
                    }
                    Err(e) => {
                        doc.summary = Some(format!("Riassunto AI non disponibile: {e}"));
                    }
                }
            }
        }
        Ok(doc)
    }

    /** Restituisce stato capacità di controllo multimediale, luminosità, screenshot e whitelist file locali. */
    pub fn get_device_control_state(&self) -> DeviceControlState {
        self.device_control.get_state(&self.store)
    }

    /** Esegue un controllo multimediale o volume (`volume_up`, `volume_down`, `volume_mute`, `volume_set`, `play_pause`, `next_track`, `prev_track`, `stop`). */
    pub fn run_media_control(
        &self,
        action: &str,
        value: Option<u8>,
    ) -> AtlasResult<DeviceControlResult> {
        self.device_control.execute_media_control(action, value)
    }

    /** Imposta la luminosità dello schermo (10..=100). */
    pub fn set_screen_brightness(&self, level: u8) -> AtlasResult<DeviceControlResult> {
        self.device_control.set_brightness(level)
    }

    /** Esegue un comando di alimentazione (`lock` o `sleep`). */
    pub fn run_power_action(&self, action: &str) -> AtlasResult<DeviceControlResult> {
        self.device_control.execute_power_action(action)
    }

    /** Cattura uno screenshot locale e opzionalmente lo analizza con il provider Vision AI attivo. */
    pub async fn capture_screenshot(
        &self,
        analyze: bool,
        prompt: Option<&str>,
    ) -> AtlasResult<ScreenshotResult> {
        let (mut shot, b64_opt) = self.device_control.capture_screenshot(&self.store)?;
        if analyze {
            if let Some(b64) = b64_opt {
                let p = prompt.unwrap_or(
                    "Analizza questo screenshot e descrivi sinteticamente cosa mostra o segnala eventuali dettagli utili.",
                );
                match self
                    .ai
                    .analizza_immagine(&self.store, &self.modelli, &self.notifiche, &b64, "image/png", p)
                    .await
                {
                    Ok(txt) => {
                        shot.analysis = Some(txt);
                    }
                    Err(e) => {
                        shot.analysis = Some(format!("Analisi visiva non disponibile: {e}"));
                    }
                }
            }
        }
        Ok(shot)
    }

    /** Salva e valida la lista di cartelle locali autorizzate per la ricerca e lettura file. */
    pub fn save_allowed_file_dirs(&self, dirs: &[String]) -> AtlasResult<Vec<String>> {
        self.device_control.set_allowed_dirs(&self.store, dirs)
    }

    /** Cerca file nelle cartelle locali autorizzate. */
    pub fn search_local_files(&self, query: &str, limit: usize) -> LocalFileSearchResult {
        self.device_control
            .search_local_files(&self.store, query, limit)
    }

    /** Legge in modo sicuro il contenuto testuale di un file nelle cartelle autorizzate. */
    pub fn read_local_file(
        &self,
        path: &str,
        max_chars: Option<usize>,
    ) -> AtlasResult<LocalFileReadResult> {
        self.device_control
            .read_local_file(&self.store, path, max_chars)
    }

    /** Restituisce lo stato completo della domotica (Home Assistant + LAN locale + scene). */
    pub async fn get_smarthome_state(&self) -> SmartHomeState {
        self.smarthome.get_state(&self.store).await
    }

    /** Aggiorna la configurazione domotica e salva eventuali token nel Vault cifrato. */
    pub fn save_smarthome_config(&self, patch: &SmartHomeConfigPatch) -> AtlasResult<SmartHomeConfig> {
        self.smarthome.update_config(&self.store, patch)
    }

    /** Aggiunge o aggiorna un dispositivo domotico locale. */
    pub fn upsert_smarthome_device(&self, device: SmartHomeDevice) -> AtlasResult<SmartHomeDevice> {
        self.smarthome.upsert_device(&self.store, device)
    }

    /** Rimuove un dispositivo domotico locale per ID. */
    pub fn remove_smarthome_device(&self, device_id: &str) -> AtlasResult<bool> {
        self.smarthome.remove_device(&self.store, device_id)
    }

    /** Aggiunge o aggiorna una scena/routine domotica multi-step. */
    pub fn upsert_smarthome_scene(&self, scene: SmartHomeScene) -> AtlasResult<SmartHomeScene> {
        self.smarthome.upsert_scene(&self.store, scene)
    }

    /** Rimuove una scena domotica salvata. */
    pub fn remove_smarthome_scene(&self, scene_id: &str) -> AtlasResult<bool> {
        self.smarthome.remove_scene(&self.store, scene_id)
    }

    /** Esegue un comando domotico su un singolo dispositivo. */
    pub async fn run_smarthome_command(
        &self,
        device_id: &str,
        command: &str,
        value: Option<Value>,
        confirmed: bool,
    ) -> AtlasResult<SmartHomeCommandResult> {
        self.smarthome
            .run_command(&self.store, device_id, command, value, confirmed)
            .await
    }

    /** Esegue una scena domotica multi-step per ID o nome. */
    pub async fn run_smarthome_scene(
        &self,
        scene_id: &str,
        confirmed: bool,
    ) -> AtlasResult<SmartHomeCommandResult> {
        self.smarthome
            .run_scene(&self.store, scene_id, confirmed)
            .await
    }

    pub fn get_stats(&self) -> SystemStats {
        self.sistema.ottieni_stato()
    }

    /** Restituisce il profilo completo del dispositivo e l'elenco delle app rilevate. */
    pub fn get_device_profile(&self, force_refresh: bool) -> DeviceProfile {
        self.sistema.ottieni_profilo_dispositivo(force_refresh)
    }

    /** Aggiorna il contesto dispositivo con i metadati e le app inviate dal client nativo. */
    pub fn sync_device_context(&self, ov: DeviceContextOverride) -> DeviceProfile {
        self.sistema.aggiorna_contesto_dispositivo(ov);
        self.sistema.ottieni_profilo_dispositivo(false)
    }

    /** Avvia un'applicazione di sistema o installata sul dispositivo. */
    pub fn launch_app(&self, query: &str) -> LaunchAppResponse {
        self.sistema.avvia_app(query)
    }

    pub async fn get_weather(&self, params: &str) -> WeatherData {
        let data = self
            .meteo
            .ottieni_meteo(&self.store, &self.notifiche, params)
            .await;
        if data.ok {
            self.proactive.record_city(&self.store, &data.citta);
        }
        data
    }

    /** Restituisce stato, abitudini e briefing del motore proattivo. */
    pub fn get_proactive_state(&self) -> ProactiveState {
        self.proactive.get_state(&self.store)
    }

    /** Salva le preferenze proattive e restituisce lo stato aggiornato. */
    pub fn save_proactive_prefs(&self, prefs: ProactivePreferences) -> ProactiveState {
        self.proactive.save_prefs(&self.store, prefs)
    }

    /** Valuta le regole proattive (briefing, meteo+calendario, scadenze, batteria). */
    pub async fn evaluate_proactive(
        &self,
        weather_context: Option<WeatherData>,
        force_briefing: bool,
    ) -> ProactiveEvaluateResponse {
        self.proactive
            .evaluate(
                &self.store,
                &self.notifiche,
                &self.meteo,
                &self.cloud_sync,
                &self.workspace,
                &self.sistema,
                weather_context,
                force_briefing,
            )
            .await
    }

    /** Chiude un alert proattivo mantenendo la deduplicazione. */
    pub fn dismiss_proactive_alert(&self, alert_id: &str) -> ProactiveState {
        self.proactive.dismiss_alert(&self.store, alert_id)
    }

    /** Azzera i contatori locali delle abitudini utente. */
    pub fn reset_proactive_habits(&self) -> ProactiveState {
        self.proactive.reset_habits(&self.store)
    }

    pub async fn suggest_cities(&self, query: &str) -> Vec<WeatherSuggestion> {
        self.meteo.suggerisci_citta(query).await
    }

    pub fn get_voices(&self) -> VoicesPayload {
        let current = normalize_voice_id(&self.store.impostazioni().voce);
        VoicesPayload {
            voices: ottieni_voci_disponibili(),
            current,
        }
    }

    pub fn select_voice(&self, voice_id: &str) -> SelectVoiceResponse {
        let normalized = normalize_voice_id(voice_id);
        self.store
            .aggiorna_impostazioni(&json!({ "voce": normalized }));
        SelectVoiceResponse {
            ok: true,
            current: normalized,
        }
    }

    pub async fn synthesize_tts(&self, text: &str, voice_id: Option<&str>) -> AtlasResult<Vec<u8>> {
        self.ai.genera_audio(&self.store, text, voice_id).await
    }

    pub fn get_notifications(&self) -> NotifichePayload {
        self.notifiche.ottieni(self.store.has_any_provider_key())
    }

    pub fn clear_notifications(&self) -> NotifichePayload {
        self.notifiche.pulisci(self.store.has_any_provider_key())
    }

    /** Restituisce la configurazione attuale della scorciatoia globale senza I/O di rete. */
    pub fn hotkey_config(&self) -> (bool, String) {
        let imp = self.store.impostazioni();
        (imp.hotkey_attiva, imp.hotkey_combo)
    }

    /** Azzera la cache dei modelli e lo stato offline per un riavvio logico pulito. */
    pub async fn reset_caches(&self) {
        self.modelli.reset_cache().await;
        self.notifiche.reset_stato_ai();
    }

    /** Esegue una domanda sincrona (usata da Android Auto, Vega OS e FFI) raccogliendo lo stream finale. */
    pub async fn quick_ask(
        &self,
        message: &str,
        weather_context: Option<WeatherData>,
    ) -> QuickAskResponse {
        let mut finale: Option<QuickAskResponse> = None;
        let mut testo_acc = String::new();
        let nome_fallback = self.store.impostazioni().nome_utente.trim().to_string();

        self.stream_chat(message, weather_context, |evt| match evt.event_type.as_str() {
            "delta" => {
                if let Some(t) = evt.text {
                    testo_acc.push_str(&t);
                }
            }
            "done" => {
                let risp = evt.risposta.unwrap_or_else(|| testo_acc.clone());
                finale = Some(QuickAskResponse {
                    ok: self.store.has_any_provider_key(),
                    risposta: risp,
                    fonti: evt.fonti.unwrap_or_default(),
                    azione: evt.azione,
                    nome_utente: evt.nome_utente.unwrap_or_else(|| nome_fallback.clone()),
                });
            }
            "error" => {
                finale = Some(QuickAskResponse {
                    ok: false,
                    risposta: evt
                        .message
                        .unwrap_or_else(|| "Errore elaborazione richiesta.".to_string()),
                    fonti: Vec::new(),
                    azione: None,
                    nome_utente: nome_fallback.clone(),
                });
            }
            _ => {}
        })
        .await;

        finale.unwrap_or(QuickAskResponse {
            ok: !testo_acc.is_empty(),
            risposta: testo_acc,
            fonti: Vec::new(),
            azione: None,
            nome_utente: nome_fallback,
        })
    }

    /** Compone le schede essenziali, proattive e sicure alla guida per Android Auto / modalità auto. */
    pub fn get_car_cards(&self) -> CarCardsPayload {
        let has_key = self.store.has_any_provider_key();
        let notif = self.get_notifications();
        let ai_online = has_key && notif.level != "error";
        let citta_default = self.store.citta_default();
        let mem = self.store.get_memory_payload();
        let stats = self.get_stats();
        let proactive_state = self.proactive.get_state(&self.store);

        let mut cards = Vec::new();

        // 1. Schede proattive attive (massimo 2 in cima per sicurezza alla guida)
        let mut has_briefing_alert = false;
        for alert in proactive_state.alerts.iter().take(2) {
            if alert.kind == "morning_briefing" {
                has_briefing_alert = true;
            }
            let prefix = if alert.severity == "warning" { "⚠ " } else { "✦ " };
            let snippet: String = alert.body.chars().take(84).collect();
            let prompt_text = if alert.action_prompt.trim().is_empty() {
                format!("Dammi maggiori dettagli su questo avviso: {}. {}", alert.title, alert.body)
            } else {
                alert.action_prompt.clone()
            };
            cards.push(CarCardItem {
                id: format!("proactive-{}", alert.id),
                titolo: format!("{prefix}{}", alert.title.trim()),
                sottotitolo: snippet,
                prompt: Some(prompt_text),
            });
        }

        // 2. Card dedicata Briefing di Oggi se disponibile e non già duplicata dagli alert
        if !has_briefing_alert {
            if let Some(b) = proactive_state.briefing {
                let today_iso = chrono::Local::now().format("%Y-%m-%d").to_string();
                if b.date == today_iso {
                    let subtitle: String = b
                        .highlights
                        .first()
                        .cloned()
                        .unwrap_or_else(|| b.weather_summary.clone())
                        .chars()
                        .take(84)
                        .collect();
                    cards.push(CarCardItem {
                        id: "car-briefing-oggi".to_string(),
                        titolo: "Briefing di Oggi".to_string(),
                        sottotitolo: subtitle,
                        prompt: Some(b.chat_prompt),
                    });
                }
            }
        }

        cards.push(CarCardItem {
            id: "stato-atlas".to_string(),
            titolo: if has_key {
                "ATLAS Pronto".to_string()
            } else {
                "Configura Chiavi API".to_string()
            },
            sottotitolo: if has_key {
                format!(
                    "Località: {} · CPU {}% · RAM {}%",
                    citta_default, stats.cpu, stats.ram_percent
                )
            } else {
                "Apri ATLAS dal telefono per inserire la chiave AI".to_string()
            },
            prompt: Some("Dammi un briefing rapido dello stato di sistema e della giornata.".to_string()),
        });

        cards.push(CarCardItem {
            id: "meteo-rapido".to_string(),
            titolo: format!("Meteo · {citta_default}"),
            sottotitolo: "Chiedi condizioni attuali e previsioni in vivavoce".to_string(),
            prompt: Some("Che tempo fa oggi?".to_string()),
        });

        cards.push(CarCardItem {
            id: "telemetria-rapida".to_string(),
            titolo: "Diagnostica Sistema".to_string(),
            sottotitolo: format!(
                "RAM {:.1}/{:.1} GB · Disco {:.1}/{:.1} GB",
                stats.ram_used_gb, stats.ram_total_gb, stats.disk_used_gb, stats.disk_total_gb
            ),
            prompt: Some("Stato del sistema".to_string()),
        });

        if mem.fatti.is_empty() {
            cards.push(CarCardItem {
                id: "appunti-vuoti".to_string(),
                titolo: "Appunti".to_string(),
                sottotitolo: "Nessun appunto memorizzato in questa chat".to_string(),
                prompt: Some("Leggi i miei appunti".to_string()),
            });
        } else {
            for fatto in mem.fatti.iter().rev().take(3) {
                let breve: String = fatto.testo.chars().take(72).collect();
                cards.push(CarCardItem {
                    id: format!("nota-{}", fatto.id),
                    titolo: format!("Appunto · {}", fatto.data),
                    sottotitolo: breve,
                    prompt: Some(format!("Riassumi questo mio appunto: {}", fatto.testo)),
                });
            }
        }

        cards.truncate(6);

        CarCardsPayload {
            ai_online,
            has_api_key: has_key,
            citta_default,
            cards,
        }
    }
}

// ============================================================================
// 2. Unit Test Facciata AtlasCore
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn temp_core_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_core_facade_{}", Uuid::new_v4()))
    }

    #[tokio::test]
    async fn test_quick_ask_senza_chiavi_e_car_cards() {
        let dir = temp_core_dir();
        let core = AtlasCore::new(&dir);

        let ask = core.quick_ask("Che tempo fa oggi?", None).await;
        assert!(!ask.ok);
        assert!(ask.risposta.contains("API Key"));

        core.add_memory("Comprare caffè prima di rientrare");
        let car = core.get_car_cards();
        assert!(!car.has_api_key);
        assert!(car.cards.len() >= 4);
        assert!(car
            .cards
            .iter()
            .any(|c| c.sottotitolo.contains("Comprare caffè")));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_car_cards_includono_alert_proattivi_e_briefing() {
        use crate::types::{MorningBriefingSnapshot, ProactiveAlert};

        let dir = temp_core_dir();
        let core = AtlasCore::new(&dir);
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();

        let alerts = vec![ProactiveAlert {
            id: "cal_weather:test".to_string(),
            kind: "calendar_weather".to_string(),
            severity: "warning".to_string(),
            title: "Pioggia prima di Riunione".to_string(),
            body: "Pioggia moderata prevista alle 15:00 prima dell'impegno in centro.".to_string(),
            created_at: "2026-12-08T10:00:00Z".to_string(),
            action_prompt: "Dettagli meteo per la riunione".to_string(),
            dismissed: false,
        }];
        let briefing = MorningBriefingSnapshot {
            date: today,
            generated_at: "2026-12-08T08:00:00Z".to_string(),
            greeting: "Buongiorno".to_string(),
            weather_summary: "Palermo: 18°C, Sereno".to_string(),
            highlights: vec!["Meteo: Palermo 18°C · 1 impegno oggi".to_string()],
            chat_prompt: "Briefing completo di oggi".to_string(),
            ..Default::default()
        };

        core.store
            .set_meta_value(
                "proactive_alerts_json",
                &serde_json::to_string(&alerts).unwrap(),
            )
            .unwrap();
        core.store
            .set_meta_value(
                "proactive_briefing_json",
                &serde_json::to_string(&briefing).unwrap(),
            )
            .unwrap();

        let car = core.get_car_cards();
        assert!(car.cards.len() <= 6);
        assert!(car.cards[0].id.starts_with("proactive-"));
        assert!(car.cards[0].titolo.contains("Pioggia prima di Riunione"));
        assert_eq!(car.cards[1].id, "car-briefing-oggi");

        let _ = fs::remove_dir_all(&dir);
    }
}
