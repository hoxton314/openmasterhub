//! MPRIS: `media` actions sent to players over the session bus, on the media thread.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use masterhub_core::config::{MediaAction, MediaCommand, glob_match};
use zbus::blocking::{Connection, Proxy, fdo::DBusProxy, proxy::Builder};
use zbus::proxy::CacheProperties;

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
/// Longest wait for a player's reply.
const TIMEOUT: Duration = Duration::from_secs(2);
/// A player that timed out is left alone this long, so a knob turned at a frozen player does
/// not queue up a wait per detent.
const STALL: Duration = Duration::from_secs(30);

static MEDIA: OnceLock<Sender<MediaAction>> = OnceLock::new();

/// Queue an action for the media thread, started on first use.
pub fn send(action: MediaAction) {
    let tx = MEDIA.get_or_init(|| {
        let (tx, rx) = channel::<MediaAction>();
        thread::Builder::new()
            .name("media".into())
            .spawn(move || {
                let mut media = Media::new();
                for action in rx {
                    if let Err(e) = media.run(&action) {
                        log::error!("media {action:?}: {e:#}");
                    }
                }
            })
            .expect("spawn media thread");
        tx
    });
    let _ = tx.send(action);
}

/// Sends `media` actions over MPRIS; the session bus is connected on first use.
pub(super) struct Media {
    conn: Option<Connection>,
    /// Players that timed out, by bus name.
    stalled: HashMap<String, Stalled>,
}

/// A player that timed out: when, and its display name if it was known.
struct Stalled {
    since: Instant,
    identity: String,
}

impl Media {
    pub(super) fn new() -> Self {
        Self { conn: None, stalled: HashMap::new() }
    }

    pub(super) fn run(&mut self, action: &MediaAction) -> Result<()> {
        let start = Instant::now();
        let mut sent = false;
        let result = self.send(action, &mut sent);
        let Err(e) = &result else { return result };
        // A player refusing a command is normal, and so is one that timed out (it is stalled).
        if e.chain().any(|c| matches!(c.downcast_ref::<zbus::Error>(), Some(zbus::Error::MethodError(..))))
            || start.elapsed() >= TIMEOUT
        {
            return result;
        }
        // Anything else failing fast may mean the bus went away: reconnect. Try once more only
        // if the command never went out, so the first press after a bus restart is not lost
        // but a toggle is never sent twice.
        self.conn = None;
        if sent || start.elapsed() >= TIMEOUT / 2 { result } else { self.send(action, &mut false) }
    }

    /// Send `action` to its player; `sent` is set once the command has gone out on the bus.
    fn send(&mut self, action: &MediaAction, sent: &mut bool) -> Result<()> {
        let conn = match &self.conn {
            Some(c) => c.clone(),
            None => {
                let c = zbus::blocking::connection::Builder::session()?
                    .method_timeout(TIMEOUT)
                    .build()
                    .context("connecting to the session bus")?;
                self.conn.insert(c).clone()
            }
        };
        let names: Vec<String> = DBusProxy::new(&conn)?.list_names()?.iter().map(|n| n.as_str().to_owned()).collect();
        // Forget players that recovered long ago or have quit.
        self.stalled.retain(|bus, s| s.since.elapsed() < STALL && names.contains(bus));
        let pattern = action.player.as_deref();
        // Never fall back to another player while the one meant may be stalled: an untargeted
        // `playpause` would start a paused player on top of the one playing.
        if self.not_answering(action) {
            return Ok(());
        }
        let players = self.players(&conn, &names, pattern);
        if self.not_answering(action) {
            return Ok(());
        }
        let Some(player) = pick(&players, pattern) else {
            match pattern {
                Some(p) => log::warn!("media {:?}: no media player matches {p:?}", action.command),
                None => log::warn!("media {:?}: no media player is running", action.command),
            }
            return Ok(());
        };
        log::debug!("media {:?} → {}", action.command, player.bus);
        let start = Instant::now();
        *sent = true;
        let result =
            conn.call_method(Some(player.bus.as_str()), PATH, Some("org.mpris.MediaPlayer2.Player"), method(action.command), &());
        if result.is_err() && start.elapsed() >= TIMEOUT {
            self.stall(&player.bus, &player.identity);
        }
        result.with_context(|| format!("{} {}", player.bus, method(action.command)))?;
        Ok(())
    }

    fn stall(&mut self, bus: &str, identity: &str) {
        log::warn!("media: {bus} did not answer; leaving it alone for {} s", STALL.as_secs());
        self.stalled.insert(bus.to_owned(), Stalled { since: Instant::now(), identity: identity.to_owned() });
    }

    /// Whether a stalled player may be the one `action` means (any, without `player`); if so,
    /// the action is dropped and logged.
    fn not_answering(&self, action: &MediaAction) -> bool {
        let stalled = self.stalled.iter().find(|(bus, s)| {
            action.player.as_deref().is_none_or(|p| name_matches(p, bus) || glob_match(p, &s.identity))
        });
        if let Some((bus, _)) = stalled {
            log::warn!("media {:?}: {bus} is not answering; dropped, trying it again later", action.command);
        }
        stalled.is_some()
    }

    /// The MPRIS players `pattern` may mean (all without one), with their playback status.
    /// Players are asked as little as possible: display names only when no bus name matches,
    /// nothing more once one is found playing, and nothing at all while one is stalled.
    fn players(&mut self, conn: &Connection, names: &[String], pattern: Option<&str>) -> Vec<Player> {
        let all: Vec<String> =
            names.iter().filter(|n| n.starts_with(PREFIX) && !self.stalled.contains_key(*n)).cloned().collect();
        // A pattern that matches bus names never needs to ask the other players anything.
        let by_name: Vec<String> = all.iter().filter(|b| pattern.is_some_and(|p| name_matches(p, b))).cloned().collect();
        let candidates = if by_name.is_empty() { all } else { by_name };
        let mut out = Vec::new();
        for bus in candidates {
            let mut identity = String::new();
            if let Some(pat) = pattern
                && !name_matches(pat, &bus)
            {
                match property(conn, &bus, "org.mpris.MediaPlayer2", "Identity") {
                    Err(TimedOut) => {
                        self.stall(&bus, "");
                        continue;
                    }
                    Ok(name) => identity = name.unwrap_or_default(),
                }
                if !glob_match(pat, &identity) {
                    continue;
                }
            }
            let status = match property(conn, &bus, "org.mpris.MediaPlayer2.Player", "PlaybackStatus") {
                Err(TimedOut) => {
                    self.stall(&bus, &identity);
                    continue;
                }
                Ok(s) => match s.as_deref() {
                    Some("Playing") => Status::Playing,
                    Some("Paused") => Status::Paused,
                    _ => Status::Stopped,
                },
            };
            out.push(Player { bus, identity, status });
            if status == Status::Playing {
                break;
            }
        }
        out
    }
}

/// A player that did not answer within [`TIMEOUT`].
struct TimedOut;

/// A string property of a player, read without caching; `None` if it has none or refused.
fn property(conn: &Connection, bus: &str, iface: &str, key: &str) -> Result<Option<String>, TimedOut> {
    let proxy = || -> Option<Proxy<'_>> {
        Builder::new(conn).destination(bus).ok()?.path(PATH).ok()?.interface(iface).ok()?.cache_properties(CacheProperties::No).build().ok()
    };
    let Some(proxy) = proxy() else { return Ok(None) };
    let start = Instant::now();
    match proxy.get_property::<String>(key) {
        Ok(v) => Ok(Some(v)),
        Err(_) if start.elapsed() >= TIMEOUT => Err(TimedOut),
        Err(_) => Ok(None),
    }
}

/// The MPRIS method for a command.
fn method(c: MediaCommand) -> &'static str {
    match c {
        MediaCommand::Playpause => "PlayPause",
        MediaCommand::Play => "Play",
        MediaCommand::Pause => "Pause",
        MediaCommand::Stop => "Stop",
        MediaCommand::Next => "Next",
        MediaCommand::Prev => "Previous",
    }
}

/// A player on the session bus.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Player {
    /// `org.mpris.MediaPlayer2.spotify`, `org.mpris.MediaPlayer2.firefox.instance_1_84`, ...
    bus: String,
    /// Its display name, e.g. `Mozilla Firefox`; empty when its bus name matched.
    identity: String,
    status: Status,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Status {
    Playing,
    Paused,
    Stopped,
}

/// The player a command goes to: of those `pattern` matches (all without one), the first
/// playing, else paused, else stopped.
fn pick<'a>(players: &'a [Player], pattern: Option<&str>) -> Option<&'a Player> {
    players.iter().filter(|p| pattern.is_none_or(|pat| matches(pat, p))).min_by_key(|p| p.status)
}

fn matches(pattern: &str, p: &Player) -> bool {
    name_matches(pattern, &p.bus) || glob_match(pattern, &p.identity)
}

/// `pattern` against the player's name after the MPRIS prefix (`firefox.instance_1_84`) or its
/// first part (`firefox`).
fn name_matches(pattern: &str, bus: &str) -> bool {
    let short = bus.strip_prefix(PREFIX).unwrap_or(bus);
    let base = short.split('.').next().unwrap_or(short);
    glob_match(pattern, base) || glob_match(pattern, short)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(bus: &str, identity: &str, status: Status) -> Player {
        Player { bus: format!("{PREFIX}{bus}"), identity: identity.into(), status }
    }

    #[test]
    fn picks_the_playing_player_first() {
        let ps = [player("mpv", "mpv", Status::Paused), player("spotify", "Spotify", Status::Playing), player("vlc", "VLC", Status::Stopped)];
        assert_eq!(pick(&ps, None).unwrap().identity, "Spotify");
        let ps = [player("vlc", "VLC", Status::Stopped), player("mpv", "mpv", Status::Paused)];
        assert_eq!(pick(&ps, None).unwrap().identity, "mpv");
        assert_eq!(pick(&[], None), None);
    }

    #[test]
    fn matches_by_short_name_instance_or_display_name() {
        let ps = [
            player("spotify", "Spotify", Status::Playing),
            player("firefox.instance_1_84", "Mozilla Firefox", Status::Paused),
        ];
        assert_eq!(pick(&ps, Some("firefox")).unwrap().identity, "Mozilla Firefox");
        assert_eq!(pick(&ps, Some("FIREFOX")).unwrap().identity, "Mozilla Firefox");
        assert_eq!(pick(&ps, Some("mozilla*")).unwrap().identity, "Mozilla Firefox");
        assert_eq!(pick(&ps, Some("firefox.instance*")).unwrap().identity, "Mozilla Firefox");
        assert_eq!(pick(&ps, Some("spot*")).unwrap().identity, "Spotify");
        assert_eq!(pick(&ps, Some("vlc")), None);
        // Bus-name matches need no display name (it is not asked for then).
        let ps = [player("spotify", "", Status::Paused)];
        assert_eq!(pick(&ps, Some("spotify")).unwrap().bus, format!("{PREFIX}spotify"));
    }

    #[test]
    fn among_matches_prefers_playing() {
        let ps = [player("chromium.instance1", "Chromium", Status::Paused), player("chromium.instance2", "Chromium", Status::Playing)];
        assert_eq!(pick(&ps, Some("chromium")).unwrap().bus, format!("{PREFIX}chromium.instance2"));
    }

    #[test]
    fn a_stalled_player_holds_back_what_may_mean_it() {
        let mut media = Media::new();
        media.stall(&format!("{PREFIX}spotify"), "");
        media.stall(&format!("{PREFIX}firefox.instance_1_84"), "Mozilla Firefox");
        let to = |player: Option<&str>| MediaAction { command: MediaCommand::Next, player: player.map(Into::into) };
        // Without a player any stalled one may be meant: never fall back to another.
        assert!(media.not_answering(&to(None)));
        assert!(media.not_answering(&to(Some("spotify"))));
        assert!(media.not_answering(&to(Some("Mozilla*"))));
        assert!(!media.not_answering(&to(Some("vlc"))));
        media.stalled.clear();
        assert!(!media.not_answering(&to(None)));
    }

    /// Serves a fake player on the session bus and sends it commands:
    /// `cargo test -p masterhubd -- --ignored live_media`.
    #[test]
    #[ignore]
    fn live_media_reaches_a_player() {
        use std::sync::{Arc, Mutex};

        type Calls = Arc<Mutex<Vec<&'static str>>>;
        struct Fake(Calls);
        #[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
        impl Fake {
            fn play_pause(&self) {
                self.0.lock().unwrap().push("PlayPause");
            }
            fn next(&self) {
                self.0.lock().unwrap().push("Next");
            }
            fn previous(&self) {
                self.0.lock().unwrap().push("Previous");
            }
            #[zbus(property)]
            fn playback_status(&self) -> String {
                "Paused".into()
            }
        }
        struct Root;
        #[zbus::interface(name = "org.mpris.MediaPlayer2")]
        impl Root {
            #[zbus(property)]
            fn identity(&self) -> String {
                "OpenMasterHUB test player".into()
            }
        }

        let calls = Calls::default();
        let _player = zbus::blocking::connection::Builder::session()
            .unwrap()
            .name("org.mpris.MediaPlayer2.openmasterhub_test.instance1")
            .unwrap()
            .serve_at(PATH, Fake(calls.clone()))
            .unwrap()
            .serve_at(PATH, Root)
            .unwrap()
            .build()
            .unwrap();

        let mut media = Media::new();
        let to = |command, player: &str| MediaAction { command, player: Some(player.into()) };
        media.run(&to(MediaCommand::Playpause, "openmasterhub_test")).unwrap();
        media.run(&to(MediaCommand::Next, "OpenMasterHUB test*")).unwrap();
        media.run(&to(MediaCommand::Prev, "openmasterhub_test.instance*")).unwrap();
        // No match: logged and ignored, nothing sent.
        media.run(&to(MediaCommand::Next, "no-such-player")).unwrap();
        assert_eq!(*calls.lock().unwrap(), ["PlayPause", "Next", "Previous"]);
    }

    /// A playing player that hangs: the press after the timeout is dropped, not sent to the
    /// paused one. `cargo test -p masterhubd -- --ignored live_media`, in `dbus-run-session`.
    #[test]
    #[ignore]
    fn live_media_does_not_fall_back_from_a_stalled_player() {
        use std::sync::{Arc, Mutex};

        type Calls = Arc<Mutex<Vec<String>>>;
        struct Fake {
            name: &'static str,
            status: &'static str,
            hang: bool,
            calls: Calls,
        }
        #[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
        impl Fake {
            fn play_pause(&self) {
                self.calls.lock().unwrap().push(format!("{} PlayPause", self.name));
            }
            fn next(&self) {
                if self.hang {
                    thread::sleep(TIMEOUT + Duration::from_secs(1));
                }
                self.calls.lock().unwrap().push(format!("{} Next", self.name));
            }
            #[zbus(property)]
            fn playback_status(&self) -> String {
                self.status.into()
            }
        }
        let calls = Calls::default();
        let serve = |name: &'static str, status, hang| {
            zbus::blocking::connection::Builder::session()
                .unwrap()
                .name(format!("{PREFIX}{name}"))
                .unwrap()
                .serve_at(PATH, Fake { name, status, hang, calls: calls.clone() })
                .unwrap()
                .build()
                .unwrap()
        };
        let _hung = serve("omh_hung", "Playing", true);
        let _paused = serve("omh_paused", "Paused", false);

        let mut media = Media::new();
        let any = |command| MediaAction { command, player: None };
        assert!(media.run(&any(MediaCommand::Next)).is_err(), "the hung player times out");
        media.run(&any(MediaCommand::Playpause)).unwrap();
        thread::sleep(Duration::from_secs(2));
        // The hung player got `Next` late; the paused one got nothing.
        assert_eq!(*calls.lock().unwrap(), ["omh_hung Next"]);
    }
}
