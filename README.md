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

## Stack
Rust core + Tauri UI (UI comes in a later phase). Rust gives a small static
binary with no runtime, fast startup and low idle memory. Tauri reuses the
system WebView2, and the window can be closed while the app sits in the tray.

## Build
Needs Rust (rustup, MSVC toolchain) and Visual Studio Build Tools (C++ workload).

```powershell
cargo build --release
cargo test
```

## CLI
```powershell
target\release\gigargb.exe list
target\release\gigargb.exe set --color ff0000                 # all zones, full brightness
target\release\gigargb.exe set --color 00ff00 --zone strip --brightness 50
target\release\gigargb.exe off
target\release\gigargb.exe off --zone fans --dry-run          # print packets, send nothing
```
Zones: `strip` (LED_C, 12V RGB, zone 4), `fans` (D_LED1, ARGB: CPU light + fans, zone 5).

Close OpenRGB and RGB Fusion first. They keep rewriting the controller.
