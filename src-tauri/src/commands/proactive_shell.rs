//! ATLAS Shell Nativa — Comandi IPC Motore Proattivo, Notifiche OS, Finestra & Web Bridge (3.8–3.9)
//!
//! Estratto da `src-tauri/src/lib.rs` per migliorare leggibilità, manutenzione
//! e velocità di compilazione incrementale senza alterare la firma pubblica IPC.

use crate::*;
// ============================================================================
// 3.8 Motore Proattivo & Notifiche Native OS
// ============================================================================

/// Restituisce preferenze, avvisi attivi e abitudini apprese del motore proattivo.
#[tauri::command]
pub fn get_proactive_state(state: State<'_, AppState>) -> Result<ProactiveState, String> {
    Ok(state.core.get_proactive_state())
}

/// Salva le preferenze del motore proattivo (briefing, soglie, orari silenziosi).
#[tauri::command]
pub fn save_proactive_prefs(
    state: State<'_, AppState>,
    prefs: ProactivePreferences,
) -> Result<ProactiveState, String> {
    Ok(state.core.save_proactive_prefs(prefs))
}

/// Valuta contesto corrente (meteo, agenda, sistema, abitudini) generando eventuali alert proattivi.
#[tauri::command]
pub async fn evaluate_proactive(
    state: State<'_, AppState>,
    weather_context: Option<WeatherData>,
    force_briefing: Option<bool>,
) -> Result<ProactiveEvaluateResponse, String> {
    Ok(state
        .core
        .evaluate_proactive(weather_context, force_briefing.unwrap_or(false))
        .await)
}

/// Chiude e archivia l'alert proattivo identificato da `alert_id`.
#[tauri::command]
pub fn dismiss_proactive_alert(
    state: State<'_, AppState>,
    alert_id: String,
) -> Result<ProactiveState, String> {
    Ok(state.core.dismiss_proactive_alert(&alert_id))
}

/// Azzera i dati statistici delle abitudini utente apprese dal motore proattivo.
#[tauri::command]
pub fn reset_proactive_habits(state: State<'_, AppState>) -> Result<ProactiveState, String> {
    Ok(state.core.reset_proactive_habits())
}

/// Identificatore `AppUserModelId` registrato su Windows per attribuire icona e nome ATLAS ai Toast WinRT.
#[cfg(target_os = "windows")]
const ATLAS_WIN_AUMID: &str = "com.atlas.assistant";

/// Byte PNG dell'icona applicativa incorporati a compile-time per le notifiche desktop (Windows/Linux).
#[cfg(any(
    target_os = "windows",
    all(unix, not(target_os = "macos"), not(target_os = "android"), not(target_os = "ios"))
))]
const ATLAS_TOAST_ICON_BYTES: &[u8] = include_bytes!("../../icons/icon.png");

/// Script PowerShell che registra l'`AppUserModelId` di ATLAS in `HKCU:\Software\Classes\AppUserModelId`
/// e abilita la visualizzazione nel Centro Notifiche Windows (`ShowInActionCenter = 1`).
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

/// Script PowerShell che mostra un Toast WinRT (`ToastGeneric`) con escaping XML preventivo
/// di titolo e corpo passati tramite variabili d'ambiente (`ATLAS_TOAST_TITLE`, `ATLAS_TOAST_BODY`).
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

/// Estrae l'icona PNG di ATLAS nella directory dati locale e ne restituisce il percorso assoluto.
///
/// Evita riscritture su disco se il file esiste già con la stessa dimensione in byte;
/// su Windows rimuove l'eventuale prefisso esteso `\\?\` prodotto da `canonicalize()`
/// perché non sempre accettato da API WinRT/Shell per `IconUri`.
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

/// Avvia uno script PowerShell silenzioso su un thread separato per registrare o mostrare Toast Windows.
///
/// ### Sicurezza e UX
/// - `CREATE_NO_WINDOW` e `-WindowStyle Hidden` impediscono finestre lampeggianti.
/// - I valori dinamici (titolo, corpo, percorsi) sono passati esclusivamente via
///   variabili d'ambiente (`cmd.env`) per evitare command/script injection.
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

/// Registra in HKCU l'`AppUserModelId` di ATLAS con nome e icona dedicati per le notifiche Windows.
#[cfg(target_os = "windows")]
pub(crate) fn ensure_windows_toast_aumid(app: &AppHandle) {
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
///
/// - Tronca titolo a 120 caratteri e corpo a 360 per compatibilità con i banner di sistema.
/// - **Windows**: garantisce l'AUMID in registro e mostra un Toast WinRT via PowerShell hidden.
/// - **macOS**: usa `tauri-plugin-notification` (bundle `ATLAS.app`), con fallback `osascript`.
/// - **Linux**: invoca `notify-send` con `--app-name=ATLAS` e icona locale estratta.
/// - **Mobile**: restituisce `Ok(false)` (gestito dal layer nativo Java/Swift).
#[tauri::command]
pub fn send_native_notification(app: AppHandle, title: String, body: String) -> Result<bool, String> {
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

/// Salva la chat attiva e tenta un ultimo auto-sync di chiusura con timeout di 6 secondi.
///
/// Il timeout garantisce che il processo non resti appeso all'uscita in caso di rete assente.
pub(crate) async fn flush_and_sync_before_exit(core: Arc<AtlasCore>) {
    let _ = core.save_current_chat();
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(6),
        core.run_auto_sync("shutdown"),
    )
    .await;
}

// ============================================================================
// 3.9 Finestra, Ciclo di Vita, Scorciatoia Globale, Autostart & Web Bridge
// ============================================================================

/// Aggiorna tema e colore della barra del titolo nativa della finestra desktop.
#[tauri::command]
pub fn set_window_theme(app: AppHandle, light: bool, bg_hex: Option<String>) -> bool {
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

/// Forza il salvataggio immediato della conversazione corrente su SQLite.
#[tauri::command]
pub fn save_current_chat(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.core.save_current_chat())
}

/// Svuota le cache interne in memoria di `AtlasCore` per ricaricare stato e modelli freschi.
#[tauri::command]
pub async fn restart_app(state: State<'_, AppState>) -> Result<(), String> {
    state.core.reset_caches().await;
    Ok(())
}

/// Avvia la chiusura pulita dell'applicazione salvando chat e sync prima di `app.exit(0)`.
#[tauri::command]
pub async fn shutdown_app(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.quitting.store(true, Ordering::SeqCst);
    flush_and_sync_before_exit(state.core.clone()).await;
    app.exit(0);
    Ok(())
}

/// Abilita, disabilita o aggiorna la scorciatoia globale desktop (non supportata su mobile).
#[tauri::command]
pub fn set_global_shortcut(
    app: AppHandle,
    enabled: bool,
    shortcut: Option<String>,
) -> Result<ShortcutStatus, String> {
    #[cfg(desktop)]
    {
        let combo = shortcut.unwrap_or_else(|| DEFAULT_HOTKEY_COMBO.to_string());
        let res = apply_global_shortcut(&app, enabled, &combo);
        refresh_tray_desktop_items(&app, read_autostart_enabled(), res.enabled);
        Ok(res)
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

/// Legge se l'avvio automatico al login del sistema operativo è attivo su desktop.
#[tauri::command]
pub fn get_autostart_status() -> Result<AutostartStatus, String> {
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

/// Attiva o disattiva l'avvio automatico di ATLAS al login dell'utente su desktop.
#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<AutostartStatus, String> {
    #[cfg(desktop)]
    {
        let res = apply_autostart(enabled);
        let hotkey_now = app
            .try_state::<AppState>()
            .map(|st| st.core.hotkey_config().0)
            .unwrap_or(false);
        refresh_tray_desktop_items(&app, res.enabled, hotkey_now);
        Ok(res)
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, enabled);
        Ok(AutostartStatus {
            ok: false,
            enabled: false,
            supported: false,
            error: Some("Avvio automatico disponibile solo su desktop.".to_string()),
        })
    }
}

/// Restituisce stato, URL locali/LAN e token corrente del Bridge HTTP/SSE desktop.
#[tauri::command]
pub fn get_web_bridge_status(app: AppHandle) -> Result<WebBridgeStatus, String> {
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

/// Aggiorna abilitazione, accesso LAN e porta del Bridge HTTP/SSE riavviando il listener.
#[tauri::command]
pub async fn configure_web_bridge(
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

/// Rigenera il PIN/Token LAN del Bridge HTTP/SSE invalidando immediatamente il precedente.
#[tauri::command]
pub fn regenerate_web_bridge_token(app: AppHandle) -> Result<WebBridgeStatus, String> {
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

