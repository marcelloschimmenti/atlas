//! ATLAS Shell Nativa — Comandi IPC Voce, Notifiche, Workspace, File & Domotica (3.5–3.7)
//!
//! Estratto da `src-tauri/src/lib.rs` per migliorare leggibilità, manutenzione
//! e velocità di compilazione incrementale senza alterare la firma pubblica IPC.

use crate::*;
// ============================================================================
// 3.5 Voci, Sintesi TTS & Audio Locale (STT)
// ============================================================================

/// Restituisce il catalogo delle voci TTS disponibili e la voce attualmente selezionata.
#[tauri::command]
pub fn get_voices(state: State<'_, AppState>) -> Result<VoicesPayload, String> {
    Ok(state.core.get_voices())
}

/// Imposta e persiste la voce TTS attiva identificata da `voice_id`.
#[tauri::command]
pub fn select_voice(state: State<'_, AppState>, voice_id: String) -> Result<SelectVoiceResponse, String> {
    Ok(state.core.select_voice(&voice_id))
}

/// Sintetizza il testo fornito in byte audio grezzi (WAV o MP3 a seconda del motore attivo).
#[tauri::command]
pub async fn synthesize_tts(
    state: State<'_, AppState>,
    text: String,
    voice_id: Option<String>,
) -> Result<Vec<u8>, String> {
    state
        .core
        .synthesize_tts(&text, voice_id.as_deref())
        .await
        .map_err(|e| e.to_string())
}

/// Verifica la disponibilità dei motori vocali locali (es. Piper TTS / Whisper STT).
#[tauri::command]
pub async fn get_local_voice_status(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::LocalVoiceStatus, String> {
    Ok(state.core.get_local_voice_status().await)
}

/// Aggiorna e verifica la configurazione di voce/trascrizione locale.
#[tauri::command]
pub async fn save_local_voice_config(
    state: State<'_, AppState>,
    config: atlas_core::types::LocalVoiceConfig,
) -> Result<atlas_core::types::LocalVoiceStatus, String> {
    state
        .core
        .save_local_voice_config(config)
        .await
        .map_err(|e| e.to_string())
}

/// Scarica un modello vocale gratuito allowlisted (`whisper_*` / `piper_*`) in `voice_models/`.
#[tauri::command]
pub async fn download_local_voice_model(
    state: State<'_, AppState>,
    model_id: String,
) -> Result<atlas_core::types::LocalVoiceStatus, String> {
    state
        .core
        .download_local_voice_model(&model_id)
        .await
        .map_err(|e| e.to_string())
}

/// Scarica ed estrae un eseguibile gratuito ufficiale (`whisper-cli` o `piper`) in `voice_bin/`.
#[tauri::command]
pub async fn install_local_voice_engine(
    state: State<'_, AppState>,
    engine: String,
) -> Result<atlas_core::types::LocalVoiceStatus, String> {
    state
        .core
        .install_local_voice_engine(&engine)
        .await
        .map_err(|e| e.to_string())
}

/// Crea (se mancante) e apre la cartella `voice_models/` nel file manager OS (solo desktop).
#[tauri::command]
pub fn open_voice_models_dir(state: State<'_, AppState>) -> Result<String, String> {
    let dir = state
        .core
        .ensure_voice_models_dir()
        .map_err(|e| e.to_string())?;
    let path_str = dir.to_string_lossy().to_string();

    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg(&path_str)
            .spawn()
            .map_err(|e| format!("Impossibile aprire Esplora file: {e}"))?;
        Ok(path_str)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg(&path_str)
            .spawn()
            .map_err(|e| format!("Impossibile aprire Finder: {e}"))?;
        Ok(path_str)
    }
    #[cfg(all(
        unix,
        not(target_os = "macos"),
        not(target_os = "android"),
        not(target_os = "ios")
    ))]
    {
        let _ = std::process::Command::new("xdg-open")
            .arg(&path_str)
            .spawn()
            .map_err(|e| format!("Impossibile aprire gestore file: {e}"))?;
        Ok(path_str)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = path_str;
        Err("Apertura cartella locale disponibile solo su Desktop.".to_string())
    }
}

/// Trascrive un buffer audio codificato in Base64 usando il motore STT locale configurato.
#[tauri::command]
pub async fn transcribe_local_audio(
    state: State<'_, AppState>,
    audio_base64: String,
    filename: Option<String>,
    language: Option<String>,
) -> Result<atlas_core::types::LocalSttResult, String> {
    Ok(state
        .core
        .transcribe_local_audio(&audio_base64, filename.as_deref(), language.as_deref())
        .await)
}

// ============================================================================
// 3.6 Notifiche, Profilo Dispositivo, Workspace & Controlli OS
// ============================================================================

/// Restituisce le notifiche e i promemoria interni gestiti da `AtlasCore`.
#[tauri::command]
pub fn get_notifications(state: State<'_, AppState>) -> Result<NotifichePayload, String> {
    Ok(state.core.get_notifications())
}

/// Rileva il profilo del dispositivo corrente (tipo, piattaforma, runtime e capacità).
#[tauri::command]
pub fn get_device_profile(
    state: State<'_, AppState>,
    force_refresh: Option<bool>,
) -> Result<DeviceProfile, String> {
    Ok(state.core.get_device_profile(force_refresh.unwrap_or(false)))
}

/// Aggiorna il contesto dispositivo con eventuali override rilevati dal frontend o dal bridge nativo.
#[tauri::command]
pub fn sync_device_context(
    state: State<'_, AppState>,
    context: DeviceContextOverride,
) -> Result<DeviceProfile, String> {
    Ok(state.core.sync_device_context(context))
}

/// Recupera la panoramica aggregata di email e calendario dai provider Workspace collegati.
#[tauri::command]
pub async fn get_workspace_overview(state: State<'_, AppState>) -> Result<WorkspaceOverview, String> {
    Ok(state.core.get_workspace_overview().await)
}

/// Esegue un'azione Workspace esplicitamente approvata dall'utente (`PendingAction`).
#[tauri::command]
pub async fn execute_workspace_action(
    state: State<'_, AppState>,
    action: PendingAction,
) -> Result<WorkspaceActionResult, String> {
    state
        .core
        .execute_workspace_action(&action)
        .await
        .map_err(|e| e.to_string())
}

/// Avvia un'applicazione installata sul sistema operativo in base al nome richiesto.
#[tauri::command]
pub fn launch_app(state: State<'_, AppState>, query: String) -> Result<LaunchAppResponse, String> {
    Ok(state.core.launch_app(&query))
}

/// Legge lo stato corrente dei controlli hardware/multimediali (volume, mute, luminosità).
#[tauri::command]
pub fn get_device_control_state(state: State<'_, AppState>) -> Result<DeviceControlState, String> {
    Ok(state.core.get_device_control_state())
}

/// Esegue un comando multimediale OS (play/pausa, traccia successiva/precedente, volume, mute).
#[tauri::command]
pub fn run_media_control(
    state: State<'_, AppState>,
    action: String,
    value: Option<u8>,
) -> Result<DeviceControlResult, String> {
    state
        .core
        .run_media_control(&action, value)
        .map_err(|e| e.to_string())
}

/// Imposta la luminosità dello schermo al livello percentuale `level` (`0..=100`).
#[tauri::command]
pub fn set_screen_brightness(
    state: State<'_, AppState>,
    level: u8,
) -> Result<DeviceControlResult, String> {
    state
        .core
        .set_screen_brightness(level)
        .map_err(|e| e.to_string())
}

/// Esegue un'azione energetica di sistema (es. blocco schermo, sospensione, riavvio).
#[tauri::command]
pub fn run_power_action(
    state: State<'_, AppState>,
    action: String,
) -> Result<DeviceControlResult, String> {
    state
        .core
        .run_power_action(&action)
        .map_err(|e| e.to_string())
}

/// Acquisisce uno screenshot dello schermo e, se `analyze` è attivo, lo analizza con AI Vision.
#[tauri::command]
pub async fn capture_screenshot(
    state: State<'_, AppState>,
    analyze: Option<bool>,
    prompt: Option<String>,
) -> Result<ScreenshotResult, String> {
    state
        .core
        .capture_screenshot(analyze.unwrap_or(false), prompt.as_deref())
        .await
        .map_err(|e| e.to_string())
}

// ============================================================================
// 3.7 File Locali, Documenti Cloud & Domotica
// ============================================================================

/// Salva la whitelist delle directory locali accessibili da ricerca/lettura file e RAG.
#[tauri::command]
pub fn save_allowed_file_dirs(
    state: State<'_, AppState>,
    dirs: Vec<String>,
) -> Result<Vec<String>, String> {
    state
        .core
        .save_allowed_file_dirs(&dirs)
        .map_err(|e| e.to_string())
}

/// Cerca file nelle directory locali autorizzate secondo la query testuale indicata.
#[tauri::command]
pub fn search_local_files(
    state: State<'_, AppState>,
    query: Option<String>,
    limit: Option<usize>,
) -> Result<LocalFileSearchResult, String> {
    Ok(state
        .core
        .search_local_files(query.as_deref().unwrap_or(""), limit.unwrap_or(40)))
}

/// Legge il contenuto testuale di un file locale verificando che ricada nelle directory consentite.
#[tauri::command]
pub fn read_local_file(
    state: State<'_, AppState>,
    path: String,
    max_chars: Option<usize>,
) -> Result<LocalFileReadResult, String> {
    state
        .core
        .read_local_file(&path, max_chars)
        .map_err(|e| e.to_string())
}

/// Cerca documenti nei provider cloud connessi (Google Drive / OneDrive).
#[tauri::command]
pub async fn search_cloud_documents(
    state: State<'_, AppState>,
    query: Option<String>,
    provider: Option<String>,
    limit: Option<usize>,
) -> Result<CloudDocumentSearchResult, String> {
    Ok(state
        .core
        .search_cloud_documents(
            query.as_deref().unwrap_or(""),
            provider.as_deref(),
            limit.unwrap_or(20),
        )
        .await)
}

/// Scarica e legge il contenuto di un documento cloud, con riassunto AI opzionale.
#[tauri::command]
pub async fn read_cloud_document(
    state: State<'_, AppState>,
    provider: String,
    file_id: String,
    name: Option<String>,
    mime_type: Option<String>,
    summarize: Option<bool>,
) -> Result<CloudDocumentReadResult, String> {
    state
        .core
        .read_cloud_document(
            &provider,
            &file_id,
            name.as_deref().unwrap_or(""),
            mime_type.as_deref().unwrap_or(""),
            summarize.unwrap_or(false),
        )
        .await
        .map_err(|e| e.to_string())
}

/// Restituisce configurazione, dispositivi e scene Smart Home aggiornati.
#[tauri::command]
pub async fn get_smarthome_state(state: State<'_, AppState>) -> Result<SmartHomeState, String> {
    Ok(state.core.get_smarthome_state().await)
}

/// Aggiorna la configurazione dei bridge Smart Home (es. Home Assistant, Hue, webhook).
#[tauri::command]
pub fn save_smarthome_config(
    state: State<'_, AppState>,
    patch: SmartHomeConfigPatch,
) -> Result<SmartHomeConfig, String> {
    state
        .core
        .save_smarthome_config(&patch)
        .map_err(|e| e.to_string())
}

/// Pairing automatico locale con Philips Hue Bridge (dopo pressione tasto fisico).
#[tauri::command]
pub async fn pair_hue_bridge(
    state: State<'_, AppState>,
    bridge_ip: String,
) -> Result<SmartHomeConfig, String> {
    state
        .core
        .pair_hue_bridge(&bridge_ip)
        .await
        .map_err(|e| e.to_string())
}

/// Scambia il codice OAuth di Home Assistant e salva il token nel Vault locale.
#[tauri::command]
pub async fn exchange_ha_oauth_code(
    state: State<'_, AppState>,
    ha_url: String,
    client_id: String,
    code_or_url: String,
) -> Result<SmartHomeConfig, String> {
    state
        .core
        .exchange_ha_oauth_code(&ha_url, &client_id, &code_or_url)
        .await
        .map_err(|e| e.to_string())
}

/// Valida e salva un codice Matter Multi-Admin (11/21 cifre o QR `MT:`).
#[tauri::command]
pub fn save_matter_entry(
    state: State<'_, AppState>,
    label: String,
    room: String,
    payload: String,
    status_override: Option<String>,
) -> Result<atlas_core::matter::MatterCommissionEntry, String> {
    state
        .core
        .save_matter_entry(&label, &room, &payload, status_override.as_deref())
        .map_err(|e| e.to_string())
}

/// Restituisce l'elenco dei dispositivi Matter Multi-Admin salvati localmente.
#[tauri::command]
pub fn list_matter_entries(
    state: State<'_, AppState>,
) -> Vec<atlas_core::matter::MatterCommissionEntry> {
    state.core.list_matter_entries()
}

/// Rimuove un dispositivo Matter Multi-Admin salvato.
#[tauri::command]
pub fn remove_matter_entry(state: State<'_, AppState>, entry_id: String) -> Result<bool, String> {
    state
        .core
        .remove_matter_entry(&entry_id)
        .map_err(|e| e.to_string())
}

/// Avvia il login OAuth 2.0 PKCE S256 su OpenRouter (gratuito, zero Client Secret).
#[tauri::command]
pub fn openrouter_start_oauth(
    state: State<'_, AppState>,
    callback_url: Option<String>,
) -> atlas_core::models::OpenRouterAuthStart {
    state.core.openrouter_start_oauth(callback_url.as_deref())
}

/// Completa il login OAuth PKCE OpenRouter salvando la chiave cifrata nel Vault.
#[tauri::command]
pub async fn openrouter_finish_oauth(
    state: State<'_, AppState>,
    code_or_url: String,
) -> Result<atlas_core::models::OpenRouterStatus, String> {
    state.core.openrouter_finish_oauth(&code_or_url).await
}

/// Restituisce lo stato mascherato della connessione OpenRouter salvata nel Vault.
#[tauri::command]
pub fn openrouter_status(state: State<'_, AppState>) -> atlas_core::models::OpenRouterStatus {
    state.core.openrouter_status()
}

/// Disconnette OpenRouter rimuovendo la chiave dal Vault locale.
#[tauri::command]
pub fn openrouter_disconnect(state: State<'_, AppState>) -> atlas_core::models::OpenRouterStatus {
    state.core.openrouter_disconnect()
}

/// Legge la configurazione push remoto (`ntfy.sh` / `Gotify`) mascherando il token nel Vault.
#[tauri::command]
pub fn get_push_config(state: State<'_, AppState>) -> atlas_core::push_notify::PushNotifyConfig {
    state.core.get_push_config()
}

/// Salva la configurazione push remoto (`ntfy.sh` / `Gotify`) con token cifrato nel Vault.
#[tauri::command]
pub fn save_push_config(
    state: State<'_, AppState>,
    input: atlas_core::push_notify::PushNotifyConfigInput,
) -> Result<atlas_core::push_notify::PushNotifyConfig, String> {
    state.core.save_push_config(input).map_err(|e| e.to_string())
}

/// Invia una notifica di test verso il server push configurato (`ntfy.sh` / `Gotify`).
#[tauri::command]
pub async fn test_push_notification(state: State<'_, AppState>) -> Result<bool, String> {
    state.core.test_push_notification().await.map_err(|e| e.to_string())
}

/// Legge la configurazione backup E2EE `WebDAV` / `Nextcloud` mascherando la password.
#[tauri::command]
pub fn get_webdav_config(state: State<'_, AppState>) -> atlas_core::selfhost_integrations::WebDavConfig {
    state.core.get_webdav_config()
}

/// Salva la configurazione backup E2EE `WebDAV` / `Nextcloud` nel Vault locale.
#[tauri::command]
pub fn save_webdav_config(
    state: State<'_, AppState>,
    input: atlas_core::selfhost_integrations::WebDavConfigInput,
) -> Result<atlas_core::selfhost_integrations::WebDavConfig, String> {
    state.core.save_webdav_config(input).map_err(|e| e.to_string())
}

/// Esporta e carica subito un backup `.atlasbak` cifrato su `WebDAV` / `Nextcloud`.
#[tauri::command]
pub async fn upload_backup_webdav(
    state: State<'_, AppState>,
    passphrase: Option<String>,
    include_keys: bool,
) -> Result<bool, String> {
    state
        .core
        .upload_backup_webdav(passphrase.as_deref(), include_keys)
        .await
        .map_err(|e| e.to_string())
}

/// Scarica e ripristina un backup `.atlasbak` dal server `WebDAV` / `Nextcloud`.
#[tauri::command]
pub async fn restore_backup_webdav(
    state: State<'_, AppState>,
    passphrase: Option<String>,
    mode: String,
) -> Result<BackupImportResponse, String> {
    state
        .core
        .restore_backup_webdav(passphrase.as_deref(), &mode)
        .await
        .map_err(|e| e.to_string())
}

/// Stima tempo/distanza auto tra due coordinate tramite `OSRM`.
#[tauri::command]
pub async fn estimate_travel_time(
    state: State<'_, AppState>,
    from_lat: f64,
    from_lon: f64,
    to_lat: f64,
    to_lon: f64,
) -> Result<atlas_core::ecosystem_connectors::TravelEstimate, String> {
    state
        .core
        .estimate_travel_time(from_lat, from_lon, to_lat, to_lon)
        .await
        .map_err(|e| e.to_string())
}

/// Interroga localmente un inverter fotovoltaico `Fronius Solar API v1`.
#[tauri::command]
pub async fn probe_solar_fronius(
    state: State<'_, AppState>,
    base_url: String,
) -> Result<atlas_core::energy_plus::SolarPowerFlow, String> {
    state
        .core
        .probe_solar_fronius(&base_url)
        .await
        .map_err(|e| e.to_string())
}

/// Interroga localmente un misuratore trifase `Shelly Pro 3EM / EM`.
#[tauri::command]
pub async fn probe_shelly_3em(
    state: State<'_, AppState>,
    base_url: String,
) -> Result<atlas_core::energy_plus::ThreePhaseMeterReading, String> {
    state
        .core
        .probe_shelly_3em(&base_url)
        .await
        .map_err(|e| e.to_string())
}

/// Elenca documenti recenti da `Paperless-ngx`.
#[tauri::command]
pub async fn list_paperless_docs(
    state: State<'_, AppState>,
    base_url: String,
) -> Result<Vec<atlas_core::ecosystem_connectors::PaperlessDocSummary>, String> {
    state
        .core
        .list_paperless_docs(&base_url)
        .await
        .map_err(|e| e.to_string())
}

/// Invia un comando rapido (`play_pause`, `stop`, `mute`) a `Kodi` in LAN.
#[tauri::command]
pub async fn control_kodi_lan(
    state: State<'_, AppState>,
    base_url: String,
    action: String,
) -> Result<bool, String> {
    state
        .core
        .control_kodi_lan(&base_url, &action)
        .await
        .map_err(|e| e.to_string())
}

/// Elenca sessioni attive `Jellyfin` in LAN.
#[tauri::command]
pub async fn list_jellyfin_sessions(
    state: State<'_, AppState>,
    base_url: String,
) -> Result<Vec<atlas_core::ecosystem_connectors::JellyfinSessionSummary>, String> {
    state
        .core
        .list_jellyfin_sessions(&base_url)
        .await
        .map_err(|e| e.to_string())
}

/// Legge gli endpoint LAN salvati per `Fronius` e `Shelly Pro 3EM`.
#[tauri::command]
pub fn get_energy_lan_endpoints(state: State<'_, AppState>) -> atlas_core::energy_plus::EnergyLanEndpoints {
    state.core.get_energy_lan_endpoints()
}

/// Salva gli endpoint LAN validati per `Fronius` e `Shelly Pro 3EM`.
#[tauri::command]
pub fn save_energy_lan_endpoints(
    state: State<'_, AppState>,
    input: atlas_core::energy_plus::EnergyLanEndpoints,
) -> Result<atlas_core::energy_plus::EnergyLanEndpoints, String> {
    state.core.save_energy_lan_endpoints(input).map_err(|e| e.to_string())
}

/// Legge le coordinate Casa ↔ Lavoro salvate per `OSRM`.
#[tauri::command]
pub fn get_commute_coords(state: State<'_, AppState>) -> atlas_core::ecosystem_connectors::CommuteCoords {
    state.core.get_commute_coords()
}

/// Salva le coordinate Casa ↔ Lavoro per `OSRM`.
#[tauri::command]
pub fn save_commute_coords(
    state: State<'_, AppState>,
    coords: atlas_core::ecosystem_connectors::CommuteCoords,
) -> Result<atlas_core::ecosystem_connectors::CommuteCoords, String> {
    state.core.save_commute_coords(coords).map_err(|e| e.to_string())
}

/// Restituisce l'ultimo percorso Vault Obsidian salvato in `kv_meta`.
#[tauri::command]
pub fn get_obsidian_vault_path(state: State<'_, AppState>) -> String {
    state.core.get_obsidian_vault_path()
}

/// Salva il percorso Vault Obsidian in `kv_meta` per ricaricarlo all'avvio.
#[tauri::command]
pub fn save_obsidian_vault_path(state: State<'_, AppState>, path: String) -> Result<(), String> {
    state
        .core
        .save_obsidian_vault_path(&path)
        .map_err(|e| e.to_string())
}

/// Restituisce lo stato locale della rete privata `Tailscale` (`tailscale status --json`).
#[tauri::command]
pub fn get_tailscale_status(state: State<'_, AppState>) -> atlas_core::ecosystem_connectors::TailscaleStatusSummary {
    state.core.get_tailscale_status()
}

/// Restituisce l'URL base `SearXNG` salvato.
#[tauri::command]
pub fn get_searxng_url(state: State<'_, AppState>) -> String {
    state.core.get_searxng_url()
}

/// Restituisce solo il flag booleano di presenza nel Vault per `mistral` e `github_models`.
#[tauri::command]
pub fn get_extra_ai_keys_status(state: State<'_, AppState>) -> std::collections::HashMap<String, bool> {
    state.core.get_extra_ai_keys_status()
}

/// Salva o rimuove nel Vault AES-256-GCM la chiave di `mistral` o `github_models`.
#[tauri::command]
pub fn save_extra_ai_key(
    state: State<'_, AppState>,
    provider_id: String,
    api_key: String,
) -> Result<bool, String> {
    state
        .core
        .save_extra_ai_key(&provider_id, &api_key)
        .map_err(|e| e.to_string())
}

/// Salva o azzera l'URL base `SearXNG`.
#[tauri::command]
pub fn save_searxng_url(state: State<'_, AppState>, url: String) -> Result<String, String> {
    state.core.save_searxng_url(&url).map_err(|e| e.to_string())
}

/// Ispeziona una cartella locale per verificare se è un vault `Obsidian` valido.
#[tauri::command]
pub fn inspect_obsidian_vault(
    state: State<'_, AppState>,
    path: String,
) -> (bool, Vec<atlas_core::ecosystem_connectors::ObsidianNoteEntry>) {
    state.core.inspect_obsidian_vault(&path)
}

/// Inserisce o aggiorna un dispositivo domotico nella configurazione locale.
#[tauri::command]
pub fn upsert_smarthome_device(
    state: State<'_, AppState>,
    device: SmartHomeDevice,
) -> Result<SmartHomeDevice, String> {
    state
        .core
        .upsert_smarthome_device(device)
        .map_err(|e| e.to_string())
}

/// Rimuove il dispositivo domotico identificato da `device_id`.
#[tauri::command]
pub fn remove_smarthome_device(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<bool, String> {
    state
        .core
        .remove_smarthome_device(&device_id)
        .map_err(|e| e.to_string())
}

/// Inserisce o aggiorna una scena domotica composta da azioni multiple.
#[tauri::command]
pub fn upsert_smarthome_scene(
    state: State<'_, AppState>,
    scene: SmartHomeScene,
) -> Result<SmartHomeScene, String> {
    state
        .core
        .upsert_smarthome_scene(scene)
        .map_err(|e| e.to_string())
}

/// Rimuove la scena domotica identificata da `scene_id`.
#[tauri::command]
pub fn remove_smarthome_scene(
    state: State<'_, AppState>,
    scene_id: String,
) -> Result<bool, String> {
    state
        .core
        .remove_smarthome_scene(&scene_id)
        .map_err(|e| e.to_string())
}

/// Invia un comando a un dispositivo domotico, richiedendo `confirmed` per azioni sensibili.
#[tauri::command]
pub async fn run_smarthome_command(
    state: State<'_, AppState>,
    device_id: String,
    command: String,
    value: Option<Value>,
    confirmed: Option<bool>,
) -> Result<SmartHomeCommandResult, String> {
    state
        .core
        .run_smarthome_command(&device_id, &command, value, confirmed.unwrap_or(false))
        .await
        .map_err(|e| e.to_string())
}

/// Esegue una scena domotica multi-dispositivo, con guardia di conferma esplicita.
#[tauri::command]
pub async fn run_smarthome_scene(
    state: State<'_, AppState>,
    scene_id: String,
    confirmed: Option<bool>,
) -> Result<SmartHomeCommandResult, String> {
    state
        .core
        .run_smarthome_scene(&scene_id, confirmed.unwrap_or(false))
        .await
        .map_err(|e| e.to_string())
}

/// Svuota l'elenco delle notifiche interne di ATLAS e restituisce lo stato aggiornato.
#[tauri::command]
pub fn clear_notifications(state: State<'_, AppState>) -> Result<NotifichePayload, String> {
    Ok(state.core.clear_notifications())
}

