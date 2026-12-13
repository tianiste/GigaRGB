//! Board layout: which controller zones exist and what is on them.
//!
//! Only the Gigabyte B450 GAMING X is supported. Zone indices were verified
//! on the real board (see PROTOCOL.md §4); OpenRGB's table differs.

/// What kind of header a zone drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneKind {
    /// 12V RGB header: one color for the whole strip.
    Rgb12V,
    /// 5V addressable (ARGB) header.
    Argb5V,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    /// Short stable id used in the CLI and in profiles.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Controller zone index (0..=7); effect packet header is 0x20 + index.
    pub index: u8,
    pub kind: ZoneKind,
}

/// Zones of the B450 GAMING X, in display order.
pub const ZONES: &[Zone] = &[
    Zone { id: "strip", name: "LED_C — RGB strip", index: 4, kind: ZoneKind::Rgb12V },
    // Cooler and fans hang on a splitter: they all mirror the same data, so
    // they can't be split into separate zones (verified 2026-12-13).
    Zone { id: "fans", name: "D_LED1 — CPU cooler + fans", index: 5, kind: ZoneKind::Argb5V },
];

/// `device_num` the controller reports on this board.
pub const EXPECTED_DEVICE_NUM: u8 = 0;

pub fn zone_by_id(id: &str) -> Option<&'static Zone> {
    ZONES.iter().find(|z| z.id.eq_ignore_ascii_case(id))
}
