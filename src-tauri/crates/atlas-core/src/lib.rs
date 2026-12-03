//! ATLAS Core - Facciata Unificata Backend Condiviso
//!
//! Espone la struct thread-safe `AtlasCore` condivisa da Tauri 2 (Desktop/Android/Fire TV)
//! e predisposta per i futuri binding nativi (Android Auto UniFFI e Amazon Vega OS FFI).

pub mod ai;
pub mod models;
pub mod notifications;
pub mod storage;
pub mod system;
pub mod types;
pub mod weather;

use crate::ai::AiService;
use crate::models::ModelliService;
use crate::notifications::RegistroNotifiche;
use crate::storage::{
    chiave_valida, normalize_voice_id, ottieni_voci_disponibili, valida_nodo_meteo, MemoriaStore,
};
use crate::system::SistemaService;
use crate::types::{
    AtlasResult, CatalogoModelliAi, DeleteChatResponse, FattoMemoria, ImpostazioniComplete,
    ImpostazioniRisolte, MemoriaPayload, NewChatResponse, NotifichePayload, OpenSavedChatResponse,
    ProvidersFlag, SavedChatsResponse, SelectVoiceResponse, StreamEvent, SystemStats,
    VoicesPayload, WeatherData, WeatherSuggestion, DEFAULT_GEMINI_MODEL,
};
use crate::weather::MeteoService;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

// ============================================================================
// 1. Facciata Principale AtlasCore
// ============================================================================

pub struct AtlasCore {
    store: MemoriaStore,
    notifiche: Arc<RegistroNotifiche>,
    modelli: ModelliService,
    meteo: MeteoService,
    sistema: SistemaService,
    ai: AiService,
}

impl AtlasCore {
    /** Inizializza l'istanza condivisa di ATLAS salvando i dati utente in `data_dir`. */
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        let client = reqwest::Client::builder()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            store: MemoriaStore::new(data_dir),
            notifiche: Arc::new(RegistroNotifiche::new()),
            modelli: ModelliService::new(client.clone()),
            meteo: MeteoService::new(client.clone()),
            sistema: SistemaService::new(),
            ai: AiService::new(client),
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
        self.ai
            .ragiona_e_rispondi_stream(
                &self.store,
                &self.modelli,
                &self.sistema,
                &self.meteo,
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

    pub fn get_memory(&self) -> MemoriaPayload {
        self.store.get_memory_payload()
    }

    pub fn add_memory(&self, testo: &str) -> FattoMemoria {
        self.store.aggiungi_fatto(testo)
    }

    pub fn delete_memory(&self, fatto_id: u64) {
        self.store.elimina_fatto(fatto_id);
    }

    pub fn get_stats(&self) -> SystemStats {
        self.sistema.ottieni_stato()
    }

    pub async fn get_weather(&self, params: &str) -> WeatherData {
        self.meteo
            .ottieni_meteo(&self.store, &self.notifiche, params)
            .await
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
}
