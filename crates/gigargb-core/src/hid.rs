//! Minimal Windows HID access, restricted to the allowlisted controller.
//!
//! Device paths are filtered by VID/PID text *before* anything is opened, so
//! unknown devices are never touched. A candidate is then opened with zero
//! access rights to confirm VID/PID and usage page/usage, and only then
//! reopened for read/write.

use std::ptr::null;
use std::time::Duration;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature,
    HidD_GetHidGuid, HidD_GetPreparsedData, HidD_SetFeature, HidP_GetCaps,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_sys::core::GUID;

use crate::error::{Error, Result};

const HIDP_STATUS_SUCCESS: i32 = 0x0011_0000;

/// One allowlist entry: everything a HID collection must match to be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSpec {
    /// Shown in errors.
    pub name: &'static str,
    pub vid: u16,
    pub pid: u16,
    /// USB interface number (`MI_xx` in the path), if the device has several.
    pub interface: Option<u8>,
    pub usage_page: u16,
    pub usage: u16,
    /// Which report type carries commands, and its length including the report ID.
    pub report: ReportLen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportLen {
    /// Commands are feature reports (HidD_SetFeature / HidD_GetFeature).
    Feature(u16),
    /// Commands are output reports, answers input reports (WriteFile / ReadFile).
    Output(u16),
}

/// The motherboard's RGB controller (ITE IT8297, collection COL02).
pub const IT8297: DeviceSpec = DeviceSpec {
    name: "RGB controller (ITE IT8297, USB 048D:8297)",
    vid: crate::protocol::VID,
    pid: crate::protocol::PID,
    interface: None,
    usage_page: crate::protocol::USAGE_PAGE,
    usage: crate::protocol::USAGE,
    report: ReportLen::Feature(crate::protocol::PACKET_LEN as u16),
};

/// Razer Huntsman V2 Tenkeyless, lighting control interface MI_03.
pub const HUNTSMAN_V2_TKL: DeviceSpec = DeviceSpec {
    name: "Razer Huntsman V2 Tenkeyless (USB 1532:026B)",
    vid: crate::razer::VID,
    pid: crate::razer::PID,
    interface: Some(crate::razer::INTERFACE),
    usage_page: crate::razer::USAGE_PAGE,
    usage: crate::razer::USAGE,
    report: ReportLen::Feature(crate::razer::REPORT_LEN as u16),
};

/// Logitech LIGHTSPEED receiver of the G502, HID++ long collection (MI_02 COL02).
pub const G502_RECEIVER: DeviceSpec = DeviceSpec {
    name: "Logitech G502 LIGHTSPEED receiver (USB 046D:C539)",
    vid: crate::logitech::VID,
    pid: crate::logitech::PID,
    interface: Some(crate::logitech::INTERFACE),
    usage_page: crate::logitech::USAGE_PAGE,
    usage: crate::logitech::USAGE,
    report: ReportLen::Output(crate::logitech::REPORT_LEN as u16),
};

fn last_error(op: &'static str) -> Error {
    Error::Os { op, code: unsafe { GetLastError() } }
}

/// True if a device path names the spec's VID/PID (and interface, if given).
fn path_matches(spec: &DeviceSpec, path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains(&format!("vid_{:04x}&pid_{:04x}", spec.vid, spec.pid))
        && spec.interface.is_none_or(|i| p.contains(&format!("&mi_{i:02x}")))
}

/// Lists HID interface paths whose path text matches the spec.
fn candidate_paths(spec: &DeviceSpec) -> Result<Vec<String>> {
    let mut out = Vec::new();
    unsafe {
        let mut guid: GUID = std::mem::zeroed();
        HidD_GetHidGuid(&mut guid);
        let set = SetupDiGetClassDevsW(&guid, null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set as isize == -1 {
            return Err(last_error("SetupDiGetClassDevsW"));
        }
        let mut i = 0u32;
        loop {
            let mut did: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            did.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, null(), &guid, i, &mut did) == 0 {
                break; // ERROR_NO_MORE_ITEMS
            }
            i += 1;
            let mut needed = 0u32;
            SetupDiGetDeviceInterfaceDetailW(set, &did, std::ptr::null_mut(), 0, &mut needed, std::ptr::null_mut());
            if needed == 0 {
                continue;
            }
            // u64 buffer for alignment of the detail struct.
            let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &did, detail, needed, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                continue;
            }
            let p = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
            let max = (needed as usize - 4) / 2;
            let len = (0..max).position(|k| *p.add(k) == 0).unwrap_or(max);
            let path = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            if path_matches(spec, &path) {
                out.push(path);
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    Ok(out)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Owned HID handle; closed on drop.
pub struct HidDevice {
    handle: HANDLE,
    path: String,
}

// The handle is only ever used by one thread at a time (moved into the
// device service thread); it is not shared.
unsafe impl Send for HidDevice {}

impl Drop for HidDevice {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}

impl HidDevice {
    fn open_raw(path: &str, access: u32, flags: u32) -> Result<HidDevice> {
        let w = wide(path);
        let h = unsafe {
            CreateFileW(w.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, flags, std::ptr::null_mut())
        };
        if h == INVALID_HANDLE_VALUE {
            return Err(last_error("CreateFileW"));
        }
        Ok(HidDevice { handle: h, path: path.to_owned() })
    }

    /// (vid, pid, usage_page, usage, report length of kind), read without any I/O to the device.
    fn identity(&self, kind: ReportLen) -> Option<(u16, u16, u16, u16, ReportLen)> {
        unsafe {
            let mut attrs: HIDD_ATTRIBUTES = std::mem::zeroed();
            attrs.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
            if HidD_GetAttributes(self.handle, &mut attrs) == 0 {
                return None;
            }
            let mut pp = 0;
            if HidD_GetPreparsedData(self.handle, &mut pp) == 0 {
                return None;
            }
            let mut caps: HIDP_CAPS = std::mem::zeroed();
            let st = HidP_GetCaps(pp, &mut caps);
            HidD_FreePreparsedData(pp);
            if st != HIDP_STATUS_SUCCESS {
                return None;
            }
            let len = match kind {
                ReportLen::Feature(_) => ReportLen::Feature(caps.FeatureReportByteLength),
                ReportLen::Output(_) => ReportLen::Output(caps.OutputReportByteLength),
            };
            Some((attrs.VendorID, attrs.ProductID, caps.UsagePage, caps.Usage, len))
        }
    }

    /// Finds and opens the collection matching `spec` for read/write.
    pub fn open(spec: &DeviceSpec) -> Result<HidDevice> {
        for path in candidate_paths(spec)? {
            let Ok(probe) = HidDevice::open_raw(&path, 0, 0) else { continue };
            let Some(id) = probe.identity(spec.report) else { continue };
            drop(probe);
            if id == (spec.vid, spec.pid, spec.usage_page, spec.usage, spec.report) {
                // Output-report devices need overlapped I/O for reads with a timeout.
                let flags = if matches!(spec.report, ReportLen::Output(_)) { FILE_FLAG_OVERLAPPED } else { 0 };
                return HidDevice::open_raw(&path, GENERIC_READ | GENERIC_WRITE, flags);
            }
        }
        Err(Error::NotFound(spec.name))
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// Sends a feature report; `buf[0]` is the report ID.
    pub fn set_feature(&self, buf: &[u8]) -> Result<()> {
        let ok = unsafe { HidD_SetFeature(self.handle, buf.as_ptr() as _, buf.len() as u32) };
        if ok == 0 { Err(last_error("HidD_SetFeature")) } else { Ok(()) }
    }

    /// Reads a feature report into `buf`; set `buf[0]` to the report ID first.
    pub fn get_feature(&self, buf: &mut [u8]) -> Result<()> {
        let ok = unsafe { HidD_GetFeature(self.handle, buf.as_mut_ptr() as _, buf.len() as u32) };
        if ok == 0 { Err(last_error("HidD_GetFeature")) } else { Ok(()) }
    }

    /// Runs one overlapped ReadFile/WriteFile, waiting at most 	imeout.
    /// Returns Ok(None) on timeout (the I/O is cancelled before returning).
    fn overlapped_io(&self, write: bool, buf: *mut u8, len: u32, timeout: Duration) -> Result<Option<u32>> {
        let op = if write { "WriteFile" } else { "ReadFile" };
        unsafe {
            let event = CreateEventW(null(), 1, 0, null());
            if event.is_null() {
                return Err(last_error("CreateEventW"));
            }
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = event;
            let ok = if write {
                WriteFile(self.handle, buf, len, std::ptr::null_mut(), &mut ov)
            } else {
                ReadFile(self.handle, buf, len, std::ptr::null_mut(), &mut ov)
            };
            let mut result = Ok(None);
            if ok == 0 && GetLastError() != ERROR_IO_PENDING {
                result = Err(last_error(op));
            } else {
                let ms = timeout.as_millis().min(u32::MAX as u128) as u32;
                if WaitForSingleObject(event, ms) != WAIT_OBJECT_0 {
                    CancelIoEx(self.handle, &ov);
                }
                // Always collect the result so the buffer is no longer in use.
                let mut n = 0u32;
                if GetOverlappedResult(self.handle, &ov, &mut n, 1) != 0 {
                    result = Ok(Some(n));
                } else if GetLastError() != ERROR_OPERATION_ABORTED {
                    result = Err(last_error(op));
                }
            }
            CloseHandle(event);
            result
        }
    }

    /// Sends an output report; uf[0] is the report ID.
    pub fn write_output(&self, buf: &[u8]) -> Result<()> {
        match self.overlapped_io(true, buf.as_ptr() as *mut u8, buf.len() as u32, Duration::from_secs(1))? {
            Some(_) => Ok(()),
            None => Err(Error::Device("timed out sending to the device".into())),
        }
    }

    /// Reads one input report into uf; Ok(false) if none arrived in time.
    pub fn read_input(&self, buf: &mut [u8], timeout: Duration) -> Result<bool> {
        Ok(self.overlapped_io(false, buf.as_mut_ptr(), buf.len() as u32, timeout)?.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::{G502_RECEIVER, HUNTSMAN_V2_TKL, IT8297, path_matches};

    #[test]
    fn allowlist_by_path() {
        assert!(path_matches(&IT8297, r"\\?\hid#vid_048d&pid_8297&col02#7&1a7dc604&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}"));
        assert!(path_matches(&IT8297, r"\\?\HID#VID_048D&PID_8297&COL01#x"));
        assert!(!path_matches(&IT8297, r"\\?\hid#vid_046d&pid_c52b&mi_02#x"));
        assert!(!path_matches(&IT8297, r"\\?\hid#vid_048d&pid_5702#x"));
    }

    #[test]
    fn keyboard_only_on_its_control_interface() {
        assert!(path_matches(&HUNTSMAN_V2_TKL, r"\\?\hid#vid_1532&pid_026b&mi_03#8&1c85f883&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"));
        assert!(!path_matches(&HUNTSMAN_V2_TKL, r"\\?\hid#vid_1532&pid_026b&mi_00#8&beba29&0&0000#x"));
        assert!(!path_matches(&HUNTSMAN_V2_TKL, r"\\?\hid#vid_1532&pid_026b&mi_04&col01#x"));
        assert!(!path_matches(&HUNTSMAN_V2_TKL, r"\\?\hid#vid_1532&pid_0000&mi_03#x"));
    }

    #[test]
    fn mouse_only_on_the_receiver_hidpp_interface() {
        assert!(path_matches(&G502_RECEIVER, r"\\?\hid#vid_046d&pid_c539&mi_02&col02#8&235dfeeb&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}"));
        assert!(!path_matches(&G502_RECEIVER, r"\\?\hid#vid_046d&pid_c539&mi_01&col01#x"));
        assert!(!path_matches(&G502_RECEIVER, r"\\?\hid#vid_046d&pid_c539&mi_00#x"));
    }
}