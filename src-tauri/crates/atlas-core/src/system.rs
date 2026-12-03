//! ATLAS Core - Telemetria Hardware di Sistema
//!
//! Rileva utilizzo CPU, RAM, spazio disco e uptime dell'host mediante `sysinfo`
//! in modo sicuro e multipiattaforma (Windows, Linux, macOS, Android).

use crate::types::SystemStats;
use std::sync::Mutex;
use std::time::Instant;
use sysinfo::{Disks, System};

// ============================================================================
// 1. Servizio Telemetria
// ============================================================================

pub struct SistemaService {
    sys: Mutex<System>,
    disks: Mutex<Disks>,
    start_instant: Instant,
}

fn round1(val: f64) -> f64 {
    (val * 10.0).round() / 10.0
}

impl SistemaService {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let disks = Disks::new_with_refreshed_list();
        Self {
            sys: Mutex::new(sys),
            disks: Mutex::new(disks),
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
}

impl Default for SistemaService {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// 2. Unit Test Telemetria Sistema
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
}
