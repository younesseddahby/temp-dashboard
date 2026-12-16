//! Used-Laptop Check scoring (Phase 2).
//!
//! Input: snapshots collected during the guided test
//! (idle -> load -> cool-down). Output: a simple score and a verdict
//! a buyer/seller can share. Scoring is transparent and rule-based.

use crate::Snapshot;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct CheckReport {
    pub score: u32, // 0-100
    pub grade: String,
    pub max_cpu_temp_c: Option<f64>,
    pub idle_cpu_temp_c: Option<f64>,
    pub max_fan_rpm: Option<u64>,
    pub battery_health_pct: Option<f64>,
    pub battery_cycles: Option<u64>,
    pub max_storage_temp_c: Option<f64>,
    pub notes: Vec<String>,
}

pub fn score_check(samples: &[Snapshot]) -> CheckReport {
    let mut notes = Vec::new();
    let mut score: i32 = 100;

    let max_cpu = samples
        .iter()
        .filter_map(|s| s.cpu.temp_c)
        .fold(None::<f64>, |a, t| Some(a.map_or(t, |x| x.max(t))));
    // idle = coolest sample in the first fifth of the test
    let idle_window = (samples.len() / 5).max(1);
    let idle_cpu = samples
        .iter()
        .take(idle_window)
        .filter_map(|s| s.cpu.temp_c)
        .fold(None::<f64>, |a, t| Some(a.map_or(t, |x| x.min(t))));
    let max_fan = samples.iter().filter_map(|s| s.max_fan_rpm()).max();
    let last = samples.last();
    let battery_health = last.and_then(|s| s.battery.health_pct);
    let battery_cycles = last.and_then(|s| s.battery.cycles);
    let max_storage = samples
        .iter()
        .flat_map(|s| s.storage.iter().map(|x| x.temp_c))
        .fold(None::<f64>, |a, t| Some(a.map_or(t, |x| x.max(t))));

    match max_cpu {
        Some(t) if t >= 97.0 => {
            score -= 35;
            notes.push(format!("CPU hit {t:.0}°C under load — throttling territory, cooling needs work (dust/paste/fan)."));
        }
        Some(t) if t >= 92.0 => {
            score -= 20;
            notes.push(format!(
                "CPU peaked at {t:.0}°C — hot; budget for a clean + repaste."
            ));
        }
        Some(t) if t >= 85.0 => {
            score -= 8;
            notes.push(format!(
                "CPU peaked at {t:.0}°C — warm but acceptable for a thin laptop."
            ));
        }
        Some(t) => notes.push(format!(
            "CPU peaked at {t:.0}°C — cooling is doing its job."
        )),
        None => {
            score -= 15;
            notes.push(
                "CPU temperature was not exposed during the test — thermal state unverified."
                    .into(),
            );
        }
    }

    if let Some(t) = idle_cpu {
        if t >= 65.0 {
            score -= 10;
            notes.push(format!(
                "Idle CPU temp {t:.0}°C is high — background load or weak cooling."
            ));
        }
    }

    match battery_health {
        Some(h) if h < 70.0 => {
            score -= 25;
            notes.push(format!(
                "Battery health {h:.0}% — worn out, price in a replacement."
            ));
        }
        Some(h) if h < 80.0 => {
            score -= 12;
            notes.push(format!("Battery health {h:.0}% — noticeable wear."));
        }
        Some(h) => notes.push(format!("Battery health {h:.0}% — good.")),
        None => notes.push("Battery health not exposed — check it manually before buying.".into()),
    }

    if let Some(c) = battery_cycles {
        if c > 800 {
            score -= 8;
            notes.push(format!("Battery has {c} cycles — heavily used."));
        }
    }

    if let Some(t) = max_storage {
        if t >= 70.0 {
            score -= 10;
            notes.push(format!(
                "Storage reached {t:.0}°C — hot SSD, check airflow/pad."
            ));
        }
    }

    if max_fan.is_none() {
        notes.push(
            "Fan RPM not exposed — listen for grinding/rattling during the load phase.".into(),
        );
    }

    let score = score.clamp(0, 100) as u32;
    let grade = match score {
        85..=100 => "Cool & healthy",
        65..=84 => "Normal wear",
        45..=64 => "Runs hot / worn — negotiate",
        _ => "Walk away unless very cheap",
    }
    .to_string();

    CheckReport {
        score,
        grade,
        max_cpu_temp_c: max_cpu,
        idle_cpu_temp_c: idle_cpu,
        max_fan_rpm: max_fan,
        battery_health_pct: battery_health,
        battery_cycles,
        max_storage_temp_c: max_storage,
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    fn sample(cpu: f64, health: f64) -> Snapshot {
        let mut s = Snapshot::default();
        s.cpu.temp_c = Some(cpu);
        s.battery.health_pct = Some(health);
        s.fans.push(Fan {
            label: "fan".into(),
            rpm: 4000,
        });
        s
    }

    #[test]
    fn healthy_laptop_scores_high() {
        let samples: Vec<Snapshot> = (0..30)
            .map(|i| sample(if i < 6 { 45.0 } else { 78.0 }, 92.0))
            .collect();
        let r = score_check(&samples);
        assert!(r.score >= 85, "score {}", r.score);
        assert_eq!(r.grade, "Cool & healthy");
    }

    #[test]
    fn hot_worn_laptop_scores_low() {
        let samples: Vec<Snapshot> = (0..30)
            .map(|i| sample(if i < 6 { 70.0 } else { 99.0 }, 61.0))
            .collect();
        let r = score_check(&samples);
        assert!(r.score < 45, "score {}", r.score);
    }
}
