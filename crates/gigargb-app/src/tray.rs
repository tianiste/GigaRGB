//! Tray icon, its menu, and the main window's lifecycle.
//!
//! Closing the window destroys it (freeing the WebView2 memory); the app keeps
//! running in the tray. Opening it again builds a fresh window.

use tauri::menu::{CheckMenuItem, Menu, MenuBuilder, MenuItem, SubmenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewWindowBuilder};

use crate::{AppState, log, notify_ui, system, write_hw};

const TRAY_ID: &str = "main";
const PROFILE_PREFIX: &str = "profile:";

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let Some(cfg) = app.config().app.windows.first().cloned() else { return };
    match WebviewWindowBuilder::from_config(app, &cfg).and_then(|b| b.build()) {
        Ok(w) => {
            let _ = w.set_focus();
        }
        Err(e) => log::write(&format!("cannot open window: {e}")),
    }
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let st = app.state::<AppState>();
    let info = st.profiles_info();
    let mut sub = SubmenuBuilder::new(app, "Profiles");
    if info.names.is_empty() {
        sub = sub.item(&MenuItem::with_id(app, "noprofiles", "(no profiles saved)", false, None::<&str>)?);
    }
    for n in &info.names {
        let label = if info.default.as_deref() == Some(n.as_str()) { format!("{n} â˜…") } else { n.clone() };
        let item = CheckMenuItem::with_id(
            app,
            format!("{PROFILE_PREFIX}{n}"),
            label,
            true,
            info.active.as_deref() == Some(n.as_str()),
            None::<&str>,
        )?;
        sub = sub.item(&item);
    }
    MenuBuilder::new(app)
        .item(&MenuItem::with_id(app, "open", "Open GigaRGB", true, None::<&str>)?)
        .item(&sub.build()?)
        .separator()
        .item(&CheckMenuItem::with_id(app, "autostart", "Start with Windows", true, system::autostart_enabled(), None::<&str>)?)
        .separator()
        .item(&MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?)
        .build()
}

/// Rebuilds the menu (after profiles or autostart change).
pub fn refresh(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        match build_menu(app) {
            Ok(m) => {
                let _ = tray.set_menu(Some(m));
            }
            Err(e) => log::write(&format!("tray menu: {e}")),
        }
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => show_main(app),
        "quit" => app.exit(0),
        "autostart" => {
            let on = !system::autostart_enabled();
            match system::set_autostart(on) {
                Ok(()) => log::write(if on { "start with Windows: on" } else { "start with Windows: off" }),
                Err(e) => log::write(&e),
            }
            refresh(app);
        }
        _ => {
            if let Some(name) = id.strip_prefix(PROFILE_PREFIX) {
                let st = app.state::<AppState>();
                match st.select_profile(name) {
                    Ok(list) => {
                        let app2 = app.clone();
                        // Never block the UI thread on hardware I/O.
                        std::thread::spawn(move || {
                            let st = app2.state::<AppState>();
                            let r = write_hw(&st.devices, &list);
                            st.set_result(&r);
                            notify_ui(&app2);
                        });
                    }
                    Err(e) => log::write(&e),
                }
                refresh(app);
                notify_ui(app);
            }
        }
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let icon = app.default_window_icon().cloned().ok_or_else(|| tauri::Error::AssetNotFound("icon".into()))?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("GigaRGB")
        .menu(&build_menu(app)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| on_menu(app, ev.id().as_ref()))
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}
