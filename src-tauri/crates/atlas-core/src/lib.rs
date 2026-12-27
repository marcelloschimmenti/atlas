//! ATLAS Core — Facciata Unificata del Backend Condiviso
//!
//! ## Ruolo del modulo
//! Espone la struct thread-safe [`AtlasCore`], punto di ingresso unico per tutti i servizi di
//! dominio di ATLAS condiviso da Tauri 2 (Desktop Windows/Linux/macOS, Android, Fire TV, iOS)
//! e predisposto per i binding nativi futuri (Android Auto UniFFI e Amazon Vega OS FFI).
//!
//! ## Architettura e flusso dati
//! - **Persistenza locale (`store`):** incapsulata in `Arc<MemoriaStore>` (SQLite `atlas.db`
//!   con indice FTS5 + Vault cifrato AES-256-GCM per API key e token OAuth).
//! - **Osservabilità e notifiche (`notifiche`):** `Arc<RegistroNotifiche>` condiviso con
//!   modelli AI, meteo, rete, domotica e watcher web per segnalazioni deduplicate.
//! - **Client HTTP condiviso (`http_client`):** istanza `reqwest::Client` clonata verso i
//!   servizi di rete per riutilizzare pool connessioni e sessioni TLS.
//! - **Orchestrazione multi-dominio:** chat streaming SSE, cloud sync E2EE, Google/Microsoft
//!   Workspace, controllo dispositivo locale, domotica/MQTT/mDNS, produttività (Vision/Clipboard/
//!   Snippet), routine contestuali/Focus, memoria semantica/riunioni/messaggistica, manutenzione PC,
//!   AI locale (Ollama/SLM) + RAG, MCP client, standard aperti (CalDAV/CardDAV/RSS/IMAP/SMTP),
//!   voce locale offline (`Whisper`/`Kokoro`/`Piper`), Mesh P2P LAN e plugin utente dichiarativi.
//!
//! ## Strategia di fallback principale
//! - **Chat/AI:** provider selezionato → fallback automatici multi-provider / AI locale Ollama →
//!   messaggio esplicito offline se nessuna chiave/endpoint è disponibile.
//! - **TTS (`synthesize_tts`):** sintesi cloud AI primaria → fallback automatico TTS locale
//!   gratuito (`Kokoro` HTTP / `Piper` CLI) se abilitato.
//! - **Produttività/Riunioni/Semantica:** rifinitura AI se disponibile → fallback deterministico
//!   100% locale/offline senza bloccare l'utente.
//!
//! ## Vincoli di sicurezza e piattaforma
//! - 100% gratuito: nessuna API a pagamento obbligatoria.
//! - Nessun segreto in `.env`: tutto passa da `MemoriaStore` / `Vault`.
//! - Le azioni potenzialmente distruttive o esterne (sistema, file, domotica critica, MCP,
//!   invio messaggi/email, eliminazione file) richiedono conferma esplicita dell'utente.

// ============================================================================
// 1. Esposizione Moduli Interni e Importazioni
// ============================================================================

pub mod ai;
pub mod cloud_sync;
pub mod device_control;
pub mod ecosystem_connectors;
pub mod energy_plus;
pub mod knowledge_comms;
pub mod local_ai;
pub mod local_voice;
pub mod mcp;
pub mod matter;
pub mod mesh_plugins;
pub mod models;
pub mod notifications;
pub mod open_standards;
pub mod ops_automation;
pub mod proactive;
pub mod productivity;
pub mod push_notify;
pub mod rag;
pub mod routines;
pub mod selfhost_integrations;
pub mod smarthome;
pub mod smarthome_connectors;
pub mod smarthome_realtime;
pub mod storage;
pub mod system;
pub mod types;
pub mod vault;
pub mod weather;
pub mod workspace;

use crate::ai::AiService;
use crate::cloud_sync::CloudSyncService;
use crate::device_control::DeviceControlService;
use crate::knowledge_comms::{extract_meeting_structure_offline, KnowledgeCommsService};
use crate::local_voice::LocalVoiceService;
use crate::mcp::McpService;
use crate::mesh_plugins::{MeshService, UserPluginLoader};
use crate::models::ModelliService;
use crate::notifications::RegistroNotifiche;
use crate::open_standards::OpenStandardsService;
use crate::ops_automation::OpsAutomationService;
use crate::proactive::ProactiveService;
use crate::productivity::{sanitize_image_base64, truncate_chars, ProductivityService};
use crate::rag::RagService;
use crate::routines::RoutinesFocusService;
use crate::smarthome::SmartHomeService;
use crate::smarthome_connectors::SmartHomeConnectorsService;
use crate::smarthome_realtime::SmartHomeRealtimeService;
use crate::storage::{
    chiave_valida, normalize_voice_id, ottieni_voci_disponibili, valida_nodo_meteo, MemoriaStore,
};
use crate::system::SistemaService;
use crate::types::{
    AtlasError, AtlasResult, AutoSyncResponse, AutomationOverview, BackupExportResponse,
    BackupImportResponse, CarCardItem, CarCardsPayload, CatalogoModelliAi, ClipboardProcessResult,
    ClipboardTextResult, CloudDocumentReadResult, CloudDocumentSearchResult,
    CloudSyncActionResponse, CloudSyncStatus, ContinuityState, DeleteChatResponse,
    DevWatchCheckResult, DevWatchTarget, DeviceContextOverride, DeviceControlResult,
    DeviceControlState, DeviceProfile, FattoMemoria, FocusSessionState, FormAutofillProfile,
    GoogleAuthStartResponse, HandoffActionResponse, HaRealtimeSyncResult, ImageAnalysisResult,
    ImpostazioniComplete, ImpostazioniRisolte, LanDiscoveryResult, LaunchAppResponse,
    LocalAiActionResult, LocalAiGuide, LocalAiProbeResult, LocalFileReadResult,
    LocalFileSearchResult, LocalSttResult, LocalVoiceConfig, LocalVoiceStatus,
    MaintenanceDeleteResult, McpServerConfig, McpServerInput,
    McpToolCallResult, MeetingExportResult, MeetingRecord, MemoriaPayload, MemorySearchResult,
    MeshLanDiscoveryCandidate, MeshPairingInfo, MeshPeerConfig, MeshPeerInput, MeshSyncResult,
    MessagingConfigPatch,
    MessagingContact, MessagingState, MqttConfig, MqttConfigInput, MqttPublishResult,
    NetworkMonitorConfig, NetworkSecuritySnapshot, NewChatResponse, NotifichePayload,
    NotificationFilterConfig, OnDeviceSlmStatus, OpenAccountConfig, OpenAccountInput,
    OpenSmtpSendResult, OpenStandardsOverview, OpenSavedChatResponse, PcMaintenanceReport,
    PendingAction, ProactiveEvaluateResponse, ProactivePreferences, ProactiveState, ProvidersFlag,
    QuickAskResponse, RagIndexResult, RagIndexStatus, RagSearchResult, RoutineRule,
    RoutineRunResult, RoutinesFocusOverview, SavedChatsResponse, ScreenshotResult,
    SelectVoiceResponse, SemanticQueryResult, SendMessageResult, SmartHomeCommandResult,
    SmartHomeConfig, SmartHomeConfigPatch, SmartHomeConnectorConfigInput, SmartHomeConnectorInfo,
    SmartHomeConnectorSyncResult, SmartHomeDevice, SmartHomeScene, SmartHomeState,
    SnippetGenerateResult, SnippetTemplate, StorageStatus, StreamEvent, SystemStats,
    UserPluginManifest, VoicesPayload, WeatherData, WeatherSuggestion, WebPageWatch,
    WorkspaceActionResult, WorkspaceOverview, DEFAULT_GEMINI_MODEL,
};
use crate::weather::MeteoService;
use crate::workspace::WorkspaceService;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

// ============================================================================
// 2. Facciata Principale AtlasCore (Struttura e Ciclo di Vita)
// ============================================================================

/// Facciata unificata thread-safe del backend ATLAS.
///
/// Incapsula lo stato persistente, i servizi di rete, i moduli di automazione e la
/// telemetria hardware, offrendo un'API asincrona/sincrona coerente a Tauri IPC,
/// bridge HTTP locale, Android Auto e futuri binding FFI.
pub struct AtlasCore {
    /// Store persistente SQLite + Vault cifrato condiviso tra tutti i servizi.
    store: Arc<MemoriaStore>,
    /// Ring-buffer thread-safe delle notifiche di sistema e dello stato online/offline AI.
    notifiche: Arc<RegistroNotifiche>,
    /// Servizio discovery, cache e selezione del modello AI attivo multi-provider.
    modelli: ModelliService,
    /// Servizio meteo gratuito (Open-Meteo + fallback `wttr.in` + geocoding + cache SQLite).
    meteo: MeteoService,
    /// Servizio telemetria `sysinfo`, profilo dispositivo e avvio app multipiattaforma.
    sistema: SistemaService,
    /// Controllo volume/media, luminosità, alimentazione, screenshot e lettura file autorizzati.
    device_control: DeviceControlService,
    /// Orchestratore conversazionale streaming SSE, vision, riassunti e sintesi TTS cloud.
    ai: AiService,
    /// Sincronizzazione E2EE Google Drive / Microsoft OneDrive, OAuth PKCE/Device e handoff.
    cloud_sync: CloudSyncService,
    /// Integrazione Google Calendar/Tasks/Gmail e Microsoft Graph + ricerca documenti cloud.
    workspace: WorkspaceService,
    /// Motore proattivo locale: briefing mattutino, abitudini private e alert contestuali.
    proactive: ProactiveService,
    /// Visione webcam/schermo, lettura/elaborazione appunti e template snippet riutilizzabili.
    productivity: ProductivityService,
    /// Routine contestuali, timer Focus, report settimanale e filtro notifiche intelligenti.
    routines: RoutinesFocusService,
    /// Memoria semantica trasversale, verbali riunioni e messaggistica rapida Telegram/WhatsApp.
    knowledge_comms: KnowledgeCommsService,
    /// Manutenzione PC (duplicati/file grandi), rete/VPN, watcher Git/script/web e profili form.
    ops_automation: OpsAutomationService,
    /// Gestione dispositivi e scene domotiche (Home Assistant, Hue, Shelly, WLED, Tasmota, Webhook).
    smarthome: SmartHomeService,
    /// Registro e orchestratore connettori domotica ("Skill" Cloud / OAuth / LAN, Fase 30).
    smarthome_connectors: SmartHomeConnectorsService,
    /// Estensioni real-time domotica: WebSocket Home Assistant, MQTT leggero e discovery mDNS LAN.
    smarthome_rt: SmartHomeRealtimeService,
    /// Integrazioni standard aperti gratuiti: CalDAV/iCal, CardDAV, RSS/Atom, IMAP/SMTP.
    open_standards: OpenStandardsService,
    /// Indicizzazione incrementale e ricerca ibrida locale (FTS5 + vettori) sui documenti autorizzati.
    rag: RagService,
    /// Client MCP (`stdio` / `http_sse`) per discovery e invocazione di tool esterni con permessi.
    mcp: McpService,
    /// Pairing P2P LAN cifrato (`ATLAS Mesh`) e pacchetti di sincronizzazione tra dispositivi.
    mesh: MeshService,
    /// Engine vocali locali offline (`Whisper` STT, `Kokoro` HTTP / `Piper` CLI TTS).
    local_voice: LocalVoiceService,
    /// Caricatore dichiarativo dei plugin utente JSON da `<data_dir>/plugins/`.
    user_plugins: UserPluginLoader,
    /// Client HTTP condiviso riutilizzato dai servizi di rete e dal proxy AI locale LAN.
    http_client: reqwest::Client,
}

impl AtlasCore {
    /// Inizializza l'istanza condivisa di `AtlasCore` salvando dati e Vault in `data_dir`.
    ///
    /// Crea un singolo `reqwest::Client` condiviso (ripiegando su `Client::new()` in caso
    /// di errore nel builder TLS) e lo clona verso i servizi asincroni per ottimizzare
    /// il riutilizzo delle connessioni HTTP/HTTPS.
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
            smarthome_connectors: SmartHomeConnectorsService::new(client.clone()),
            smarthome_rt: SmartHomeRealtimeService::new(client.clone()),
            open_standards: OpenStandardsService::new(client.clone()),
            knowledge_comms: KnowledgeCommsService::new(client.clone()),
            ops_automation: OpsAutomationService::new(client.clone()),
            rag: RagService::new(client.clone()),
            mcp: McpService::new(client.clone()),
            mesh: MeshService::new(client.clone()),
            local_voice: LocalVoiceService::new(client.clone()),
            user_plugins: UserPluginLoader::new(),
            http_client: client.clone(),
            workspace: WorkspaceService::new(client),
            proactive: ProactiveService::new(),
            productivity: ProductivityService::new(),
            routines: RoutinesFocusService::new(),
        }
    }

    /// Legge un valore generico persistito nella tabella `kv_meta` di SQLite.
    pub fn get_meta_value(&self, key: &str) -> Option<String> {
        self.store.get_meta_value(key)
    }

    /// Salva o aggiorna un valore generico nella tabella `kv_meta` di SQLite.
    pub fn set_meta_value(&self, key: &str, value: &str) -> AtlasResult<()> {
        self.store.set_meta_value(key, value)
    }

    // ------------------------------------------------------------------------
    // 2.1 Impostazioni, Modelli AI e Conversazione Streaming
    // ------------------------------------------------------------------------

    /// Restituisce tutte le impostazioni salvate arricchite dallo stato risolto dei provider AI.
    ///
    /// Se `force_refresh` è `true`, forza una nuova interrogazione remota degli elenchi modelli.
    /// Determina anche i flag di presenza chiave (`providers`), l'identificativo composito
    /// `ai_uid` (`"{provider}::{model}"`) e se è necessario chiedere il nome utente al primo avvio.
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
        let has_local = imp.local_ai_enabled && !imp.local_ai_url.trim().is_empty();
        let has_api_key = has_gemini || has_groq || has_openai || has_anthropic || has_local;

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
                    local: has_local,
                },
            },
        }
    }

    /// Aggiorna parzialmente le impostazioni persistenti.
    ///
    /// Se la patch modifica chiavi API o endpoint provider (`keys_changed == true`),
    /// svuota la cache dei modelli e azzera lo stato offline AI prima di rileggere le impostazioni.
    pub async fn save_settings(&self, patch: Value) -> ImpostazioniComplete {
        let (_, keys_changed) = self.store.aggiorna_impostazioni(&patch);
        if keys_changed {
            self.modelli.reset_cache().await;
            self.notifiche.reset_stato_ai();
        }
        self.get_settings(keys_changed).await
    }

    /// Sincronizza l'elenco modelli reali da tutti i provider configurati e dagli eventuali
    /// nodi Ollama esposti dai peer **ATLAS Mesh** in LAN.
    ///
    /// I modelli Mesh vengono deduplicati per `uid` e aggiunti sotto la chiave di stato
    /// `"mesh_local"`, abilitando `ai_online = true` anche senza chiavi cloud.
    pub async fn sync_models(&self, force_refresh: bool) -> CatalogoModelliAi {
        let mut cat = self
            .modelli
            .sync_all(&self.store, &self.notifiche, force_refresh)
            .await;
        // Solo se esistono peer Mesh registrati interroga la rete LAN per non aggiungere latenza.
        if !self.mesh.list_peers(&self.store).is_empty() {
            let nodes = crate::local_ai::discover_mesh_nodes(
                &self.store,
                &self.mesh,
                &self.http_client,
            )
            .await;
            let mut mesh_models = Vec::new();
            for node in nodes {
                if node.ok {
                    mesh_models.extend(node.models);
                }
            }
            if !mesh_models.is_empty() {
                let mesh_count = mesh_models.len();
                // Evita duplicati qualora lo stesso modello sia già presente da un altro nodo/provider.
                for m in mesh_models {
                    if !cat.models.iter().any(|x| x.uid == m.uid) {
                        cat.models.push(m);
                    }
                }
                cat.ai_online = true;
                cat.providers_status.insert(
                    "mesh_local".to_string(),
                    crate::types::ProviderStato {
                        configured: true,
                        source: Some("mesh_lan".to_string()),
                        count: mesh_count,
                        error: None,
                    },
                );
            }
        }
        cat
    }

    /// Elabora un messaggio utente in streaming emettendo chunk incrementali ed evento finale.
    ///
    /// Prima dell'invocazione AI aggiorna il contatore locale delle abitudini (`record_interaction`)
    /// usato dal motore proattivo per individuare fascia oraria di picco e argomenti ricorrenti.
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
                &self.rag,
                &self.mcp,
                &self.mesh,
                &self.notifiche,
                message,
                weather_context,
                emit,
            )
            .await;
    }

    // ------------------------------------------------------------------------
    // 2.2 Gestione Conversazioni, Memoria, Storage SQLite e Backup
    // ------------------------------------------------------------------------

    /// Svuota i messaggi della conversazione attiva senza rimuovere le chat archiviate.
    pub fn clear_chat(&self) {
        self.store.cancella_conversazione();
    }

    /// Mantiene solo i primi `keep_count` messaggi della chat attiva (usato per rigenerazione/edit).
    pub fn truncate_chat(&self, keep_count: usize) {
        self.store.tronca_conversazione(keep_count);
    }

    /// Crea una diramazione (fork) della conversazione corrente conservando `keep_count` messaggi.
    pub fn fork_chat(&self, keep_count: usize) {
        self.store.biforca_chat(keep_count);
    }

    /// Restituisce l'elenco dei metadati di tutte le conversazioni salvate e l'id di quella attiva.
    pub fn get_saved_chats(&self) -> SavedChatsResponse {
        self.store.ottieni_chat_salvate()
    }

    /// Archivia l'eventuale chat corrente e apre una nuova conversazione vuota.
    pub fn new_chat(&self) -> NewChatResponse {
        self.store.nuova_chat()
    }

    /// Ripristina come conversazione attiva la chat identificata da `chat_id`.
    pub fn open_saved_chat(&self, chat_id: &str) -> OpenSavedChatResponse {
        self.store.apri_chat_salvata(chat_id)
    }

    /// Elimina definitivamente una chat salvata da SQLite restituendo `true` se esisteva.
    pub fn delete_saved_chat(&self, chat_id: &str) -> DeleteChatResponse {
        DeleteChatResponse {
            eliminata: self.store.elimina_chat_salvata(chat_id),
        }
    }

    /// Salva o aggiorna la chat attiva corrente in SQLite evitando duplicati.
    pub fn save_current_chat(&self) -> bool {
        self.store.salva_chat_attiva()
    }

    /// Restituisce il payload completo della memoria attiva (appunti, conversazione e chat salvate).
    pub fn get_memory(&self) -> MemoriaPayload {
        self.store.get_memory_payload()
    }

    /// Aggiunge un nuovo appunto testuale alla memoria locale e lo restituisce con id e data assegnati.
    pub fn add_memory(&self, testo: &str) -> FattoMemoria {
        self.store.aggiungi_fatto(testo)
    }

    /// Elimina l'appunto identificato da `fatto_id` dalla memoria locale.
    pub fn delete_memory(&self, fatto_id: u64) {
        self.store.elimina_fatto(fatto_id);
    }

    /// Restituisce stato tecnico del database SQLite (`atlas.db`) e del Vault cifrato.
    pub fn get_storage_status(&self) -> StorageStatus {
        self.store.storage_status()
    }

    /// Esegue una ricerca full-text FTS5 su appunti e chat salvate fino a `limit` risultati.
    pub fn search_memory(&self, query: &str, limit: usize) -> MemorySearchResult {
        self.store.search_memory(query, limit)
    }

    /// Esporta i dati locali (e le chiavi API se `include_keys` con `passphrase`) in formato `.atlasbak`.
    pub fn export_backup(
        &self,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<BackupExportResponse> {
        self.store.export_backup(passphrase, include_keys)
    }

    /// Ripristina un backup `.atlasbak` in modalità `mode` (`merge` o `replace`).
    ///
    /// Se il backup importa nuove chiavi nel Vault, invalida la cache modelli e lo stato offline AI.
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

    // ------------------------------------------------------------------------
    // 2.3 Cloud Sync Multi-Provider (Google Drive / OneDrive) e Handoff
    // ------------------------------------------------------------------------

    /// Restituisce lo stato della configurazione e sincronizzazione cloud multi-provider.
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

    /** Aggiorna nel Vault locale il solo flag `cloud_sync_include_keys` mantenendo la passphrase salvata. */
    pub fn set_cloud_include_keys(&self, include_keys: bool) -> AtlasResult<CloudSyncStatus> {
        self.cloud_sync
            .set_sync_include_keys(&self.store, include_keys)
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

    /// Esegue un ciclo automatico di verifica o push E2EE se abilitato e con passphrase salvata nel Vault.
    ///
    /// Salva preventivamente la chat attiva e rileva la condizione di batteria scarica (≤ 20% non in carica)
    /// per consentire a `cloud_sync` di sospendere l'operazione secondo le preferenze utente.
    pub async fn run_auto_sync(&self, reason: &str) -> AutoSyncResponse {
        // Assicura che gli ultimi messaggi siano flushati su SQLite prima dello snapshot.
        let _ = self.store.salva_chat_attiva();
        let profile = self.sistema.ottieni_profilo_dispositivo(false);
        let stats = self.sistema.ottieni_stato();
        // Considera batteria bassa solo se è esplicitamente scollegata dall'alimentazione.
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

    // ------------------------------------------------------------------------
    // 2.4 Workspace (Calendar, Tasks, Email, Documenti Cloud) e Azioni Confermate
    // ------------------------------------------------------------------------

    /// Restituisce la panoramica di Calendar, Tasks ed email recenti per gli account connessi.
    pub async fn get_workspace_overview(&self) -> WorkspaceOverview {
        self.workspace
            .get_overview(&self.store, &self.cloud_sync)
            .await
    }

    /// Esegue un'azione sensibile **solo dopo conferma esplicita dell'utente**, instradandola
    /// al sottosistema competente in base a `action.kind`:
    /// - `system_*` / `file_*` → `DeviceControlService`
    /// - `smarthome_command` → `SmartHomeService`
    /// - `mcp_call` → `McpService`
    /// - altro → `WorkspaceService` (Calendar, Tasks, Gmail/Graph)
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
        if action.kind == "mcp_call" {
            return self
                .mcp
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

    /// Legge ed estrae il testo di un documento Google Drive / OneDrive con riassunto AI opzionale.
    ///
    /// Se il file è binario (es. immagine o PDF scansionato) utilizza `analizza_immagine` (Vision AI);
    /// se è testuale utilizza `riassumi_testo_breve`. In caso di errore AI non blocca la lettura,
    /// salvando il dettaglio in `doc.summary`.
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

    // ------------------------------------------------------------------------
    // 2.5 Controllo Dispositivo, Domotica, Telemetria, Meteo, Proattività e Voce
    // ------------------------------------------------------------------------

    /// Restituisce stato capacità di controllo multimediale, luminosità, screenshot e whitelist file locali.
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

    /// Cattura uno screenshot locale e opzionalmente lo analizza con il provider Vision AI attivo.
    ///
    /// Se l'analisi visiva fallisce (offline o assenza chiave Vision), preserva comunque lo screenshot
    /// salvato su disco popolando `shot.analysis` con il messaggio di errore.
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

    /** Restituisce lo stato completo della domotica (Home Assistant + LAN locale + scene + energia). */
    pub async fn get_smarthome_state(&self) -> SmartHomeState {
        let state = self.smarthome.get_state(&self.store).await;
        for alert in smarthome::take_fresh_alerts_to_notify(&self.store, &state.energy.active_alerts) {
            let level = if alert.level == "critical" {
                "error"
            } else {
                "warning"
            };
            self.notifiche
                .registra(level, "Domotica", &alert.message);
            // Inoltro opzionale via ntfy.sh / Gotify (Fase 45, solo se abilitato dall'utente).
            let prio = if alert.level == "critical" { 5 } else { 3 };
            let _ = push_notify::send_push_notification(
                &self.http_client,
                &self.store,
                "ATLAS Domotica",
                &alert.message,
                prio,
                false,
            )
            .await;
        }
        state
    }

    /** Aggiorna la configurazione domotica e salva eventuali token nel Vault cifrato. */
    pub fn save_smarthome_config(&self, patch: &SmartHomeConfigPatch) -> AtlasResult<SmartHomeConfig> {
        self.smarthome.update_config(&self.store, patch)
    }

    /** Esegue il pairing locale automatico del Philips Hue Bridge (tasto fisico). */
    pub async fn pair_hue_bridge(&self, bridge_ip: &str) -> AtlasResult<SmartHomeConfig> {
        self.smarthome.pair_hue_bridge(&self.store, bridge_ip).await
    }

    /** Scambia il codice OAuth di Home Assistant e salva il token cifrato nel Vault. */
    pub async fn exchange_ha_oauth_code(
        &self,
        ha_url: &str,
        client_id: &str,
        code_or_url: &str,
    ) -> AtlasResult<SmartHomeConfig> {
        self.smarthome
            .exchange_ha_oauth_code(&self.store, ha_url, client_id, code_or_url)
            .await
    }

    /** Valida e registra un dispositivo Matter Multi-Admin (codice 11/21 cifre o QR `MT:`). */
    pub fn save_matter_entry(
        &self,
        label: &str,
        room: &str,
        payload: &str,
        status_override: Option<&str>,
    ) -> AtlasResult<matter::MatterCommissionEntry> {
        matter::save_matter_entry(&self.store, label, room, payload, status_override)
    }

    /** Restituisce tutte le voci Matter Multi-Admin salvate localmente. */
    pub fn list_matter_entries(&self) -> Vec<matter::MatterCommissionEntry> {
        matter::list_matter_entries(&self.store)
    }

    /** Rimuove una voce Matter Multi-Admin e il relativo alias in Domotica. */
    pub fn remove_matter_entry(&self, entry_id: &str) -> AtlasResult<bool> {
        matter::remove_matter_entry(&self.store, entry_id)
    }

    /** Avvia il login OAuth 2.0 PKCE S256 su OpenRouter (zero Client Secret). */
    pub fn openrouter_start_oauth(&self, callback_url: Option<&str>) -> models::OpenRouterAuthStart {
        models::openrouter_start_oauth(callback_url)
    }

    /** Completa il login OAuth PKCE OpenRouter salvando la chiave cifrata nel Vault. */
    pub async fn openrouter_finish_oauth(
        &self,
        code_or_url: &str,
    ) -> Result<models::OpenRouterStatus, String> {
        models::openrouter_finish_oauth(&self.http_client, &self.store, code_or_url).await
    }

    /** Restituisce lo stato mascherato della connessione OpenRouter nel Vault. */
    pub fn openrouter_status(&self) -> models::OpenRouterStatus {
        models::openrouter_status(&self.store)
    }

    /** Disconnette OpenRouter rimuovendo la chiave dal Vault locale. */
    pub fn openrouter_disconnect(&self) -> models::OpenRouterStatus {
        models::openrouter_disconnect(&self.store)
    }

    /** Legge la configurazione push remoto (`ntfy.sh` / `Gotify`) mascherando il token nel Vault. */
    pub fn get_push_config(&self) -> push_notify::PushNotifyConfig {
        push_notify::get_push_config(&self.store)
    }

    /** Salva la configurazione push remoto (`ntfy.sh` / `Gotify`) con token cifrato nel Vault. */
    pub fn save_push_config(
        &self,
        input: push_notify::PushNotifyConfigInput,
    ) -> AtlasResult<push_notify::PushNotifyConfig> {
        push_notify::save_push_config(&self.store, input)
    }

    /** Invia una notifica di test via `ntfy.sh` / `Gotify`. */
    pub async fn test_push_notification(&self) -> AtlasResult<bool> {
        push_notify::send_push_notification(
            &self.http_client,
            &self.store,
            "ATLAS Test Push",
            "Collegamento push remoto attivo e funzionante!",
            3,
            true,
        )
        .await
    }

    /** Legge la configurazione backup E2EE `WebDAV` / `Nextcloud` mascherando la password. */
    pub fn get_webdav_config(&self) -> selfhost_integrations::WebDavConfig {
        selfhost_integrations::get_webdav_config(&self.store)
    }

    /** Salva la configurazione backup E2EE `WebDAV` / `Nextcloud` nel Vault locale. */
    pub fn save_webdav_config(
        &self,
        input: selfhost_integrations::WebDavConfigInput,
    ) -> AtlasResult<selfhost_integrations::WebDavConfig> {
        selfhost_integrations::save_webdav_config(&self.store, input)
    }

    /** Esporta e carica subito un backup `.atlasbak` cifrato sul server `WebDAV` / `Nextcloud` configurato. */
    pub async fn upload_backup_webdav(
        &self,
        passphrase: Option<&str>,
        include_keys: bool,
    ) -> AtlasResult<bool> {
        let exported = self.store.export_backup(passphrase, include_keys)?;
        let bytes = exported.content.into_bytes();
        selfhost_integrations::webdav_put_backup(&self.http_client, &self.store, bytes).await?;
        Ok(true)
    }

    /** Scarica e ripristina un backup `.atlasbak` dal server `WebDAV` / `Nextcloud` configurato. */
    pub async fn restore_backup_webdav(
        &self,
        passphrase: Option<&str>,
        mode: &str,
    ) -> AtlasResult<BackupImportResponse> {
        let bytes = selfhost_integrations::webdav_get_backup(&self.http_client, &self.store).await?;
        let content = String::from_utf8(bytes)
            .map_err(|_| AtlasError::Messaggio("Backup WebDAV non valido (UTF-8 atteso).".to_string()))?;
        self.import_backup(&content, passphrase, mode).await
    }

    /** Stima tempo/distanza auto tra due coordinate tramite `OSRM` pubblico gratuito. */
    pub async fn estimate_travel_time(
        &self,
        from_lat: f64,
        from_lon: f64,
        to_lat: f64,
        to_lon: f64,
    ) -> AtlasResult<ecosystem_connectors::TravelEstimate> {
        ecosystem_connectors::estimate_travel_osrm(
            &self.http_client,
            from_lat,
            from_lon,
            to_lat,
            to_lon,
        )
        .await
    }

    /** Interroga localmente un inverter fotovoltaico `Fronius Solar API v1`. */
    pub async fn probe_solar_fronius(&self, base_url: &str) -> AtlasResult<energy_plus::SolarPowerFlow> {
        let base = selfhost_integrations::validate_http_url(base_url)?;
        let url = format!("{base}/solar_api/v1/GetPowerFlowRealtimeData.fcgi");
        let resp = self
            .http_client
            .get(&url)
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("Errore rete Fronius: {e}")))?;
        let json: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("JSON Fronius non valido: {e}")))?;
        energy_plus::parse_fronius_power_flow(&json)
            .ok_or_else(|| AtlasError::Messaggio("Risposta Fronius priva di dati Site.".to_string()))
    }

    /** Interroga localmente un misuratore trifase `Shelly Pro 3EM / EM` (`EM.GetStatus`). */
    pub async fn probe_shelly_3em(&self, base_url: &str) -> AtlasResult<energy_plus::ThreePhaseMeterReading> {
        let base = selfhost_integrations::validate_http_url(base_url)?;
        let url = format!("{base}/rpc/EM.GetStatus?id=0");
        let resp = self
            .http_client
            .get(&url)
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("Errore rete Shelly 3EM: {e}")))?;
        let json: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("JSON Shelly 3EM non valido: {e}")))?;
        energy_plus::parse_shelly_3em_status(&json)
            .ok_or_else(|| AtlasError::Messaggio("Risposta Shelly 3EM priva di misure di fase.".to_string()))
    }

    /** Elenca i documenti recenti da un'istanza `Paperless-ngx` (token opzionale dal Vault). */
    pub async fn list_paperless_docs(
        &self,
        base_url: &str,
    ) -> AtlasResult<Vec<ecosystem_connectors::PaperlessDocSummary>> {
        let base = selfhost_integrations::validate_http_url(base_url)?;
        let mut req = self
            .http_client
            .get(format!("{base}/api/documents/?page_size=20"))
            .timeout(std::time::Duration::from_secs(8));
        if let Some(tok) = self.store.get_secret("paperless_api_token_v1") {
            if !tok.trim().is_empty() {
                req = req.header("Authorization", format!("Token {}", tok.trim()));
            }
        }
        let resp = req
            .send()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("Errore rete Paperless-ngx: {e}")))?;
        let json: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("JSON Paperless-ngx non valido: {e}")))?;
        Ok(ecosystem_connectors::parse_paperless_documents(&json, &base))
    }

    /** Invia un comando rapido (`play_pause`, `stop`, `mute`) a un player `Kodi` in LAN. */
    pub async fn control_kodi_lan(&self, base_url: &str, action: &str) -> AtlasResult<bool> {
        let base = selfhost_integrations::validate_http_url(base_url)?;
        let payload = ecosystem_connectors::build_kodi_rpc_payload(action).ok_or_else(|| {
            AtlasError::Messaggio(format!("Azione Kodi '{action}' non supportata."))
        })?;
        let resp = self
            .http_client
            .post(format!("{base}/jsonrpc"))
            .timeout(std::time::Duration::from_secs(5))
            .json(&payload)
            .send()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("Errore rete Kodi: {e}")))?;
        Ok(resp.status().is_success())
    }

    /** Legge le sessioni attive da un server `Jellyfin` in LAN (API key opzionale dal Vault). */
    pub async fn list_jellyfin_sessions(
        &self,
        base_url: &str,
    ) -> AtlasResult<Vec<ecosystem_connectors::JellyfinSessionSummary>> {
        let base = selfhost_integrations::validate_http_url(base_url)?;
        let mut req = self
            .http_client
            .get(format!("{base}/Sessions"))
            .timeout(std::time::Duration::from_secs(5));
        if let Some(tok) = self.store.get_secret("jellyfin_api_key_v1") {
            if !tok.trim().is_empty() {
                req = req.header("X-Emby-Token", tok.trim());
            }
        }
        let resp = req
            .send()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("Errore rete Jellyfin: {e}")))?;
        let json: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AtlasError::Messaggio(format!("JSON Jellyfin non valido: {e}")))?;
        Ok(ecosystem_connectors::parse_jellyfin_sessions(&json))
    }

    /** Restituisce gli endpoint LAN salvati per `Fronius` e `Shelly Pro 3EM`. */
    pub fn get_energy_lan_endpoints(&self) -> energy_plus::EnergyLanEndpoints {
        energy_plus::get_energy_lan_endpoints(&self.store)
    }

    /** Salva gli endpoint LAN validati per `Fronius` e `Shelly Pro 3EM`. */
    pub fn save_energy_lan_endpoints(
        &self,
        input: energy_plus::EnergyLanEndpoints,
    ) -> AtlasResult<energy_plus::EnergyLanEndpoints> {
        energy_plus::save_energy_lan_endpoints(&self.store, input)
    }

    /** Restituisce le coordinate Casa ↔ Lavoro salvate per `OSRM`. */
    pub fn get_commute_coords(&self) -> ecosystem_connectors::CommuteCoords {
        ecosystem_connectors::get_commute_coords(&self.store)
    }

    /** Salva le coordinate Casa ↔ Lavoro validate per `OSRM`. */
    pub fn save_commute_coords(
        &self,
        coords: ecosystem_connectors::CommuteCoords,
    ) -> AtlasResult<ecosystem_connectors::CommuteCoords> {
        ecosystem_connectors::save_commute_coords(&self.store, coords)
    }

    /** Restituisce lo stato locale dei nodi `Tailscale` (`tailscale status --json`). */
    pub fn get_tailscale_status(&self) -> ecosystem_connectors::TailscaleStatusSummary {
        ecosystem_connectors::probe_tailscale_cli_status()
    }

    /** Restituisce l'ultimo percorso Vault Obsidian salvato. */
    pub fn get_obsidian_vault_path(&self) -> String {
        ecosystem_connectors::get_obsidian_vault_path(&self.store)
    }

    /** Salva il percorso Vault Obsidian in `kv_meta`. */
    pub fn save_obsidian_vault_path(&self, path: &str) -> AtlasResult<()> {
        ecosystem_connectors::save_obsidian_vault_path(&self.store, path)
    }

    /** Restituisce l'URL base dell'istanza `SearXNG` configurata. */
    pub fn get_searxng_url(&self) -> String {
        selfhost_integrations::get_searxng_url(&self.store)
    }

    /** Restituisce lo stato booleano (`saved`) delle chiavi Vault per `mistral` e `github_models`. */
    pub fn get_extra_ai_keys_status(&self) -> std::collections::HashMap<String, bool> {
        let mut out = std::collections::HashMap::new();
        for def in selfhost_integrations::EXTRA_AI_PROVIDERS {
            let saved = self
                .store
                .get_secret(def.vault_key)
                .map(|k| !k.trim().is_empty())
                .unwrap_or(false);
            out.insert(def.id.to_string(), saved);
        }
        out
    }

    /** Salva o rimuove nel Vault AES-256-GCM una chiave API per `mistral` o `github_models`. */
    pub fn save_extra_ai_key(&self, provider_id: &str, api_key: &str) -> AtlasResult<bool> {
        let def = selfhost_integrations::EXTRA_AI_PROVIDERS
            .iter()
            .find(|p| p.id == provider_id.trim())
            .ok_or_else(|| AtlasError::Messaggio(format!("Provider extra '{provider_id}' non valido.")))?;
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            let _ = self.store.delete_secret(def.vault_key);
            return Ok(false);
        }
        self.store.save_secret(def.vault_key, trimmed)?;
        Ok(true)
    }

    /** Salva o disattiva l'URL base dell'istanza `SearXNG`. */
    pub fn save_searxng_url(&self, raw_url: &str) -> AtlasResult<String> {
        selfhost_integrations::save_searxng_url(&self.store, raw_url)
    }

    /** Ispeziona una directory locale verificando se è un vault `Obsidian` valido e elencando le note. */
    pub fn inspect_obsidian_vault(&self, path: &str) -> (bool, Vec<ecosystem_connectors::ObsidianNoteEntry>) {
        let p = std::path::Path::new(path.trim());
        let valid = ecosystem_connectors::is_obsidian_vault(p);
        let notes = if valid {
            ecosystem_connectors::list_obsidian_notes(p, 12)
        } else {
            Vec::new()
        };
        (valid, notes)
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

    /// Restituisce lo snapshot istantaneo di CPU, RAM, disco principale e uptime.
    pub fn get_stats(&self) -> SystemStats {
        self.sistema.ottieni_stato()
    }

    /// Restituisce il profilo completo del dispositivo e l'elenco delle app rilevate.
    pub fn get_device_profile(&self, force_refresh: bool) -> DeviceProfile {
        self.sistema.ottieni_profilo_dispositivo(force_refresh)
    }

    /// Aggiorna il contesto dispositivo con i metadati e le app inviate dal client nativo.
    pub fn sync_device_context(&self, ov: DeviceContextOverride) -> DeviceProfile {
        self.sistema.aggiorna_contesto_dispositivo(ov);
        self.sistema.ottieni_profilo_dispositivo(false)
    }

    /// Avvia un'applicazione di sistema o installata sul dispositivo (o delega su Android).
    pub fn launch_app(&self, query: &str) -> LaunchAppResponse {
        self.sistema.avvia_app(query)
    }

    /// Recupera il meteo corrente e le previsioni 3 giorni e aggiorna le abitudini locali
    /// registrando la città rilevata quando `data.ok == true`.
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

    /// Restituisce l'elenco delle voci TTS supportate insieme alla voce attualmente selezionata.
    pub fn get_voices(&self) -> VoicesPayload {
        let current = normalize_voice_id(&self.store.impostazioni().voce);
        VoicesPayload {
            voices: ottieni_voci_disponibili(),
            current,
        }
    }

    /// Normalizza e salva nelle impostazioni persistenti la voce TTS scelta dall'utente.
    pub fn select_voice(&self, voice_id: &str) -> SelectVoiceResponse {
        let normalized = normalize_voice_id(voice_id);
        self.store
            .aggiorna_impostazioni(&json!({ "voce": normalized }));
        SelectVoiceResponse {
            ok: true,
            current: normalized,
        }
    }

    /// Sintetizza un testo in audio WAV con fallback trasparente cloud → locale.
    ///
    /// Flusso decisionale:
    /// 1. Prova la generazione cloud tramite il provider AI attivo (`ai.genera_audio`).
    /// 2. Se fallisce (offline, quota esaurita o nessuna chiave), tenta automaticamente il motore
    ///    TTS locale gratuito (`Kokoro` HTTP o `Piper` CLI) se abilitato nella configurazione voce locale.
    /// 3. Se anche il motore locale non è disponibile, propaga l'errore cloud originario (`cloud_err`),
    ///    più informativo per l'utente (es. chiave mancante o errore HTTP).
    pub async fn synthesize_tts(&self, text: &str, voice_id: Option<&str>) -> AtlasResult<Vec<u8>> {
        // Risolve la voce effettiva in anticipo per mantenerla coerente anche sul fallback locale.
        let effective_voice = voice_id
            .map(normalize_voice_id)
            .unwrap_or_else(|| normalize_voice_id(&self.store.impostazioni().voce));

        match self.ai.genera_audio(&self.store, text, voice_id).await {
            Ok(wav) => Ok(wav),
            Err(cloud_err) => {
                // Fallback automatico TTS locale gratuito (Kokoro HTTP / Piper CLI) se abilitato
                match self
                    .local_voice
                    .synthesize_local_tts(&self.store, text, &effective_voice)
                    .await
                {
                    Ok(local_wav) => Ok(local_wav),
                    Err(_) => Err(cloud_err),
                }
            }
        }
    }

    /// Verifica la disponibilità dei motori vocali locali offline (`Whisper` STT / `Piper` / `Kokoro`).
    pub async fn get_local_voice_status(&self) -> LocalVoiceStatus {
        self.local_voice.probe_status(&self.store).await
    }

    /// Salva la configurazione dei motori vocali locali offline in SQLite (`kv_meta`).
    pub async fn save_local_voice_config(&self, config: LocalVoiceConfig) -> AtlasResult<LocalVoiceStatus> {
        self.local_voice.save_config(&self.store, config)?;
        Ok(self.local_voice.probe_status(&self.store).await)
    }

    /// Scarica in streaming un modello vocale gratuito allowlisted (`whisper_*` / `piper_*`).
    pub async fn download_local_voice_model(&self, model_id: &str) -> AtlasResult<LocalVoiceStatus> {
        self.local_voice.download_model(&self.store, model_id).await
    }

    /// Scarica ed estrae in `voice_bin/` un motore vocale gratuito ufficiale (`whisper` / `piper`).
    pub async fn install_local_voice_engine(&self, engine: &str) -> AtlasResult<LocalVoiceStatus> {
        self.local_voice.install_engine(&self.store, engine).await
    }

    /// Crea (se mancanti) le cartelle `voice_models/` e `voice_bin/` e restituisce `voice_models/`.
    pub fn ensure_voice_models_dir(&self) -> AtlasResult<std::path::PathBuf> {
        crate::local_voice::ensure_voice_dirs(&self.store)
    }

    /// Trascrive un file audio (base64 o data URL) tramite `Whisper` locale (HTTP o CLI).
    ///
    /// Se la stringa contiene il prefisso `data:audio/...;base64,`, isola la parte codificata
    /// prima del decode Base64; in caso di payload corrotto restituisce `ok = false` senza panici.
    pub async fn transcribe_local_audio(
        &self,
        audio_base64: &str,
        filename: Option<&str>,
        language: Option<&str>,
    ) -> LocalSttResult {
        use base64::engine::general_purpose::STANDARD as BASE64_STD;
        use base64::Engine as _;

        // Elimina l'eventuale intestazione data URL (`data:mime;base64,`) prima della decodifica.
        let raw = audio_base64
            .split_once(',')
            .map(|(_, b)| b)
            .unwrap_or(audio_base64)
            .trim();
        let bytes = match BASE64_STD.decode(raw) {
            Ok(b) => b,
            Err(e) => {
                return LocalSttResult {
                    ok: false,
                    language: language.unwrap_or("it").to_string(),
                    error: Some(format!("Audio base64 non valido: {e}")),
                    ..Default::default()
                };
            }
        };
        self.local_voice
            .transcribe_audio_bytes(
                &self.store,
                &bytes,
                filename.unwrap_or("recording.wav"),
                language.unwrap_or("it"),
            )
            .await
    }

    /// Restituisce tutte le notifiche di sistema correnti calcolando la presenza di chiavi AI.
    pub fn get_notifications(&self) -> NotifichePayload {
        self.notifiche.ottieni(self.store.has_any_provider_key())
    }

    /// Svuota le notifiche visibili marcando come letto l'avviso sintetico di chiavi offline.
    pub fn clear_notifications(&self) -> NotifichePayload {
        self.notifiche.pulisci(self.store.has_any_provider_key())
    }

    // ------------------------------------------------------------------------
    // 2.6 Modalità Rapida: Hotkey, Quick Ask e Android Auto
    // ------------------------------------------------------------------------

    /// Restituisce la configurazione attuale della scorciatoia globale senza I/O di rete.
    pub fn hotkey_config(&self) -> (bool, String) {
        let imp = self.store.impostazioni();
        (imp.hotkey_attiva, imp.hotkey_combo)
    }

    /// Aggiorna stato di attivazione e combinazione della scorciatoia globale su SQLite.
    ///
    /// Chiamato dal menu System Tray Desktop quando l'utente abilita/disabilita
    /// la scorciatoia direttamente fuori dalla WebView.
    pub fn set_hotkey_config(&self, enabled: bool, combo: &str) {
        let clean = if combo.trim().is_empty() {
            crate::types::DEFAULT_HOTKEY_COMBO
        } else {
            combo.trim()
        };
        let _ = self.store.aggiorna_impostazioni(&serde_json::json!({
            "hotkey_attiva": enabled,
            "hotkey_combo": clean,
        }));
    }

    /// Azzera la cache dei modelli e lo stato offline per un riavvio logico pulito.
    pub async fn reset_caches(&self) {
        self.modelli.reset_cache().await;
        self.notifiche.reset_stato_ai();
    }

    /// Esegue una domanda sincrona (usata da Android Auto, Vega OS e FFI) raccogliendo lo stream finale.
    ///
    /// Aggrega i chunk `"delta"` in un buffer locale come fallback nel caso in cui l'evento `"done"`
    /// non riporti esplicitamente il campo `risposta`.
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

    /// Compone le schede essenziali, proattive e sicure alla guida per Android Auto / modalità auto.
    ///
    /// Limita rigorosamente l'output a **6 schede** (`truncate(6)`) dando priorità agli alert
    /// proattivi (max 2), al briefing giornaliero, allo stato ATLAS/meteo/telemetria, alla
    /// domotica (se configurata) e agli ultimi 3 appunti.
    pub fn get_car_cards(&self) -> CarCardsPayload {
        let has_key = self.store.has_any_ai_backend();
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

        let sh_cfg = self.smarthome.get_config(&self.store);
        if sh_cfg.enabled || !sh_cfg.ha_url.trim().is_empty() || !sh_cfg.hue_bridge_ip.trim().is_empty()
        {
            // Riepilogo sincrono rapido consumi/oggi dall'ultimo ledger energetico (Fase 38).
            let sh_sub = self
                .store
                .get_meta_value("smarthome_energy_ledger_v1")
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                .and_then(|v| {
                    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                    let wh = v
                        .pointer(&format!("/daily/{today}/wh"))
                        .and_then(|x| x.as_f64())
                        .unwrap_or(0.0);
                    let peak = v
                        .pointer(&format!("/daily/{today}/peak_watts"))
                        .and_then(|x| x.as_f64())
                        .unwrap_or(0.0);
                    if wh > 0.0 || peak > 0.0 {
                        Some(format!(
                            "Oggi: {:.2} kWh · Picco: {:.0} W (soglia {} W)",
                            wh / 1000.0,
                            peak,
                            sh_cfg.power_limit_watts
                        ))
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| "Controlla luci, prese o avvia scene di casa in sicurezza".to_string());
            cards.push(CarCardItem {
                id: "domotica-guida".to_string(),
                titolo: "Domotica Casa".to_string(),
                sottotitolo: sh_sub,
                prompt: Some(
                    "Qual è lo stato attuale dei miei dispositivi domestici, dei consumi kWh e delle scene?"
                        .to_string(),
                ),
            });
        }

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

    // ------------------------------------------------------------------------
    // 2.7 Produttività: Visione Webcam/Schermo, Clipboard Intelligente e Snippet
    // ------------------------------------------------------------------------

    /// Helper interno condiviso tra analisi immagine esplicita e cattura schermo.
    ///
    /// Sanitizza il payload base64, verifica la disponibilità di almeno una chiave AI Vision
    /// e, se `save_as_note == true`, archivia un estratto (max 900 caratteri) negli appunti.
    async fn run_vision_analysis(
        &self,
        raw_b64: &str,
        fallback_mime: &str,
        mode: &str,
        prompt: Option<&str>,
        save_as_note: bool,
        screenshot_preview: Option<String>,
    ) -> ImageAnalysisResult {
        let (clean_b64, mime_type) = sanitize_image_base64(raw_b64, fallback_mime);
        let clean_mode = if mode.trim().is_empty() {
            "general".to_string()
        } else {
            mode.trim().to_string()
        };

        if clean_b64.is_empty() {
            return ImageAnalysisResult {
                ok: false,
                mode: clean_mode,
                mime_type,
                analysis: String::new(),
                saved_as_note: false,
                note_id: None,
                screenshot_preview,
                message: "Nessuna immagine valida ricevuta per l'analisi.".to_string(),
            };
        }

        if !self.store.has_any_provider_key() {
            return ImageAnalysisResult {
                ok: false,
                mode: clean_mode,
                mime_type,
                analysis: String::new(),
                saved_as_note: false,
                note_id: None,
                screenshot_preview,
                message: "Configura almeno una API Key Vision in ☰ → Chiavi AI.".to_string(),
            };
        }

        let full_prompt = self.productivity.vision_prompt_for_mode(&clean_mode, prompt);
        match self
            .ai
            .analizza_immagine(
                &self.store,
                &self.modelli,
                &self.notifiche,
                &clean_b64,
                &mime_type,
                &full_prompt,
            )
            .await
        {
            Ok(analysis) => {
                let mut note_id = None;
                let mut saved = false;
                if save_as_note && !analysis.trim().is_empty() {
                    let snippet = truncate_chars(analysis.trim(), 900);
                    let fact = self
                        .store
                        .aggiungi_fatto(&format!("[Visione {clean_mode}] {snippet}"));
                    note_id = Some(fact.id);
                    saved = true;
                }
                ImageAnalysisResult {
                    ok: true,
                    mode: clean_mode,
                    mime_type,
                    analysis,
                    saved_as_note: saved,
                    note_id,
                    screenshot_preview,
                    message: "Analisi visiva completata.".to_string(),
                }
            }
            Err(e) => ImageAnalysisResult {
                ok: false,
                mode: clean_mode,
                mime_type,
                analysis: String::new(),
                saved_as_note: false,
                note_id: None,
                screenshot_preview,
                message: format!("Analisi visiva non riuscita: {e}"),
            },
        }
    }

    /** Analizza un fotogramma webcam o un'immagine base64 tramite il provider AI Vision attivo. */
    pub async fn analyze_image(
        &self,
        image_b64: &str,
        mime_type: &str,
        mode: &str,
        prompt: Option<&str>,
        save_as_note: bool,
    ) -> ImageAnalysisResult {
        self.run_vision_analysis(image_b64, mime_type, mode, prompt, save_as_note, None)
            .await
    }

    /** Cattura lo schermo corrente e lo analizza con modalità OCR, debug errori o estrazione tabelle. */
    pub async fn analyze_screen_context(
        &self,
        mode: &str,
        prompt: Option<&str>,
        save_as_note: bool,
    ) -> ImageAnalysisResult {
        match self.device_control.capture_screenshot(&self.store) {
            Ok((shot, Some(b64))) => {
                self.run_vision_analysis(
                    &b64,
                    "image/png",
                    mode,
                    prompt,
                    save_as_note,
                    shot.data_url_preview,
                )
                .await
            }
            Ok((shot, None)) => ImageAnalysisResult {
                ok: false,
                mode: mode.trim().to_string(),
                mime_type: "image/png".to_string(),
                analysis: String::new(),
                saved_as_note: false,
                note_id: None,
                screenshot_preview: shot.data_url_preview,
                message: shot.message,
            },
            Err(e) => ImageAnalysisResult {
                ok: false,
                mode: mode.trim().to_string(),
                mime_type: "image/png".to_string(),
                analysis: String::new(),
                saved_as_note: false,
                note_id: None,
                screenshot_preview: None,
                message: format!("Cattura schermo non riuscita: {e}"),
            },
        }
    }

    /** Legge in modo sicuro il testo attualmente presente negli appunti di sistema. */
    pub fn read_clipboard(&self) -> ClipboardTextResult {
        self.productivity.read_system_clipboard()
    }

    /** Elabora il testo copiato (riassunto, traduzione, correzione, codice) o lo salva come appunto. */
    pub async fn process_clipboard(
        &self,
        text: &str,
        action: &str,
        custom_prompt: Option<&str>,
        save_as_note: bool,
    ) -> ClipboardProcessResult {
        let trimmed = text.trim();
        let clean_action = if action.trim().is_empty() {
            "summarize".to_string()
        } else {
            action.trim().to_lowercase()
        };
        let source_chars = trimmed.chars().count();
        if trimmed.is_empty() {
            return ClipboardProcessResult {
                ok: false,
                action: clean_action,
                source_chars: 0,
                output: String::new(),
                saved_note_id: None,
                message: "Inserisci o leggi un testo dagli appunti prima di elaborarlo.".to_string(),
            };
        }

        if clean_action == "save_note" {
            let clipped = truncate_chars(trimmed, 1200);
            let fact = self.store.aggiungi_fatto(&format!("[Appunti] {clipped}"));
            return ClipboardProcessResult {
                ok: true,
                action: clean_action,
                source_chars,
                output: clipped,
                saved_note_id: Some(fact.id),
                message: "Testo salvato direttamente negli appunti ATLAS.".to_string(),
            };
        }

        if !self.store.has_any_provider_key() {
            return ClipboardProcessResult {
                ok: false,
                action: clean_action,
                source_chars,
                output: String::new(),
                saved_note_id: None,
                message: "Configura almeno una API Key in ☰ → Chiavi AI per elaborare gli appunti."
                    .to_string(),
            };
        }

        let prompt = self
            .productivity
            .build_clipboard_prompt(trimmed, &clean_action, custom_prompt);
        match self
            .ai
            .completa_prompt_breve(
                &self.store,
                &self.modelli,
                &self.notifiche,
                "Sei ATLAS, assistente di produttività personale. Esegui in modo preciso e conciso l'operazione richiesta sugli appunti.",
                &prompt,
            )
            .await
        {
            Ok(output) => {
                let mut saved_note_id = None;
                if save_as_note && !output.trim().is_empty() {
                    let fact = self.store.aggiungi_fatto(&format!(
                        "[Clipboard {clean_action}] {}",
                        truncate_chars(output.trim(), 900)
                    ));
                    saved_note_id = Some(fact.id);
                }
                ClipboardProcessResult {
                    ok: true,
                    action: clean_action,
                    source_chars,
                    output,
                    saved_note_id,
                    message: "Appunti elaborati con successo.".to_string(),
                }
            }
            Err(e) => ClipboardProcessResult {
                ok: false,
                action: clean_action,
                source_chars,
                output: String::new(),
                saved_note_id: None,
                message: format!("Elaborazione appunti fallita: {e}"),
            },
        }
    }

    /** Elenca tutti gli snippet e template riutilizzabili salvati in SQLite. */
    pub fn list_snippets(&self) -> Vec<SnippetTemplate> {
        self.productivity.list_snippets(&self.store)
    }

    /** Crea o aggiorna uno snippet personalizzato nel catalogo locale. */
    pub fn upsert_snippet(
        &self,
        id: Option<&str>,
        title: &str,
        category: &str,
        trigger: &str,
        body: &str,
    ) -> AtlasResult<Vec<SnippetTemplate>> {
        self.productivity
            .upsert_snippet(&self.store, id, title, category, trigger, body)
    }

    /** Rimuove uno snippet dal catalogo locale per ID. */
    pub fn delete_snippet(&self, id: &str) -> AtlasResult<Vec<SnippetTemplate>> {
        self.productivity.delete_snippet(&self.store, id)
    }

    /** Compila un template tramite segnaposto deterministici e, se richiesto, lo rifinisce con l'AI. */
    pub async fn generate_snippet(
        &self,
        template_id_or_trigger: &str,
        notes: &str,
        subject: Option<&str>,
        use_ai: bool,
    ) -> SnippetGenerateResult {
        let Some(tpl) = self
            .productivity
            .find_snippet(&self.store, template_id_or_trigger)
        else {
            return SnippetGenerateResult {
                ok: false,
                template_id: template_id_or_trigger.to_string(),
                template_title: String::new(),
                rendered: String::new(),
                used_ai: false,
                message: "Template o keyword non trovati.".to_string(),
            };
        };

        let deterministic = self
            .productivity
            .render_template_deterministic(&tpl, notes, subject);

        if !use_ai || !self.store.has_any_provider_key() {
            let msg = if use_ai {
                "Nessuna API Key AI configurata: compilazione deterministica completata.".to_string()
            } else {
                "Snippet compilato istantaneamente.".to_string()
            };
            return SnippetGenerateResult {
                ok: true,
                template_id: tpl.id,
                template_title: tpl.title,
                rendered: deterministic,
                used_ai: false,
                message: msg,
            };
        }

        let ai_prompt =
            self.productivity
                .build_snippet_ai_prompt(&tpl, notes, subject, &deterministic);
        match self
            .ai
            .completa_prompt_breve(
                &self.store,
                &self.modelli,
                &self.notifiche,
                "Sei ATLAS: redigi risposte rapide, email e documenti tecnici chiari in italiano basandoti esclusivamente sui dati forniti.",
                &ai_prompt,
            )
            .await
        {
            Ok(ai_text) => SnippetGenerateResult {
                ok: true,
                template_id: tpl.id,
                template_title: tpl.title,
                rendered: ai_text,
                used_ai: true,
                message: "Snippet generato e rifinito con l'AI.".to_string(),
            },
            Err(_) => SnippetGenerateResult {
                ok: true,
                template_id: tpl.id,
                template_title: tpl.title,
                rendered: deterministic,
                used_ai: false,
                message: "Provider AI non raggiungibile: usata la compilazione rapida locale."
                    .to_string(),
            },
        }
    }

    // ------------------------------------------------------------------------
    // 2.8 Routine Contestuali, Modalità Focus e Notifiche Intelligenti
    // ------------------------------------------------------------------------

    /// Restituisce la panoramica unificata di routine, Focus, report 7 giorni e digest notifiche.
    pub fn get_routines_focus_overview(&self) -> RoutinesFocusOverview {
        let notifs = self.get_notifications();
        let top_topics = self.proactive.get_state(&self.store).habits.top_topics;
        RoutinesFocusOverview {
            routines: self.routines.list_routines(&self.store),
            focus: self.routines.get_focus_state(&self.store),
            weekly_report: self.routines.build_weekly_report(&self.store, top_topics),
            notif_filter: self.routines.get_notif_filter(&self.store),
            notif_digest: self
                .routines
                .build_notification_digest(&self.store, &notifs.items),
        }
    }

    /** Crea o aggiorna una routine contestuale e restituisce la lista aggiornata. */
    pub fn upsert_routine(&self, rule: RoutineRule) -> AtlasResult<Vec<RoutineRule>> {
        self.routines.upsert_routine(&self.store, rule)
    }

    /** Elimina una routine per ID e restituisce la lista aggiornata. */
    pub fn delete_routine(&self, id: &str) -> AtlasResult<Vec<RoutineRule>> {
        self.routines.delete_routine(&self.store, id)
    }

    /// Esegue in sequenza tutte le azioni di una routine contestuale per ID.
    ///
    /// Supporta `set_focus`, `set_notif_mode`, `launch_app` (gestendo la delega client mobile),
    /// `smarthome_scene`, `set_brightness` e `chat_prompt`. Aggiorna il timestamp di esecuzione
    /// al termine del ciclo anche se un singolo step restituisce un avviso non fatale.
    pub async fn run_routine(&self, id: &str) -> RoutineRunResult {
        let items = self.routines.list_routines(&self.store);
        let Some(rule) = items.into_iter().find(|r| r.id == id.trim()) else {
            return RoutineRunResult {
                ok: false,
                routine_id: id.to_string(),
                routine_name: String::new(),
                executed_steps: Vec::new(),
                pending_prompts: Vec::new(),
                delegated_apps: Vec::new(),
                message: "Routine non trovata.".to_string(),
            };
        };

        let mut executed_steps = Vec::new();
        let mut pending_prompts = Vec::new();
        let mut delegated_apps = Vec::new();

        for action in &rule.actions {
            match action.kind.trim().to_lowercase().as_str() {
                "set_focus" => {
                    if action.target.eq_ignore_ascii_case("stop") {
                        let completed = action.value.as_deref() == Some("true");
                        if self.routines.stop_focus_session(&self.store, completed).is_ok() {
                            executed_steps.push("Sessione Focus terminata.".to_string());
                        }
                    } else {
                        let mins = action
                            .value
                            .as_deref()
                            .and_then(|v| v.trim().parse::<u32>().ok())
                            .unwrap_or(25);
                        if self
                            .routines
                            .start_focus_session(&self.store, &action.target, &rule.name, mins, true)
                            .is_ok()
                        {
                            executed_steps.push(format!("Focus avviato ({mins} min)."));
                        }
                    }
                }
                "set_notif_mode" => {
                    let mut cfg = self.routines.get_notif_filter(&self.store);
                    cfg.mode = action.target.clone();
                    if let Ok(saved) = self.routines.save_notif_filter(&self.store, cfg) {
                        executed_steps.push(format!("Filtro notifiche -> {}.", saved.mode));
                    }
                }
                "launch_app" => {
                    let launch = self.launch_app(&action.target);
                    if launch.delegated_to_client {
                        delegated_apps.push(launch.app_name.clone());
                        executed_steps.push(format!("Richiesta apertura app client: {}.", launch.app_name));
                    } else {
                        executed_steps.push(launch.message);
                    }
                }
                "smarthome_scene" => {
                    match self.run_smarthome_scene(&action.target, true).await {
                        Ok(res) => executed_steps.push(res.message),
                        Err(e) => executed_steps.push(format!("Scena domotica: {e}")),
                    }
                }
                "set_brightness" => {
                    let lvl = action
                        .value
                        .as_deref()
                        .unwrap_or(&action.target)
                        .trim()
                        .parse::<u8>()
                        .unwrap_or(70);
                    match self.set_screen_brightness(lvl) {
                        Ok(res) => executed_steps.push(res.message),
                        Err(e) => executed_steps.push(format!("Luminosità: {e}")),
                    }
                }
                "chat_prompt" => {
                    let p = action.target.trim();
                    if !p.is_empty() {
                        pending_prompts.push(p.to_string());
                        executed_steps.push("Prompt operativo inviato alla chat.".to_string());
                    }
                }
                other => {
                    executed_steps.push(format!("Azione '{other}' ignorata."));
                }
            }
        }

        let _ = self.routines.mark_routine_triggered(&self.store, &rule.id);

        RoutineRunResult {
            ok: true,
            routine_id: rule.id,
            routine_name: rule.name.clone(),
            executed_steps,
            pending_prompts,
            delegated_apps,
            message: format!("Routine '{}' eseguita con successo.", rule.name),
        }
    }

    /// Valuta ed esegue le routine automatiche corrispondenti a orario, geofence, meteo o evento corrente.
    ///
    /// Riutilizza la cache meteo SQLite fresca entro 1 ora (`3600 s`) per valutare eventuali
    /// trigger condizionati dal meteo senza effettuare chiamate HTTP aggiuntive.
    pub async fn evaluate_context_routines(
        &self,
        lat: Option<f64>,
        lon: Option<f64>,
        event_kind: Option<&str>,
    ) -> Vec<RoutineRunResult> {
        let cached_weather = self.meteo.cached_weather_if_fresh(&self.store, 3600);
        let due = self.routines.find_due_routines_multi(
            &self.store,
            chrono::Local::now(),
            lat,
            lon,
            event_kind,
            cached_weather.as_ref(),
            None,
        );
        let mut results = Vec::new();
        for rule in due {
            results.push(self.run_routine(&rule.id).await);
        }
        results
    }

    /** Avvia manualmente una sessione Focus con durata personalizzata. */
    pub fn start_focus_session(
        &self,
        mode: &str,
        label: &str,
        duration_minutes: u32,
        silence_notifications: bool,
    ) -> AtlasResult<FocusSessionState> {
        self.routines
            .start_focus_session(&self.store, mode, label, duration_minutes, silence_notifications)
    }

    /** Completa o interrompe la sessione Focus attiva. */
    pub fn stop_focus_session(&self, completed: bool) -> AtlasResult<FocusSessionState> {
        self.routines.stop_focus_session(&self.store, completed)
    }

    /** Salva le impostazioni del filtro notifiche intelligenti. */
    pub fn save_notification_filter(
        &self,
        config: NotificationFilterConfig,
    ) -> AtlasResult<NotificationFilterConfig> {
        self.routines.save_notif_filter(&self.store, config)
    }

    // ------------------------------------------------------------------------
    // 2.9 Memoria Semantica Trasversale, Riunioni e Messaggistica
    // ------------------------------------------------------------------------

    /// Esegue ricerca trasversale su appunti, chat, riunioni, file locali ed email Workspace
    /// con eventuale sintesi AI (e fallback automatico elenco locale offline).
    pub async fn query_semantic_memory(
        &self,
        query: &str,
        include_workspace: bool,
        use_ai: bool,
    ) -> SemanticQueryResult {
        let q = query.trim();
        if q.is_empty() {
            return SemanticQueryResult {
                ok: false,
                query: String::new(),
                hits: Vec::new(),
                sources_scanned: Vec::new(),
                synthesized_answer: String::new(),
                used_ai: false,
                message: "Inserisci una domanda o parole chiave per interrogare la memoria.".to_string(),
            };
        }

        let emails = if include_workspace {
            self.workspace
                .get_overview(&self.store, &self.cloud_sync)
                .await
                .recent_emails
        } else {
            Vec::new()
        };

        let (hits, sources_scanned) = self.knowledge_comms.search_cross_memory(
            &self.store,
            &self.device_control,
            &emails,
            q,
            15,
        );

        if hits.is_empty() {
            return SemanticQueryResult {
                ok: true,
                query: q.to_string(),
                hits,
                sources_scanned,
                synthesized_answer:
                    "Nessuna corrispondenza trovata tra appunti, chat, riunioni, file o email per questa richiesta."
                        .to_string(),
                used_ai: false,
                message: "Ricerca completata senza risultati rilevanti.".to_string(),
            };
        }

        if !use_ai || !self.store.has_any_provider_key() {
            let lines: Vec<String> = hits
                .iter()
                .take(4)
                .map(|h| format!("• [{}] {} — {}", h.source_kind, h.title, h.snippet))
                .collect();
            return SemanticQueryResult {
                ok: true,
                query: q.to_string(),
                hits,
                sources_scanned,
                synthesized_answer: lines.join("\n"),
                used_ai: false,
                message: "Ricerca semantica locale completata.".to_string(),
            };
        }

        let prompt = self.knowledge_comms.build_semantic_ai_prompt(q, &hits);
        match self
            .ai
            .completa_prompt_breve(
                &self.store,
                &self.modelli,
                &self.notifiche,
                "Sei ATLAS: rispondi in italiano sintetizzando con precisione i dati provenienti da fonti personali multiple.",
                &prompt,
            )
            .await
        {
            Ok(ans) => SemanticQueryResult {
                ok: true,
                query: q.to_string(),
                hits,
                sources_scanned,
                synthesized_answer: ans,
                used_ai: true,
                message: "Sintesi semantica trasversale completata.".to_string(),
            },
            Err(_) => {
                let fallback: Vec<String> = hits
                    .iter()
                    .take(4)
                    .map(|h| format!("• [{}] {} — {}", h.source_kind, h.title, h.snippet))
                    .collect();
                SemanticQueryResult {
                    ok: true,
                    query: q.to_string(),
                    hits,
                    sources_scanned,
                    synthesized_answer: fallback.join("\n"),
                    used_ai: false,
                    message: "Sintesi AI non disponibile: mostrati i risultati locali più rilevanti."
                        .to_string(),
                }
            }
        }
    }

    /** Elenca tutte le riunioni e note vocali sintetizzate salvate in SQLite. */
    pub fn list_meetings(&self) -> Vec<MeetingRecord> {
        self.knowledge_comms.list_meetings(&self.store)
    }

    /// Sintetizza la trascrizione di una riunione estraendo sommario, decisioni e punti d'azione.
    ///
    /// Prova prima l'estrazione JSON strutturata tramite provider AI (se `use_ai` e chiave valida);
    /// in caso di fallimento, assenza chiave o JSON invalido ripiega sull'estrattore deterministico
    /// offline `extract_meeting_structure_offline`.
    pub async fn analyze_meeting_transcript(
        &self,
        title: &str,
        transcript: &str,
        duration_sec: u64,
        use_ai: bool,
    ) -> AtlasResult<MeetingRecord> {
        if transcript.trim().is_empty() {
            return Err(AtlasError::Messaggio(
                "Inserisci o detta il testo della riunione prima di analizzare.".to_string(),
            ));
        }

        let mut parsed = None;
        if use_ai && self.store.has_any_provider_key() {
            let prompt = self
                .knowledge_comms
                .build_meeting_ai_prompt(title, transcript);
            if let Ok(raw) = self
                .ai
                .completa_prompt_breve(
                    &self.store,
                    &self.modelli,
                    &self.notifiche,
                    "Sei ATLAS: estrai verbali strutturati di riunioni esclusivamente in formato JSON valido.",
                    &prompt,
                )
                .await
            {
                parsed = self.knowledge_comms.parse_meeting_ai_json(&raw);
            }
        }

        let (summary, decisions, actions) = parsed
            .unwrap_or_else(|| extract_meeting_structure_offline(title, transcript));

        self.knowledge_comms.save_meeting_record(
            &self.store,
            title,
            transcript,
            duration_sec,
            summary,
            decisions,
            actions,
        )
    }

    /** Rimuove un verbale di riunione salvato per ID. */
    pub fn delete_meeting(&self, id: &str) -> AtlasResult<Vec<MeetingRecord>> {
        self.knowledge_comms.delete_meeting(&self.store, id)
    }

    /** Esporta un punto d'azione di una riunione negli Appunti ATLAS o come Task Workspace. */
    pub async fn export_meeting_action(
        &self,
        meeting_id: &str,
        action_id: &str,
        target: &str,
    ) -> MeetingExportResult {
        let Some((mtg, act)) = self
            .knowledge_comms
            .find_meeting_action(&self.store, meeting_id, action_id)
        else {
            return MeetingExportResult {
                ok: false,
                meeting_id: meeting_id.to_string(),
                action_id: action_id.to_string(),
                target: target.to_string(),
                message: "Punto d'azione o riunione non trovati.".to_string(),
            };
        };

        if target == "workspace_task" {
            let pending = PendingAction {
                id: format!("mtg-task-{action_id}"),
                kind: "task_create".to_string(),
                title: format!("Task da riunione: {}", mtg.title),
                summary: act.text.clone(),
                payload: json!({
                    "provider": "auto",
                    "title": act.text,
                    "notes": format!("Estratto da '{}' ({})", mtg.title, mtg.created_at),
                }),
            };
            return match self.execute_workspace_action(&pending).await {
                Ok(res) => {
                    let _ = self.knowledge_comms.mark_action_exported(
                        &self.store,
                        meeting_id,
                        action_id,
                        "workspace_task",
                    );
                    MeetingExportResult {
                        ok: res.ok,
                        meeting_id: meeting_id.to_string(),
                        action_id: action_id.to_string(),
                        target: "workspace_task".to_string(),
                        message: res.message,
                    }
                }
                Err(e) => MeetingExportResult {
                    ok: false,
                    meeting_id: meeting_id.to_string(),
                    action_id: action_id.to_string(),
                    target: "workspace_task".to_string(),
                    message: format!("Esportazione Workspace non riuscita: {e}"),
                },
            };
        }

        let due = if act.due_hint.is_empty() {
            String::new()
        } else {
            format!(" ({})", act.due_hint)
        };
        let _ = self
            .store
            .aggiungi_fatto(&format!("[Azione · {}] {}{}", mtg.title, act.text, due));
        let _ = self
            .knowledge_comms
            .mark_action_exported(&self.store, meeting_id, action_id, "note");
        MeetingExportResult {
            ok: true,
            meeting_id: meeting_id.to_string(),
            action_id: action_id.to_string(),
            target: "note".to_string(),
            message: "Punto d'azione salvato negli Appunti ATLAS.".to_string(),
        }
    }

    /** Restituisce stato pubblico di configurazione, contatti e inbox messaggistica. */
    pub fn get_messaging_state(&self) -> MessagingState {
        self.knowledge_comms.get_messaging_state(&self.store)
    }

    /** Salva impostazioni Telegram/WhatsApp (token Bot cifrato nel Vault). */
    pub fn save_messaging_config(&self, patch: MessagingConfigPatch) -> AtlasResult<MessagingState> {
        self.knowledge_comms
            .update_messaging_config(&self.store, patch)
    }

    /** Crea o aggiorna un contatto rapido Telegram/WhatsApp. */
    pub fn upsert_messaging_contact(
        &self,
        contact: MessagingContact,
    ) -> AtlasResult<Vec<MessagingContact>> {
        self.knowledge_comms.upsert_contact(&self.store, contact)
    }

    /** Elimina un contatto rapido per ID. */
    pub fn delete_messaging_contact(&self, id: &str) -> AtlasResult<Vec<MessagingContact>> {
        self.knowledge_comms.delete_contact(&self.store, id)
    }

    /** Sincronizza l'inbox Telegram tramite Bot API gratuita `getUpdates`. */
    pub async fn sync_telegram_inbox(&self) -> AtlasResult<MessagingState> {
        self.knowledge_comms.sync_telegram_inbox(&self.store).await
    }

    /** Prepara o invia un messaggio rapido Telegram/WhatsApp con conferma esplicita. */
    pub async fn send_quick_message(
        &self,
        channel: &str,
        recipient: &str,
        text: &str,
        confirmed: bool,
    ) -> SendMessageResult {
        self.knowledge_comms
            .send_quick_message(&self.store, channel, recipient, text, confirmed)
            .await
    }

    // ------------------------------------------------------------------------
    // 2.10 Manutenzione Proattiva PC, Rete/VPN, Dev/Git e Automazione Browser
    // ------------------------------------------------------------------------

    /// Analizza le cartelle autorizzate rilevando file duplicati e file di grandi dimensioni
    /// (soglia predefinita: `50 MB`).
    pub fn scan_pc_maintenance(&self, min_size_mb: Option<u64>) -> PcMaintenanceReport {
        self.ops_automation.scan_pc_maintenance(
            &self.store,
            &self.device_control,
            min_size_mb.unwrap_or(50),
        )
    }

    /** Elimina un file nelle cartelle autorizzate solo dopo conferma esplicita. */
    pub fn delete_maintenance_file(&self, path: &str, confirmed: bool) -> MaintenanceDeleteResult {
        self.ops_automation
            .delete_maintenance_file(&self.store, &self.device_control, path, confirmed)
    }

    /** Rileva stato interfacce VPN, traffico rete e consumi top processi CPU/RAM. */
    pub fn get_network_security_snapshot(&self) -> NetworkSecuritySnapshot {
        self.ops_automation
            .get_network_security_snapshot(&self.store, &self.notifiche)
    }

    /** Salva le soglie di monitoraggio rete, processi e alert disconnessione VPN. */
    pub fn save_network_monitor_config(
        &self,
        config: NetworkMonitorConfig,
    ) -> AtlasResult<NetworkMonitorConfig> {
        self.ops_automation.save_net_config(&self.store, config)
    }

    /** Restituisce l'elenco completo di repository Git, script, pagine monitorate e profili moduli. */
    pub fn get_automation_overview(&self) -> AutomationOverview {
        self.ops_automation.get_automation_overview(&self.store)
    }

    /** Crea o aggiorna un target di monitoraggio Git o script locale. */
    pub fn upsert_dev_target(&self, target: DevWatchTarget) -> AtlasResult<Vec<DevWatchTarget>> {
        self.ops_automation.upsert_dev_target(&self.store, target)
    }

    /** Elimina un target di monitoraggio Git o script locale per ID. */
    pub fn delete_dev_target(&self, id: &str) -> AtlasResult<Vec<DevWatchTarget>> {
        self.ops_automation.delete_dev_target(&self.store, id)
    }

    /** Verifica lo stato Git o controlla/esegue uno script monitorato. */
    pub fn check_dev_target(&self, id: &str, run_script: bool) -> DevWatchCheckResult {
        self.ops_automation
            .check_dev_target(&self.store, id, run_script)
    }

    /** Crea o aggiorna una pagina web pubblica monitorata. */
    pub fn upsert_web_watch(&self, watch: WebPageWatch) -> AtlasResult<Vec<WebPageWatch>> {
        self.ops_automation.upsert_web_watch(&self.store, watch)
    }

    /** Elimina una pagina web monitorata per ID. */
    pub fn delete_web_watch(&self, id: &str) -> AtlasResult<Vec<WebPageWatch>> {
        self.ops_automation.delete_web_watch(&self.store, id)
    }

    /** Verifica le variazioni di contenuto su una pagina web monitorata. */
    pub async fn check_web_watch(&self, id: &str) -> AtlasResult<WebPageWatch> {
        self.ops_automation
            .check_web_watch(&self.store, &self.notifiche, id)
            .await
    }

    /** Crea o aggiorna un profilo di autocompilazione moduli browser. */
    pub fn upsert_form_profile(
        &self,
        profile: FormAutofillProfile,
    ) -> AtlasResult<Vec<FormAutofillProfile>> {
        self.ops_automation
            .upsert_form_profile(&self.store, profile)
    }

    /** Elimina un profilo di autocompilazione moduli browser per ID. */
    pub fn delete_form_profile(&self, id: &str) -> AtlasResult<Vec<FormAutofillProfile>> {
        self.ops_automation.delete_form_profile(&self.store, id)
    }

    // ------------------------------------------------------------------------
    // 2.11 AI Locale Offline-First (Ollama / SLM) e RAG Documenti Locali
    // ------------------------------------------------------------------------

    /// Verifica la raggiungibilità di un server AI locale (Ollama / LM Studio) e ne elenca i modelli.
    pub async fn probe_local_ai(&self, raw_url: Option<&str>) -> LocalAiProbeResult {
        let imp = self.store.impostazioni();
        let target_raw = raw_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&imp.local_ai_url);
        let endpoint = crate::models::normalize_local_api_base(target_raw);
        match crate::models::discover_local_models(&self.http_client, &endpoint).await {
            Ok((models, embedding_models, backend_kind)) => {
                let count = models.len();
                let emb_count = embedding_models.len();
                LocalAiProbeResult {
                    ok: true,
                    endpoint,
                    backend_kind: backend_kind.clone(),
                    models,
                    embedding_models,
                    message: format!(
                        "Connesso a {backend_kind}: {count} modelli chat e {emb_count} modelli embedding rilevati."
                    ),
                }
            }
            Err(err) => LocalAiProbeResult {
                ok: false,
                endpoint,
                backend_kind: "offline".to_string(),
                models: Vec::new(),
                embedding_models: Vec::new(),
                message: err,
            },
        }
    }

    /** Restituisce diagnostica RAM, modello Ollama consigliato e stato SLM On-Device/Mesh. */
    pub async fn get_local_ai_guide(&self) -> LocalAiGuide {
        crate::local_ai::build_local_ai_guide(
            &self.store,
            &self.sistema,
            &self.mesh,
            &self.http_client,
        )
        .await
    }

    /** Avvia lo script leggero di installazione Ollama Desktop (`integrations/ollama/`). */
    pub fn install_local_ollama(&self) -> LocalAiActionResult {
        crate::local_ai::install_local_ollama()
    }

    /** Avvia il server locale `ollama serve` in background su Desktop. */
    pub async fn start_local_ollama(&self) -> LocalAiActionResult {
        crate::local_ai::start_local_ollama(&self.store, &self.http_client).await
    }

    /** Scarica un modello su Ollama Desktop via `/api/pull` e resetta la cache modelli se riuscito. */
    pub async fn pull_local_ollama_model(&self, model: &str) -> LocalAiActionResult {
        let res = crate::local_ai::pull_local_ollama_model(
            &self.store,
            &self.http_client,
            model,
        )
        .await;
        if res.ok {
            self.modelli.reset_cache().await;
        }
        res
    }

    /** Restituisce stato e catalogo SLM `Q4_K_M` on-device (Livello 3). */
    pub fn get_on_device_slm_status(&self) -> OnDeviceSlmStatus {
        crate::local_ai::get_on_device_slm_status(&self.store, &self.sistema)
    }

    /** Scarica on-demand un modello SLM `Q4_K_M` (`>= 6 GB` RAM). */
    pub async fn download_on_device_slm_model(&self, model_id: &str) -> LocalAiActionResult {
        crate::local_ai::download_on_device_slm_model(
            &self.store,
            &self.sistema,
            &self.http_client,
            model_id,
        )
        .await
    }

    /** Rimuove dallo storage locale un modello SLM `Q4_K_M` scaricato. */
    pub fn delete_on_device_slm_model(&self, model_id: &str) -> LocalAiActionResult {
        crate::local_ai::delete_on_device_slm_model(&self.store, model_id)
    }

    /// Verifica un PIN ATLAS Mesh entrante per le route protette AI Locale in LAN.
    pub fn verify_mesh_pin(&self, provided_pin: &str) -> bool {
        self.mesh.verify_incoming_pin(&self.store, provided_pin)
    }

    /** Restituisce endpoint base locale e client HTTP condiviso per il proxy LAN protetto. */
    pub fn local_ai_proxy_target(&self) -> Option<String> {
        let imp = self.store.impostazioni();
        if !imp.local_ai_enabled && imp.local_ai_url.trim().is_empty() {
            return None;
        }
        Some(crate::models::normalize_local_api_base(&imp.local_ai_url))
    }

    /** Riferimento al client HTTP condiviso di `AtlasCore`. */
    pub fn shared_http_client(&self) -> &reqwest::Client {
        &self.http_client
    }

    /** Restituisce stato corrente e elenco documenti dell'indice RAG locale. */
    pub fn get_rag_status(&self) -> AtlasResult<RagIndexStatus> {
        self.rag.get_status(&self.store, &self.device_control)
    }

    /** Indicizza in modo incrementale i documenti locali nelle cartelle autorizzate. */
    pub async fn index_rag_documents(&self, force: bool) -> AtlasResult<RagIndexResult> {
        self.rag
            .index_allowed_dirs(&self.store, &self.device_control, force)
            .await
    }

    /** Esegue ricerca ibrida locale (FTS5 + vettori/TF) nei documenti indicizzati. */
    pub async fn search_rag_documents(
        &self,
        query: &str,
        limit: Option<usize>,
    ) -> AtlasResult<RagSearchResult> {
        let imp = self.store.impostazioni();
        self.rag
            .search(&self.store, &imp, query, limit.unwrap_or(6))
            .await
    }

    /** Svuota l'indice RAG locale lasciando intatti i file su disco. */
    pub fn clear_rag_index(&self) -> AtlasResult<RagIndexStatus> {
        self.rag.clear_index(&self.store, &self.device_control)
    }

    // ========================================================================
    // 3. Facciata Client MCP Esterni e Tool Discovery
    // ========================================================================

    /// Elenca tutti i server MCP configurati e i tool esterni scoperti.
    pub fn list_mcp_servers(&self) -> Vec<McpServerConfig> {
        self.mcp.list_servers(&self.store)
    }

    /// Crea o aggiorna la configurazione di un server MCP (`stdio` o `http_sse`).
    pub fn upsert_mcp_server(&self, input: McpServerInput) -> AtlasResult<Vec<McpServerConfig>> {
        self.mcp.upsert_server(&self.store, input)
    }

    /// Elimina un server MCP configurato e il relativo token dal Vault.
    pub fn delete_mcp_server(&self, server_id: &str) -> AtlasResult<Vec<McpServerConfig>> {
        self.mcp.delete_server(&self.store, server_id)
    }

    /// Esegue discovery (`tools/list`) verso il server MCP selezionato.
    pub async fn sync_mcp_server_tools(&self, server_id: &str) -> AtlasResult<McpServerConfig> {
        self.mcp.sync_server_tools(&self.store, server_id).await
    }

    /// Invoca un tool esposto da un server MCP con controllo granulare dei permessi.
    pub async fn call_mcp_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        arguments: serde_json::Value,
        confirmed: bool,
    ) -> McpToolCallResult {
        self.mcp
            .call_tool(&self.store, server_id, tool_name, arguments, confirmed)
            .await
    }

    // ========================================================================
    // 4. Facciata Standard Aperti (CalDAV, CardDAV, RSS, IMAP/SMTP)
    // ========================================================================

    /// Elenca gli account/sorgenti basati su standard aperti configurati nello store locale.
    pub fn list_open_accounts(&self) -> Vec<OpenAccountConfig> {
        self.open_standards.list_accounts(&self.store)
    }

    /// Crea o aggiorna una sorgente standard aperti (eventuale password cifrata nel Vault).
    pub fn upsert_open_account(&self, input: OpenAccountInput) -> AtlasResult<Vec<OpenAccountConfig>> {
        self.open_standards.upsert_account(&self.store, input)
    }

    /// Elimina una sorgente standard aperti e le relative credenziali dal Vault.
    pub fn delete_open_account(&self, id: &str) -> AtlasResult<Vec<OpenAccountConfig>> {
        self.open_standards.delete_account(&self.store, id)
    }

    /// Sincronizza eventi iCal/CalDAV, contatti CardDAV, feed RSS/Atom ed email IMAP.
    pub async fn sync_open_standards(&self) -> OpenStandardsOverview {
        self.open_standards.sync_overview(&self.store).await
    }

    /// Invia un'email via SMTP richiedendo conferma esplicita dell'utente (`confirmed`).
    pub async fn send_open_smtp_email(
        &self,
        account_id: &str,
        to: &str,
        subject: &str,
        body: &str,
        confirmed: bool,
    ) -> OpenSmtpSendResult {
        self.open_standards
            .send_smtp_email(&self.store, account_id, to, subject, body, confirmed)
            .await
    }

    // ========================================================================
    // 5. Facciata Domotica Real-Time (WebSocket HA, MQTT, mDNS)
    // ========================================================================

    /// Restituisce la configurazione MQTT locale corrente (senza esporre la password cifrata).
    pub fn get_mqtt_config(&self) -> MqttConfig {
        self.smarthome_rt.get_mqtt_config(&self.store)
    }

    /// Salva la configurazione del broker MQTT locale cifrando l'eventuale password nel Vault.
    pub fn save_mqtt_config(&self, input: MqttConfigInput) -> AtlasResult<MqttConfig> {
        self.smarthome_rt.save_mqtt_config(&self.store, input)
    }

    /// Pubblica un payload su un topic MQTT verso il broker LAN configurato.
    pub async fn publish_mqtt_message(&self, topic: &str, payload: &str) -> MqttPublishResult {
        self.smarthome_rt
            .publish_mqtt_message(&self.store, topic, payload)
            .await
    }

    /// Avvia la ricerca di dispositivi domotici in rete locale tramite mDNS e probe rapido,
    /// salvando automaticamente gli IP LAN degli Shelly per i comandi LAN-First.
    pub async fn discover_lan_devices(&self) -> LanDiscoveryResult {
        let res = self.smarthome_rt.discover_lan_devices().await;
        for d in &res.devices {
            if d.protocol == "shelly" {
                let _ = smarthome_connectors::record_shelly_lan_from_mdns(
                    &self.store,
                    &d.detail,
                    &d.endpoint_url,
                );
            }
        }
        res
    }

    /// Sincronizza lo stato di Home Assistant tramite WebSocket real-time con fallback REST.
    pub async fn sync_home_assistant_realtime(&self) -> HaRealtimeSyncResult {
        self.smarthome_rt
            .sync_home_assistant_realtime(&self.store)
            .await
    }

    // ========================================================================
    // 5b. Facciata Connettori Domotica ("Skill" Cloud / OAuth / LAN, Fase 30)
    // ========================================================================

    /// Restituisce l'intero catalogo dei connettori domotici con stato e soli flag segreti.
    pub fn list_smarthome_connectors(&self) -> Vec<SmartHomeConnectorInfo> {
        self.smarthome_connectors.list_connectors(&self.store)
    }

    /// Salva credenziali e attivazione di un connettore domotico cifrando i segreti nel Vault.
    pub fn configure_smarthome_connector(
        &self,
        input: SmartHomeConnectorConfigInput,
    ) -> AtlasResult<SmartHomeConnectorInfo> {
        self.smarthome_connectors
            .configure_connector(&self.store, input)
    }

    /// Esegue la sincronizzazione manuale o periodica di un connettore domotico.
    pub async fn sync_smarthome_connector(
        &self,
        connector_id: &str,
    ) -> AtlasResult<SmartHomeConnectorSyncResult> {
        self.smarthome_connectors
            .sync_connector(&self.store, connector_id)
            .await
    }

    /// Disconnette un connettore domotico rimuovendo segreti dal Vault e dispositivi importati.
    pub fn disconnect_smarthome_connector(
        &self,
        connector_id: &str,
    ) -> AtlasResult<SmartHomeConnectorInfo> {
        self.smarthome_connectors
            .disconnect_connector(&self.store, connector_id)
    }

    // ========================================================================
    // 6. Facciata ATLAS Mesh P2P LAN e Plugin Utente Esterni
    // ========================================================================

    /// Restituisce le informazioni locali di pairing Mesh (PIN, QR payload, nome dispositivo e peer).
    pub fn get_mesh_info(&self, primary_url: &str) -> MeshPairingInfo {
        let prof = self.sistema.ottieni_profilo_dispositivo(false);
        self.mesh
            .get_pairing_info(&self.store, primary_url, &prof.device_label)
    }

    /// Esegue auto-discovery mDNS Wi-Fi per individuare nodi ATLAS Mesh e Ollama LAN.
    pub async fn discover_mesh_lan_candidates(&self) -> Vec<MeshLanDiscoveryCandidate> {
        crate::local_ai::discover_lan_mesh_candidates(&self.http_client).await
    }

    /// Verifica se l'endpoint Ollama / AI Locale è abilitato nelle impostazioni.
    pub fn is_local_ai_enabled(&self) -> bool {
        self.store.impostazioni().local_ai_enabled
    }

    /// Rigenera il PIN locale di pairing ATLAS Mesh invalidando il precedente.
    pub fn regenerate_mesh_pin(&self) -> MeshPairingInfo {
        self.mesh.regenerate_local_pin(&self.store)
    }

    /// Aggiunge o aggiorna un nodo peer ATLAS Mesh registrato sulla rete LAN.
    pub fn upsert_mesh_peer(&self, input: MeshPeerInput) -> AtlasResult<Vec<MeshPeerConfig>> {
        self.mesh.upsert_peer(&self.store, input)
    }

    /// Rimuove un nodo peer ATLAS Mesh dall'elenco locale per ID.
    pub fn delete_mesh_peer(&self, id: &str) -> AtlasResult<Vec<MeshPeerConfig>> {
        self.mesh.delete_peer(&self.store, id)
    }

    /// Esegue la sincronizzazione bidirezionale cifrata E2EE con il peer LAN selezionato.
    pub async fn sync_mesh_peer(&self, peer_id: &str) -> MeshSyncResult {
        self.mesh.sync_with_peer(&self.store, peer_id).await
    }

    /// Esporta un pacchetto di sincronizzazione Mesh cifrato usando il PIN locale (o `pin_override`).
    pub fn export_mesh_packet(&self, pin_override: Option<&str>) -> AtlasResult<String> {
        self.mesh.export_encrypted_packet(&self.store, pin_override)
    }

    /// Importa e decifra un pacchetto Mesh restituendo il conteggio di `(appunti, chat)` importati.
    pub fn import_mesh_packet(
        &self,
        packet: &str,
        pin_override: Option<&str>,
    ) -> AtlasResult<(usize, usize)> {
        self.mesh
            .import_encrypted_packet(&self.store, packet, pin_override)
    }

    /// Elenca tutti i manifest JSON sicuri dei plugin utente caricati da `<data_dir>/plugins/`.
    pub fn list_user_plugins(&self) -> Vec<UserPluginManifest> {
        self.user_plugins.list_plugins(&self.store)
    }

    /// Valida e salva un plugin utente dichiarativo restituendo l'elenco aggiornato.
    pub fn save_user_plugin(
        &self,
        manifest: UserPluginManifest,
    ) -> AtlasResult<Vec<UserPluginManifest>> {
        self.user_plugins.save_plugin(&self.store, manifest)
    }

    /// Rimuove un plugin utente esterno per ID.
    pub fn delete_user_plugin(&self, id: &str) -> AtlasResult<Vec<UserPluginManifest>> {
        self.user_plugins.delete_plugin(&self.store, id)
    }
}

// ============================================================================
// 7. Unit Test della Facciata AtlasCore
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

    #[tokio::test]
    async fn test_productivity_facade_snippet_e_clipboard_offline() {
        let dir = temp_core_dir();
        let core = AtlasCore::new(&dir);

        let snippets = core.list_snippets();
        assert!(snippets.len() >= 5);

        let gen = core
            .generate_snippet("bug", "Crash avvio offline", Some("Sync SQLite"), false)
            .await;
        assert!(gen.ok);
        assert!(!gen.used_ai);
        assert!(gen.rendered.contains("Sync SQLite"));
        assert!(gen.rendered.contains("Crash avvio offline"));

        let clip = core
            .process_clipboard("Ricorda di verificare la release domani", "save_note", None, true)
            .await;
        assert!(clip.ok);
        assert!(clip.saved_note_id.is_some());

        let img_empty = core.analyze_image("", "image/png", "ocr", None, false).await;
        assert!(!img_empty.ok);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_routines_focus_facade_offline() {
        let dir = temp_core_dir();
        let core = AtlasCore::new(&dir);

        let initial = core.get_routines_focus_overview();
        assert!(initial.routines.len() >= 3);
        assert!(!initial.focus.active);

        let run = core.run_routine("deep_focus_25").await;
        assert!(run.ok);
        assert!(!run.executed_steps.is_empty());

        let during = core.get_routines_focus_overview();
        assert!(during.focus.active);
        assert!(during.notif_digest.shield_active);

        let stopped = core.stop_focus_session(true).unwrap();
        assert!(!stopped.active);

        let saved_cfg = core
            .save_notification_filter(NotificationFilterConfig {
                mode: "all".to_string(),
                auto_shield_in_focus: true,
                urgent_keywords: vec!["urgente".to_string()],
                muted_sources: Vec::new(),
                digest_enabled: true,
            })
            .unwrap();
        assert_eq!(saved_cfg.mode, "all");

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_knowledge_comms_facade_offline() {
        let dir = temp_core_dir();
        let core = AtlasCore::new(&dir);

        let mtg = core
            .analyze_meeting_transcript(
                "Piano Atlas",
                "Abbiamo deciso di integrare i moduli fase 13. Verificare i test locali domani.",
                95,
                false,
            )
            .await
            .unwrap();
        assert_eq!(core.list_meetings().len(), 1);
        assert!(!mtg.action_items.is_empty());

        let exp = core
            .export_meeting_action(&mtg.id, &mtg.action_items[0].id, "note")
            .await;
        assert!(exp.ok);

        let sem = core.query_semantic_memory("Piano Atlas", false, false).await;
        assert!(sem.ok);
        assert!(sem.hits.iter().any(|h| h.source_kind == "meeting"));
        assert!(sem.hits.iter().any(|h| h.source_kind == "note"));

        let blocked = core
            .send_quick_message("whatsapp", "3339876543", "Ciao dal test", false)
            .await;
        assert!(blocked.requires_confirmation);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ops_automation_facade_offline() {
        let dir = temp_core_dir();
        let core = AtlasCore::new(&dir);

        let net = core.get_network_security_snapshot();
        assert!(net.ok);

        let saved_cfg = core
            .save_network_monitor_config(NetworkMonitorConfig {
                vpn_watch_enabled: false,
                cpu_alert_pct: 80.0,
                ram_alert_mb: 2048,
            })
            .unwrap();
        assert!(!saved_cfg.vpn_watch_enabled);

        let dev = core
            .upsert_dev_target(DevWatchTarget {
                id: String::new(),
                name: "Repo Locale".to_string(),
                kind: "git_repo".to_string(),
                path: dir.to_string_lossy().to_string(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(dev.len(), 1);
        assert_eq!(core.get_automation_overview().dev_targets.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
