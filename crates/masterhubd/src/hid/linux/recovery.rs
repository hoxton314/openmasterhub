//! Some displays enumerate after a warm reboot but time out entering software mode.
//! Keep the budget across worker respawns. Normal discovery reopens the device.
use super::*;
use anyhow::ensure;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

const WINDOW: Duration = Duration::from_secs(90);
static STARTUP: OnceLock<Startup> = OnceLock::new();

struct Startup {
    start: Instant,
    shutdown: Arc<AtomicBool>,
    attempts: Mutex<HashMap<(ModuleKind, String), Attempt>>,
}

#[derive(Default)]
enum Attempt {
    #[default]
    New,
    TimedOut,
    Done,
}

impl Attempt {
    /// A successful SET or a reset attempt retires recovery for this display.
    fn observe(&mut self, errno: Option<i32>) -> bool {
        if matches!(self, Self::Done) {
            return false;
        }
        match errno {
            Some(libc::ETIMEDOUT) if matches!(self, Self::TimedOut) => {
                *self = Self::Done;
                return true;
            }
            Some(libc::ETIMEDOUT) => *self = Self::TimedOut,
            Some(_) => *self = Self::New,
            None => *self = Self::Done,
        }
        false
    }
}

pub fn enable_startup_recovery(shutdown: Arc<AtomicBool>) {
    if std::env::var("MASTERHUB_USB_RECOVERY").as_deref() == Ok("1") {
        STARTUP.get_or_init(|| Startup {
            start: Instant::now(),
            shutdown,
            attempts: Mutex::default(),
        });
        log::info!("USB display startup recovery enabled for 90 seconds");
    }
}

impl Startup {
    fn should_reset(&self, info: &ModuleInfo, cmd: &FeatureCommand, errno: Option<i32>) -> bool {
        if self.start.elapsed() >= WINDOW
            || self.shutdown.load(Ordering::Relaxed)
            || info.serial.is_empty()
            || FeatureCommand::sw_mode(info.kind, true).as_ref() != Some(cmd)
        {
            return false;
        }
        self.attempts
            .lock()
            .unwrap()
            .entry((info.kind, info.serial.clone()))
            .or_default()
            .observe(errno)
    }
}

pub(super) fn observe(info: &ModuleInfo, cmd: &FeatureCommand, errno: Option<i32>) {
    if STARTUP
        .get()
        .is_some_and(|s| s.should_reset(info, cmd, errno))
    {
        match reset(info) {
            Ok(()) => log::warn!(
                "{}: USB reset after two startup timeouts, retrying discovery",
                info.kind.name()
            ),
            Err(e) => log::warn!(
                "{}: USB reset failed: {e:#}. Replug the hub if the display stays blank",
                info.kind.name()
            ),
        }
    }
}

fn matches_display(info: &ModuleInfo, vendor: u16, product: u16, serial: &str) -> bool {
    vendor == VENDOR_ID
        && matches!(
            (info.kind, product),
            (ModuleKind::Keypad, 0x01fe) | (ModuleKind::Dial, 0x0206)
        )
        && !serial.is_empty()
        && serial == info.serial
}

/// Resolve the individual module, never its parent hub. Check the opened descriptor's
/// sysfs identity as well, in case a hidraw or USB device number has been reused.
fn open_display(info: &ModuleInfo) -> Result<File> {
    let node = Path::new(&info.path)
        .file_name()
        .context("missing hidraw node")?;
    let name =
        usb_name(&Path::new("/sys/class/hidraw").join(node)).context("missing USB parent")?;
    let dir = Path::new("/sys/bus/usb/devices")
        .join(name)
        .canonicalize()?;
    let attr = |key: &str| std::fs::read_to_string(dir.join(key));
    let bus: u16 = attr("busnum")?.trim().parse()?;
    let dev: u16 = attr("devnum")?.trim().parse()?;
    let file = OpenOptions::new()
        .write(true)
        .open(format!("/dev/bus/usb/{bus:03}/{dev:03}"))?;
    let id = file.metadata()?.rdev();
    let actual = std::fs::canonicalize(format!(
        "/sys/dev/char/{}:{}",
        libc::major(id),
        libc::minor(id)
    ))?;
    ensure!(actual == dir, "USB path changed");
    let vendor = u16::from_str_radix(attr("idVendor")?.trim(), 16)?;
    let product = u16::from_str_radix(attr("idProduct")?.trim(), 16)?;
    ensure!(
        matches_display(info, vendor, product, attr("serial")?.trim()),
        "USB identity changed"
    );
    Ok(file)
}

fn reset(info: &ModuleInfo) -> Result<()> {
    let file = open_display(info)?;
    // SAFETY: USBDEVFS_RESET (_IO('U', 20)) takes no data pointer. The fd is
    // open for writing and belongs to the verified display, not the USB hub.
    if unsafe { libc::ioctl(file.as_raw_fd(), libc::_IO(b'U'.into(), 20), 0) } < 0 {
        return Err(io::Error::last_os_error()).context("USBDEVFS_RESET");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn startup() -> Startup {
        Startup {
            start: Instant::now(),
            shutdown: Arc::default(),
            attempts: Mutex::default(),
        }
    }

    fn display(kind: ModuleKind, serial: &str) -> ModuleInfo {
        ModuleInfo {
            kind,
            serial: serial.into(),
            path: String::new(),
            usb_bus: None,
            usb_ports: None,
        }
    }

    fn timeout(s: &Startup, d: &ModuleInfo) -> bool {
        s.should_reset(
            d,
            &FeatureCommand::sw_mode(d.kind, true).unwrap(),
            Some(libc::ETIMEDOUT),
        )
    }

    #[test]
    fn two_timeouts_per_display_then_no_reset_loop_even_on_failure() {
        let s = startup();
        let keypad = display(ModuleKind::Keypad, "a");
        let dial = display(ModuleKind::Dial, "b");
        let other = display(ModuleKind::Keypad, "c");
        for d in [&keypad, &dial, &other] {
            assert!(!timeout(&s, d));
        }
        for d in [&keypad, &dial, &other] {
            assert!(timeout(&s, d));
            for _ in 0..20 {
                assert!(!timeout(&s, d));
            }
        }
    }

    #[test]
    fn matching_serials_do_not_share_timeouts_across_display_kinds() {
        let s = startup();
        let keypad = display(ModuleKind::Keypad, "shared");
        let dial = display(ModuleKind::Dial, "shared");
        assert!(!timeout(&s, &keypad));
        assert!(!timeout(&s, &dial));
        assert!(timeout(&s, &keypad));
        assert!(timeout(&s, &dial));
    }

    #[test]
    fn concurrent_workers_can_claim_only_one_reset() {
        let s = startup();
        let d = display(ModuleKind::Dial, "dial");
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..8).map(|_| scope.spawn(|| timeout(&s, &d))).collect();
            assert_eq!(
                workers
                    .into_iter()
                    .map(|w| w.join().unwrap())
                    .filter(|&reset| reset)
                    .count(),
                1
            );
        });
    }

    #[test]
    fn success_retires_recovery_and_unrelated_failures_never_trigger_it() {
        let s = startup();
        let d = display(ModuleKind::Keypad, "a");
        let cmd = FeatureCommand::sw_mode(d.kind, true).unwrap();
        let brightness = FeatureCommand::backlight(d.kind, 40).unwrap();
        for _ in 0..3 {
            assert!(!s.should_reset(&d, &brightness, Some(libc::ETIMEDOUT)));
            assert!(!s.should_reset(&d, &cmd, Some(libc::EACCES)));
            assert!(!timeout(&s, &d));
        }
        assert!(!s.should_reset(&d, &cmd, None));
        assert!(!timeout(&s, &d));
        assert!(!timeout(&s, &d));
    }

    #[test]
    fn expired_or_stopping_daemons_leave_displays_alone() {
        let d = display(ModuleKind::Dial, "b");
        let mut s = startup();
        assert!(!timeout(&s, &d));
        s.start -= WINDOW;
        assert!(!timeout(&s, &d));
        let s = startup();
        assert!(!timeout(&s, &d));
        s.shutdown.store(true, Ordering::Relaxed);
        assert!(!timeout(&s, &d));
    }

    #[test]
    fn rejects_wrong_device_or_reused_paths() {
        let d = display(ModuleKind::Dial, "b");
        assert!(matches_display(&d, VENDOR_ID, 0x0206, "b"));
        assert!(matches_display(
            &display(ModuleKind::Keypad, "a"),
            VENDOR_ID,
            0x01fe,
            "a"
        ));
        assert!(!matches_display(&d, VENDOR_ID, 0x0206, "c"));
        assert!(!matches_display(&d, VENDOR_ID, 0x01fe, "b"));
        assert!(!matches_display(&d, 0x1234, 0x0206, "b"));
        assert!(!matches_display(
            &display(ModuleKind::Base, "b"),
            VENDOR_ID,
            0x01f6,
            "b"
        ));
        assert!(!matches_display(
            &display(ModuleKind::Dial, ""),
            VENDOR_ID,
            0x0206,
            ""
        ));
    }

    #[test]
    #[ignore = "requires a connected keypad and dial with USB write access; sends no commands"]
    fn check_live_display_paths_without_reset() {
        let devices = enumerate();
        for kind in [ModuleKind::Keypad, ModuleKind::Dial] {
            let d = devices.iter().find(|d| d.kind == kind).unwrap();
            drop(open_display(d).unwrap());
            let mut wrong = d.clone();
            wrong.serial.push('!');
            assert!(open_display(&wrong).is_err());
        }
    }
}
