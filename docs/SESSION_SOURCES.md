# Session sources · protocol version 1

[Discussion #54](https://github.com/hoxton314/openmasterhub/issues/54) · [Rust types and registry](../crates/masterhub-sessions/src/lib.rs) · [Contract tests](../crates/masterhub-sessions/tests/contract.rs)

Use **Agent session** on keys and the dial to browse sessions from a connected adapter.
Choose a provider and instance to narrow the list, or leave both blank for all sources.
Navigation and Base LED attention are off by default. Existing Claude hooks keep working.

```toml
# In [status], optionally set source_attention = true.
# In a [[profile.page.key]] or [profile.dial] section:
widget = { kind = "agent_session", provider = "opencode", view = "attention", slot = 0, navigate = true }
```

* `all` orders sources by registration and rows by session ID. `recent` includes actual
  visits only, newest first. `attention` shows waiting rows only. Empty slots use the configured face.
* Slot numbers start at zero. Turn an unbound dial to scroll all widgets with the same filters
  and view. Configure either turn action to keep normal dial bindings instead.
* Navigation reserves press and release, including a dial's long press. Claims still win.
  Session titles appear in ordinary display previews. Only publish text suitable for display.

## Try both sides

From the repository root, run

```sh
cargo test --locked -p masterhub-sessions
for source in opencode t3; do
  cargo run --locked -p masterhub-sessions --example session_source < "crates/masterhub-sessions/tests/fixtures/$source.jsonl"
done
```

Each example uses a fresh registry, acknowledges registration and the first snapshot, then
simulates one press on the most recently visited session. The fixtures assume the first lease
is 1. A real client must use the returned lease. The tests also connect both sources to one
registry with identical session IDs.

## Ownership

| Component | Responsibility |
| --- | --- |
| Provider adapter | Discover sessions with existing credentials, apply privacy filters, report actual visits, open a session through the host router. |
| Local IPC transport | Assign a fresh connection identity server-side, check source request sizes, handle EOF and write failure, send events only to the owning connection. |
| Registry | Validate and atomically replace each source's snapshot, expose rows and recency, combine optional attention and check bindings on press. |
| Native widgets and worker | Choose a view, render a row and keep its binding with the image through coalescing and transfer. |

A source is the pair `(provider, instance)`. Use a stable opaque instance per environment or
TUI that owns its own routing. Two environments can reuse a session ID. Stable identity is
`(provider, instance, session_id)`. A connection may own several sources. A duplicate live
source is rejected. Disconnect removes every lease on that connection. Reconnect requires
registration and a fresh snapshot. Leases and activation IDs are local to the daemon lifetime.

## Wire format

Use the existing local socket's UTF-8 JSON lines and request IDs. Check for
`session_sources_v1` in the array returned by `get_capabilities`. Use a dedicated connection.
Once a source request is made the socket stops receiving general broadcasts.

```json
{"id":1,"method":"register_session_source","params":{"version":1,"provider":"opencode","instance":"local","label":"OpenCode"}}
{"type":"response","id":1,"result":{"version":1,"lease":1}}
{"id":2,"method":"replace_sessions","params":{"lease":1,"revision":1,"sessions":[{"id":"s1","title":"Build","state":"waiting","project_id":"hub","attention_id":"form1"}],"visits":[{"session_id":"s1","at_ms":100}]}}
{"type":"response","id":2,"result":{"revision":1}}
{"type":"event","event":"activate_session","data":{"lease":1,"revision":1,"session_id":"s1","activation_id":2}}
```

* Start revisions at 1 and increase on changes. Each snapshot replaces all sessions and
  visits for its lease. Omitted visits mean none. Send an empty snapshot to clear the source.
  Reject stale revisions, foreign leases, duplicate IDs, missing parents, cycles and duplicate
  or dangling visits without modifying accepted state. Semantic errors return the request ID
  and an error string. The example stops on malformed or oversized input.
* Require only `id`, `title` and `state` per row. States are `idle`, `running`, `blocked`,
  `waiting`, `failed` and `completed`. Waiting means human input is needed. Blocked work
  alone never requests attention. A provider can send just roots with child attention
  aggregated. If it publishes children, use `parent_id` for delegation within the snapshot.
  Treat independent forks as roots.
* Optional `project_id`, `activity`, fractional `progress` (0 to 1), `run_id` and
  `attention_id` let richer clients distinguish work from requests. Send no credentials,
  URLs, transcripts, prompt bodies or answer choices. Version 1 rejects unknown row fields.
* Report one latest actual visit per session, in Unix milliseconds. A press, update, background
  run or failed navigation never changes recency. Sessions without visits are still browsable.
* Version 1 bounds lines at 1 MiB, sessions at 1,024 per snapshot, IDs at 128 UTF-8 bytes
  (provider 64), label at 128 and title/activity at 256. Use single-line display strings.

## Input and attention

Only the daemon emits activation. The adapter validates the live lease, revision and session,
deduplicates activation IDs and navigates. A press never answers a form, approves a permission,
or changes the host's state beyond navigation. Drop late, offline or failed deliveries.

For each display, call `begin` when queueing a new binding. Keep the returned ticket with the
image even when two rows share pixels. Call `written` only after the full write succeeds.
During replacement, failed writes and the first 180 ms after completion, ignore presses.
Use the input capture timestamp. These are software write guarantees, not display acknowledgments.
Each accepted replacement invalidates the previous revision, even for identical pixels.
Avoid publishing unchanged snapshots. Coalesce rapid progress updates so the display
has time to settle.

The Base uses its configured attention colour for waiting sessions only when both
`status.enabled` and `status.source_attention` are true. Keep PR details, workflow
commands, question answering and away history in the adapter.
