//! GigaRGB core: protocols and device access for the Gigabyte B450 GAMING X
//! RGB controller (ITE IT8297), the Razer Huntsman V2 Tenkeyless and the
//! Logitech G502 LIGHTSPEED.
//! No UI dependencies.

pub mod board;
pub mod device;
pub mod error;
pub mod hid;
pub mod keyboard;
pub mod logitech;
pub mod mouse;
pub mod protocol;
pub mod razer;
pub mod service;

pub use board::{ZONES, Zone, ZoneKind};
pub use device::{Controller, ZoneSetting};
pub use error::{Error, Result};
pub use keyboard::Keyboard;
pub use mouse::Mouse;
pub use protocol::{EffectType, Rgb};
pub use service::DeviceService;
