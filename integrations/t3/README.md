# T3 Code session source

Use a MasterHUB key or dial to browse one T3 Code project's threads and open
the matching thread on your desktop. Activation only opens a thread. It
cannot answer a question, approve a request or send a message.

## Run

You need Node 22+, a running T3 Code desktop with the `t3` CLI on PATH,
and a local OpenMasterHUB service with `session_sources_v1`. On Linux,
`xdg-open` must handle T3 Code links. macOS uses `open`. Windows named
pipes are not supported. Run from the repository root with your T3 project directory.

```sh
node integrations/t3/run.mjs /path/to/project
```

Select **Agent session** in the editor. Set provider to `t3` and choose
**All** or **Attention**. Enable navigation on an unbound control if you
want a press to open T3. For example, in a profile page key section:

```toml
widget = { kind = "agent_session", provider = "t3", view = "attention", slot = 0, navigate = true }
```

Run once per project. Copy the full ID printed after `T3 source instance`
into **Instance** to show only that project. The source label shows its
first six characters. The ID hashes the canonical directory, so symlinks
share an ID but distinct subdirectories can publish duplicate threads.
Ctrl+C disconnects the source and removes its rows.

## Privacy and scope

Default labels use a short hash. Add `--titles` to publish thread titles
to the daemon, displays and previews. Titles may contain prompt text.
The source calls `t3 thread list --project DIRECTORY --json` about every five
seconds. It keeps deep links local and publishes only hashed IDs, labels and
states. It skips settled and snoozed threads and caps the list at 1,024.
Only threads explicitly waiting for input request attention. The CLI does
not report observed visits, so **Recent** stays empty.

The adapter accepts only CLI links of the form
`https://app.t3.codes/threads/<environment>/<encoded-thread-id>` where the
last segment matches `encodeURIComponent(threadId)` exactly. It passes
`t3code://threads/<environment>/<encoded-thread-id>` to the desktop opener.
On Linux, check `xdg-mime query default x-scheme-handler/t3code` if a press
does nothing. A successful opener exit does not confirm navigation.

The source reconnects after a service or CLI failure. It logs the first
CLI failure until a poll succeeds, omitting private output. For an empty view,
check the CLI command above and the selected project. Use the same private
runtime directory as the daemon. The [registry contract](../../docs/SESSION_SOURCES.md)
describes the socket, revisions and activation rules.

## Test

```sh
node --test integrations/t3/*.test.mjs integrations/opencode/*.test.js
# Include isolated Linux daemon tests with no hardware.
MASTERHUBD_TEST_BIN=target/debug/masterhubd node --test integrations/t3/*.test.mjs integrations/opencode/*.test.js
```

The tests use synthetic threads and a simulated opener. No T3 login is required.
