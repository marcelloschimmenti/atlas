//! ATLAS Core - Manutenzione Proattiva PC, Rete/VPN, Monitoraggio Dev/Git & Browser (Fase 14)
//!
//! # Ruolo del modulo
//! Fornisce quattro suite di automazione e diagnostica locale 100% gratuite:
//! 1. **Manutenzione proattiva PC**: scansione ricorsiva limitata delle cartelle
//!    autorizzate con rilevamento di file pesanti e duplicati esatti tramite hash SHA-256
//!    (pre-raggruppati per dimensione per velocizzare la scansione) ed eliminazione
//!    protetta da conferma esplicita;
//! 2. **Monitoraggio rete, VPN & sicurezza locale**: rilevamento di interfacce VPN attive,
//!    allerta in caso di disconnessione rispetto al controllo precedente e classifica
//!    dei processi più energivori per RAM/CPU;
//! 3. **Monitoraggio Dev & Git**: controllo stato/branch/ultimo commit di repository Git
//!    locali ed esecuzione manuale di script (`.ps1`, `.bat`/`.cmd`, `.py`, `.js`/`.mjs`, shell);
//! 4. **Automazione browser trasparente**: watch di pagine HTTP/HTTPS pubbliche con
//!    confronto SHA-256 del testo ripulito dall'HTML e gestione di profili per la
//!    compilazione assistita di moduli.
//!
//! # Dati persistiti in SQLite (`kv_meta`)
//! - `atlas_net_monitor_cfg_json`: soglie CPU/RAM e flag `vpn_watch_enabled`.
//! - `atlas_net_last_vpn`: `"1"`/`"0"` per rilevare transizioni VPN connessa → disconnessa.
//! - `atlas_dev_watches_json`: elenco dei target `DevWatchTarget` (repository Git / script).
//! - `atlas_web_watches_json`: elenco delle pagine web monitorate (`WebPageWatch`).
//! - `atlas_form_profiles_json`: profili `FormAutofillProfile` per compilazione moduli.
//!
//! # Guardrail di sicurezza e performance
//! - La scansione PC opera solo sulle cartelle autorizzate, salta directory pesanti
//!   (`.git`, `node_modules`, `target`, `.venv`, `__pycache__`, `dist`) e rispetta i limiti
//!   `MAX_SCAN_DEPTH` (5), `MAX_SCAN_FILES` (4000) e `MAX_HASH_FILE_BYTES` (64 MB).
//! - L'eliminazione file verifica `validate_path_in_allowed_dirs` (anti path-traversal)
//!   e richiede sempre `confirmed = true`.
//! - Su Windows i sottoprocessi (`git`, `powershell`, `cmd`, ecc.) usano `CREATE_NO_WINDOW`.
//! - I web watch accettano esclusivamente URL `http://` o `https://` con timeout `12 s`.

use crate::device_control::{validate_path_in_allowed_dirs, DeviceControlService};
use crate::notifications::RegistroNotifiche;
use crate::storage::MemoriaStore;
#[cfg(not(target_os = "ios"))]
use crate::types::NetworkInterfaceInfo;
use crate::types::{
    AtlasError, AtlasResult, AutomationOverview, DevWatchCheckResult, DevWatchTarget,
    DuplicateFileGroup, FormAutofillProfile, LargeFileItem, MaintenanceDeleteResult,
    NetworkMonitorConfig, NetworkSecuritySnapshot, PcMaintenanceReport,
    ProcessResourceInfo, WebPageWatch,
};
use chrono::{DateTime, Local};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
#[cfg(not(target_os = "ios"))]
use sysinfo::Networks;
use sysinfo::{ProcessesToUpdate, System};
use uuid::Uuid;

// ============================================================================
// 1. Costanti & Helper Puri
// ============================================================================

/// Chiave `kv_meta` per le soglie e opzioni del monitoraggio rete/VPN.
const META_NET_CFG_JSON: &str = "atlas_net_monitor_cfg_json";
/// Chiave `kv_meta` che memorizza `"1"` se una VPN era attiva nell'ultimo snapshot.
const META_NET_LAST_VPN: &str = "atlas_net_last_vpn";
/// Chiave `kv_meta` per l'elenco di repository Git e script locali monitorati.
const META_DEV_WATCHES_JSON: &str = "atlas_dev_watches_json";
/// Chiave `kv_meta` per le pagine web monitorate via hash SHA-256.
const META_WEB_WATCHES_JSON: &str = "atlas_web_watches_json";
/// Chiave `kv_meta` per i profili di autocompilazione moduli browser.
const META_FORM_PROFILES_JSON: &str = "atlas_form_profiles_json";

/// Profondità massima di ricorsione nelle cartelle autorizzate.
const MAX_SCAN_DEPTH: usize = 5;
/// Limite massimo di file indicizzati per singola scansione manutenzione.
const MAX_SCAN_FILES: usize = 4_000;
/// Dimensione massima (64 MB) dei file sottoposti ad hashing SHA-256 per ricerca duplicati.
const MAX_HASH_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Timeout HTTP (in secondi) per il controllo delle pagine monitorate.
const HTTP_TIMEOUT_SECS: u64 = 12;

/// Flag Win32 (`CREATE_NO_WINDOW`) per lanciare processi CLI senza finestre console visibili.
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Arrotonda un numero decimale a 2 cifre significative dopo la virgola.
fn round2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

/// Converte una quantità in byte in MiB (`1024 × 1024`) arrotondata a 2 decimali.
fn bytes_to_mb(bytes: u64) -> f64 {
    round2((bytes as f64) / 1_048_576.0)
}

/// Rimuove su Windows il prefisso extended-length `\\?\` restituito da `canonicalize()`.
fn clean_display_path(p: &Path) -> String {
    let raw = p.to_string_lossy().to_string();
    if cfg!(target_os = "windows") {
        if let Some(rest) = raw.strip_prefix("\\\\?\\") {
            return rest.to_string();
        }
    }
    raw
}

/// Classifica il tipo di tunnel VPN in base al nome dell'interfaccia OS
/// (`"tailscale"`, `"wireguard"`, oppure `"other"` se altra VPN riconosciuta).
pub fn classify_vpn_kind(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    if lower.contains("tailscale") {
        Some("tailscale")
    } else if lower.contains("wireguard") || lower.starts_with("wg") || lower.contains("-wg") {
        Some("wireguard")
    } else if is_vpn_interface_name(name) {
        Some("other")
    } else {
        None
    }
}

/// Rileva euristicamente se il nome di un'interfaccia di rete appartiene a un tunnel VPN
/// (WireGuard, OpenVPN, Tailscale, ZeroTier, NordVPN, ProtonVPN, AnyConnect, FortiClient, ecc.).
pub fn is_vpn_interface_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [
        "tun",
        "tap",
        "wg",
        "wireguard",
        "vpn",
        "tailscale",
        "zerotier",
        "nord",
        "proton",
        "openvpn",
        "ppp",
        "utun",
        "anyconnect",
        "forti",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Estrae testo leggibile da HTML ignorando tag e normalizzando gli spazi per il confronto hash.
///
/// L'obiettivo non è un parser DOM completo ma eliminare variazioni di markup o formattazione
/// così da ridurre falsi positivi nel rilevamento modifiche delle pagine monitorate.
pub fn strip_html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len().min(16_000));
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Calcola l'impronta SHA-256 esadecimale (lowercase) di una stringa UTF-8.
pub fn sha256_hex_str(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Calcola l'impronta SHA-256 di un file leggendolo in streaming a blocchi da 8 KB
/// (evita di caricare interi file pesanti in RAM).
fn hash_file_sha256(path: &Path) -> AtlasResult<String> {
    let mut f = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Esclude directory di build, dipendenze e metadati VCS dalla scansione manutenzione.
fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | "node_modules" | "target" | ".venv" | "__pycache__" | "dist"
    )
}

/// Raccoglie ricorsivamente metadati base `(percorso, byte, data_modifica)` rispettando
/// i limiti `MAX_SCAN_DEPTH` e `MAX_SCAN_FILES`. Errori di lettura su singole cartelle
/// (es. permessi negati) vengono ignorati senza interrompere l'intera analisi.
fn collect_files_limited(
    dir: &Path,
    depth: usize,
    out: &mut Vec<(PathBuf, u64, String)>,
) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_SCAN_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_SCAN_FILES {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if !should_skip_dir(&name) {
                collect_files_limited(&path, depth + 1, out);
            }
        } else if let Ok(meta) = entry.metadata() {
            let modified_at = meta
                .modified()
                .ok()
                .map(|t| {
                    let dt: DateTime<Local> = t.into();
                    dt.format("%d/%m/%Y %H:%M").to_string()
                })
                .unwrap_or_default();
            out.push((path, meta.len(), modified_at));
        }
    }
}

/// Esegue un comando esterno catturando stdout/stderr e nascondendo la console su Windows.
fn run_command_hidden(cmd: &str, args: &[&str]) -> AtlasResult<std::process::Output> {
    let mut command = Command::new(cmd);
    command.args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .output()
        .map_err(|e| AtlasError::Messaggio(format!("Impossibile eseguire '{cmd}': {e}")))
}

// ============================================================================
// 2. Servizio OpsAutomationService
// ============================================================================

/// Servizio per manutenzione PC, monitoraggio rete/VPN, watch Dev/Git e web watcher.
///
/// Riutilizza un `reqwest::Client` condiviso per il controllo periodico delle pagine HTTP.
#[derive(Debug, Clone)]
pub struct OpsAutomationService {
    /// Client HTTP riutilizzabile per il polling delle pagine monitorate.
    client: reqwest::Client,
}

impl OpsAutomationService {
    /// Crea una nuova istanza di `OpsAutomationService`.
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }

    // ------------------------------------------------------------------------
    // 2.1 Manutenzione Proattiva del PC
    // ------------------------------------------------------------------------

    /// Analizza le cartelle autorizzate rilevando file duplicati (SHA-256) e file di grandi dimensioni.
    ///
    /// Strategia in due fasi per prestazioni ottimali:
    /// 1. Estrae fino a 25 file più grandi di `min_size_mb` (minimo 1 MB).
    /// 2. Raggruppa per dimensione esatta i file tra `4 KB` e `MAX_HASH_FILE_BYTES` (64 MB)
    ///    e calcola SHA-256 **solo** sui bucket con almeno 2 file, restituendo fino a 20 gruppi
    ///    ordinati per spazio recuperabile decrescente.
    pub fn scan_pc_maintenance(
        &self,
        store: &MemoriaStore,
        device_control: &DeviceControlService,
        min_size_mb: u64,
    ) -> PcMaintenanceReport {
        let allowed_dirs = device_control.get_allowed_dirs(store);
        let now_str = Local::now().format("%d/%m/%Y %H:%M").to_string();
        if allowed_dirs.is_empty() {
            return PcMaintenanceReport {
                ok: false,
                scanned_dirs: Vec::new(),
                scanned_files: 0,
                large_files: Vec::new(),
                duplicate_groups: Vec::new(),
                total_reclaimable_mb: 0.0,
                suggestions: vec![
                    "Configura almeno una cartella autorizzata in Sistema/Info per avviare l'analisi manutenzione."
                        .to_string(),
                ],
                scanned_at: now_str,
            };
        }

        let mut collected = Vec::new();
        for dir_str in &allowed_dirs {
            let p = Path::new(dir_str);
            if p.is_dir() {
                collect_files_limited(p, 0, &mut collected);
            }
        }

        let min_bytes = min_size_mb.max(1) * 1_048_576;
        let mut large_files: Vec<LargeFileItem> = collected
            .iter()
            .filter(|(_, size, _)| *size >= min_bytes)
            .map(|(path, size, modified)| LargeFileItem {
                path: clean_display_path(path),
                name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                size_mb: bytes_to_mb(*size),
                modified_at: modified.clone(),
            })
            .collect();
        large_files.sort_by(|a, b| {
            b.size_mb
                .partial_cmp(&a.size_mb)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        large_files.truncate(25);

        // Raggruppamento per taglia prima di calcolare SHA-256: due file di taglia diversa
        // non possono essere duplicati, evitando I/O inutile sulla maggior parte dei file.
        let mut by_size: HashMap<u64, Vec<&PathBuf>> = HashMap::new();
        for (path, size, _) in &collected {
            if *size >= 4096 && *size <= MAX_HASH_FILE_BYTES {
                by_size.entry(*size).or_default().push(path);
            }
        }

        let mut dup_groups = Vec::new();
        let mut total_reclaim_bytes: u64 = 0;

        for (size, paths) in by_size {
            if paths.len() < 2 {
                continue;
            }
            let mut by_hash: HashMap<String, Vec<String>> = HashMap::new();
            for p in paths {
                if let Ok(hash) = hash_file_sha256(p) {
                    by_hash
                        .entry(hash)
                        .or_default()
                        .push(clean_display_path(p));
                }
            }
            for (hash, files) in by_hash {
                if files.len() >= 2 {
                    // Lo spazio recuperabile conserva 1 copia originale: `(N - 1) × size`.
                    let reclaim_bytes = size.saturating_mul((files.len() - 1) as u64);
                    total_reclaim_bytes = total_reclaim_bytes.saturating_add(reclaim_bytes);
                    dup_groups.push(DuplicateFileGroup {
                        hash_short: hash.chars().take(12).collect(),
                        size_mb: bytes_to_mb(size),
                        reclaimable_mb: bytes_to_mb(reclaim_bytes),
                        files,
                    });
                }
            }
        }

        dup_groups.sort_by(|a, b| {
            b.reclaimable_mb
                .partial_cmp(&a.reclaimable_mb)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        dup_groups.truncate(20);

        let total_reclaimable_mb = bytes_to_mb(total_reclaim_bytes);
        let mut suggestions = Vec::new();
        if !dup_groups.is_empty() {
            suggestions.push(format!(
                "Trovati {} gruppi di file duplicati: puoi recuperare fino a {:.2} MB.",
                dup_groups.len(),
                total_reclaimable_mb
            ));
        }
        if !large_files.is_empty() {
            suggestions.push(format!(
                "Individuati {} file superiori a {} MB (il più grande: '{}' {:.2} MB).",
                large_files.len(),
                min_size_mb.max(1),
                large_files[0].name,
                large_files[0].size_mb
            ));
        }
        if suggestions.is_empty() {
            suggestions.push(
                "Cartelle monitorate in ordine: nessun duplicato o file pesante rilevato."
                    .to_string(),
            );
        }

        PcMaintenanceReport {
            ok: true,
            scanned_dirs: allowed_dirs,
            scanned_files: collected.len(),
            large_files,
            duplicate_groups: dup_groups,
            total_reclaimable_mb,
            suggestions,
            scanned_at: now_str,
        }
    }

    /// Elimina un file all'interno delle cartelle autorizzate solo previa conferma esplicita.
    ///
    /// Doppio guardrail:
    /// 1. `validate_path_in_allowed_dirs` impedisce l'eliminazione fuori whitelist o via path-traversal;
    /// 2. con `confirmed == false` non cancella nulla e restituisce `requires_confirmation: true`
    ///    con lo spazio che verrebbe liberato.
    pub fn delete_maintenance_file(
        &self,
        store: &MemoriaStore,
        device_control: &DeviceControlService,
        raw_path: &str,
        confirmed: bool,
    ) -> MaintenanceDeleteResult {
        let allowed = device_control.get_allowed_dirs(store);
        let canon = match validate_path_in_allowed_dirs(Path::new(raw_path.trim()), &allowed) {
            Ok(p) => p,
            Err(e) => {
                return MaintenanceDeleteResult {
                    ok: false,
                    requires_confirmation: false,
                    path: raw_path.to_string(),
                    freed_mb: 0.0,
                    message: e.to_string(),
                };
            }
        };

        if !canon.is_file() {
            return MaintenanceDeleteResult {
                ok: false,
                requires_confirmation: false,
                path: clean_display_path(&canon),
                freed_mb: 0.0,
                message: "Il percorso indicato non è un file eliminabile.".to_string(),
            };
        }

        let size_bytes = fs::metadata(&canon).map(|m| m.len()).unwrap_or(0);
        let freed_mb = bytes_to_mb(size_bytes);
        let display = clean_display_path(&canon);

        if !confirmed {
            return MaintenanceDeleteResult {
                ok: false,
                requires_confirmation: true,
                path: display.clone(),
                freed_mb,
                message: format!(
                    "Conferma richiesta per eliminare '{}' ({:.2} MB).",
                    display, freed_mb
                ),
            };
        }

        match fs::remove_file(&canon) {
            Ok(()) => MaintenanceDeleteResult {
                ok: true,
                requires_confirmation: false,
                path: display.clone(),
                freed_mb,
                message: format!("Eliminato '{}' (liberati {:.2} MB).", display, freed_mb),
            },
            Err(e) => MaintenanceDeleteResult {
                ok: false,
                requires_confirmation: false,
                path: display,
                freed_mb: 0.0,
                message: format!("Errore eliminazione file: {e}"),
            },
        }
    }

    // ------------------------------------------------------------------------
    // 2.2 Monitoraggio Rete, VPN & Sicurezza Locale
    // ------------------------------------------------------------------------

    /// Carica la configurazione del monitoraggio rete/VPN da SQLite.
    pub fn get_net_config(&self, store: &MemoriaStore) -> NetworkMonitorConfig {
        if let Some(raw) = store.get_meta_value(META_NET_CFG_JSON) {
            if let Ok(cfg) = serde_json::from_str::<NetworkMonitorConfig>(&raw) {
                return cfg;
            }
        }
        NetworkMonitorConfig::default()
    }

    /// Normalizza le soglie CPU (`10..=100%`) e RAM (`128..=65536 MB`) e salva in SQLite.
    pub fn save_net_config(
        &self,
        store: &MemoriaStore,
        mut cfg: NetworkMonitorConfig,
    ) -> AtlasResult<NetworkMonitorConfig> {
        cfg.cpu_alert_pct = cfg.cpu_alert_pct.clamp(10.0, 100.0);
        cfg.ram_alert_mb = cfg.ram_alert_mb.clamp(128, 65_536);
        let raw = serde_json::to_string(&cfg)
            .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione config rete: {e}")))?;
        store.set_meta_value(META_NET_CFG_JSON, &raw)?;
        Ok(cfg)
    }

    /// Rileva stato interfacce VPN, traffico cumulativo e top 8 processi per RAM/CPU.
    ///
    /// Confronta lo stato VPN attuale con `META_NET_LAST_VPN`: se `vpn_watch_enabled` è
    /// attivo e si osserva la transizione `connessa → disconnessa`, genera un avviso
    /// immediato e lo registra in `RegistroNotifiche`. Su iOS l'enumerazione delle
    /// interfacce `sysinfo::Networks` è saltata per vincoli sandbox della piattaforma.
    pub fn get_network_security_snapshot(
        &self,
        store: &MemoriaStore,
        notifiche: &RegistroNotifiche,
    ) -> NetworkSecuritySnapshot {
        let cfg = self.get_net_config(store);
        #[allow(unused_mut)]
        let mut interfaces = Vec::new();
        #[allow(unused_mut)]
        let mut vpn_interfaces: Vec<String> = Vec::new();

        #[cfg(not(target_os = "ios"))]
        {
            let networks = Networks::new_with_refreshed_list();
            for (name, data) in &networks {
                let is_vpn = is_vpn_interface_name(name);
                let rx_mb = bytes_to_mb(data.total_received());
                let tx_mb = bytes_to_mb(data.total_transmitted());
                if is_vpn {
                    vpn_interfaces.push(name.to_string());
                }
                interfaces.push(NetworkInterfaceInfo {
                    name: name.to_string(),
                    rx_mb,
                    tx_mb,
                    is_vpn,
                });
            }
            interfaces.sort_by(|a, b| {
                (b.rx_mb + b.tx_mb)
                    .partial_cmp(&(a.rx_mb + a.tx_mb))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            interfaces.truncate(12);
        }

        let vpn_detected = !vpn_interfaces.is_empty();
        let was_vpn = store
            .get_meta_value(META_NET_LAST_VPN)
            .map(|v| v == "1")
            .unwrap_or(false);
        let vpn_disconnected_alert = cfg.vpn_watch_enabled && was_vpn && !vpn_detected;
        let _ = store.set_meta_value(META_NET_LAST_VPN, if vpn_detected { "1" } else { "0" });

        let mut sys = System::new();
        sys.refresh_processes(ProcessesToUpdate::All, true);
        let mut procs: Vec<ProcessResourceInfo> = sys
            .processes()
            .iter()
            .map(|(pid, proc)| {
                let ram_mb = proc.memory() / 1_048_576;
                let cpu_pct = (proc.cpu_usage() * 10.0).round() / 10.0;
                let high = cpu_pct >= cfg.cpu_alert_pct || ram_mb >= cfg.ram_alert_mb;
                ProcessResourceInfo {
                    pid: pid.as_u32(),
                    name: proc.name().to_string_lossy().to_string(),
                    cpu_pct,
                    ram_mb,
                    high_usage: high,
                }
            })
            .collect();
        procs.sort_by(|a, b| {
            b.ram_mb
                .cmp(&a.ram_mb)
                .then_with(|| b.cpu_pct.partial_cmp(&a.cpu_pct).unwrap_or(std::cmp::Ordering::Equal))
        });
        procs.truncate(8);

        let mut alerts = Vec::new();
        if vpn_disconnected_alert {
            let msg = "Disconnessione VPN rilevata rispetto al controllo precedente!".to_string();
            alerts.push(msg.clone());
            notifiche.registra("warning", "Rete & VPN", &msg);
        }
        // Evidenzia esplicitamente Tailscale / WireGuard per monitoraggio accesso remoto privato (Fase 45).
        if vpn_interfaces.iter().any(|n| classify_vpn_kind(n) == Some("tailscale")) {
            alerts.push("Rete privata Tailscale attiva su questo dispositivo.".to_string());
        }
        if vpn_interfaces.iter().any(|n| classify_vpn_kind(n) == Some("wireguard")) {
            alerts.push("Tunnel WireGuard attivo su questo dispositivo.".to_string());
        }
        for p in procs.iter().filter(|p| p.high_usage).take(3) {
            alerts.push(format!(
                "Consumo elevato: '{}' (PID {}) — {} MB RAM, {:.1}% CPU.",
                p.name, p.pid, p.ram_mb, p.cpu_pct
            ));
        }

        NetworkSecuritySnapshot {
            ok: true,
            vpn_detected,
            vpn_interfaces,
            vpn_disconnected_alert,
            interfaces,
            top_processes: procs,
            alerts,
            config: cfg,
            checked_at: Local::now().format("%d/%m/%Y %H:%M:%S").to_string(),
        }
    }

    // ------------------------------------------------------------------------
    // 2.3 Monitoraggio Script Locali & Repository Git
    // ------------------------------------------------------------------------

    /// Carica l'elenco dei repository Git e script locali monitorati.
    pub fn list_dev_targets(&self, store: &MemoriaStore) -> Vec<DevWatchTarget> {
        if let Some(raw) = store.get_meta_value(META_DEV_WATCHES_JSON) {
            if let Ok(items) = serde_json::from_str::<Vec<DevWatchTarget>>(&raw) {
                return items;
            }
        }
        Vec::new()
    }

    /// Serializza e persiste i target Dev/Git in `kv_meta`.
    fn save_dev_targets(&self, store: &MemoriaStore, items: &[DevWatchTarget]) -> AtlasResult<()> {
        let raw = serde_json::to_string(items)
            .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione dev targets: {e}")))?;
        store.set_meta_value(META_DEV_WATCHES_JSON, &raw)
    }

    /// Crea o aggiorna un target `git_repo` o `script` validando nome e percorso.
    pub fn upsert_dev_target(
        &self,
        store: &MemoriaStore,
        mut target: DevWatchTarget,
    ) -> AtlasResult<Vec<DevWatchTarget>> {
        target.name = target.name.trim().to_string();
        target.path = target.path.trim().to_string();
        if target.name.is_empty() || target.path.is_empty() {
            return Err(AtlasError::Messaggio(
                "Nome e percorso del repository o script sono obbligatori.".to_string(),
            ));
        }
        target.kind = if target.kind.trim().eq_ignore_ascii_case("script") {
            "script".to_string()
        } else {
            "git_repo".to_string()
        };
        let mut items = self.list_dev_targets(store);
        let clean_id = target.id.trim().to_string();
        if clean_id.is_empty() {
            target.id = format!("dev_{}", &Uuid::new_v4().to_string()[..8]);
            target.last_status = "Mai controllato".to_string();
            items.push(target);
        } else if let Some(pos) = items.iter().position(|t| t.id == clean_id) {
            items[pos] = target;
        } else {
            items.push(target);
        }
        self.save_dev_targets(store, &items)?;
        Ok(items)
    }

    /// Elimina un target Dev/Git tramite ID.
    pub fn delete_dev_target(
        &self,
        store: &MemoriaStore,
        id: &str,
    ) -> AtlasResult<Vec<DevWatchTarget>> {
        let mut items = self.list_dev_targets(store);
        let before = items.len();
        items.retain(|t| t.id != id.trim());
        if items.len() == before {
            return Err(AtlasError::Messaggio("Target non trovato.".to_string()));
        }
        self.save_dev_targets(store, &items)?;
        Ok(items)
    }

    /// Verifica lo stato Git di un repository oppure controlla/esegue uno script locale.
    ///
    /// - Per `git_repo`: invoca `git -C <path> status --porcelain=v1 --branch` e `git log -1`
    ///   ricavando branch corrente, numero di file modificati e ultimo commit.
    /// - Per `script`: se `run_script == false` verifica soltanto esistenza e dimensione;
    ///   se `true` sceglie l'interprete in base all'estensione (`.ps1`, `.bat`/`.cmd`, `.py`,
    ///   `.js`/`.mjs`, fallback `sh`) e limita l'output a `3500` caratteri.
    ///
    /// Aggiorna sempre `last_checked_at` e `last_status` sul record persistito in SQLite.
    pub fn check_dev_target(
        &self,
        store: &MemoriaStore,
        id: &str,
        run_script: bool,
    ) -> DevWatchCheckResult {
        let mut items = self.list_dev_targets(store);
        let now = Local::now().format("%d/%m/%Y %H:%M").to_string();
        let Some(pos) = items.iter().position(|t| t.id == id.trim()) else {
            return DevWatchCheckResult {
                id: id.to_string(),
                ok: false,
                output: "Target non trovato.".to_string(),
                checked_at: now,
                ..Default::default()
            };
        };
        let target = items[pos].clone();
        let path = Path::new(&target.path);

        let result = if target.kind == "git_repo" {
            if !path.is_dir() {
                DevWatchCheckResult {
                    id: target.id.clone(),
                    name: target.name.clone(),
                    kind: target.kind.clone(),
                    path: target.path.clone(),
                    ok: false,
                    output: "Cartella repository non trovata.".to_string(),
                    checked_at: now.clone(),
                    ..Default::default()
                }
            } else {
                match run_command_hidden(
                    "git",
                    &["-C", &target.path, "status", "--porcelain=v1", "--branch"],
                ) {
                    Ok(out) if out.status.success() => {
                        let txt = String::from_utf8_lossy(&out.stdout).to_string();
                        let mut lines = txt.lines();
                        let branch = lines
                            .next()
                            .unwrap_or("")
                            .trim_start_matches("## ")
                            .to_string();
                        let dirty_files = lines.filter(|l| !l.trim().is_empty()).count();
                        let last_commit = run_command_hidden(
                            "git",
                            &["-C", &target.path, "log", "-1", "--format=%h %s"],
                        )
                        .ok()
                        .filter(|o| o.status.success())
                        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                        .filter(|s| !s.is_empty());

                        DevWatchCheckResult {
                            id: target.id.clone(),
                            name: target.name.clone(),
                            kind: target.kind.clone(),
                            path: target.path.clone(),
                            ok: true,
                            branch: Some(branch.clone()),
                            dirty_files,
                            last_commit: last_commit.clone(),
                            output: if dirty_files == 0 {
                                format!("Working tree pulito su branch '{branch}'.")
                            } else {
                                txt.chars().take(2500).collect()
                            },
                            checked_at: now.clone(),
                        }
                    }
                    Ok(out) => DevWatchCheckResult {
                        id: target.id.clone(),
                        name: target.name.clone(),
                        kind: target.kind.clone(),
                        path: target.path.clone(),
                        ok: false,
                        output: String::from_utf8_lossy(&out.stderr).trim().to_string(),
                        checked_at: now.clone(),
                        ..Default::default()
                    },
                    Err(e) => DevWatchCheckResult {
                        id: target.id.clone(),
                        name: target.name.clone(),
                        kind: target.kind.clone(),
                        path: target.path.clone(),
                        ok: false,
                        output: e.to_string(),
                        checked_at: now.clone(),
                        ..Default::default()
                    },
                }
            }
        } else if !path.is_file() {
            DevWatchCheckResult {
                id: target.id.clone(),
                name: target.name.clone(),
                kind: target.kind.clone(),
                path: target.path.clone(),
                ok: false,
                output: "File script non trovato.".to_string(),
                checked_at: now.clone(),
                ..Default::default()
            }
        } else if !run_script {
            let meta_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            DevWatchCheckResult {
                id: target.id.clone(),
                name: target.name.clone(),
                kind: target.kind.clone(),
                path: target.path.clone(),
                ok: true,
                output: format!("Script presente e pronto ({meta_bytes} byte)."),
                checked_at: now.clone(),
                ..Default::default()
            }
        } else {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            let exec_res = match ext.as_str() {
                "ps1" => run_command_hidden(
                    "powershell",
                    &["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &target.path],
                ),
                "bat" | "cmd" => run_command_hidden("cmd", &["/C", &target.path]),
                "py" => run_command_hidden("python", &[&target.path]),
                "js" | "mjs" => run_command_hidden("node", &[&target.path]),
                _ => run_command_hidden("sh", &[&target.path]),
            };
            match exec_res {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let combined = format!("{stdout}\n{stderr}").trim().to_string();
                    DevWatchCheckResult {
                        id: target.id.clone(),
                        name: target.name.clone(),
                        kind: target.kind.clone(),
                        path: target.path.clone(),
                        ok: out.status.success(),
                        output: if combined.is_empty() {
                            format!("Completato con codice {:?}", out.status.code())
                        } else {
                            combined.chars().take(3500).collect()
                        },
                        checked_at: now.clone(),
                        ..Default::default()
                    }
                }
                Err(e) => DevWatchCheckResult {
                    id: target.id.clone(),
                    name: target.name.clone(),
                    kind: target.kind.clone(),
                    path: target.path.clone(),
                    ok: false,
                    output: e.to_string(),
                    checked_at: now.clone(),
                    ..Default::default()
                },
            }
        };

        items[pos].last_checked_at = Some(now);
        items[pos].last_status = if result.kind == "git_repo" && result.ok {
            format!(
                "{} · {} mod.",
                result.branch.as_deref().unwrap_or("repo"),
                result.dirty_files
            )
        } else if result.ok {
            "OK".to_string()
        } else {
            "Errore".to_string()
        };
        let _ = self.save_dev_targets(store, &items);
        result
    }

    // ------------------------------------------------------------------------
    // 2.4 Automazione Browser (Web Watcher & Profili Compilazione Moduli)
    // ------------------------------------------------------------------------

    /// Carica l'elenco delle pagine web monitorate da SQLite.
    pub fn list_web_watches(&self, store: &MemoriaStore) -> Vec<WebPageWatch> {
        if let Some(raw) = store.get_meta_value(META_WEB_WATCHES_JSON) {
            if let Ok(items) = serde_json::from_str::<Vec<WebPageWatch>>(&raw) {
                return items;
            }
        }
        Vec::new()
    }

    /// Serializza e persiste i web watch in `kv_meta`.
    fn save_web_watches(&self, store: &MemoriaStore, items: &[WebPageWatch]) -> AtlasResult<()> {
        let raw = serde_json::to_string(items)
            .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione web watches: {e}")))?;
        store.set_meta_value(META_WEB_WATCHES_JSON, &raw)
    }

    /// Crea o aggiorna un monitoraggio pagina web (richiede URL `http://` o `https://`).
    pub fn upsert_web_watch(
        &self,
        store: &MemoriaStore,
        mut watch: WebPageWatch,
    ) -> AtlasResult<Vec<WebPageWatch>> {
        watch.name = watch.name.trim().to_string();
        watch.url = watch.url.trim().to_string();
        if watch.name.is_empty()
            || (!watch.url.starts_with("http://") && !watch.url.starts_with("https://"))
        {
            return Err(AtlasError::Messaggio(
                "Nome e URL HTTP/HTTPS valido sono obbligatori.".to_string(),
            ));
        }
        let mut items = self.list_web_watches(store);
        let clean_id = watch.id.trim().to_string();
        if clean_id.is_empty() {
            watch.id = format!("web_{}", &Uuid::new_v4().to_string()[..8]);
            items.push(watch);
        } else if let Some(pos) = items.iter().position(|w| w.id == clean_id) {
            items[pos] = watch;
        } else {
            items.push(watch);
        }
        self.save_web_watches(store, &items)?;
        Ok(items)
    }

    /// Elimina un monitoraggio pagina web tramite ID.
    pub fn delete_web_watch(
        &self,
        store: &MemoriaStore,
        id: &str,
    ) -> AtlasResult<Vec<WebPageWatch>> {
        let mut items = self.list_web_watches(store);
        let before = items.len();
        items.retain(|w| w.id != id.trim());
        if items.len() == before {
            return Err(AtlasError::Messaggio("Monitoraggio pagina non trovato.".to_string()));
        }
        self.save_web_watches(store, &items)?;
        Ok(items)
    }

    /// Scarica una pagina web pubblica e confronta l'hash SHA-256 del testo estratto dall'HTML.
    ///
    /// Il primo controllo popola `last_hash` senza segnalare una modifica (`changed = false`).
    /// Nei controlli successivi, se il nuovo hash differisce dal precedente, imposta
    /// `changed = true` e invia un avviso warning tramite `RegistroNotifiche`.
    pub async fn check_web_watch(
        &self,
        store: &MemoriaStore,
        notifiche: &RegistroNotifiche,
        id: &str,
    ) -> AtlasResult<WebPageWatch> {
        let mut items = self.list_web_watches(store);
        let pos = items
            .iter()
            .position(|w| w.id == id.trim())
            .ok_or_else(|| AtlasError::Messaggio("Pagina monitorata non trovata.".to_string()))?;

        let target_url = items[pos].url.clone();
        let now = Local::now().format("%d/%m/%Y %H:%M").to_string();

        match self
            .client
            .get(&target_url)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .send()
            .await
        {
            Ok(resp) => {
                if !resp.status().is_success() {
                    items[pos].last_checked_at = Some(now);
                    items[pos].last_error = Some(format!("HTTP {}", resp.status()));
                    items[pos].changed = false;
                } else {
                    let body = resp.text().await.unwrap_or_default();
                    let text = strip_html_to_text(&body);
                    let new_hash = sha256_hex_str(&text);
                    let prev_hash = items[pos].last_hash.clone();
                    // Segnala modifica solo se esiste già un'impronta di riferimento precedente.
                    let changed = !prev_hash.is_empty() && prev_hash != new_hash;
                    items[pos].last_hash = new_hash;
                    items[pos].last_excerpt = text.chars().take(260).collect();
                    items[pos].last_checked_at = Some(now);
                    items[pos].changed = changed;
                    items[pos].last_error = None;
                    if changed {
                        notifiche.registra(
                            "warning",
                            "Monitor Browser",
                            &format!("Rilevata modifica su '{}'", items[pos].name),
                        );
                    }
                }
            }
            Err(e) => {
                items[pos].last_checked_at = Some(now);
                items[pos].last_error = Some(e.to_string());
                items[pos].changed = false;
            }
        }

        let updated = items[pos].clone();
        self.save_web_watches(store, &items)?;
        Ok(updated)
    }

    /// Carica i profili salvati per la compilazione rapida dei moduli web.
    pub fn list_form_profiles(&self, store: &MemoriaStore) -> Vec<FormAutofillProfile> {
        if let Some(raw) = store.get_meta_value(META_FORM_PROFILES_JSON) {
            if let Ok(items) = serde_json::from_str::<Vec<FormAutofillProfile>>(&raw) {
                return items;
            }
        }
        Vec::new()
    }

    /// Serializza e persiste i profili moduli in `kv_meta`.
    fn save_form_profiles(
        &self,
        store: &MemoriaStore,
        items: &[FormAutofillProfile],
    ) -> AtlasResult<()> {
        let raw = serde_json::to_string(items)
            .map_err(|e| AtlasError::Messaggio(format!("Errore serializzazione profili moduli: {e}")))?;
        store.set_meta_value(META_FORM_PROFILES_JSON, &raw)
    }

    /// Crea o aggiorna un profilo di compilazione moduli aggiornandone `updated_at`.
    pub fn upsert_form_profile(
        &self,
        store: &MemoriaStore,
        mut profile: FormAutofillProfile,
    ) -> AtlasResult<Vec<FormAutofillProfile>> {
        profile.name = profile.name.trim().to_string();
        if profile.name.is_empty() {
            return Err(AtlasError::Messaggio(
                "Nome del profilo modulo obbligatorio.".to_string(),
            ));
        }
        profile.updated_at = Local::now().format("%d/%m/%Y %H:%M").to_string();
        let mut items = self.list_form_profiles(store);
        let clean_id = profile.id.trim().to_string();
        if clean_id.is_empty() {
            profile.id = format!("frm_{}", &Uuid::new_v4().to_string()[..8]);
            items.push(profile);
        } else if let Some(pos) = items.iter().position(|p| p.id == clean_id) {
            items[pos] = profile;
        } else {
            items.push(profile);
        }
        self.save_form_profiles(store, &items)?;
        Ok(items)
    }

    /// Elimina un profilo di compilazione moduli tramite ID.
    pub fn delete_form_profile(
        &self,
        store: &MemoriaStore,
        id: &str,
    ) -> AtlasResult<Vec<FormAutofillProfile>> {
        let mut items = self.list_form_profiles(store);
        let before = items.len();
        items.retain(|p| p.id != id.trim());
        if items.len() == before {
            return Err(AtlasError::Messaggio("Profilo non trovato.".to_string()));
        }
        self.save_form_profiles(store, &items)?;
        Ok(items)
    }

    /// Restituisce la vista aggregata di tutti gli elementi di automazione salvati
    /// (target Dev/Git, pagine monitorate e profili moduli).
    pub fn get_automation_overview(&self, store: &MemoriaStore) -> AutomationOverview {
        AutomationOverview {
            dev_targets: self.list_dev_targets(store),
            web_watches: self.list_web_watches(store),
            form_profiles: self.list_form_profiles(store),
        }
    }
}

// ============================================================================
// 3. Unit Test Offline
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::FormFieldEntry;
    use std::path::PathBuf;

    fn temp_ops_dir() -> PathBuf {
        std::env::temp_dir().join(format!("atlas_ops_test_{}", Uuid::new_v4()))
    }

    #[test]
    fn test_pc_maintenance_duplicati_e_delete_guardrail() {
        let dir = temp_ops_dir();
        let docs = dir.join("docs");
        fs::create_dir_all(&docs).unwrap();

        let store = MemoriaStore::new(&dir);
        let dc = DeviceControlService::new();
        let svc = OpsAutomationService::new(reqwest::Client::new());

        dc.set_allowed_dirs(&store, &[docs.to_string_lossy().to_string()])
            .unwrap();

        // Crea 2 file duplicati identici (>= 4KB) + 1 file più piccolo distinto
        let payload = vec![b'A'; 6000];
        let dup1 = docs.join("copia1.bin");
        let dup2 = docs.join("copia2.bin");
        fs::write(&dup1, &payload).unwrap();
        fs::write(&dup2, &payload).unwrap();
        fs::write(docs.join("unico.txt"), "contenuto breve").unwrap();

        let rep = svc.scan_pc_maintenance(&store, &dc, 1);
        assert!(rep.ok);
        assert_eq!(rep.scanned_files, 3);
        assert_eq!(rep.duplicate_groups.len(), 1);
        assert_eq!(rep.duplicate_groups[0].files.len(), 2);

        // Guardrail: senza conferma rifiuta eliminazione; con conferma elimina
        let blocked = svc.delete_maintenance_file(&store, &dc, &dup2.to_string_lossy(), false);
        assert!(!blocked.ok);
        assert!(blocked.requires_confirmation);
        assert!(dup2.exists());

        let deleted = svc.delete_maintenance_file(&store, &dc, &dup2.to_string_lossy(), true);
        assert!(deleted.ok);
        assert!(!dup2.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_vpn_interface_detection_e_strip_html_hash() {
        assert!(is_vpn_interface_name("wg0"));
        assert!(is_vpn_interface_name("Tailscale Tunnel"));
        assert!(is_vpn_interface_name("tun0"));
        assert!(!is_vpn_interface_name("Wi-Fi"));
        assert!(!is_vpn_interface_name("Ethernet"));

        let h1 = sha256_hex_str(&strip_html_to_text("<html><body><h1>Ciao</h1>  <p>Mondo</p></body></html>"));
        let h2 = sha256_hex_str(&strip_html_to_text("<div>Ciao   Mondo</div>"));
        let h3 = sha256_hex_str(&strip_html_to_text("<div>Ciao ATLAS</div>"));
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }

    #[test]
    fn test_dev_targets_e_form_profiles_crud() {
        let dir = temp_ops_dir();
        let store = MemoriaStore::new(&dir);
        let svc = OpsAutomationService::new(reqwest::Client::new());

        let devs = svc
            .upsert_dev_target(
                &store,
                DevWatchTarget {
                    id: String::new(),
                    name: "Script Test".to_string(),
                    kind: "script".to_string(),
                    path: dir.join("missing.ps1").to_string_lossy().to_string(),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(devs.len(), 1);

        let check = svc.check_dev_target(&store, &devs[0].id, false);
        assert!(!check.ok);

        let profiles = svc
            .upsert_form_profile(
                &store,
                FormAutofillProfile {
                    id: String::new(),
                    name: "Fatturazione".to_string(),
                    url_hint: "example.com".to_string(),
                    fields: vec![FormFieldEntry {
                        key: "email".to_string(),
                        value: "team@example.com".to_string(),
                    }],
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(svc.get_automation_overview(&store).form_profiles.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
