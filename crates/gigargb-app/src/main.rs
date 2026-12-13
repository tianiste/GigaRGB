#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod events;
mod log;
mod profiles;
mod system;
mod tray;

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager};

use gigargb_core::board::{self, ZONES, ZoneKind};
use gigargb_core::protocol::{EffectType, LED_COUNT_STEPS, Rgb, SPEED_MAX, SPEED_MIN};
use gigargb_core::{Controller, DeviceService, Keyboard, Zone, ZoneSetting};
use serde::{Deserialize, Serialize};

/// Zone id of the Razer keyboard (one zone: the whole backlight).
pub const KEYBOARD_ID: &str = "keyboard";

/// Where a UI zone's setting goes.
#[derive(Clone, Copy, Debug)]
enum Target {
    Board(Zone),
    Keyboard,
}

fn target(id: &str) -> Option<Target> {
    if id == KEYBOARD_ID {
        Some(Target::Keyboard)
    } else {
        board::zone_by_id(id).map(|z| Target::Board(*z))
    }
}

/// Every zone id the app shows, in display order.
fn all_zone_ids() -> Vec<&'static str> {
    ZONES.iter().map(|z| z.id).chain(std::iter::once(KEYBOARD_ID)).collect()
}

/// One device-access service per device: each has its own thread, so no two
/// threads ever touch one device and a slow device never blocks another.
pub struct Devices {
    pub mb: DeviceService<Controller>,
    pub kb: DeviceService<Keyboard>,
}

impl Devices {
    fn start() -> Devices {
        Devices { mb: DeviceService::start("mb"), kb: DeviceService::start("kb") }
    }

    /// Forgets open handles; the next write reconnects.
    pub fn reset_connections(&self) {
        self.mb.reset_connection();
        self.kb.reset_connection();
    }
}

/// One zone's setting as the UI and profiles see it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ZoneDto {
    pub id: String,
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
    fn default_for(id: &str) -> Self {
        ZoneDto { id: id.into(), effect: "static".into(), color: "ffffff".into(), brightness: 100, speed: 5, leds: 32 }
    }

    fn to_core(&self) -> Result<(Target, ZoneSetting), String> {
        let zone = target(&self.id).ok_or(format!("unknown zone '{}'", self.id))?;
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

/// One entry per zone, in display order: known ids taken from `list`,
/// missing ones filled with defaults, unknown ones dropped. Profiles saved
/// before the keyboard existed get a default keyboard entry.
fn normalize(list: &[ZoneDto]) -> Vec<ZoneDto> {
    all_zone_ids()
        .into_iter()
        .map(|id| list.iter().find(|s| s.id == id && s.to_core().is_ok()).cloned().unwrap_or_else(|| ZoneDto::default_for(id)))
        .collect()
}

/// Writes zone settings to the hardware (blocking; runs on the device threads).
/// Every device is written even if another one fails; errors are combined.
fn write_hw(dev: &Devices, settings: &[ZoneDto]) -> Result<(), String> {
    let mut board: Vec<(Zone, ZoneSetting)> = Vec::new();
    let mut dled1_leds = None;
    let mut keyboard = None;
    for s in settings {
        match s.to_core()? {
            (Target::Board(z), set) => {
                if z.kind == ZoneKind::Argb5V {
                    // D_LED1 is the only ARGB header on this board.
                    dled1_leds = Some(s.leds.clamp(1, 1024));
                }
                board.push((z, set));
            }
            (Target::Keyboard, set) => keyboard = Some(set),
        }
    }
    let mut errors = Vec::new();
    if !board.is_empty() {
        let r = dev.mb.call(move |c| {
            if let Some(n) = dled1_leds {
                c.set_dled1_count(n)?;
            }
            c.apply(&board)
        });
        if let Err(e) = r {
            errors.push(e.to_string());
        }
    }
    if let Some(set) = keyboard {
        if let Err(e) = dev.kb.call(move |k| k.apply(&set)) {
            errors.push(e.to_string());
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        let msg = errors.join("; ");
        log::write(&format!("write failed: {msg}"));
        Err(msg)
    }
}

#[derive(Serialize)]
struct ZoneInfo {
    id: &'static str,
    name: &'static str,
    kind: &'static str,
    /// False where the hardware effects have no speed setting (the keyboard).
    has_speed: bool,
}

#[derive(Serialize)]
struct EffectInfo {
    id: &'static str,
    label: &'static str,
    uses_color: bool,
    uses_speed: bool,
}

#[derive(Serialize)]
struct ProfilesInfo {
    names: Vec<String>,
    default: Option<String>,
    active: Option<String>,
}

#[derive(Serialize)]
struct UiState {
    zones: Vec<ZoneInfo>,
    effects: Vec<EffectInfo>,
    settings: Vec<ZoneDto>,
    led_counts: Vec<u16>,
    profiles: ProfilesInfo,
    /// Last hardware error, if the most recent write failed (e.g. at startup).
    error: Option<String>,
}

pub struct AppState {
    pub devices: Arc<Devices>,
    settings: Mutex<Vec<ZoneDto>>,
    store: Mutex<profiles::Store>,
    active: Mutex<Option<String>>,
    last_error: Mutex<Option<String>>,
}

impl AppState {
    fn profiles_info(&self) -> ProfilesInfo {
        let store = self.store.lock().unwrap();
        ProfilesInfo {
            names: store.profiles.keys().cloned().collect(),
            default: store.default.clone(),
            active: self.active.lock().unwrap().clone(),
        }
    }

    fn set_result(&self, r: &Result<(), String>) {
        *self.last_error.lock().unwrap() = r.as_ref().err().cloned();
    }

    /// Makes `name` the active profile and returns its settings (not written yet).
    fn select_profile(&self, name: &str) -> Result<Vec<ZoneDto>, String> {
        let list = {
            let store = self.store.lock().unwrap();
            normalize(store.profiles.get(name).ok_or(format!("no profile named '{name}'"))?)
        };
        *self.settings.lock().unwrap() = list.clone();
        *self.active.lock().unwrap() = Some(name.to_owned());
        Ok(list)
    }
}

/// Tells an open window that settings, profiles or the error changed.
fn notify_ui(app: &AppHandle) {
    let _ = app.emit("state-changed", ());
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
                has_speed: true,
            })
            .chain(std::iter::once(ZoneInfo { id: KEYBOARD_ID, name: "Razer Huntsman V2 TKL", kind: "Keyboard", has_speed: false }))
            .collect(),
        effects: EffectType::ALL
            .iter()
            .map(|e| EffectInfo { id: e.id(), label: effect_label(*e), uses_color: e.uses_color(), uses_speed: e.uses_speed() })
            .collect(),
        settings: state.settings.lock().unwrap().clone(),
        led_counts: LED_COUNT_STEPS.iter().map(|(_, n)| *n).collect(),
        profiles: state.profiles_info(),
        error: state.last_error.lock().unwrap().clone(),
    }
}

async fn write_async(state: &AppState, settings: Vec<ZoneDto>) -> Result<(), String> {
    let devices = state.devices.clone();
    let r = tauri::async_runtime::spawn_blocking(move || write_hw(&devices, &settings))
        .await
        .map_err(|e| format!("internal error: {e}"))?;
    state.set_result(&r);
    r
}

/// Writes the given zone settings to the hardware and remembers them.
#[tauri::command]
async fn apply(state: tauri::State<'_, AppState>, settings: Vec<ZoneDto>) -> Result<(), String> {
    for s in &settings {
        s.to_core()?;
    }
    {
        let mut cur = state.settings.lock().unwrap();
        for s in &settings {
            if let Some(slot) = cur.iter_mut().find(|c| c.id == s.id) {
                *slot = s.clone();
            }
        }
    }
    write_async(&state, settings).await
}

/// Loads a profile into the editor and writes it to the hardware.
/// The profile is loaded even if the hardware write fails; the error is returned.
#[tauri::command]
async fn load_profile(state: tauri::State<'_, AppState>, name: String) -> Result<(), String> {
    let list = state.select_profile(&name)?;
    write_async(&state, list).await
}

/// Saves the current settings under `name` (creates or overwrites).
#[tauri::command]
fn save_profile(app: AppHandle, state: tauri::State<'_, AppState>, name: String) -> Result<(), String> {
    save_profile_inner(&state, name)?;
    tray::refresh(&app);
    Ok(())
}

fn save_profile_inner(state: &AppState, name: String) -> Result<(), String> {
    let name = profiles::clean_name(&name)?;
    let current = state.settings.lock().unwrap().clone();
    let mut store = state.store.lock().unwrap();
    let mut next = store.clone();
    next.profiles.insert(name.clone(), current);
    if next.default.is_none() {
        next.default = Some(name.clone()); // first profile becomes the startup default
    }
    profiles::save(&next)?;
    *store = next;
    *state.active.lock().unwrap() = Some(name);
    Ok(())
}

#[tauri::command]
fn delete_profile(app: AppHandle, state: tauri::State<'_, AppState>, name: String) -> Result<(), String> {
    delete_profile_inner(&state, name)?;
    tray::refresh(&app);
    Ok(())
}

fn delete_profile_inner(state: &AppState, name: String) -> Result<(), String> {
    let mut store = state.store.lock().unwrap();
    let mut next = store.clone();
    if next.profiles.remove(&name).is_none() {
        return Err(format!("no profile named '{name}'"));
    }
    if next.default.as_deref() == Some(name.as_str()) {
        next.default = None;
    }
    profiles::save(&next)?;
    *store = next;
    let mut active = state.active.lock().unwrap();
    if active.as_deref() == Some(name.as_str()) {
        *active = None;
    }
    Ok(())
}

/// Makes `name` the startup profile, or clears it with `None`.
#[tauri::command]
fn set_default_profile(app: AppHandle, state: tauri::State<'_, AppState>, name: Option<String>) -> Result<(), String> {
    set_default_inner(&state, name)?;
    tray::refresh(&app);
    Ok(())
}

fn set_default_inner(state: &AppState, name: Option<String>) -> Result<(), String> {
    let mut store = state.store.lock().unwrap();
    if let Some(n) = &name {
        if !store.profiles.contains_key(n) {
            return Err(format!("no profile named '{n}'"));
        }
    }
    let mut next = store.clone();
    next.default = name;
    profiles::save(&next)?;
    *store = next;
    Ok(())
}

fn main() {
    log::write("GigaRGB starting");
    let store = profiles::load();
    let startup = store.default.as_ref().and_then(|d| store.profiles.get(d).map(|p| (d.clone(), normalize(p))));
    let (settings, active) = match &startup {
        Some((name, list)) => (list.clone(), Some(name.clone())),
        None => (all_zone_ids().into_iter().map(ZoneDto::default_for).collect(), None),
    };
    let state = AppState {
        devices: Arc::new(Devices::start()),
        settings: Mutex::new(settings),
        store: Mutex::new(store),
        active: Mutex::new(active),
        last_error: Mutex::new(None),
    };
    let start_in_tray = std::env::args().any(|a| a == "--tray");
    let app = tauri::Builder::default()
        // A second launch (e.g. from the Start menu while autostart already
        // runs it) just opens the existing window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)))
        .manage(state)
        .setup(move |app| {
            let handle = app.handle().clone();
            tray::create(&handle)?;
            system::refresh_autostart_path();
            if !start_in_tray {
                tray::show_main(&handle);
            }
            // Apply the default profile in the background; the window opens at once.
            if let Some((name, list)) = startup {
                let h = handle.clone();
                std::thread::spawn(move || {
                    let st = h.state::<AppState>();
                    let r = write_hw(&st.devices, &list);
                    log::write(&match &r {
                        Ok(()) => format!("applied startup profile '{name}'"),
                        Err(e) => format!("startup profile '{name}' not applied: {e}"),
                    });
                    st.set_result(&r);
                    notify_ui(&h);
                });
            }
            // Resume / reconnect handling.
            let (tx, rx) = std::sync::mpsc::channel();
            system::start(tx);
            std::thread::Builder::new().name("gigargb-events".into()).spawn(move || events::run(handle, rx))?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            apply,
            load_profile,
            save_profile,
            delete_profile,
            set_default_profile
        ])
        .build(tauri::generate_context!());
    let app = match app {
        Ok(a) => a,
        Err(e) => {
            log::write(&format!("fatal: {e}"));
            return;
        }
    };
    app.run(|_app, event| {
        // Closing the window only closes the window: keep running in the tray.
        // Quit from the tray menu calls exit(0), which carries a code.
        if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
            api.prevent_exit();
        }
    });
}
