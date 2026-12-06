//! CPU and RAM usage from the Mach host statistics.
// `libc` marks the Mach calls deprecated in favour of the `mach2` crate; they are stable
// system calls, so this avoids a dependency for two of them.
#![allow(deprecated)]

use std::mem::{size_of, zeroed};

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

#[cfg(test)]
mod tests {
    #[test]
    fn reads_memory() {
        let r = super::ram_usage().unwrap();
        assert!(r > 0.0 && r <= 1.0);
    }
}
