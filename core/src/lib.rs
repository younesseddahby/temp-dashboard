//! temp-core: shared model, verdict engine, history and used-laptop
//! check scoring for temp-dashboard. Platform backends produce a
//! `Snapshot`; everything above them is platform-independent.

pub mod check;
pub mod history;
pub mod verdict;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "macos")]
pub mod macos;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub timestamp: u64,
    pub device: Device,
    pub cpu: Cpu,
    pub gpu: Gpu,
    pub fans: Vec<Fan>,
    pub storage: Vec<StorageTemp>,
    pub ram: Ram,
    pub battery: Battery,
    /// Sensors this device/OS does not expose. Shown honestly in the UI,
    /// never replaced with invented numbers.
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Device {
    pub model: Option<String>,
    pub os: String,
    pub is_laptop: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Cpu {
    pub temp_c: Option<f64>,
    pub load_pct: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Gpu {
    pub name: Option<String>,
    pub temp_c: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fan {
    pub label: String,
    pub rpm: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageTemp {
    pub label: String,
    pub temp_c: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Ram {
    pub used_gb: Option<f64>,
    pub total_gb: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Battery {
    pub charge_pct: Option<f64>,
    pub health_pct: Option<f64>,
    pub cycles: Option<u64>,
    pub watts: Option<f64>,
}

impl Snapshot {
    /// Fill `missing` from what is actually absent. Backends call this last.
    pub fn finalize_missing(&mut self) {
        let mut missing = Vec::new();
        if self.cpu.temp_c.is_none() {
            missing.push("cpu_temp".to_string());
        }
        if self.gpu.temp_c.is_none() {
            missing.push("gpu_temp".to_string());
        }
        if self.fans.is_empty() {
            missing.push("fan_rpm".to_string());
        }
        if self.storage.is_empty() {
            missing.push("storage_temp".to_string());
        }
        if self.battery.health_pct.is_none() {
            missing.push("battery_health".to_string());
        }
        self.missing = missing;
    }

    pub fn max_fan_rpm(&self) -> Option<u64> {
        self.fans.iter().map(|f| f.rpm).max()
    }
}
