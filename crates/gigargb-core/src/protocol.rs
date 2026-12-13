//! IT8297 (Gigabyte RGB Fusion 2 USB) packet building and parsing.
//!
//! Pure functions only: no I/O, no Windows APIs, so this is unit-testable
//! anywhere. Packet layouts are documented in PROTOCOL.md.

/// USB vendor ID of the ITE controller.
pub const VID: u16 = 0x048D;
/// USB product ID of the IT8297.
pub const PID: u16 = 0x8297;
/// HID usage page of the RGB collection (COL02).
pub const USAGE_PAGE: u16 = 0xFF89;
/// HID usage of the RGB collection (COL02). COL01 (usage 0x10) is never used.
pub const USAGE: u16 = 0xCC;
/// Feature report ID; byte 0 of every packet.
pub const REPORT_ID: u8 = 0xCC;
/// Every packet is exactly this long, report ID included.
pub const PACKET_LEN: usize = 64;

pub type Packet = [u8; PACKET_LEN];

/// An sRGB color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Rgb { r, g, b }
    }

    /// Parse `rrggbb` or `#rrggbb`.
    pub fn from_hex(s: &str) -> Option<Rgb> {
        let s = s.strip_prefix('#').unwrap_or(s);
        if s.len() != 6 || !s.is_ascii() {
            return None;
        }
        let v = u32::from_str_radix(s, 16).ok()?;
        Some(Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }

    pub fn to_hex(self) -> String {
        format!("{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// Hardware effect types understood by the controller (byte 11 of the effect packet).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EffectType {
    Off = 0,
    Static = 1,
    /// Breathing.
    Pulse = 2,
    /// Cycles through colors; ignores the color.
    ColorCycle = 4,
    /// Rainbow wave; ignores the color.
    Wave = 6,
}

impl EffectType {
    pub const ALL: [EffectType; 5] =
        [EffectType::Static, EffectType::Pulse, EffectType::ColorCycle, EffectType::Wave, EffectType::Off];

    pub fn id(self) -> &'static str {
        match self {
            EffectType::Off => "off",
            EffectType::Static => "static",
            EffectType::Pulse => "breathing",
            EffectType::ColorCycle => "cycle",
            EffectType::Wave => "wave",
        }
    }

    pub fn from_id(s: &str) -> Option<EffectType> {
        EffectType::ALL.into_iter().find(|e| e.id().eq_ignore_ascii_case(s))
    }

    /// Whether the effect shows the chosen color.
    pub fn uses_color(self) -> bool {
        matches!(self, EffectType::Static | EffectType::Pulse)
    }

    /// Whether the speed setting changes anything.
    pub fn uses_speed(self) -> bool {
        matches!(self, EffectType::Pulse | EffectType::ColorCycle | EffectType::Wave)
    }
}

/// Speed range exposed to users: 1 (slowest) ..= 10 (fastest).
pub const SPEED_MIN: u8 = 1;
pub const SPEED_MAX: u8 = 10;

/// Effect timing: (period0..3 in ms, param0..3).
fn timing(effect: EffectType, speed: u8) -> ([u16; 4], [u8; 4]) {
    // Controller speed s: 0 = fastest .. 9 = slowest.
    let s = (SPEED_MAX - speed.clamp(SPEED_MIN, SPEED_MAX)) as u16;
    match effect {
        EffectType::Pulse => {
            let p = if s <= 6 { 400 + s * 100 } else { 1000 + (s - 6) * 200 };
            ([p, p, 200, 0], [0; 4])
        }
        EffectType::ColorCycle => {
            let p = 300 + s * 100 + if s > 8 { 1300 * (s - 8) } else { 0 };
            ([p, p - 200, 0, 0], [7, 0, 0, 0])
        }
        EffectType::Wave => {
            let n = s + 1;
            ([(n * n + n + 10) * 5 / 2, 0, 0, 0], [7, 1, 0, 0])
        }
        EffectType::Off | EffectType::Static => ([0; 4], [0; 4]),
    }
}

fn blank() -> Packet {
    let mut p = [0u8; PACKET_LEN];
    p[0] = REPORT_ID;
    p
}

/// `CC 60 00`: ask the controller for its info report (read back with GetFeature).
pub fn info_request() -> Packet {
    let mut p = blank();
    p[1] = 0x60;
    p
}

/// `CC 28 FF 00`: apply (commit) pending effect packets on all zones.
pub fn apply_all() -> Packet {
    let mut p = blank();
    p[1] = 0x28;
    p[2] = 0xFF;
    p
}

/// Effect packet for one zone (0..=7): header `0x20 + zone`, zone mask `1 << zone`.
///
/// color0 goes out as `0x00RRGGBB` little-endian (bytes `BB GG RR 00`),
/// verified on hardware: `00 00 FF 00` shows red.
///
/// `speed` is 1 (slowest) ..= 10 (fastest); ignored by static/off.
pub fn effect_packet(zone: u8, effect: EffectType, color: Rgb, brightness: u8, speed: u8) -> Packet {
    assert!(zone < 8, "zone index out of range: {zone}");
    let mut p = blank();
    p[1] = 0x20 + zone;
    p[2..6].copy_from_slice(&(1u32 << zone).to_le_bytes());
    if effect != EffectType::Off {
        p[11] = effect as u8;
        p[12] = brightness;
        p[13] = 0; // min brightness
        if effect.uses_color() {
            p[14] = color.b;
            p[15] = color.g;
            p[16] = color.r;
            p[17] = 0;
        }
        let (periods, params) = timing(effect, speed);
        for (i, v) in periods.iter().enumerate() {
            p[22 + 2 * i..24 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
        p[30..34].copy_from_slice(&params);
    }
    p
}

// ---------------------------------------------------------------- per-LED (ARGB)

/// Per-LED data header for D_LED1.
pub const DLED1_DIRECT: u8 = 0x58;
/// Bit for D_LED1 in the `CC 32` built-in-effect-disable mask.
pub const DLED1_DISABLE_BIT: u8 = 0x01;
/// LEDs per `CC 58` packet (19 × 3 = 57 data bytes).
pub const LEDS_PER_PACKET: usize = 19;

/// LED count settings understood by `CC 34` (enum value, LED count).
pub const LED_COUNT_STEPS: [(u8, u16); 5] = [(0, 32), (1, 64), (2, 256), (3, 512), (4, 1024)];

/// Smallest LED-count enum value that covers `leds`.
pub fn led_count_enum(leds: u16) -> u8 {
    LED_COUNT_STEPS.iter().find(|(_, n)| *n >= leds).map_or(4, |(e, _)| *e)
}

/// `CC 34 b2 b3 b4`: LED count per ARGB header (enum values, low nibble = first header).
/// Only D_LED1 exists on this board; the others are sent as 0 (= 32, the default).
pub fn led_count_packet(dled1_enum: u8) -> Packet {
    let mut p = blank();
    p[1] = 0x34;
    p[2] = dled1_enum & 0x0F;
    p
}

/// `CC 32 mask 00`: headers in `mask` stop running their built-in effect and
/// show per-LED data instead. `0` gives every header back to built-in effects.
pub fn effect_disable_packet(mask: u8) -> Packet {
    let mut p = blank();
    p[1] = 0x32;
    p[2] = mask;
    p
}

/// Byte positions of (r, g, b) inside one LED's 3 bytes, from a calibration
/// word (bytes: blue index, green index, red index, 0). Falls back to RGB if
/// the calibration is missing or malformed.
pub fn color_slots(cal: [u8; 4]) -> (usize, usize, usize) {
    let (b, g, r) = (cal[0] as usize, cal[1] as usize, cal[2] as usize);
    let mut seen = [false; 3];
    for i in [r, g, b] {
        if i > 2 || seen[i] {
            return (0, 1, 2);
        }
        seen[i] = true;
    }
    (r, g, b)
}

/// `CC 58 off_lo off_hi count data…` packets for a whole ARGB strip.
pub fn direct_packets(header: u8, cal: [u8; 4], colors: &[Rgb]) -> Vec<Packet> {
    let (ri, gi, bi) = color_slots(cal);
    colors
        .chunks(LEDS_PER_PACKET)
        .enumerate()
        .map(|(n, chunk)| {
            let mut p = blank();
            p[1] = header;
            let offset = (n * LEDS_PER_PACKET * 3) as u16;
            p[2..4].copy_from_slice(&offset.to_le_bytes());
            p[4] = (chunk.len() * 3) as u8;
            for (i, c) in chunk.iter().enumerate() {
                let o = 5 + i * 3;
                p[o + ri] = c.r;
                p[o + gi] = c.g;
                p[o + bi] = c.b;
            }
            p
        })
        .collect()
}

/// Decoded `CC 60` info report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControllerInfo {
    pub product: u8,
    pub device_num: u8,
    pub strip_detect: u8,
    pub firmware: [u8; 4],
    pub argb_count_enum: [u8; 6],
    pub support_flags: u8,
    pub name: String,
    pub cal_strip0: [u8; 4],
    pub cal_strip1: [u8; 4],
    pub rgb_cali: [u8; 4],
}

impl ControllerInfo {
    pub fn firmware_string(&self) -> String {
        let f = self.firmware;
        format!("{}.{}.{}.{}", f[0], f[1], f[2], f[3])
    }
}

/// Parse the 64-byte info report. Byte 0 is not checked: Windows returns 0 there.
pub fn parse_info(r: &Packet) -> ControllerInfo {
    let four = |o: usize| [r[o], r[o + 1], r[o + 2], r[o + 3]];
    let name_bytes = &r[12..40];
    let end = name_bytes.iter().position(|&b| b == 0).unwrap_or(name_bytes.len());
    let name = name_bytes[..end]
        .iter()
        .map(|&b| if b.is_ascii_graphic() || b == b' ' { b as char } else { '?' })
        .collect();
    ControllerInfo {
        product: r[1],
        device_num: r[2],
        strip_detect: r[3],
        firmware: four(4),
        argb_count_enum: [
            r[8] & 0x0F,
            r[8] >> 4,
            r[9] & 0x0F,
            r[9] >> 4,
            r[10] & 0x0F,
            r[10] >> 4,
        ],
        support_flags: r[11],
        name,
        cal_strip0: four(44),
        cal_strip1: four(48),
        rgb_cali: four(52),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(p: &[u8]) -> String {
        p.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn effect_packet_matches_hardware_verified_bytes() {
        // Sent 2026-12-13, showed red on zones 4 and 5.
        let p = effect_packet(5, EffectType::Static, Rgb::new(0xFF, 0, 0), 0xFF, 5);
        assert_eq!(hex(&p[..18]), "CC 25 20 00 00 00 00 00 00 00 00 01 FF 00 00 00 FF 00");
        assert!(p[18..].iter().all(|&b| b == 0));
    }

    #[test]
    fn breathing_timing() {
        // speed 10 -> s 0 -> 400 ms; speed 1 -> s 9 -> 1600 ms
        let p = effect_packet(4, EffectType::Pulse, Rgb::new(0, 0xFF, 0), 0x80, 10);
        assert_eq!(hex(&p[11..34]), "02 80 00 00 FF 00 00 00 00 00 00 90 01 90 01 C8 00 00 00 00 00 00 00");
        let p = effect_packet(4, EffectType::Pulse, Rgb::new(0, 0xFF, 0), 0x80, 1);
        assert_eq!(u16::from_le_bytes([p[22], p[23]]), 1600);
    }

    #[test]
    fn cycle_and_wave_ignore_color() {
        let p = effect_packet(5, EffectType::ColorCycle, Rgb::new(1, 2, 3), 0xFF, 10);
        assert_eq!(hex(&p[11..18]), "04 FF 00 00 00 00 00");
        assert_eq!(u16::from_le_bytes([p[22], p[23]]), 300);
        assert_eq!(u16::from_le_bytes([p[24], p[25]]), 100);
        assert_eq!(p[30], 7);
        let p = effect_packet(5, EffectType::Wave, Rgb::new(1, 2, 3), 0xFF, 10);
        assert_eq!(p[11], 6);
        assert_eq!(u16::from_le_bytes([p[22], p[23]]), 30); // (1+1+10)*5/2
        assert_eq!(&p[30..32], &[7, 1]);
    }

    #[test]
    fn direct_packets_grb_order_and_chunking() {
        // D_LED1 calibration read from the user's controller: 02 00 01 00 = GRB.
        let colors: Vec<Rgb> = (0..40).map(|i| Rgb::new(0x10 + i, 0x20, 0x30)).collect();
        let pk = direct_packets(DLED1_DIRECT, [2, 0, 1, 0], &colors);
        assert_eq!(pk.len(), 3);
        assert_eq!(hex(&pk[0][..8]), "CC 58 00 00 39 20 10 30"); // G R B
        assert_eq!(hex(&pk[1][..5]), "CC 58 39 00 39"); // offset 57
        assert_eq!(hex(&pk[2][..8]), "CC 58 72 00 06 20 36 30"); // offset 114, 2 LEDs
        assert!(pk[2][11..].iter().all(|&b| b == 0));
    }

    #[test]
    fn calibration_fallback() {
        assert_eq!(color_slots([2, 1, 0, 0]), (0, 1, 2)); // RGB
        assert_eq!(color_slots([0, 1, 2, 0]), (2, 1, 0)); // BGR
        assert_eq!(color_slots([0, 0, 0, 0]), (0, 1, 2)); // missing -> RGB
    }

    #[test]
    fn led_count_and_disable() {
        assert_eq!(led_count_enum(20), 0);
        assert_eq!(led_count_enum(33), 1);
        assert_eq!(led_count_enum(64), 1);
        assert_eq!(led_count_enum(65), 2);
        assert_eq!(hex(&led_count_packet(1)[..5]), "CC 34 01 00 00");
        assert_eq!(hex(&effect_disable_packet(1)[..4]), "CC 32 01 00");
    }

    #[test]
    fn effect_ids_roundtrip() {
        for e in EffectType::ALL {
            assert_eq!(EffectType::from_id(e.id()), Some(e));
        }
    }

    #[test]
    fn off_packet_is_header_and_mask_only() {
        let p = effect_packet(4, EffectType::Off, Rgb::new(1, 2, 3), 0xFF, 5);
        assert_eq!(hex(&p[..6]), "CC 24 10 00 00 00");
        assert!(p[6..].iter().all(|&b| b == 0));
    }

    #[test]
    fn apply_and_info() {
        assert_eq!(hex(&apply_all()[..4]), "CC 28 FF 00");
        assert_eq!(hex(&info_request()[..3]), "CC 60 00");
    }

    #[test]
    fn parses_real_report() {
        // Report read from the user's controller on 2026-12-13.
        let bytes = "00 01 00 07 01 00 01 00 00 00 00 00 49 54 38 32 39 37 2D 47 49 47 41 42 59 54 45 20 56 31 2E 30 2E 31 2E 30 00 00 00 00 00 00 00 00 02 00 01 00 02 01 00 00 00 01 02 00 00 00 00 00 00 00 00 00";
        let v: Vec<u8> = bytes.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        let info = parse_info(&v.try_into().unwrap());
        assert_eq!(info.name, "IT8297-GIGABYTE V1.0.1.0");
        assert_eq!(info.device_num, 0);
        assert_eq!(info.firmware_string(), "1.0.1.0");
        assert_eq!(info.cal_strip0, [2, 0, 1, 0]);
        assert_eq!(info.rgb_cali, [0, 1, 2, 0]);
        assert_eq!(info.support_flags, 0);
    }

    #[test]
    fn hex_colors() {
        assert_eq!(Rgb::from_hex("ff8000"), Some(Rgb::new(255, 128, 0)));
        assert_eq!(Rgb::from_hex("#00FF00"), Some(Rgb::new(0, 255, 0)));
        assert_eq!(Rgb::from_hex("fff"), None);
        assert_eq!(Rgb::from_hex("zzzzzz"), None);
        assert_eq!(Rgb::new(1, 2, 255).to_hex(), "0102ff");
    }
}
