import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:net';
import { createInterface } from 'node:readline';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { chmodSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { openStore, start } from './source.mjs';

const hook = fileURLToPath(new URL('run.mjs', import.meta.url));
const event = (hook_event_name, fields) => ({ session_id: 'private-id', hook_event_name, ...fields });
const pane = { TMUX_PANE: '%1', OPENMASTERHUB_CODEX_PID: String(process.pid) };

function fixture(t, realtime = false) {
  const dir = mkdtempSync(join(tmpdir(), 'omh-codex-'));
  let time = Date.now();
  const store = openStore(dir, realtime ? Date.now : () => time);
  const cleanup = [];
  t.after(() => {
    for (const fn of cleanup) fn();
    store.close();
    rmSync(dir, { recursive: true, force: true });
  });
  const send = (name, fields, env = {}) => store.record(event(name, fields), env);
  return { dir, store, send, cleanup, rows: () => store.snapshot().data.sessions, tick: ms => { time += ms; } };
}

test('real hooks are advisory and retain no raw identifiers, tool arguments or transcript paths', t => {
  const { dir, store, rows } = fixture(t, true);
  function invoke(input, extra = {}) {
    const result = spawnSync(process.execPath, [hook, 'hook'], { input, encoding: 'utf8',
      env: { XDG_RUNTIME_DIR: dir, ...extra } });
    assert.equal(result.status, 0);
    assert.equal(result.stdout, '');
    assert.doesNotMatch(result.stderr, /private/);
  }
  invoke('not JSON');
  invoke(JSON.stringify(event('SessionStart', { prompt: 'x'.repeat(1024 * 1024) })));
  assert.deepEqual(rows(), []);
  const request = JSON.stringify(event('PermissionRequest', { cwd: '/private', prompt: 'private',
    transcript_path: '/private/chat', tool_input: { command: 'private' } }));
  invoke(request);
  assert.equal(rows()[0].state, 'waiting');
  assert.deepEqual(store.snapshot().data.visits, []);
  assert.equal(store.snapshot().routes.size, 0);
  assert.doesNotMatch(JSON.stringify(rows()), /private/);
  const folder = join(dir, 'openmasterhub-codex');
  assert.equal(statSync(folder).mode & 0o077, 0);
  assert.ok(!readFileSync(join(folder, 'sessions.db')).includes('private'));
  invoke(request, { T3CODE_THREAD_ID: 'host-thread' });
  assert.deepEqual(rows(), []);
  chmodSync(folder, 0o755);
  assert.throws(() => openStore(dir));
});

test('only explicit requests need attention, compact and subagent events preserve the parent', t => {
  const { send, rows } = fixture(t);
  for (const [name, state, tool_name] of [
    ['SessionStart', 'idle'], ['UserPromptSubmit', 'running'], ['PreToolUse', 'running', 'Bash'],
    ['PermissionRequest', 'waiting'], ['PostToolUse', 'running'],
    ['PreToolUse', 'waiting', 'request_user_input'], ['Interrupt', 'idle'],
    ['PreToolUse', 'waiting', 'mcp__openmasterhub__ask'], ['Stop', 'completed'],
  ]) {
    send(name, { tool_name });
    assert.equal(rows()[0].state, state);
  }
  const previous = rows();
  send('SessionStart', { source: 'compact' });
  send('PreToolUse', { agent_id: 'child' });
  send('SessionEnd', { agent_id: 'child' });
  send('Unknown');
  send('SessionStart', { session_id: '' });
  assert.deepEqual(rows(), previous);
  send('SessionEnd');
  assert.deepEqual(rows(), []);
});

test('T3 ownership removes duplicates without hiding other sessions', t => {
  const { send, rows } = fixture(t);
  send('SessionStart', { session_id: 'standalone' });
  const original = rows();
  send('SessionStart');
  assert.equal(rows().length, 2);
  send('UserPromptSubmit', {}, { T3CODE_THREAD_ID: 'thread' });
  send('PermissionRequest', {}, { T3CODE_DESKTOP_HOST_SCOPE: 'desktop' });
  assert.deepEqual(rows(), original);
});

test('missed ends expire across restart and the next hook recovers a fresh row', t => {
  const { send, rows, tick, dir } = fixture(t);
  send('UserPromptSubmit');
  const before = rows();
  const other = openStore(dir);
  assert.deepEqual(other.snapshot().data.sessions, before);
  other.close();
  tick(3600000);
  assert.deepEqual(rows(), []);
  send('PostToolUse');
  assert.notEqual(rows()[0].id, before[0].id);
  tick(-100);
  assert.deepEqual(rows(), []);
});

test('a stale press cannot follow a replaced pane, changed state, end or expired lease', {
  skip: process.platform !== 'linux',
}, t => {
  const { store, send, tick } = fixture(t);
  const targets = [];
  const route = () => [...store.snapshot().routes.values()][0];
  const press = ref => store.activate(ref, value => targets.push(value));
  send('SessionStart', {}, pane);
  const original = route();
  press(original);
  send('PermissionRequest', {}, pane);
  press(original);
  const waiting = route();
  send('SessionStart', { session_id: 'replacement' }, pane);
  press(waiting);
  const replacement = route();
  send('SessionEnd', { session_id: 'replacement' }, pane);
  press(replacement);
  send('SessionStart', {}, pane);
  press(original);
  const stale = route();
  tick(3600000);
  press(stale);
  assert.equal(targets.length, 1);
});

test('bounded store keeps the latest 1024 distinct sessions', t => {
  const { send, rows } = fixture(t);
  send('SessionStart');
  const first = rows()[0];
  for (let i = 0; i < 1024; i++) send('SessionStart', { session_id: String(i) });
  const all = rows();
  assert.equal(new Set(all.map(r => r.id)).size, 1024);
  assert.ok(!all.some(row => row.id === first.id));
});

test('navigation selects the dedicated pane only while its owner matches', {
  skip: process.platform !== 'linux' || spawnSync('tmux', ['-V']).status !== 0,
}, async t => {
  const { dir, send, store, cleanup } = fixture(t);
  const socket = join(dir, 'test.sock');
  const tmux = (...args) => execFileSync('tmux', ['-S', socket, ...args], { encoding: 'utf8' }).trim();
  tmux('-f', '/dev/null', 'new-session', '-d', '-s', 'test', 'sleep 60');
  const old = process.env.TMUX;
  process.env.TMUX = socket + ',1,0';
  cleanup.push(() => {
    if (old === undefined) delete process.env.TMUX;
    else process.env.TMUX = old;
    tmux('kill-server');
  });
  const [id, pid] = tmux('new-window', '-dP', '-F', '#{pane_id} #{pane_pid}', 'sleep 60').split(' ');
  const selected = () => tmux('display-message', '-p', '#{pane_id}');
  const press = () => store.activate([...store.snapshot().routes.values()][0]);
  send('SessionStart', {}, { ...pane, TMUX_PANE: id });
  await press();
  assert.notEqual(selected(), id);
  send('SessionStart', {}, { TMUX_PANE: id, OPENMASTERHUB_CODEX_PID: pid });
  await press();
  assert.equal(selected(), id);
});

test('registry activations need an acknowledged revision and a current local session', {
  skip: process.platform !== 'linux', timeout: 5000,
}, async t => {
  const { dir, send, store, cleanup } = fixture(t);
  const path = join(dir, 'hub.sock');
  const server = createServer();
  server.listen(path);
  await once(server, 'listening');
  const connected = once(server, 'connection');
  const opened = [];
  send('SessionStart', {}, pane);
  const bridge = start({ snapshot: store.snapshot,
    activate: ref => store.activate(ref, route => opened.push(route)) }, { path, pollMs: 10000 });
  const [socket] = await connected;
  cleanup.push(() => { bridge.stop(); socket.destroy(); server.close(); });
  const lines = createInterface({ input: socket })[Symbol.asyncIterator]();
  const read = async () => JSON.parse((await lines.next()).value);
  const write = msg => socket.write(JSON.stringify(msg) + '\n');
  const reply = (id, result) => write({ type: 'response', id, result });
  reply((await read()).id, ['session_sources_v1']);
  const registration = await read();
  assert.equal(registration.params.provider, 'codex');
  reply(registration.id, { lease: 7, version: 1 });
  const snapshot = await read();
  const session_id = snapshot.params.sessions[0].id;
  const press = (activation_id, lease = 7, revision = 1) => write({ type: 'event', event: 'activate_session',
    data: { session_id, activation_id, lease, revision } });
  press(1);
  reply(snapshot.id, { revision: 1 });
  press(2, 6);
  press(3, 7, 2);
  press(4);
  press(4);
  socket.end();
  await once(socket, 'close');
  assert.equal(opened.length, 1);
});

test('concurrent hook processes and publisher polls retain every distinct session', {
  timeout: 10000,
}, async t => {
  const { dir, rows } = fixture(t, true);
  const poll = setInterval(rows, 10);
  try {
    await Promise.all(Array.from({ length: 12 }, async (_, i) => {
      const hookProcess = spawn(process.execPath, [hook, 'hook'], {
        env: { XDG_RUNTIME_DIR: dir }, stdio: ['pipe', 'ignore', 'ignore'],
      });
      hookProcess.stdin.end(JSON.stringify(event('SessionStart', { session_id: 'session-' + i })));
      const [code] = await once(hookProcess, 'exit');
      assert.equal(code, 0);
    }));
    assert.equal(rows().length, 12);
  } finally {
    clearInterval(poll);
  }
});
