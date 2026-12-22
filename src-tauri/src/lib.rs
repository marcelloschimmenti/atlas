//! ATLAS Shell Nativa Tauri 2 - Comandi IPC, System Tray e Scorciatoia Opzionale
//!
//! Collega la WebView React 19 al crate condiviso `atlas-core`, gestisce la
//! minimizzazione nella system tray su desktop e registra opzionalmente una
//! scorciatoia globale da tastiera (disattivata di default).

use atlas_core::types::{
    AutoSyncResponse, BackupExportResponse, BackupImportResponse, CatalogoModelliAi,
    CloudDocumentReadResult, CloudDocumentSearchResult, CloudSyncActionResponse, CloudSyncStatus,
    ContinuityState, DeleteChatResponse,
    DeviceContextOverride, DeviceProfile, FattoMemoria, GoogleAuthStartResponse,
    HandoffActionResponse, ImpostazioniComplete, LaunchAppResponse, MemoriaPayload,
    MemorySearchResult, NewChatResponse, NotifichePayload, OpenSavedChatResponse, PendingAction,
    ProactiveEvaluateResponse, ProactivePreferences, ProactiveState, SavedChatsResponse,
    SelectVoiceResponse, StorageStatus, SystemStats, VoicesPayload, WeatherData,
    WeatherSuggestion, WorkspaceActionResult, WorkspaceOverview, DEFAULT_HOTKEY_COMBO,
    DeviceControlResult, DeviceControlState, LocalFileReadResult, LocalFileSearchResult,
    ScreenshotResult, SmartHomeCommandResult, SmartHomeConfig, SmartHomeConfigPatch,
    SmartHomeDevice, SmartHomeScene, SmartHomeState,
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
mod web_bridge;

#[cfg(desktop)]
use web_bridge::{WebBridgeManager, WebBridgeStatus};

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

#[derive(Debug, Clone, Serialize)]
pub struct AutostartStatus {
    pub ok: bool,
    pub enabled: bool,
    pub supported: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[cfg(not(desktop))]
#[derive(Debug, Clone, Serialize)]
pub struct WebBridgeStatus {
    pub supported: bool,
    pub running: bool,
    pub enabled: bool,
    pub lan_enabled: bool,
    pub port: u16,
    pub bind_addr: String,
    pub local_url: String,
    pub lan_urls: Vec<String>,
    pub access_token: String,
    pub last_error: Option<String>,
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
fn open_quick_overlay(app: &AppHandle, source: &str) {
    show_main_window(app);
    let _ = app.emit("atlas://quick-overlay", serde_json::json!({ "source": source }));
}

#[cfg(desktop)]
fn toggle_main_window(app: &AppHandle, source: &str) {
    if let Some(win) = app.get_webview_window("main") {
        let is_visible = win.is_visible().unwrap_or(false);
        let is_focused = win.is_focused().unwrap_or(false);
        if is_visible && is_focused {
            let _ = win.hide();
        } else {
            open_quick_overlay(app, source);
        }
    }
}

/// Converte un colore esadecimale CSS (`#RRGGBB` o `#RGB`) nel formato Windows `COLORREF` (`0x00BBGGRR`).
#[cfg(target_os = "windows")]
fn parse_hex_colorref(hex: &str) -> Option<u32> {
    let raw = hex.trim().trim_start_matches('#');
    let expanded = match raw.len() {
        3 => {
            let mut out = String::with_capacity(6);
            for ch in raw.chars() {
                out.push(ch);
                out.push(ch);
            }
            out
        }
        6 => raw.to_string(),
        _ => return None,
    };
    let r = u32::from_str_radix(&expanded[0..2], 16).ok()?;
    let g = u32::from_str_radix(&expanded[2..4], 16).ok()?;
    let b = u32::from_str_radix(&expanded[4..6], 16).ok()?;
    Some((b << 16) | (g << 8) | r)
}

/// Sincronizza tema (chiaro/scuro) e colore della barra del titolo nativa desktop con l'HUD di ATLAS.
#[cfg(desktop)]
fn apply_desktop_window_theme(app: &AppHandle, light: bool, bg_hex: Option<&str>) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let theme = if light {
        tauri::Theme::Light
    } else {
        tauri::Theme::Dark
    };
    let _ = win.set_theme(Some(theme));

    #[cfg(target_os = "windows")]
    if let Ok(hwnd) = win.hwnd() {
        const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
        const DWMWA_CAPTION_COLOR: u32 = 35;
        const DWMWA_TEXT_COLOR: u32 = 36;

        #[link(name = "dwmapi")]
        extern "system" {
            fn DwmSetWindowAttribute(
                hwnd: isize,
                dw_attribute: u32,
                pv_attribute: *const std::ffi::c_void,
                cb_attribute: u32,
            ) -> i32;
        }

        let dark_mode: i32 = if light { 0 } else { 1 };
        let caption_color: u32 = bg_hex
            .and_then(parse_hex_colorref)
            .unwrap_or(if light { 0x00fbf4ee } else { 0x000f0904 });
        let text_color: u32 = if light { 0x002a170f } else { 0x00f8e8d8 };

        unsafe {
            let hwnd_val = hwnd.0 as isize;
            let _ = DwmSetWindowAttribute(
                hwnd_val,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark_mode as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd_val,
                DWMWA_CAPTION_COLOR,
                (&caption_color as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd_val,
                DWMWA_TEXT_COLOR,
                (&text_color as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    #[cfg(not(target_os = "windows"))]
    let _ = bg_hex;
}

#[cfg(target_os = "windows")]
fn read_autostart_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("reg.exe")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "ATLAS",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn autostart_plist_path() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .map(|h| PathBuf::from(h).join("Library/LaunchAgents/com.atlas.assistant.plist"))
}

#[cfg(target_os = "macos")]
fn read_autostart_enabled() -> bool {
    autostart_plist_path()
        .map(|p| p.exists())
        .unwrap_or(false)
}

#[cfg(all(
    unix,
    not(target_os = "macos"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
fn autostart_desktop_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return Some(PathBuf::from(xdg.trim()).join("autostart/atlas.desktop"));
        }
    }
    std::env::var("HOME")
        .ok()
        .map(|h| PathBuf::from(h).join(".config/autostart/atlas.desktop"))
}

#[cfg(all(
    unix,
    not(target_os = "macos"),
    not(target_os = "android"),
    not(target_os = "ios")
))]
fn read_autostart_enabled() -> bool {
    autostart_desktop_path()
        .map(|p| p.exists())
        .unwrap_or(false)
}

#[cfg(desktop)]
fn apply_autostart(enabled: bool) -> AutostartStatus {
    let exe_path = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            return AutostartStatus {
                ok: false,
                enabled: read_autostart_enabled(),
                supported: true,
                error: Some(format!("Percorso eseguibile non rilevato: {e}")),
            };
        }
    };
    let exe_str = exe_path.to_string_lossy().to_string();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = if enabled {
            let cmd_val = format!("\"{exe_str}\" --autostart");
            std::process::Command::new("reg.exe")
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "ATLAS",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &cmd_val,
                    "/f",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
        } else {
            std::process::Command::new("reg.exe")
                .args([
                    "delete",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "ATLAS",
                    "/f",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
        };
        match out {
            Ok(o) if o.status.success() || (!enabled && !read_autostart_enabled()) => AutostartStatus {
                ok: true,
                enabled,
                supported: true,
                error: None,
            },
            Ok(o) => AutostartStatus {
                ok: false,
                enabled: read_autostart_enabled(),
                supported: true,
                error: Some(String::from_utf8_lossy(&o.stderr).trim().to_string()),
            },
            Err(e) => AutostartStatus {
                ok: false,
                enabled: read_autostart_enabled(),
                supported: true,
                error: Some(e.to_string()),
            },
        }
    }

    #[cfg(target_os = "macos")]
    {
        let Some(plist) = autostart_plist_path() else {
            return AutostartStatus {
                ok: false,
                enabled: false,
                supported: true,
                error: Some("HOME non definita".to_string()),
            };
        };
        let res = if enabled {
            if let Some(parent) = plist.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let content = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>com.atlas.assistant</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe_str}</string>
    <string>--autostart</string>
  </array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
            );
            std::fs::write(&plist, content)
        } else if plist.exists() {
            std::fs::remove_file(&plist)
        } else {
            Ok(())
        };
        match res {
            Ok(()) => AutostartStatus {
                ok: true,
                enabled,
                supported: true,
                error: None,
            },
            Err(e) => AutostartStatus {
                ok: false,
                enabled: read_autostart_enabled(),
                supported: true,
                error: Some(e.to_string()),
            },
        }
    }

    #[cfg(all(
        unix,
        not(target_os = "macos"),
        not(target_os = "android"),
        not(target_os = "ios")
    ))]
    {
        let Some(desktop_file) = autostart_desktop_path() else {
            return AutostartStatus {
                ok: false,
                enabled: false,
                supported: true,
                error: Some("Directory ~/.config non individuata".to_string()),
            };
        };
        let res = if enabled {
            if let Some(parent) = desktop_file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let content = format!(
                "[Desktop Entry]\nType=Application\nVersion=1.0\nName=ATLAS\nComment=Assistente AI Personale ATLAS\nExec=\"{exe_str}\" --autostart\nX-GNOME-Autostart-enabled=true\nTerminal=false\n"
            );
            std::fs::write(&desktop_file, content)
        } else if desktop_file.exists() {
            std::fs::remove_file(&desktop_file)
        } else {
            Ok(())
        };
        match res {
            Ok(()) => AutostartStatus {
                ok: true,
                enabled,
                supported: true,
                error: None,
            },
            Err(e) => AutostartStatus {
                ok: false,
                enabled: read_autostart_enabled(),
                supported: true,
                error: Some(e.to_string()),
            },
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
    let overlay_item = MenuItem::with_id(app, "tray_overlay", "Richiamo Rapido (Overlay)", true, None::<&str>)?;
    let toggle_item = MenuItem::with_id(app, "tray_toggle", "Mostra / Nascondi ATLAS", true, None::<&str>)?;
    let restart_item = MenuItem::with_id(app, "tray_restart", "Riavvia / Reset cache", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "tray_quit", "Esci da ATLAS", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&overlay_item, &toggle_item, &restart_item, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("atlas-tray")
        .menu(&menu)
        .tooltip("ATLAS — Assistente AI")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray_overlay" => open_quick_overlay(app, "tray"),
            "tray_toggle" => toggle_main_window(app, "tray_toggle"),
            "tray_restart" => {
                let app_handle = app.clone();
                let core_opt = app.try_state::<AppState>().map(|st| st.core.clone());
                let bridge_opt = app
                    .try_state::<Arc<WebBridgeManager>>()
                    .map(|st| st.inner().clone());
                tauri::async_runtime::spawn(async move {
                    if let Some(core) = core_opt {
                        let _ = core.save_current_chat();
                        core.reset_caches().await;
                    }
                    if let Some(bridge) = bridge_opt {
                        let _ = bridge.start_or_restart(app_handle.clone()).await;
                    }
                    let _ = app_handle.emit(
                        "atlas://cache-reset",
                        serde_json::json!({ "source": "tray" }),
                    );
                });
            }
            "tray_quit" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
                let core_opt = app.try_state::<AppState>().map(|st| {
                    st.quitting.store(true, Ordering::SeqCst);
                    st.core.clone()
                });
                let app_handle = app.clone();
                if let Some(core) = core_opt {
                    tauri::async_runtime::spawn(async move {
                        flush_and_sync_before_exit(core).await;
                        app_handle.exit(0);
                    });
                } else {
                    app.exit(0);
                }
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
fn get_storage_status(state: State<'_, AppState>) -> Result<StorageStatus, String> {
    Ok(state.core.get_storage_status())
}

#[tauri::command]
fn search_memory(
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
) -> Result<MemorySearchResult, String> {
    Ok(state.core.search_memory(&query, limit.unwrap_or(20)))
}

#[tauri::command]
fn export_backup(
    state: State<'_, AppState>,
    passphrase: Option<String>,
    include_keys: bool,
) -> Result<BackupExportResponse, String> {
    state
        .core
        .export_backup(passphrase.as_deref(), include_keys)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn import_backup(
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

#[tauri::command]
fn get_cloud_sync_status(state: State<'_, AppState>) -> Result<CloudSyncStatus, String> {
    Ok(state.core.get_cloud_sync_status())
}

#[tauri::command]
fn configure_google_oauth(
    state: State<'_, AppState>,
    client_id: String,
    client_secret: Option<String>,
) -> Result<CloudSyncStatus, String> {
    state
        .core
        .configure_google_oauth(&client_id, client_secret.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn configure_cloud_oauth(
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

#[tauri::command]
async fn start_google_auth(
    state: State<'_, AppState>,
    flow: Option<String>,
) -> Result<GoogleAuthStartResponse, String> {
    state
        .core
        .start_google_auth(flow.as_deref().unwrap_or("pkce"))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn start_cloud_auth(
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

#[tauri::command]
fn cancel_google_auth(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.core.cancel_google_auth())
}

#[tauri::command]
fn cancel_cloud_auth(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.core.cancel_google_auth())
}

#[tauri::command]
fn disconnect_google(state: State<'_, AppState>) -> Result<CloudSyncStatus, String> {
    state.core.disconnect_google().map_err(|e| e.to_string())
}

#[tauri::command]
fn disconnect_cloud(state: State<'_, AppState>, provider: String) -> Result<CloudSyncStatus, String> {
    state
        .core
        .disconnect_cloud(&provider)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_cloud_passphrase(
    state: State<'_, AppState>,
    passphrase: Option<String>,
    include_keys: Option<bool>,
) -> Result<CloudSyncStatus, String> {
    state
        .core
        .save_cloud_passphrase(passphrase.as_deref(), include_keys.unwrap_or(false))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_google_drive(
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

#[tauri::command]
async fn sync_cloud(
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

#[tauri::command]
fn get_continuity_state(state: State<'_, AppState>) -> Result<ContinuityState, String> {
    Ok(state.core.get_continuity_state())
}

#[tauri::command]
fn configure_auto_sync(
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

#[tauri::command]
async fn run_auto_sync(
    state: State<'_, AppState>,
    reason: Option<String>,
) -> Result<AutoSyncResponse, String> {
    Ok(state
        .core
        .run_auto_sync(reason.as_deref().unwrap_or("check"))
        .await)
}

#[tauri::command]
fn accept_session_handoff(state: State<'_, AppState>) -> Result<HandoffActionResponse, String> {
    state
        .core
        .accept_session_handoff()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn dismiss_session_handoff(state: State<'_, AppState>) -> Result<ContinuityState, String> {
    Ok(state.core.dismiss_session_handoff())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<bool, String> {
    let clean = url.trim();
    let allowed = clean.starts_with("https://accounts.google.com/")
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
        || clean.starts_with("https://outlook.office365.com/");
    if !allowed {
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
async fn get_local_voice_status(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::LocalVoiceStatus, String> {
    Ok(state.core.get_local_voice_status().await)
}

#[tauri::command]
async fn save_local_voice_config(
    state: State<'_, AppState>,
    config: atlas_core::types::LocalVoiceConfig,
) -> Result<atlas_core::types::LocalVoiceStatus, String> {
    state
        .core
        .save_local_voice_config(config)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn transcribe_local_audio(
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

#[tauri::command]
fn get_notifications(state: State<'_, AppState>) -> Result<NotifichePayload, String> {
    Ok(state.core.get_notifications())
}

#[tauri::command]
fn get_device_profile(
    state: State<'_, AppState>,
    force_refresh: Option<bool>,
) -> Result<DeviceProfile, String> {
    Ok(state.core.get_device_profile(force_refresh.unwrap_or(false)))
}

#[tauri::command]
fn sync_device_context(
    state: State<'_, AppState>,
    context: DeviceContextOverride,
) -> Result<DeviceProfile, String> {
    Ok(state.core.sync_device_context(context))
}

#[tauri::command]
async fn get_workspace_overview(state: State<'_, AppState>) -> Result<WorkspaceOverview, String> {
    Ok(state.core.get_workspace_overview().await)
}

#[tauri::command]
async fn execute_workspace_action(
    state: State<'_, AppState>,
    action: PendingAction,
) -> Result<WorkspaceActionResult, String> {
    state
        .core
        .execute_workspace_action(&action)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn launch_app(state: State<'_, AppState>, query: String) -> Result<LaunchAppResponse, String> {
    Ok(state.core.launch_app(&query))
}

#[tauri::command]
fn get_device_control_state(state: State<'_, AppState>) -> Result<DeviceControlState, String> {
    Ok(state.core.get_device_control_state())
}

#[tauri::command]
fn run_media_control(
    state: State<'_, AppState>,
    action: String,
    value: Option<u8>,
) -> Result<DeviceControlResult, String> {
    state
        .core
        .run_media_control(&action, value)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_screen_brightness(
    state: State<'_, AppState>,
    level: u8,
) -> Result<DeviceControlResult, String> {
    state
        .core
        .set_screen_brightness(level)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn run_power_action(
    state: State<'_, AppState>,
    action: String,
) -> Result<DeviceControlResult, String> {
    state
        .core
        .run_power_action(&action)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn capture_screenshot(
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

#[tauri::command]
fn save_allowed_file_dirs(
    state: State<'_, AppState>,
    dirs: Vec<String>,
) -> Result<Vec<String>, String> {
    state
        .core
        .save_allowed_file_dirs(&dirs)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn search_local_files(
    state: State<'_, AppState>,
    query: Option<String>,
    limit: Option<usize>,
) -> Result<LocalFileSearchResult, String> {
    Ok(state
        .core
        .search_local_files(query.as_deref().unwrap_or(""), limit.unwrap_or(40)))
}

#[tauri::command]
fn read_local_file(
    state: State<'_, AppState>,
    path: String,
    max_chars: Option<usize>,
) -> Result<LocalFileReadResult, String> {
    state
        .core
        .read_local_file(&path, max_chars)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn search_cloud_documents(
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

#[tauri::command]
async fn read_cloud_document(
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

#[tauri::command]
async fn get_smarthome_state(state: State<'_, AppState>) -> Result<SmartHomeState, String> {
    Ok(state.core.get_smarthome_state().await)
}

#[tauri::command]
fn save_smarthome_config(
    state: State<'_, AppState>,
    patch: SmartHomeConfigPatch,
) -> Result<SmartHomeConfig, String> {
    state
        .core
        .save_smarthome_config(&patch)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn upsert_smarthome_device(
    state: State<'_, AppState>,
    device: SmartHomeDevice,
) -> Result<SmartHomeDevice, String> {
    state
        .core
        .upsert_smarthome_device(device)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_smarthome_device(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<bool, String> {
    state
        .core
        .remove_smarthome_device(&device_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn upsert_smarthome_scene(
    state: State<'_, AppState>,
    scene: SmartHomeScene,
) -> Result<SmartHomeScene, String> {
    state
        .core
        .upsert_smarthome_scene(scene)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_smarthome_scene(
    state: State<'_, AppState>,
    scene_id: String,
) -> Result<bool, String> {
    state
        .core
        .remove_smarthome_scene(&scene_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn run_smarthome_command(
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

#[tauri::command]
async fn run_smarthome_scene(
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

#[tauri::command]
fn clear_notifications(state: State<'_, AppState>) -> Result<NotifichePayload, String> {
    Ok(state.core.clear_notifications())
}

#[tauri::command]
fn get_proactive_state(state: State<'_, AppState>) -> Result<ProactiveState, String> {
    Ok(state.core.get_proactive_state())
}

#[tauri::command]
fn save_proactive_prefs(
    state: State<'_, AppState>,
    prefs: ProactivePreferences,
) -> Result<ProactiveState, String> {
    Ok(state.core.save_proactive_prefs(prefs))
}

#[tauri::command]
async fn evaluate_proactive(
    state: State<'_, AppState>,
    weather_context: Option<WeatherData>,
    force_briefing: Option<bool>,
) -> Result<ProactiveEvaluateResponse, String> {
    Ok(state
        .core
        .evaluate_proactive(weather_context, force_briefing.unwrap_or(false))
        .await)
}

#[tauri::command]
fn dismiss_proactive_alert(
    state: State<'_, AppState>,
    alert_id: String,
) -> Result<ProactiveState, String> {
    Ok(state.core.dismiss_proactive_alert(&alert_id))
}

#[tauri::command]
fn reset_proactive_habits(state: State<'_, AppState>) -> Result<ProactiveState, String> {
    Ok(state.core.reset_proactive_habits())
}

#[cfg(target_os = "windows")]
const ATLAS_WIN_AUMID: &str = "com.atlas.assistant";

#[cfg(any(
    target_os = "windows",
    all(unix, not(target_os = "macos"), not(target_os = "android"), not(target_os = "ios"))
))]
const ATLAS_TOAST_ICON_BYTES: &[u8] = include_bytes!("../icons/icon.png");

#[cfg(target_os = "windows")]
const WINDOWS_ENSURE_AUMID_PS: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
$aumid = $env:ATLAS_TOAST_AUMID
$icon = $env:ATLAS_TOAST_ICON
$regPath = "HKCU:\Software\Classes\AppUserModelId\$aumid"
if (-not (Test-Path $regPath)) { New-Item -Path $regPath -Force | Out-Null }
Set-ItemProperty -Path $regPath -Name 'DisplayName' -Value 'ATLAS' -Type String -Force
Set-ItemProperty -Path $regPath -Name 'IconBackgroundColor' -Value 'FF04090F' -Type String -Force
if (-not [string]::IsNullOrWhiteSpace($icon)) {
  Set-ItemProperty -Path $regPath -Name 'IconUri' -Value $icon -Type String -Force
}
$notifPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\$aumid"
if (-not (Test-Path $notifPath)) { New-Item -Path $notifPath -Force | Out-Null }
if ($null -eq (Get-ItemProperty -Path $notifPath -Name 'ShowInActionCenter' -ErrorAction SilentlyContinue).'ShowInActionCenter') {
  New-ItemProperty -Path $notifPath -Name 'ShowInActionCenter' -Value 1 -PropertyType DWord -Force | Out-Null
}
"#;

#[cfg(target_os = "windows")]
const WINDOWS_SHOW_TOAST_PS: &str = r#"
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null
$tXml = [System.Security.SecurityElement]::Escape($env:ATLAS_TOAST_TITLE)
$bXml = [System.Security.SecurityElement]::Escape($env:ATLAS_TOAST_BODY)
$xmlStr = "<toast><visual><binding template=`"ToastGeneric`"><text>$tXml</text><text>$bXml</text></binding></visual></toast>"
$doc = New-Object Windows.Data.Xml.Dom.XmlDocument
$doc.LoadXml($xmlStr)
$toast = [Windows.UI.Notifications.ToastNotification]::new($doc)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($aumid).Show($toast)
"#;

/** Estrae l'icona PNG di ATLAS nella directory dati locale e ne restituisce il percorso assoluto. */
#[cfg(any(
    target_os = "windows",
    all(unix, not(target_os = "macos"), not(target_os = "android"), not(target_os = "ios"))
))]
fn ensure_desktop_toast_icon(app: &AppHandle) -> Option<String> {
    let data_dir = resolve_data_dir(app);
    let _ = std::fs::create_dir_all(&data_dir);
    let icon_path = data_dir.join("atlas-toast-icon.png");
    let needs_write = std::fs::metadata(&icon_path)
        .map(|m| m.len() != ATLAS_TOAST_ICON_BYTES.len() as u64)
        .unwrap_or(true);
    if needs_write && std::fs::write(&icon_path, ATLAS_TOAST_ICON_BYTES).is_err() {
        return None;
    }
    let resolved = std::fs::canonicalize(&icon_path).unwrap_or(icon_path);
    let raw = resolved.to_string_lossy();
    Some(raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string())
}

/** Avvia uno script PowerShell silenzioso senza finestra per registrare o mostrare Toast Windows. */
#[cfg(target_os = "windows")]
fn spawn_windows_ps(script: String, env_vars: Vec<(&'static str, String)>) {
    use std::os::windows::process::CommandExt;

    std::thread::spawn(move || {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW);
        for (k, v) in env_vars {
            cmd.env(k, v);
        }
        let _ = cmd.status();
    });
}

/** Registra in HKCU l'`AppUserModelId` di ATLAS con nome e icona dedicati per le notifiche Windows. */
#[cfg(target_os = "windows")]
fn ensure_windows_toast_aumid(app: &AppHandle) {
    let icon_path = ensure_desktop_toast_icon(app).unwrap_or_default();
    spawn_windows_ps(
        WINDOWS_ENSURE_AUMID_PS.to_string(),
        vec![
            ("ATLAS_TOAST_AUMID", ATLAS_WIN_AUMID.to_string()),
            ("ATLAS_TOAST_ICON", icon_path),
        ],
    );
}

/// Invia una notifica nativa OS con identità e icona ATLAS su Desktop (Windows/macOS/Linux).
#[tauri::command]
fn send_native_notification(app: AppHandle, title: String, body: String) -> Result<bool, String> {
    let clean_title: String = title.trim().chars().take(120).collect();
    let clean_body: String = body.trim().chars().take(360).collect();
    if clean_title.is_empty() && clean_body.is_empty() {
        return Ok(false);
    }

    #[cfg(target_os = "windows")]
    {
        let icon_path = ensure_desktop_toast_icon(&app).unwrap_or_default();
        let toast_title = if clean_title.is_empty() {
            "ATLAS".to_string()
        } else {
            clean_title
        };
        let script = format!("{WINDOWS_ENSURE_AUMID_PS}\n{WINDOWS_SHOW_TOAST_PS}");
        spawn_windows_ps(
            script,
            vec![
                ("ATLAS_TOAST_AUMID", ATLAS_WIN_AUMID.to_string()),
                ("ATLAS_TOAST_ICON", icon_path),
                ("ATLAS_TOAST_TITLE", toast_title),
                ("ATLAS_TOAST_BODY", clean_body),
            ],
        );
        Ok(true)
    }

    #[cfg(target_os = "macos")]
    {
        use tauri_plugin_notification::NotificationExt;

        let t_mac = if clean_title.is_empty() {
            "ATLAS".to_string()
        } else {
            clean_title.clone()
        };
        // Usa il centro notifiche nativo del bundle ATLAS.app (icona + nome app ufficiali).
        if app
            .notification()
            .builder()
            .title(&t_mac)
            .body(&clean_body)
            .show()
            .is_ok()
        {
            return Ok(true);
        }

        // Fallback via AppleScript solo fuori da bundle `.app`
        let esc_as = |s: &str| -> String {
            s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ")
        };
        let t_as = esc_as(&t_mac);
        let b_as = esc_as(&clean_body);
        let script = format!("display notification \"{b_as}\" with title \"{t_as}\"");
        std::thread::spawn(move || {
            let _ = std::process::Command::new("osascript")
                .args(["-e", &script])
                .status();
        });
        Ok(true)
    }

    #[cfg(all(
        unix,
        not(target_os = "macos"),
        not(target_os = "android"),
        not(target_os = "ios")
    ))]
    {
        let t_lin = if clean_title.is_empty() {
            "ATLAS".to_string()
        } else {
            clean_title
        };
        let b_lin = clean_body;
        let icon_lin = ensure_desktop_toast_icon(&app);
        std::thread::spawn(move || {
            let mut cmd = std::process::Command::new("notify-send");
            cmd.arg("--app-name=ATLAS");
            if let Some(ref icon_path) = icon_lin {
                cmd.arg(format!("--icon={icon_path}"));
            }
            let _ = cmd.args(["--", &t_lin, &b_lin]).status();
        });
        Ok(true)
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = &app;
        Ok(false)
    }
}

async fn flush_and_sync_before_exit(core: Arc<AtlasCore>) {
    let _ = core.save_current_chat();
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(6),
        core.run_auto_sync("shutdown"),
    )
    .await;
}

/// Aggiorna tema e colore della barra del titolo nativa della finestra desktop.
#[tauri::command]
fn set_window_theme(app: AppHandle, light: bool, bg_hex: Option<String>) -> bool {
    #[cfg(desktop)]
    {
        apply_desktop_window_theme(&app, light, bg_hex.as_deref());
        true
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, light, bg_hex);
        false
    }
}

#[tauri::command]
fn save_current_chat(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.core.save_current_chat())
}

#[tauri::command]
async fn restart_app(state: State<'_, AppState>) -> Result<(), String> {
    state.core.reset_caches().await;
    Ok(())
}

#[tauri::command]
async fn shutdown_app(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.quitting.store(true, Ordering::SeqCst);
    flush_and_sync_before_exit(state.core.clone()).await;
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

#[tauri::command]
fn get_autostart_status() -> Result<AutostartStatus, String> {
    #[cfg(desktop)]
    {
        Ok(AutostartStatus {
            ok: true,
            enabled: read_autostart_enabled(),
            supported: true,
            error: None,
        })
    }
    #[cfg(not(desktop))]
    {
        Ok(AutostartStatus {
            ok: true,
            enabled: false,
            supported: false,
            error: None,
        })
    }
}

#[tauri::command]
fn set_autostart(enabled: bool) -> Result<AutostartStatus, String> {
    #[cfg(desktop)]
    {
        Ok(apply_autostart(enabled))
    }
    #[cfg(not(desktop))]
    {
        let _ = enabled;
        Ok(AutostartStatus {
            ok: false,
            enabled: false,
            supported: false,
            error: Some("Avvio automatico disponibile solo su desktop.".to_string()),
        })
    }
}

#[tauri::command]
fn get_web_bridge_status(app: AppHandle) -> Result<WebBridgeStatus, String> {
    #[cfg(desktop)]
    {
        if let Some(mgr) = app.try_state::<Arc<WebBridgeManager>>() {
            return Ok(mgr.status());
        }
        Err("Bridge HTTP non inizializzato.".to_string())
    }
    #[cfg(not(desktop))]
    {
        let _ = app;
        Ok(WebBridgeStatus {
            supported: false,
            running: false,
            enabled: false,
            lan_enabled: false,
            port: 0,
            bind_addr: String::new(),
            local_url: String::new(),
            lan_urls: Vec::new(),
            access_token: String::new(),
            last_error: Some("Bridge HTTP Web Companion disponibile solo su desktop.".to_string()),
        })
    }
}

#[tauri::command]
async fn configure_web_bridge(
    app: AppHandle,
    enabled: bool,
    lan_enabled: bool,
    port: Option<u16>,
) -> Result<WebBridgeStatus, String> {
    #[cfg(desktop)]
    {
        let mgr = app
            .try_state::<Arc<WebBridgeManager>>()
            .ok_or_else(|| "Bridge HTTP non inizializzato.".to_string())?
            .inner()
            .clone();
        Ok(mgr.configure(app, enabled, lan_enabled, port).await)
    }
    #[cfg(not(desktop))]
    {
        let _ = (enabled, lan_enabled, port);
        get_web_bridge_status(app)
    }
}

#[tauri::command]
fn regenerate_web_bridge_token(app: AppHandle) -> Result<WebBridgeStatus, String> {
    #[cfg(desktop)]
    {
        let mgr = app
            .try_state::<Arc<WebBridgeManager>>()
            .ok_or_else(|| "Bridge HTTP non inizializzato.".to_string())?;
        Ok(mgr.regenerate_token())
    }
    #[cfg(not(desktop))]
    {
        get_web_bridge_status(app)
    }
}

#[tauri::command]
async fn analyze_image(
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

#[tauri::command]
async fn analyze_screen_context(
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

#[tauri::command]
fn read_clipboard(state: State<'_, AppState>) -> Result<atlas_core::types::ClipboardTextResult, String> {
    Ok(state.core.read_clipboard())
}

#[tauri::command]
async fn process_clipboard(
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

#[tauri::command]
fn list_snippets(
    state: State<'_, AppState>,
) -> Result<Vec<atlas_core::types::SnippetTemplate>, String> {
    Ok(state.core.list_snippets())
}

#[tauri::command]
fn upsert_snippet(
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

#[tauri::command]
fn delete_snippet(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::SnippetTemplate>, String> {
    state.core.delete_snippet(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn generate_snippet(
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

#[tauri::command]
fn get_routines_focus_overview(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::RoutinesFocusOverview, String> {
    Ok(state.core.get_routines_focus_overview())
}

#[tauri::command]
fn upsert_routine(
    state: State<'_, AppState>,
    rule: atlas_core::types::RoutineRule,
) -> Result<Vec<atlas_core::types::RoutineRule>, String> {
    state.core.upsert_routine(rule).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_routine(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::RoutineRule>, String> {
    state.core.delete_routine(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn run_routine(
    state: State<'_, AppState>,
    id: String,
) -> Result<atlas_core::types::RoutineRunResult, String> {
    Ok(state.core.run_routine(&id).await)
}

#[tauri::command]
async fn evaluate_context_routines(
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

#[tauri::command]
fn start_focus_session(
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

#[tauri::command]
fn stop_focus_session(
    state: State<'_, AppState>,
    completed: bool,
) -> Result<atlas_core::types::FocusSessionState, String> {
    state
        .core
        .stop_focus_session(completed)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_notification_filter(
    state: State<'_, AppState>,
    config: atlas_core::types::NotificationFilterConfig,
) -> Result<atlas_core::types::NotificationFilterConfig, String> {
    state
        .core
        .save_notification_filter(config)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn query_semantic_memory(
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

#[tauri::command]
fn list_meetings(state: State<'_, AppState>) -> Result<Vec<atlas_core::types::MeetingRecord>, String> {
    Ok(state.core.list_meetings())
}

#[tauri::command]
async fn analyze_meeting_transcript(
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

#[tauri::command]
fn delete_meeting(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::MeetingRecord>, String> {
    state.core.delete_meeting(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_meeting_action(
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

#[tauri::command]
fn get_messaging_state(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::MessagingState, String> {
    Ok(state.core.get_messaging_state())
}

#[tauri::command]
fn save_messaging_config(
    state: State<'_, AppState>,
    patch: atlas_core::types::MessagingConfigPatch,
) -> Result<atlas_core::types::MessagingState, String> {
    state
        .core
        .save_messaging_config(patch)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn upsert_messaging_contact(
    state: State<'_, AppState>,
    contact: atlas_core::types::MessagingContact,
) -> Result<Vec<atlas_core::types::MessagingContact>, String> {
    state
        .core
        .upsert_messaging_contact(contact)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_messaging_contact(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::MessagingContact>, String> {
    state
        .core
        .delete_messaging_contact(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_telegram_inbox(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::MessagingState, String> {
    state
        .core
        .sync_telegram_inbox()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_quick_message(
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

#[tauri::command]
fn scan_pc_maintenance(
    state: State<'_, AppState>,
    min_size_mb: Option<u64>,
) -> Result<atlas_core::types::PcMaintenanceReport, String> {
    Ok(state.core.scan_pc_maintenance(min_size_mb))
}

#[tauri::command]
fn delete_maintenance_file(
    state: State<'_, AppState>,
    path: String,
    confirmed: bool,
) -> Result<atlas_core::types::MaintenanceDeleteResult, String> {
    Ok(state.core.delete_maintenance_file(&path, confirmed))
}

#[tauri::command]
fn get_network_security_snapshot(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::NetworkSecuritySnapshot, String> {
    Ok(state.core.get_network_security_snapshot())
}

#[tauri::command]
fn save_network_monitor_config(
    state: State<'_, AppState>,
    config: atlas_core::types::NetworkMonitorConfig,
) -> Result<atlas_core::types::NetworkMonitorConfig, String> {
    state
        .core
        .save_network_monitor_config(config)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_automation_overview(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::AutomationOverview, String> {
    Ok(state.core.get_automation_overview())
}

#[tauri::command]
fn upsert_dev_target(
    state: State<'_, AppState>,
    target: atlas_core::types::DevWatchTarget,
) -> Result<Vec<atlas_core::types::DevWatchTarget>, String> {
    state
        .core
        .upsert_dev_target(target)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_dev_target(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::DevWatchTarget>, String> {
    state.core.delete_dev_target(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn check_dev_target(
    state: State<'_, AppState>,
    id: String,
    run_script: Option<bool>,
) -> Result<atlas_core::types::DevWatchCheckResult, String> {
    Ok(state.core.check_dev_target(&id, run_script.unwrap_or(false)))
}

#[tauri::command]
fn upsert_web_watch(
    state: State<'_, AppState>,
    watch: atlas_core::types::WebPageWatch,
) -> Result<Vec<atlas_core::types::WebPageWatch>, String> {
    state
        .core
        .upsert_web_watch(watch)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_web_watch(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::WebPageWatch>, String> {
    state.core.delete_web_watch(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_web_watch(
    state: State<'_, AppState>,
    id: String,
) -> Result<atlas_core::types::WebPageWatch, String> {
    state
        .core
        .check_web_watch(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn upsert_form_profile(
    state: State<'_, AppState>,
    profile: atlas_core::types::FormAutofillProfile,
) -> Result<Vec<atlas_core::types::FormAutofillProfile>, String> {
    state
        .core
        .upsert_form_profile(profile)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_form_profile(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::FormAutofillProfile>, String> {
    state
        .core
        .delete_form_profile(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn probe_local_ai(
    state: State<'_, AppState>,
    url: Option<String>,
) -> Result<atlas_core::types::LocalAiProbeResult, String> {
    Ok(state.core.probe_local_ai(url.as_deref()).await)
}

#[tauri::command]
async fn get_local_ai_guide(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::LocalAiGuide, String> {
    Ok(state.core.get_local_ai_guide().await)
}

#[tauri::command]
fn install_local_ollama(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::LocalAiActionResult, String> {
    Ok(state.core.install_local_ollama())
}

#[tauri::command]
async fn start_local_ollama(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::LocalAiActionResult, String> {
    Ok(state.core.start_local_ollama().await)
}

#[tauri::command]
async fn pull_local_ollama_model(
    state: State<'_, AppState>,
    model: String,
) -> Result<atlas_core::types::LocalAiActionResult, String> {
    Ok(state.core.pull_local_ollama_model(&model).await)
}

#[tauri::command]
fn get_on_device_slm_status(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::OnDeviceSlmStatus, String> {
    Ok(state.core.get_on_device_slm_status())
}

#[tauri::command]
async fn download_on_device_slm_model(
    state: State<'_, AppState>,
    model_id: String,
) -> Result<atlas_core::types::LocalAiActionResult, String> {
    Ok(state.core.download_on_device_slm_model(&model_id).await)
}

#[tauri::command]
fn delete_on_device_slm_model(
    state: State<'_, AppState>,
    model_id: String,
) -> Result<atlas_core::types::LocalAiActionResult, String> {
    Ok(state.core.delete_on_device_slm_model(&model_id))
}

#[tauri::command]
fn get_rag_status(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::RagIndexStatus, String> {
    state.core.get_rag_status().map_err(|e| e.to_string())
}

#[tauri::command]
async fn index_rag_documents(
    state: State<'_, AppState>,
    force: Option<bool>,
) -> Result<atlas_core::types::RagIndexResult, String> {
    state
        .core
        .index_rag_documents(force.unwrap_or(false))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn search_rag_documents(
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

#[tauri::command]
fn clear_rag_index(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::RagIndexStatus, String> {
    state.core.clear_rag_index().map_err(|e| e.to_string())
}

// ============================================================================
// 3.12 Comandi Client MCP Esterni & Tool Discovery (Fase 16)
// ============================================================================

#[tauri::command]
fn list_mcp_servers(state: State<'_, AppState>) -> Vec<atlas_core::types::McpServerConfig> {
    state.core.list_mcp_servers()
}

#[tauri::command]
fn upsert_mcp_server(
    state: State<'_, AppState>,
    input: atlas_core::types::McpServerInput,
) -> Result<Vec<atlas_core::types::McpServerConfig>, String> {
    state.core.upsert_mcp_server(input).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_mcp_server(
    state: State<'_, AppState>,
    server_id: String,
) -> Result<Vec<atlas_core::types::McpServerConfig>, String> {
    state
        .core
        .delete_mcp_server(&server_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_mcp_server_tools(
    state: State<'_, AppState>,
    server_id: String,
) -> Result<atlas_core::types::McpServerConfig, String> {
    state
        .core
        .sync_mcp_server_tools(&server_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn call_mcp_tool(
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

#[tauri::command]
fn list_open_accounts(state: State<'_, AppState>) -> Vec<atlas_core::types::OpenAccountConfig> {
    state.core.list_open_accounts()
}

#[tauri::command]
fn upsert_open_account(
    state: State<'_, AppState>,
    input: atlas_core::types::OpenAccountInput,
) -> Result<Vec<atlas_core::types::OpenAccountConfig>, String> {
    state.core.upsert_open_account(input).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_open_account(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::OpenAccountConfig>, String> {
    state.core.delete_open_account(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_open_standards(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::OpenStandardsOverview, String> {
    Ok(state.core.sync_open_standards().await)
}

#[tauri::command]
async fn send_open_smtp_email(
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

#[tauri::command]
fn get_mqtt_config(state: State<'_, AppState>) -> atlas_core::types::MqttConfig {
    state.core.get_mqtt_config()
}

#[tauri::command]
fn save_mqtt_config(
    state: State<'_, AppState>,
    input: atlas_core::types::MqttConfigInput,
) -> Result<atlas_core::types::MqttConfig, String> {
    state.core.save_mqtt_config(input).map_err(|e| e.to_string())
}

#[tauri::command]
async fn publish_mqtt_message(
    state: State<'_, AppState>,
    topic: String,
    payload: String,
) -> Result<atlas_core::types::MqttPublishResult, String> {
    Ok(state.core.publish_mqtt_message(&topic, &payload).await)
}

#[tauri::command]
async fn discover_lan_devices(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::LanDiscoveryResult, String> {
    Ok(state.core.discover_lan_devices().await)
}

#[tauri::command]
async fn sync_home_assistant_realtime(
    state: State<'_, AppState>,
) -> Result<atlas_core::types::HaRealtimeSyncResult, String> {
    Ok(state.core.sync_home_assistant_realtime().await)
}

// ============================================================================
// 3.14 Comandi ATLAS Mesh P2P LAN & Plugin Utente Esterni (Fase 19)
// ============================================================================

#[tauri::command]
fn get_mesh_info(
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

#[tauri::command]
fn regenerate_mesh_pin(state: State<'_, AppState>) -> atlas_core::types::MeshPairingInfo {
    state.core.regenerate_mesh_pin()
}

#[tauri::command]
async fn discover_mesh_lan_candidates(
    state: State<'_, AppState>,
) -> Result<Vec<atlas_core::types::MeshLanDiscoveryCandidate>, String> {
    Ok(state.core.discover_mesh_lan_candidates().await)
}

#[tauri::command]
fn upsert_mesh_peer(
    state: State<'_, AppState>,
    input: atlas_core::types::MeshPeerInput,
) -> Result<Vec<atlas_core::types::MeshPeerConfig>, String> {
    state.core.upsert_mesh_peer(input).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_mesh_peer(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::MeshPeerConfig>, String> {
    state.core.delete_mesh_peer(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_mesh_peer(
    state: State<'_, AppState>,
    peer_id: String,
) -> Result<atlas_core::types::MeshSyncResult, String> {
    Ok(state.core.sync_mesh_peer(&peer_id).await)
}

#[tauri::command]
fn list_user_plugins(state: State<'_, AppState>) -> Vec<atlas_core::types::UserPluginManifest> {
    state.core.list_user_plugins()
}

#[tauri::command]
fn save_user_plugin(
    state: State<'_, AppState>,
    manifest: atlas_core::types::UserPluginManifest,
) -> Result<Vec<atlas_core::types::UserPluginManifest>, String> {
    state
        .core
        .save_user_plugin(manifest)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_user_plugin(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<atlas_core::types::UserPluginManifest>, String> {
    state
        .core
        .delete_user_plugin(&id)
        .map_err(|e| e.to_string())
}

// ============================================================================
// 4. Bootstrap Applicazione Tauri 2 (Desktop + Mobile)
// ============================================================================

/** Inizializza e avvia il runtime Tauri 2 multipiattaforma di ATLAS. */
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_plugin_notification::init());

    #[cfg(desktop)]
    let builder = builder.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, _shortcut, event| {
                if event.state() == ShortcutState::Pressed {
                    toggle_main_window(app, "hotkey");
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
                core: core.clone(),
                quitting: AtomicBool::new(false),
            });

            #[cfg(desktop)]
            {
                let bridge = Arc::new(WebBridgeManager::new(core));
                app.manage(bridge.clone());
                let bridge_app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = bridge.start_or_restart(bridge_app).await;
                });

                setup_tray_icon(app)?;
                apply_desktop_window_theme(app.handle(), false, Some("#04090f"));
                #[cfg(target_os = "windows")]
                ensure_windows_toast_aumid(app.handle());
                // Registra la scorciatoia solo se abilitata esplicitamente dall'utente
                if hotkey_attiva {
                    let _ = apply_global_shortcut(app.handle(), true, &hotkey_combo);
                }
                // Se lanciato al login con `--autostart`, resta silenzioso nella system tray
                if std::env::args().any(|arg| arg == "--autostart") {
                    if let Some(win) = app.get_webview_window("main") {
                        let _ = win.hide();
                    }
                }
            }

            #[cfg(not(desktop))]
            let _ = (core, hotkey_attiva, hotkey_combo);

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
            get_storage_status,
            search_memory,
            export_backup,
            import_backup,
            get_cloud_sync_status,
            configure_google_oauth,
            configure_cloud_oauth,
            start_google_auth,
            start_cloud_auth,
            cancel_google_auth,
            cancel_cloud_auth,
            disconnect_google,
            disconnect_cloud,
            save_cloud_passphrase,
            sync_google_drive,
            sync_cloud,
            get_continuity_state,
            configure_auto_sync,
            run_auto_sync,
            accept_session_handoff,
            dismiss_session_handoff,
            open_external_url,
            get_stats,
            get_device_profile,
            sync_device_context,
            launch_app,
            get_device_control_state,
            run_media_control,
            set_screen_brightness,
            run_power_action,
            capture_screenshot,
            save_allowed_file_dirs,
            search_local_files,
            read_local_file,
            get_workspace_overview,
            execute_workspace_action,
            search_cloud_documents,
            read_cloud_document,
            get_smarthome_state,
            save_smarthome_config,
            upsert_smarthome_device,
            remove_smarthome_device,
            upsert_smarthome_scene,
            remove_smarthome_scene,
            run_smarthome_command,
            run_smarthome_scene,
            get_weather,
            suggest_cities,
            get_voices,
            select_voice,
            synthesize_tts,
            get_local_voice_status,
            save_local_voice_config,
            transcribe_local_audio,
            get_notifications,
            clear_notifications,
            get_proactive_state,
            save_proactive_prefs,
            evaluate_proactive,
            dismiss_proactive_alert,
            reset_proactive_habits,
            send_native_notification,
            set_window_theme,
            save_current_chat,
            restart_app,
            shutdown_app,
            set_global_shortcut,
            get_autostart_status,
            set_autostart,
            get_web_bridge_status,
            configure_web_bridge,
            regenerate_web_bridge_token,
            analyze_image,
            analyze_screen_context,
            read_clipboard,
            process_clipboard,
            list_snippets,
            upsert_snippet,
            delete_snippet,
            generate_snippet,
            get_routines_focus_overview,
            upsert_routine,
            delete_routine,
            run_routine,
            evaluate_context_routines,
            start_focus_session,
            stop_focus_session,
            save_notification_filter,
            query_semantic_memory,
            list_meetings,
            analyze_meeting_transcript,
            delete_meeting,
            export_meeting_action,
            get_messaging_state,
            save_messaging_config,
            upsert_messaging_contact,
            delete_messaging_contact,
            sync_telegram_inbox,
            send_quick_message,
            scan_pc_maintenance,
            delete_maintenance_file,
            get_network_security_snapshot,
            save_network_monitor_config,
            get_automation_overview,
            upsert_dev_target,
            delete_dev_target,
            check_dev_target,
            upsert_web_watch,
            delete_web_watch,
            check_web_watch,
            upsert_form_profile,
            delete_form_profile,
            probe_local_ai,
            get_local_ai_guide,
            install_local_ollama,
            start_local_ollama,
            pull_local_ollama_model,
            get_on_device_slm_status,
            download_on_device_slm_model,
            delete_on_device_slm_model,
            get_rag_status,
            index_rag_documents,
            search_rag_documents,
            clear_rag_index,
            list_mcp_servers,
            upsert_mcp_server,
            delete_mcp_server,
            sync_mcp_server_tools,
            call_mcp_tool,
            list_open_accounts,
            upsert_open_account,
            delete_open_account,
            sync_open_standards,
            send_open_smtp_email,
            get_mqtt_config,
            save_mqtt_config,
            publish_mqtt_message,
            discover_lan_devices,
            sync_home_assistant_realtime,
            get_mesh_info,
            regenerate_mesh_pin,
            discover_mesh_lan_candidates,
            upsert_mesh_peer,
            delete_mesh_peer,
            sync_mesh_peer,
            list_user_plugins,
            save_user_plugin,
            delete_user_plugin,
        ])
        .run(tauri::generate_context!())
        .expect("Errore critico avvio runtime Tauri ATLAS");
}

// ============================================================================
// 5. Bridge JNI Android Auto (integrato in libatlas_tauri_lib.so)
// ============================================================================

#[cfg(target_os = "android")]
mod android_auto_jni {
    use atlas_core::AtlasCore;
    use jni::objects::{JObject, JString};
    use jni::sys::{jlong, jstring};
    use jni::JNIEnv;
    use serde::Serialize;
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use tokio::runtime::Runtime;

    fn shared_runtime() -> Option<&'static Runtime> {
        static RT: OnceLock<Option<Runtime>> = OnceLock::new();
        RT.get_or_init(|| Runtime::new().ok()).as_ref()
    }

    fn json_to_jstring<'local, T: Serialize>(env: &mut JNIEnv<'local>, value: &T) -> jstring {
        let json_str = serde_json::to_string(value)
            .unwrap_or_else(|e| format!("{{\"ok\":false,\"error\":\"Serializzazione JSON: {e}\"}}"));
        env.new_string(json_str)
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }

    fn error_jstring<'local>(env: &mut JNIEnv<'local>, msg: &str) -> jstring {
        let json_str = serde_json::json!({ "ok": false, "error": msg }).to_string();
        env.new_string(json_str)
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }

    /** Inizializza `AtlasCore` sulla directory dati condivisa Android e restituisce il puntatore opaco. */
    #[no_mangle]
    pub extern "system" fn Java_com_atlas_assistant_auto_AtlasCoreBridge_nativeInit<'local>(
        mut env: JNIEnv<'local>,
        _thiz: JObject<'local>,
        data_dir: JString<'local>,
    ) -> jlong {
        let dir = env
            .get_string(&data_dir)
            .ok()
            .map(|s| s.to_string_lossy().trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("atlas_data"));

        let core = Box::new(AtlasCore::new(dir));
        Box::into_raw(core) as jlong
    }

    /** Libera l'istanza `AtlasCore` allocata per la sessione Android Auto. */
    #[no_mangle]
    pub extern "system" fn Java_com_atlas_assistant_auto_AtlasCoreBridge_nativeFree<'local>(
        _env: JNIEnv<'local>,
        _thiz: JObject<'local>,
        handle_ptr: jlong,
    ) {
        if handle_ptr != 0 {
            unsafe {
                drop(Box::from_raw(handle_ptr as *mut AtlasCore));
            }
        }
    }

    /** Restituisce in JSON le schede rapide sicure alla guida generate da `atlas-core`. */
    #[no_mangle]
    pub extern "system" fn Java_com_atlas_assistant_auto_AtlasCoreBridge_nativeGetCarCards<'local>(
        mut env: JNIEnv<'local>,
        _thiz: JObject<'local>,
        handle_ptr: jlong,
    ) -> jstring {
        if handle_ptr == 0 {
            return error_jstring(&mut env, "Handle AtlasCore nullo");
        }
        let core = unsafe { &*(handle_ptr as *const AtlasCore) };
        let cards = core.get_car_cards();
        json_to_jstring(&mut env, &cards)
    }

    /** Esegue una richiesta testuale rapida su `atlas-core` per la risposta in auto. */
    #[no_mangle]
    pub extern "system" fn Java_com_atlas_assistant_auto_AtlasCoreBridge_nativeQuickAsk<'local>(
        mut env: JNIEnv<'local>,
        _thiz: JObject<'local>,
        handle_ptr: jlong,
        prompt: JString<'local>,
    ) -> jstring {
        if handle_ptr == 0 {
            return error_jstring(&mut env, "Handle AtlasCore nullo");
        }
        let prompt_str = match env.get_string(&prompt) {
            Ok(s) => s.to_string_lossy().trim().to_string(),
            Err(_) => String::new(),
        };
        if prompt_str.is_empty() {
            return error_jstring(&mut env, "Prompt vuoto");
        }
        let Some(rt) = shared_runtime() else {
            return error_jstring(&mut env, "Runtime Tokio Android Auto non disponibile");
        };
        let core = unsafe { &*(handle_ptr as *const AtlasCore) };
        core.sync_device_context(atlas_core::types::DeviceContextOverride {
            device_kind: Some("car".to_string()),
            device_label: Some("Automobile (Android Auto)".to_string()),
            runtime: Some("android-auto".to_string()),
            ..Default::default()
        });
        let reply = rt.block_on(core.quick_ask(&prompt_str, None));
        json_to_jstring(&mut env, &reply)
    }
}
