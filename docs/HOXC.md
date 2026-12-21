# hox-commander

`masterhubd` connects to a hox-commander hub
(hoxc), which runs Claude Code, Codex and OpenCode sessions on several machines. Its sessions
get keys and the dial, their permission prompts and questions come up on the keypad to answer
with one press, the Base light shows when one waits for you, and keys show usage limits and
machines. Works on Linux, Windows and macOS; only tested on Linux.

## Set up

The hub only answers on its tailnet and knows this computer by its Tailscale identity, so
there is no token to create: the computer only has to be one of the hub owner's devices.

1. Use hoxc on the page: add a `hoxc_session` key (or the **hox-commander** template), or add
   the table by hand:

   ```toml
   [hoxc]
   # url = "https://hub.example"   # see below
   # pin = "1234"                  # only if the hub asks for a PIN
   # popup = false                 # don't show prompts on the keypad
   # status = false                # leave hoxc sessions off the Base light
   ```

2. **Settings › hox-commander** says **Connected** with the name the hub knows the computer by.

Without `url` the service uses `HOXC_HUB_URL`, else `hub_url` from hox-commander's own
`~/.config/hoxc/desktop.toml`, else the hub of the runner in `~/.config/hoxc/runner.toml` (only
its address is read, never the runner's secret). The PIN is left out of exports and the MCP
server's `get_config`, like the Home Assistant token.

The service connects while the config uses hoxc, follows the hub's event stream, renews its
login before it runs out and reconnects (reloading the hub's state if events were missed) with
a growing pause, up to a minute, while the hub is unreachable. It never reports the keypad as
a visible client, so hoxc's phone notifications keep coming.

## Session keys

`widget = { kind = "hoxc_session", slot = 0 }` shows a session: its state on top (**Thinking**,
**Your turn**, **Permission**, **Question**, **Limited**, **Error**, **Stopped**, **Offline**,
as hoxc says it), its title and its machine, on the `[status]` colours: attention while it
waits for you (flashing with the Base), working while it runs, ready for your turn. A dot means
messages you haven't read; a read session fades. Arrows in the bottom corners show more sessions
scrolled off, in the attention colour when one of them waits for you.

| Field | |
| --- | --- |
| `slot` | 0 = the first session of the list |
| `view` | `active` (default): running, your turn, limited or waking; `attention`: waiting for you; `unread`; `pinned` (pinned in hoxc); `recent`: everything not archived, newest first |
| `machine`, `project`, `agent` | only sessions of that machine or project (name or id), or agent (`claude`, `codex`, `opencode`) |

Sessions are ordered as `[status] sort` says (`urgent` by default: waiting for you first). On
the dial the same widget shows the session larger: a ring with how much of its context is used,
and the prompt it waits on or its last message.

A key or the dial with this widget and no actions of its own **opens the session** on press: in
the hox-commander desktop app (`hoxc-desktop --open /s/<id>`, in desktop builds that have `--open`; set
`HOXC_DESKTOP` to its path if it is not on `PATH`), or in the browser. An unbound dial turn
scrolls the list one session at a time; `hoxc` `next`/`prev` actions page every list on screen.

## Prompts on the keypad

When a session asks for a permission or a question, the keypad's top row and the dial show it,
over whatever page is up: the dial says which session asks and what (`Bash: cargo test`,
`Edit: main.rs`, the question), the keys offer **Allow**, **Deny** and **Open**, or the
question's options and **Open**. A press answers it in hoxc; **Open** opens the session; a
press on the dial puts the prompt away (a `hoxc` `review` action shows it again). The prompt
goes away by itself once it is answered anywhere else. Prompts come one at a time, the
longest-waiting first. This needs a keypad and a dial, and uses the same overlay as the MCP
`ask` tool: a press only counts once the keys have shown the prompt for a moment.

Questions with several parts or several answers, and more than five options, only offer
**Open**. Turn the overlay off with `popup = false`.

## Actions

`{ hoxc = { do = "..." } }`. Session actions act on the session shown on the key or dial they
are bound to (what was on the key when you pressed it, never one that took its place), else on
the first session that waits for you; `session = "attention"` always takes that one, and
`session = "<id>"` a given session.

| `do` | |
| --- | --- |
| `open` | open the session in the desktop app or the browser |
| `read` | mark it read |
| `interrupt`, `stop`, `resume`, `archive` | as in hoxc |
| `allow`, `deny` | answer its oldest permission prompt (a question can only be denied here) |
| `send` | send `text`, e.g. `{ do = "send", session = "attention", text = "continue" }` |
| `switch`, `wait` | a session stopped at its usage limit: move it to the next usable account, or wait for the reset |
| `new` | start a session in `project`, optionally on `machine` with `agent`, `model` and `text` as its first message |
| `wake` | wake `machine` |
| `next`, `prev` | page the session keys |
| `review` | show prompts put away from the keypad again |

## Usage and machines

- `widget = { kind = "hoxc_usage" }`: how much of an account's 5-hour limit is used and when
  it resets. `bucket = "seven_day"` for the weekly one, `account = "<label or id>"` for another
  account than the first enabled Claude account.
- `widget = { kind = "hoxc_machine", machine = "<name or id>" }`: online, offline or waking;
  `{ hoxc = { do = "wake", machine = "..." } }` wakes it.

## Claude Code sessions run by hoxc

A Claude Code session that hoxc runs on this computer also fires the `masterhubd claude-hook`
of `~/.claude/settings.json`. While the hoxc integration is connected, such sessions (their
process has `HOXC_SESSION_ID`) stay off the `claude_session` keys and the Claude part of the
Base light, so each session shows once.

## Example

```toml
[[profile.page.key]]
index = 0
widget = { kind = "hoxc_session", slot = 0 }   # press opens it
[[profile.page.key]]
index = 5
label = "Allow"
background = "#2da44e"
press = { hoxc = { do = "allow", session = "attention" } }
[[profile.page.key]]
index = 6
label = "continue"
press = { hoxc = { do = "send", session = "attention", text = "continue" } }
[[profile.page.key]]
index = 14
widget = { kind = "hoxc_usage" }
[profile.dial]
widget = { kind = "hoxc_session", view = "attention" }
```

## Trying it against a hub

`HOXC_HUB_URL=https://… cargo test -p masterhubd hoxc_live -- --ignored --nocapture` logs in,
loads the hub's state, opens the event stream and renews the login, without changing anything.
