//! Razer Huntsman V2 Tenkeyless packet building and parsing.
//!
//! Pure functions only. Layout in PROTOCOL-keyboard.md.

use crate::protocol::Rgb;

pub const VID: u16 = 0x1532;
pub const PID: u16 = 0x026B;
/// USB interface carrying the lighting control reports.
pub const INTERFACE: u8 = 3;
pub const USAGE_PAGE: u16 = 0x000C;
pub const USAGE: u16 = 0x0001;
/// Feature report length on Windows: report ID 0x00 + 90-byte Razer report.
pub const REPORT_LEN: usize = 91;
/// Transaction ID, verified on hardware 2026-12-13.
pub const TRANSACTION_ID: u8 = 0x3F;

const LED_BACKLIGHT: u8 = 0x05;
/// Don't save to keyboard memory; GigaRGB re-applies on startup anyway.
const NO_STORE: u8 = 0x00;

pub type Report = [u8; REPORT_LEN];

/// Response status (byte 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    New,
    Busy,
    Ok,
    Failure,
    Timeout,
    NotSupported,
    Unknown(u8),
}

impl Status {
    pub fn from_byte(b: u8) -> Status {
        match b {
            0 => Status::New,
            1 => Status::Busy,
            2 => Status::Ok,
            3 => Status::Failure,
            4 => Status::Timeout,
            5 => Status::NotSupported,
            x => Status::Unknown(x),
        }
    }

    /// The keyboard has finished with the request (successfully or not).
    pub fn is_final(self) -> bool {
        !matches!(self, Status::New | Status::Busy)
    }
}

/// Builds a request: report ID 0, status 0, transaction ID, data size, class, command, args, CRC.
pub fn report(class: u8, cmd: u8, args: &[u8]) -> Report {
    assert!(args.len() <= 80, "too many arguments");
    let mut r = [0u8; REPORT_LEN];
    r[2] = TRANSACTION_ID;
    r[6] = args.len() as u8;
    r[7] = class;
    r[8] = cmd;
    r[9..9 + args.len()].copy_from_slice(args);
    r[89] = crc(&r);
    r
}

/// XOR of bytes 3..=88.
pub fn crc(r: &Report) -> u8 {
    r[3..89].iter().fold(0, |a, b| a ^ b)
}

/// True if `resp` answers `req` (same transaction ID, class and command).
pub fn is_answer(req: &Report, resp: &Report) -> bool {
    resp[2] == req[2] && resp[7] == req[7] && resp[8] == req[8]
}

pub fn status(resp: &Report) -> Status {
    Status::from_byte(resp[1])
}

/// `00 81`: firmware version (response arg0 = major, arg1 = minor).
pub fn firmware_query() -> Report {
    report(0x00, 0x81, &[0, 0])
}

pub fn parse_firmware(resp: &Report) -> (u8, u8) {
    (resp[9], resp[10])
}

/// Wave direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    LeftToRight = 1,
    RightToLeft = 2,
}

/// Hardware effects (extended matrix, `0F 02`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Off,
    Static(Rgb),
    Breathing(Rgb),
    Spectrum,
    Wave(Direction),
}

/// Extended effect arguments: storage, LED, effect ID, flags/param, rate,
/// color count, then RGB per color. Data size is 6 + 3 × colors (as OpenRGB).
pub fn effect(e: Effect) -> Report {
    let (id, param, rate, colors): (u8, u8, u8, &[Rgb]) = match &e {
        Effect::Off => (0x00, 0, 0, &[]),
        Effect::Static(c) => (0x01, 0, 0, std::slice::from_ref(c)),
        Effect::Breathing(c) => (0x02, 0x01, 0, std::slice::from_ref(c)),
        Effect::Spectrum => (0x03, 0, 0, &[]),
        Effect::Wave(d) => (0x04, *d as u8, 0x28, &[]),
    };
    let mut args = vec![NO_STORE, LED_BACKLIGHT, id, param, rate, colors.len() as u8];
    for c in colors {
        args.extend([c.r, c.g, c.b]);
    }
    report(0x0F, 0x02, &args)
}

/// `0F 04`: backlight brightness 0..=255.
pub fn brightness(level: u8) -> Report {
    report(0x0F, 0x04, &[NO_STORE, LED_BACKLIGHT, level])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(p: &[u8]) -> String {
        p.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn firmware_query_matches_hardware_verified_bytes() {
        let r = firmware_query();
        assert_eq!(hex(&r[..9]), "00 00 3F 00 00 00 02 00 81");
        assert_eq!(r[89], 0x83);
        assert_eq!(r[90], 0);
    }

    #[test]
    fn static_red_matches_hardware_verified_bytes() {
        let r = effect(Effect::Static(Rgb::new(0xFF, 0, 0)));
        assert_eq!(hex(&r[..18]), "00 00 3F 00 00 00 09 0F 02 00 05 01 00 00 01 FF 00 00");
        assert_eq!(r[89], 0xFE);
    }

    #[test]
    fn other_packets() {
        assert_eq!(hex(&effect(Effect::Off)[..12]), "00 00 3F 00 00 00 06 0F 02 00 05 00");
        assert_eq!(effect(Effect::Off)[89], 0x0E);
        assert_eq!(hex(&effect(Effect::Wave(Direction::LeftToRight))[6..15]), "06 0F 02 00 05 04 01 28 00");
        assert_eq!(hex(&effect(Effect::Spectrum)[6..15]), "06 0F 02 00 05 03 00 00 00");
        assert_eq!(hex(&effect(Effect::Breathing(Rgb::new(1, 2, 3)))[6..18]), "09 0F 02 00 05 02 01 00 01 01 02 03");
        assert_eq!(hex(&brightness(0xFF)[6..12]), "03 0F 04 00 05 FF");
        assert_eq!(brightness(0xFF)[89], 0xF2);
    }

    #[test]
    fn answers_and_status() {
        let req = firmware_query();
        let mut resp = [0u8; REPORT_LEN];
        // Response read from the keyboard on 2026-12-13.
        resp[..11].copy_from_slice(&[0x00, 0x02, 0x3F, 0, 0, 0, 0x02, 0x00, 0x81, 0x01, 0x00]);
        assert!(is_answer(&req, &resp));
        assert_eq!(status(&resp), Status::Ok);
        assert_eq!(parse_firmware(&resp), (1, 0));
        assert!(!Status::Busy.is_final());
    }
}
