# GigaRGB

Small, reliable RGB controller for a Gigabyte **B450 GAMING X** (ITE IT8297 RGB
controller, USB VID 048D PID 8297). Talks to the controller over USB HID, no
kernel driver. See [GOAL.md](GOAL.md) for scope and [PROTOCOL.md](PROTOCOL.md)
for the packets.

## Layout
- `crates/gigargb-core`: protocol (pure, unit-tested), HID access (allowlist
  only), and `DeviceService`, the single thread that serializes all device access.
  No UI dependencies.
- `crates/gigargb-cli`: the `gigargb` debugging CLI.
- `crates/gigargb-app`: the Tauri app (`ui/` is plain HTML/CSS/JS, no framework).
  Log: `%LOCALAPPDATA%\GigaRGB\gigargb.log`.

## Stack
Rust core + Tauri 2 UI. Rust gives a small static
binary with no runtime, fast startup and low idle memory. Tauri reuses the
system WebView2, and the window can be closed while the app sits in the tray.

## Build
Needs Rust (rustup, MSVC toolchain) and Visual Studio Build Tools (C++ workload).

```powershell
cargo build --release
cargo test
```

## App
```powershell
cargo build --release -p gigargb-app
target\release\gigargb-app.exe
```
One window: zones on the left; effect, color, brightness and speed on the right.
Every change goes to the hardware immediately. Effects run in the controller, so
they keep going after the app is closed.

Tray: closing the window keeps GigaRGB in the tray (the window and WebView2
are fully closed, ~30 MB RAM, no polling). Left-click the icon to open it;
right-click for profiles, "Start with Windows" and Quit. Startup with Windows
uses a per-user `HKCU\...\Run` entry and starts with `--tray` (no window).
After sleep/resume, or when the controller reconnects, the current settings
are re-applied automatically.

Install (portable): copy `target\release\gigargb-app.exe` (and optionally
`gigargb.exe`) to `%LOCALAPPDATA%\Programs\GigaRGB\` and run it from there, so
the startup entry points at a stable path.

Profiles: the bar at the top saves/loads named profiles to
`%APPDATA%\GigaRGB\profiles.json`. The one marked ★ ("Apply at startup") is
written to the hardware when the app starts.

## CLI
```powershell
target\release\gigargb.exe list
target\release\gigargb.exe set --color ff0000                 # all zones, full brightness
target\release\gigargb.exe set --effect breathing --color 0000ff --speed 7
target\release\gigargb.exe set --effect wave --zone fans
target\release\gigargb.exe set --color 00ff00 --zone strip --brightness 50
target\release\gigargb.exe off
target\release\gigargb.exe off --zone fans --dry-run          # print packets, send nothing
target\release\gigargb.exe leds --count 64 --blocks 8 --dry-run  # per-LED test pattern on D_LED1
```
Zones: `strip` (LED_C, 12V RGB, zone 4), `fans` (D_LED1, ARGB: CPU cooler + fans, zone 5).
The cooler and fans are on a splitter and mirror each other, so they are one zone.
After `gigargb leds`, any `set`/`off` (or the app) puts D_LED1 back on built-in effects.

Close OpenRGB and RGB Fusion first. They keep rewriting the controller.
