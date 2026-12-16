//! Pipe a fixture into this example. No daemon or physical hub required.
use masterhub_sessions::{Connection, Display, MAX_LINE, Registry};
use std::io::{self, BufRead, Read};
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut registry = Registry::default();
    let owner = Connection(1);
    let mut input = io::stdin().lock();
    loop {
        let mut line = Vec::new();
        if input
            .by_ref()
            .take((MAX_LINE + 1) as u64)
            .read_until(b'\n', &mut line)?
            == 0
        {
            break;
        }
        println!("{}", registry.handle(owner, &line)?);
    }
    // Synthetic press of the most recently visited session, for inspecting the event.
    if let Some(row) = registry.recent().into_iter().next() {
        let mut display = Display::default();
        let ticket = display.begin(row.binding);
        let now = Instant::now();
        display.written(&ticket, now);
        if let Some((connection, event)) =
            registry.press(&display, now + Duration::from_millis(200))
        {
            assert_eq!(connection, owner);
            println!("{}", event.event());
        }
    }
    registry.disconnect(owner);
    Ok(())
}
