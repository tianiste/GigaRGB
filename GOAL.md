# Goal: GigaRGB — a small, reliable RGB controller for my Gigabyte PC

## What I want
A lightweight Windows app that controls the RGB lighting on my PC. It replaces
Gigabyte RGB Fusion and OpenRGB. It has to be **simple, fast and never flaky**.
I'd rather have 5 features that always work than 50 that sometimes do.

## My hardware (fill in before starting)
- Motherboard: Gigabyte B450 GAMING X. Check its manual for which LED headers
  it has (12V RGB vs 5V addressable) and the onboard lighting zones; don't assume.
- RGB controller on the board: ITE IT8297, USB VID 048D PID 8297. It shows up
  as two HID collections (COL01, COL02); work out which one takes the RGB
  feature reports before writing anything.
- Keyboard: Razer Huntsman V2 Tenkeyless (USB 1532:026B), wired.
- Mouse: Logitech, wireless via LIGHTSPEED receiver (USB 046D:C539); exact model to confirm.
- Headset: SteelSeries (USB 1038:12AA); not in scope.
- Unknown USB device 23C5:1478; not in scope until identified.
- RAM: skip for now
- GPU: skip for now
- Fans / strips on the LED headers: unknown. Figure it out: read what the
  controller reports about its headers, then confirm with me by lighting one
  header at a time and asking what lit up.
- Windows 11

## Scope, in order (do not start a phase until the previous one works on my PC)
1. **Motherboard lighting only**, over USB HID (no kernel driver needed).
   Detect the controller, set a static color on every zone, turn it off.
2. **Effects:** static, breathing, color cycle, rainbow wave, off. Brightness and
   speed sliders. Use the controller's built-in hardware effects where possible,
   so lighting keeps running when the app is closed.
3. **Per-zone control:** each header/zone listed by name, with its own color/effect,
   and a configurable LED count for ARGB headers.
4. **Profiles:** save/load named profiles, one default applied at startup.
5. **Tray + autostart:** runs from the system tray, starts with Windows,
   re-applies the profile after sleep/resume.
6. **Peripherals**, only after 1–5 work: my own mouse and keyboard over USB HID,
   each added by exact VID/PID to the allowlist (no scanning for "any" mouse or
   keyboard). Keyboard first: Razer Huntsman V2 Tenkeyless (1532:026B). Then the
   mouse behind the Logitech LIGHTSPEED receiver (046D:C539; model to confirm).
   Same rules as the motherboard: research the protocol, show the packets, wait
   for my OK before the first write; Razer Synapse / Logitech G Hub closed.
   Wireless mouse settings are re-applied when it wakes or reconnects.
7. Later, only if 1–6 are rock solid: RAM and GPU (these need SMBus/I2C access;
   use PawnIO, never WinRing0).

## Non-goals
- No game/music sync, screen ambilight, plugins, SDK server, or cloud account.
- No supporting other vendors' hardware "just in case": only devices I own,
  listed in the phases above.
- No telemetry, no network access at all.

## Reliability rules (this is why OpenRGB annoys me)
- Only talk to devices on an explicit allowlist of VID/PID. Never probe or write
  to unknown devices or SMBus addresses.
- Don't poll hardware in a loop. Write when the user changes something, then stay idle.
- One device-access layer that serializes all writes; no two threads touching a device.
- If a device disappears or a write fails: log it, show a clear message, retry
  on reconnect. Never crash, never hang the UI.
- Idle CPU ~0%, RAM under ~50 MB, starts in under 1 second.

## Tech
- Pick a modern stack and justify it briefly. Preferred: Rust core + Tauri UI,
  or C# .NET 8 + WinUI 3. A single installer or portable .exe.
- Keep the hardware protocol code in its own module with no UI dependencies,
  so it can be tested and reused from a CLI.
- Include a tiny CLI (`gigargb set --color ff0000`, `gigargb off`, `gigargb list`)
  for debugging.

## Process
- First: research the HID protocol for my controller (OpenRGB's Gigabyte RGB
  Fusion 2 USB controller source is a good reference for packet formats) and
  write a short PROTOCOL.md with the packets you'll send.
- Before any write to hardware, show me what will be sent and wait for my OK
  the first time.
- Commit after each phase works. Keep a short README with how to build and run.

## UI
- One window. Left: list of zones. Right: color picker, effect dropdown,
  brightness/speed sliders. Top: profile picker. A big "apply to all" button.
- Follows Windows light/dark theme. Changes preview instantly on the hardware.

## Done when
Phases 1–5 work on my PC, survive reboot and sleep/resume, the app has run a
full day in the tray without errors, and I've removed RGB Fusion and OpenRGB.
