//! Notices a resume from system suspend, so the modules can be initialised again.
//!
//! On resume the kernel may reset a module (seen on the 15xKey) without disconnecting it. The
//! hidraw node stays open, but the firmware is back at its boot animation and waits for
//! software mode and fresh images (issue 32). Windows does the same to the dial and roller
//! (issue 120). Like the vendor app, re-initialise everything about 2 s after resume.

use std::time::{Duration, Instant};

/// How long to wait after a resume before re-initialising, as the vendor app does.
pub const SETTLE: Duration = Duration::from_secs(2);

/// Suspends shorter than this are not reported.
const MIN_SLEEP: Duration = Duration::from_secs(1);

/// Tracks the total time the system has spent suspended.
pub struct SleepWatch {
    last: Option<Duration>,
    /// [`resume_count`] at the last poll.
    resumes: u64,
    pending: Option<Instant>,
}

impl SleepWatch {
    pub fn new() -> Self {
        Self { last: suspended_total(), resumes: resume_count(), pending: None }
    }

    /// Call periodically. Returns true once, [`SETTLE`] after a resume.
    pub fn poll(&mut self) -> bool {
        let now = suspended_total();
        if let Some(slept) = slept(self.last, now) {
            log::info!("resumed after {}s asleep, re-initialising the modules shortly", slept.as_secs());
            self.pending = Some(Instant::now());
        }
        self.last = now.or(self.last);
        // Both signals usually fire for one resume; the second only restarts the settle time.
        let resumes = resume_count();
        if resumes != self.resumes {
            log::info!("resume notification, re-initialising the modules shortly");
            self.resumes = resumes;
            self.pending = Some(Instant::now());
        }
        if self.pending.is_some_and(|t| t.elapsed() >= SETTLE) {
            self.pending = None;
            return true;
        }
        false
    }
}

/// The suspend that happened between two readings of [`suspended_total`], if long enough.
fn slept(before: Option<Duration>, now: Option<Duration>) -> Option<Duration> {
    let slept = now?.checked_sub(before?)?;
    (slept >= MIN_SLEEP).then_some(slept)
}

/// Time spent suspended since boot: `CLOCK_BOOTTIME` counts suspend, `CLOCK_MONOTONIC` does not.
#[cfg(target_os = "linux")]
fn suspended_total() -> Option<Duration> {
    fn read(clock: libc::clockid_t) -> Option<Duration> {
        let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: ts is a valid, writable timespec.
        (unsafe { libc::clock_gettime(clock, &mut ts) } == 0).then(|| Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32))
    }
    // Monotonic first, so the difference cannot go negative when nothing was ever suspended.
    let monotonic = read(libc::CLOCK_MONOTONIC)?;
    read(libc::CLOCK_BOOTTIME)?.checked_sub(monotonic)
}

/// Time spent suspended since boot: the interrupt time counts sleep and hibernation, the
/// unbiased interrupt time does not (both in 100 ns units).
#[cfg(windows)]
fn suspended_total() -> Option<Duration> {
    use windows_sys::Win32::System::WindowsProgramming::{QueryInterruptTime, QueryUnbiasedInterruptTime};
    let (mut unbiased, mut biased) = (0u64, 0u64);
    // SAFETY: both write one u64 through a valid pointer. Unbiased first, so the difference
    // cannot go negative when nothing was ever suspended.
    if unsafe { QueryUnbiasedInterruptTime(&mut unbiased) } == 0 {
        return None;
    }
    unsafe { QueryInterruptTime(&mut biased) };
    Some(Duration::from_nanos(biased.checked_sub(unbiased)? * 100))
}

/// Not detected on other platforms yet.
#[cfg(not(any(target_os = "linux", windows)))]
fn suspended_total() -> Option<Duration> {
    None
}

/// Resume notifications so far. On Windows the clocks may not count Modern Standby as sleep, so
/// the service also asks to be told about resumes (registered on the first call).
#[cfg(windows)]
fn resume_count() -> u64 {
    use std::sync::Once;
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows_sys::Win32::System::Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC};

    static RESUMES: AtomicU64 = AtomicU64::new(0);
    static REGISTER: Once = Once::new();

    unsafe extern "system" fn on_power(_: *const core::ffi::c_void, kind: u32, _: *const core::ffi::c_void) -> u32 {
        // Sent on every resume, whether or not a user is present (PBT_APMRESUMESUSPEND follows).
        if kind == PBT_APMRESUMEAUTOMATIC {
            RESUMES.fetch_add(1, Ordering::Relaxed);
        }
        0
    }

    REGISTER.call_once(|| {
        // Kept for the life of the process, like the registration.
        let params = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(on_power), Context: std::ptr::null_mut() }));
        let mut handle = std::ptr::null_mut();
        // SAFETY: `params` lives forever; the callback only touches a static atomic.
        let err = unsafe {
            PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, std::ptr::from_mut(params).cast(), &mut handle)
        };
        if err != 0 {
            log::warn!("registering for resume notifications: error {err}");
        }
    });
    RESUMES.load(Ordering::Relaxed)
}

#[cfg(not(windows))]
fn resume_count() -> u64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_suspends_count() {
        let s = Duration::from_secs;
        assert_eq!(slept(Some(s(5)), Some(s(25))), Some(s(20)));
        assert_eq!(slept(Some(s(5)), Some(Duration::from_millis(5100))), None);
        assert_eq!(slept(None, Some(s(25))), None);
        assert_eq!(slept(Some(s(5)), None), None);
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn clocks_readable() {
        assert!(suspended_total().is_some());
    }
}
