//! GigaRGB core: protocol and device access for the Gigabyte B450 GAMING X
//! RGB controller (ITE IT8297). No UI dependencies.

pub mod board;
pub mod device;
pub mod error;
pub mod hid;
pub mod protocol;
pub mod service;

pub use board::{ZONES, Zone, ZoneKind};
pub use device::{Controller, ZoneSetting};
pub use error::{Error, Result};
pub use protocol::{EffectType, Rgb};
pub use service::DeviceService;
