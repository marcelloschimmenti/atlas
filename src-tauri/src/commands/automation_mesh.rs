//! ATLAS Shell Nativa — Comandi IPC Studio, Routine, Ops, AI Locale, RAG, MCP & ATLAS Mesh (3.10–3.14)
//!
//! Estratto da `src-tauri/src/lib.rs` per migliorare leggibilità, manutenzione
//! e velocità di compilazione incrementale senza alterare la firma pubblica IPC.

use crate::*;
// ============================================================================
// 3.10 Visione, Clipboard, Snippet, Routine, Focus, Riunioni & Messaggistica
// ============================================================================

/// Analizza un'immagine codificata in Base64 tramite il modello AI Vision configurato.
#[tauri::command]
pub async fn analyze_image(
    state: State<'_, AppState>,
    image_b64: String,
    mime_type: String,
    mode: Option<String>,
    prompt: Option<String>,
    save_as_note: Option<bool>,
) -> Result<atlas_core::types::ImageAnalysisResult, String> {
    Ok(state
        .core
        .analyze_image(
            &image_b64,
            &mime_type,
            mode.as_deref().unwrap_or("general"),
            prompt.as_deref(),
            save_as_note.unwrap_or(false),
        )
        .await)
}

/// Cattura lo schermo corrente e analizza il contesto visivo (es. debug errori a video).
#[tauri::command]
pub async fn analyze_screen_context(
    state: State<'_, AppState>,
    mode: Option<String>,
    prompt: Option<String>,
    save_as_note: Option<bool>,
) -> Result<atlas_core::types::ImageAnalysisResult, String> {
    Ok(state
        .core
        .analyze_screen_context(
            mode.as_deref().unwrap_or("error_debug"),
            prompt.as_deref(),
            save_as_note.unwrap_or(false),
        )
        .await)
}

/// Legge il testo attualmente presente negli appunti di sistema (clipboard).
#[tauri::command]
pub fn read_clipboard(state: State<'_, AppState>) -> Result<atlas_core::types::ClipboardTextResult, String> {
    Ok(state.core.read_clipboard())
}

/// Elabora un testo copiato con l'azione richiesta (riassunto, traduzione, correzione, prompt custom).
#[tauri::command]
pub async fn process_clipboard(
    state: State<'_, AppState>,
    text: String,
    action: String,
    custom_prompt: Option<String>,
    save_as_note: Option<bool>,
) -> Result<atlas_core::types::ClipboardProcessResult, String> {
    Ok(state
        .core
        .process_clipboard(
            &text,
            &action,
            custom_prompt.as_deref(),
            save_as_note.unwrap_or(false),
        )
        .await)
}

/// Restituisce l'elenco dei template/snippet salvati dall'utente.
#[tauri::command]
pub fn list_snippets(
    state: State<'_, AppState>,
) -> Result<Vec<atlas_core::types::SnippetTemplate>, String> {
    Ok(state.core.list_snippets())
}

/// Crea o aggiorna uno snippet riutilizzabile identificato da `trigger`.
#[tauri::command]
pub fn upsert_snippet(
    state: State<'_, AppState>,
    id: Option<String>,
    title: String,
    category: String,
    trigger: String,
    body: String,
) -> Result<Vec<atlas_core::types::SnippetTemplate>, String> {
    state
        .core
        .upsert_snippet(id.as_deref(), &title, &category, &trigger, &body)
        .map_err(|e| e.to_string())
}

/// Elimina lo snippet con identificativo `id`.
#[tauri::command]
pub fn delete_snippet(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::SnippetTemplate>, String> {
    state.core.delete_snippet(&id).map_err(|e| e.to_string())
}

/// Compila un template snippet con appunti/oggetto, opzionalmente rifinendolo via AI.
#[tauri::command]
pub async fn generate_snippet(
    state: State<'_, AppState>,
    template_id: String,
    notes: String,
    subject: Option<String>,
    use_ai: Option<bool>,
) -> Result<atlas_core::types::SnippetGenerateResult, String> {
    Ok(state
        .core
        .generate_snippet(
            &template_id,
            &notes,
            subject.as_deref(),
            use_ai.unwrap_or(false),
        )
        .await)
}

/// Restituisce routine configurate, sessione Focus attiva e filtri notifiche.
#[tauri::command]
pub fn get_routines_focus_overview(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::RoutinesFocusOverview, String> {
    Ok(state.core.get_routines_focus_overview())
}

/// Inserisce o aggiorna una regola di routine automatica (`RoutineRule`).
#[tauri::command]
pub fn upsert_routine(
    state: State<'_, AppState>,
    rule: atlas_core::types::RoutineRule,
) -> Result<Vec<atlas_core::types::RoutineRule>, String> {
    state.core.upsert_routine(rule).map_err(|e| e.to_string())
}

/// Elimina la regola di routine identificata da `id`.
#[tauri::command]
pub fn delete_routine(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::RoutineRule>, String> {
    state.core.delete_routine(&id).map_err(|e| e.to_string())
}

/// Esegue manualmente e immediatamente la routine identificata da `id`.
#[tauri::command]
pub async fn run_routine(
    state: State<'_, AppState>,
    id: String,
) -> Result<atlas_core::types::RoutineRunResult, String> {
    Ok(state.core.run_routine(&id).await)
}

/// Valuta ed esegue le routine contestuali compatibili con posizione GPS o tipo evento.
#[tauri::command]
pub async fn evaluate_context_routines(
    state: State<'_, AppState>,
    lat: Option<f64>,
    lon: Option<f64>,
    event_kind: Option<String>,
) -> Result<Vec<atlas_core::types::RoutineRunResult>, String> {
    Ok(state
        .core
        .evaluate_context_routines(lat, lon, event_kind.as_deref())
        .await)
}

/// Avvia una sessione Focus (es. Deep Work/Pomodoro) con silenziamento notifiche opzionale.
#[tauri::command]
pub fn start_focus_session(
    state: State<'_, AppState>,
    mode: String,
    label: String,
    duration_minutes: u32,
    silence_notifications: bool,
) -> Result<atlas_core::types::FocusSessionState, String> {
    state
        .core
        .start_focus_session(&mode, &label, duration_minutes, silence_notifications)
        .map_err(|e| e.to_string())
}

/// Termina la sessione Focus attiva marcandola come completata o interrotta.
#[tauri::command]
pub fn stop_focus_session(
    state: State<'_, AppState>,
    completed: bool,
) -> Result<atlas_core::types::FocusSessionState, String> {
    state
        .core
        .stop_focus_session(completed)
        .map_err(|e| e.to_string())
}

/// Salva le regole di filtraggio e priorità per le notifiche in ingresso.
#[tauri::command]
pub fn save_notification_filter(
    state: State<'_, AppState>,
    config: atlas_core::types::NotificationFilterConfig,
) -> Result<atlas_core::types::NotificationFilterConfig, String> {
    state
        .core
        .save_notification_filter(config)
        .map_err(|e| e.to_string())
}

/// Interroga la memoria semantica (ed eventualmente Workspace/AI) con una domanda naturale.
#[tauri::command]
pub async fn query_semantic_memory(
    state: State<'_, AppState>,
    query: String,
    include_workspace: Option<bool>,
    use_ai: Option<bool>,
) -> Result<atlas_core::types::SemanticQueryResult, String> {
    Ok(state
        .core
        .query_semantic_memory(&query, include_workspace.unwrap_or(false), use_ai.unwrap_or(true))
        .await)
}

/// Restituisce la lista delle riunioni analizzate e salvate in archivio.
#[tauri::command]
pub fn list_meetings(state: State<'_, AppState>) -> Result<Vec<atlas_core::types::MeetingRecord>, String> {
    Ok(state.core.list_meetings())
}

/// Analizza una trascrizione di riunione estraendo sintesi, decisioni e action item.
#[tauri::command]
pub async fn analyze_meeting_transcript(
    state: State<'_, AppState>,
    title: String,
    transcript: String,
    duration_sec: Option<u64>,
    use_ai: Option<bool>,
) -> Result<atlas_core::types::MeetingRecord, String> {
    state
        .core
        .analyze_meeting_transcript(&title, &transcript, duration_sec.unwrap_or(0), use_ai.unwrap_or(true))
        .await
        .map_err(|e| e.to_string())
}

/// Elimina il verbale di riunione identificato da `id`.
#[tauri::command]
pub fn delete_meeting(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::MeetingRecord>, String> {
    state.core.delete_meeting(&id).map_err(|e| e.to_string())
}

/// Esporta un singolo action item di una riunione verso il target richiesto (es. memoria, bozza).
#[tauri::command]
pub async fn export_meeting_action(
    state: State<'_, AppState>,
    meeting_id: String,
    action_id: String,
    target: String,
) -> Result<atlas_core::types::MeetingExportResult, String> {
    Ok(state
        .core
        .export_meeting_action(&meeting_id, &action_id, &target)
        .await)
}

/// Restituisce configurazione, contatti rapidi e messaggi sincronizzati (es. Telegram).
#[tauri::command]
pub fn get_messaging_state(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::MessagingState, String> {
    Ok(state.core.get_messaging_state())
}

/// Aggiorna la configurazione dei canali di messaggistica rapida.
#[tauri::command]
pub fn save_messaging_config(
    state: State<'_, AppState>,
    patch: atlas_core::types::MessagingConfigPatch,
) -> Result<atlas_core::types::MessagingState, String> {
    state
        .core
        .save_messaging_config(patch)
        .map_err(|e| e.to_string())
}

/// Crea o aggiorna un contatto nella rubrica rapida di messaggistica.
#[tauri::command]
pub fn upsert_messaging_contact(
    state: State<'_, AppState>,
    contact: atlas_core::types::MessagingContact,
) -> Result<Vec<atlas_core::types::MessagingContact>, String> {
    state
        .core
        .upsert_messaging_contact(contact)
        .map_err(|e| e.to_string())
}

/// Elimina il contatto rapido di messaggistica identificato da `id`.
#[tauri::command]
pub fn delete_messaging_contact(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::MessagingContact>, String> {
    state
        .core
        .delete_messaging_contact(&id)
        .map_err(|e| e.to_string())
}

/// Sincronizza i nuovi messaggi in ingresso dal bot Telegram configurato.
#[tauri::command]
pub async fn sync_telegram_inbox(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::MessagingState, String> {
    state
        .core
        .sync_telegram_inbox()
        .await
        .map_err(|e| e.to_string())
}

/// Invia un messaggio rapido sul canale specificato richiedendo `confirmed` esplicito.
#[tauri::command]
pub async fn send_quick_message(
    state: State<'_, AppState>,
    channel: String,
    recipient: String,
    text: String,
    confirmed: bool,
) -> Result<atlas_core::types::SendMessageResult, String> {
    Ok(state
        .core
        .send_quick_message(&channel, &recipient, &text, confirmed)
        .await)
}

// ============================================================================
// 3.11 Manutenzione PC, Rete/VPN, Automazione Dev/Web, AI Locale & RAG
// ============================================================================

/// Esegue la scansione di file temporanei e file pesanti per il report di manutenzione PC.
#[tauri::command]
pub fn scan_pc_maintenance(
    state: State<'_, AppState>,
    min_size_mb: Option<u64>,
) -> Result<atlas_core::types::PcMaintenanceReport, String> {
    Ok(state.core.scan_pc_maintenance(min_size_mb))
}

/// Elimina un file segnalato dalla manutenzione solo se esplicitamente confermato dall'utente.
#[tauri::command]
pub fn delete_maintenance_file(
    state: State<'_, AppState>,
    path: String,
    confirmed: bool,
) -> Result<atlas_core::types::MaintenanceDeleteResult, String> {
    Ok(state.core.delete_maintenance_file(&path, confirmed))
}

/// Rileva lo snapshot corrente di rete, porte, VPN e indicatori di sicurezza.
#[tauri::command]
pub fn get_network_security_snapshot(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::NetworkSecuritySnapshot, String> {
    Ok(state.core.get_network_security_snapshot())
}

/// Salva le soglie e le preferenze di monitoraggio sicurezza di rete.
#[tauri::command]
pub fn save_network_monitor_config(
    state: State<'_, AppState>,
    config: atlas_core::types::NetworkMonitorConfig,
) -> Result<atlas_core::types::NetworkMonitorConfig, String> {
    state
        .core
        .save_network_monitor_config(config)
        .map_err(|e| e.to_string())
}

/// Restituisce la panoramica di target Dev, watcher web e profili di compilazione form.
#[tauri::command]
pub fn get_automation_overview(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::AutomationOverview, String> {
    Ok(state.core.get_automation_overview())
}

/// Inserisce o aggiorna un target di sviluppo/repository monitorato.
#[tauri::command]
pub fn upsert_dev_target(
    state: State<'_, AppState>,
    target: atlas_core::types::DevWatchTarget,
) -> Result<Vec<atlas_core::types::DevWatchTarget>, String> {
    state
        .core
        .upsert_dev_target(target)
        .map_err(|e| e.to_string())
}

/// Rimuove il target di sviluppo identificato da `id`.
#[tauri::command]
pub fn delete_dev_target(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::DevWatchTarget>, String> {
    state.core.delete_dev_target(&id).map_err(|e| e.to_string())
}

/// Verifica lo stato del target Dev (es. git/porta) ed esegue opzionalmente lo script associato.
#[tauri::command]
pub fn check_dev_target(
    state: State<'_, AppState>,
    id: String,
    run_script: Option<bool>,
) -> Result<atlas_core::types::DevWatchCheckResult, String> {
    Ok(state.core.check_dev_target(&id, run_script.unwrap_or(false)))
}

/// Inserisce o aggiorna una regola di monitoraggio variazioni di una pagina web.
#[tauri::command]
pub fn upsert_web_watch(
    state: State<'_, AppState>,
    watch: atlas_core::types::WebPageWatch,
) -> Result<Vec<atlas_core::types::WebPageWatch>, String> {
    state
        .core
        .upsert_web_watch(watch)
        .map_err(|e| e.to_string())
}

/// Rimuove la regola di monitoraggio web identificata da `id`.
#[tauri::command]
pub fn delete_web_watch(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::WebPageWatch>, String> {
    state.core.delete_web_watch(&id).map_err(|e| e.to_string())
}

/// Esegue subito il controllo HTTP e il confronto diff per la pagina web monitorata.
#[tauri::command]
pub async fn check_web_watch(
    state: State<'_, AppState>,
    id: String,
) -> Result<atlas_core::types::WebPageWatch, String> {
    state
        .core
        .check_web_watch(&id)
        .await
        .map_err(|e| e.to_string())
}

/// Crea o aggiorna un profilo dati per la compilazione guidata di moduli/form.
#[tauri::command]
pub fn upsert_form_profile(
    state: State<'_, AppState>,
    profile: atlas_core::types::FormAutofillProfile,
) -> Result<Vec<atlas_core::types::FormAutofillProfile>, String> {
    state
        .core
        .upsert_form_profile(profile)
        .map_err(|e| e.to_string())
}

/// Elimina il profilo di autocompilazione form identificato da `id`.
#[tauri::command]
pub fn delete_form_profile(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::FormAutofillProfile>, String> {
    state
        .core
        .delete_form_profile(&id)
        .map_err(|e| e.to_string())
}

/// Verifica la raggiungibilità e i modelli installati su un endpoint AI locale (es. Ollama).
#[tauri::command]
pub async fn probe_local_ai(
    state: State<'_, AppState>,
    url: Option<String>,
) -> Result<atlas_core::types::LocalAiProbeResult, String> {
    Ok(state.core.probe_local_ai(url.as_deref()).await)
}

/// Genera una guida personalizzata all'installazione e scelta modello AI locale in base all'hardware.
#[tauri::command]
pub async fn get_local_ai_guide(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::LocalAiGuide, String> {
    Ok(state.core.get_local_ai_guide().await)
}

/// Avvia l'installazione guidata/automatica di Ollama sulla macchina desktop.
#[tauri::command]
pub fn install_local_ollama(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::LocalAiActionResult, String> {
    Ok(state.core.install_local_ollama())
}

/// Avvia il servizio locale Ollama e ne verifica la pronta risposta.
#[tauri::command]
pub async fn start_local_ollama(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::LocalAiActionResult, String> {
    Ok(state.core.start_local_ollama().await)
}

/// Scarica sul nodo Ollama locale il modello richiesto (`model`).
#[tauri::command]
pub async fn pull_local_ollama_model(
    state: State<'_, AppState>,
    model: String,
) -> Result<atlas_core::types::LocalAiActionResult, String> {
    Ok(state.core.pull_local_ollama_model(&model).await)
}

/// Restituisce lo stato dei modelli SLM on-device scaricati localmente.
#[tauri::command]
pub fn get_on_device_slm_status(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::OnDeviceSlmStatus, String> {
    Ok(state.core.get_on_device_slm_status())
}

/// Scarica un modello SLM on-device dal catalogo integrato identificato da `model_id`.
#[tauri::command]
pub async fn download_on_device_slm_model(
    state: State<'_, AppState>,
    model_id: String,
) -> Result<atlas_core::types::LocalAiActionResult, String> {
    Ok(state.core.download_on_device_slm_model(&model_id).await)
}

/// Elimina dal disco locale il modello SLM on-device identificato da `model_id`.
#[tauri::command]
pub fn delete_on_device_slm_model(
    state: State<'_, AppState>,
    model_id: String,
) -> Result<atlas_core::types::LocalAiActionResult, String> {
    Ok(state.core.delete_on_device_slm_model(&model_id))
}

/// Restituisce le metriche dell'indice vettoriale/RAG sui documenti locali.
#[tauri::command]
pub fn get_rag_status(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::RagIndexStatus, String> {
    state.core.get_rag_status().map_err(|e| e.to_string())
}

/// Indicizza (o reindicizza con `force = true`) i documenti nelle directory consentite per il RAG.
#[tauri::command]
pub async fn index_rag_documents(
    state: State<'_, AppState>,
    force: Option<bool>,
) -> Result<atlas_core::types::RagIndexResult, String> {
    state
        .core
        .index_rag_documents(force.unwrap_or(false))
        .await
        .map_err(|e| e.to_string())
}

/// Esegue una ricerca semantica RAG sull'indice documentale locale.
#[tauri::command]
pub async fn search_rag_documents(
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
) -> Result<atlas_core::types::RagSearchResult, String> {
    state
        .core
        .search_rag_documents(&query, limit)
        .await
        .map_err(|e| e.to_string())
}

/// Svuota completamente l'indice RAG locale senza toccare i file originali su disco.
#[tauri::command]
pub fn clear_rag_index(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::RagIndexStatus, String> {
    state.core.clear_rag_index().map_err(|e| e.to_string())
}

// ============================================================================
// 3.12 Comandi Client MCP Esterni & Tool Discovery (Fase 16)
// ============================================================================

/// Elenca i server MCP (Model Context Protocol) configurati dall'utente.
#[tauri::command]
pub fn list_mcp_servers(state: State<'_, AppState>) -> Vec<atlas_core::types::McpServerConfig> {
    state.core.list_mcp_servers()
}

/// Inserisce o aggiorna la configurazione di un server MCP esterno.
#[tauri::command]
pub fn upsert_mcp_server(
    state: State<'_, AppState>,
    input: atlas_core::types::McpServerInput,
) -> Result<Vec<atlas_core::types::McpServerConfig>, String> {
    state.core.upsert_mcp_server(input).map_err(|e| e.to_string())
}

/// Rimuove il server MCP identificato da `server_id`.
#[tauri::command]
pub fn delete_mcp_server(
    state: State<'_, AppState>,
    server_id: String,
) -> Result<Vec<atlas_core::types::McpServerConfig>, String> {
    state
        .core
        .delete_mcp_server(&server_id)
        .map_err(|e| e.to_string())
}

/// Interroga il server MCP tramite tool discovery per aggiornare l'elenco degli strumenti esposti.
#[tauri::command]
pub async fn sync_mcp_server_tools(
    state: State<'_, AppState>,
    server_id: String,
) -> Result<atlas_core::types::McpServerConfig, String> {
    state
        .core
        .sync_mcp_server_tools(&server_id)
        .await
        .map_err(|e| e.to_string())
}

/// Invoca uno specifico tool MCP remoto/locale rispettando il flag `confirmed` per azioni sensibili.
#[tauri::command]
pub async fn call_mcp_tool(
    state: State<'_, AppState>,
    server_id: String,
    tool_name: String,
    arguments: serde_json::Value,
    confirmed: Option<bool>,
) -> Result<atlas_core::types::McpToolCallResult, String> {
    Ok(state
        .core
        .call_mcp_tool(&server_id, &tool_name, arguments, confirmed.unwrap_or(false))
        .await)
}

// ============================================================================
// 3.13 Comandi Standard Aperti & Domotica Real-Time (Fase 18)
// ============================================================================

/// Elenca gli account configurati basati su standard aperti (IMAP/SMTP, CalDAV, CardDAV).
#[tauri::command]
pub fn list_open_accounts(state: State<'_, AppState>) -> Vec<atlas_core::types::OpenAccountConfig> {
    state.core.list_open_accounts()
}

/// Crea o aggiorna un account basato su protocolli aperti IMAP/SMTP/CalDAV/CardDAV.
#[tauri::command]
pub fn upsert_open_account(
    state: State<'_, AppState>,
    input: atlas_core::types::OpenAccountInput,
) -> Result<Vec<atlas_core::types::OpenAccountConfig>, String> {
    state.core.upsert_open_account(input).map_err(|e| e.to_string())
}

/// Elimina l'account open-standard identificato da `id`.
#[tauri::command]
pub fn delete_open_account(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::OpenAccountConfig>, String> {
    state.core.delete_open_account(&id).map_err(|e| e.to_string())
}

/// Sincronizza email, calendari e contatti da tutti gli account open-standard configurati.
#[tauri::command]
pub async fn sync_open_standards(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::OpenStandardsOverview, String> {
    Ok(state.core.sync_open_standards().await)
}

/// Invia una email via SMTP aperto richiedendo conferma esplicita (`confirmed = true`).
#[tauri::command]
pub async fn send_open_smtp_email(
    state: State<'_, AppState>,
    account_id: String,
    to: String,
    subject: String,
    body: String,
    confirmed: Option<bool>,
) -> Result<atlas_core::types::OpenSmtpSendResult, String> {
    Ok(state
        .core
        .send_open_smtp_email(&account_id, &to, &subject, &body, confirmed.unwrap_or(false))
        .await)
}

/// Restituisce la configurazione del broker MQTT locale o domestico.
#[tauri::command]
pub fn get_mqtt_config(state: State<'_, AppState>) -> atlas_core::types::MqttConfig {
    state.core.get_mqtt_config()
}

/// Aggiorna e persiste la configurazione MQTT (broker, porta, credenziali, topic).
#[tauri::command]
pub fn save_mqtt_config(
    state: State<'_, AppState>,
    input: atlas_core::types::MqttConfigInput,
) -> Result<atlas_core::types::MqttConfig, String> {
    state.core.save_mqtt_config(input).map_err(|e| e.to_string())
}

/// Pubblica un payload testuale sul topic MQTT indicato.
#[tauri::command]
pub async fn publish_mqtt_message(
    state: State<'_, AppState>,
    topic: String,
    payload: String,
) -> Result<atlas_core::types::MqttPublishResult, String> {
    Ok(state.core.publish_mqtt_message(&topic, &payload).await)
}

/// Avvia la scoperta attiva dei dispositivi domotici sulla rete LAN locale (mDNS/probe).
#[tauri::command]
pub async fn discover_lan_devices(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::LanDiscoveryResult, String> {
    Ok(state.core.discover_lan_devices().await)
}

/// Sincronizza in tempo reale gli stati delle entità da Home Assistant.
#[tauri::command]
pub async fn sync_home_assistant_realtime(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::HaRealtimeSyncResult, String> {
    Ok(state.core.sync_home_assistant_realtime().await)
}

/// Restituisce il catalogo dei connettori domotici ("Skill" Cloud / OAuth / LAN, Fase 30).
#[tauri::command]
pub fn list_smarthome_connectors(
    state: State<'_, AppState>,
) -> Vec<atlas_core::types::SmartHomeConnectorInfo> {
    state.core.list_smarthome_connectors()
}

/// Salva credenziali e stato di un connettore domotico cifrando i segreti nel Vault locale.
#[tauri::command]
pub fn configure_smarthome_connector(
    state: State<'_, AppState>,
    input: atlas_core::types::SmartHomeConnectorConfigInput,
) -> Result<atlas_core::types::SmartHomeConnectorInfo, String> {
    state
        .core
        .configure_smarthome_connector(input)
        .map_err(|e| e.to_string())
}

/// Sincronizza i dispositivi di un connettore domotico rispettandone il rate-limit.
#[tauri::command]
pub async fn sync_smarthome_connector(
    state: State<'_, AppState>,
    connector_id: String,
) -> Result<atlas_core::types::SmartHomeConnectorSyncResult, String> {
    state
        .core
        .sync_smarthome_connector(&connector_id)
        .await
        .map_err(|e| e.to_string())
}

/// Disconnette un connettore domotico rimuovendo token cifrati e dispositivi importati.
#[tauri::command]
pub fn disconnect_smarthome_connector(
    state: State<'_, AppState>,
    connector_id: String,
) -> Result<atlas_core::types::SmartHomeConnectorInfo, String> {
    state
        .core
        .disconnect_smarthome_connector(&connector_id)
        .map_err(|e| e.to_string())
}

// ============================================================================
// 3.14 Comandi ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19)
// ============================================================================

/// Restituisce informazioni di accoppiamento ATLAS Mesh P2P (URL preferito e PIN di pairing).
///
/// Su desktop interroga `WebBridgeManager` privilegiando l'URL LAN rispetto al loopback.
#[tauri::command]
pub fn get_mesh_info(
    app: AppHandle,
    state: State<'_, AppState>,
) -> atlas_core::types::MeshPairingInfo {
    #[allow(unused_mut)]
    let mut url = "http://127.0.0.1:47821".to_string();
    #[cfg(desktop)]
    if let Some(mgr) = app.try_state::<Arc<WebBridgeManager>>() {
        let st = mgr.status();
        url = st
            .lan_urls
            .first()
            .cloned()
            .unwrap_or(st.local_url);
    }
    let _ = &app;
    state.core.get_mesh_info(&url)
}

/// Rigenera il PIN di accoppiamento ATLAS Mesh invalidando il precedente.
#[tauri::command]
pub fn regenerate_mesh_pin(state: State<'_, AppState>) -> atlas_core::types::MeshPairingInfo {
    state.core.regenerate_mesh_pin()
}

/// Scopre nella rete locale altri nodi ATLAS Mesh annunciati via mDNS.
#[tauri::command]
pub async fn discover_mesh_lan_candidates(
    state: State<'_, AppState>,
) -> Result<Vec<atlas_core::types::MeshLanDiscoveryCandidate>, String> {
    Ok(state.core.discover_mesh_lan_candidates().await)
}

/// Inserisce o aggiorna un nodo peer fidato nella rete ATLAS Mesh P2P.
#[tauri::command]
pub fn upsert_mesh_peer(
    state: State<'_, AppState>,
    input: atlas_core::types::MeshPeerInput,
) -> Result<Vec<atlas_core::types::MeshPeerConfig>, String> {
    state.core.upsert_mesh_peer(input).map_err(|e| e.to_string())
}

/// Rimuove il nodo peer ATLAS Mesh identificato da `id`.
#[tauri::command]
pub fn delete_mesh_peer(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::MeshPeerConfig>, String> {
    state.core.delete_mesh_peer(&id).map_err(|e| e.to_string())
}

/// Esegue uno scambio cifrato di fatti e chat con il nodo peer Mesh indicato.
#[tauri::command]
pub async fn sync_mesh_peer(
    state: State<'_, AppState>,
    peer_id: String,
) -> Result<atlas_core::types::MeshSyncResult, String> {
    Ok(state.core.sync_mesh_peer(&peer_id).await)
}

/// Elenca i manifest dei plugin utente esterni registrati localmente.
#[tauri::command]
pub fn list_user_plugins(state: State<'_, AppState>) -> Vec<atlas_core::types::UserPluginManifest> {
    state.core.list_user_plugins()
}

/// Salva o aggiorna un manifest di plugin utente esterno.
#[tauri::command]
pub fn save_user_plugin(
    state: State<'_, AppState>,
    manifest: atlas_core::types::UserPluginManifest,
) -> Result<Vec<atlas_core::types::UserPluginManifest>, String> {
    state
        .core
        .save_user_plugin(manifest)
        .map_err(|e| e.to_string())
}

/// Elimina il plugin utente esterno identificato da `id`.
#[tauri::command]
pub fn delete_user_plugin(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::UserPluginManifest>, String> {
    state
        .core
        .delete_user_plugin(&id)
        .map_err(|e| e.to_string())
}

