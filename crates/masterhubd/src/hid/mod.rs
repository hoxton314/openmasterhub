//! HID access to the modules, one backend per OS behind the same API:
//! `enumerate()` and `HidDevice::{open, write_output, get_feature, command, read_timeout}`.

use masterhub_proto::ModuleKind;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{HidDevice, enumerate};

#[cfg(any(windows, target_os = "macos"))]
mod hidapi;
#[cfg(any(windows, target_os = "macos"))]
pub use self::hidapi::{HidDevice, enumerate};
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// A connected MasterHUB module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleInfo {
    pub kind: ModuleKind,
    pub serial: String,
    /// OS device path (`/dev/hidrawN`, `\\?\HID#VID_2516…`, `DevSrvsID:4294971234`).
    pub path: String,
    /// USB port numbers from the root hub down (`3-1.2.2` → `[1, 2, 2]`), used to work out
    /// which Base socket the module is in.
    pub usb_ports: Option<Vec<u8>>,
}

/// Windows device location path → USB port numbers:
/// `PCIROOT(0)#PCI(0801)#PCI(0004)#USBROOT(0)#USB(1)#USB(2)#USB(2)` → `[1, 2, 2]`. Stops at a
/// composite-device interface (`USBMI(n)`).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn parse_location_path(path: &str) -> Option<Vec<u8>> {
    let ports: Vec<u8> = path
        .split('#')
        .take_while(|seg| !seg.starts_with("USBMI("))
        .filter_map(|seg| seg.strip_prefix("USB(")?.strip_suffix(')')?.parse().ok())
        .collect();
    (!ports.is_empty() && path.contains("USBROOT(")).then_some(ports)
}

/// macOS USB location ID → USB port numbers: the top byte is the controller, then one hex digit
/// per hub port from the root down, ending at the first zero: `0x00114300` → `[1, 1, 4, 3]`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn parse_location_id(id: u32) -> Option<Vec<u8>> {
    let ports: Vec<u8> = (0..6).rev().map(|i| ((id >> (i * 4)) & 0xF) as u8).take_while(|&p| p != 0).collect();
    (!ports.is_empty()).then_some(ports)
}

#[cfg(test)]
mod tests {
    use super::{parse_location_id, parse_location_path};

    #[test]
    fn location_ids() {
        assert_eq!(parse_location_id(0x0012_3000), Some(vec![1, 2, 3]));
        assert_eq!(parse_location_id(0x0011_4300), Some(vec![1, 1, 4, 3]));
        assert_eq!(parse_location_id(0x0211_4300), Some(vec![1, 1, 4, 3]));
        assert_eq!(parse_location_id(0x0012_3456), Some(vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(parse_location_id(0x0100_0000), None);
    }

    #[test]
    fn location_paths() {
        assert_eq!(parse_location_path("PCIROOT(0)#PCI(0801)#PCI(0004)#USBROOT(0)#USB(1)#USB(2)#USB(2)"), Some(vec![1, 2, 2]));
        assert_eq!(parse_location_path("PCIROOT(0)#PCI(1400)#USBROOT(0)#USB(1)#USB(1)#USB(4)#USB(4)"), Some(vec![1, 1, 4, 4]));
        assert_eq!(parse_location_path("PCIROOT(0)#PCI(1400)#USBROOT(0)#USB(3)#USBMI(0)"), Some(vec![3]));
        assert_eq!(parse_location_path("ACPI(_SB_)#ACPI(PCI0)"), None);
    }
}
