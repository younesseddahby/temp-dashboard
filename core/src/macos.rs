//! macOS limited backend.
//!
//! Apple does not expose CPU/GPU temperatures or fan RPM through public
//! APIs, so those stay `missing` — honestly. What we can read publicly:
//! model, RAM, CPU load (via `top`-free sysctl/vm_stat parsing is fragile,
//! so load is left missing in v1), battery charge via `pmset`.

use crate::Snapshot;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    String::from_utf8(out.stdout).ok()
}

pub fn collect() -> Snapshot {
    let mut snap = Snapshot::default();
    snap.timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    snap.device.os = "macos".to_string();
    snap.device.model = run("sysctl", &["-n", "hw.model"]).map(|s| s.trim().to_string());
    snap.device.is_laptop = snap
        .device
        .model
        .as_deref()
        .map_or(false, |m| m.contains("MacBook"));

    if let Some(mem) = run("sysctl", &["-n", "hw.memsize"]) {
        if let Ok(bytes) = mem.trim().parse::<f64>() {
            snap.ram.total_gb = Some(bytes / 1_073_741_824.0);
        }
    }
    // Battery charge from pmset, e.g. "-InternalBattery-0 (id=...) 81%; discharging; ..."
    if let Some(batt) = run("pmset", &["-g", "batt"]) {
        if let Some(pct) = batt
            .split_whitespace()
            .find(|w| w.ends_with('%') || w.ends_with("%;"))
            .and_then(|w| w.trim_end_matches(['%', ';']).parse::<f64>().ok())
        {
            snap.battery.charge_pct = Some(pct);
            snap.device.is_laptop = true;
        }
    }
    snap.finalize_missing();
    snap
}
