# Logitech G502 LIGHTSPEED — lighting protocol

Status: **research only, nothing sent yet.** Source: OpenRGB
`Controllers/LogitechController/LogitechProtocolCommon.{h,cpp}` (GPL-2.0, read for
the protocol only, no code copied) plus a read-only scan of this PC.

## 1. Device on this PC

The mouse is wireless; everything goes through the LIGHTSPEED receiver
**USB 046D:C539**. The mouse itself is never opened directly.

Receiver HID collections (read with zero-access opens, 2026-12-13):

| Collection | Usage page / usage | In / out | Role |
|---|---|---|---|
| MI_00 | keyboard | — | typing (never touched) |
| MI_01 COL01–04 | 0001/02, 000C/01, 0001/80, FFBC/88 | in only | mouse input (never touched) |
| MI_02 COL01 | FF00/01 | 7 / 7 | HID++ short (report 0x10) |
| **MI_02 COL02** | **FF00/02** | **20 / 20** | **HID++ long (report 0x11) — the only one GigaRGB writes** |
| MI_02 COL03 | FF00/04 | 32 / 32 | DJ reports (never touched) |

**Allowlist:** VID 046D, PID C539, `MI_02`, usage page FF00, usage 02, output
length 20. Nothing else.

## 2. Message format (HID++ 2.0, long)

Output report, 20 bytes, written with `WriteFile` (not a feature report):

| Byte | Meaning |
|---|---|
| 0 | report ID `0x11` |
| 1 | device index: **`0x01`** = first paired device (to verify) |
| 2 | feature index (looked up at runtime, never hard-coded) |
| 3 | function `<< 4` \| software ID (GigaRGB uses SW ID `0x1`, like OpenRGB) |
| 4–19 | parameters |

The answer arrives as an input report on the same collection with the same
bytes 1–3. An error answer has byte 2 = `0xFF` and the error code in byte 5;
`0x09` there means the mouse is asleep/off.

Responses are read with `ReadFile` and a timeout (OpenRGB: 300 ms). Other
traffic on the collection (e.g. G HUB or the Logitech LampArray service) may
interleave, so only an answer with matching bytes 1–3 counts.

## 3. Discovery (all read-only)

1. **Root.GetFeature** (feature index 0, function 0):
   `11 01 00 01 80 70 00 …` → answer byte 4 = index of feature `0x8070`
   (RGB Effects), 0 if absent. If absent, try `0x8071`.
2. **RGB Effects GetInfo** (function 0x00): number of lighting zones.
3. **GetZoneInfo** (function 0x10, param zone): zone location + effect count.
4. **GetEffectInfo** (function 0x20, params zone, effect): effect ID
   (`0000` off, `0001` static, `0003` spectrum, `0004` wave, `000A` breathing)
   and default speed.

The G502 is expected to have 2 zones (primary/DPI and logo); to verify.

## 4. Setting an effect (feature 0x8070, function 0x30 = SetEffect)

```
11 01 <idx> 31  <zone> <effect#> RR GG BB  p5 p6 p7 p8 p9  00 00  <persist> 00 00 00
```
- `effect#` is the effect's **position in the zone's effect list** from step 4,
  not its ID.
- Static: no extra params.
- Breathing: p5 p6 = period in ms (big endian), p8 = brightness 1–100.
- Spectrum: p7 p8 = period in ms, p9 = brightness 1–100.
- `persist` (param 12) = `00` on 0x8070.

Before effects stick, OpenRGB doesn't need software-control mode for hardware
effects; `SetSwControl` (function 0x80) is only for per-frame direct mode,
which GigaRGB won't use.

## 5. Conflicts

- **Logitech LampArray Service** is running and the receiver exposes
  LampArray devices: Windows Dynamic Lighting / that service may repaint the
  mouse after GigaRGB sets it (like the keyboard). It must be disabled for the
  mouse before color writes.
- G HUB, if installed, does the same.

## 6. To verify on hardware

1. Device index 1 is the mouse.
2. Feature index of 0x8070 (or 0x8071).
3. Zone count and each zone's effect list.
4. Static color byte order (RR GG BB expected).
5. Behaviour while the mouse sleeps (expect error 0x09; must not hang).

### Test log
- 2026-12-13 Root.GetFeature(0x8070) (A) to device index 1:
  answer `11 01 00 01 07 00 04 …` → **0x8070 is at feature index 7**, version 4.
  Device index 1 answered, so it is the mouse (§6.1, §6.2 settled).
- 2026-12-13 discovery (all read-only): **2 zones**, zone 0 = location 0001
  (main/DPI), zone 1 = location 0002 (logo). Each has 4 effects in the same order:
  slot 0 = `0000` off, 1 = `0001` static, 2 = `0003` spectrum (default period
  1000 ms), 3 = `000A` breathing. **No wave** (§6.3 settled).
- 2026-12-13 timing: the first answer after the link idles took **~600 ms**,
  later ones ~8 ms. OpenRGB's 300 ms timeout is too short here; GigaRGB waits 1.5 s.
- 2026-12-13 Dynamic Lighting switched off for the mouse only:
  its LampArray device is the virtual HID `HID_DEVICE_SYSTEM_VHF#8&55c186&0&0000`
  (parent: the receiver's VHF slot 00, "G502 LIGHTSPEED").
