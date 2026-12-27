//! ATLAS Shell Nativa — Comandi IPC Core, Memoria, Cloud Sync, Sistema & Meteo (3.1–3.4)
//!
//! Estratto da `src-tauri/src/lib.rs` per migliorare leggibilità, manutenzione
//! e velocità di compilazione incrementale senza alterare la firma pubblica IPC.

use crate::*;
// ============================================================================
// 3.1 Impostazioni, Modelli & Chat
// ============================================================================

/// Restituisce tutte le impostazioni correnti di ATLAS (con refresh opzionale da disco/remoto).
#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>, force_refresh: bool) -> Result<ImpostazioniComplete, String> {
    Ok(state.core.get_settings(force_refresh).await)
}

/// Applica una patch parziale JSON alle impostazioni e le persiste su `atlas.db`/`vault.enc`.
#[tauri::command]
pub async fn save_settings(state: State<'_, AppState>, patch: Value) -> Result<ImpostazioniComplete, String> {
    Ok(state.core.save_settings(patch).await)
}

/// Sincronizza e restituisce il catalogo aggiornato dei modelli AI disponibili per i provider configurati.
#[tauri::command]
pub async fn sync_models(state: State<'_, AppState>, force_refresh: bool) -> Result<CatalogoModelliAi, String> {
    Ok(state.core.sync_models(force_refresh).await)
}

/// Avvia lo streaming di una risposta chat emettendo ogni evento su `atlas://chat-stream/{stream_id}`.
#[tauri::command]
pub async fn stream_chat(
    app: AppHandle,
    state: State<'_, AppState>,
    stream_id: String,
    message: String,
    weather_context: Option<WeatherData>,
) -> Result<(), String> {
    let channel = format!("atlas://chat-stream/{stream_id}");
    state
        .core
        .stream_chat(&message, weather_context, |evt| {
            let _ = app.emit(&channel, evt);
        })
        .await;
    Ok(())
}

/// Svuota i messaggi della conversazione attiva senza eliminare le chat salvate in archivio.
#[tauri::command]
pub fn clear_chat(state: State<'_, AppState>) -> Result<(), String> {
    state.core.clear_chat();
    Ok(())
}

/// Tronca la conversazione attiva mantenendo solo i primi `keep_count` messaggi.
#[tauri::command]
pub fn truncate_chat(state: State<'_, AppState>, keep_count: usize) -> Result<(), String> {
    state.core.truncate_chat(keep_count);
    Ok(())
}

/// Crea un ramo (fork) della chat attiva a partire dai primi `keep_count` messaggi.
#[tauri::command]
pub fn fork_chat(state: State<'_, AppState>, keep_count: usize) -> Result<(), String> {
    state.core.fork_chat(keep_count);
    Ok(())
}

/// Restituisce l'elenco delle conversazioni archiviate localmente in SQLite.
#[tauri::command]
pub fn get_saved_chats(state: State<'_, AppState>) -> Result<SavedChatsResponse, String> {
    Ok(state.core.get_saved_chats())
}

/// Archivia la conversazione corrente (se non vuota) e ne apre una nuova vuota.
#[tauri::command]
pub fn new_chat(state: State<'_, AppState>) -> Result<NewChatResponse, String> {
    Ok(state.core.new_chat())
}

/// Carica come conversazione attiva la chat identificata da `chat_id`.
#[tauri::command]
pub fn open_saved_chat(state: State<'_, AppState>, chat_id: String) -> Result<OpenSavedChatResponse, String> {
    Ok(state.core.open_saved_chat(&chat_id))
}

/// Elimina definitivamente dall'archivio locale la chat identificata da `chat_id`.
#[tauri::command]
pub fn delete_saved_chat(state: State<'_, AppState>, chat_id: String) -> Result<DeleteChatResponse, String> {
    Ok(state.core.delete_saved_chat(&chat_id))
}

// ============================================================================
// 3.2 Memoria, Archiviazione FTS5 & Backup
// ============================================================================

/// Restituisce l'elenco dei fatti memorizzati in memoria a lungo termine.
#[tauri::command]
pub fn get_memory(state: State<'_, AppState>) -> Result<MemoriaPayload, String> {
    Ok(state.core.get_memory())
}

/// Aggiunge un nuovo fatto testuale alla memoria persistente di ATLAS.
#[tauri::command]
pub fn add_memory(state: State<'_, AppState>, testo: String) -> Result<FattoMemoria, String> {
    Ok(state.core.add_memory(&testo))
}

/// Rimuove il fatto con identificativo `fatto_id` dalla memoria persistente.
#[tauri::command]
pub fn delete_memory(state: State<'_, AppState>, fatto_id: u64) -> Result<(), String> {
    state.core.delete_memory(fatto_id);
    Ok(())
}

/// Restituisce lo stato di archiviazione locale (`atlas.db`, `vault.enc`, dimensioni e conteggi).
#[tauri::command]
pub fn get_storage_status(state: State<'_, AppState>) -> Result<StorageStatus, String> {
    Ok(state.core.get_storage_status())
}

/// Esegue una ricerca full-text (FTS5) nei fatti memorizzati e nelle chat archiviate.
#[tauri::command]
pub fn search_memory(
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
) -> Result<MemorySearchResult, String> {
    Ok(state.core.search_memory(&query, limit.unwrap_or(20)))
}

/// Esporta un backup JSON (eventualmente cifrato con `passphrase` e inclusivo di chiavi API).
#[tauri::command]
pub fn export_backup(
    state: State<'_, AppState>,
    passphrase: Option<String>,
    include_keys: bool,
) -> Result<BackupExportResponse, String> {
    state
        .core
        .export_backup(passphrase.as_deref(), include_keys)
        .map_err(|e| e.to_string())
}

/// Importa un backup JSON (in chiaro o cifrato) con strategia `merge` o sostituzione.
#[tauri::command]
pub async fn import_backup(
    state: State<'_, AppState>,
    content: String,
    passphrase: Option<String>,
    mode: Option<String>,
) -> Result<BackupImportResponse, String> {
    state
        .core
        .import_backup(&content, passphrase.as_deref(), mode.as_deref().unwrap_or("merge"))
        .await
        .map_err(|e| e.to_string())
}

// ============================================================================
// 3.3 Cloud Sync & Continuità Multi-Dispositivo
// ============================================================================

/// Restituisce lo stato di connessione e sincronizzazione per tutti i provider cloud (Google/Microsoft).
#[tauri::command]
pub fn get_cloud_sync_status(state: State<'_, AppState>) -> Result<CloudSyncStatus, String> {
    Ok(state.core.get_cloud_sync_status())
}

/// Salva le credenziali OAuth (Client ID e secret opzionale) per Google Drive/Workspace.
#[tauri::command]
pub fn configure_google_oauth(
    state: State<'_, AppState>,
    client_id: String,
    client_secret: Option<String>,
) -> Result<CloudSyncStatus, String> {
    state
        .core
        .configure_google_oauth(&client_id, client_secret.as_deref())
        .map_err(|e| e.to_string())
}

/// Salva le credenziali OAuth per un provider cloud generico (`google` o `microsoft`).
#[tauri::command]
pub fn configure_cloud_oauth(
    state: State<'_, AppState>,
    provider: String,
    client_id: String,
    client_secret: Option<String>,
) -> Result<CloudSyncStatus, String> {
    state
        .core
        .configure_cloud_oauth(&provider, &client_id, client_secret.as_deref())
        .map_err(|e| e.to_string())
}

/// Avvia il flusso OAuth Google (`pkce` o `device`) e restituisce URL/codice per il browser.
#[tauri::command]
pub async fn start_google_auth(
    state: State<'_, AppState>,
    flow: Option<String>,
) -> Result<GoogleAuthStartResponse, String> {
    state
        .core
        .start_google_auth(flow.as_deref().unwrap_or("pkce"))
        .await
        .map_err(|e| e.to_string())
}

/// Avvia il flusso OAuth (`pkce` o `device`) per il provider cloud specificato.
#[tauri::command]
pub async fn start_cloud_auth(
    state: State<'_, AppState>,
    provider: String,
    flow: Option<String>,
) -> Result<GoogleAuthStartResponse, String> {
    state
        .core
        .start_cloud_auth(&provider, flow.as_deref().unwrap_or("pkce"))
        .await
        .map_err(|e| e.to_string())
}

/// Annulla un tentativo di autenticazione Google OAuth attualmente in attesa.
#[tauri::command]
pub fn cancel_google_auth(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.core.cancel_google_auth())
}

/// Annulla il flusso OAuth cloud attualmente in attesa (alias multiproviders).
#[tauri::command]
pub fn cancel_cloud_auth(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.core.cancel_google_auth())
}

/// Disconnette l'account Google rimuovendo i token OAuth salvati nel Vault locale.
#[tauri::command]
pub fn disconnect_google(state: State<'_, AppState>) -> Result<CloudSyncStatus, String> {
    state.core.disconnect_google().map_err(|e| e.to_string())
}

/// Disconnette il provider cloud indicato (`google` o `microsoft`) eliminando i relativi token.
#[tauri::command]
pub fn disconnect_cloud(state: State<'_, AppState>, provider: String) -> Result<CloudSyncStatus, String> {
    state
        .core
        .disconnect_cloud(&provider)
        .map_err(|e| e.to_string())
}

/// Memorizza nel Vault la passphrase di cifratura cloud e la preferenza `include_keys`.
#[tauri::command]
pub fn save_cloud_passphrase(
    state: State<'_, AppState>,
    passphrase: Option<String>,
    include_keys: Option<bool>,
) -> Result<CloudSyncStatus, String> {
    state
        .core
        .save_cloud_passphrase(passphrase.as_deref(), include_keys.unwrap_or(false))
        .map_err(|e| e.to_string())
}

/// Aggiorna nel Vault la preferenza `include_keys` mantenendo intatta la passphrase E2EE salvata.
#[tauri::command]
pub fn set_cloud_include_keys(
    state: State<'_, AppState>,
    include_keys: bool,
) -> Result<CloudSyncStatus, String> {
    state
        .core
        .set_cloud_include_keys(include_keys)
        .map_err(|e| e.to_string())
}

/// Esegue upload, download o sincronizzazione bidirezionale cifrata su Google Drive.
#[tauri::command]
pub async fn sync_google_drive(
    state: State<'_, AppState>,
    action: Option<String>,
    passphrase: Option<String>,
    include_keys: Option<bool>,
) -> Result<CloudSyncActionResponse, String> {
    state
        .core
        .sync_google_drive(
            action.as_deref().unwrap_or("sync"),
            passphrase.as_deref(),
            include_keys.unwrap_or(false),
        )
        .await
        .map_err(|e| e.to_string())
}

/// Esegue l'azione di sincronizzazione (`sync`, `push`, `pull`) sul provider cloud scelto.
#[tauri::command]
pub async fn sync_cloud(
    state: State<'_, AppState>,
    provider: String,
    action: Option<String>,
    passphrase: Option<String>,
    include_keys: Option<bool>,
) -> Result<CloudSyncActionResponse, String> {
    state
        .core
        .sync_cloud(
            &provider,
            action.as_deref().unwrap_or("sync"),
            passphrase.as_deref(),
            include_keys.unwrap_or(false),
        )
        .await
        .map_err(|e| e.to_string())
}

/// Restituisce lo stato della continuità multi-dispositivo (auto-sync e session handoff pendente).
#[tauri::command]
pub fn get_continuity_state(state: State<'_, AppState>) -> Result<ContinuityState, String> {
    Ok(state.core.get_continuity_state())
}

/// Configura intervallo, provider, policy batteria/background e ora del backup giornaliero automatico.
#[tauri::command]
pub fn configure_auto_sync(
    state: State<'_, AppState>,
    enabled: bool,
    provider: Option<String>,
    interval_minutes: Option<u32>,
    pause_on_low_battery: Option<bool>,
    allow_background: Option<bool>,
    daily_backup_hour: Option<i32>,
) -> Result<ContinuityState, String> {
    state
        .core
        .configure_auto_sync(
            enabled,
            provider.as_deref(),
            interval_minutes,
            pause_on_low_battery,
            allow_background,
            daily_backup_hour,
        )
        .map_err(|e| e.to_string())
}

/// Esegue un ciclo di sincronizzazione automatica motivato da `reason` (es. `check`, `shutdown`).
#[tauri::command]
pub async fn run_auto_sync(
    state: State<'_, AppState>,
    reason: Option<String>,
) -> Result<AutoSyncResponse, String> {
    Ok(state
        .core
        .run_auto_sync(reason.as_deref().unwrap_or("check"))
        .await)
}

/// Accetta la sessione ricevuta in handoff da un altro dispositivo ATLAS sincronizzato.
#[tauri::command]
pub fn accept_session_handoff(state: State<'_, AppState>) -> Result<HandoffActionResponse, String> {
    state
        .core
        .accept_session_handoff()
        .map_err(|e| e.to_string())
}

/// Ignora e rimuove il banner di handoff di sessione attualmente proposto.
#[tauri::command]
pub fn dismiss_session_handoff(state: State<'_, AppState>) -> Result<ContinuityState, String> {
    Ok(state.core.dismiss_session_handoff())
}

// ============================================================================
// 3.4 Apertura URL Esterni, Sistema & Meteo
// ============================================================================

/// Verifica se un URL esterno è ammesso dalla allowlist stretta di `open_external_url`.
///
/// Consente:
/// - istanze Home Assistant (`/auth/authorize?` su HTTP/HTTPS, prive di spazi o caratteri di controllo);
/// - domini ufficiali Google, Microsoft, OpenRouter e console API AI;
/// - collegamenti diretti messaggistica (`https://wa.me/`, `https://web.whatsapp.com/`, `https://t.me/`).
pub(crate) fn is_allowed_external_url(url: &str) -> bool {
    let clean = url.trim();
    if clean.is_empty() || clean.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    // Consente l'avvio del login OAuth Home Assistant (IndieAuth) su istanze locali
    // (es. http://homeassistant.local:8123) o remote HTTPS (es. Nabu Casa).
    let is_local_ha_oauth = (clean.starts_with("http://") || clean.starts_with("https://"))
        && clean.contains("/auth/authorize?");
    is_local_ha_oauth
        || clean.starts_with("https://accounts.google.com/")
        || clean.starts_with("https://www.google.com/device")
        || clean.starts_with("https://console.cloud.google.com/")
        || clean.starts_with("https://www.google.com/calendar/")
        || clean.starts_with("https://calendar.google.com/")
        || clean.starts_with("https://login.microsoftonline.com/")
        || clean.starts_with("https://microsoft.com/devicelogin")
        || clean.starts_with("https://www.microsoft.com/devicelogin")
        || clean.starts_with("https://portal.azure.com/")
        || clean.starts_with("https://entra.microsoft.com/")
        || clean.starts_with("https://outlook.live.com/")
        || clean.starts_with("https://outlook.office.com/")
        || clean.starts_with("https://outlook.office365.com/")
        || clean.starts_with("https://openrouter.ai/")
        || clean.starts_with("https://aistudio.google.com/")
        || clean.starts_with("https://console.groq.com/")
        || clean.starts_with("https://platform.openai.com/")
        || clean.starts_with("https://console.anthropic.com/")
        || clean.starts_with("https://wa.me/")
        || clean.starts_with("https://web.whatsapp.com/")
        || clean.starts_with("https://t.me/")
}

/// Apre un URL HTTPS esterno nel browser di sistema dopo validazione contro una allowlist stretta.
///
/// ### Sicurezza
/// Sono ammessi esclusivamente domini ufficiali Google, Microsoft, OpenRouter, portali AI
/// (`aistudio.google.com`, `console.groq.com`, `platform.openai.com`, `console.anthropic.com`),
/// link diretti WhatsApp/Telegram (`wa.me`, `web.whatsapp.com`, `t.me`) e gli URL OAuth
/// Home Assistant (`/auth/authorize?`, privi di spazi o caratteri di controllo).
/// Su Windows richiama direttamente la API
/// Win32 `ShellExecuteW` per evitare che `cmd.exe` interpreti o tronchi la query string
/// al primo carattere `&`. Su mobile restituisce `Ok(false)` (gestito dal layer nativo).
#[tauri::command]
pub fn open_external_url(url: String) -> Result<bool, String> {
    let clean = url.trim();
    if !is_allowed_external_url(clean) {
        return Err("URL esterno non consentito per motivi di sicurezza.".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }

        let op: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
        let target: Vec<u16> = OsStr::new(clean).encode_wide().chain(Some(0)).collect();
        // Chiamata diretta Win32 per evitare che cmd.exe tronchi gli URL al primo `&`.
        // Per convenzione Win32 `ShellExecuteW`, un valore di ritorno `<= 32` indica un errore.
        let rc = unsafe {
            ShellExecuteW(
                0,
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if rc <= 32 {
            return Err(format!("Impossibile aprire il browser (ShellExecuteW={rc})."));
        }
        Ok(true)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(clean)
            .spawn()
            .map_err(|e| format!("Impossibile aprire il browser: {e}"))?;
        Ok(true)
    }
    #[cfg(all(
        unix,
        not(target_os = "macos"),
        not(target_os = "android"),
        not(target_os = "ios")
    ))]
    {
        std::process::Command::new("xdg-open")
            .arg(clean)
            .spawn()
            .map_err(|e| format!("Impossibile aprire il browser: {e}"))?;
        Ok(true)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = clean;
        Ok(false)
    }
}

/// Rileva le statistiche hardware correnti del dispositivo (CPU, RAM, batteria, disco).
#[tauri::command]
pub fn get_stats(state: State<'_, AppState>) -> Result<SystemStats, String> {
    Ok(state.core.get_stats())
}

/// Recupera i dati meteo aggiornati per la località o le coordinate indicate in `params`.
#[tauri::command]
pub async fn get_weather(state: State<'_, AppState>, params: String) -> Result<WeatherData, String> {
    Ok(state.core.get_weather(&params).await)
}

/// Restituisce suggerimenti di autocompletamento città per la configurazione meteo.
#[tauri::command]
pub async fn suggest_cities(state: State<'_, AppState>, query: String) -> Result<Vec<WeatherSuggestion>, String> {
    Ok(state.core.suggest_cities(&query).await)
}

