//! Windows integration: resume notifications, controller arrival/removal
//! notifications and the "start with Windows" registry value.
//!
//! All notifications are event-driven callbacks from Windows (no polling).
//! They only push a `SysEvent` into a channel; the app handles it on its own
//! thread.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::mpsc::Sender;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL, CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL,
    CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CM_Register_Notification,
    CR_SUCCESS, HCMNOTIFICATION,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetHidGuid;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, REG_SZ,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC};
use windows_sys::core::GUID;

use crate::log;

/// An allowlisted device whose arrival/removal we watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dev {
    Board,
    Keyboard,
}

impl Dev {
    pub fn name(self) -> &'static str {
        match self {
            Dev::Board => "RGB controller",
            Dev::Keyboard => "keyboard",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SysEvent {
    Resumed,
    Arrived(Dev),
    Removed(Dev),
}

/// Same allowlist as the core: the IT8297 RGB collection and the keyboard's
/// lighting interface only.
fn dev_for_link(link: &str) -> Option<Dev> {
    if link.contains("vid_048d&pid_8297") && link.contains("col02") {
        Some(Dev::Board)
    } else if link.contains("vid_1532&pid_026b&mi_03") {
        Some(Dev::Keyboard)
    } else {
        None
    }
}

static SINK: Mutex<Option<Sender<SysEvent>>> = Mutex::new(None);

fn emit(e: SysEvent) {
    if let Some(tx) = SINK.lock().ok().and_then(|g| g.clone()) {
        let _ = tx.send(e);
    }
}

unsafe extern "system" fn power_cb(_ctx: *const c_void, kind: u32, _setting: *const c_void) -> u32 {
    if kind == PBT_APMRESUMEAUTOMATIC {
        emit(SysEvent::Resumed);
    }
    0
}

unsafe extern "system" fn device_cb(
    _h: HCMNOTIFICATION,
    _ctx: *const c_void,
    action: CM_NOTIFY_ACTION,
    data: *const CM_NOTIFY_EVENT_DATA,
    size: u32,
) -> u32 {
    if data.is_null() || size as usize <= size_of::<CM_NOTIFY_EVENT_DATA>() - 2 {
        return 0;
    }
    // SymbolicLink is a NUL-terminated UTF-16 string starting inside the struct.
    let link = unsafe {
        let p = std::ptr::addr_of!((*data).u.DeviceInterface.SymbolicLink) as *const u16;
        let max = (size as usize - (p as usize - data as usize)) / 2;
        let len = (0..max).position(|k| *p.add(k) == 0).unwrap_or(max);
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len)).to_ascii_lowercase()
    };
    let Some(dev) = dev_for_link(&link) else { return 0 };
    match action {
        CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL => emit(SysEvent::Arrived(dev)),
        CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL => emit(SysEvent::Removed(dev)),
        _ => {}
    }
    0
}

/// Registers for resume and HID arrival/removal notifications. Registrations
/// live for the whole process (they are intentionally never unregistered).
pub fn start(tx: Sender<SysEvent>) {
    *SINK.lock().unwrap() = Some(tx);
    unsafe {
        // Must outlive the registration: leak one small struct.
        let params: &'static mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS =
            Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(power_cb), Context: std::ptr::null_mut() }));
        let mut h: *mut c_void = std::ptr::null_mut();
        let r = PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, params as *mut _ as *mut c_void, &mut h);
        if r != ERROR_SUCCESS {
            log::write(&format!("resume notifications unavailable (error {r})"));
        }

        let mut filter: CM_NOTIFY_FILTER = std::mem::zeroed();
        filter.cbSize = size_of::<CM_NOTIFY_FILTER>() as u32;
        filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
        let mut guid: GUID = std::mem::zeroed();
        HidD_GetHidGuid(&mut guid);
        filter.u.DeviceInterface.ClassGuid = guid;
        let mut hn: HCMNOTIFICATION = std::mem::zeroed();
        let r = CM_Register_Notification(&filter, std::ptr::null(), Some(device_cb), &mut hn);
        if r != CR_SUCCESS {
            log::write(&format!("device notifications unavailable (CONFIGRET {r})"));
        }
    }
}

// ---------------------------------------------------------------- autostart

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "GigaRGB";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn run_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find own exe: {e}"))?;
    Ok(format!("\"{}\" --tray", exe.display()))
}

fn read_run_value() -> Option<String> {
    let (key, name) = (wide(RUN_KEY), wide(RUN_VALUE));
    unsafe {
        let mut size = 0u32;
        if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) != ERROR_SUCCESS {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut size) != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

pub fn autostart_enabled() -> bool {
    read_run_value().is_some()
}

/// Adds or removes the HKCU Run value that starts GigaRGB in the tray.
pub fn set_autostart(on: bool) -> Result<(), String> {
    let (key, name) = (wide(RUN_KEY), wide(RUN_VALUE));
    let r = unsafe {
        if on {
            let cmd = wide(&run_command()?);
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, cmd.as_ptr() as *const c_void, (cmd.len() * 2) as u32)
        } else {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
            if r == 2 { ERROR_SUCCESS } else { r } // already absent
        }
    };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(format!("cannot update startup entry (Windows error {r})")) }
}

/// If autostart is on but points at another exe (the app was moved), fix it.
pub fn refresh_autostart_path() {
    if let (Some(cur), Ok(want)) = (read_run_value(), run_command()) {
        if cur != want {
            match set_autostart(true) {
                Ok(()) => log::write("startup entry updated to the current exe path"),
                Err(e) => log::write(&e),
            }
        }
    }
}
