# Session sources · contract draft 1

[Discussion #54](https://github.com/hoxton314/openmasterhub/issues/54) · [Rust types and registry](../crates/masterhub-sessions/src/lib.rs) · [Contract tests](../crates/masterhub-sessions/tests/contract.rs)

This is a standalone prototype for agreeing on the boundary between providers and the hub.
It adds no listener, changes no installed service and requires no agent credentials. The
fixtures model normalized data from two providers. They are synthetic, not live captures.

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
| Local IPC transport | Assign a fresh connection identity server-side, bound input before parsing, handle EOF and write failure, send events only to the owning connection. |
| Registry | Validate and atomically replace each source's snapshot, expose rows and recency, combine optional attention and check bindings on press. |
| Native widgets and worker | Choose a view, render a row and keep its binding with the image through coalescing and transfer. |

A source is the pair `(provider, instance)`. Use a stable opaque instance per environment or
TUI that owns its own routing. Two environments can reuse a session ID. Stable identity is
`(provider, instance, session_id)`. A connection may own several sources. A duplicate live
source is rejected. Disconnect removes every lease on that connection. Reconnect requires
registration and a fresh snapshot. Leases and activation IDs are local to the daemon lifetime.

## Wire format

Use the existing local socket's UTF-8 JSON lines and request IDs. Proposed discovery is
`get_capabilities` returning `session_sources_v1`. This capability is reserved for the eventual
daemon integration. The example implements only the following two methods and one event.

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
* The draft bounds lines at 1 MiB, sessions at 1,024 per snapshot, IDs at 128 UTF-8 bytes
  (provider 64), label at 128 and title/activity at 256. Use single-line display strings.

## Input and attention

Only the daemon emits activation. The adapter validates the live lease, revision and session,
deduplicates activation IDs and navigates. A press never answers a form, approves a permission,
or changes the host's state beyond navigation. Drop late, offline or failed deliveries.

For each display, call `begin` when queueing a new binding. Keep the returned ticket with the
image even when two rows share pixels. Call `written` only after the full write succeeds.
During replacement, failed writes and the first 180 ms after completion, ignore presses.
Use the input capture timestamp. These are software write guarantees, not display acknowledgments.
This conservative prototype invalidates bindings on every accepted revision. Rebind unchanged
pixels too. Before shipping, measure the impact of busy feeds and consider retaining tickets
when the routing identity and displayed content are unchanged.

The registry exposes an opt-in attention predicate across all providers. The daemon should
combine it with existing Claude attention before driving the Base. Keep Claude hooks unchanged
until a provider migration can avoid double counting. Keep PR details, workflow commands,
question answering and away history in their adapters.

## Questions for the first two providers

1. Does an instance per TUI or environment fit the case of two TUIs viewing the same project?
2. Can both providers supply real visits, or should a provider explicitly declare browse-only support?
3. Which optional fields can both deliver now? Should root-only snapshots remain the default?
4. Is strict revision matching practical during continuous progress updates?

Next, connect the agreed types to the daemon behind a capability, test transport disconnects
and worker coalescing, then exercise a real OpenCode plugin and T3 adapter before enabling widgets.
