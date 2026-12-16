//! Plain-language diagnosis. Pure rules over snapshot history,
//! unit-tested with fake data. No AI, no guessing beyond the rules.

use crate::Snapshot;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Warn,
    Danger,
    Info,
}

#[derive(Debug, Clone, Serialize)]
pub struct Verdict {
    pub level: Level,
    pub title: String,
    pub detail: String,
}

fn v(level: Level, title: &str, detail: String) -> Verdict {
    Verdict {
        level,
        title: title.to_string(),
        detail,
    }
}

/// Diagnose from the latest snapshot plus recent history (oldest first).
/// `history` should cover roughly the last 1-5 minutes when available.
pub fn diagnose(latest: &Snapshot, history: &[Snapshot]) -> Vec<Verdict> {
    let mut out = Vec::new();
    let cpu = latest.cpu.temp_c;
    let load = latest.cpu.load_pct.unwrap_or(0.0);
    let fan = latest.max_fan_rpm();

    // Sustained heat: fraction of history at/above 90°C
    let hot_samples: Vec<&Snapshot> = history
        .iter()
        .filter(|s| s.cpu.temp_c.map_or(false, |t| t >= 90.0))
        .collect();
    let sustained_hot = history.len() >= 10 && hot_samples.len() * 2 >= history.len();

    if let Some(t) = cpu {
        if t >= 95.0 {
            out.push(v(
                Level::Danger,
                "CPU is overheating",
                format!(
                    "{t:.0}°C is at the throttling zone. The CPU is likely slowing itself down to survive. Check dust, thermal paste and fan health."
                ),
            ));
        } else if sustained_hot && load < 50.0 {
            out.push(v(
                Level::Danger,
                "Hot even without heavy load",
                format!(
                    "CPU stayed ≥90°C while load is only {load:.0}%. That points to cooling: dust, dried thermal paste, or a weak fan."
                ),
            ));
        } else if t >= 90.0 {
            out.push(v(
                Level::Warn,
                "CPU running hot",
                format!("{t:.0}°C under {load:.0}% load. Normal for short bursts, a problem if it stays here."),
            ));
        } else if t >= 80.0 && load >= 70.0 {
            out.push(v(
                Level::Info,
                "Hot under load, expected",
                format!("{t:.0}°C at {load:.0}% load is normal hard work for a laptop CPU."),
            ));
        } else if t <= 65.0 && load < 30.0 {
            out.push(v(
                Level::Ok,
                "Thermals look healthy",
                format!("CPU at {t:.0}°C with light load. Nothing to fix."),
            ));
        }
    } else {
        out.push(v(
            Level::Info,
            "CPU temperature not exposed",
            "This device/OS does not expose a CPU temperature sensor to us, so no thermal verdict is possible. On Windows, running as administrator usually unlocks it.".into(),
        ));
    }

    if let (Some(t), Some(rpm)) = (cpu, fan) {
        if rpm >= 4500 && t < 75.0 {
            out.push(v(
                Level::Info,
                "Fan loud but temps fine",
                format!("Fan at {rpm} RPM while CPU is {t:.0}°C — that is an aggressive fan curve, not danger."),
            ));
        }
        if rpm == 0 && t >= 80.0 {
            out.push(v(
                Level::Danger,
                "Fan not spinning while hot",
                format!(
                    "CPU at {t:.0}°C and fan reports 0 RPM. Stop heavy work and check the fan."
                ),
            ));
        }
    }

    if let Some(health) = latest.battery.health_pct {
        if health < 70.0 {
            out.push(v(
                Level::Warn,
                "Battery is worn out",
                format!("Battery health {health:.0}%. Expect much shorter runtime; replacement is the fix, not settings."),
            ));
        } else if health < 80.0 {
            out.push(v(
                Level::Info,
                "Battery showing wear",
                format!("Battery health {health:.0}%. Normal for an older laptop, plan a replacement eventually."),
            ));
        }
    }

    for s in &latest.storage {
        if s.temp_c >= 70.0 {
            out.push(v(
                Level::Warn,
                "Storage running hot",
                format!(
                    "{} at {:.0}°C. SSDs throttle and age faster at this temperature.",
                    s.label, s.temp_c
                ),
            ));
        }
    }

    if let Some(g) = latest.gpu.temp_c {
        if g >= 90.0 {
            out.push(v(
                Level::Warn,
                "GPU running hot",
                format!("GPU at {g:.0}°C. Check airflow and dust, especially on gaming laptops."),
            ));
        }
    }

    if out.is_empty() {
        out.push(v(
            Level::Ok,
            "Nothing alarming",
            "All exposed sensors are in normal ranges.".into(),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    fn snap(cpu_temp: Option<f64>, load: f64) -> Snapshot {
        let mut s = Snapshot::default();
        s.cpu.temp_c = cpu_temp;
        s.cpu.load_pct = Some(load);
        s
    }

    #[test]
    fn overheating_is_danger() {
        let verdicts = diagnose(&snap(Some(97.0), 90.0), &[]);
        assert_eq!(verdicts[0].level, Level::Danger);
    }

    #[test]
    fn sustained_hot_at_low_load_blames_cooling() {
        let history: Vec<Snapshot> = (0..20).map(|_| snap(Some(92.0), 20.0)).collect();
        let verdicts = diagnose(&snap(Some(92.0), 20.0), &history);
        assert!(verdicts
            .iter()
            .any(|x| x.title.contains("without heavy load")));
    }

    #[test]
    fn healthy_idle_is_ok() {
        let verdicts = diagnose(&snap(Some(48.0), 5.0), &[]);
        assert_eq!(verdicts[0].level, Level::Ok);
    }

    #[test]
    fn missing_cpu_temp_is_honest() {
        let verdicts = diagnose(&snap(None, 5.0), &[]);
        assert!(verdicts[0].title.contains("not exposed"));
    }

    #[test]
    fn worn_battery_warns() {
        let mut s = snap(Some(50.0), 5.0);
        s.battery.health_pct = Some(62.0);
        let verdicts = diagnose(&s, &[]);
        assert!(verdicts.iter().any(|x| x.title.contains("worn out")));
    }
}
