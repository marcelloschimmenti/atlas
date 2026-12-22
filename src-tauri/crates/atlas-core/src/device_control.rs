//! ATLAS Core - Controllo Multimediale, Sistema Avanzato, Screenshot & File Locali (Fase 7)
//!
//! Fornisce controlli di sistema multipiattaforma (volume, riproduzione media,
//! luminosità schermo, blocco/sospensione con conferma esplicita), cattura
//! screenshot PNG in `<data_dir>/screenshots` e gestione sicura dei file
//! locali limitata alle sole cartelle autorizzate dall'utente.

use crate::storage::MemoriaStore;
use crate::types::{
    AtlasError, AtlasResult, DeviceControlCapabilities, DeviceControlResult, DeviceControlState,
    LocalFileEntry, LocalFileReadResult, LocalFileSearchResult, PendingAction, ScreenshotResult,
    WorkspaceActionResult,
};
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
use base64::engine::general_purpose::STANDARD as BASE64_STD;
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
use base64::Engine as _;
use chrono::{DateTime, Local};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
use std::process::Command;
use uuid::Uuid;

// ============================================================================
// 1. Costanti, Whitelist Cartelle & Sicurezza File Locali
// ============================================================================

const META_ALLOWED_FILE_DIRS: &str = "local_files_allowed_dirs_json";
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
const MAX_SCREENSHOTS_KEPT: usize = 20;
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
const MAX_PREVIEW_BYTES: usize = 2_600_000;
const MAX_TEXT_FILE_BYTES: u64 = 2_000_000;
const DEFAULT_READ_MAX_CHARS: usize = 12_000;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(target_os = "windows")]
fn run_hidden_powershell(script: &str) -> AtlasResult<std::process::Output> {
    use std::os::windows::process::CommandExt;
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| AtlasError::Messaggio(format!("Errore avvio PowerShell: {e}")))
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
fn run_hidden_powershell(_script: &str) -> AtlasResult<std::process::Output> {
    Err(AtlasError::Messaggio(
        "PowerShell è disponibile solo su Windows.".to_string(),
    ))
}

fn is_sensitive_filename(name: &str) -> bool {
    let low = name.trim().to_lowercase();
    if low.is_empty() {
        return true;
    }
    matches!(
        low.as_str(),
        ".env"
            | "vault.enc"
            | "atlas.db"
            | "atlas.db-wal"
            | "atlas.db-shm"
            | ".atlas_device.key"
            | "id_rsa"
            | "id_ed25519"
            | "id_ecdsa"
            | "id_dsa"
            | "keystore.properties"
            | "credentials.json"
            | ".npmrc"
            | ".pypirc"
            | ".netrc"
            | "cookies.sqlite"
            | "login data"
    ) || low.ends_with(".jks")
        || low.ends_with(".keystore")
        || low.ends_with(".pfx")
        || low.ends_with(".p12")
        || low.starts_with(".env.")
        || (low.starts_with("service-account") && low.ends_with(".json"))
}

fn is_sensitive_path(path: &Path) -> bool {
    for comp in path.components() {
        let s = comp.as_os_str().to_string_lossy();
        if s.eq_ignore_ascii_case(".ssh")
            || s.eq_ignore_ascii_case(".gnupg")
            || s.eq_ignore_ascii_case(".aws")
            || s.eq_ignore_ascii_case(".kube")
        {
            return true;
        }
    }
    path.file_name()
        .map(|n| is_sensitive_filename(&n.to_string_lossy()))
        .unwrap_or(true)
}

fn is_readable_text_extension(ext: &str) -> bool {
    matches!(
        ext.trim().to_lowercase().as_str(),
        "txt"
            | "md"
            | "markdown"
            | "json"
            | "csv"
            | "tsv"
            | "log"
            | "xml"
            | "yaml"
            | "yml"
            | "ini"
            | "toml"
            | "cfg"
            | "conf"
            | "html"
            | "htm"
            | "css"
            | "js"
            | "mjs"
            | "ts"
            | "tsx"
            | "jsx"
            | "py"
            | "rs"
            | "java"
            | "kt"
            | "kts"
            | "sql"
            | "sh"
            | "bat"
            | "ps1"
            | "c"
            | "cpp"
            | "h"
            | "hpp"
            | "go"
    )
}

fn should_skip_scan_dir(name: &str) -> bool {
    let low = name.trim().to_lowercase();
    low.starts_with('.')
        || matches!(
            low.as_str(),
            "node_modules" | "target" | "dist" | "dists" | "build" | "venv" | ".git" | "__pycache__"
        )
}

fn default_user_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

/** Restituisce le cartelle utente predefinite esistenti sul sistema (`Desktop`, `Documents`, `Downloads`). */
pub fn default_allowed_dirs() -> Vec<String> {
    let Some(home) = default_user_home() else {
        return Vec::new();
    };
    let candidates = ["Desktop", "Documents", "Documenti", "Downloads", "Scaricati"];
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for sub in candidates {
        let p = home.join(sub);
        if p.is_dir() {
            if let Ok(canon) = fs::canonicalize(&p) {
                let s = strip_win_extended_prefix(&canon.to_string_lossy());
                if seen.insert(s.to_lowercase()) {
                    out.push(s);
                }
            }
        }
    }
    if out.is_empty() {
        if let Ok(canon) = fs::canonicalize(&home) {
            out.push(strip_win_extended_prefix(&canon.to_string_lossy()));
        }
    }
    out
}

fn strip_win_extended_prefix(raw: &str) -> String {
    if cfg!(target_os = "windows") {
        if let Some(rest) = raw.strip_prefix("\\\\?\\") {
            return rest.to_string();
        }
    }
    raw.to_string()
}

fn sanitize_dirs_list(dirs: &[String]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for raw in dirs {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = PathBuf::from(trimmed);
        if !p.is_dir() {
            continue;
        }
        if let Ok(canon) = fs::canonicalize(&p) {
            let clean = strip_win_extended_prefix(&canon.to_string_lossy());
            if seen.insert(clean.to_lowercase()) {
                out.push(clean);
            }
        }
    }
    out
}

/** Verifica tramite `canonicalize` che `target` risieda dentro una delle cartelle autorizzate e non sia sensibile. */
pub fn validate_path_in_allowed_dirs(target: &Path, allowed_dirs: &[String]) -> AtlasResult<PathBuf> {
    if allowed_dirs.is_empty() {
        return Err(AtlasError::Messaggio(
            "Nessuna cartella locale autorizzata configurata.".to_string(),
        ));
    }
    let canon_target = fs::canonicalize(target).map_err(|_| {
        AtlasError::Messaggio(format!("Percorso non trovato o inaccessibile: {}", target.display()))
    })?;
    if is_sensitive_path(&canon_target) {
        return Err(AtlasError::Messaggio(
            "Accesso negato: questo file è protetto per sicurezza.".to_string(),
        ));
    }
    for dir_str in allowed_dirs {
        if let Ok(canon_dir) = fs::canonicalize(dir_str) {
            if canon_target.starts_with(&canon_dir) {
                return Ok(canon_target);
            }
        }
    }
    Err(AtlasError::Messaggio(format!(
        "Accesso negato: '{}' non si trova nelle cartelle locali autorizzate.",
        target.display()
    )))
}

fn data_dir_from_store(store: &MemoriaStore) -> PathBuf {
    store
        .file_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

// ============================================================================
// 2. Servizio DeviceControlService
// ============================================================================

#[derive(Clone, Default)]
pub struct DeviceControlService;

impl DeviceControlService {
    pub fn new() -> Self {
        Self
    }

    /** Restituisce le capacità hardware/OS disponibili sull'ambiente corrente. */
    pub fn capabilities(&self) -> DeviceControlCapabilities {
        let is_desktop = cfg!(any(target_os = "windows", target_os = "linux", target_os = "macos"));
        DeviceControlCapabilities {
            media: is_desktop,
            brightness: is_desktop,
            power: is_desktop,
            screenshot: is_desktop,
            files: true,
        }
    }

    /** Legge la whitelist di cartelle locali autorizzate, inizializzando i default al primo accesso. */
    pub fn get_allowed_dirs(&self, store: &MemoriaStore) -> Vec<String> {
        if let Some(raw) = store.get_meta_value(META_ALLOWED_FILE_DIRS) {
            if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
                let clean = sanitize_dirs_list(&list);
                if !clean.is_empty() {
                    return clean;
                }
                if list.is_empty() {
                    return Vec::new();
                }
            }
        }
        default_allowed_dirs()
    }

    /** Aggiorna e persiste la whitelist delle cartelle locali autorizzate. */
    pub fn set_allowed_dirs(&self, store: &MemoriaStore, dirs: &[String]) -> AtlasResult<Vec<String>> {
        let clean = sanitize_dirs_list(dirs);
        let json = serde_json::to_string(&clean)?;
        store.set_meta_value(META_ALLOWED_FILE_DIRS, &json)?;
        Ok(clean)
    }

    /** Restituisce stato completo controlli dispositivo (capacità, luminosità, cartelle autorizzate). */
    pub fn get_state(&self, store: &MemoriaStore) -> DeviceControlState {
        let screenshots_dir = data_dir_from_store(store).join("screenshots");
        DeviceControlState {
            capabilities: self.capabilities(),
            brightness_percent: self.get_brightness_percent(),
            allowed_dirs: self.get_allowed_dirs(store),
            screenshots_dir: strip_win_extended_prefix(&screenshots_dir.to_string_lossy()),
            platform: std::env::consts::OS.to_string(),
        }
    }

    /** Legge il livello attuale di luminosità dello schermo se supportato dal display/OS. */
    pub fn get_brightness_percent(&self) -> Option<u8> {
        #[cfg(target_os = "windows")]
        {
            let script = "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty CurrentBrightness)";
            let out = run_hidden_powershell(script).ok()?;
            if !out.status.success() {
                return None;
            }
            let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
            text.parse::<u8>().ok().map(|v| v.clamp(0, 100))
        }
        #[cfg(target_os = "linux")]
        {
            let out = Command::new("brightnessctl").args(["-m"]).output().ok()?;
            if !out.status.success() {
                return None;
            }
            let line = String::from_utf8_lossy(&out.stdout);
            for field in line.split(',') {
                if let Some(num) = field.trim().strip_suffix('%') {
                    if let Ok(v) = num.parse::<u8>() {
                        return Some(v.clamp(0, 100));
                    }
                }
            }
            None
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            None
        }
    }

    /** Imposta la luminosità dello schermo tra 10% e 100%. */
    pub fn set_brightness(&self, percent: u8) -> AtlasResult<DeviceControlResult> {
        #[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(unused_variables))]
        let level = percent.clamp(10, 100);
        #[cfg(target_os = "windows")]
        {
            let script = format!(
                "$m = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue | Select-Object -First 1; \
                 if ($null -eq $m) {{ exit 2 }}; \
                 $m.WmiSetBrightness(1, {level}) | Out-Null"
            );
            let out = run_hidden_powershell(&script)?;
            if !out.status.success() {
                return Ok(DeviceControlResult {
                    ok: false,
                    action: "brightness".to_string(),
                    message: "Luminosità OS non regolabile su questo monitor (WMI/DDC non esposto, comune sui monitor esterni desktop).".to_string(),
                    brightness_percent: self.get_brightness_percent(),
                });
            }
            Ok(DeviceControlResult {
                ok: true,
                action: "brightness".to_string(),
                message: format!("Luminosità schermo impostata al {level}%."),
                brightness_percent: Some(level),
            })
        }
        #[cfg(target_os = "linux")]
        {
            let out = Command::new("brightnessctl")
                .args(["set", &format!("{level}%")])
                .output()
                .map_err(|e| AtlasError::Messaggio(format!("brightnessctl non disponibile: {e}")))?;
            if !out.status.success() {
                return Err(AtlasError::Messaggio(
                    "Impossibile regolare la luminosità tramite brightnessctl.".to_string(),
                ));
            }
            Ok(DeviceControlResult {
                ok: true,
                action: "brightness".to_string(),
                message: format!("Luminosità schermo impostata al {level}%."),
                brightness_percent: Some(level),
            })
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            Ok(DeviceControlResult {
                ok: false,
                action: "brightness".to_string(),
                message: "Regolazione luminosità disponibile solo su PC Desktop supportati.".to_string(),
                brightness_percent: None,
            })
        }
    }

    /** Esegue un comando multimediale o volume (`volume_up`, `volume_down`, `volume_mute`, `volume_set`, `play_pause`, `next_track`, `prev_track`, `stop`). */
    pub fn execute_media_control(
        &self,
        action: &str,
        value: Option<u8>,
    ) -> AtlasResult<DeviceControlResult> {
        let norm = action.trim().to_lowercase();
        #[cfg(target_os = "windows")]
        {
            let vk_header = "Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class AtlasMediaKey { [DllImport(\"user32.dll\")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo); public static void Tap(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); keybd_event(vk, 0, 2, UIntPtr.Zero); } }'; ";
            let (script, msg) = match norm.as_str() {
                "volume_up" => {
                    let steps = value.unwrap_or(4).clamp(1, 50) / 2;
                    let taps = steps.max(1);
                    (
                        format!("{vk_header} for ($i=0; $i -lt {taps}; $i++) {{ [AtlasMediaKey]::Tap(0xAF) }}"),
                        "Volume aumentato.".to_string(),
                    )
                }
                "volume_down" => {
                    let steps = value.unwrap_or(4).clamp(1, 50) / 2;
                    let taps = steps.max(1);
                    (
                        format!("{vk_header} for ($i=0; $i -lt {taps}; $i++) {{ [AtlasMediaKey]::Tap(0xAE) }}"),
                        "Volume ridotto.".to_string(),
                    )
                }
                "volume_mute" => (
                    format!("{vk_header} [AtlasMediaKey]::Tap(0xAD)"),
                    "Audio silenziato / ripristinato.".to_string(),
                ),
                "volume_set" => {
                    let target = value.unwrap_or(40).min(100);
                    let up_taps = target / 2;
                    (
                        format!("{vk_header} for ($i=0; $i -lt 52; $i++) {{ [AtlasMediaKey]::Tap(0xAE) }}; for ($j=0; $j -lt {up_taps}; $j++) {{ [AtlasMediaKey]::Tap(0xAF) }}"),
                        format!("Volume impostato a circa {target}%."),
                    )
                }
                "play_pause" => (
                    format!("{vk_header} [AtlasMediaKey]::Tap(0xB3)"),
                    "Comando Play / Pausa inviato.".to_string(),
                ),
                "next_track" => (
                    format!("{vk_header} [AtlasMediaKey]::Tap(0xB0)"),
                    "Passato alla traccia successiva.".to_string(),
                ),
                "prev_track" => (
                    format!("{vk_header} [AtlasMediaKey]::Tap(0xB1)"),
                    "Tornato alla traccia precedente.".to_string(),
                ),
                "stop" => (
                    format!("{vk_header} [AtlasMediaKey]::Tap(0xB2)"),
                    "Riproduzione multimediale arrestata.".to_string(),
                ),
                _ => {
                    return Err(AtlasError::Messaggio(format!(
                        "Azione multimediale non riconosciuta: {action}"
                    )));
                }
            };
            let out = run_hidden_powershell(&script)?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(AtlasError::Messaggio(format!(
                    "Errore invio comando multimediale Windows: {err}"
                )));
            }
            Ok(DeviceControlResult {
                ok: true,
                action: norm,
                message: msg,
                brightness_percent: None,
            })
        }
        #[cfg(target_os = "linux")]
        {
            let (cmd, args, msg): (&str, Vec<String>, String) = match norm.as_str() {
                "volume_up" => (
                    "pactl",
                    vec!["set-sink-volume".into(), "@DEFAULT_SINK@".into(), "+5%".into()],
                    "Volume aumentato.".into(),
                ),
                "volume_down" => (
                    "pactl",
                    vec!["set-sink-volume".into(), "@DEFAULT_SINK@".into(), "-5%".into()],
                    "Volume ridotto.".into(),
                ),
                "volume_mute" => (
                    "pactl",
                    vec!["set-sink-mute".into(), "@DEFAULT_SINK@".into(), "toggle".into()],
                    "Audio silenziato / ripristinato.".into(),
                ),
                "volume_set" => {
                    let target = value.unwrap_or(40).min(100);
                    (
                        "pactl",
                        vec!["set-sink-volume".into(), "@DEFAULT_SINK@".into(), format!("{target}%")],
                        format!("Volume impostato al {target}%."),
                    )
                }
                "play_pause" => ("playerctl", vec!["play-pause".into()], "Play / Pausa inviato.".into()),
                "next_track" => ("playerctl", vec!["next".into()], "Traccia successiva.".into()),
                "prev_track" => ("playerctl", vec!["previous".into()], "Traccia precedente.".into()),
                "stop" => ("playerctl", vec!["stop".into()], "Riproduzione arrestata.".into()),
                _ => {
                    return Err(AtlasError::Messaggio(format!(
                        "Azione multimediale non riconosciuta: {action}"
                    )));
                }
            };
            let out = Command::new(cmd)
                .args(&args)
                .output()
                .map_err(|e| AtlasError::Messaggio(format!("Comando {cmd} non disponibile: {e}")))?;
            if !out.status.success() {
                return Err(AtlasError::Messaggio(format!("Comando {cmd} non riuscito.")));
            }
            Ok(DeviceControlResult {
                ok: true,
                action: norm,
                message: msg,
                brightness_percent: None,
            })
        }
        #[cfg(target_os = "macos")]
        {
            let (script, msg) = match norm.as_str() {
                "volume_up" => (
                    "set volume output volume ((output volume of (get volume settings)) + 6)",
                    "Volume aumentato.".to_string(),
                ),
                "volume_down" => (
                    "set volume output volume ((output volume of (get volume settings)) - 6)",
                    "Volume ridotto.".to_string(),
                ),
                "volume_mute" => (
                    "set volume output muted (not (output muted of (get volume settings)))",
                    "Audio silenziato / ripristinato.".to_string(),
                ),
                "volume_set" => {
                    let target = value.unwrap_or(40).min(100);
                    (
                        &*Box::leak(format!("set volume output volume {target}").into_boxed_str()),
                        format!("Volume impostato al {target}%."),
                    )
                }
                _ => {
                    return Ok(DeviceControlResult {
                        ok: false,
                        action: norm,
                        message: "Controllo traccia su macOS non disponibile senza permessi Accessibilità.".to_string(),
                        brightness_percent: None,
                    });
                }
            };
            let out = Command::new("osascript").args(["-e", script]).output()?;
            if !out.status.success() {
                return Err(AtlasError::Messaggio("Comando osascript fallito.".to_string()));
            }
            Ok(DeviceControlResult {
                ok: true,
                action: norm,
                message: msg,
                brightness_percent: None,
            })
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        {
            let _ = value;
            Ok(DeviceControlResult {
                ok: false,
                action: norm,
                message: "Il controllo multimediale OS è supportato su PC Desktop.".to_string(),
                brightness_percent: None,
            })
        }
    }

    /** Esegue blocco schermo (`lock`) o sospensione (`sleep`): usare sempre dopo conferma esplicita utente. */
    pub fn execute_power_action(&self, action: &str) -> AtlasResult<DeviceControlResult> {
        let norm = action.trim().to_lowercase();
        #[cfg(target_os = "windows")]
        {
            let (args, msg): (&[&str], &str) = match norm.as_str() {
                "lock" => (&["user32.dll,LockWorkStation"], "Schermo Windows bloccato."),
                "sleep" => (
                    &["powrprof.dll,SetSuspendState", "0,1,0"],
                    "Sospensione del PC avviata.",
                ),
                _ => {
                    return Err(AtlasError::Messaggio(format!(
                        "Azione alimentazione non supportata: {action}"
                    )));
                }
            };
            let status = Command::new("rundll32.exe")
                .args(args)
                .status()
                .map_err(|e| AtlasError::Messaggio(format!("Errore rundll32: {e}")))?;
            if !status.success() {
                return Err(AtlasError::Messaggio(
                    "Comando di alimentazione non riuscito.".to_string(),
                ));
            }
            Ok(DeviceControlResult {
                ok: true,
                action: norm,
                message: msg.to_string(),
                brightness_percent: None,
            })
        }
        #[cfg(target_os = "linux")]
        {
            let (cmd, arg, msg) = match norm.as_str() {
                "lock" => ("loginctl", "lock-session", "Sessione bloccata."),
                "sleep" => ("systemctl", "suspend", "Sospensione avviata."),
                _ => {
                    return Err(AtlasError::Messaggio(format!(
                        "Azione alimentazione non supportata: {action}"
                    )));
                }
            };
            Command::new(cmd)
                .arg(arg)
                .status()
                .map_err(|e| AtlasError::Messaggio(format!("Errore {cmd}: {e}")))?;
            Ok(DeviceControlResult {
                ok: true,
                action: norm,
                message: msg.to_string(),
                brightness_percent: None,
            })
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            Ok(DeviceControlResult {
                ok: false,
                action: norm,
                message: "Blocco e sospensione OS disponibili solo su Desktop.".to_string(),
                brightness_percent: None,
            })
        }
    }

    /** Cattura uno screenshot dello schermo principale, lo salva in `<data_dir>/screenshots` e restituisce metadati + base64. */
    pub fn capture_screenshot(
        &self,
        store: &MemoriaStore,
    ) -> AtlasResult<(ScreenshotResult, Option<String>)> {
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        {
            let _ = store;
            Err(AtlasError::Messaggio(
                "Cattura screenshot diretta supportata su PC Desktop.".to_string(),
            ))
        }

        #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
        {
        let shots_dir = data_dir_from_store(store).join("screenshots");
        fs::create_dir_all(&shots_dir)?;

        let filename = format!("atlas-shot-{}.png", Local::now().format("%Y%m%d-%H%M%S"));
        let target_path = shots_dir.join(&filename);
        let path_str = strip_win_extended_prefix(&target_path.to_string_lossy());

        #[cfg(target_os = "windows")]
        {
            let escaped = path_str.replace('\'', "''");
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
                 $b = [System.Windows.Forms.SystemInformation]::VirtualScreen; \
                 if ($b.Width -le 0 -or $b.Height -le 0) {{ $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds }}; \
                 $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height; \
                 $g = [System.Drawing.Graphics]::FromImage($bmp); \
                 $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $bmp.Size); \
                 $bmp.Save('{escaped}', [System.Drawing.Imaging.ImageFormat]::Png); \
                 $g.Dispose(); $bmp.Dispose()"
            );
            let out = run_hidden_powershell(&script)?;
            if !out.status.success() || !target_path.exists() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(AtlasError::Messaggio(format!(
                    "Cattura screenshot Windows fallita: {err}"
                )));
            }
        }
        #[cfg(target_os = "linux")]
        {
            let tools: [(&str, Vec<&str>); 4] = [
                ("grim", vec![&path_str]),
                ("gnome-screenshot", vec!["-f", &path_str]),
                ("scrot", vec![&path_str]),
                ("import", vec!["-window", "root", &path_str]),
            ];
            let mut ok = false;
            for (bin, args) in tools {
                if let Ok(st) = Command::new(bin).args(args).status() {
                    if st.success() && target_path.exists() {
                        ok = true;
                        break;
                    }
                }
            }
            if !ok {
                return Err(AtlasError::Messaggio(
                    "Nessun tool screenshot disponibile (grim, gnome-screenshot, scrot, imagemagick).".to_string(),
                ));
            }
        }
        #[cfg(target_os = "macos")]
        {
            let st = Command::new("screencapture")
                .args(["-x", &path_str])
                .status()
                .map_err(|e| AtlasError::Messaggio(format!("Errore screencapture: {e}")))?;
            if !st.success() || !target_path.exists() {
                return Err(AtlasError::Messaggio("Cattura screenshot macOS fallita.".to_string()));
            }
        }

        // Mantiene al massimo MAX_SCREENSHOTS_KEPT file recenti
        if let Ok(entries) = fs::read_dir(&shots_dir) {
            let mut pngs: Vec<(String, PathBuf)> = entries
                .flatten()
                .filter_map(|e| {
                    let p = e.path();
                    let name = p.file_name()?.to_string_lossy().to_string();
                    if name.ends_with(".png") {
                        Some((name, p))
                    } else {
                        None
                    }
                })
                .collect();
            pngs.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, old_p) in pngs.into_iter().skip(MAX_SCREENSHOTS_KEPT) {
                let _ = fs::remove_file(old_p);
            }
        }

        let bytes = fs::read(&target_path)?;
        let size_kb = ((bytes.len() as f64 / 1024.0) * 10.0).round() / 10.0;
        let b64_opt = if bytes.len() <= MAX_PREVIEW_BYTES {
            Some(BASE64_STD.encode(&bytes))
        } else {
            None
        };
        let data_url_preview = b64_opt
            .as_ref()
            .map(|b64| format!("data:image/png;base64,{b64}"));

        Ok((
            ScreenshotResult {
                ok: true,
                path: path_str,
                filename,
                size_kb,
                data_url_preview,
                analysis: None,
                message: format!("Screenshot salvato ({size_kb:.1} KB)."),
            },
            b64_opt,
        ))
        }
    }

    /** Cerca file nelle sole cartelle locali autorizzate (profondità max 4). */
    pub fn search_local_files(
        &self,
        store: &MemoriaStore,
        query: &str,
        max_results: usize,
    ) -> LocalFileSearchResult {
        let allowed_dirs = self.get_allowed_dirs(store);
        let q_lower = query.trim().to_lowercase();
        let limit = max_results.clamp(1, 100);
        let mut collected: Vec<LocalFileEntry> = Vec::new();

        for dir in &allowed_dirs {
            let dir_path = PathBuf::from(dir);
            if !dir_path.is_dir() {
                continue;
            }
            collect_files_recursive(&dir_path, dir, 0, &q_lower, limit, &mut collected);
            if collected.len() >= limit {
                break;
            }
        }

        collected.sort_by(|a, b| b.modified_at.cmp(&a.modified_at).then_with(|| a.name.cmp(&b.name)));
        collected.truncate(limit);
        let total = collected.len();
        LocalFileSearchResult {
            query: query.trim().to_string(),
            total,
            files: collected,
            allowed_dirs,
        }
    }

    /** Legge in modo sicuro un file di testo contenuto in una cartella autorizzata. */
    pub fn read_local_file(
        &self,
        store: &MemoriaStore,
        raw_path: &str,
        max_chars: Option<usize>,
    ) -> AtlasResult<LocalFileReadResult> {
        let allowed = self.get_allowed_dirs(store);
        let canon = validate_path_in_allowed_dirs(Path::new(raw_path.trim()), &allowed)?;
        if !canon.is_file() {
            return Err(AtlasError::Messaggio(
                "Il percorso selezionato non è un file regolare.".to_string(),
            ));
        }

        let meta = fs::metadata(&canon)?;
        let size_bytes = meta.len();
        if size_bytes > MAX_TEXT_FILE_BYTES {
            return Err(AtlasError::Messaggio(
                "File troppo grande per la lettura rapida (limite 2 MB).".to_string(),
            ));
        }

        let name = canon
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = canon
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let bytes = fs::read(&canon)?;
        if !is_readable_text_extension(&ext) && bytes.iter().take(512).any(|&b| b == 0) {
            return Err(AtlasError::Messaggio(format!(
                "Formato binario non leggibile direttamente come testo ({name})."
            )));
        }

        let limit = max_chars.unwrap_or(DEFAULT_READ_MAX_CHARS).clamp(500, 40_000);
        let text_full = String::from_utf8_lossy(&bytes);
        let char_count = text_full.chars().count();
        let truncated = char_count > limit;
        let content: String = if truncated {
            text_full.chars().take(limit).collect()
        } else {
            text_full.into_owned()
        };

        Ok(LocalFileReadResult {
            ok: true,
            path: strip_win_extended_prefix(&canon.to_string_lossy()),
            name,
            size_bytes,
            truncated,
            content,
            message: if truncated {
                format!("Letti i primi {limit} caratteri.")
            } else {
                "File letto completamente.".to_string()
            },
        })
    }

    /** Esegue un'azione sensibile locale (`system_*` o `file_*`) solo dopo conferma utente. */
    pub fn execute_confirmed_action(
        &self,
        store: &MemoriaStore,
        action: &PendingAction,
    ) -> AtlasResult<WorkspaceActionResult> {
        match action.kind.as_str() {
            "system_lock" => {
                let res = self.execute_power_action("lock")?;
                Ok(WorkspaceActionResult {
                    ok: res.ok,
                    kind: action.kind.clone(),
                    message: res.message,
                    item_id: None,
                    html_link: None,
                })
            }
            "system_sleep" => {
                let res = self.execute_power_action("sleep")?;
                Ok(WorkspaceActionResult {
                    ok: res.ok,
                    kind: action.kind.clone(),
                    message: res.message,
                    item_id: None,
                    html_link: None,
                })
            }
            "file_rename" => {
                let src_raw = action
                    .payload
                    .get("path")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let new_name = action
                    .payload
                    .get("new_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if src_raw.is_empty()
                    || new_name.is_empty()
                    || new_name.contains('/')
                    || new_name.contains('\\')
                    || new_name.contains("..")
                    || is_sensitive_filename(new_name)
                {
                    return Err(AtlasError::Messaggio(
                        "Nome file di destinazione non valido per la rinomina.".to_string(),
                    ));
                }
                let allowed = self.get_allowed_dirs(store);
                let canon_src = validate_path_in_allowed_dirs(Path::new(src_raw), &allowed)?;
                let parent = canon_src.parent().ok_or_else(|| {
                    AtlasError::Messaggio("Cartella padre non valida.".to_string())
                })?;
                let dest = parent.join(new_name);
                if dest.exists() {
                    return Err(AtlasError::Messaggio(format!(
                        "Esiste già un file chiamato '{new_name}'."
                    )));
                }
                fs::rename(&canon_src, &dest)?;
                Ok(WorkspaceActionResult {
                    ok: true,
                    kind: action.kind.clone(),
                    message: format!("File rinominato in '{new_name}'."),
                    item_id: Some(strip_win_extended_prefix(&dest.to_string_lossy())),
                    html_link: None,
                })
            }
            "file_move" => {
                let src_raw = action
                    .payload
                    .get("path")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let dest_dir_raw = action
                    .payload
                    .get("destination_dir")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if src_raw.is_empty() || dest_dir_raw.is_empty() {
                    return Err(AtlasError::Messaggio(
                        "Specifica sia il file sorgente sia la cartella autorizzata di destinazione.".to_string(),
                    ));
                }
                let allowed = self.get_allowed_dirs(store);
                let canon_src = validate_path_in_allowed_dirs(Path::new(src_raw), &allowed)?;
                let canon_dest_dir =
                    validate_path_in_allowed_dirs(Path::new(dest_dir_raw), &allowed)?;
                if !canon_dest_dir.is_dir() {
                    return Err(AtlasError::Messaggio(
                        "La destinazione indicata non è una cartella.".to_string(),
                    ));
                }
                let fname = canon_src.file_name().ok_or_else(|| {
                    AtlasError::Messaggio("Nome file sorgente non valido.".to_string())
                })?;
                let dest = canon_dest_dir.join(fname);
                if dest.exists() {
                    return Err(AtlasError::Messaggio(
                        "Nella cartella di destinazione esiste già un file con lo stesso nome.".to_string(),
                    ));
                }
                fs::rename(&canon_src, &dest)?;
                Ok(WorkspaceActionResult {
                    ok: true,
                    kind: action.kind.clone(),
                    message: format!(
                        "File spostato in '{}'.",
                        strip_win_extended_prefix(&dest.to_string_lossy())
                    ),
                    item_id: Some(strip_win_extended_prefix(&dest.to_string_lossy())),
                    html_link: None,
                })
            }
            _ => Err(AtlasError::Messaggio(format!(
                "Azione dispositivo non supportata: {}",
                action.kind
            ))),
        }
    }
}

fn collect_files_recursive(
    dir: &Path,
    parent_label: &str,
    depth: usize,
    q_lower: &str,
    limit: usize,
    out: &mut Vec<LocalFileEntry>,
) {
    if depth > 4 || out.len() >= limit {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= limit {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if !should_skip_scan_dir(&name) {
                collect_files_recursive(&path, parent_label, depth + 1, q_lower, limit, out);
            }
            continue;
        }
        if !path.is_file() || is_sensitive_filename(&name) {
            continue;
        }
        if !q_lower.is_empty() && !name.to_lowercase().contains(q_lower) {
            continue;
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let modified_at = meta
            .modified()
            .ok()
            .map(|st| {
                let dt: DateTime<Local> = st.into();
                dt.format("%Y-%m-%d %H:%M").to_string()
            })
            .unwrap_or_default();

        out.push(LocalFileEntry {
            path: strip_win_extended_prefix(&path.to_string_lossy()),
            name,
            ext: ext.clone(),
            size_bytes: meta.len(),
            modified_at,
            parent_dir: parent_label.to_string(),
            readable_text: is_readable_text_extension(&ext),
        });
    }
}

/** Costruisce una `PendingAction` con conferma utente per blocco/sospensione o rinomina/spostamento file. */
pub fn parse_pending_device_action(tipo: &str, arg: &str) -> Option<PendingAction> {
    let norm = tipo.trim().to_uppercase();
    let id = Uuid::new_v4().to_string();
    match norm.as_str() {
        "SISTEMA_BLOCCA" => Some(PendingAction {
            id,
            kind: "system_lock".to_string(),
            title: "Conferma blocco schermo".to_string(),
            summary: "Bloccare la sessione corrente del computer.".to_string(),
            payload: json!({ "action": "lock" }),
        }),
        "SISTEMA_SOSPENDI" => Some(PendingAction {
            id,
            kind: "system_sleep".to_string(),
            title: "Conferma sospensione PC".to_string(),
            summary: "Mettere il computer in stato di sospensione.".to_string(),
            payload: json!({ "action": "sleep" }),
        }),
        "FILE_RINOMINA" => {
            let v: Value = serde_json::from_str(arg.trim()).ok()?;
            let path = v.get("path").and_then(|x| x.as_str())?.trim();
            let new_name = v.get("new_name").and_then(|x| x.as_str())?.trim();
            if path.is_empty() || new_name.is_empty() {
                return None;
            }
            Some(PendingAction {
                id,
                kind: "file_rename".to_string(),
                title: "Conferma rinomina file locale".to_string(),
                summary: format!("Rinominare '{}' in '{new_name}'.", path),
                payload: json!({ "path": path, "new_name": new_name }),
            })
        }
        "FILE_SPOSTA" => {
            let v: Value = serde_json::from_str(arg.trim()).ok()?;
            let path = v.get("path").and_then(|x| x.as_str())?.trim();
            let destination_dir = v.get("destination_dir").and_then(|x| x.as_str())?.trim();
            if path.is_empty() || destination_dir.is_empty() {
                return None;
            }
            Some(PendingAction {
                id,
                kind: "file_move".to_string(),
                title: "Conferma spostamento file locale".to_string(),
                summary: format!("Spostare '{}' in '{}'.", path, destination_dir),
                payload: json!({ "path": path, "destination_dir": destination_dir }),
            })
        }
        _ => None,
    }
}

// ============================================================================
// 3. Test Unitari Offline
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dev_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("atlas-f7-test-{}", Uuid::new_v4()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn test_allowed_dirs_whitelist_and_traversal_block() {
        let root = temp_dev_dir();
        let allowed_sub = root.join("docs");
        let outside_sub = root.join("segreti");
        fs::create_dir_all(&allowed_sub).unwrap();
        fs::create_dir_all(&outside_sub).unwrap();

        let ok_file = allowed_sub.join("note.txt");
        let outside_file = outside_sub.join("privato.txt");
        let sensitive_file = allowed_sub.join("vault.enc");
        fs::write(&ok_file, "contenuto test").unwrap();
        fs::write(&outside_file, "fuori whitelist").unwrap();
        fs::write(&sensitive_file, "segreto").unwrap();

        let store = MemoriaStore::new(root.join("atlas_store"));
        let svc = DeviceControlService::new();
        let saved = svc
            .set_allowed_dirs(&store, &[allowed_sub.to_string_lossy().to_string()])
            .expect("salva whitelist");
        assert_eq!(saved.len(), 1);

        assert!(validate_path_in_allowed_dirs(&ok_file, &saved).is_ok());
        assert!(validate_path_in_allowed_dirs(&outside_file, &saved).is_err());
        assert!(validate_path_in_allowed_dirs(&sensitive_file, &saved).is_err());

        let traversal = allowed_sub.join("..").join("segreti").join("privato.txt");
        assert!(validate_path_in_allowed_dirs(&traversal, &saved).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_local_file_search_read_and_confirmed_rename_move() {
        let root = temp_dev_dir();
        let dir_a = root.join("cartella_a");
        let dir_b = root.join("cartella_b");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();

        let doc_path = dir_a.join("rapporto_trimestrale.md");
        fs::write(&doc_path, "# Report\nVendite in aumento del 12%.").unwrap();
        fs::write(dir_a.join(".env"), "SECRET=123").unwrap();

        let store = MemoriaStore::new(root.join("store"));
        let svc = DeviceControlService::new();
        svc.set_allowed_dirs(
            &store,
            &[
                dir_a.to_string_lossy().to_string(),
                dir_b.to_string_lossy().to_string(),
            ],
        )
        .unwrap();

        let found = svc.search_local_files(&store, "rapporto", 10);
        assert_eq!(found.total, 1);
        assert_eq!(found.files[0].name, "rapporto_trimestrale.md");
        assert!(found.files[0].readable_text);

        // Il file `.env` e file credenziali sensibili non devono comparire nella ricerca né essere leggibili
        fs::write(dir_a.join("credentials.json"), "{\"key\":\"secret\"}").unwrap();
        let env_found = svc.search_local_files(&store, ".env", 10);
        assert_eq!(env_found.total, 0);
        let cred_found = svc.search_local_files(&store, "credentials", 10);
        assert_eq!(cred_found.total, 0);
        assert!(is_sensitive_filename("service-account-prod.json"));
        assert!(is_sensitive_filename("id_ecdsa"));

        let read = svc
            .read_local_file(&store, &found.files[0].path, Some(1000))
            .expect("lettura file");
        assert!(read.content.contains("Vendite in aumento"));
        assert!(!read.truncated);

        // Rinomina tramite azione confermata
        let rename_action = parse_pending_device_action(
            "FILE_RINOMINA",
            &json!({ "path": found.files[0].path, "new_name": "report_finale.md" }).to_string(),
        )
        .expect("parse rinomina");
        let renamed = svc
            .execute_confirmed_action(&store, &rename_action)
            .expect("esegui rinomina");
        assert!(renamed.ok);
        let renamed_path = renamed.item_id.unwrap();
        assert!(Path::new(&renamed_path).exists());

        // Spostamento tramite azione confermata verso dir_b
        let move_action = parse_pending_device_action(
            "FILE_SPOSTA",
            &json!({
                "path": renamed_path,
                "destination_dir": dir_b.to_string_lossy().to_string()
            })
            .to_string(),
        )
        .expect("parse spostamento");
        let moved = svc
            .execute_confirmed_action(&store, &move_action)
            .expect("esegui spostamento");
        assert!(moved.ok);
        assert!(dir_b.join("report_finale.md").exists());

        let _ = fs::remove_dir_all(&root);
    }
}
