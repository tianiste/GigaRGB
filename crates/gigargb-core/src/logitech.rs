//! Logitech HID++ 2.0 packet building for the G502 LIGHTSPEED (through its
//! LIGHTSPEED receiver). Pure functions only. Layout in PROTOCOL-mouse.md.

use crate::protocol::Rgb;

pub const VID: u16 = 0x046D;
/// LIGHTSPEED receiver.
pub const PID: u16 = 0xC539;
/// USB interface carrying HID++.
pub const INTERFACE: u8 = 2;
pub const USAGE_PAGE: u16 = 0xFF00;
/// HID++ long reports.
pub const USAGE: u16 = 0x0002;
pub const REPORT_LEN: usize = 20;

const LONG_REPORT: u8 = 0x11;
/// The mouse is the first (only) device paired to the receiver; verified 2026-12-13.
pub const DEVICE_INDEX: u8 = 0x01;
/// Identifies our requests in answers (any value 1..=15).
const SW_ID: u8 = 0x01;
/// HID++ 2.0 error answers carry this in the feature-index byte.
const ERROR_MARK: u8 = 0xFF;
/// Error code: the device is not reachable (asleep or switched off).
pub const ERR_UNREACHABLE: u8 = 0x09;

pub const FEATURE_ROOT: u8 = 0x00;
pub const PAGE_RGB_EFFECTS: u16 = 0x8070;

pub type Report = [u8; REPORT_LEN];

/// A request to `feature` (index), `function` (0..=15), with up to 16 params.
pub fn request(feature: u8, function: u8, params: &[u8]) -> Report {
    assert!(function < 16 && params.len() <= 16);
    let mut r = [0u8; REPORT_LEN];
    r[0] = LONG_REPORT;
    r[1] = DEVICE_INDEX;
    r[2] = feature;
    r[3] = (function << 4) | SW_ID;
    r[4..4 + params.len()].copy_from_slice(params);
    r
}

/// What an input report means for `req`.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// Not about this request (other traffic on the collection).
    Unrelated,
    Ok,
    /// HID++ error code.
    Error(u8),
}

pub fn classify(req: &Report, resp: &Report) -> Answer {
    if resp[0] != LONG_REPORT || resp[1] != req[1] {
        return Answer::Unrelated;
    }
    if resp[2] == req[2] && resp[3] == req[3] {
        return Answer::Ok;
    }
    if resp[2] == ERROR_MARK && resp[3] == req[2] && resp[4] == req[3] {
        return Answer::Error(resp[5]);
    }
    Answer::Unrelated
}

/// Root.GetFeature(page): answer byte 4 is the feature index (0 = absent).
pub fn get_feature_index(page: u16) -> Report {
    request(FEATURE_ROOT, 0, &page.to_be_bytes())
}

/// RGB Effects GetInfo: answer byte 4 = zone count.
pub fn rgb_info(fi: u8) -> Report {
    request(fi, 0x0, &[])
}

/// GetZoneInfo: answer bytes 5..=6 = location, byte 7 = effect count.
pub fn zone_info(fi: u8, zone: u8) -> Report {
    request(fi, 0x1, &[zone])
}

/// GetEffectInfo: answer bytes 6..=7 = effect ID.
pub fn effect_info(fi: u8, zone: u8, effect: u8) -> Report {
    request(fi, 0x2, &[zone, effect])
}

/// Effect IDs reported by GetEffectInfo.
pub mod effect_id {
    pub const OFF: u16 = 0x0000;
    pub const STATIC: u16 = 0x0001;
    pub const SPECTRUM: u16 = 0x0003;
    pub const BREATHING: u16 = 0x000A;
}

/// An effect to set, with its position (`slot`) in the zone's effect list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Off,
    Static(Rgb),
    /// Period in ms, brightness 1..=100.
    Spectrum { period_ms: u16, brightness: u8 },
    /// Period in ms, brightness 1..=100.
    Breathing { color: Rgb, period_ms: u16, brightness: u8 },
}

/// SetEffect (function 3): zone, slot, RGB, effect params, persistence 0.
pub fn set_effect(fi: u8, zone: u8, slot: u8, e: Effect) -> Report {
    let mut p = [0u8; 16];
    p[0] = zone;
    p[1] = slot;
    match e {
        Effect::Off => {}
        Effect::Static(c) => p[2..5].copy_from_slice(&[c.r, c.g, c.b]),
        Effect::Spectrum { period_ms, brightness } => {
            p[7..9].copy_from_slice(&period_ms.to_be_bytes());
            p[9] = brightness;
        }
        Effect::Breathing { color, period_ms, brightness } => {
            p[2..5].copy_from_slice(&[color.r, color.g, color.b]);
            p[5..7].copy_from_slice(&period_ms.to_be_bytes());
            p[8] = brightness;
        }
    }
    request(fi, 0x3, &p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(p: &[u8]) -> String {
        p.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn discovery_requests_match_hardware_verified_bytes() {
        assert_eq!(hex(&get_feature_index(PAGE_RGB_EFFECTS)[..7]), "11 01 00 01 80 70 00");
        assert_eq!(hex(&rgb_info(7)[..5]), "11 01 07 01 00");
        assert_eq!(hex(&zone_info(7, 1)[..6]), "11 01 07 11 01 00");
        assert_eq!(hex(&effect_info(7, 0, 3)[..7]), "11 01 07 21 00 03 00");
    }

    #[test]
    fn set_effect_layout() {
        let r = set_effect(7, 1, 1, Effect::Static(Rgb::new(0xFF, 0, 0)));
        assert_eq!(hex(&r), "11 01 07 31 01 01 FF 00 00 00 00 00 00 00 00 00 00 00 00 00");
        let r = set_effect(7, 0, 3, Effect::Breathing { color: Rgb::new(0, 0xFF, 0), period_ms: 6000, brightness: 100 });
        assert_eq!(hex(&r[..13]), "11 01 07 31 00 03 00 FF 00 17 70 00 64");
        let r = set_effect(7, 0, 2, Effect::Spectrum { period_ms: 1000, brightness: 50 });
        assert_eq!(hex(&r[..14]), "11 01 07 31 00 02 00 00 00 00 00 03 E8 32");
    }

    #[test]
    fn classify_answers() {
        let req = get_feature_index(PAGE_RGB_EFFECTS);
        let mut ok = [0u8; REPORT_LEN];
        // Answer read from the receiver on 2026-12-13.
        ok[..7].copy_from_slice(&[0x11, 0x01, 0x00, 0x01, 0x07, 0x00, 0x04]);
        assert_eq!(classify(&req, &ok), Answer::Ok);
        let mut err = [0u8; REPORT_LEN];
        err[..6].copy_from_slice(&[0x11, 0x01, 0xFF, 0x00, 0x01, 0x09]);
        assert_eq!(classify(&req, &err), Answer::Error(ERR_UNREACHABLE));
        let mut other = ok;
        other[3] = 0x02;
        assert_eq!(classify(&req, &other), Answer::Unrelated);
    }
}
