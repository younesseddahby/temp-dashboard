# Changelog

## v0.2.0 — first packaged release (draft)

- Dashboard: live CPU/GPU/fan/storage/RAM/battery cards, temperature
  graph, tray temperature, sustained-heat alerts, °C/°F toggle.
- Plain-language verdicts: overheating, hot-at-low-load cooling blame,
  loud-fan-but-fine, worn battery, hot SSD/GPU, honest "not exposed".
- Used-Laptop Check: guided idle → load → cool-down test, 0–100 score,
  grade, downloadable HTML report.
- Linux backend (hwmon/thermal/power_supply), Windows backend
  (LibreHardwareMonitor sidecar), macOS limited mode (public APIs only).
- Read-only, offline, no account. No fan control.
