//! Windows USB port path of a module, from the Configuration Manager: the HID device's parent
//! USB device has a `DEVPKEY_Device_LocationPaths` entry like
//! `PCIROOT(0)#PCI(0801)#PCI(0004)#USBROOT(0)#USB(1)#USB(2)#USB(2)`, whose `USB(n)` segments are
//! the same port numbers Linux shows in sysfs.

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_Interface_PropertyW, CM_Get_DevNode_PropertyW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL,
    CM_Locate_DevNodeW, CR_SUCCESS,
};
use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPKEY_Device_LocationPaths, DEVPROPTYPE};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Read a string or string-list property into a list of strings.
fn strings(buf: &[u16]) -> Vec<String> {
    buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

/// USB controller and port numbers of the device behind a HID interface path.
pub fn usb_location(interface_path: &str) -> Option<(String, Vec<u8>)> {
    // Interface path → device instance ID → devnode.
    let path = wide(interface_path);
    let mut ty: DEVPROPTYPE = 0;
    let mut buf = vec![0u16; 512];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: all pointers are valid for the sizes passed.
    let cr = unsafe {
        CM_Get_Device_Interface_PropertyW(path.as_ptr(), &DEVPKEY_Device_InstanceId, &mut ty, buf.as_mut_ptr().cast(), &mut size, 0)
    };
    if cr != CR_SUCCESS {
        return None;
    }
    let instance = wide(strings(&buf).first()?);
    let mut devinst = 0u32;
    // SAFETY: as above.
    if unsafe { CM_Locate_DevNodeW(&mut devinst, instance.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
        return None;
    }
    // The HID devnode has no location; walk up to the USB device.
    for _ in 0..4 {
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: as above.
        let cr = unsafe {
            CM_Get_DevNode_PropertyW(devinst, &DEVPKEY_Device_LocationPaths, &mut ty, buf.as_mut_ptr().cast(), &mut size, 0)
        };
        if cr == CR_SUCCESS
            && let Some(location) = strings(&buf[..size as usize / 2]).iter().find_map(|p| super::parse_location_path(p))
        {
            return Some(location);
        }
        let mut parent = 0u32;
        // SAFETY: as above.
        if unsafe { CM_Get_Parent(&mut parent, devinst, 0) } != CR_SUCCESS {
            return None;
        }
        devinst = parent;
    }
    None
}
