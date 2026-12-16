# temp-dashboard in DHB-OS

DHB-OS is Debian-based, so temp-dashboard ships as the same `.deb`
the release workflow builds — no separate packaging needed.

Planned inclusion (after the DHB-OS ISO boots and v0.2.0 is proven
on real hardware):
1. Add the release `.deb` to the DHB-OS package list.
2. Install `temp-dashboard.desktop` so it appears in the KDE launcher
   under System / Monitor.
3. Optional: autostart minimized to tray so the temperature is always
   visible — user-toggleable, off by default (light and tight).
