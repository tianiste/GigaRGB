//! The Logitech G502 LIGHTSPEED, reached through its receiver.
//!
//! On open, the RGB feature's index and each zone's effect list are read from
//! the mouse (read-only queries), so effect slots are never guessed.

use std::time::{Duration, Instant};

use crate::device::ZoneSetting;
use crate::error::{Error, Result};
use crate::hid::{G502_RECEIVER, HidDevice};
use crate::logitech::{self, Answer, Effect, Report, effect_id};
use crate::protocol::{EffectType, Rgb, SPEED_MAX, SPEED_MIN};

/// OpenRGB uses 300 ms, but the first answer after the wireless link idles
/// took ~600 ms on this PC (later ones ~8 ms).
const ANSWER_TIMEOUT: Duration = Duration::from_millis(1500);

/// One lighting zone and the slot of each effect it supports.
#[derive(Clone, Debug, Default)]
pub struct MouseZone {
    pub location: u16,
    /// (effect ID, slot) pairs, in the mouse's order.
    pub effects: Vec<(u16, u8)>,
}

impl MouseZone {
    fn slot(&self, id: u16) -> Option<u8> {
        self.effects.iter().find(|(e, _)| *e == id).map(|(_, s)| *s)
    }
}

pub struct Mouse {
    dev: HidDevice,
    feature: u8,
    zones: Vec<MouseZone>,
}

impl Mouse {
    pub fn open() -> Result<Mouse> {
        let dev = HidDevice::open(&G502_RECEIVER)?;
        let mut m = Mouse { dev, feature: 0, zones: Vec::new() };
        let r = m.request(&logitech::get_feature_index(logitech::PAGE_RGB_EFFECTS))?;
        if r[4] == 0 {
            return Err(Error::Device("mouse has no RGB effects feature".into()));
        }
        m.feature = r[4];
        let zones = m.request(&logitech::rgb_info(m.feature))?[4];
        for z in 0..zones {
            let zi = m.request(&logitech::zone_info(m.feature, z))?;
            let mut zone = MouseZone { location: u16::from_be_bytes([zi[5], zi[6]]), effects: Vec::new() };
            for e in 0..zi[7] {
                let ei = m.request(&logitech::effect_info(m.feature, z, e))?;
                zone.effects.push((u16::from_be_bytes([ei[6], ei[7]]), e));
            }
            m.zones.push(zone);
        }
        Ok(m)
    }

    pub fn zones(&self) -> &[MouseZone] {
        &self.zones
    }

    pub fn feature_index(&self) -> u8 {
        self.feature
    }

    pub fn path(&self) -> &str {
        self.dev.path()
    }

    /// Sends a request and waits for its answer, skipping unrelated reports.
    fn request(&self, req: &Report) -> Result<Report> {
        self.dev.write_output(req)?;
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let mut resp = [0u8; logitech::REPORT_LEN];
            if left.is_zero() || !self.dev.read_input(&mut resp, left)? {
                return Err(Error::Device("mouse didn't answer (is the receiver plugged in?)".into()));
            }
            match logitech::classify(req, &resp) {
                Answer::Ok => return Ok(resp),
                Answer::Error(logitech::ERR_UNREACHABLE) => {
                    return Err(Error::Device("mouse is asleep or switched off".into()));
                }
                Answer::Error(code) => return Err(Error::Device(format!("mouse answered error {code:#04x}"))),
                Answer::Unrelated => {}
            }
        }
    }

    /// The effect to send for `s` and its effect ID. The mouse has no wave,
    /// so wave shows as spectrum (closest match).
    pub fn effect_for(s: &ZoneSetting) -> (Effect, u16) {
        let speed = s.speed.clamp(SPEED_MIN, SPEED_MAX) as u16;
        // Speed 1 = 10 s per cycle .. speed 10 = 1 s.
        let period_ms = 1000 * (11 - speed);
        let pct = ((s.brightness as u16 * 100 + 127) / 255).max(1) as u8;
        match s.effect {
            EffectType::Off => (Effect::Off, effect_id::OFF),
            EffectType::Static => (Effect::Static(scale(s.color, s.brightness)), effect_id::STATIC),
            EffectType::Pulse => {
                (Effect::Breathing { color: s.color, period_ms, brightness: pct }, effect_id::BREATHING)
            }
            EffectType::ColorCycle | EffectType::Wave => {
                (Effect::Spectrum { period_ms, brightness: pct }, effect_id::SPECTRUM)
            }
        }
    }

    /// Shows `s` on every zone of the mouse.
    pub fn apply(&self, s: &ZoneSetting) -> Result<()> {
        let (effect, id) = Mouse::effect_for(s);
        for (z, zone) in self.zones.iter().enumerate() {
            let slot = zone.slot(id).ok_or_else(|| Error::Device(format!("mouse zone {z} lacks effect {id:#06x}")))?;
            self.request(&logitech::set_effect(self.feature, z as u8, slot, effect))?;
        }
        Ok(())
    }
}

/// Static color has no brightness parameter: scale the color instead.
fn scale(c: Rgb, brightness: u8) -> Rgb {
    let f = |v: u8| ((v as u16 * brightness as u16 + 127) / 255) as u8;
    Rgb::new(f(c.r), f(c.g), f(c.b))
}
