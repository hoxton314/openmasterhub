//! Seeded schedules at the simulator's worker boundary.
use super::*;

struct Run {
    sim: Simulator,
    state: u64,
    step: usize,
    last: String,
}

impl Run {
    // SplitMix64. Keep the sequence independent of library versions.
    fn pick(&mut self, n: u64) -> u64 {
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        (z ^ (z >> 31)) % n
    }

    fn apply(&mut self, step: Step) -> Value {
        self.step += 1;
        self.last = serde_json::to_string(&step).unwrap();
        self.sim.apply(step).unwrap()
    }

    fn quiet(&mut self, step: Step) -> Value {
        let row = self.apply(step);
        assert_eq!(row["inputs"], json!([]));
        row
    }

    fn owner(&self, expected: Option<u64>) {
        for control in [Control::Key(5), Control::Dial] {
            assert_eq!(self.sim.hub.claims.owner(control), expected);
        }
    }

    fn connect(&mut self) {
        let mut devices = [Device::Keys, Device::Dial];
        if self.pick(2) == 1 {
            devices.reverse();
        }
        for device in devices {
            self.quiet(Step::Connect(device));
        }
    }

    fn wake(&mut self) {
        let page = self.sim.hub.page;
        assert_eq!(self.quiet(Step::Sleep(true))["asleep"], true);
        let dial = self.pick(2) == 1;
        let press = |pressed| {
            if dial {
                Step::Button { pressed, age_ms: 0 }
            } else {
                key(0, pressed, 0)
            }
        };
        assert_eq!(self.quiet(press(true))["wake"], true);
        assert_eq!(self.quiet(Step::Sleep(false))["asleep"], false);
        let delay = 251 + self.pick(1200);
        self.quiet(Step::Wait(delay));
        self.quiet(press(false));
        assert_eq!(self.sim.hub.page, page);
    }

    fn burst(&mut self) {
        let mut page = self.sim.hub.page;
        let mut down = false;
        for _ in 0..32 + self.pick(64) {
            let pressed = self.pick(2) == 1;
            let row = self.apply(key(0, pressed, 0));
            if pressed == down {
                assert_eq!(row["inputs"], json!([]));
            } else {
                let inputs = row["inputs"].as_array().unwrap();
                assert_eq!(inputs.len(), 1);
                assert_eq!(inputs[0]["event"], if pressed { "down" } else { "up" });
                assert!(inputs[0]["claim"].is_null());
                if !pressed {
                    page ^= 1;
                }
            }
            down = pressed;
            assert_eq!(self.sim.hub.page, page);
        }
        if down {
            self.apply(key(0, false, 0));
            assert_eq!(self.sim.hub.page, page ^ 1);
        }
    }

    fn contend(&mut self, id: u64) {
        self.quiet(Step::Claim(id));
        self.quiet(Step::Question(id + 1));
        self.quiet(Step::Question(id + 2));
        self.quiet(Step::Claim(id + 3));
        self.owner(Some(id + 2));
        // Replace a worker while both questions have outstanding frames.
        let device = if self.pick(2) == 0 {
            Device::Keys
        } else {
            Device::Dial
        };
        let replacement = self.sim.next_write;
        self.quiet(Step::Disconnect(device));
        self.quiet(Step::Connect(device));
        assert_eq!(self.sim.next_write, replacement + 1);
        let mut writes: Vec<_> = self.sim.pending.keys().copied().collect();
        assert_eq!(writes.pop(), Some(replacement));
        assert!(writes.len() >= 4);
        while !writes.is_empty() {
            let i = self.pick(writes.len() as u64) as usize;
            self.quiet(Step::Complete(writes.swap_remove(i)));
            let delay = self.pick(400);
            self.quiet(Step::Wait(delay));
        }
        self.quiet(Step::Wait(180));
        self.quiet(key(5, true, 0));
        self.quiet(key(5, false, 0));
        self.quiet(Step::Complete(replacement));
        self.quiet(Step::Wait(180));
        let age = 1 + self.pick(180);
        self.quiet(key(5, true, age));
        self.quiet(key(5, false, 0));
        let row = self.apply(key(5, true, 0));
        let events = row["inputs"].as_array().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["claim"], id + 2);
        assert_eq!(events[0]["event"], "down");
        self.quiet(Step::Release(id + 2));
        self.owner(Some(id + 1));
        self.quiet(key(5, false, 0));
        self.quiet(Step::Release(id + 1));
        self.owner(Some(id + 3));
        let clockwise = self.pick(2) == 1;
        let row = self.apply(Step::Turn {
            clockwise,
            age_ms: 0,
        });
        assert_eq!(row["inputs"][0]["claim"], id + 3);
        self.quiet(Step::Release(id + 3));
        self.owner(Some(id));
        self.quiet(Step::Release(id));
        self.owner(None);
    }

    fn restart(&mut self) {
        self.quiet(Step::Question(100));
        self.quiet(key(5, true, 0));
        if self.pick(2) == 1 {
            self.quiet(Step::Sleep(true));
        }
        let old = std::mem::take(&mut self.sim.pending);
        self.sim = Simulator::new();
        self.connect();
        self.owner(None);
        assert!(!self.sim.hub.power.asleep());
        assert_eq!(self.sim.hub.page, 0);
        // Reuse the claim number, but deliver callbacks from the old controller.
        self.quiet(Step::Question(100));
        assert!(old.len() >= 2);
        assert_eq!(self.sim.pending.len(), 2);
        for done in old.into_values() {
            done.set(self.sim.start).unwrap();
        }
        self.quiet(Step::Wait(500));
        self.quiet(key(5, true, 0));
        self.quiet(key(5, false, 0));

        // A stale completion must not stand in for either new display.
        assert!(self.sim.pending.values().all(|done| done.get().is_none()));
        let mut writes: Vec<_> = self.sim.pending.keys().copied().collect();
        let first = self.pick(2) as usize;
        self.quiet(Step::Complete(writes.swap_remove(first)));
        self.quiet(Step::Wait(180));
        self.quiet(key(5, true, 0));
        self.quiet(key(5, false, 0));

        self.quiet(Step::Complete(writes[0]));
        self.quiet(Step::Wait(179));
        self.quiet(key(5, true, 0));
        self.quiet(key(5, false, 0));
        self.quiet(Step::Wait(1));
        let row = self.apply(key(5, true, 0));
        let inputs = row["inputs"].as_array().unwrap();
        assert_eq!(inputs.len(), 1);
        assert_eq!(inputs[0]["claim"], 100);
        assert_eq!(inputs[0]["event"], "down");
        self.quiet(key(5, false, 0));
        self.quiet(Step::Release(100));
        self.owner(None);
    }

    fn schedule(&mut self) {
        self.connect();
        enum Scenario {
            Burst,
            Wake,
            Contend,
            Restart,
        }
        use Scenario::*;
        let mut actions = vec![Burst, Wake, Contend, Restart, Burst, Wake, Contend];
        let mut next_claim = 1;
        while !actions.is_empty() {
            let i = self.pick(actions.len() as u64) as usize;
            match actions.swap_remove(i) {
                Burst => self.burst(),
                Wake => self.wake(),
                Contend => {
                    self.contend(next_claim);
                    next_claim += 4;
                }
                Restart => self.restart(),
            }
        }
    }
}

fn key(index: usize, pressed: bool, age_ms: u64) -> Step {
    Step::Keys {
        down: if pressed { vec![index] } else { vec![] },
        age_ms,
    }
}

#[test]
fn seeded_chaos() {
    let setting = |name: &str, default: u64| {
        std::env::var(name).map_or(default, |s| {
            s.parse().expect("expected unsigned decimal integer")
        })
    };
    let first = setting("MASTERHUB_CHAOS_SEED", 0);
    let count = setting("MASTERHUB_CHAOS_COUNT", 4);
    assert!(count > 0);
    for offset in 0..count {
        let seed = first.wrapping_add(offset);
        let mut run = Run {
            sim: Simulator::new(),
            state: seed,
            step: 0,
            last: String::new(),
        };
        if let Err(error) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run.schedule()))
        {
            eprintln!("seed={seed} step={} last={}", run.step, run.last);
            std::panic::resume_unwind(error);
        }
    }
}
