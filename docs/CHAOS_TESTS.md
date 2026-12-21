# Controller chaos tests

Run on Linux from the repository root. The test uses the controller simulator,
its fixed page-only profile, fake device channels and a simulated clock.
It needs no USB devices, desktop session or running daemon.

```sh
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
cargo test --locked -p masterhubd seeded_chaos
MASTERHUB_CHAOS_COUNT=100 cargo test --locked -p masterhubd seeded_chaos
cargo clippy --locked -p masterhubd --all-targets -- -D warnings
```

The default run covers seeds 0 through 3. A failure prints the decimal seed,
one-based simulator step and last operation. Replay that seed on the same
revision, for example for seed 42:

```sh
MASTERHUB_CHAOS_SEED=42 MASTERHUB_CHAOS_COUNT=1 cargo test --locked -p masterhubd seeded_chaos -- --nocapture
```

The count must be positive. Seeds advance by one and wrap at the unsigned
64-bit limit. Every seed shuffles the following scenarios and varies inputs,
device order and timing within them.

- Repeated key reports must emit one event per edge and advance the page
  exactly once per release.
- A key or dial press wakes the display. Its delayed release must stay
  suppressed after the wake guard expires.
- Two surface claims and two agent questions overlap. Unplug and reconnect
  a keypad or dial, deliver earlier writes out of order, then check that
  only a fresh press after both current frames settle reaches the winning
  question. Cancel while held and check ownership falls back in order.
- Rebuild the controller with a question held, sometimes asleep. Reuse its
  claim number and finish the old writes. They must leave the new question
  unarmed. Complete the new writes in either order. One completed display
  is insufficient. After the second completes, a press at 179 ms must be
  ignored and a press at 180 ms must reach the reused claim exactly once.

These are deterministic message interleavings. They cover controller state
and routing, with no process crash, persistence recovery, physical USB timing,
desktop wake service or concurrent client transport involved.
