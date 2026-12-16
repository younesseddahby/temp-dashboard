// temp-dashboard — Tauri shell.
// Linux: sensors read directly via temp-core.
// Windows: sensors come from the bundled LibreHardwareMonitor sidecar
// (thermal-sensors.exe), which prints the same Snapshot JSON.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use std::sync::Mutex;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager, State,
};
use temp_core::{check, history::History, verdict, Snapshot};

struct AppState {
    history: Mutex<History>,
}

#[derive(Serialize)]
struct StatePayload {
    snapshot: Snapshot,
    verdicts: Vec<verdict::Verdict>,
    cpu_series: Vec<Option<f64>>,
}

fn collect_snapshot() -> Snapshot {
    #[cfg(target_os = "linux")]
    {
        temp_core::linux::collect()
    }
    #[cfg(target_os = "windows")]
    {
        windows_snapshot()
    }
    #[cfg(target_os = "macos")]
    {
        temp_core::macos::collect()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let mut s = Snapshot::default();
        s.device.os = std::env::consts::OS.to_string();
        s.finalize_missing();
        s
    }
}

#[cfg(target_os = "windows")]
fn windows_snapshot() -> Snapshot {
    // Sidecar sits next to the app executable when bundled.
    let exe = std::env::current_exe().unwrap_or_default();
    let sidecar = exe
        .parent()
        .map(|d| d.join("thermal-sensors.exe"))
        .unwrap_or_default();
    let output = std::process::Command::new(&sidecar).output();
    if let Ok(out) = output {
        if let Ok(text) = String::from_utf8(out.stdout) {
            if let Some(line) = text.lines().next() {
                if let Ok(snap) = serde_json::from_str::<Snapshot>(line) {
                    return snap;
                }
            }
        }
    }
    let mut s = Snapshot::default();
    s.device.os = "windows".to_string();
    s.finalize_missing();
    s
}

#[tauri::command]
fn get_state(state: State<AppState>) -> StatePayload {
    let snap = collect_snapshot();
    let mut history = state.history.lock().unwrap();
    history.push(snap.clone());
    let past = history.as_slice();
    StatePayload {
        verdicts: verdict::diagnose(&snap, &past),
        cpu_series: history.cpu_temp_series(),
        snapshot: snap,
    }
}

#[tauri::command]
fn score_check(samples: Vec<Snapshot>) -> check::CheckReport {
    check::score_check(&samples)
}

#[tauri::command]
fn set_tray_temp(app: tauri::AppHandle, temp_c: f64) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_title(Some(format!("{temp_c:.0}°C")));
        let _ = tray.set_tooltip(Some(format!("temp-dashboard — CPU {temp_c:.0}°C")));
    }
}

fn main() {
    tauri::Builder::default()
        .manage(AppState {
            history: Mutex::new(History::new(1800)),
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            score_check,
            set_tray_temp
        ])
        .setup(|app| {
            let show = MenuItem::with_id(app, "show", "Show temp-dashboard", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let icon = app
                .default_window_icon()
                .cloned()
                .expect("bundled icon missing — run scripts/make_icon.py");
            TrayIconBuilder::with_id("main-tray")
                .icon(icon)
                .menu(&menu)
                .tooltip("temp-dashboard")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running temp-dashboard");
}
