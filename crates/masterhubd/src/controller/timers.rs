//! Stopwatches and countdowns: `timer` actions run them and `timer` widgets show them. They
//! live in memory, so a restart of the service clears them.

use std::time::{Duration, Instant};

use masterhub_core::config::{TimerAction, TimerCommand, Widget};
use masterhub_core::render::LiveData;
use masterhub_proto::Rgb as Color;

use super::Controller;

#[derive(Debug, Default)]
pub(super) struct Timer {
    /// Time counted before `since`.
    banked: Duration,
    /// Running from here; `None`: paused.
    since: Option<Instant>,
    /// The countdown's length, once a widget has shown it.
    limit: Option<Duration>,
}

impl Timer {
    fn elapsed(&self, now: Instant) -> Duration {
        self.banked + self.since.map_or(Duration::ZERO, |s| now.saturating_duration_since(s))
    }
}

/// 75 → "1:15", 3675 → "1:01:15".
fn digits(s: u64) -> String {
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

impl Controller {
    pub(super) fn run_timer(&mut self, action: &TimerAction, now: Instant) {
        let name = action.name.clone().unwrap_or_default();
        match action.command {
            TimerCommand::Reset => {
                self.timers.remove(&name);
            }
            TimerCommand::Toggle => {
                let t = self.timers.entry(name.clone()).or_default();
                if t.limit.is_some_and(|l| t.elapsed(now) >= l) {
                    self.timers.remove(&name);
                } else if t.since.is_some() {
                    t.banked = t.elapsed(now);
                    t.since = None;
                } else {
                    t.since = Some(now);
                }
            }
        }
        self.refresh_timers(now);
    }

    /// The face of a `timer` widget as of `now`; other widgets are left alone.
    pub(super) fn set_timer_live(&mut self, w: &Widget, now: Instant) {
        let Widget::Timer { name, duration } = w else { return };
        let limit = duration.map(|d| Duration::from_secs(u64::from(d)));
        let mut elapsed = Duration::ZERO;
        let mut running = false;
        if let Some(t) = self.timers.get_mut(name.as_deref().unwrap_or_default()) {
            t.limit = limit.or(t.limit);
            // A countdown stops at zero.
            if let Some(l) = limit
                && t.elapsed(now) >= l
            {
                (t.banked, t.since) = (l, None);
            }
            (elapsed, running) = (t.elapsed(now), t.since.is_some());
        }
        let done = limit.is_some_and(|l| elapsed >= l);
        // A countdown shows the second it is in, a stopwatch the seconds it has completed.
        let shown = match limit {
            Some(l) => (l.saturating_sub(elapsed) + Duration::from_nanos(999_999_999)).as_secs(),
            None => elapsed.as_secs(),
        };
        let caption = name.clone().unwrap_or_else(|| if limit.is_some() { "Countdown" } else { "Stopwatch" }.to_owned());
        let lit = if done {
            Some(Color::new(220, 40, 40))
        } else {
            running.then(|| Color::new(40, 160, 80))
        };
        self.live.insert(w.clone(), LiveData::Lamp { text: digits(shown), caption: Some(caption), lit });
    }

    /// Redraw the visible timers and note when the next of them changes: the one-second tick
    /// drifts, which would skip a second now and then.
    pub(super) fn refresh_timers(&mut self, now: Instant) {
        let visible: Vec<Widget> = self.visible_widgets().into_iter().filter(|w| matches!(w, Widget::Timer { .. })).collect();
        for w in &visible {
            self.set_timer_live(w, now);
        }
        self.schedule_timers(&visible, now);
        if !visible.is_empty() {
            self.refresh_all();
            self.flush_displays();
        }
    }

    /// Wake when the next running timer of `visible` shows another second.
    pub(super) fn schedule_timers(&mut self, visible: &[Widget], now: Instant) {
        self.timer_due = visible
            .iter()
            .filter_map(|w| match w {
                Widget::Timer { name, .. } => self.timers.get(name.as_deref().unwrap_or_default()),
                _ => None,
            })
            .filter(|t| t.since.is_some())
            .map(|t| now + Duration::from_secs(1) - Duration::from_nanos(u64::from(t.elapsed(now).subsec_nanos())))
            .min();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::tests::controller;

    fn face(c: &mut Controller, w: &Widget, now: Instant) -> (String, Option<Color>) {
        c.set_timer_live(w, now);
        match &c.live[w] {
            LiveData::Lamp { text, lit, .. } => (text.clone(), *lit),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn stopwatch_counts_pauses_and_resets() {
        let mut c = controller("[[profile]]\nname = \"One\"\n");
        let w = Widget::Timer { name: None, duration: None };
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        assert_eq!(face(&mut c, &w, t0), ("0:00".into(), None));
        c.run_timer(&TimerCommand::Toggle.into(), t0);
        assert_eq!(face(&mut c, &w, at(75)).0, "1:15");
        c.run_timer(&TimerCommand::Toggle.into(), at(75));
        assert_eq!(face(&mut c, &w, at(500)), ("1:15".into(), None));
        c.run_timer(&TimerCommand::Toggle.into(), at(500));
        assert_eq!(face(&mut c, &w, at(4100)).0, "1:01:15");
        c.run_timer(&TimerCommand::Reset.into(), at(4100));
        assert_eq!(face(&mut c, &w, at(4200)), ("0:00".into(), None));
    }

    #[test]
    fn countdown_stops_at_zero_and_a_toggle_rewinds_it() {
        let mut c = controller("[[profile]]\nname = \"One\"\n");
        let w = Widget::Timer { name: Some("tea".into()), duration: Some(180) };
        let toggle = TimerAction { command: TimerCommand::Toggle, name: Some("tea".into()) };
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        assert_eq!(face(&mut c, &w, t0).0, "3:00");
        c.run_timer(&toggle, t0);
        // Another timer's command leaves this one running.
        c.run_timer(&TimerCommand::Reset.into(), at(500));
        assert_eq!(face(&mut c, &w, at(500)).0, "3:00");
        assert_eq!(face(&mut c, &w, at(1000)).0, "2:59");
        let (text, lit) = face(&mut c, &w, at(200_000));
        assert_eq!((text.as_str(), lit), ("0:00", Some(Color::new(220, 40, 40))));
        c.run_timer(&toggle, at(201_000));
        assert_eq!(face(&mut c, &w, at(202_000)), ("3:00".into(), None));
    }
}
