# Linux controller simulator

Replay decoded reports through the controller using in-memory workers, virtual time and explicit display write completions. The simulator runs only in Linux unit tests. It starts no hardware workers, IPC server or action executor.

From the repository root, run the regression tests or print a trace for one scenario. Use an absolute path because Cargo runs tests from the crate directory.

```sh
cargo test --locked -p masterhubd --bin masterhubd controller::simulator::

MASTERHUB_SCENARIO="$PWD/examples/simulator/reconnect.json" \
  cargo test --locked -p masterhubd --bin masterhubd \
  controller::simulator::run_script -- --ignored --exact --nocapture
```

Each stdout line starting with `{` records one step. To inspect a saved trace, run `grep '^{' trace.log | jq '{ms,step,inputs,pending,page}'`. Set `MASTERHUB_INCLUDE_JPEG=1` to include base64 JPEGs alongside image hashes. Local fonts may affect the pixels.

## Scenarios

A script is a JSON array executed in order. A fresh controller starts on page 0 with no devices and slot 1 selected. The fixed profile has two pages. Releasing key 0, releasing the dial or turning it either direction advances one page. Holding key 1 on page 0 for 500 ms advances once. Idle sleep starts after one minute.

| Step | Effect |
| --- | --- |
| `{"connect":"keys"}`, `{"disconnect":"dial"}` | Attach or detach one synthetic worker. Both accept `base`, `keys`, `dial`, `knobs`, `rollers` or `faders`. Reconnect reuses the serial with a new command channel. |
| `{"select_base":2}` | Select slot 1 or 2 for subsequent connects, disconnects, input and frame sources. Selection persists until changed. |
| `{"knob_turn":{"turns":["cw",null,"ccw"]}}` | One detent per moving knob, ordered bottom-left, bottom-right, top. Null means stationary. |
| `{"knob_buttons":{"pressed":[true,false,false]}}` | All three button states in the same order. |
| `{"rollers":{"rolls":["away","toward"]}}` | Left and right detents. Null means stationary. |
| `{"faders":{"positions":[0,25,50,75,100]}}` | Five absolute percentages, top first. The first snapshot establishes all values. Later snapshots emit changes only. |
| `{"keys":{"down":[0,1]}}` | Full pressed set, indices 0–14. Send an empty array to release all. |
| `{"button":{"pressed":true}}`, `{"turn":{"clockwise":false}}` | Dial button edge or one detent. All input reports accept optional `age_ms` inside the object for reports captured earlier and delivered now. Capture cannot predate replay. |
| `{"wait":180}` | Advance virtual milliseconds and run one controller timer pass. Use separate waits for separate deadlines. |
| `{"sleep":true}` | Simulate monitor sleep. A wake request appears in the trace. Send false to restore the monitor. |
| `{"claim":10}`, `{"release":10}` | Acquire or release key 5, dial, knob 2, right roller and fader 0. Use a fresh number per claim. |
| `{"frame":{"claim":10,"source_key":1}}` | Copy a currently displayed key image to the claim's key 5. A released claim can send a late frame. |
| `{"question":7}` | Exercise the existing reliability fixture's guarded question on key 5 and the dial. Both screens must be lit. |
| `{"complete":2}` | Complete a tracked write at the current virtual time, even after disconnect or release. Omit to leave it pending. |

## Reading a trace

Each slot supports one worker of each type. Slot 2 appends `-2` to serials. Attach and detach modules individually to model discovery and unplug order. Check `bases` for worker assignments and `keypad_pages` for independent navigation. Power, time, claims and write IDs span both slots.

Commands are grouped by serial and ordered within each worker. A null `write` needs no completion. Use `pending` to find tracked IDs. In [reconnect.json](../examples/simulator/reconnect.json), completing obsolete write 2 cannot arm the replacement keypad. Even after write 3 completes, a press captured 179 ms later falls inside the 180 ms guard.

Replay succeeds if all steps run. The [Rust tests](../crates/masterhubd/src/controller/simulator.rs) assert expected results for all six [examples](../examples/simulator). Replay does not model USB framing, hardware latency, concurrent workers or periodic polling. Use trusted local scripts because the trace accumulates in memory.
