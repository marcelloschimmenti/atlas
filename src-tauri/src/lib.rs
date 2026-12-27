//! ATLAS Shell Nativa Tauri 2 - Comandi IPC, System Tray e Scorciatoia Opzionale
//!
//! ## Ruolo e architettura
//! Questo crate libreria costituisce la shell nativa multipiattaforma di ATLAS
//! (Windows, macOS, Linux, Android, iOS e Android Auto). Collega la WebView
//! React 19 (compilata in `frontend/dist/`) al motore di dominio condiviso
//! `atlas-core` esponendo:
//! - **Comandi IPC Tauri 2** (`#[tauri::command]`) organizzati in sottosezioni
//!   tematiche (impostazioni, chat streaming su canali `atlas://chat-stream/{id}`,
//!   memoria FTS5/semantica, cloud sync OAuth, workspace, controlli dispositivo,
//!   domotica real-time, AI locale Ollama/SLM, RAG, MCP, ATLAS Mesh P2P e plugin).
//! - **Bridge HTTP/SSE locale (`web_bridge`)** su target desktop, per consentire
//!   l'accesso da browser/Web Companion LAN e la sincronizzazione Mesh cifrata.
//! - **Integrazione OS desktop**: system tray con menu contestuale, minimizzazione
//!   alla chiusura, scorciatoia globale opt-in (disattivata di default), avvio
//!   automatico multipiattaforma (Registry HKCU su Windows, LaunchAgent plist su
//!   macOS, `.desktop` XDG su Linux), sincronizzazione tema/barra del titolo via
//!   DWM su Windows e notifiche native (WinRT Toast con `AppUserModelId` dedicato,
//!   centro notifiche macOS / AppleScript, `notify-send` su Linux).
//! - **Bridge JNI Android Auto** (`android_auto_jni`): esporta funzioni `extern "system"`
//!   integrate in `libatlas_tauri_lib.so` per consentire al servizio auto Kotlin
//!   di interrogare `AtlasCore` senza WebView.
//!
//! ## Sicurezza
//! - `open_external_url` applica una allowlist stretta di domini HTTPS OAuth/workspace
//!   e su Windows invoca direttamente `ShellExecuteW` per evitare troncamenti e
//!   injection tramite `cmd.exe`.
//! - I segreti (chiavi API, token OAuth, passphrase) restano confinati in `AtlasCore`
//!   (SQLite `atlas.db` e Vault AES-256-GCM `vault.enc`) e non passano mai da file `.env`.
//! - Gli script PowerShell per i Toast Windows eseguono escaping XML dei testi e
//!   ricevono i dati via variabili d'ambiente anziché interpolazione di stringhe.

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
    menu::{IconMenuItem, Menu, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    WindowEvent,
};

#[cfg(desktop)]
mod tray_icons;

#[cfg(desktop)]
mod web_bridge;

#[cfg(desktop)]
use web_bridge::{WebBridgeManager, WebBridgeStatus};

#[cfg(desktop)]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

// ============================================================================
// 1. Stato Applicativo & Tipi IPC
// ============================================================================

/// Stato applicativo condiviso gestito dal container DI di Tauri (`app.manage`).
pub struct AppState {
    /// Istanza thread-safe del motore di dominio condiviso `AtlasCore`.
    pub core: Arc<AtlasCore>,
    /// Flag atomico impostato a `true` solo durante l'uscita esplicita (tray/IPC)
    /// così da distinguere la chiusura reale dalla minimizzazione nella system tray.
    pub quitting: AtomicBool,
}

/// Esito dell'attivazione/disattivazione della scorciatoia globale da tastiera.
#[derive(Debug, Clone, Serialize)]
pub struct ShortcutStatus {
    /// Vero se l'operazione richiesta (`register`/`unregister`) è andata a buon fine.
    pub ok: bool,
    /// Stato effettivo corrente della scorciatoia dopo l'operazione.
    pub enabled: bool,
    /// Combinazione di tasti normalizzata (es. `Alt+Space` o `DEFAULT_HOTKEY_COMBO`).
    pub shortcut: String,
    /// Eventuale messaggio di errore (es. combinazione occupata da un'altra app o non valida).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Esito della lettura o modifica dell'avvio automatico al login del sistema operativo.
#[derive(Debug, Clone, Serialize)]
pub struct AutostartStatus {
    /// Vero se la query o la modifica del registro/plist/file `.desktop` è riuscita.
    pub ok: bool,
    /// Indica se ATLAS risulta configurato per avviarsi al login utente.
    pub enabled: bool,
    /// Vero solo su piattaforme desktop supportate (`false` su Android/iOS).
    pub supported: bool,
    /// Eventuale errore restituito dal sistema operativo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Stub dello stato `WebBridgeStatus` usato sui target mobile dove il server HTTP locale non esiste.
#[cfg(not(desktop))]
#[derive(Debug, Clone, Serialize)]
pub struct WebBridgeStatus {
    /// Sempre `false` su mobile.
    pub supported: bool,
    /// Sempre `false` su mobile.
    pub running: bool,
    /// Sempre `false` su mobile.
    pub enabled: bool,
    /// Sempre `false` su mobile.
    pub lan_enabled: bool,
    /// Sempre `0` su mobile.
    pub port: u16,
    /// Stringa vuota su mobile.
    pub bind_addr: String,
    /// Stringa vuota su mobile.
    pub local_url: String,
    /// Lista vuota su mobile.
    pub lan_urls: Vec<String>,
    /// Stringa vuota su mobile.
    pub access_token: String,
    /// Messaggio esplicativo mostrato in UI quando interrogato da mobile.
    pub last_error: Option<String>,
}

// ============================================================================
// 2. Helper Finestra, System Tray & Scorciatoia Globale Desktop
// ============================================================================

/// Risolve la directory locale in cui persistono `atlas.db`, `vault.enc` e asset temporanei.
///
/// Ordine di priorità:
/// 1. Variabile d'ambiente `ATLAS_DATA_DIR` (utile per istanze portabili o test).
/// 2. Directory di configurazione app standard risolta da Tauri (`app_config_dir`).
/// 3. Directory di lavoro corrente come ultimo fallback.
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

/// Ripristina, rende visibile e porta in primo piano la finestra principale `"main"`.
#[cfg(desktop)]
fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// Mostra la finestra principale e notifica il frontend di aprire il pannello rapido (Overlay).
///
/// ### Effetti collaterali
/// Emette l'evento Tauri `atlas://quick-overlay` indicando la sorgente (`"tray"`, ecc.).
#[cfg(desktop)]
fn open_quick_overlay(app: &AppHandle, source: &str) {
    show_main_window(app);
    let _ = app.emit("atlas://quick-overlay", serde_json::json!({ "source": source }));
}

/// Alterna visibilità della finestra principale: nasconde se già visibile e a fuoco, altrimenti apre l'overlay.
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
///
/// Nota: la struct Win32 `COLORREF` memorizza i canali nell'ordine inverso BGR
/// (rosso nei byte meno significativi, blu in quelli più significativi).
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
///
/// Su Windows 11/10 invoca `DwmSetWindowAttribute` tramite FFI su `dwmapi.dll`:
/// - attributo `20` (`DWMWA_USE_IMMERSIVE_DARK_MODE`) per la cornice scura/chiara;
/// - attributo `35` (`DWMWA_CAPTION_COLOR`) per il colore di sfondo della barra del titolo;
/// - attributo `36` (`DWMWA_TEXT_COLOR`) per il contrasto del testo del titolo.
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
        // Costanti ufficiali DWM (Desktop Window Manager) Windows 10/11.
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
        // Valori COLORREF (0x00BBGGRR) di fallback coerenti con le palette chiaro/scuro dell'HUD.
        let caption_color: u32 = bg_hex
            .and_then(parse_hex_colorref)
            .unwrap_or(if light { 0x00fbf4ee } else { 0x000f0904 });
        let text_color: u32 = if light { 0x002a170f } else { 0x00f8e8d8 };

        // Sicurezza: passa puntatori a variabili locali vive sull'intero arco della chiamata Win32.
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

/// Verifica su Windows se la chiave `ATLAS` è registrata in `HKCU\...\Run`.
#[cfg(target_os = "windows")]
fn read_autostart_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    // Flag Win32 per impedire lo sfarfallio di una finestra console durante la query del registro.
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

/// Restituisce il percorso del file plist `LaunchAgents` usato su macOS per l'avvio automatico.
#[cfg(target_os = "macos")]
fn autostart_plist_path() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .map(|h| PathBuf::from(h).join("Library/LaunchAgents/com.atlas.assistant.plist"))
}

/// Verifica su macOS se il file plist di avvio automatico è presente.
#[cfg(target_os = "macos")]
fn read_autostart_enabled() -> bool {
    autostart_plist_path()
        .map(|p| p.exists())
        .unwrap_or(false)
}

/// Restituisce il percorso XDG del file `atlas.desktop` su Linux (`$XDG_CONFIG_HOME/autostart` o `~/.config/autostart`).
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

/// Verifica su Linux se il file `.desktop` di avvio automatico esiste.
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

/// Abilita o disabilita l'avvio automatico al login utente passando il flag `--autostart`.
///
/// - **Windows**: scrive/elimina il valore `REG_SZ` `"ATLAS"` sotto
///   `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` tramite `reg.exe` senza console.
/// - **macOS**: crea/rimuove `~/Library/LaunchAgents/com.atlas.assistant.plist` con `RunAtLoad`.
/// - **Linux**: crea/rimuove `$XDG_CONFIG_HOME/autostart/atlas.desktop` (compatibile GNOME/KDE/XFCE).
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
        // Evita l'apertura transitoria di una finestra cmd/console su Windows.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = if enabled {
            // Il flag `--autostart` fa partire ATLAS nascosto direttamente nella system tray.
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

/// Registra o rimuove la scorciatoia globale da tastiera sul sistema operativo desktop.
///
/// Esegue sempre `unregister_all()` prima di procedere, così da evitare registrazioni
/// duplicate o combinazioni rimaste attive dopo un cambio impostazioni.
#[cfg(desktop)]
fn apply_global_shortcut(app: &AppHandle, enabled: bool, raw_combo: &str) -> ShortcutStatus {
    let combo = if raw_combo.trim().is_empty() {
        DEFAULT_HOTKEY_COMBO.to_string()
    } else {
        raw_combo.trim().to_string()
    };

    // Rilascia ogni hotkey precedente prima di registrare la nuova combinazione.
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

/// Riferimenti agli elementi toggle del menu System Tray aggiornabili da tray o da IPC.
#[cfg(desktop)]
struct TrayMenuState {
    autostart_item: IconMenuItem<tauri::Wry>,
    hotkey_item: IconMenuItem<tauri::Wry>,
}

/// Formatta l'etichetta della voce tray per l'avvio automatico del PC.
#[cfg(desktop)]
fn tray_autostart_label(enabled: bool) -> &'static str {
    if enabled {
        "Avvio automatico PC (ON)"
    } else {
        "Avvio automatico PC (OFF)"
    }
}

/// Formatta l'etichetta della voce tray per la scorciatoia globale da tastiera.
#[cfg(desktop)]
fn tray_hotkey_label(enabled: bool) -> &'static str {
    if enabled {
        "Scorciatoia globale (ON)"
    } else {
        "Scorciatoia globale (OFF)"
    }
}

/// Aggiorna etichette e icone delle voci toggle nel menu System Tray (sicuro se non inizializzato).
#[cfg(desktop)]
pub(crate) fn refresh_tray_desktop_items(app: &AppHandle, autostart_on: bool, hotkey_on: bool) {
    if let Some(tray_state) = app.try_state::<TrayMenuState>() {
        let _ = tray_state
            .autostart_item
            .set_text(tray_autostart_label(autostart_on));
        let _ = tray_state
            .autostart_item
            .set_icon(Some(tray_icons::autostart_icon(autostart_on)));
        let _ = tray_state
            .hotkey_item
            .set_text(tray_hotkey_label(hotkey_on));
        let _ = tray_state
            .hotkey_item
            .set_icon(Some(tray_icons::hotkey_icon(hotkey_on)));
    }
}

/// Crea e configura l'icona persistente nella system tray con menu contestuale dotato di icone.
///
/// ### Azioni del menu
/// - `tray_overlay`: mostra la finestra principale e apre l'overlay di richiamo rapido.
/// - `tray_toggle`: mostra/nasconde la finestra principale.
/// - `tray_autostart`: attiva/disattiva l'avvio automatico del PC al login utente.
/// - `tray_hotkey`: attiva/disattiva la scorciatoia globale da tastiera salvandola su SQLite.
/// - `tray_restart`: salva la chat corrente, azzera le cache di `AtlasCore`, riavvia
///   il `WebBridgeManager` ed emette `atlas://cache-reset` verso la WebView.
/// - `tray_quit`: nasconde subito la finestra, imposta `quitting = true`, esegue
///   `flush_and_sync_before_exit` (con timeout di 6 s) e chiude il processo con `exit(0)`.
///
/// Il click sinistro sull'icona della tray riporta direttamente in primo piano ATLAS.
#[cfg(desktop)]
fn setup_tray_icon(app: &tauri::App, initial_hotkey_on: bool) -> tauri::Result<()> {
    let initial_autostart_on = read_autostart_enabled();

    let overlay_item = IconMenuItem::with_id(
        app,
        "tray_overlay",
        "Richiamo Rapido (Overlay)",
        true,
        Some(tray_icons::overlay_icon()),
        None::<&str>,
    )?;
    let toggle_item = IconMenuItem::with_id(
        app,
        "tray_toggle",
        "Mostra / Nascondi ATLAS",
        true,
        Some(tray_icons::toggle_window_icon()),
        None::<&str>,
    )?;
    let sep_desktop = PredefinedMenuItem::separator(app)?;
    let autostart_item = IconMenuItem::with_id(
        app,
        "tray_autostart",
        tray_autostart_label(initial_autostart_on),
        true,
        Some(tray_icons::autostart_icon(initial_autostart_on)),
        None::<&str>,
    )?;
    let hotkey_item = IconMenuItem::with_id(
        app,
        "tray_hotkey",
        tray_hotkey_label(initial_hotkey_on),
        true,
        Some(tray_icons::hotkey_icon(initial_hotkey_on)),
        None::<&str>,
    )?;
    let sep_actions = PredefinedMenuItem::separator(app)?;
    let restart_item = IconMenuItem::with_id(
        app,
        "tray_restart",
        "Riavvia / Reset cache",
        true,
        Some(tray_icons::restart_icon()),
        None::<&str>,
    )?;
    let quit_item = IconMenuItem::with_id(
        app,
        "tray_quit",
        "Esci da ATLAS",
        true,
        Some(tray_icons::quit_icon()),
        None::<&str>,
    )?;

    let menu = Menu::with_items(
        app,
        &[
            &overlay_item,
            &toggle_item,
            &sep_desktop,
            &autostart_item,
            &hotkey_item,
            &sep_actions,
            &restart_item,
            &quit_item,
        ],
    )?;

    // Espone gli handle dei due toggle così anche i comandi IPC possono sincronizzarne icona e testo.
    app.manage(TrayMenuState {
        autostart_item,
        hotkey_item,
    });

    let mut builder = TrayIconBuilder::with_id("atlas-tray")
        .menu(&menu)
        .tooltip("ATLAS — Assistente AI")
        // Mantiene il menu solo sul click destro così il sinistro apre direttamente ATLAS.
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray_overlay" => open_quick_overlay(app, "tray"),
            "tray_toggle" => toggle_main_window(app, "tray_toggle"),
            "tray_autostart" => {
                let next = !read_autostart_enabled();
                let res = apply_autostart(next);
                let hotkey_now = app
                    .try_state::<AppState>()
                    .map(|st| st.core.hotkey_config().0)
                    .unwrap_or(false);
                refresh_tray_desktop_items(app, res.enabled, hotkey_now);
                let _ = app.emit(
                    "atlas://desktop-prefs-changed",
                    serde_json::json!({
                        "autostart_enabled": res.enabled,
                        "hotkey_enabled": hotkey_now,
                    }),
                );
            }
            "tray_hotkey" => {
                let Some(state) = app.try_state::<AppState>() else {
                    return;
                };
                let (cur_enabled, combo) = state.core.hotkey_config();
                let next = !cur_enabled;
                let res = apply_global_shortcut(app, next, &combo);
                let actual_enabled = res.enabled;
                state.core.set_hotkey_config(actual_enabled, &res.shortcut);
                let autostart_now = read_autostart_enabled();
                refresh_tray_desktop_items(app, autostart_now, actual_enabled);
                let _ = app.emit(
                    "atlas://desktop-prefs-changed",
                    serde_json::json!({
                        "autostart_enabled": autostart_now,
                        "hotkey_enabled": actual_enabled,
                        "hotkey_combo": res.shortcut,
                    }),
                );
            }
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
                // Imposta il flag atomico prima di chiudere affinché `CloseRequested` non blocchi l'uscita.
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
// ============================================================================
// 3. Comandi IPC Tauri 2 (estratti in `src-tauri/src/commands/`)
// ============================================================================

mod commands;

#[cfg(desktop)]
use commands::proactive_shell::flush_and_sync_before_exit;
#[cfg(target_os = "windows")]
use commands::proactive_shell::ensure_windows_toast_aumid;

// 4. Bootstrap Applicazione Tauri 2 (Desktop + Mobile)
// ============================================================================

/// Inizializza e avvia il runtime Tauri 2 multipiattaforma di ATLAS.
///
/// ### Sequenza di bootstrap
/// 1. Registra i plugin nativi per piattaforma (`tauri-plugin-notification` su macOS,
///    `tauri-plugin-global-shortcut` su desktop con handler su `ShortcutState::Pressed`).
/// 2. Nella closure `setup`, risolve `data_dir`, costruisce `AtlasCore` e registra
///    `AppState` nel container gestito da Tauri.
/// 3. Solo su desktop: avvia `WebBridgeManager` in background, crea l'icona di
///    system tray, applica il tema scuro DWM di default, registra l'AUMID Windows
///    per i Toast WinRT, attiva la scorciatoia globale solo se abilitata nelle
///    preferenze e nasconde la finestra se lanciato con `--autostart`.
/// 4. Intercetta `WindowEvent::CloseRequested` sulla finestra `"main"`: se
///    `AppState::quitting` è `false`, impedisce la chiusura del processo e riduce
///    ATLAS nella system tray.
/// 5. Registra tutti i comandi IPC con `tauri::generate_handler![...]` e avvia
///    il loop eventi con `tauri::generate_context!()`.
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

                setup_tray_icon(app, hotkey_attiva)?;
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
                    // Chiude davvero il processo solo se `quitting` è stato impostato da tray/IPC.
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
            commands::core_cloud::get_settings,
            commands::core_cloud::save_settings,
            commands::core_cloud::sync_models,
            commands::core_cloud::stream_chat,
            commands::core_cloud::clear_chat,
            commands::core_cloud::truncate_chat,
            commands::core_cloud::fork_chat,
            commands::core_cloud::get_saved_chats,
            commands::core_cloud::new_chat,
            commands::core_cloud::open_saved_chat,
            commands::core_cloud::delete_saved_chat,
            commands::core_cloud::get_memory,
            commands::core_cloud::add_memory,
            commands::core_cloud::delete_memory,
            commands::core_cloud::get_storage_status,
            commands::core_cloud::search_memory,
            commands::core_cloud::export_backup,
            commands::core_cloud::import_backup,
            commands::core_cloud::get_cloud_sync_status,
            commands::core_cloud::configure_google_oauth,
            commands::core_cloud::configure_cloud_oauth,
            commands::core_cloud::start_google_auth,
            commands::core_cloud::start_cloud_auth,
            commands::core_cloud::cancel_google_auth,
            commands::core_cloud::cancel_cloud_auth,
            commands::core_cloud::disconnect_google,
            commands::core_cloud::disconnect_cloud,
            commands::core_cloud::save_cloud_passphrase,
            commands::core_cloud::set_cloud_include_keys,
            commands::core_cloud::sync_google_drive,
            commands::core_cloud::sync_cloud,
            commands::core_cloud::get_continuity_state,
            commands::core_cloud::configure_auto_sync,
            commands::core_cloud::run_auto_sync,
            commands::core_cloud::accept_session_handoff,
            commands::core_cloud::dismiss_session_handoff,
            commands::core_cloud::open_external_url,
            commands::core_cloud::get_stats,
            commands::device_smarthome::get_device_profile,
            commands::device_smarthome::sync_device_context,
            commands::device_smarthome::launch_app,
            commands::device_smarthome::get_device_control_state,
            commands::device_smarthome::run_media_control,
            commands::device_smarthome::set_screen_brightness,
            commands::device_smarthome::run_power_action,
            commands::device_smarthome::capture_screenshot,
            commands::device_smarthome::save_allowed_file_dirs,
            commands::device_smarthome::search_local_files,
            commands::device_smarthome::read_local_file,
            commands::device_smarthome::get_workspace_overview,
            commands::device_smarthome::execute_workspace_action,
            commands::device_smarthome::search_cloud_documents,
            commands::device_smarthome::read_cloud_document,
            commands::device_smarthome::get_smarthome_state,
            commands::device_smarthome::save_smarthome_config,
            commands::device_smarthome::pair_hue_bridge,
            commands::device_smarthome::exchange_ha_oauth_code,
            commands::device_smarthome::save_matter_entry,
            commands::device_smarthome::list_matter_entries,
            commands::device_smarthome::remove_matter_entry,
            commands::device_smarthome::openrouter_start_oauth,
            commands::device_smarthome::openrouter_finish_oauth,
            commands::device_smarthome::openrouter_status,
            commands::device_smarthome::openrouter_disconnect,
            commands::device_smarthome::get_push_config,
            commands::device_smarthome::save_push_config,
            commands::device_smarthome::test_push_notification,
            commands::device_smarthome::get_webdav_config,
            commands::device_smarthome::save_webdav_config,
            commands::device_smarthome::upload_backup_webdav,
            commands::device_smarthome::restore_backup_webdav,
            commands::device_smarthome::estimate_travel_time,
            commands::device_smarthome::probe_solar_fronius,
            commands::device_smarthome::probe_shelly_3em,
            commands::device_smarthome::list_paperless_docs,
            commands::device_smarthome::control_kodi_lan,
            commands::device_smarthome::list_jellyfin_sessions,
            commands::device_smarthome::get_energy_lan_endpoints,
            commands::device_smarthome::save_energy_lan_endpoints,
            commands::device_smarthome::get_commute_coords,
            commands::device_smarthome::save_commute_coords,
            commands::device_smarthome::get_obsidian_vault_path,
            commands::device_smarthome::save_obsidian_vault_path,
            commands::device_smarthome::get_tailscale_status,
            commands::device_smarthome::get_searxng_url,
            commands::device_smarthome::get_extra_ai_keys_status,
            commands::device_smarthome::save_extra_ai_key,
            commands::device_smarthome::save_searxng_url,
            commands::device_smarthome::inspect_obsidian_vault,
            commands::device_smarthome::upsert_smarthome_device,
            commands::device_smarthome::remove_smarthome_device,
            commands::device_smarthome::upsert_smarthome_scene,
            commands::device_smarthome::remove_smarthome_scene,
            commands::device_smarthome::run_smarthome_command,
            commands::device_smarthome::run_smarthome_scene,
            commands::core_cloud::get_weather,
            commands::core_cloud::suggest_cities,
            commands::device_smarthome::get_voices,
            commands::device_smarthome::select_voice,
            commands::device_smarthome::synthesize_tts,
            commands::device_smarthome::get_local_voice_status,
            commands::device_smarthome::save_local_voice_config,
            commands::device_smarthome::download_local_voice_model,
            commands::device_smarthome::install_local_voice_engine,
            commands::device_smarthome::open_voice_models_dir,
            commands::device_smarthome::transcribe_local_audio,
            commands::device_smarthome::get_notifications,
            commands::device_smarthome::clear_notifications,
            commands::proactive_shell::get_proactive_state,
            commands::proactive_shell::save_proactive_prefs,
            commands::proactive_shell::evaluate_proactive,
            commands::proactive_shell::dismiss_proactive_alert,
            commands::proactive_shell::reset_proactive_habits,
            commands::proactive_shell::send_native_notification,
            commands::proactive_shell::set_window_theme,
            commands::proactive_shell::save_current_chat,
            commands::proactive_shell::restart_app,
            commands::proactive_shell::shutdown_app,
            commands::proactive_shell::set_global_shortcut,
            commands::proactive_shell::get_autostart_status,
            commands::proactive_shell::set_autostart,
            commands::proactive_shell::get_web_bridge_status,
            commands::proactive_shell::configure_web_bridge,
            commands::proactive_shell::regenerate_web_bridge_token,
            commands::automation_mesh::analyze_image,
            commands::automation_mesh::analyze_screen_context,
            commands::automation_mesh::read_clipboard,
            commands::automation_mesh::process_clipboard,
            commands::automation_mesh::list_snippets,
            commands::automation_mesh::upsert_snippet,
            commands::automation_mesh::delete_snippet,
            commands::automation_mesh::generate_snippet,
            commands::automation_mesh::get_routines_focus_overview,
            commands::automation_mesh::upsert_routine,
            commands::automation_mesh::delete_routine,
            commands::automation_mesh::run_routine,
            commands::automation_mesh::evaluate_context_routines,
            commands::automation_mesh::start_focus_session,
            commands::automation_mesh::stop_focus_session,
            commands::automation_mesh::save_notification_filter,
            commands::automation_mesh::query_semantic_memory,
            commands::automation_mesh::list_meetings,
            commands::automation_mesh::analyze_meeting_transcript,
            commands::automation_mesh::delete_meeting,
            commands::automation_mesh::export_meeting_action,
            commands::automation_mesh::get_messaging_state,
            commands::automation_mesh::save_messaging_config,
            commands::automation_mesh::upsert_messaging_contact,
            commands::automation_mesh::delete_messaging_contact,
            commands::automation_mesh::sync_telegram_inbox,
            commands::automation_mesh::send_quick_message,
            commands::automation_mesh::scan_pc_maintenance,
            commands::automation_mesh::delete_maintenance_file,
            commands::automation_mesh::get_network_security_snapshot,
            commands::automation_mesh::save_network_monitor_config,
            commands::automation_mesh::get_automation_overview,
            commands::automation_mesh::upsert_dev_target,
            commands::automation_mesh::delete_dev_target,
            commands::automation_mesh::check_dev_target,
            commands::automation_mesh::upsert_web_watch,
            commands::automation_mesh::delete_web_watch,
            commands::automation_mesh::check_web_watch,
            commands::automation_mesh::upsert_form_profile,
            commands::automation_mesh::delete_form_profile,
            commands::automation_mesh::probe_local_ai,
            commands::automation_mesh::get_local_ai_guide,
            commands::automation_mesh::install_local_ollama,
            commands::automation_mesh::start_local_ollama,
            commands::automation_mesh::pull_local_ollama_model,
            commands::automation_mesh::get_on_device_slm_status,
            commands::automation_mesh::download_on_device_slm_model,
            commands::automation_mesh::delete_on_device_slm_model,
            commands::automation_mesh::get_rag_status,
            commands::automation_mesh::index_rag_documents,
            commands::automation_mesh::search_rag_documents,
            commands::automation_mesh::clear_rag_index,
            commands::automation_mesh::list_mcp_servers,
            commands::automation_mesh::upsert_mcp_server,
            commands::automation_mesh::delete_mcp_server,
            commands::automation_mesh::sync_mcp_server_tools,
            commands::automation_mesh::call_mcp_tool,
            commands::automation_mesh::list_open_accounts,
            commands::automation_mesh::upsert_open_account,
            commands::automation_mesh::delete_open_account,
            commands::automation_mesh::sync_open_standards,
            commands::automation_mesh::send_open_smtp_email,
            commands::automation_mesh::get_mqtt_config,
            commands::automation_mesh::save_mqtt_config,
            commands::automation_mesh::publish_mqtt_message,
            commands::automation_mesh::discover_lan_devices,
            commands::automation_mesh::sync_home_assistant_realtime,
            commands::automation_mesh::list_smarthome_connectors,
            commands::automation_mesh::configure_smarthome_connector,
            commands::automation_mesh::sync_smarthome_connector,
            commands::automation_mesh::disconnect_smarthome_connector,
            commands::automation_mesh::get_mesh_info,
            commands::automation_mesh::regenerate_mesh_pin,
            commands::automation_mesh::discover_mesh_lan_candidates,
            commands::automation_mesh::upsert_mesh_peer,
            commands::automation_mesh::delete_mesh_peer,
            commands::automation_mesh::sync_mesh_peer,
            commands::automation_mesh::list_user_plugins,
            commands::automation_mesh::save_user_plugin,
            commands::automation_mesh::delete_user_plugin,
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

    /// Fornisce un runtime Tokio multi-thread condiviso per le chiamate asincrone JNI Android Auto.
    ///
    /// Viene inizializzato una sola volta tramite `OnceLock` per evitare di ricreare
    /// thread pool a ogni richiesta vocale proveniente dall'infotainment.
    fn shared_runtime() -> Option<&'static Runtime> {
        static RT: OnceLock<Option<Runtime>> = OnceLock::new();
        RT.get_or_init(|| Runtime::new().ok()).as_ref()
    }

    /// Serializza un valore Rust in stringa JSON e lo alloca come `jstring` JVM.
    fn json_to_jstring<'local, T: Serialize>(env: &mut JNIEnv<'local>, value: &T) -> jstring {
        let json_str = serde_json::to_string(value)
            .unwrap_or_else(|e| format!("{{\"ok\":false,\"error\":\"Serializzazione JSON: {e}\"}}"));
        env.new_string(json_str)
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }

    /// Costruisce una risposta JSON standard `{ ok: false, error }` allocata come `jstring`.
    fn error_jstring<'local>(env: &mut JNIEnv<'local>, msg: &str) -> jstring {
        let json_str = serde_json::json!({ "ok": false, "error": msg }).to_string();
        env.new_string(json_str)
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }

    /// Inizializza `AtlasCore` sulla directory dati condivisa Android e restituisce il puntatore opaco.
    ///
    /// ### Contratto di ownership JNI
    /// L'oggetto viene allocato sullo heap Rust con `Box::into_raw` e restituito a Kotlin
    /// come `jlong`. Il chiamante Java/Kotlin **deve** chiamare esattamente una volta
    /// `nativeFree(handle_ptr)` al termine della sessione per evitare memory leak.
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

    /// Libera l'istanza `AtlasCore` allocata per la sessione Android Auto.
    ///
    /// ### Sicurezza
    /// Ignora puntatori nulli (`0`); per valori non nulli ricostruisce il `Box<AtlasCore>`
    /// originale e lo rilascia immediatamente. Chiamare due volte lo stesso handle è UB.
    #[no_mangle]
    pub extern "system" fn Java_com_atlas_assistant_auto_AtlasCoreBridge_nativeFree<'local>(
        _env: JNIEnv<'local>,
        _thiz: JObject<'local>,
        handle_ptr: jlong,
    ) {
        if handle_ptr != 0 {
            // Sicurezza: `handle_ptr` deve provenire da una precedente `nativeInit` non ancora liberata.
            unsafe {
                drop(Box::from_raw(handle_ptr as *mut AtlasCore));
            }
        }
    }

    /// Restituisce in JSON le schede rapide sicure alla guida generate da `atlas-core`.
    ///
    /// Verifica che `handle_ptr` sia valido prima di dereferenziarlo in sola lettura.
    #[no_mangle]
    pub extern "system" fn Java_com_atlas_assistant_auto_AtlasCoreBridge_nativeGetCarCards<'local>(
        mut env: JNIEnv<'local>,
        _thiz: JObject<'local>,
        handle_ptr: jlong,
    ) -> jstring {
        if handle_ptr == 0 {
            return error_jstring(&mut env, "Handle AtlasCore nullo");
        }
        // Sicurezza: prestito immutabile valido finché il caller non invoca `nativeFree`.
        let core = unsafe { &*(handle_ptr as *const AtlasCore) };
        let cards = core.get_car_cards();
        json_to_jstring(&mut env, &cards)
    }

    /// Esegue una richiesta testuale rapida su `atlas-core` per la risposta in auto.
    ///
    /// Sincronizza prima il contesto dispositivo come `car` / `android-auto` affinché
    /// i prompt e le risposte siano brevi e adatti alla lettura vocale alla guida, poi
    /// esegue `core.quick_ask` in modo sincrono sul runtime Tokio condiviso.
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
        // Sicurezza: prestito immutabile valido finché il caller non invoca `nativeFree`.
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

#[cfg(test)]
mod external_url_tests {
    use super::commands::core_cloud::is_allowed_external_url;

    /// Verifica che `is_allowed_external_url` accetti tutti i portali ufficiali
    /// (Google, Microsoft, OpenRouter, console AI, WhatsApp/Telegram, Home Assistant OAuth)
    /// e blocchi schemi pericolosi, domini arbitrari e iniezioni di spazi/control char.
    #[test]
    fn test_is_allowed_external_url_allowlist_e_blocchi() {
        // URL legittimi consentiti
        assert!(is_allowed_external_url("https://openrouter.ai/auth?callback_url=http%3A%2F%2F127.0.0.1%3A47821%2F"));
        assert!(is_allowed_external_url("https://aistudio.google.com/apikey"));
        assert!(is_allowed_external_url("https://console.groq.com/keys"));
        assert!(is_allowed_external_url("https://platform.openai.com/api-keys"));
        assert!(is_allowed_external_url("https://console.anthropic.com/settings/keys"));
        assert!(is_allowed_external_url("https://accounts.google.com/o/oauth2/v2/auth?client_id=123"));
        assert!(is_allowed_external_url("https://login.microsoftonline.com/common/oauth2/v2.0/authorize"));
        assert!(is_allowed_external_url("https://wa.me/393331234567?text=Ciao"));
        assert!(is_allowed_external_url("https://t.me/share/url?url=test"));
        assert!(is_allowed_external_url("http://homeassistant.local:8123/auth/authorize?response_type=code"));
        assert!(is_allowed_external_url("https://example.ui.nabu.casa/auth/authorize?response_type=code"));

        // Schemi e domini non consentiti / iniezioni
        assert!(!is_allowed_external_url(""));
        assert!(!is_allowed_external_url("javascript:alert(1)"));
        assert!(!is_allowed_external_url("file:///C:/Windows/System32/cmd.exe"));
        assert!(!is_allowed_external_url("data:text/html,<script>alert(1)</script>"));
        assert!(!is_allowed_external_url("https://evil.example.com/phishing"));
        assert!(!is_allowed_external_url("http://homeassistant.local:8123/auth/authorize?a=1 b=2"));
        assert!(!is_allowed_external_url("https://openrouter.ai/auth\n--evil"));
    }
}
