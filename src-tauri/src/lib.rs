//! ATLAS Shell Nativa Tauri 2 - Comandi IPC, System Tray e Scorciatoia Opzionale
//!
//! Collega la WebView React 19 al crate condiviso `atlas-core`, gestisce la
//! minimizzazione nella system tray su desktop e registra opzionalmente una
//! scorciatoia globale da tastiera (disattivata di default).

use atlas_core::types::{
    CatalogoModelliAi, DeleteChatResponse, FattoMemoria, ImpostazioniComplete, MemoriaPayload,
    NewChatResponse, NotifichePayload, OpenSavedChatResponse, SavedChatsResponse,
    SelectVoiceResponse, SystemStats, VoicesPayload, WeatherData, WeatherSuggestion,
    DEFAULT_HOTKEY_COMBO,
};
use atlas_core::AtlasCore;
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

#[cfg(desktop)]
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    WindowEvent,
};

#[cfg(desktop)]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

// ============================================================================
// 1. Stato Applicativo & Tipi IPC
// ============================================================================

pub struct AppState {
    pub core: Arc<AtlasCore>,
    pub quitting: AtomicBool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShortcutStatus {
    pub ok: bool,
    pub enabled: bool,
    pub shortcut: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

// ============================================================================
// 2. Helper Finestra, System Tray & Scorciatoia Globale Desktop
// ============================================================================

fn resolve_data_dir(app: &AppHandle) -> PathBuf {
    if let Ok(env_dir) = std::env::var("ATLAS_DATA_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(dir) = app.path().app_config_dir() {
        return dir;
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

#[cfg(desktop)]
fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[cfg(desktop)]
fn toggle_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let is_visible = win.is_visible().unwrap_or(false);
        let is_focused = win.is_focused().unwrap_or(false);
        if is_visible && is_focused {
            let _ = win.hide();
        } else {
            show_main_window(app);
        }
    }
}

#[cfg(desktop)]
fn apply_global_shortcut(app: &AppHandle, enabled: bool, raw_combo: &str) -> ShortcutStatus {
    let combo = if raw_combo.trim().is_empty() {
        DEFAULT_HOTKEY_COMBO.to_string()
    } else {
        raw_combo.trim().to_string()
    };

    if let Err(err) = app.global_shortcut().unregister_all() {
        if !enabled {
            return ShortcutStatus {
                ok: false,
                enabled: false,
                shortcut: combo,
                error: Some(err.to_string()),
            };
        }
    }

    if !enabled {
        return ShortcutStatus {
            ok: true,
            enabled: false,
            shortcut: combo,
            error: None,
        };
    }

    let parsed: Shortcut = match combo.parse() {
        Ok(s) => s,
        Err(err) => {
            return ShortcutStatus {
                ok: false,
                enabled: false,
                shortcut: combo,
                error: Some(format!("Combinazione tasti non valida: {err}")),
            };
        }
    };

    match app.global_shortcut().register(parsed) {
        Ok(()) => ShortcutStatus {
            ok: true,
            enabled: true,
            shortcut: combo,
            error: None,
        },
        Err(err) => ShortcutStatus {
            ok: false,
            enabled: false,
            shortcut: combo,
            error: Some(format!("Scorciatoia non registrabile: {err}")),
        },
    }
}

#[cfg(desktop)]
fn setup_tray_icon(app: &tauri::App) -> tauri::Result<()> {
    let toggle_item = MenuItem::with_id(app, "tray_toggle", "Mostra / Nascondi ATLAS", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "tray_quit", "Esci da ATLAS", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle_item, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("atlas-tray")
        .menu(&menu)
        .tooltip("ATLAS — Assistente AI")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray_toggle" => toggle_main_window(app),
            "tray_quit" => {
                if let Some(st) = app.try_state::<AppState>() {
                    st.quitting.store(true, Ordering::SeqCst);
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

// ============================================================================
// 3. Comandi IPC Tauri 2
// ============================================================================

#[tauri::command]
async fn get_settings(state: State<'_, AppState>, force_refresh: bool) -> Result<ImpostazioniComplete, String> {
    Ok(state.core.get_settings(force_refresh).await)
}

#[tauri::command]
async fn save_settings(state: State<'_, AppState>, patch: Value) -> Result<ImpostazioniComplete, String> {
    Ok(state.core.save_settings(patch).await)
}

#[tauri::command]
async fn sync_models(state: State<'_, AppState>, force_refresh: bool) -> Result<CatalogoModelliAi, String> {
    Ok(state.core.sync_models(force_refresh).await)
}

#[tauri::command]
async fn stream_chat(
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

#[tauri::command]
fn clear_chat(state: State<'_, AppState>) -> Result<(), String> {
    state.core.clear_chat();
    Ok(())
}

#[tauri::command]
fn truncate_chat(state: State<'_, AppState>, keep_count: usize) -> Result<(), String> {
    state.core.truncate_chat(keep_count);
    Ok(())
}

#[tauri::command]
fn fork_chat(state: State<'_, AppState>, keep_count: usize) -> Result<(), String> {
    state.core.fork_chat(keep_count);
    Ok(())
}

#[tauri::command]
fn get_saved_chats(state: State<'_, AppState>) -> Result<SavedChatsResponse, String> {
    Ok(state.core.get_saved_chats())
}

#[tauri::command]
fn new_chat(state: State<'_, AppState>) -> Result<NewChatResponse, String> {
    Ok(state.core.new_chat())
}

#[tauri::command]
fn open_saved_chat(state: State<'_, AppState>, chat_id: String) -> Result<OpenSavedChatResponse, String> {
    Ok(state.core.open_saved_chat(&chat_id))
}

#[tauri::command]
fn delete_saved_chat(state: State<'_, AppState>, chat_id: String) -> Result<DeleteChatResponse, String> {
    Ok(state.core.delete_saved_chat(&chat_id))
}

#[tauri::command]
fn get_memory(state: State<'_, AppState>) -> Result<MemoriaPayload, String> {
    Ok(state.core.get_memory())
}

#[tauri::command]
fn add_memory(state: State<'_, AppState>, testo: String) -> Result<FattoMemoria, String> {
    Ok(state.core.add_memory(&testo))
}

#[tauri::command]
fn delete_memory(state: State<'_, AppState>, fatto_id: u64) -> Result<(), String> {
    state.core.delete_memory(fatto_id);
    Ok(())
}

#[tauri::command]
fn get_stats(state: State<'_, AppState>) -> Result<SystemStats, String> {
    Ok(state.core.get_stats())
}

#[tauri::command]
async fn get_weather(state: State<'_, AppState>, params: String) -> Result<WeatherData, String> {
    Ok(state.core.get_weather(&params).await)
}

#[tauri::command]
async fn suggest_cities(state: State<'_, AppState>, query: String) -> Result<Vec<WeatherSuggestion>, String> {
    Ok(state.core.suggest_cities(&query).await)
}

#[tauri::command]
fn get_voices(state: State<'_, AppState>) -> Result<VoicesPayload, String> {
    Ok(state.core.get_voices())
}

#[tauri::command]
fn select_voice(state: State<'_, AppState>, voice_id: String) -> Result<SelectVoiceResponse, String> {
    Ok(state.core.select_voice(&voice_id))
}

#[tauri::command]
async fn synthesize_tts(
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

#[tauri::command]
fn get_notifications(state: State<'_, AppState>) -> Result<NotifichePayload, String> {
    Ok(state.core.get_notifications())
}

#[tauri::command]
fn clear_notifications(state: State<'_, AppState>) -> Result<NotifichePayload, String> {
    Ok(state.core.clear_notifications())
}

#[tauri::command]
async fn restart_app(state: State<'_, AppState>) -> Result<(), String> {
    state.core.reset_caches().await;
    Ok(())
}

#[tauri::command]
fn shutdown_app(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.quitting.store(true, Ordering::SeqCst);
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn set_global_shortcut(
    app: AppHandle,
    enabled: bool,
    shortcut: Option<String>,
) -> Result<ShortcutStatus, String> {
    #[cfg(desktop)]
    {
        let combo = shortcut.unwrap_or_else(|| DEFAULT_HOTKEY_COMBO.to_string());
        Ok(apply_global_shortcut(&app, enabled, &combo))
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, enabled);
        Ok(ShortcutStatus {
            ok: false,
            enabled: false,
            shortcut: shortcut.unwrap_or_else(|| DEFAULT_HOTKEY_COMBO.to_string()),
            error: Some("Scorciatoia globale disponibile solo su desktop.".to_string()),
        })
    }
}

// ============================================================================
// 4. Bootstrap Applicazione Tauri 2 (Desktop + Mobile)
// ============================================================================

/** Inizializza e avvia il runtime Tauri 2 multipiattaforma di ATLAS. */
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(desktop)]
    let builder = builder.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, _shortcut, event| {
                if event.state() == ShortcutState::Pressed {
                    toggle_main_window(app);
                }
            })
            .build(),
    );

    builder
        .setup(|app| {
            let data_dir = resolve_data_dir(app.handle());
            let core = Arc::new(AtlasCore::new(data_dir));
            let (hotkey_attiva, hotkey_combo) = core.hotkey_config();

            app.manage(AppState {
                core,
                quitting: AtomicBool::new(false),
            });

            #[cfg(desktop)]
            {
                setup_tray_icon(app)?;
                // Registra la scorciatoia solo se abilitata esplicitamente dall'utente
                if hotkey_attiva {
                    let _ = apply_global_shortcut(app.handle(), true, &hotkey_combo);
                }
            }

            #[cfg(not(desktop))]
            let _ = (hotkey_attiva, hotkey_combo);

            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(desktop)]
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let should_quit = window
                        .app_handle()
                        .try_state::<AppState>()
                        .map(|s| s.quitting.load(Ordering::SeqCst))
                        .unwrap_or(false);
                    if !should_quit {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
            #[cfg(not(desktop))]
            let _ = (window, event);
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            sync_models,
            stream_chat,
            clear_chat,
            truncate_chat,
            fork_chat,
            get_saved_chats,
            new_chat,
            open_saved_chat,
            delete_saved_chat,
            get_memory,
            add_memory,
            delete_memory,
            get_stats,
            get_weather,
            suggest_cities,
            get_voices,
            select_voice,
            synthesize_tts,
            get_notifications,
            clear_notifications,
            restart_app,
            shutdown_app,
            set_global_shortcut,
        ])
        .run(tauri::generate_context!())
        .expect("Errore critico avvio runtime Tauri ATLAS");
}
