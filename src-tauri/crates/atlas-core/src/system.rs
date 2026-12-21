//! ATLAS Core - Telemetria Hardware, Profilo Dispositivo & Catalogo App
//!
//! Rileva utilizzo CPU, RAM, spazio disco e uptime tramite `sysinfo`, costruisce
//! il profilo hardware/OS consapevole del tipo di dispositivo (PC, Smartphone,
//! Tablet, Smart TV, Fire TV, Automobile) e indicizza/avvia applicazioni locali.

use crate::types::{DeviceContextOverride, DeviceProfile, InstalledApp, LaunchAppResponse, SystemStats};
use std::collections::HashSet;
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
use std::fs;
#[cfg(any(target_os = "windows", target_os = "linux"))]
use std::path::Path;
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
use std::path::PathBuf;
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::{Disks, System};

// ============================================================================
// 1. Costanti & Helper Formattazione / Alias App
// ============================================================================

const APPS_CACHE_TTL: Duration = Duration::from_secs(300);
const MAX_INDEXED_APPS: usize = 250;

fn round1(val: f64) -> f64 {
    (val * 10.0).round() / 10.0
}

fn default_device_kind() -> &'static str {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        "smartphone"
    } else {
        "desktop"
    }
}

fn label_for_device_kind(kind: &str) -> &'static str {
    match kind {
        "desktop" => "PC Desktop",
        "smartphone" => "Smartphone",
        "tablet" => "Tablet",
        "fire_tv" => "Amazon Fire TV",
        "smart_tv" => "Smart TV",
        "car" => "Automobile (Android Auto)",
        _ => "Dispositivo ATLAS",
    }
}

fn default_runtime_name() -> &'static str {
    if cfg!(target_os = "android") {
        "tauri-android"
    } else if cfg!(target_os = "ios") {
        "tauri-ios"
    } else {
        "tauri-desktop"
    }
}

fn non_empty_opt(v: Option<&str>) -> Option<String> {
    v.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn normalize_text(input: &str) -> String {
    input
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c.is_whitespace() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn expand_app_aliases(norm_query: &str) -> Vec<&'static str> {
    match norm_query {
        "calcolatrice" | "calc" => vec!["calcolatrice", "calc", "calculator"],
        "blocco note" | "blocconote" | "notepad" | "note" => vec!["blocco note", "notepad"],
        "esplora file" | "file" | "files" | "explorer" => vec!["esplora file", "explorer", "files"],
        "paint" | "disegno" => vec!["paint", "mspaint"],
        "impostazioni" | "settings" => vec!["impostazioni", "settings"],
        "terminale" | "terminal" | "console" | "shell" => vec!["terminale", "terminal", "cmd"],
        "prompt" | "prompt dei comandi" | "cmd" => vec!["prompt dei comandi", "cmd"],
        "gestione attivita" | "task manager" | "taskmgr" => vec!["gestione attività", "task manager", "taskmgr"],
        "browser" | "chrome" | "google chrome" => vec!["google chrome", "chrome", "microsoft edge", "edge", "firefox"],
        "edge" | "microsoft edge" => vec!["microsoft edge", "edge"],
        "firefox" => vec!["firefox", "mozilla firefox"],
        _ => Vec::new(),
    }
}

// ============================================================================
// 2. Scansione Applicazioni multipiattaforma
// ============================================================================

#[cfg(target_os = "windows")]
fn is_noise_shortcut(name: &str) -> bool {
    let low = name.to_lowercase();
    low.contains("uninstall")
        || low.contains("disinstalla")
        || low.contains("readme")
        || low.contains("manual")
        || low.contains("documentation")
        || low.contains("guida")
        || low.starts_with("help ")
}

#[cfg(target_os = "windows")]
fn collect_lnk_recursive(dir: &Path, depth: usize, out: &mut Vec<(String, String)>) {
    if depth > 4 || !dir.exists() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lnk_recursive(&path, depth + 1, out);
            continue;
        }
        let is_lnk = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
        if !is_lnk {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let clean = stem.trim();
        if clean.is_empty() || is_noise_shortcut(clean) {
            continue;
        }
        out.push((clean.to_string(), path.to_string_lossy().to_string()));
    }
}

#[cfg(target_os = "windows")]
fn scan_platform_apps() -> Vec<InstalledApp> {
    let mut apps = vec![
        InstalledApp {
            id: "notepad".into(),
            name: "Blocco note".into(),
            target: "notepad.exe".into(),
            category: "system".into(),
        },
        InstalledApp {
            id: "calc".into(),
            name: "Calcolatrice".into(),
            target: "calc.exe".into(),
            category: "system".into(),
        },
        InstalledApp {
            id: "explorer".into(),
            name: "Esplora file".into(),
            target: "explorer.exe".into(),
            category: "system".into(),
        },
        InstalledApp {
            id: "paint".into(),
            name: "Paint".into(),
            target: "mspaint.exe".into(),
            category: "system".into(),
        },
        InstalledApp {
            id: "settings".into(),
            name: "Impostazioni".into(),
            target: "ms-settings:".into(),
            category: "system".into(),
        },
        InstalledApp {
            id: "taskmgr".into(),
            name: "Gestione attività".into(),
            target: "taskmgr.exe".into(),
            category: "system".into(),
        },
        InstalledApp {
            id: "terminal".into(),
            name: "Terminale".into(),
            target: "wt.exe".into(),
            category: "system".into(),
        },
        InstalledApp {
            id: "cmd".into(),
            name: "Prompt dei comandi".into(),
            target: "cmd.exe".into(),
            category: "system".into(),
        },
        InstalledApp {
            id: "snippingtool".into(),
            name: "Strumento di cattura".into(),
            target: "snippingtool.exe".into(),
            category: "system".into(),
        },
    ];

    let mut seen: HashSet<String> = apps.iter().map(|a| a.name.to_lowercase()).collect();
    let mut raw_links: Vec<(String, String)> = Vec::new();
    if let Ok(prog_data) = std::env::var("ProgramData") {
        let p = PathBuf::from(prog_data).join("Microsoft/Windows/Start Menu/Programs");
        collect_lnk_recursive(&p, 0, &mut raw_links);
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let p = PathBuf::from(appdata).join("Microsoft/Windows/Start Menu/Programs");
        collect_lnk_recursive(&p, 0, &mut raw_links);
    }

    for (name, full_path) in raw_links {
        let key = name.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let slug: String = name
            .to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        apps.push(InstalledApp {
            id: slug.trim_matches('-').to_string(),
            name,
            target: full_path,
            category: "installed".into(),
        });
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.truncate(MAX_INDEXED_APPS);
    apps
}

#[cfg(target_os = "linux")]
fn parse_desktop_file(path: &Path, category: &str) -> Option<InstalledApp> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_desktop_entry = false;
    let mut name: Option<String> = None;
    let mut exec_cmd: Option<String> = None;
    let mut hidden = false;

    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        if let Some(v) = line.strip_prefix("NoDisplay=") {
            if v.trim().eq_ignore_ascii_case("true") {
                hidden = true;
            }
        } else if let Some(v) = line.strip_prefix("Hidden=") {
            if v.trim().eq_ignore_ascii_case("true") {
                hidden = true;
            }
        } else if let Some(v) = line.strip_prefix("Name=") {
            if name.is_none() {
                name = non_empty_opt(Some(v));
            }
        } else if let Some(v) = line.strip_prefix("Exec=") {
            if exec_cmd.is_none() {
                exec_cmd = non_empty_opt(Some(v));
            }
        }
    }

    if hidden {
        return None;
    }
    let name = name?;
    let exec_raw = exec_cmd?;
    let clean_target = exec_raw
        .split_whitespace()
        .filter(|tok| !tok.starts_with('%'))
        .collect::<Vec<_>>()
        .join(" ");
    if clean_target.is_empty() {
        return None;
    }
    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&name)
        .to_lowercase();
    Some(InstalledApp {
        id,
        name,
        target: clean_target,
        category: category.to_string(),
    })
}

#[cfg(target_os = "linux")]
fn scan_platform_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    let mut dirs: Vec<(PathBuf, &str)> = vec![(PathBuf::from("/usr/share/applications"), "system")];
    if let Ok(home) = std::env::var("HOME") {
        dirs.push((PathBuf::from(home).join(".local/share/applications"), "installed"));
    }

    for (dir, category) in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Some(app) = parse_desktop_file(&path, category) {
                if seen.insert(app.name.to_lowercase()) {
                    apps.push(app);
                }
            }
        }
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.truncate(MAX_INDEXED_APPS);
    apps
}

#[cfg(target_os = "macos")]
fn scan_platform_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    let dirs = [
        (PathBuf::from("/System/Applications"), "system"),
        (PathBuf::from("/Applications"), "installed"),
    ];
    for (dir, category) in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("app") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if seen.insert(stem.to_lowercase()) {
                apps.push(InstalledApp {
                    id: stem.to_lowercase(),
                    name: stem.to_string(),
                    target: path.to_string_lossy().to_string(),
                    category: category.to_string(),
                });
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.truncate(MAX_INDEXED_APPS);
    apps
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn scan_platform_apps() -> Vec<InstalledApp> {
    Vec::new()
}

// ============================================================================
// 3. Servizio Telemetria, Profilo Dispositivo & Launcher App
// ============================================================================

pub struct SistemaService {
    sys: Mutex<System>,
    disks: Mutex<Disks>,
    device_override: Mutex<Option<DeviceContextOverride>>,
    apps_cache: Mutex<Option<(Instant, Vec<InstalledApp>)>>,
    start_instant: Instant,
}

impl SistemaService {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_all();
        sys.refresh_memory();
        let disks = Disks::new_with_refreshed_list();
        Self {
            sys: Mutex::new(sys),
            disks: Mutex::new(disks),
            device_override: Mutex::new(None),
            apps_cache: Mutex::new(None),
            start_instant: Instant::now(),
        }
    }

    /** Restituisce lo stato attuale di CPU, memoria, disco principale e uptime. */
    pub fn ottieni_stato(&self) -> SystemStats {
        let (cpu, ram_used_bytes, ram_total_bytes) = {
            let mut sys = match self.sys.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            (
                f64::from(sys.global_cpu_usage()),
                sys.used_memory(),
                sys.total_memory(),
            )
        };

        let gb = 1024.0 * 1024.0 * 1024.0;
        let ram_percent = if ram_total_bytes > 0 {
            (ram_used_bytes as f64 / ram_total_bytes as f64) * 100.0
        } else {
            0.0
        };

        let (disk_used_gb, disk_total_gb, disk_percent) = {
            let mut disks = match self.disks.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            disks.refresh(false);
            let mut tot: u64 = 0;
            let mut avail: u64 = 0;
            if let Some(main_disk) = disks.list().iter().max_by_key(|d| d.total_space()) {
                tot = main_disk.total_space();
                avail = main_disk.available_space();
            }
            let used = tot.saturating_sub(avail);
            let pct = if tot > 0 {
                (used as f64 / tot as f64) * 100.0
            } else {
                0.0
            };
            (round1(used as f64 / gb), round1(tot as f64 / gb), round1(pct))
        };

        SystemStats {
            cpu: round1(cpu.clamp(0.0, 100.0)),
            ram_percent: round1(ram_percent.clamp(0.0, 100.0)),
            ram_used_gb: round1(ram_used_bytes as f64 / gb),
            ram_total_gb: round1(ram_total_bytes as f64 / gb),
            disk_percent,
            disk_used_gb,
            disk_total_gb,
            battery_percent: None,
            battery_plugged: None,
            uptime_seconds: self.start_instant.elapsed().as_secs(),
        }
    }

    /** Aggiorna i metadati del dispositivo forniti dal client nativo o WebView. */
    pub fn aggiorna_contesto_dispositivo(&self, ov: DeviceContextOverride) {
        let mut guard = match self.device_override.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let mut merged = guard.clone().unwrap_or_default();
        if let Some(v) = non_empty_opt(ov.device_kind.as_deref()) {
            merged.device_kind = Some(v);
        }
        if let Some(v) = non_empty_opt(ov.device_label.as_deref()) {
            merged.device_label = Some(v);
        }
        if let Some(v) = non_empty_opt(ov.os_name.as_deref()) {
            merged.os_name = Some(v);
        }
        if let Some(v) = non_empty_opt(ov.os_version.as_deref()) {
            merged.os_version = Some(v);
        }
        if let Some(v) = non_empty_opt(ov.arch.as_deref()) {
            merged.arch = Some(v);
        }
        if let Some(v) = non_empty_opt(ov.host_name.as_deref()) {
            merged.host_name = Some(v);
        }
        if let Some(v) = non_empty_opt(ov.manufacturer.as_deref()) {
            merged.manufacturer = Some(v);
        }
        if let Some(v) = non_empty_opt(ov.cpu_brand.as_deref()) {
            merged.cpu_brand = Some(v);
        }
        if ov.cpu_cores.is_some() {
            merged.cpu_cores = ov.cpu_cores;
        }
        if ov.ram_total_gb.is_some() {
            merged.ram_total_gb = ov.ram_total_gb;
        }
        if ov.ram_available_gb.is_some() {
            merged.ram_available_gb = ov.ram_available_gb;
        }
        if ov.disk_total_gb.is_some() {
            merged.disk_total_gb = ov.disk_total_gb;
        }
        if ov.disk_free_gb.is_some() {
            merged.disk_free_gb = ov.disk_free_gb;
        }
        if let Some(apps) = ov.installed_apps {
            if !apps.is_empty() {
                let mut clean_apps: Vec<InstalledApp> = Vec::with_capacity(apps.len().min(MAX_INDEXED_APPS));
                let mut seen = HashSet::new();
                for app in apps {
                    let name = app.name.trim().to_string();
                    let target = app.target.trim().to_string();
                    if name.is_empty() || target.is_empty() {
                        continue;
                    }
                    if seen.insert(target.to_lowercase()) {
                        clean_apps.push(InstalledApp {
                            id: if app.id.trim().is_empty() {
                                target.to_lowercase()
                            } else {
                                app.id.trim().to_string()
                            },
                            name,
                            target,
                            category: if app.category.trim().is_empty() {
                                "installed".into()
                            } else {
                                app.category.trim().to_string()
                            },
                        });
                    }
                }
                clean_apps.sort_by_key(|a| a.name.to_lowercase());
                clean_apps.truncate(MAX_INDEXED_APPS);
                merged.installed_apps = Some(clean_apps);
            }
        }
        if let Some(v) = non_empty_opt(ov.runtime.as_deref()) {
            merged.runtime = Some(v);
        }
        *guard = Some(merged);
    }

    /** Restituisce l'elenco di applicazioni di sistema e installate (con cache TTL). */
    pub fn rileva_app_installate(&self, force_refresh: bool) -> Vec<InstalledApp> {
        {
            let guard = match self.device_override.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some(ref ov) = *guard {
                if let Some(ref apps) = ov.installed_apps {
                    if !apps.is_empty() {
                        return apps.clone();
                    }
                }
            }
        }

        if !force_refresh {
            let cache = match self.apps_cache.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some((ts, ref list)) = *cache {
                if ts.elapsed() < APPS_CACHE_TTL {
                    return list.clone();
                }
            }
        }

        let scanned = scan_platform_apps();
        let mut cache = match self.apps_cache.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *cache = Some((Instant::now(), scanned.clone()));
        scanned
    }

    /** Costruisce il profilo completo del dispositivo corrente e delle risorse disponibili. */
    pub fn ottieni_profilo_dispositivo(&self, force_refresh_apps: bool) -> DeviceProfile {
        let ov = {
            let guard = match self.device_override.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard.clone().unwrap_or_default()
        };

        let (sys_cpu_brand, sys_cores, ram_total_bytes, ram_avail_bytes) = {
            let mut sys = match self.sys.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            sys.refresh_memory();
            let brand = sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_string())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| "Processore generico".to_string());
            let cores = sys.cpus().len().max(1);
            (brand, cores, sys.total_memory(), sys.available_memory())
        };

        let (disk_total_bytes, disk_avail_bytes) = {
            let disks = match self.disks.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some(main_disk) = disks.list().iter().max_by_key(|d| d.total_space()) {
                (main_disk.total_space(), main_disk.available_space())
            } else {
                (0, 0)
            }
        };

        let gb = 1024.0 * 1024.0 * 1024.0;
        let device_kind = ov
            .device_kind
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_device_kind().to_string());
        let device_label = ov
            .device_label
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| label_for_device_kind(&device_kind).to_string());

        let os_name = ov
            .os_name
            .filter(|s| !s.is_empty())
            .or_else(System::name)
            .unwrap_or_else(|| std::env::consts::OS.to_string());
        let os_version = ov
            .os_version
            .filter(|s| !s.is_empty())
            .or_else(System::long_os_version)
            .or_else(System::os_version)
            .unwrap_or_default();
        let host_name = ov
            .host_name
            .filter(|s| !s.is_empty())
            .or_else(System::host_name)
            .unwrap_or_default();
        let installed_apps = self.rileva_app_installate(force_refresh_apps);

        DeviceProfile {
            device_kind,
            device_label,
            os_name,
            os_version,
            arch: ov
                .arch
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| std::env::consts::ARCH.to_string()),
            host_name,
            manufacturer: ov.manufacturer.unwrap_or_default(),
            cpu_brand: ov
                .cpu_brand
                .filter(|s| !s.is_empty())
                .unwrap_or(sys_cpu_brand),
            cpu_cores: ov.cpu_cores.filter(|&c| c > 0).unwrap_or(sys_cores),
            ram_total_gb: ov
                .ram_total_gb
                .unwrap_or_else(|| round1(ram_total_bytes as f64 / gb)),
            ram_available_gb: ov
                .ram_available_gb
                .unwrap_or_else(|| round1(ram_avail_bytes as f64 / gb)),
            disk_total_gb: ov
                .disk_total_gb
                .unwrap_or_else(|| round1(disk_total_bytes as f64 / gb)),
            disk_free_gb: ov
                .disk_free_gb
                .unwrap_or_else(|| round1(disk_avail_bytes as f64 / gb)),
            installed_apps_count: installed_apps.len(),
            installed_apps,
            runtime: ov
                .runtime
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| default_runtime_name().to_string()),
        }
    }

    /** Risolve un nome o alias di applicazione nel catalogo del dispositivo. */
    pub fn risolvi_app(&self, query: &str) -> Option<InstalledApp> {
        let norm_q = normalize_text(query);
        if norm_q.is_empty() {
            return None;
        }
        let apps = self.rileva_app_installate(false);
        Self::risolvi_app_in_lista(&apps, &norm_q)
    }

    fn risolvi_app_in_lista(apps: &[InstalledApp], norm_q: &str) -> Option<InstalledApp> {
        let mut candidates = vec![norm_q.to_string()];
        for alias in expand_app_aliases(norm_q) {
            if !candidates.iter().any(|c| c == alias) {
                candidates.push(alias.to_string());
            }
        }

        // 1. Match esatto su nome normalizzato o id
        for cand in &candidates {
            if let Some(app) = apps.iter().find(|a| {
                normalize_text(&a.name) == *cand || normalize_text(&a.id) == *cand
            }) {
                return Some(app.clone());
            }
        }
        // 2. Prefisso
        for cand in &candidates {
            if let Some(app) = apps.iter().find(|a| normalize_text(&a.name).starts_with(cand)) {
                return Some(app.clone());
            }
        }
        // 3. Sottostringa
        for cand in &candidates {
            if let Some(app) = apps.iter().find(|a| normalize_text(&a.name).contains(cand)) {
                return Some(app.clone());
            }
        }
        None
    }

    /** Avvia un'applicazione sul sistema host oppure delega l'apertura al bridge client. */
    pub fn avvia_app(&self, query: &str) -> LaunchAppResponse {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return LaunchAppResponse {
                ok: false,
                app_name: String::new(),
                message: "Specifica il nome dell'applicazione da aprire.".to_string(),
                target: None,
                delegated_to_client: false,
            };
        }

        let resolved = self.risolvi_app(trimmed);

        #[cfg(target_os = "android")]
        {
            let target = resolved
                .as_ref()
                .map(|a| a.target.clone())
                .unwrap_or_else(|| trimmed.to_string());
            let app_name = resolved
                .as_ref()
                .map(|a| a.name.clone())
                .unwrap_or_else(|| trimmed.to_string());
            LaunchAppResponse {
                ok: true,
                app_name: app_name.clone(),
                message: format!("Avvio di {app_name} su Android..."),
                target: Some(target),
                delegated_to_client: true,
            }
        }

        #[cfg(not(target_os = "android"))]
        {
            let Some(app) = resolved else {
                return LaunchAppResponse {
                    ok: false,
                    app_name: trimmed.to_string(),
                    message: format!("Applicazione '{trimmed}' non trovata tra le app rilevate sul dispositivo."),
                    target: None,
                    delegated_to_client: false,
                };
            };

            let spawn_res = spawn_desktop_target(&app.target);
            match spawn_res {
                Ok(()) => LaunchAppResponse {
                    ok: true,
                    app_name: app.name.clone(),
                    message: format!("Applicazione {} avviata.", app.name),
                    target: Some(app.target),
                    delegated_to_client: false,
                },
                Err(err) => LaunchAppResponse {
                    ok: false,
                    app_name: app.name.clone(),
                    message: format!("Impossibile avviare {}: {err}", app.name),
                    target: Some(app.target),
                    delegated_to_client: false,
                },
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn spawn_desktop_target(target: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new("cmd")
        .args(["/C", "start", "", target])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
fn spawn_desktop_target(target: &str) -> Result<(), String> {
    let mut parts = target.split_whitespace();
    let Some(bin) = parts.next() else {
        return Err("Comando vuoto".to_string());
    };
    let args: Vec<&str> = parts.collect();
    Command::new(bin)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn spawn_desktop_target(target: &str) -> Result<(), String> {
    Command::new("open")
        .args(["-a", target])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
#[allow(dead_code)]
fn spawn_desktop_target(_target: &str) -> Result<(), String> {
    Err("Avvio diretto non supportato su questo target.".to_string())
}

impl Default for SistemaService {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// 4. Unit Test Telemetria & Profilo Dispositivo
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_telemetria_bounds() {
        let svc = SistemaService::new();
        let st = svc.ottieni_stato();
        assert!(st.cpu.is_finite());
        assert!((0.0..=100.0).contains(&st.cpu));
        assert!(st.ram_percent.is_finite());
        assert!((0.0..=100.0).contains(&st.ram_percent));
        assert!(st.ram_total_gb >= 0.0);
        assert!(st.disk_total_gb >= 0.0);
    }

    #[test]
    fn test_device_profile_e_contesto_override() {
        let svc = SistemaService::new();
        let base = svc.ottieni_profilo_dispositivo(false);
        assert!(!base.device_kind.is_empty());
        assert!(base.cpu_cores >= 1);

        svc.aggiorna_contesto_dispositivo(DeviceContextOverride {
            device_kind: Some("fire_tv".to_string()),
            device_label: Some("Amazon Fire TV Stick 4K".to_string()),
            manufacturer: Some("Amazon".to_string()),
            cpu_cores: Some(4),
            installed_apps: Some(vec![InstalledApp {
                id: "com.netflix.ninja".to_string(),
                name: "Netflix".to_string(),
                target: "com.netflix.ninja".to_string(),
                category: "installed".to_string(),
            }]),
            ..Default::default()
        });

        let updated = svc.ottieni_profilo_dispositivo(false);
        assert_eq!(updated.device_kind, "fire_tv");
        assert_eq!(updated.device_label, "Amazon Fire TV Stick 4K");
        assert_eq!(updated.manufacturer, "Amazon");
        assert_eq!(updated.installed_apps_count, 1);
        assert_eq!(updated.installed_apps[0].name, "Netflix");
    }

    #[test]
    fn test_ricerca_e_risoluzione_app_installate() {
        let list = vec![
            InstalledApp {
                id: "notepad".into(),
                name: "Blocco note".into(),
                target: "notepad.exe".into(),
                category: "system".into(),
            },
            InstalledApp {
                id: "calc".into(),
                name: "Calcolatrice".into(),
                target: "calc.exe".into(),
                category: "system".into(),
            },
            InstalledApp {
                id: "com.whatsapp".into(),
                name: "WhatsApp".into(),
                target: "com.whatsapp".into(),
                category: "installed".into(),
            },
        ];

        assert_eq!(
            SistemaService::risolvi_app_in_lista(&list, "notepad").map(|a| a.id),
            Some("notepad".to_string())
        );
        assert_eq!(
            SistemaService::risolvi_app_in_lista(&list, "calc").map(|a| a.id),
            Some("calc".to_string())
        );
        assert_eq!(
            SistemaService::risolvi_app_in_lista(&list, "whats").map(|a| a.name),
            Some("WhatsApp".to_string())
        );
    }
}
