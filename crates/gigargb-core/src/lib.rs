//! GigaRGB core: protocols and device access for the Gigabyte B450 GAMING X
//! RGB controller (ITE IT8297) and the Razer Huntsman V2 Tenkeyless.
//! No UI dependencies.

pub mod board;
pub mod device;
pub mod error;
pub mod hid;
pub mod keyboard;
pub mod protocol;
pub mod razer;
pub mod service;

pub use board::{ZONES, Zone, ZoneKind};
pub use device::{Controller, ZoneSetting};
pub use error::{Error, Result};
pub use keyboard::Keyboard;
pub use protocol::{EffectType, Rgb};
pub use service::DeviceService;
