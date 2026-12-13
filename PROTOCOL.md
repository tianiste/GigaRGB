# GigaRGB — IT8297 HID protocol (what GigaRGB sends)

Reference: OpenRGB `Controllers/GigabyteRGBFusion2USBController/`
(`GigabyteRGBFusion2USBController.cpp/.h`, `RGBController_GigabyteRGBFusion2USB.cpp`,
`GigabyteFusion2USB_Devices.cpp`). OpenRGB is GPL; GigaRGB re-implements the
packet layout from this spec and copies none of its code.

## 1. Device on this PC (verified 2026-12-13, read-only)

| Item | Value |
|---|---|
| Board (DMI) | Gigabyte `B450 GAMING X`, BIOS F63e |
| USB device | `USB\VID_048D&PID_8297` (ITE IT8297) |
| `COL01` | usage page `0xFF89`, usage `0x10`, feature report 17 bytes. **Not used. Never opened for I/O.** |
| `COL02` | usage page `0xFF89`, usage `0xCC`, feature report **64 bytes**. **This is the RGB interface.** |

GigaRGB will open a device only if **all** of these match: VID `0x048D`, PID `0x8297`,
usage page `0xFF89`, usage `0xCC`. (That's the allowlist; nothing else is opened.)

### 1.1 Controller report (`CC 60`, read 2026-12-13)
```
00 01 00 07 01 00 01 00 00 00 00 00 "IT8297-GIGABYTE V1.0.1.0" …
cal_spare0 00000000  cal_strip0 02 00 01 00  cal_strip1 02 01 00 00
rgb_cali   00 01 02 00  chip_id 00000000  cal_spare1 00000000
```
| Field | Value | Meaning |
|---|---|---|
| byte 0 | `00` | Windows returned 0, not `CC`, in the report-ID slot. Don't validate byte 0. |
| product | `0x01` | |
| device_num | `0` | matches OpenRGB's B450 GAMING X layout |
| strip_detect | `0x07` | bits 0–2 set; meaning unconfirmed, check against zone tests |
| firmware | 1.0.1.0 | |
| ARGB counts | all `0` | enum 0 = 32 LEDs per header (factory default) |
| support_cmd_flag | `0x00` | no persistent-lighting (`CC 47`) or lamp-array support advertised. GigaRGB won't send `CC 47`. |
| cal_strip0 (D_LED1) | `02 00 01` | **GRB** |
| cal_strip1 (D_LED2) | `02 01 00` | **RGB** |
| rgb_cali (mainboard/12V) | `00 01 02` | **BGR** |

## 2. Transport

- Every packet is exactly 64 bytes, sent with `HidD_SetFeature`. Byte 0 is report ID `0xCC`.
- Responses are read with `HidD_GetFeature` (buffer[0] = `0xCC` on input; the device returns `00` there).
- Multi-byte fields are little-endian.
- One device-access thread serializes all writes. No polling.

## 3. Packets

Notation: `CC 60 00` = bytes 0..2, the rest of the 64 bytes are zero.

### 3.1 Read controller info (first thing sent, read-only in effect)
Send `CC 60 00`, then GetFeature → 64-byte `IT8297Report`:

| Offset | Field | Meaning |
|---|---|---|
| 0 | report_id | `0xCC` |
| 1 | product | |
| 2 | device_num | layout selector (B450 GAMING X expects 0) |
| 3 | strip_detect | header/strip detection bits |
| 4–7 | fw_ver | comp0, comp1, revision, fw_id |
| 8 | argb01_count | low nibble D_LED1, high nibble D_LED2 (LED-count enum) |
| 9 | argb23_count | D_LED3 / D_LED4 |
| 10 | argb45_count | ONBOARD1 / ONBOARD2 |
| 11 | support_cmd_flag | bit0 = persistent lighting, bit1 = lamp array |
| 12–39 | str_product[28] | ASCII product string |
| 40–43 | cal_spare0 | |
| 44–47 | cal_strip0 | D_LED1 color-order calibration |
| 48–51 | cal_strip1 | D_LED2 color-order calibration |
| 52–55 | rgb_cali | mainboard/12V color-order calibration |
| 56–59 | chip_id | |
| 60–63 | cal_spare1 | |

Calibration u32 bytes = (blue index, green index, red index, 0), e.g. RGB = `02 01 00 00`,
GRB = `02 00 01 00`. When writing per-LED data: `pkt[off + (cal>>16 & FF)] = R`,
`pkt[off + (cal>>8 & FF)] = G`, `pkt[off + (cal & FF)] = B`. If a calibration reads as 0,
GigaRGB falls back to RGB order and logs a warning.

### 3.2 Effect packet (static / breathing / cycle / off), one per zone
| Offset | Field | Value |
|---|---|---|
| 0 | report id | `CC` |
| 1 | header | `0x20 + zone` (zone 0–7) |
| 2–5 | zone mask u32 | `1 << zone` |
| 6–10 | zone1 / reserved | 0 |
| 11 | effect_type | see below |
| 12 | max_brightness | 0–255 |
| 13 | min_brightness | 0 |
| 14–17 | color0 u32 | color, byte order to confirm on hardware (see §5) |
| 18–21 | color1 | 0 |
| 22–29 | period0..3 u16 | ms |
| 30–33 | effect_param0..3 | |
| 34–63 | padding | 0 |

Effect types: `0` off, `1` static, `2` pulse (breathing), `3` flash, `4` color cycle,
`6` wave (rainbow), `8` random. Speed `s` 0–9 (0 = fastest):
- breathing: period0 = period1 = `s<=6 ? 400+100s : 1000+200(s-6)`, period2 = 200
- color cycle: period0 = `300+100s (+1300(s-8) if s>8)`, period1 = period0−200, param0 = 7
- wave: period0 = `((s+1)²+(s+1)+10)*5/2`, param0 = 7, param1 = 1

### 3.3 Apply (commit effects)
`CC 28 FF 00`: apply all zones. Sent once after a batch of effect packets.

### 3.4 Addressable headers (phase 3)
- LED count: `CC 34 b2 b3 b4`, `b2 = (D_LED2<<4)|D_LED1`; enum 0=32, 1=64, 2=256, 3=512, 4=1024.
  Sent only when it changes.
- Effect-disable mask: `CC 32 mask 00` (D_LED1 = 0x01, D_LED2 = 0x02), then wait 50 ms.
- Per-LED data: `CC hdr off_lo off_hi count rgb×19`, hdr `0x58` D_LED1 / `0x59` D_LED2,
  off = led_index×3, count = leds×3 (max 57 bytes per packet).
- For hardware effects on D_LED headers the 0x20+zone effect packet is used
  (D_LED1 = zone 5, D_LED2 = zone 6), so lighting persists with the app closed.

### 3.5 Never sent by GigaRGB
- `CC 33` (calibration write) and `CC 5E` (save to flash): these change controller
  NVRAM. They are out of scope.
- `CC 47` (persistent mode) only after testing and with your OK.
- Gen2 scan opcodes (`0x38..0x3F`).

## 4. Zones on B450 GAMING X

**Verified on this PC (2026-12-13)** with three bit-pattern tests (zones with bit 0, bit 1, bit 2
set lit red, the user reporting what lit each time; zone 1 alone lit nothing):

| Zone | Header (OpenRGB name) | What's on it | Result |
|---|---|---|---|
| 4 | `LED_C` (12V RGB) | the RGB strip | lit in test 3 only → 0b100 |
| 5 | `D_LED1` (5V ARGB) | CPU-area light + all fans | lit in tests 1 and 3 → 0b101 |
| 0–3, 6, 7 | — | nothing visible | never lit alone; 1, 2, 3, 6, 7 explicitly ruled out |

GigaRGB phase 1 writes zones **4 and 5** only. OpenRGB's "LED_CPU = zone 1" doesn't apply to this
board: the CPU-area light is on D_LED1 (most likely the cooler, chained with the fans).
The board manual couldn't be read (Gigabyte's site blocks fetches; the PDF is over the fetch limit).
A web search confirms the board has `D_LED1` and `LED_C`.

## 5. Settled / open questions
1. ~~color0 byte order~~ **Settled:** color0 = `0x00RRGGBB` little-endian, i.e. bytes 14–17 =
   `BB GG RR 00`. Red (`00 00 FF 00`) showed red on both zone 4 and zone 5.
2. ~~Which zones light~~ **Settled:** see §4.
3. Open (phase 3): LED count on D_LED1. The controller reports the default enum 0 (32 LEDs).
   The real count gets measured with per-LED writes later.

### Test log
- 2026-12-13 step B (zone 1 static red + apply): device accepted both packets, **nothing visibly
  changed**. OpenRGB (process + `OpenRGB` service) and RGBFusion were running at the time and may
  have been overriding the controller, so this result doesn't tell us anything yet. Retest with both stopped.
- 2026-12-13 step B retried with OpenRGB + RGBFusion stopped: accepted, **still nothing visible**.
  Zone 1 most likely has no LEDs on this board (OpenRGB's "LED_CPU" label may be wrong for it).
  Next: all zones 0–7 static white at once, then narrow down.
- 2026-12-13 all zones 0–7 static white + apply: **something lit up**, so effect packets + `CC 28 FF 00`
  do work on this controller. User report: **CPU area, all strips and all fans** lit white.
  Zone 1 alone (red) showed nothing, so the CPU-area light isn't zone 1.
- 2026-12-13 all zones 0–7 off (effect_type 0, color 0) + apply: sent at user's request.
  Next: halve the zones to map CPU / strips / fans to zone numbers.
- 2026-12-13 test 1 (zones 1,3,5,7 red): CPU light + fans lit **red**, strip off.
- 2026-12-13 test 2 (zones 2,3,6,7 red): nothing lit.
- 2026-12-13 test 3 (zones 4–7 red): CPU light, fans and strip all lit. → map in §4.
- 2026-12-13 `gigargb set --color 00ff00` / `gigargb off` (new Rust code): all green, then all off. Phase 1 OK.
- 2026-12-13 breathing blue, speed 5, strip + fans: **confirmed breathing**, kept running after the CLI exited.
- 2026-12-13 color cycle, speed 5: sent and accepted; not visually confirmed (user turned it off).
  Rainbow wave: not sent yet. Both get checked from the UI.
- 2026-12-13 app window (Phase 2): user confirmed static, breathing, color cycle, rainbow wave
  (incl. wave on D_LED1), brightness/speed sliders and "apply to all" all work.
- 2026-12-13 per-LED on D_LED1: `CC 34 01 00 00`, `CC 32 01 00` (+50 ms), 4× `CC 58` (64 LEDs,
  blocks of 8, GRB). **Works:** static color blocks across the cooler and fans; strip unaffected.
  No `CC 28` apply needed for per-LED data.
- 2026-12-13 blocks test: every device on D_LED1 showed red/green/blue/yellow; LEDs 0–3 only lit a
  red section on **every** device → cooler + fans are on a **splitter** (parallel, mirrored data),
  each device ≤ 32 LEDs. D_LED1 can't be split into per-device zones in software.
- 2026-12-13 app sends `CC 32 00` (+50 ms) before its first effect on each connection: fans came
  back from per-LED mode to the chosen effect.

## 6. First writes (need your OK)
Step A, read-only query (the device's state doesn't change):
```
SetFeature: CC 60 00 00 … 00   (64 bytes)
GetFeature: 64 bytes → decode table §3.1
```
Step B, set zone 1 (LED_CPU) static red at full brightness, then apply:
```
CC 21 02 00 00 00 00 00 00 00 00 01 FF 00 00 00 FF 00 …(zeros)
   ^hdr ^mask=zone1   ^reserved     ^static ^bright ^min ^color0 = 0x00FF0000 LE (bytes B,G,R,0) = red
; if a color other than red lights up, color0 order is different, and §5.1 gets updated
CC 28 FF 00 …
```
Step C, off: same packet with effect_type `00`, then `CC 28 FF 00`.
