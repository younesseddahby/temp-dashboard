//! Linux backend: /sys hwmon + thermal + power_supply, /proc stat/meminfo.
//! Read-only, no root needed on most distros.

use crate::{Fan, Snapshot, StorageTemp};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn read_trim(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn read_f64(path: &Path) -> Option<f64> {
    read_trim(path)?.parse().ok()
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trim(path)?.parse().ok()
}

/// hwmon temps are millidegrees Celsius.
fn read_temp_c(path: &Path) -> Option<f64> {
    read_f64(path).map(|milli| milli / 1000.0)
}

struct HwmonSensor {
    chip: String,  // e.g. "k10temp", "thinkpad", "amdgpu", "nvme"
    label: String, // e.g. "Tctl", "CPU", "edge", "Composite"
    temp_c: Option<f64>,
    fan_rpm: Option<u64>,
}

fn scan_hwmon(sys_root: &Path) -> Vec<HwmonSensor> {
    let mut out = Vec::new();
    let hwmon_dir = sys_root.join("class/hwmon");
    let Ok(entries) = fs::read_dir(&hwmon_dir) else {
        return out;
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    dirs.sort();
    for dir in dirs {
        let chip = read_trim(&dir.join("name")).unwrap_or_else(|| "unknown".into());
        // temperature channels temp1..temp32
        for i in 1..=32 {
            let input = dir.join(format!("temp{i}_input"));
            if !input.exists() {
                continue;
            }
            let label = read_trim(&dir.join(format!("temp{i}_label")))
                .unwrap_or_else(|| format!("temp{i}"));
            out.push(HwmonSensor {
                chip: chip.clone(),
                label,
                temp_c: read_temp_c(&input),
                fan_rpm: None,
            });
        }
        // fan channels fan1..fan16
        for i in 1..=16 {
            let input = dir.join(format!("fan{i}_input"));
            if !input.exists() {
                continue;
            }
            let label = read_trim(&dir.join(format!("fan{i}_label")))
                .unwrap_or_else(|| format!("{chip} fan{i}"));
            out.push(HwmonSensor {
                chip: chip.clone(),
                label,
                temp_c: None,
                fan_rpm: read_u64(&input),
            });
        }
    }
    out
}

fn pick_cpu_temp(sensors: &[HwmonSensor], sys_root: &Path) -> Option<f64> {
    const CPU_CHIPS: [&str; 6] = [
        "coretemp",
        "k10temp",
        "zenpower",
        "cpu_thermal",
        "acpitz",
        "thinkpad",
    ];
    // 1) preferred labels on CPU chips
    for want in ["package", "tctl", "tdie", "cpu"] {
        for s in sensors {
            if CPU_CHIPS.contains(&s.chip.as_str())
                && s.label.to_lowercase().contains(want)
                && s.temp_c.is_some()
            {
                return s.temp_c;
            }
        }
    }
    // 2) hottest sensor on a CPU chip
    let hottest = sensors
        .iter()
        .filter(|s| CPU_CHIPS.contains(&s.chip.as_str()))
        .filter_map(|s| s.temp_c)
        .fold(None::<f64>, |acc, t| Some(acc.map_or(t, |a| a.max(t))));
    if hottest.is_some() {
        return hottest;
    }
    // 3) thermal zones fallback
    let tz_dir = sys_root.join("class/thermal");
    if let Ok(entries) = fs::read_dir(&tz_dir) {
        let mut zones: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        zones.sort();
        for zone in zones {
            let kind = read_trim(&zone.join("type")).unwrap_or_default();
            if kind.contains("cpu") || kind.contains("x86_pkg") {
                if let Some(t) = read_temp_c(&zone.join("temp")) {
                    return Some(t);
                }
            }
        }
    }
    None
}

fn cpu_load_pct(proc_root: &Path) -> Option<f64> {
    fn sample(proc_root: &Path) -> Option<(u64, u64)> {
        let stat = fs::read_to_string(proc_root.join("stat")).ok()?;
        let line = stat.lines().next()?;
        let nums: Vec<u64> = line
            .split_whitespace()
            .skip(1)
            .filter_map(|n| n.parse().ok())
            .collect();
        if nums.len() < 5 {
            return None;
        }
        let idle = nums[3] + nums[4]; // idle + iowait
        let total: u64 = nums.iter().sum();
        Some((idle, total))
    }
    let (idle1, total1) = sample(proc_root)?;
    std::thread::sleep(Duration::from_millis(200));
    let (idle2, total2) = sample(proc_root)?;
    let total_delta = total2.checked_sub(total1)? as f64;
    if total_delta <= 0.0 {
        return None;
    }
    let idle_delta = idle2.saturating_sub(idle1) as f64;
    Some(((1.0 - idle_delta / total_delta) * 100.0).clamp(0.0, 100.0))
}

fn ram_gb(proc_root: &Path) -> (Option<f64>, Option<f64>) {
    let Ok(meminfo) = fs::read_to_string(proc_root.join("meminfo")) else {
        return (None, None);
    };
    let get_kb = |key: &str| -> Option<f64> {
        meminfo.lines().find_map(|line| {
            let rest = line.strip_prefix(key)?;
            rest.split_whitespace().next()?.parse::<f64>().ok()
        })
    };
    let total = get_kb("MemTotal:");
    let available = get_kb("MemAvailable:");
    match (total, available) {
        (Some(t), Some(a)) => (Some((t - a) / 1_048_576.0), Some(t / 1_048_576.0)),
        _ => (None, None),
    }
}

fn battery(sys_root: &Path, snap: &mut Snapshot) {
    let ps_dir = sys_root.join("class/power_supply");
    let Ok(entries) = fs::read_dir(&ps_dir) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    dirs.sort();
    for dir in dirs {
        if read_trim(&dir.join("type")).as_deref() != Some("Battery") {
            continue;
        }
        snap.device.is_laptop = true;
        snap.battery.charge_pct = read_f64(&dir.join("capacity"));
        snap.battery.cycles = read_u64(&dir.join("cycle_count"));
        // health = full / design, energy_* (µWh) preferred, charge_* (µAh) fallback
        let full =
            read_f64(&dir.join("energy_full")).or_else(|| read_f64(&dir.join("charge_full")));
        let design = read_f64(&dir.join("energy_full_design"))
            .or_else(|| read_f64(&dir.join("charge_full_design")));
        if let (Some(f), Some(d)) = (full, design) {
            if d > 0.0 {
                snap.battery.health_pct = Some((f / d * 100.0).clamp(0.0, 100.0));
            }
        }
        // power_now is µW
        snap.battery.watts = read_f64(&dir.join("power_now")).map(|uw| uw / 1_000_000.0);
        return;
    }
}

pub fn collect_from(sys_root: &Path, proc_root: &Path) -> Snapshot {
    let mut snap = Snapshot::default();
    snap.timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    snap.device.os = "linux".to_string();
    snap.device.model =
        read_trim(&sys_root.join("devices/virtual/dmi/id/product_name")).filter(|m| !m.is_empty());
    let sensors = scan_hwmon(sys_root);
    snap.cpu.temp_c = pick_cpu_temp(&sensors, sys_root);
    snap.cpu.load_pct = cpu_load_pct(proc_root);
    for s in &sensors {
        if let Some(rpm) = s.fan_rpm {
            snap.fans.push(Fan {
                label: s.label.clone(),
                rpm,
            });
        }
        if let Some(t) = s.temp_c {
            match s.chip.as_str() {
                "amdgpu" | "nouveau" | "i915" | "xe" => {
                    if snap.gpu.temp_c.is_none() || s.label == "edge" {
                        snap.gpu.temp_c = Some(t);
                        snap.gpu.name = Some(s.chip.clone());
                    }
                }
                "nvme" => snap.storage.push(StorageTemp {
                    label: s.label.clone(),
                    temp_c: t,
                }),
                _ => {}
            }
        }
    }
    let (used, total) = ram_gb(proc_root);
    snap.ram.used_gb = used;
    snap.ram.total_gb = total;
    battery(sys_root, &mut snap);
    snap.finalize_missing();
    snap
}

pub fn collect() -> Snapshot {
    collect_from(Path::new("/sys"), Path::new("/proc"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn parses_thinkpad_like_fixture() {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let base = std::env::temp_dir().join(format!("temp-core-test-{}-{n}", std::process::id()));
        let write = |rel: &str, content: &str| {
            let path = base.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        };
        write("sys/class/hwmon/hwmon0/name", "k10temp\n");
        write("sys/class/hwmon/hwmon0/temp1_input", "72500\n");
        write("sys/class/hwmon/hwmon0/temp1_label", "Tctl\n");
        write("sys/class/hwmon/hwmon1/name", "thinkpad\n");
        write("sys/class/hwmon/hwmon1/fan1_input", "3400\n");
        write("sys/class/hwmon/hwmon2/name", "amdgpu\n");
        write("sys/class/hwmon/hwmon2/temp1_input", "61000\n");
        write("sys/class/hwmon/hwmon2/temp1_label", "edge\n");
        write("sys/class/hwmon/hwmon3/name", "nvme\n");
        write("sys/class/hwmon/hwmon3/temp1_input", "44000\n");
        write("sys/class/hwmon/hwmon3/temp1_label", "Composite\n");
        write("sys/class/power_supply/BAT0/type", "Battery\n");
        write("sys/class/power_supply/BAT0/capacity", "81\n");
        write("sys/class/power_supply/BAT0/cycle_count", "412\n");
        write("sys/class/power_supply/BAT0/energy_full", "38500000\n");
        write(
            "sys/class/power_supply/BAT0/energy_full_design",
            "50000000\n",
        );
        write("sys/class/power_supply/BAT0/power_now", "18500000\n");
        write("sys/devices/virtual/dmi/id/product_name", "ThinkPad X395\n");
        write("proc/stat", "cpu  1000 0 1000 8000 200 0 0 0 0 0\n");
        write(
            "proc/meminfo",
            "MemTotal:       16384000 kB\nMemAvailable:    8192000 kB\n",
        );
        let snap = collect_from(&base.join("sys"), &base.join("proc"));
        assert_eq!(snap.device.model.as_deref(), Some("ThinkPad X395"));
        assert!(snap.device.is_laptop);
        assert_eq!(snap.cpu.temp_c, Some(72.5));
        assert_eq!(snap.gpu.temp_c, Some(61.0));
        assert_eq!(snap.fans[0].rpm, 3400);
        assert_eq!(snap.storage[0].temp_c, 44.0);
        assert_eq!(snap.battery.health_pct, Some(77.0));
        assert!(snap.missing.is_empty(), "missing: {:?}", snap.missing);
    }
}
