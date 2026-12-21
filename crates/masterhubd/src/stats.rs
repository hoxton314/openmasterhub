//! Live data for widgets. Each value is computed on demand, at most once per tick, and only
//! for widgets currently on screen.

use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process::Command;

use image::RgbaImage;
use masterhub_core::config::Widget;
use masterhub_core::render::LiveData;
use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::TemperatureSensor;

use crate::audio;

#[cfg(any(windows, test))]
mod lhm;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg_attr(all(test, target_os = "linux"), derive(Default))]
pub struct Stats {
    cpu_prev: Option<(u64, u64)>,
    nvml: Option<Nvml>,
    #[cfg(target_os = "linux")]
    cpu_temp_path: Option<PathBuf>,
    #[cfg(target_os = "linux")]
    amd_gpu: Option<PathBuf>,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    art_cache: HashMap<String, Option<RgbaImage>>,
    #[cfg(target_os = "linux")]
    session: Option<zbus::blocking::Connection>,
    #[cfg(windows)]
    media: self::windows::Media,
    #[cfg(windows)]
    sensors: self::windows::Sensors,
    #[cfg(target_os = "macos")]
    smc: Option<self::macos::Smc>,
}

impl Stats {
    pub fn new() -> Self {
        let nvml = Nvml::init().ok();
        if nvml.is_some() {
            log::info!("NVML available for GPU widgets");
        }
        Self {
            cpu_prev: None,
            nvml,
            #[cfg(target_os = "linux")]
            cpu_temp_path: find_cpu_temp(),
            #[cfg(target_os = "linux")]
            amd_gpu: find_amd_gpu(),
            art_cache: HashMap::new(),
            #[cfg(target_os = "linux")]
            session: zbus::blocking::Connection::session().ok(),
            #[cfg(windows)]
            media: self::windows::Media::new(),
            #[cfg(windows)]
            sensors: self::windows::Sensors::new(),
            #[cfg(target_os = "macos")]
            smc: self::macos::Smc::open(),
        }
    }

    /// Sample all widgets in `needed` once. Missing data (e.g. no GPU) gives `None`.
    pub fn sample(&mut self, needed: &[Widget]) -> HashMap<Widget, LiveData> {
        let mut out = HashMap::new();
        for w in needed {
            if out.contains_key(w) {
                continue;
            }
            if let Some(v) = self.one(w) {
                out.insert(w.clone(), v);
            }
        }
        out
    }

    fn one(&mut self, w: &Widget) -> Option<LiveData> {
        Some(match w {
            Widget::Clock { format } => {
                let now = jiff::Zoned::now();
                let fmt = format.as_deref().unwrap_or("%H:%M");
                LiveData::Text { text: now.strftime(fmt).to_string(), caption: Some(now.strftime("%a %d").to_string()) }
            }
            Widget::CpuUsage => {
                let f = self.cpu_usage()?;
                gauge(f, format!("{:.0}%", f * 100.0), "CPU")
            }
            Widget::RamUsage => {
                let f = ram_usage()?;
                gauge(f, format!("{:.0}%", f * 100.0), "RAM")
            }
            Widget::CpuTemp => {
                let t = self.cpu_temp()?;
                gauge(t / 100.0, format!("{t:.0}°"), "CPU")
            }
            Widget::GpuUsage => {
                let f = self.gpu_usage()?;
                gauge(f, format!("{:.0}%", f * 100.0), "GPU")
            }
            Widget::GpuTemp => {
                let t = self.gpu_temp()?;
                gauge(t / 100.0, format!("{t:.0}°"), "GPU")
            }
            Widget::Volume => {
                let (v, muted) = audio::get()?;
                let text = if muted { "Muted".to_owned() } else { format!("{:.0}%", v * 100.0) };
                gauge(if muted { 0.0 } else { v }, text, "Volume")
            }
            Widget::NowPlaying => self.now_playing()?,
            // The controller fills these in from its session list and its timers.
            Widget::ClaudeSession { .. } | Widget::AgentSession { .. } | Widget::Timer { .. } => return None,
            Widget::Obs { show, name } => crate::obs::live(*show, name.as_deref()),
            Widget::HomeAssistant { entity } => crate::homeassistant::live(entity),
            // Sessions are the controller's (paging, flashing); usage and machines are sampled.
            Widget::HoxcSession { .. } => return None,
            Widget::HoxcUsage { .. } | Widget::HoxcMachine { .. } => crate::hoxc::live(w)?,
        })
    }

    fn cpu_usage(&mut self) -> Option<f32> {
        let (idle, total) = cpu_times()?;
        let prev = self.cpu_prev.replace((idle, total));
        let (pi, pt) = prev?;
        let dt = total.saturating_sub(pt);
        (dt > 0).then(|| 1.0 - idle.saturating_sub(pi) as f32 / dt as f32)
    }

    fn gpu_usage(&mut self) -> Option<f32> {
        if let Some(nvml) = &self.nvml {
            return Some(nvml.device_by_index(0).ok()?.utilization_rates().ok()?.gpu as f32 / 100.0);
        }
        #[cfg(windows)]
        {
            self.sensors.read(self::windows::Sensor::GpuLoad)
        }
        #[cfg(target_os = "linux")]
        {
            let s = std::fs::read_to_string(self.amd_gpu.as_ref()?.join("gpu_busy_percent")).ok()?;
            Some(s.trim().parse::<f32>().ok()? / 100.0)
        }
        #[cfg(target_os = "macos")]
        self::macos::gpu_usage()
    }

    fn gpu_temp(&mut self) -> Option<f32> {
        if let Some(nvml) = &self.nvml {
            return Some(nvml.device_by_index(0).ok()?.temperature(TemperatureSensor::Gpu).ok()? as f32);
        }
        #[cfg(windows)]
        {
            self.sensors.read(self::windows::Sensor::GpuTemp)
        }
        #[cfg(target_os = "linux")]
        {
            let hwmon = std::fs::read_dir(self.amd_gpu.as_ref()?.join("hwmon")).ok()?.flatten().next()?.path();
            read_millideg(&hwmon.join("temp1_input"))
        }
        #[cfg(target_os = "macos")]
        self.smc.as_ref()?.gpu_temp()
    }

    /// Linux: hwmon. Windows: LibreHardwareMonitor, while it runs. macOS: the SMC.
    fn cpu_temp(&mut self) -> Option<f32> {
        #[cfg(windows)]
        {
            self.sensors.read(self::windows::Sensor::CpuTemp)
        }
        #[cfg(target_os = "linux")]
        {
            read_millideg(self.cpu_temp_path.as_deref()?)
        }
        #[cfg(target_os = "macos")]
        self.smc.as_ref()?.cpu_temp()
    }

    /// The playing (or most recent) media session, with its cover art.
    #[cfg(windows)]
    fn now_playing(&mut self) -> Option<LiveData> {
        let p = self.media.playing()?;
        if p.title.is_empty() && p.artist.is_empty() {
            return None;
        }
        // Players often set the thumbnail after the title, so its presence is part of the key.
        let key = format!("smtc:{}\n{}\n{}", p.title, p.artist, p.thumbnail.is_some());
        let thumbnail = p.thumbnail;
        let art = self.art_cached(&key, || image::load_from_memory(&self::windows::read_thumbnail(thumbnail.as_ref()?)?).ok());
        Some(LiveData::Media { title: p.title, artist: p.artist, art })
    }

    #[cfg(target_os = "linux")]
    fn now_playing(&mut self) -> Option<LiveData> {
        let conn = self.session.as_ref()?;
        let dbus = zbus::blocking::fdo::DBusProxy::new(conn).ok()?;
        let players: Vec<String> = dbus
            .list_names()
            .ok()?
            .into_iter()
            .map(|n| n.to_string())
            .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
            .collect();
        let mut found = Vec::new();
        for name in players {
            let Ok(proxy) = zbus::blocking::Proxy::new(conn, name.clone(), "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player")
            else {
                continue;
            };
            let rank = playback_rank(proxy.get_property::<String>("PlaybackStatus").ok().as_deref());
            let Ok(meta) = proxy.get_property::<HashMap<String, zbus::zvariant::OwnedValue>>("Metadata") else {
                continue;
            };
            // Players without a title or artist are skipped, so they cannot blank the widget.
            let Some((title, artist)) = media_text(&meta) else {
                continue;
            };
            let art_url = meta.get("mpris:artUrl").and_then(|v| String::try_from(v.clone()).ok());
            found.push((name, rank, (title, artist, art_url)));
        }
        let (title, artist, art_url) = pick_player(found)?;
        let art = art_url.filter(|u| !u.is_empty()).and_then(|u| self.art(&u));
        Some(LiveData::Media { title, artist, art })
    }

    /// No now-playing source on macOS: `MediaRemote` is private, and since macOS 15.4 it only
    /// answers Apple's own apps.
    #[cfg(target_os = "macos")]
    fn now_playing(&mut self) -> Option<LiveData> {
        None
    }

    /// Cover art from `file://` or `http(s)://` (fetched once with curl and cached).
    #[cfg(target_os = "linux")]
    fn art(&mut self, url: &str) -> Option<RgbaImage> {
        self.art_cached(url, || {
            if let Some(path) = url.strip_prefix("file://") {
                image::open(percent_decode(path)).ok()
            } else if url.starts_with("http://") || url.starts_with("https://") {
                Command::new("curl")
                    .args(["-sfL", "--max-time", "3", url])
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .and_then(|o| image::load_from_memory(&o.stdout).ok())
            } else {
                None
            }
        })
    }

    /// Cover art by `key`, loaded once, scaled to the dial and cached.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn art_cached(&mut self, key: &str, load: impl FnOnce() -> Option<image::DynamicImage>) -> Option<RgbaImage> {
        if let Some(cached) = self.art_cache.get(key) {
            return cached.clone();
        }
        let img = load().map(|i| i.resize(240, 240, image::imageops::FilterType::Triangle).to_rgba8());
        if self.art_cache.len() > 32 {
            self.art_cache.clear();
        }
        self.art_cache.insert(key.to_owned(), img.clone());
        img
    }
}

fn gauge(fraction: f32, text: String, caption: &str) -> LiveData {
    LiveData::Gauge { fraction: fraction.clamp(0.0, 1.0), text, caption: caption.to_owned() }
}

/// Cumulative (idle, total) CPU time since boot.
#[cfg(target_os = "linux")]
fn cpu_times() -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let nums: Vec<u64> = stat.lines().next()?.split_whitespace().skip(1).filter_map(|n| n.parse().ok()).collect();
    let idle = nums.get(3)? + nums.get(4).unwrap_or(&0);
    Some((idle, nums.iter().sum()))
}

#[cfg(windows)]
fn cpu_times() -> Option<(u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    // SAFETY: valid out-pointers. Kernel time includes idle time.
    (unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0).then(|| (ft(idle), ft(kernel) + ft(user)))
}

#[cfg(target_os = "macos")]
use self::macos::{cpu_times, ram_usage};

#[cfg(windows)]
fn ram_usage() -> Option<f32> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the struct is plain data; dwLength must be set before the call.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then(|| 1.0 - m.ullAvailPhys as f32 / m.ullTotalPhys as f32)
}

#[cfg(target_os = "linux")]
fn ram_usage() -> Option<f32> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let field = |name: &str| -> Option<f32> {
        info.lines().find(|l| l.starts_with(name))?.split_whitespace().nth(1)?.parse().ok()
    };
    let (total, avail) = (field("MemTotal:")?, field("MemAvailable:")?);
    Some(1.0 - avail / total)
}

#[cfg(target_os = "linux")]
fn read_millideg(path: &Path) -> Option<f32> {
    Some(std::fs::read_to_string(path).ok()?.trim().parse::<f32>().ok()? / 1000.0)
}

/// CPU package temperature: k10temp (AMD) Tctl or coretemp (Intel) package.
#[cfg(target_os = "linux")]
fn find_cpu_temp() -> Option<PathBuf> {
    for dir in std::fs::read_dir("/sys/class/hwmon").ok()?.flatten() {
        let name = std::fs::read_to_string(dir.path().join("name")).unwrap_or_default();
        if matches!(name.trim(), "k10temp" | "coretemp" | "zenpower") {
            return Some(dir.path().join("temp1_input"));
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn find_amd_gpu() -> Option<PathBuf> {
    std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .map(|e| e.path().join("device"))
        .find(|d| d.join("gpu_busy_percent").exists())
}

/// A player's `PlaybackStatus` as a rank: playing (0) before paused (1) before stopped or
/// unknown (2).
#[cfg(target_os = "linux")]
fn playback_rank(status: Option<&str>) -> u8 {
    match status {
        Some("Playing") => 0,
        Some("Paused") => 1,
        _ => 2,
    }
}

/// Title and artist from MPRIS metadata, or `None` when both are empty. `xesam:artist` should be
/// a string list (joined with ", "), but some players send a plain string; both are read.
#[cfg(target_os = "linux")]
fn media_text(meta: &HashMap<String, zbus::zvariant::OwnedValue>) -> Option<(String, String)> {
    let text = |k: &str| {
        let v = meta.get(k)?;
        String::try_from(v.clone()).ok().or_else(|| {
            let list = Vec::<String>::try_from(v.clone()).ok()?;
            Some(list.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", "))
        })
    };
    let title = text("xesam:title").unwrap_or_default();
    let artist = text("xesam:artist").unwrap_or_default();
    (!title.is_empty() || !artist.is_empty()).then_some((title, artist))
}

/// The best of `(bus name, rank, value)`: the lowest rank, and among equals the first bus name
/// in sorted order, so the choice does not follow the bus's unstable listing order.
#[cfg(target_os = "linux")]
fn pick_player<T>(players: impl IntoIterator<Item = (String, u8, T)>) -> Option<T> {
    players.into_iter().min_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0))).map(|(_, _, v)| v)
}

#[cfg(target_os = "linux")]
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        // Bytes, not `&s[..]`: a `%` before a multi-byte character must not split it.
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn decodes_file_urls() {
        assert_eq!(percent_decode("/tmp/My%20Song.jpg"), "/tmp/My Song.jpg");
        assert_eq!(percent_decode("/tmp/%C3%A9t%C3%A9.png"), "/tmp/été.png");
        assert_eq!(percent_decode("/tmp/%aé.png"), "/tmp/%aé.png");
        assert_eq!(percent_decode("/tmp/100%"), "/tmp/100%");
    }

    #[cfg(target_os = "linux")]
    fn meta(entries: Vec<(&str, zbus::zvariant::Value<'_>)>) -> HashMap<String, zbus::zvariant::OwnedValue> {
        entries.into_iter().map(|(k, v)| (k.to_owned(), zbus::zvariant::OwnedValue::try_from(v).unwrap())).collect()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn prefers_playing_then_paused_then_stopped() {
        assert_eq!(playback_rank(Some("Playing")), 0);
        assert_eq!(playback_rank(Some("Paused")), 1);
        assert_eq!(playback_rank(Some("Stopped")), 2);
        assert_eq!(playback_rank(None), 2);
        let pick = |players: &[(&str, &str)]| {
            pick_player(players.iter().map(|(n, s)| (n.to_string(), playback_rank(Some(s)), n.to_string())))
        };
        assert_eq!(pick(&[("a", "Stopped"), ("b", "Paused"), ("c", "Playing")]).as_deref(), Some("c"));
        assert_eq!(pick(&[("a", "Stopped"), ("b", "Paused")]).as_deref(), Some("b"));
        assert_eq!(pick(&[]), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn ties_go_to_the_first_bus_name_in_any_order() {
        let x = "org.mpris.MediaPlayer2.firefox";
        let y = "org.mpris.MediaPlayer2.spotify";
        for order in [[x, y], [y, x]] {
            assert_eq!(pick_player(order.map(|n| (n.to_string(), 1, n))), Some(x));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_title_and_artist() {
        use zbus::zvariant::Value;
        let list = meta(vec![("xesam:title", Value::from("Song")), ("xesam:artist", Value::from(vec!["A", "B"]))]);
        assert_eq!(media_text(&list), Some(("Song".into(), "A, B".into())));
        // MPRIS says `as`, but some players send the artist as a plain string.
        let plain = meta(vec![("xesam:artist", Value::from("Solo"))]);
        assert_eq!(media_text(&plain), Some((String::new(), "Solo".into())));
        // Nothing to show: the player is skipped.
        assert_eq!(media_text(&meta(vec![])), None);
        let empty = meta(vec![("xesam:title", Value::from("")), ("xesam:artist", Value::from(vec![""]))]);
        assert_eq!(media_text(&empty), None);
    }

    #[test]
    fn cpu_usage_needs_two_samples() {
        let mut s = Stats::new();
        assert!(s.cpu_usage().is_none());
        std::thread::sleep(std::time::Duration::from_millis(50));
        let v = s.cpu_usage().unwrap();
        assert!((0.0..=1.0).contains(&v));
    }
}
