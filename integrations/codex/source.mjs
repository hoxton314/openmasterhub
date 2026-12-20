import { execFile } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { lstatSync, mkdirSync, readFileSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { promisify } from 'node:util';
import { startSource } from '../session-source.mjs';

const run = promisify(execFile);
const hash = value => createHash('sha256').update(value).digest('hex').slice(0, 32);
const lifetime = 60 * 60 * 1000;

function state(event) {
  switch (event.hook_event_name) {
    case 'SessionStart': return event.source === 'compact' ? null : 'idle';
    case 'PermissionRequest': return 'waiting';
    case 'PreToolUse':
      return ['request_user_input', 'mcp__openmasterhub__ask'].includes(event.tool_name) ? 'waiting' : 'running';
    case 'UserPromptSubmit': case 'PostToolUse': return 'running';
    case 'Stop': return 'completed';
    case 'Interrupt': return 'idle';
    case 'SessionEnd': return 'end';
    default: return null;
  }
}

// Only an explicitly dedicated pane can be a navigation target. Process start
// time distinguishes a reused PID. Read no command line or environment.
function started(pid) {
  try {
    const stat = readFileSync('/proc/' + pid + '/stat', 'utf8');
    return stat.slice(stat.lastIndexOf(')') + 2).split(' ')[19];
  } catch {
    return null;
  }
}

function target(env) {
  const pid = env.OPENMASTERHUB_CODEX_PID, pane = env.TMUX_PANE;
  if (!/^[1-9][0-9]{0,8}$/.test(pid) || !/^%[0-9]{1,10}$/.test(pane)) return null;
  const birth = started(pid);
  return birth ? [pane, pid, birth].join(':') : null;
}

async function focus(route) {
  const [pane, pid, birth] = route.split(':');
  if (!/^%[0-9]{1,10}$/.test(pane) || !/^[1-9][0-9]{0,8}$/.test(pid) || started(pid) !== birth) return;
  // Check the pane owner in the tmux server. No send-keys, shell or hook text.
  await run('tmux', ['if-shell', '-F', '-t', pane, '#{==:#{pane_pid},' + pid + '}',
    'select-window -t ' + pane + ' ; select-pane -t ' + pane], { timeout: 1500 });
}

// Hooks and the publisher share an owner-only runtime directory. SQLite
// serialises concurrent hooks and preserves the last snapshot across restarts.
export function openStore(runtime = process.env.XDG_RUNTIME_DIR, now = Date.now) {
  if (!runtime || !isAbsolute(runtime)) throw new Error('Missing runtime directory');
  const dir = join(runtime, 'openmasterhub-codex');
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  const info = lstatSync(dir);
  if (!info.isDirectory() || info.uid !== process.getuid() || (info.mode & 0o077)) {
    throw new Error('Unsafe runtime directory');
  }
  const db = new DatabaseSync(join(dir, 'sessions.db'));
  db.exec(`PRAGMA busy_timeout=500;
    CREATE TABLE IF NOT EXISTS sessions (
      key TEXT PRIMARY KEY, id TEXT UNIQUE, state TEXT, route TEXT UNIQUE, updated INTEGER
    ) STRICT`);
  const remove = db.prepare('DELETE FROM sessions WHERE key=?');
  const expire = db.prepare('DELETE FROM sessions WHERE updated <= ? OR updated > ?');
  const rows = db.prepare('SELECT id,state,route FROM sessions ORDER BY id');
  const live = db.prepare('SELECT 1 FROM sessions WHERE id=? AND state=? AND route=? AND updated>? AND updated<=?');
  const save = db.prepare(`INSERT INTO sessions VALUES (?, ?, ?, ?, ?)
    ON CONFLICT(key) DO UPDATE SET state=excluded.state, updated=excluded.updated, route=excluded.route,
    id=CASE WHEN ? OR route IS NOT excluded.route THEN excluded.id ELSE id END`);

  // Sample the clock after taking the lock. A concurrent hook could
  // otherwise look like a future timestamp and be expired by this poll.
  function transaction(work) {
    db.exec('BEGIN IMMEDIATE');
    try {
      const time = now();
      expire.run(time - lifetime, time);
      const result = work(time);
      db.exec('COMMIT');
      return result;
    } catch (error) {
      db.exec('ROLLBACK');
      throw error;
    }
  }

  function record(event, env = process.env) {
    if (typeof event?.session_id !== 'string' || !event.session_id.trim() ||
        event.session_id.length > 1024 || event.agent_id != null) return;
    const next = state(event);
    if (!next) return;
    const key = hash(event.session_id);
    if (next === 'end' || env.T3CODE_THREAD_ID || env.T3CODE_DESKTOP_HOST_SCOPE) {
      remove.run(key);
      return;
    }
    const route = target(env);
    transaction(time => {
      if (route) db.prepare('DELETE FROM sessions WHERE route=? AND key!=?').run(route, key);
      save.run(key, randomUUID(), next, route, time, Number(event.hook_event_name === 'SessionStart'));
      db.exec('DELETE FROM sessions WHERE key IN (SELECT key FROM sessions ORDER BY updated DESC, rowid DESC LIMIT -1 OFFSET 1024)');
    });
  }

  function snapshot() {
    const sessions = [], routes = new Map();
    for (const { id, state, route } of transaction(() => rows.all())) {
      sessions.push({ id, title: 'Codex ' + id.slice(0, 6), state });
      if (route) routes.set(id, { id, state, route });
    }
    return { data: { sessions, visits: [] }, routes };
  }

  function activate({ id, state, route }, navigate = focus) {
    const time = now();
    if (live.get(id, state, route, time - lifetime, time)) return navigate(route);
  }

  return { record, snapshot, activate, close: () => db.close() };
}

export function start(store, options) {
  return startSource({ provider: 'codex', instance: 'local', label: 'Codex',
    snapshot: store.snapshot, activate: store.activate }, options);
}
