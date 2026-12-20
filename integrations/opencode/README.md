# OpenCode V2 TUI session source

This experimental plugin implements the session sources v1 contract
over the existing local Unix socket. It needs a daemon advertising
`session_sources_v1`. It uses the TUI's V2 client and Solid router. No server
plugin, package installation, separate listener or OpenCode credentials are needed.

## Try it with synthetic data

From the repository root, run the tests with Node 22 or later.

```sh
node --test integrations/opencode/*.test.js
# Include the Linux socket test with a locally built, compatible daemon.
MASTERHUBD_TEST_BIN=target/debug/masterhubd node --test integrations/opencode/*.test.js
```

For a running **isolated** daemon, set `ISOLATED_RUNTIME_DIR` to the absolute
runtime directory used to launch that daemon. This command requires an explicit
socket path and uses only an in-memory OpenCode client and router.

```sh
node integrations/opencode/exercise.js "${ISOLATED_RUNTIME_DIR:?}/openmasterhub.sock" demo-a
```

Look for an acknowledged revision 1 with two roots. The running review session
has a visit. The build session is waiting on delegated work and has no visit.
Press the waiting row on the daemon's session widget. The mock router prints
the navigation, then the next acknowledged revision includes the build visit.
The waiting state remains because navigation never answers a request.
Repeat in a second shell with `demo-b` to check that only the owning client
navigates. Ctrl+C closes that source. No acknowledgement means the handshake or
snapshot has not succeeded. Check the path, capability and duplicate instances.

## Load in OpenCode

Load the plugin in place or copy `integrations/session-source.mjs` alongside
the `opencode/` directory. The plugin imports `../session-source.mjs`.

For a one-off launch from the repository root with a V2 CLI that supports
directory plugins, use the following command. If you already set
`OPENCODE_CLI_CONFIG_CONTENT`, merge the absolute directory into its
`plugins` list to preserve your other plugins.

```sh
OPENMASTERHUB_OPENCODE_INSTANCE=desk-a \
OPENCODE_CLI_CONFIG_CONTENT="$(node -p 'JSON.stringify({plugins:[process.cwd()+"/integrations/opencode"]})')" \
opencode
```

The TUI supplies `@opencode/plugin/tui` and `solid-js`. The plugin connects to
`$XDG_RUNTIME_DIR/openmasterhub.sock`, falling back to the OS temp directory.
Use a trusted private runtime directory. A random instance survives reconnects
for the life of each TUI. Set a distinct, non-secret instance name per TUI
for stable identity across restarts. Duplicate live registrations are rejected.

## Behavior and limits

- The plugin polls all non-archived sessions on the connected engine once per
  second after registration. Pending permissions and forms are checked only
  in loaded locations. The V2 client must expose paged `session.list`,
  `session.active`, `debug.location.list`, `permission.request.list` and `form.list`.
- Each `parentID` chain represents delegation. Independent forks should have
  no parent. Missing parents and cycles are skipped. A pending form or permission
  anywhere in a family takes priority over running and blocked work. Otherwise
  root success and failure become completed and failed. Other outcomes are idle.
- Only route observations count as visits, including the initial visible session.
  The latest 1,024 distinct observed IDs are kept in memory. Child visits count
  toward the root while the child is listed. The 1,024-root cap favors five
  recent roots, then waiting roots, remaining visits and newest creations.
- The wire carries truncated SHA-256 identifiers, generated labels and titles,
  state and visit times. Raw titles may contain prompts, so even those remain
  local. Pseudonyms are stable and linkable. No prompt, location, hostname,
  permission payload or form content is sent or logged.
- Unchanged polls do not advance the revision. Activation requires a matching
  lease, acknowledged revision, published root and fresh activation ID. Only
  the owning router can navigate. Pressing the current session does nothing.
  The adapter never answers, approves or retries navigation.
- Socket errors, rejected requests, malformed frames, failed polls and 15-second
  deadlines close the lease. After two seconds the plugin rediscovers capabilities,
  registers again and publishes a full snapshot starting at revision 1.
  Disposing the plugin cancels polling and retries. Visits do not survive TUI exit.
