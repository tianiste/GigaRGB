//! Named profiles in %APPDATA%\GigaRGB\profiles.json.
//!
//! Writes go to a temp file that then replaces the real one, so a crash or
//! power cut mid-write never leaves a half-written file. A file that fails to
//! parse is renamed aside (never silently overwritten) and logged.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{ZoneDto, log};

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Store {
    /// Profile applied at startup.
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub profiles: BTreeMap<String, Vec<ZoneDto>>,
}

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("GigaRGB").join("profiles.json"))
}

pub fn load() -> Store {
    let Some(p) = path() else { return Store::default() };
    let text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Store::default(),
        Err(e) => {
            log::write(&format!("profiles: cannot read {}: {e}", p.display()));
            return Store::default();
        }
    };
    match serde_json::from_str::<Store>(&text) {
        Ok(mut s) => {
            if s.default.as_ref().is_some_and(|d| !s.profiles.contains_key(d)) {
                s.default = None;
            }
            s
        }
        Err(e) => {
            let aside = p.with_extension("bad.json");
            let _ = std::fs::rename(&p, &aside);
            log::write(&format!("profiles: {} is not valid ({e}); moved to {}", p.display(), aside.display()));
            Store::default()
        }
    }
}

pub fn save(store: &Store) -> Result<(), String> {
    let p = path().ok_or("APPDATA is not set")?;
    let dir = p.parent().unwrap();
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let tmp = p.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(store).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, json).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    // std::fs::rename replaces an existing file on Windows (MOVEFILE_REPLACE_EXISTING).
    std::fs::rename(&tmp, &p).map_err(|e| format!("cannot replace {}: {e}", p.display()))
}

/// Trims and checks a profile name.
pub fn clean_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("profile name is empty".into());
    }
    if n.chars().count() > 40 {
        return Err("profile name is longer than 40 characters".into());
    }
    if n.chars().any(char::is_control) {
        return Err("profile name has control characters".into());
    }
    Ok(n.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(clean_name("  Gaming ").unwrap(), "Gaming");
        assert!(clean_name("   ").is_err());
        assert!(clean_name(&"x".repeat(41)).is_err());
        assert!(clean_name("a\nb").is_err());
    }

    #[test]
    fn old_files_without_leds_still_parse() {
        let s: Store = serde_json::from_str(
            r#"{"default":"A","profiles":{"A":[{"id":"fans","effect":"wave","color":"ffffff","brightness":80,"speed":5}]}}"#,
        )
        .unwrap();
        assert_eq!(s.profiles["A"][0].leds, 32);
    }
}
