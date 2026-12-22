//! The main window's life. In the tray there is no window at all: a hidden webview keeps its
//! whole web process with every GPU buffer (hundreds of MB of video memory), so a window closed
//! to the tray is destroyed after a short grace period and built again when it is opened. The
//! grace period lets the page's delayed save finish and makes reopening at once instant.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::utils::config::WindowConfig;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::AppState;

pub const LABEL: &str = "main";
/// How long a window closed to the tray stays loaded.
const GRACE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct MainWindow {
    /// Bumped by every open and close, so an old close does not destroy a reopened window.
    generation: AtomicU64,
    /// What to restore. Locked for a whole open or destroy, so never lock it on the main thread:
    /// both wait for that thread.
    place: Mutex<Place>,
}

/// Where the user was when the window went away.
#[derive(Default)]
struct Place {
    /// The page's `#area/view`.
    hash: Option<String>,
    /// Logical size, of a window that was not maximized.
    size: Option<(f64, f64)>,
    maximized: bool,
}

impl Place {
    fn of(window: &WebviewWindow) -> Self {
        let maximized = window.is_maximized().unwrap_or(false);
        let size = window.inner_size().ok().zip(window.scale_factor().ok()).map(|(s, scale)| s.to_logical::<f64>(scale));
        Self {
            hash: window.url().ok().and_then(|u| u.fragment().map(str::to_owned)),
            size: size.filter(|_| !maximized).map(|s| (s.width, s.height)),
            maximized,
        }
    }

    fn apply(&self, config: &mut WindowConfig) {
        if let Some(hash) = &self.hash {
            config.url = WebviewUrl::App(format!("index.html#{hash}").into());
        }
        if let Some((width, height)) = self.size {
            (config.width, config.height) = (width, height);
        }
        config.maximized = self.maximized;
    }
}

/// Build the window from `tauri.conf.json` (`create: false` there) and show it.
fn build(app: &AppHandle, place: &Place) -> tauri::Result<()> {
    let mut config = app.config().app.windows.iter().find(|w| w.label == LABEL).cloned().expect("the main window is in tauri.conf.json");
    place.apply(&mut config);
    let window = WebviewWindowBuilder::from_config(app, &config)?.build()?;
    #[cfg(target_os = "linux")]
    crate::idle::watch(&window);
    window.show()
}

/// The first window, from `setup`.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    build(app, &Place::default())
}

/// Bring the window to the front, building it if the app was in the tray.
pub fn show(app: &AppHandle) {
    let app = app.clone();
    // Not on the event loop: building a window there deadlocks on Windows.
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let place = state.window.place.lock().unwrap();
        state.window.generation.fetch_add(1, Ordering::Relaxed);
        if app.get_webview_window(LABEL).is_none()
            && let Err(e) = build(&app, &place)
        {
            log::error!("opening the window: {e}");
        }
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
    });
}

/// Close to the tray: hide the window now, destroy it once the grace period is over.
pub fn park(app: &AppHandle) {
    let state = app.state::<AppState>();
    let generation = state.window.generation.fetch_add(1, Ordering::Relaxed) + 1;
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(GRACE);
        let state = app.state::<AppState>();
        let mut place = state.window.place.lock().unwrap();
        if state.window.generation.load(Ordering::Relaxed) != generation {
            return;
        }
        let Some(w) = app.get_webview_window(LABEL) else { return };
        *place = Place::of(&w);
        end_web_process(&w);
        if let Err(e) = w.destroy() {
            log::warn!("closing the window: {e}");
            return;
        }
        // The event loop forgets the window a little later; `show` must not find the old one.
        for _ in 0..100 {
            if app.get_webview_window(LABEL).is_none() {
                log::debug!("main window destroyed");
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        log::warn!("the closed window is still there");
    });
}

/// WebKitGTK keeps the web process of a closed page in a cache for reuse, with its video memory;
/// ending it first keeps it out of there. Elsewhere the process goes away with the window.
fn end_web_process(window: &WebviewWindow) {
    #[cfg(target_os = "linux")]
    if let Err(e) = window.with_webview(|w| webkit2gtk::WebViewExt::terminate_web_process(&w.inner())) {
        log::warn!("ending the web process: {e}");
    }
    #[cfg(not(target_os = "linux"))]
    let _ = window;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_the_place() {
        let mut c = WindowConfig { width: 1280.0, height: 820.0, ..Default::default() };
        Place::default().apply(&mut c);
        assert_eq!((c.width, c.height, c.maximized), (1280.0, 820.0, false));
        assert_eq!(c.url, WindowConfig::default().url);
        Place { hash: Some("setups/setup-detail?setup=Work".into()), size: Some((1500.0, 900.0)), maximized: false }.apply(&mut c);
        assert_eq!((c.width, c.height), (1500.0, 900.0));
        assert_eq!(c.url, WebviewUrl::App("index.html#setups/setup-detail?setup=Work".into()));
    }
}
