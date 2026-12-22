//! Tells the page when nobody can see the main window although it is open (another workspace, a
//! screen that is off), so it can let go of the 3D view's video memory: `window:idle` with true
//! after 30 s without a frame, false once the window has the focus again.
//!
//! WebKitGTK calls such a page visible and keeps running its animation frames. But a Wayland
//! compositor sends a window it does not draw no frame callbacks, which stops GTK's frame clock.
//! So now and then one pixel is redrawn (without a commit there is no callback to wait for) and
//! the clock asked for a tick. On X11 without such feedback the clock never stops: never idle.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use tauri::{Emitter, WebviewWindow};

const IDLE_AFTER: Duration = Duration::from_secs(30);
const PROBE: Duration = Duration::from_secs(5);
/// How often and how many times an idle page is drawn off screen (`flush`).
const FLUSH: Duration = Duration::from_millis(100);
const FLUSHES: u32 = 100;

struct Watch {
    last_frame: Instant,
    /// A tick was asked for and has not come yet.
    waiting: bool,
    idle: bool,
}

impl Watch {
    fn new(now: Instant) -> Self {
        Self { last_frame: now, waiting: false, idle: false }
    }

    /// Whether the window just became idle.
    fn probe(&mut self, now: Instant) -> bool {
        let unseen = now.duration_since(self.last_frame) >= IDLE_AFTER;
        unseen && !std::mem::replace(&mut self.idle, true)
    }

    /// The window was drawn. Whether that ends idle: only with the focus.
    fn frame(&mut self, now: Instant, focused: bool) -> bool {
        self.last_frame = now;
        self.waiting = false;
        focused && self.focus()
    }

    /// The window got the focus. Whether that ends idle.
    fn focus(&mut self) -> bool {
        std::mem::take(&mut self.idle)
    }
}

/// Watch the window until it is destroyed.
pub fn watch(window: &WebviewWindow) {
    let w = window.clone();
    // GTK belongs to the main thread.
    let _ = window.run_on_main_thread(move || match w.gtk_window() {
        Ok(gtk_window) => start(w, &gtk_window),
        Err(e) => log::warn!("window idle: {e}"),
    });
}

fn start(window: WebviewWindow, gtk_window: &gtk::ApplicationWindow) {
    let watch = Rc::new(RefCell::new(Watch::new(Instant::now())));
    let page = window.clone();
    let tell = Rc::new(move |idle: bool| {
        log::debug!("main window idle: {idle}");
        if let Err(e) = window.emit_to(crate::window::LABEL, "window:idle", idle) {
            log::warn!("window idle: {e}");
        }
    });
    {
        let (watch, tell) = (watch.clone(), tell.clone());
        gtk_window.connect_is_active_notify(move |w| {
            if w.is_active() && watch.borrow_mut().focus() {
                tell(false);
            }
        });
    }
    let weak = gtk_window.downgrade();
    glib::timeout_add_local(PROBE, move || {
        let Some(w) = weak.upgrade() else { return glib::ControlFlow::Break };
        // Hidden: on its way to the tray (`window::park`), or back within the grace period.
        if !w.is_mapped() {
            watch.borrow_mut().last_frame = Instant::now();
            return glib::ControlFlow::Continue;
        }
        if watch.borrow_mut().probe(Instant::now()) {
            tell(true);
            flush(page.clone(), watch.clone());
        }
        w.queue_draw_area(0, 0, 1, 1);
        if !std::mem::replace(&mut watch.borrow_mut().waiting, true) {
            let (watch, tell) = (watch.clone(), tell.clone());
            w.add_tick_callback(move |w, _| {
                if watch.borrow_mut().frame(Instant::now(), w.is_active()) {
                    tell(false);
                }
                glib::ControlFlow::Break
            });
        }
        glib::ControlFlow::Continue
    });
}

/// Draw the page off screen for 10 s. WebKit waits for each frame to be drawn before the next, and
/// GTK draws none in a window without frame callbacks; without this WebKit never gets to letting
/// go of the buffers of the 3D view the page just removed, which takes it many frames (at 2 a
/// second it often did not). The surface is as big as the page: a clipped draw does not count.
fn flush(window: WebviewWindow, watch: Rc<RefCell<Watch>>) {
    let mut left = FLUSHES;
    glib::timeout_add_local(FLUSH, move || {
        let drawn = window.with_webview(|w| {
            let view = w.inner();
            let size = view.allocation();
            let surface = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, size.width(), size.height());
            match surface.and_then(|s| gtk::cairo::Context::new(&s)) {
                Ok(cr) => view.draw(&cr),
                Err(e) => log::warn!("window idle: {e}"),
            }
        });
        left -= 1;
        if left == 0 || drawn.is_err() || !watch.borrow().idle { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_without_frames_until_focused() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let mut w = Watch::new(t);
        assert!(!w.probe(at(29)));
        assert!(w.probe(at(30)), "idle after 30 s");
        assert!(!w.probe(at(35)), "told once");
        assert!(!w.frame(at(40), false), "seen again, but not focused");
        assert!(!w.probe(at(41)), "still idle, not told again");
        assert!(w.focus());
        assert!(!w.focus(), "told once");
        assert!(!w.probe(at(69)) && w.probe(at(70)), "counts from the last frame");
        assert!(w.frame(at(80), true), "a screen that wakes up under a focused window");
    }
}
