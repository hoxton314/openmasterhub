# Codex session source

Publish local Codex sessions to **Agent session** widgets using the v1
[session registry](../../docs/SESSION_SOURCES.md). The adapter is opt-in.
It uses Linux, Node 22.13+ with built-in SQLite and a Codex version supporting
[command hooks](https://developers.openai.com/codex/hooks/). No npm install
or Codex API credentials are needed.

## Run

Start one publisher as the desktop user, from the repository root. Keep
`integrations/session-source.mjs` alongside the `codex/` directory.

```sh
node integrations/codex/run.mjs serve
```

Use the same private `XDG_RUNTIME_DIR` for the publisher, daemon and hooks.
The publisher reconnects to the daemon automatically. In the editor use
provider `codex`, instance `local`, and **All** or **Attention**. Leave
navigation off unless you use the dedicated tmux setup below.

Add the following command groups to the matching arrays under `hooks` in
`~/.codex/hooks.json`. Replace every example path with the absolute path to
this checkout. Preserve existing hooks. Review and trust the commands in
Codex with `/hooks`, then start a new session.

```json
{
  "hooks": {
    "SessionStart": [{"hooks": [{"type": "command", "command": "node /path/to/integrations/codex/run.mjs hook", "timeout": 2}]}],
    "UserPromptSubmit": [{"hooks": [{"type": "command", "command": "node /path/to/integrations/codex/run.mjs hook", "timeout": 2}]}],
    "PreToolUse": [{"hooks": [{"type": "command", "command": "node /path/to/integrations/codex/run.mjs hook", "timeout": 2}]}],
    "PermissionRequest": [{"hooks": [{"type": "command", "command": "node /path/to/integrations/codex/run.mjs hook", "timeout": 2}]}],
    "PostToolUse": [{"hooks": [{"type": "command", "command": "node /path/to/integrations/codex/run.mjs hook", "timeout": 2}]}],
    "Stop": [{"hooks": [{"type": "command", "command": "node /path/to/integrations/codex/run.mjs hook", "timeout": 2}]}],
    "Interrupt": [{"hooks": [{"type": "command", "command": "node /path/to/integrations/codex/run.mjs hook", "timeout": 2}]}],
    "SessionEnd": [{"hooks": [{"type": "command", "command": "node /path/to/integrations/codex/run.mjs hook", "timeout": 2}]}]
  }
}
```

The hook reads up to 1 MiB of JSON on stdin, emits no decisions and exits
successfully even on malformed input or a busy database. A permission
request, `request_user_input` or OpenMasterHUB MCP question requests
attention. Tool activity is running, Stop is completed, Interrupt is idle
and SessionEnd removes the row. Compaction and events marked with an
`agent_id` leave parent state alone.

## Ownership, storage and recovery

Use the [T3 adapter](../t3/README.md) for sessions hosted by T3. Hooks with
`T3CODE_THREAD_ID` or `T3CODE_DESKTOP_HOST_SCOPE` remove any local Codex
row for that session. If a host strips both markers, enable one publisher
for those sessions. The registry cannot match identities across providers.

Only an opaque row ID, generic title and state reach the daemon. The local
SQLite database in `$XDG_RUNTIME_DIR/openmasterhub-codex/` keeps a session
ID hash, row ID, state, event time and optional pane identity. The adapter
never opens transcripts or stores prompts, paths or tool arguments. Recent
is empty because hooks cannot verify visits.

The publisher polls once a second. Restarting restores unexpired rows,
including events received while the publisher was stopped. A new session
start gets a fresh row ID. The latest 1,024 sessions are retained. A missed
end expires after one hour without a hook. A quiet live session also
disappears after that interval and returns on the next hook. To uninstall,
remove these command groups, stop the publisher with Ctrl+C and remove
the adapter's runtime directory after all hook processes have exited.

## Optional tmux navigation

From tmux, create a dedicated window that runs one Codex session.

```sh
tmux new-window 'export OPENMASTERHUB_CODEX_PID=$$; exec codex'
```

Run the publisher against the same tmux server. Enable navigation on an
unbound widget. A press selects the window and pane only if the session
is current, the process start time still matches and tmux still reports
that PID as the pane owner. Wrappers that fork or strip the variables can
prevent navigation. No keys are sent and no prompt is answered.

## Tests

From the repository root, run the following with tmux installed for the
isolated pane test. The daemon test uses a temporary config and no modules.

```sh
cargo build --locked -p masterhubd
MASTERHUBD_TEST_BIN=target/debug/masterhubd node --test integrations/codex/*.test.mjs
```
