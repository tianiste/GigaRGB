//! The controller: an open device plus its info report.

use std::cell::Cell;
use std::time::Duration;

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

/// Wait after changing the built-in-effect mask (from OpenRGB).
const MASK_SETTLE: Duration = Duration::from_millis(50);

pub struct Controller {
    dev: HidDevice,
    info: ControllerInfo,
    /// Last `CC 32` mask sent; None = unknown (send before first use).
    disable_mask: Cell<Option<u8>>,
    /// Last D_LED1 count enum sent; None = unknown.
    dled1_count: Cell<Option<u8>>,
}

impl Controller {
    /// Opens the allowlisted controller and reads its info report (`CC 60`).
    pub fn open() -> Result<Controller> {
        let dev = HidDevice::open(&crate::hid::IT8297)?;
        dev.set_feature(&protocol::info_request())?;
        let mut report = [0u8; protocol::PACKET_LEN];
        report[0] = protocol::REPORT_ID;
        dev.get_feature(&mut report)?;
        let info = protocol::parse_info(&report);
        Ok(Controller { dev, info, disable_mask: Cell::new(None), dled1_count: Cell::new(None) })
    }

    pub fn info(&self) -> &ControllerInfo {
        &self.info
    }

    pub fn path(&self) -> &str {
        self.dev.path()
    }

    fn set_disable_mask(&self, mask: u8) -> Result<()> {
        if self.disable_mask.get() == Some(mask) {
            return Ok(());
        }
        self.disable_mask.set(None);
        self.dev.set_feature(&protocol::effect_disable_packet(mask))?;
        std::thread::sleep(MASK_SETTLE);
        self.disable_mask.set(Some(mask));
        Ok(())
    }

    /// Writes one effect packet per zone, then a single apply. Hands every
    /// header back to built-in effects first, unless this connection already
    /// did (a previous run may have left D_LED1 in per-LED mode).
    pub fn apply(&self, settings: &[(Zone, ZoneSetting)]) -> Result<()> {
        self.set_disable_mask(0)?;
        for (zone, s) in settings {
            self.dev.set_feature(&protocol::effect_packet(zone.index, s.effect, s.color, s.brightness, s.speed))?;
        }
        self.dev.set_feature(&protocol::apply_all())
    }

    /// Sets the D_LED1 LED count (rounded up to 32/64/256/512/1024).
    /// It controls how long the built-in wave/cycle patterns are.
    pub fn set_dled1_count(&self, leds: u16) -> Result<()> {
        let want = protocol::led_count_enum(leds);
        if self.dled1_count.get() == Some(want) {
            return Ok(());
        }
        self.dled1_count.set(None);
        self.dev.set_feature(&protocol::led_count_packet(want))?;
        self.dled1_count.set(Some(want));
        Ok(())
    }

    /// Shows one color per LED on D_LED1 (built-in effect off for that header).
    /// `colors.len()` is the chain length; the LED count is raised if needed.
    pub fn set_dled1_leds(&self, colors: &[Rgb]) -> Result<()> {
        self.set_dled1_count(colors.len() as u16)?;
        self.set_disable_mask(protocol::DLED1_DISABLE_BIT)?;
        for p in protocol::direct_packets(protocol::DLED1_DIRECT, self.info.cal_strip0, colors) {
            self.dev.set_feature(&p)?;
        }
        Ok(())
    }

    /// Packets `set_dled1_leds` would send from a fresh connection (for dry runs).
    pub fn dled1_packets_preview(cal: [u8; 4], colors: &[Rgb]) -> Vec<protocol::Packet> {
        let mut v = vec![
            protocol::led_count_packet(protocol::led_count_enum(colors.len() as u16)),
            protocol::effect_disable_packet(protocol::DLED1_DISABLE_BIT),
        ];
        v.extend(protocol::direct_packets(protocol::DLED1_DIRECT, cal, colors));
        v
    }
}
