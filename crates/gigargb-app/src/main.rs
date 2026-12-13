#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod log;

use std::sync::{Arc, Mutex};

use gigargb_core::board::{self, ZONES, ZoneKind};
use gigargb_core::protocol::{EffectType, LED_COUNT_STEPS, Rgb, SPEED_MAX, SPEED_MIN};
use gigargb_core::{DeviceService, Zone, ZoneSetting};
use serde::{Deserialize, Serialize};

/// One zone's setting as the UI sees it.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct ZoneDto {
    id: String,
    effect: String,
    /// "rrggbb"
    color: String,
    /// 0..=100 percent
    brightness: u8,
    /// 1..=10
    speed: u8,
    /// LED count, ARGB zones only (32/64/256/512/1024).
    #[serde(default = "default_leds")]
    leds: u16,
}

fn default_leds() -> u16 {
    32
}

impl ZoneDto {
    fn default_for(z: &Zone) -> Self {
        ZoneDto { id: z.id.into(), effect: "static".into(), color: "ffffff".into(), brightness: 100, speed: 5, leds: 32 }
    }

    fn to_core(&self) -> Result<(Zone, ZoneSetting), String> {
        let zone = *board::zone_by_id(&self.id).ok_or(format!("unknown zone '{}'", self.id))?;
        let effect = EffectType::from_id(&self.effect).ok_or(format!("unknown effect '{}'", self.effect))?;
        let color = Rgb::from_hex(&self.color).ok_or(format!("bad color '{}'", self.color))?;
        let pct = self.brightness.min(100) as u32;
        Ok((
            zone,
            ZoneSetting {
                effect,
                color,
                brightness: ((pct * 255 + 50) / 100) as u8,
                speed: self.speed.clamp(SPEED_MIN, SPEED_MAX),
            },
        ))
    }
}

#[derive(Serialize)]
struct ZoneInfo {
    id: &'static str,
    name: &'static str,
    kind: &'static str,
}

#[derive(Serialize)]
struct EffectInfo {
    id: &'static str,
    label: &'static str,
    uses_color: bool,
    uses_speed: bool,
}

#[derive(Serialize)]
struct UiState {
    zones: Vec<ZoneInfo>,
    effects: Vec<EffectInfo>,
    settings: Vec<ZoneDto>,
    led_counts: Vec<u16>,
}

struct AppState {
    svc: Arc<DeviceService>,
    settings: Mutex<Vec<ZoneDto>>,
}

fn effect_label(e: EffectType) -> &'static str {
    match e {
        EffectType::Static => "Static",
        EffectType::Pulse => "Breathing",
        EffectType::ColorCycle => "Color cycle",
        EffectType::Wave => "Rainbow wave",
        EffectType::Off => "Off",
    }
}

#[tauri::command]
fn get_state(state: tauri::State<'_, AppState>) -> UiState {
    UiState {
        zones: ZONES
            .iter()
            .map(|z| ZoneInfo {
                id: z.id,
                name: z.name,
                kind: match z.kind {
                    ZoneKind::Rgb12V => "12V RGB",
                    ZoneKind::Argb5V => "5V ARGB",
                },
            })
            .collect(),
        effects: EffectType::ALL
            .iter()
            .map(|e| EffectInfo { id: e.id(), label: effect_label(*e), uses_color: e.uses_color(), uses_speed: e.uses_speed() })
            .collect(),
        settings: state.settings.lock().unwrap().clone(),
        led_counts: LED_COUNT_STEPS.iter().map(|(_, n)| *n).collect(),
    }
}

/// Writes the given zone settings to the hardware and remembers them.
#[tauri::command]
async fn apply(state: tauri::State<'_, AppState>, settings: Vec<ZoneDto>) -> Result<(), String> {
    let core: Vec<(Zone, ZoneSetting)> = settings.iter().map(ZoneDto::to_core).collect::<Result<_, _>>()?;
    // D_LED1 is the only ARGB header on this board.
    let dled1_leds = settings
        .iter()
        .zip(&core)
        .find(|(_, (z, _))| z.kind == ZoneKind::Argb5V)
        .map(|(s, _)| s.leds.clamp(1, 1024));
    {
        let mut cur = state.settings.lock().unwrap();
        for s in &settings {
            if let Some(slot) = cur.iter_mut().find(|c| c.id == s.id) {
                *slot = s.clone();
            }
        }
    }
    let svc = state.svc.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        svc.call(move |c| {
            if let Some(n) = dled1_leds {
                c.set_dled1_count(n)?;
            }
            c.apply(&core)
        })
    })
        .await
        .map_err(|e| format!("internal error: {e}"))?;
    result.map_err(|e| {
        log::write(&format!("apply failed: {e}"));
        e.to_string()
    })
}

fn main() {
    log::write("GigaRGB starting");
    let state = AppState {
        svc: Arc::new(DeviceService::start()),
        settings: Mutex::new(ZONES.iter().map(ZoneDto::default_for).collect()),
    };
    let result = tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![get_state, apply])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        log::write(&format!("fatal: {e}"));
    }
}
