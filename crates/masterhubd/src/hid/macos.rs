//! macOS USB port path of a module. hidapi's device path is `DevSrvsID:<id>`, the IORegistry
//! entry ID of the `IOHIDDevice`, whose `LocationID` property encodes the USB port chain (see
//! [`super::parse_location_id`]).

use objc2_core_foundation::{CFNumber, CFRetained, CFString};
use objc2_io_kit::{
    IOObjectRelease, IORegistryEntryCreateCFProperty, IORegistryEntryIDMatching, IOServiceGetMatchingService, kIOMainPortDefault,
};

/// USB controller and port numbers of the device behind a hidapi path.
pub fn usb_location(path: &str) -> Option<(String, Vec<u8>)> {
    let id: u64 = path.strip_prefix("DevSrvsID:")?.parse().ok()?;
    super::parse_location_id(location_id(id)?)
}

/// `LocationID` of the IORegistry entry `id`.
fn location_id(id: u64) -> Option<u32> {
    // SAFETY: the matching dictionary is consumed by IOServiceGetMatchingService; the service it
    // returns is released below and the property is a retained CF object.
    unsafe {
        let matching = IORegistryEntryIDMatching(id)?;
        // A mutable dictionary is a dictionary.
        let service = IOServiceGetMatchingService(kIOMainPortDefault, Some(CFRetained::cast_unchecked(matching)));
        if service == 0 {
            return None;
        }
        let value = IORegistryEntryCreateCFProperty(service, Some(&CFString::from_static_str("LocationID")), None, 0);
        IOObjectRelease(service);
        let n = value?.downcast::<CFNumber>().ok()?.as_i64()?;
        u32::try_from(n).ok()
    }
}
