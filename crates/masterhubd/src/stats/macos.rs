//! CPU and RAM usage from the Mach host statistics, GPU load from the graphics driver's
//! statistics and temperatures from the SMC (System Management Controller). None of these need
//! a permission.
// `libc` marks the Mach calls deprecated in favour of the `mach2` crate; they are stable
// system calls, so this avoids a dependency for two of them.
#![allow(deprecated)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};

use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_io_kit::{
    IOConnectCallStructMethod, IOIteratorNext, IOObjectRelease, IORegistryEntryCreateCFProperty, IOServiceClose,
    IOServiceGetMatchingService, IOServiceGetMatchingServices, IOServiceMatching, IOServiceOpen, io_connect_t,
    kIOMainPortDefault,
};

/// Cumulative (idle, total) CPU ticks of all cores since boot.
pub fn cpu_times() -> Option<(u64, u64)> {
    // SAFETY: the out-struct is plain data and `count` is its size in `integer_t`s.
    let info = unsafe {
        let mut info: libc::host_cpu_load_info = zeroed();
        let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
        let kr = libc::host_statistics(
            libc::mach_host_self(),
            libc::HOST_CPU_LOAD_INFO,
            (&raw mut info).cast(),
            &mut count,
        );
        (kr == libc::KERN_SUCCESS).then_some(info)?
    };
    let ticks = info.cpu_ticks.map(u64::from);
    Some((ticks[libc::CPU_STATE_IDLE as usize], ticks.iter().sum()))
}

/// Used memory as Activity Monitor counts it (app + wired + compressed) over physical memory.
pub fn ram_usage() -> Option<f32> {
    let mut total: u64 = 0;
    let mut len = size_of::<u64>();
    // SAFETY: `hw.memsize` is a u64 and `len` is its size.
    let ok = unsafe { libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut total).cast(), &mut len, std::ptr::null_mut(), 0) } == 0;
    if !ok || total == 0 {
        return None;
    }
    // SAFETY: as in `cpu_times`.
    let vm = unsafe {
        let mut vm: libc::vm_statistics64 = zeroed();
        let mut count = libc::HOST_VM_INFO64_COUNT;
        let kr = libc::host_statistics64(libc::mach_host_self(), libc::HOST_VM_INFO64, (&raw mut vm).cast(), &mut count);
        (kr == libc::KERN_SUCCESS).then_some(vm)?
    };
    // SAFETY: a plain read of a constant the kernel sets at startup.
    let page = unsafe { libc::vm_page_size } as u64;
    let app = u64::from(vm.internal_page_count).saturating_sub(u64::from(vm.purgeable_count));
    let used = (app + u64::from(vm.wire_count) + u64::from(vm.compressor_page_count)) * page;
    Some((used as f64 / total as f64).clamp(0.0, 1.0) as f32)
}

/// GPU load: the highest "Device Utilization %" of the graphics devices.
pub fn gpu_usage() -> Option<f32> {
    // SAFETY: the matching dictionary is consumed by IOServiceGetMatchingServices; every object
    // from the iterator, and the iterator, are released; properties are retained CF objects.
    unsafe {
        let matching = IOServiceMatching(c"IOAccelerator".as_ptr())?;
        let mut iter = 0;
        if IOServiceGetMatchingServices(kIOMainPortDefault, Some(CFRetained::cast_unchecked(matching)), &mut iter) != 0 {
            return None;
        }
        let mut best: Option<i64> = None;
        loop {
            let service = IOIteratorNext(iter);
            if service == 0 {
                break;
            }
            let stats = IORegistryEntryCreateCFProperty(service, Some(&CFString::from_static_str("PerformanceStatistics")), None, 0);
            IOObjectRelease(service);
            let Some(stats) = stats.and_then(|s| s.downcast::<CFDictionary>().ok()) else { continue };
            let stats: CFRetained<CFDictionary<CFString, CFType>> = CFRetained::cast_unchecked(stats);
            let value = stats.get(&CFString::from_static_str("Device Utilization %")).and_then(|v| v.downcast::<CFNumber>().ok()?.as_i64());
            if let Some(v) = value {
                best = Some(best.map_or(v, |b| b.max(v)));
            }
        }
        IOObjectRelease(iter);
        Some((best? as f32 / 100.0).clamp(0.0, 1.0))
    }
}

/// The SMC's temperature sensors, read through its user client. Sensor keys differ between
/// Mac models, so CPU and GPU sensors are found by key prefix and averaged: on Apple silicon
/// `Tp`/`Te` (performance/efficiency cores) and `Tg` (GPU), on Intel `TC` and `TG`. The result
/// is an approximate package temperature, not any one sensor; some Macs (a Mac mini M1 among
/// them) report no GPU temperature this way.
pub struct Smc {
    conn: io_connect_t,
    cpu: Vec<Key>,
    gpu: Vec<Key>,
}

#[derive(Clone, Copy)]
struct Key {
    code: u32,
    size: u32,
    kind: u32,
}

/// `SMCKeyData_t` of the SMC user client (80 bytes).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct KeyData {
    key: u32,
    vers: [u8; 6],
    p_limit: [u32; 4],
    data_size: u32,
    data_type: u32,
    /// One byte, padded like the C struct it ends.
    data_attributes: [u8; 4],
    result: u8,
    status: u8,
    data8: u8,
    data32: u32,
    bytes: [u8; 32],
}

const _: () = assert!(size_of::<KeyData>() == 80);

/// `kSMCHandleYPCEvent`, the user client's one struct method.
const HANDLE_EVENT: u32 = 2;
const CMD_READ_BYTES: u8 = 5;
const CMD_KEY_FROM_INDEX: u8 = 8;
const CMD_KEY_INFO: u8 = 9;

const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

impl Smc {
    /// Opens the SMC and finds its temperature sensors; `None` if there is none.
    pub fn open() -> Option<Self> {
        // SAFETY: as in `gpu_usage`; the connection is closed in `Drop`.
        let conn = unsafe {
            let service = [c"AppleSMCKeysEndpoint", c"AppleSMC"].iter().find_map(|name| {
                let s = IOServiceGetMatchingService(kIOMainPortDefault, Some(CFRetained::cast_unchecked(IOServiceMatching(name.as_ptr())?)));
                (s != 0).then_some(s)
            })?;
            let mut conn = 0;
            let kr = IOServiceOpen(service, libc::mach_task_self(), 0, &mut conn);
            IOObjectRelease(service);
            if kr != 0 {
                log::debug!("opening the SMC: error {kr:#x}");
                return None;
            }
            conn
        };
        let mut smc = Self { conn, cpu: Vec::new(), gpu: Vec::new() };
        // Apple silicon also has `TC…` keys, but they are maxima across the cores.
        let mut intel_cpu = Vec::new();
        let count = smc.read(smc.info(fourcc(b"#KEY"))?).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))?;
        for i in 0..count {
            let Some(code) = smc.key_at(i) else { continue };
            let prefix = &code.to_be_bytes()[..2];
            let group = match prefix {
                b"Tp" | b"Te" => 0,
                b"TC" => 1,
                b"Tg" | b"TG" => 2,
                _ => continue,
            };
            let Some(key) = smc.info(code) else { continue };
            // Keep the sensors that read a plausible temperature now; some keys are placeholders.
            if smc.read(key).and_then(|b| temperature(key, &b)).is_some() {
                [&mut smc.cpu, &mut intel_cpu, &mut smc.gpu][group].push(key);
            }
        }
        if smc.cpu.is_empty() {
            smc.cpu = intel_cpu;
        }
        log::info!("SMC: {} CPU and {} GPU temperature sensors", smc.cpu.len(), smc.gpu.len());
        (!smc.cpu.is_empty() || !smc.gpu.is_empty()).then_some(smc)
    }

    pub fn cpu_temp(&self) -> Option<f32> {
        self.average(&self.cpu)
    }

    pub fn gpu_temp(&self) -> Option<f32> {
        self.average(&self.gpu)
    }

    fn average(&self, keys: &[Key]) -> Option<f32> {
        let temps: Vec<f32> = keys.iter().filter_map(|&k| temperature(k, &self.read(k)?)).collect();
        (!temps.is_empty()).then(|| temps.iter().sum::<f32>() / temps.len() as f32)
    }

    fn call(&self, input: &KeyData) -> Option<KeyData> {
        let mut output = KeyData::default();
        let mut size = size_of::<KeyData>();
        // SAFETY: both structs are `size_of::<KeyData>()` bytes, the layout the SMC expects.
        let kr = unsafe {
            IOConnectCallStructMethod(
                self.conn,
                HANDLE_EVENT,
                (input as *const KeyData).cast::<c_void>(),
                size_of::<KeyData>(),
                (&raw mut output).cast::<c_void>(),
                &mut size,
            )
        };
        (kr == 0 && output.result == 0).then_some(output)
    }

    fn key_at(&self, index: u32) -> Option<u32> {
        Some(self.call(&KeyData { data8: CMD_KEY_FROM_INDEX, data32: index, ..Default::default() })?.key)
    }

    fn info(&self, code: u32) -> Option<Key> {
        let out = self.call(&KeyData { key: code, data8: CMD_KEY_INFO, ..Default::default() })?;
        Some(Key { code, size: out.data_size, kind: out.data_type })
    }

    fn read(&self, key: Key) -> Option<[u8; 32]> {
        let input = KeyData { key: key.code, data_size: key.size, data8: CMD_READ_BYTES, ..Default::default() };
        Some(self.call(&input)?.bytes)
    }
}

impl Drop for Smc {
    fn drop(&mut self) {
        IOServiceClose(self.conn);
    }
}

/// A sensor value in °C: `flt ` (little-endian f32, Apple silicon) or `sp78` (signed 8.8 fixed
/// point, Intel). `None` outside 1–130 °C.
fn temperature(key: Key, b: &[u8; 32]) -> Option<f32> {
    let t = match &key.kind.to_be_bytes() {
        b"flt " if key.size == 4 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        b"sp78" if key.size == 2 => f32::from(i16::from_be_bytes([b[0], b[1]])) / 256.0,
        _ => return None,
    };
    (1.0..130.0).contains(&t).then_some(t)
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_memory() {
        let r = super::ram_usage().unwrap();
        assert!(r > 0.0 && r <= 1.0);
    }

    #[test]
    fn reads_sensors() {
        // CI runners are virtual machines that may have no GPU statistics or SMC sensors.
        let gpu = super::gpu_usage();
        let smc = super::Smc::open();
        eprintln!("gpu {gpu:?}, cpu {:?} °C, gpu {:?} °C", smc.as_ref().and_then(|s| s.cpu_temp()), smc.as_ref().and_then(|s| s.gpu_temp()));
    }
}
