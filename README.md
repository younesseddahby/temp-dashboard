# temp-dashboard

Thermal + health dashboard for any laptop or desktop, Windows and Linux.
Answers one question in plain words: **"Why is my device hot, loud, or slow?"**

Read-only. Offline. No account. Only real sensors — anything the device
does not expose is shown as missing, never invented.

## What's inside

- `core/` — Rust library: shared snapshot model, plain-language verdict
  engine, history, Used-Laptop Check scoring, Linux sensor backend
  (`/sys/class/hwmon`, thermal, power_supply, `/proc`). Unit-tested.
- `app/` — Tauri 2 desktop app. One UI for both OSes: live cards
  (CPU/GPU/fan/storage/RAM/battery), verdict banner, temperature graph,
  tray temperature, sustained-heat alerts, °C/°F, and the guided
  Used-Laptop Check with a downloadable report.
  - Linux: sensors read directly through `core`.
  - Windows: sensors come from the bundled LibreHardwareMonitor sidecar
    (`spike-windows/`, MPL-2.0), printing the same snapshot JSON.
    CPU/motherboard sensors usually need administrator rights.
- `spike-linux/`, `spike-windows/` — Phase 0 sensor CLIs (zero-crate Rust /
  C#), kept as standalone diagnostics.

## Run it (Linux)

```bash
python3 scripts/make_icon.py
cd app/src-tauri
cargo tauri dev        # needs tauri-cli v2 + webkit2gtk/gtk3 system libs
```

No Tauri handy? Open `app/ui/index.html` in a browser — it runs in a
clearly-labelled demo mode so you can see the design.

## Test

```bash
cd core && cargo test
cd ../spike-linux && cargo test
```

CI builds/tests everything on Linux and Windows runners, including the
Windows sidecar and a Tauri compile check on both OSes. CI runners are
VMs with few real sensors — they prove compilation, real sensor proof
needs real hardware.

## Roadmap

1. **Phase 0** — sensor spike, both OSes print the common model. ✅
2. **Phase 1** — dashboard MVP: cards, graph, verdict, tray, alerts. ✅ code complete, awaiting real-hardware run
3. **Phase 2** — Used-Laptop Check: guided test, score, report export. ✅ code complete
4. **Phase 3** — packaged releases + macOS limited mode + DHB-OS
   inclusion plan. ✅ code complete: tag `v0.2.0` builds AppImage/.deb,
   Windows NSIS and macOS .dmg into a **draft** release for review.
   Fan control deliberately excluded (per-device, can damage hardware).
