//! The Razer Huntsman V2 Tenkeyless: an open device plus its firmware version.

use std::time::Duration;

use crate::device::ZoneSetting;
use crate::error::{Error, Result};
use crate::hid::{HUNTSMAN_V2_TKL, HidDevice};
use crate::protocol::EffectType;
use crate::razer::{self, Direction, Effect, Report, Status};

/// OpenRGB waits 2 ms before each send and each read, up to 25 reads.
const STEP: Duration = Duration::from_millis(2);
const MAX_READS: usize = 25;

pub struct Keyboard {
    dev: HidDevice,
    firmware: (u8, u8),
}

impl Keyboard {
    /// Opens the allowlisted control interface and reads the firmware version.
    pub fn open() -> Result<Keyboard> {
        let dev = HidDevice::open(&HUNTSMAN_V2_TKL)?;
        let mut kb = Keyboard { dev, firmware: (0, 0) };
        let resp = kb.request(&razer::firmware_query())?;
        kb.firmware = razer::parse_firmware(&resp);
        Ok(kb)
    }

    pub fn firmware_string(&self) -> String {
        format!("v{}.{}", self.firmware.0, self.firmware.1)
    }

    pub fn path(&self) -> &str {
        self.dev.path()
    }

    /// Sends a request and waits for its answer; non-Ok answers are errors.
    fn request(&self, req: &Report) -> Result<Report> {
        std::thread::sleep(STEP);
        self.dev.set_feature(req)?;
        for _ in 0..MAX_READS {
            std::thread::sleep(STEP);
            let mut resp = [0u8; razer::REPORT_LEN];
            self.dev.get_feature(&mut resp)?;
            let st = razer::status(&resp);
            if razer::is_answer(req, &resp) && st.is_final() {
                return match st {
                    Status::Ok => Ok(resp),
                    other => Err(Error::Device(format!("keyboard answered {other:?} to command {:02X} {:02X}", req[7], req[8]))),
                };
            }
        }
        Err(Error::Device(format!("keyboard didn't answer command {:02X} {:02X}", req[7], req[8])))
    }

    /// Shows `s` on the whole keyboard. Speed is ignored: these Razer effects
    /// have no speed setting. Brightness is sent as its own command.
    pub fn apply(&self, s: &ZoneSetting) -> Result<()> {
        let e = match s.effect {
            EffectType::Off => Effect::Off,
            EffectType::Static => Effect::Static(s.color),
            EffectType::Pulse => Effect::Breathing(s.color),
            EffectType::ColorCycle => Effect::Spectrum,
            EffectType::Wave => Effect::Wave(Direction::LeftToRight),
        };
        self.request(&razer::effect(e))?;
        if s.effect != EffectType::Off {
            self.request(&razer::brightness(s.brightness))?;
        }
        Ok(())
    }
}
