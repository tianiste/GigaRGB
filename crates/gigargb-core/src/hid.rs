//! Minimal Windows HID access, restricted to the allowlisted controller.
//!
//! Device paths are filtered by VID/PID text *before* anything is opened, so
//! unknown devices are never touched. A candidate is then opened with zero
//! access rights to confirm VID/PID and usage page/usage, and only then
//! reopened for read/write.

use std::ptr::null;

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
    CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::core::GUID;

use crate::error::{Error, Result};
use crate::protocol::{PACKET_LEN, PID, Packet, REPORT_ID, USAGE, USAGE_PAGE, VID};

const HIDP_STATUS_SUCCESS: i32 = 0x0011_0000;

fn last_error(op: &'static str) -> Error {
    Error::Os { op, code: unsafe { GetLastError() } }
}

/// True if a device path names the allowlisted VID/PID.
fn path_is_allowlisted(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains(&format!("vid_{VID:04x}&pid_{PID:04x}"))
}

/// Lists HID interface paths whose path text matches the allowlist.
fn candidate_paths() -> Result<Vec<String>> {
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
            if path_is_allowlisted(&path) {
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
    fn open_raw(path: &str, access: u32) -> Result<HidDevice> {
        let w = wide(path);
        let h = unsafe {
            CreateFileW(w.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, std::ptr::null_mut())
        };
        if h == INVALID_HANDLE_VALUE {
            return Err(last_error("CreateFileW"));
        }
        Ok(HidDevice { handle: h, path: path.to_owned() })
    }

    /// (vid, pid, usage_page, usage, feature_len), read without any I/O to the device.
    fn identity(&self) -> Option<(u16, u16, u16, u16, u16)> {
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
            Some((attrs.VendorID, attrs.ProductID, caps.UsagePage, caps.Usage, caps.FeatureReportByteLength))
        }
    }

    /// Finds and opens the allowlisted RGB collection for read/write.
    pub fn open_controller() -> Result<HidDevice> {
        for path in candidate_paths()? {
            let Ok(probe) = HidDevice::open_raw(&path, 0) else { continue };
            let Some(id) = probe.identity() else { continue };
            drop(probe);
            if id == (VID, PID, USAGE_PAGE, USAGE, PACKET_LEN as u16) {
                return HidDevice::open_raw(&path, GENERIC_READ | GENERIC_WRITE);
            }
        }
        Err(Error::NotFound)
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn set_feature(&self, p: &Packet) -> Result<()> {
        debug_assert_eq!(p[0], REPORT_ID);
        let ok = unsafe { HidD_SetFeature(self.handle, p.as_ptr() as _, PACKET_LEN as u32) };
        if ok == 0 { Err(last_error("HidD_SetFeature")) } else { Ok(()) }
    }

    pub fn get_feature(&self) -> Result<Packet> {
        let mut p = [0u8; PACKET_LEN];
        p[0] = REPORT_ID;
        let ok = unsafe { HidD_GetFeature(self.handle, p.as_mut_ptr() as _, PACKET_LEN as u32) };
        if ok == 0 { Err(last_error("HidD_GetFeature")) } else { Ok(p) }
    }
}

#[cfg(test)]
mod tests {
    use super::path_is_allowlisted;

    #[test]
    fn allowlist_by_path() {
        assert!(path_is_allowlisted(r"\\?\hid#vid_048d&pid_8297&col02#7&1a7dc604&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}"));
        assert!(path_is_allowlisted(r"\\?\HID#VID_048D&PID_8297&COL01#x"));
        assert!(!path_is_allowlisted(r"\\?\hid#vid_046d&pid_c52b&mi_02#x"));
        assert!(!path_is_allowlisted(r"\\?\hid#vid_048d&pid_5702#x"));
    }
}
