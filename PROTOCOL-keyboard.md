# GigaRGB — Razer Huntsman V2 Tenkeyless protocol (Phase 6)

Reference: OpenRGB `Controllers/RazerController/` (`RazerControllerDetect.cpp`,
`RazerDevices.cpp`, `RazerController/RazerController.cpp/.h`), cross-checked with
OpenRazer `driver/razercommon.h` and `razerkbd_driver.c`. GigaRGB re-implements the
packet layout from this spec and copies no code.

## 1. Device on this PC (read-only, 2026-12-13)

USB `1532:026B`. HID interfaces (caps read with zero-access handles, no I/O):

| Interface | Usage page / usage | Feature len | Use |
|---|---|---|---|
| `MI_00` | 0x0001 / 0x06 (keyboard) | 0 | typing, never opened |
| `MI_01&COL01..05` | keyboard / consumer / system | 0 | never opened |
| `MI_02` | 0x0001 / 0x02 (mouse) | 0 | never opened |
| **`MI_03`** | **0x000C / 0x01** | **91** | **lighting control: the only one GigaRGB opens** |
| `MI_04&COL01` | 0x0059 / 0x01 (LampArray) | 64 | Windows Dynamic Lighting, never opened |
| `MI_04&COL02` | consumer | 0 | never opened |

Allowlist: VID `1532`, PID `026B`, interface `MI_03`, usage page `0x000C`, usage `0x01`,
feature length 91. OpenRGB registers the same (interface 3, page 0x0C, usage 0x01).

Conflicts on this PC:
- **Windows Dynamic Lighting is on** (`HKCU\Software\Microsoft\Lighting\AmbientLightingEnabled = 1`).
  It drives the keyboard through `MI_04` and will overwrite GigaRGB. Turn it off for this device in
  Settings → Personalization → Dynamic Lighting (or turn Dynamic Lighting off entirely).
- Razer Synapse isn't running (only "Razer Game Manager Service 3", which isn't lighting).

## 2. Report format

Every packet is a **91-byte feature report**: byte 0 is the report ID `0x00`, then Razer's 90-byte report.

| Offset | Field | Value |
|---|---|---|
| 0 | report ID | `00` |
| 1 | status | `00` in requests; response: 02 ok, 01 busy, 03 fail, 04 timeout, 05 unsupported |
| 2 | transaction ID | `3F` (OpenRGB). OpenRazer uses `1F`/`FF` for some commands: **to verify** (§5) |
| 3–4 | remaining packets | `00 00` |
| 5 | protocol type | `00` |
| 6 | data size | argument byte count |
| 7 | command class | |
| 8 | command ID | `0x80` bit set = get |
| 9–88 | arguments[80] | |
| 89 | CRC | XOR of bytes 3..=88 |
| 90 | reserved | `00` |

Send: `HidD_SetFeature`, 91 bytes. Read a response: `HidD_GetFeature` (buffer[0] = 0), accept it only
if transaction ID, class and command echo the request and the status is not 0/1. OpenRGB sleeps 2 ms
before each send and each read, with up to 25 reads.

## 3. Commands GigaRGB uses

All lighting goes to `led_id 0x05` (backlight), storage `0x00` (don't save to keyboard memory).
`arg[i]` is byte `9+i`.

| What | Class/cmd | Data size | Arguments |
|---|---|---|---|
| firmware version (read) | `00 81` | 02 | response arg0 = major, arg1 = minor |
| off | `0F 02` | 06 | `00 05 00` |
| static | `0F 02` | 09 | `00 05 01 00 00 01 R G B` |
| breathing (1 color) | `0F 02` | 09 | `00 05 02 01 00 01 R G B` |
| spectrum cycle | `0F 02` | 06 | `00 05 03` |
| wave | `0F 02` | 06 | `00 05 04 dir 28` (direction values: to test) |
| brightness | `0F 04` | 03 | `00 05 level` (0–255) |

Never sent: device-mode set (`00 04`), storage `0x01` (saves to the keyboard), custom-frame
per-key writes (`0F 03`), until they're needed and approved.

## 4. Exact first packets (computed by script, CRC checked)

```
A. firmware query (read-only):
   00 00 3F 00 00 00 02 00 81 00 … 00 83 00
   then GetFeature 91 bytes; expect byte2 = 3F, byte7 = 00, byte8 = 81, status byte1 = 02
B. static red:
   00 00 3F 00 00 00 09 0F 02 00 05 01 00 00 01 FF 00 00 … 00 FE 00
C. off:
   00 00 3F 00 00 00 06 0F 02 00 05 00 … 00 0E 00
```

## 5. To verify on hardware
1. Transaction ID `3F` gets status `02` with the echo matching. If not, try `1F` (and record which).
2. Static red shows red (checks RGB order).
3. Whether the keyboard keeps the setting after GigaRGB exits and after sleep/replug.
4. Wave direction values.

### Test log
- 2026-12-13 firmware query (A) on MI_03 with transaction ID `3F`: response
  `00 02 3F 00 00 00 02 00 81 01 00 …` → status ok, echo matches, **firmware v1.0**.
  `3F` is the right transaction ID for this keyboard (§5.1 settled).
- 2026-12-13 Dynamic Lighting switched off for this keyboard only
  (`HKCU\Software\Microsoft\Lighting\Devices\HID#VID_1532&PID_026B&MI_04&Col01#…\AmbientLightingEnabled = 0`).
- 2026-12-13 static red (B): status ok, echo ok, **keyboard showed red** (RGB order confirmed, §5.2).
  Windows didn't repaint it, so the registry switch took effect.
- 2026-12-13 via `gigargb kb` (status read back on every command, all ok), user confirmed each:
  breathing green ✓, spectrum cycle ✓, wave with direction `01` = **left to right** ✓ (§5.4),
  static white + brightness `80` = visibly dimmer ✓, off ✓.
