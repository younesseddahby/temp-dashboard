//! Phase 0 sensor spike — Linux backend.
//!
//! Reads real sensors from /sys (hwmon, thermal, power_supply) and /proc,
//! prints ONE JSON snapshot in the common model shared with the Windows
//! backend. Read-only. Zero external crates.
//!
//! Usage:
//!   thermal-spike-linux              one snapshot, then exit
//!   thermal-spike-linux --watch 1    snapshot every 1s (JSON lines)
//!   thermal-spike-linux --sys-root tests/fixtures/sys   (testing)

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Default, Debug)]
struct Snapshot {
    model: Option<String>,
    is_laptop: bool,
    cpu_temp_c: Option<f64>,
    cpu_load_pct: Option<f64>,
    gpu_name: Option<String>,
    gpu_temp_c: Option<f64>,
    fans: Vec<(String, u64)>,
    storage: Vec<(String, f64)>,
    ram_used_gb: Option<f64>,
    ram_total_gb: Option<f64>,
    battery_charge_pct: Option<f64>,
    battery_health_pct: Option<f64>,
    battery_cycles: Option<u64>,
    battery_watts: Option<f64>,
    missing: Vec<&'static str>,
}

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
        snap.is_laptop = true;
        snap.battery_charge_pct = read_f64(&dir.join("capacity"));
        snap.battery_cycles = read_u64(&dir.join("cycle_count"));
        // health = full / design, energy_* (µWh) preferred, charge_* (µAh) fallback
        let full =
            read_f64(&dir.join("energy_full")).or_else(|| read_f64(&dir.join("charge_full")));
        let design = read_f64(&dir.join("energy_full_design"))
            .or_else(|| read_f64(&dir.join("charge_full_design")));
        if let (Some(f), Some(d)) = (full, design) {
            if d > 0.0 {
                snap.battery_health_pct = Some((f / d * 100.0).clamp(0.0, 100.0));
            }
        }
        // power_now is µW
        snap.battery_watts = read_f64(&dir.join("power_now")).map(|uw| uw / 1_000_000.0);
        return;
    }
}

fn collect(sys_root: &Path, proc_root: &Path) -> Snapshot {
    let mut snap = Snapshot::default();
    snap.model =
        read_trim(&sys_root.join("devices/virtual/dmi/id/product_name")).filter(|m| !m.is_empty());

    let sensors = scan_hwmon(sys_root);
    snap.cpu_temp_c = pick_cpu_temp(&sensors, sys_root);
    snap.cpu_load_pct = cpu_load_pct(proc_root);

    for s in &sensors {
        if let Some(rpm) = s.fan_rpm {
            snap.fans.push((s.label.clone(), rpm));
        }
        if let Some(t) = s.temp_c {
            match s.chip.as_str() {
                "amdgpu" | "nouveau" | "i915" | "xe" => {
                    if snap.gpu_temp_c.is_none() || s.label == "edge" {
                        snap.gpu_temp_c = Some(t);
                        snap.gpu_name = Some(s.chip.clone());
                    }
                }
                "nvme" => snap.storage.push((s.label.clone(), t)),
                _ => {}
            }
        }
    }

    let (used, total) = ram_gb(proc_root);
    snap.ram_used_gb = used;
    snap.ram_total_gb = total;

    battery(sys_root, &mut snap);

    if snap.cpu_temp_c.is_none() {
        snap.missing.push("cpu_temp");
    }
    if snap.gpu_temp_c.is_none() {
        snap.missing.push("gpu_temp");
    }
    if snap.fans.is_empty() {
        snap.missing.push("fan_rpm");
    }
    if snap.storage.is_empty() {
        snap.missing.push("storage_temp");
    }
    if snap.battery_health_pct.is_none() {
        snap.missing.push("battery_health");
    }
    snap
}

// ---- minimal JSON writing (no serde in the spike) ----

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn opt_num(v: Option<f64>) -> String {
    match v {
        Some(n) => format!("{n:.1}"),
        None => "null".into(),
    }
}

fn opt_str(v: &Option<String>) -> String {
    match v {
        Some(s) => format!("\"{}\"", esc(s)),
        None => "null".into(),
    }
}

fn to_json(snap: &Snapshot) -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let fans: Vec<String> = snap
        .fans
        .iter()
        .map(|(label, rpm)| format!("{{\"label\":\"{}\",\"rpm\":{rpm}}}", esc(label)))
        .collect();
    let storage: Vec<String> = snap
        .storage
        .iter()
        .map(|(label, t)| format!("{{\"label\":\"{}\",\"temp_c\":{t:.1}}}", esc(label)))
        .collect();
    let missing: Vec<String> = snap.missing.iter().map(|m| format!("\"{m}\"")).collect();
    format!(
        "{{\"timestamp\":{ts},\"device\":{{\"model\":{},\"os\":\"linux\",\"is_laptop\":{}}},\
         \"cpu\":{{\"temp_c\":{},\"load_pct\":{}}},\
         \"gpu\":{{\"name\":{},\"temp_c\":{}}},\
         \"fans\":[{}],\"storage\":[{}],\
         \"ram\":{{\"used_gb\":{},\"total_gb\":{}}},\
         \"battery\":{{\"charge_pct\":{},\"health_pct\":{},\"cycles\":{},\"watts\":{}}},\
         \"missing\":[{}]}}",
        opt_str(&snap.model),
        snap.is_laptop,
        opt_num(snap.cpu_temp_c),
        opt_num(snap.cpu_load_pct),
        opt_str(&snap.gpu_name),
        opt_num(snap.gpu_temp_c),
        fans.join(","),
        storage.join(","),
        opt_num(snap.ram_used_gb),
        opt_num(snap.ram_total_gb),
        opt_num(snap.battery_charge_pct),
        opt_num(snap.battery_health_pct),
        snap.battery_cycles
            .map(|c| c.to_string())
            .unwrap_or_else(|| "null".into()),
        opt_num(snap.battery_watts),
        missing.join(","),
    )
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut sys_root = PathBuf::from("/sys");
    let mut proc_root = PathBuf::from("/proc");
    let mut watch_secs: Option<u64> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--sys-root" if i + 1 < args.len() => {
                sys_root = PathBuf::from(&args[i + 1]);
                // fixture layout: <root>/sys and <root>/proc side by side,
                // or sys root given directly with proc beside it
                if let Some(parent) = sys_root.parent() {
                    let p = parent.join("proc");
                    if p.exists() {
                        proc_root = p;
                    }
                }
                i += 2;
            }
            "--watch" if i + 1 < args.len() => {
                watch_secs = args[i + 1].parse().ok();
                i += 2;
            }
            _ => i += 1,
        }
    }

    loop {
        let snap = collect(&sys_root, &proc_root);
        println!("{}", to_json(&snap));
        match watch_secs {
            Some(secs) => std::thread::sleep(Duration::from_secs(secs.max(1))),
            None => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    /// Build a fake /sys + /proc tree resembling a Ryzen ThinkPad on Arch.
    fn fixture() -> (PathBuf, PathBuf) {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let base =
            std::env::temp_dir().join(format!("thermal-spike-test-{}-{n}", std::process::id()));
        let sys = base.join("sys");
        let proc_ = base.join("proc");
        let write = |rel: &str, content: &str| {
            let path = base.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        };
        // k10temp CPU sensor: Tctl 72.5°C
        write("sys/class/hwmon/hwmon0/name", "k10temp\n");
        write("sys/class/hwmon/hwmon0/temp1_input", "72500\n");
        write("sys/class/hwmon/hwmon0/temp1_label", "Tctl\n");
        // thinkpad fan 3400 rpm
        write("sys/class/hwmon/hwmon1/name", "thinkpad\n");
        write("sys/class/hwmon/hwmon1/fan1_input", "3400\n");
        write("sys/class/hwmon/hwmon1/temp1_input", "68000\n");
        write("sys/class/hwmon/hwmon1/temp1_label", "CPU\n");
        // amdgpu edge 61°C, nvme 44°C
        write("sys/class/hwmon/hwmon2/name", "amdgpu\n");
        write("sys/class/hwmon/hwmon2/temp1_input", "61000\n");
        write("sys/class/hwmon/hwmon2/temp1_label", "edge\n");
        write("sys/class/hwmon/hwmon3/name", "nvme\n");
        write("sys/class/hwmon/hwmon3/temp1_input", "44000\n");
        write("sys/class/hwmon/hwmon3/temp1_label", "Composite\n");
        // battery: 77% health, 412 cycles, 81% charge, 18.5W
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
        (sys, proc_)
    }

    #[test]
    fn parses_thinkpad_like_fixture() {
        let (sys, proc_) = fixture();
        let snap = collect(&sys, &proc_);
        assert_eq!(snap.model.as_deref(), Some("ThinkPad X395"));
        assert!(snap.is_laptop);
        assert_eq!(snap.cpu_temp_c, Some(72.5)); // Tctl preferred over thinkpad CPU
        assert_eq!(snap.gpu_temp_c, Some(61.0));
        assert_eq!(snap.fans.len(), 1);
        assert_eq!(snap.fans[0].1, 3400);
        assert_eq!(snap.storage.len(), 1);
        assert_eq!(snap.storage[0].1, 44.0);
        assert_eq!(snap.battery_health_pct, Some(77.0));
        assert_eq!(snap.battery_cycles, Some(412));
        assert_eq!(snap.battery_charge_pct, Some(81.0));
        assert_eq!(snap.battery_watts, Some(18.5));
        assert!(snap.missing.is_empty(), "missing: {:?}", snap.missing);
        let json = to_json(&snap);
        assert!(json.contains("\"os\":\"linux\""));
        assert!(json.contains("\"temp_c\":72.5"));
    }

    #[test]
    fn empty_sys_reports_missing_honestly() {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let base =
            std::env::temp_dir().join(format!("thermal-spike-empty-{}-{n}", std::process::id()));
        let sys = base.join("sys");
        let proc_ = base.join("proc");
        fs::create_dir_all(&sys).unwrap();
        fs::create_dir_all(&proc_).unwrap();
        fs::write(proc_.join("stat"), "cpu  1 0 1 8 0 0 0 0 0 0\n").unwrap();
        fs::write(
            proc_.join("meminfo"),
            "MemTotal: 1024000 kB\nMemAvailable: 512000 kB\n",
        )
        .unwrap();
        let snap = collect(&sys, &proc_);
        assert_eq!(snap.cpu_temp_c, None);
        assert!(snap.missing.contains(&"cpu_temp"));
        assert!(snap.missing.contains(&"fan_rpm"));
        assert!(snap.missing.contains(&"battery_health"));
    }
}
