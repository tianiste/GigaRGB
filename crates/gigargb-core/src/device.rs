//! The controller: an open device plus its info report.

use crate::board::Zone;
use crate::error::Result;
use crate::hid::HidDevice;
use crate::protocol::{self, ControllerInfo, EffectType, Rgb};

/// What one zone should show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneSetting {
    pub effect: EffectType,
    pub color: Rgb,
    /// 0..=255
    pub brightness: u8,
    /// 1 (slowest) ..= 10 (fastest)
    pub speed: u8,
}

impl ZoneSetting {
    pub const OFF: ZoneSetting = ZoneSetting { effect: EffectType::Off, color: Rgb::BLACK, brightness: 0, speed: 5 };

    pub fn solid(color: Rgb, brightness: u8) -> Self {
        ZoneSetting { effect: EffectType::Static, color, brightness, speed: 5 }
    }
}

pub struct Controller {
    dev: HidDevice,
    info: ControllerInfo,
}

impl Controller {
    /// Opens the allowlisted controller and reads its info report (`CC 60`).
    pub fn open() -> Result<Controller> {
        let dev = HidDevice::open_controller()?;
        dev.set_feature(&protocol::info_request())?;
        let info = protocol::parse_info(&dev.get_feature()?);
        Ok(Controller { dev, info })
    }

    pub fn info(&self) -> &ControllerInfo {
        &self.info
    }

    pub fn path(&self) -> &str {
        self.dev.path()
    }

    /// Writes one effect packet per zone, then a single apply.
    pub fn apply(&self, settings: &[(Zone, ZoneSetting)]) -> Result<()> {
        for (zone, s) in settings {
            self.dev.set_feature(&protocol::effect_packet(zone.index, s.effect, s.color, s.brightness, s.speed))?;
        }
        self.dev.set_feature(&protocol::apply_all())
    }
}
