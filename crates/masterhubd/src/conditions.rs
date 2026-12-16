//! Watches the conditions of `active` key and dial faces and `[[leds.rule]]` on their own
//! thread, so a slow sound server or command never stalls the controller. The controller says
//! what to watch ([`watch`]); this thread sends [`Msg::Conditions`] whenever a state changes.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use masterhub_core::config::Condition;
use masterhub_core::render::LiveData;

use crate::audio;
use crate::controller::Msg;

/// How often mute, OBS and Home Assistant states are read.
const EVERY: Duration = Duration::from_secs(1);
/// After an action: read again now and once more a little later (commands it spawned).
const AFTER_ACTION: Duration = Duration::from_millis(400);
/// A condition command that runs longer counts as false and is killed.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);

/// A condition with its audio target resolved by the controller (groups, the focused app).
pub type Watched = (Condition, Option<audio::Target>);

enum Cmd {
    Watch(Vec<Watched>),
    Poke,
}

static TX: OnceLock<Sender<Cmd>> = OnceLock::new();

pub fn spawn(wake: Sender<Msg>) {
    let (tx, rx) = channel();
    if TX.set(tx).is_err() {
        return;
    }
    thread::Builder::new().name("conditions".into()).spawn(move || run(rx, wake)).expect("spawn conditions thread");
}

/// Watch these conditions from now on (the controller sends the list when it changes).
pub fn watch(list: Vec<Watched>) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(Cmd::Watch(list));
    }
}

/// Read every condition again soon: an action may have changed one.
pub fn poke() {
    if let Some(tx) = TX.get() {
        let _ = tx.send(Cmd::Poke);
    }
}

fn run(rx: Receiver<Cmd>, wake: Sender<Msg>) {
    #[cfg(windows)]
    audio::com_init();
    let mut list: Vec<Watched> = Vec::new();
    let mut states: HashMap<Condition, bool> = HashMap::new();
    let mut commands: HashMap<String, (bool, Instant)> = HashMap::new();
    let mut next = Instant::now();
    let mut again: Option<Instant> = None;
    loop {
        let due = again.map_or(next, |a| a.min(next));
        let mut fresh = false;
        match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(Cmd::Watch(l)) => {
                list = l;
                fresh = true;
            }
            Ok(Cmd::Poke) => {
                fresh = true;
                again = Some(Instant::now() + AFTER_ACTION);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Take every message that is already queued before reading anything.
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Cmd::Watch(l) => list = l,
                Cmd::Poke => again = Some(Instant::now() + AFTER_ACTION),
            }
            fresh = true;
        }
        let now = Instant::now();
        if again.is_some_and(|a| now >= a) {
            again = None;
            fresh = true;
        }
        if !fresh && now < next {
            continue;
        }
        next = now + EVERY;
        commands.retain(|c, _| list.iter().any(|(w, _)| matches!(w, Condition::Command(x) if x == c)));
        let mut now_states = HashMap::new();
        for (cond, target) in &list {
            if now_states.contains_key(cond) {
                continue;
            }
            let on = match cond {
                Condition::Muted(_) => target.as_ref().and_then(audio::muted).unwrap_or(false),
                Condition::Obs { show, name } => matches!(crate::obs::live(*show, name.as_deref()), LiveData::Lamp { lit: Some(_), .. }),
                Condition::HomeAssistant { entity, state } => crate::homeassistant::holds(entity, state.as_deref()),
                Condition::Command(c) if c.trim().is_empty() => false,
                Condition::Command(c) => {
                    let every = Duration::from_secs(Condition::COMMAND_EVERY_SECS);
                    match commands.get(c) {
                        Some(&(on, at)) if !fresh && at.elapsed() < every => on,
                        _ => {
                            let on = command_succeeds(c);
                            commands.insert(c.clone(), (on, Instant::now()));
                            on
                        }
                    }
                }
            };
            now_states.insert(cond.clone(), on);
        }
        if now_states != states {
            states = now_states;
            if wake.send(Msg::Conditions(states.clone())).is_err() {
                return;
            }
        }
    }
}

/// Runs `cmd` in the shell without output; true when it exits with 0 in time.
fn command_succeeds(cmd: &str) -> bool {
    let mut child = match crate::actions::shell(cmd).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(e) => {
            log::warn!("when command {cmd:?}: {e}");
            return false;
        }
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() < COMMAND_TIMEOUT => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                log::warn!("when command {cmd:?}: still running after {COMMAND_TIMEOUT:?}, counted as false");
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
            Err(e) => {
                log::warn!("when command {cmd:?}: {e}");
                return false;
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn commands_report_their_exit_status() {
        assert!(command_succeeds("true"));
        assert!(!command_succeeds("false"));
        assert!(!command_succeeds("exit 3"));
    }
}
