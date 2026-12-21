# Session sources · protocol versions 1 and 2

[Discussion #54](https://github.com/hoxton314/openmasterhub/issues/54) · [Rust types and registry](../crates/masterhub-sessions/src/lib.rs) · [Contract tests](../crates/masterhub-sessions/tests/contract.rs)

Use **Agent session** on keys and the dial to browse sessions from a connected adapter.
Choose a provider and instance to narrow the list, or leave both blank for all sources.
Navigation and Base LED attention are off by default. Existing Claude hooks keep working.
See the [Codex](../integrations/codex/README.md), [T3 Code](../integrations/t3/README.md) and [OpenCode](../integrations/opencode/README.md) adapters.

```toml
# In [status], optionally set source_attention = true.
# In a [[profile.page.key]] or [profile.dial] section:
widget = { kind = "agent_session", provider = "opencode", view = "attention", slot = 0, navigate = true }
```

* `all` orders sources by registration and v1 rows by session ID. V2 uses parent-first order.
  `recent` includes actual visits only, newest first. `attention` shows waiting rows only.
  Empty slots use the configured face.
* Set `project_id` to show one project from a v2 source. It must match the published ID exactly.
  Add `provider` and `instance` when two sources use the same project ID. Rows without a project
  match only widgets without this filter. Check for `session_project_filter` in the capabilities.
* A child's title starts with `›`, and deeper rows add their depth, as in `›2 Lint`. The
  published `activity` replaces the state name when present.
* Slot numbers start at zero. Turn an unbound dial to scroll all widgets with the same filters
  and view. Configure either turn action to keep normal dial bindings instead.
* Navigation reserves press, release and long press on keys and the dial. Claims still win.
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
`session_sources_v1` in the array returned by `get_capabilities` for the flat protocol.
Use a dedicated connection. Once a source request is made the socket stops receiving
general broadcasts.

```json
{"id":1,"method":"register_session_source","params":{"version":1,"provider":"opencode","instance":"local","label":"OpenCode"}}
{"type":"response","id":1,"result":{"version":1,"lease":1}}
{"id":2,"method":"replace_sessions","params":{"lease":1,"revision":1,"sessions":[{"id":"s1","title":"Build","state":"waiting"}],"visits":[{"session_id":"s1","at_ms":100}]}}
{"type":"response","id":2,"result":{"revision":1}}
{"type":"event","event":"activate_session","data":{"lease":1,"revision":1,"session_id":"s1","activation_id":2}}
```

* Start revisions at 1 and increase on changes. Each snapshot replaces all sessions and
  visits for its lease. Omitted visits mean none. Send an empty snapshot to clear the source.
  Reject stale revisions, foreign leases, duplicate IDs, and duplicate
  or dangling visits without modifying accepted state. Semantic errors return the request ID
  and an error string. The example stops on malformed or oversized input.
* Require only `id`, `title` and `state` per row. States are `idle`, `running`, `blocked`,
  `waiting`, `failed` and `completed`. Waiting means human input is needed. Blocked work
  alone never requests attention. A provider can send just roots with child attention
  aggregated. Use v2 to publish individual children and their project IDs.
* Send no credentials, URLs, transcripts, prompt bodies or answer choices. Version 1 rejects unknown row fields.
* Report one latest actual visit per session, in Unix milliseconds. A press, update, background
  run or failed navigation never changes recency. Sessions without visits are still browsable.
* Version 1 bounds lines at 1 MiB, sessions at 1,024 per snapshot, IDs at 128 UTF-8 bytes
  (provider 64), label at 128 and titles at 256. Use single-line display strings.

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

## Optional session trees (v2)

If the daemon advertises `session_sources_v2`, a source can register with
version 2 and send complete trees. Otherwise use the v1 messages above and
omit tree fields. Each lease accepts only its registered version's snapshot
method. One connection can own both kinds of leases.

```jsonl
{"id":1,"method":"register_session_source","params":{"version":2,"provider":"demo","instance":"desk","label":"Build"}}
{"type":"response","id":1,"result":{"version":2,"lease":1}}
{"id":2,"method":"replace_session_tree","params":{"lease":1,"revision":1,"sessions":[{"id":"root","title":"Build","state":"running","project_id":"p"},{"id":"tests","title":"Tests","state":"waiting","project_id":"p","parent_id":"root","activity":"Needs input"}]}}
{"type":"response","id":2,"result":{"revision":1}}
```

Use the returned lease. V2 adds three optional strings to each session.
Use an opaque `project_id` and a `parent_id` of at most 128 UTF-8 bytes each.
Keep `activity` to a display-safe hint of at most 64 bytes. Omit unavailable
fields. Blank strings and control characters are invalid.

A parent must appear in the same snapshot and have the same project ID
(or both omit it). Roots and siblings are sorted by ID. The registry walks
each subtree before the next sibling, starting at depth zero. A child can
request attention independently of its parent.

Missing parents, cross-project links, cycles and invalid visits reject the
whole update. The last accepted revision and its display bindings remain
valid. The v1 limits, visit semantics and navigation rules also apply to v2.
