import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdtempSync, rmSync, symlinkSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { createInterface } from 'node:readline';
import test from 'node:test';
import { projectRows, start } from './source.mjs';

const row = (threadId, fields = {}) => ({
  threadId, title: 'Private title', status: 'running',
  link: 'https://app.t3.codes/threads/env/' + encodeURIComponent(threadId),
  ...fields,
});

test('only live, validated thread routes stay local and titles are opt-in', () => {
  const r = row('thread:task%3A1', { waitingForInput: true, projectId: 'secret', message: 'private' });
  const { data, routes } = projectRows([
    r, r, row('other', { link: r.link }), row('bad/path'), row('..'), row('bad', { link: r.link + '?op=run' }),
    row('gone', { settled: true }), row('later', { snoozed: true }), row('bad', { link: 'file:///tmp' }),
  ]);
  assert.equal(data.sessions.length, 1);
  const [session] = data.sessions;
  assert.equal(session.state, 'waiting');
  assert.equal(routes.get(session.id), 't3code://threads/env/thread%3Atask%253A1');
  assert.doesNotMatch(JSON.stringify(data), /thread|task|env|secret|private|title":".*Private/i);
  assert.deepEqual(data.visits, []);
  assert.equal(projectRows([r], true).data.sessions[0].title, 'Private title');
  assert.throws(() => projectRows({}));
});

test('attention is explicit, titles fit the wire, and only published rows have routes', () => {
  const rows = ['waiting', 'failed', 'completed', 'idle'].map(status => row(status, { status }));
  rows.push(row('blocked', { blockedOnThreadWait: true, title: '\n' + '🍏'.repeat(90) }));
  const result = projectRows(rows, true);
  assert.deepEqual(result.data.sessions.map(s => s.state), ['running', 'failed', 'completed', 'idle', 'blocked']);
  assert.equal(Buffer.byteLength(result.data.sessions.at(-1).title), 256);
  const large = projectRows(Array.from({ length: 1025 }, (_, i) => row(String(i))));
  assert.equal(large.routes.size, 1024);
  assert.equal(large.data.sessions.length, 1024);
});

test('press opens only an acknowledged T3 route once and disconnect clears it', { timeout: 5000 }, async t => {
  const dir = mkdtempSync(tmpdir() + '/omh-t3-');
  const path = dir + '/hub.sock';
  const server = createServer();
  const opened = [];
  const connected = once(server, 'connection');
  server.listen(path);
  await once(server, 'listening');
  symlinkSync(dir, dir + '/alias');
  const alias = start(dir + '/alias', { path: dir + '/unused.sock' });
  alias.stop();
  const bridge = start(dir, {
    path, list: async () => [row('a')], activate: link => opened.push(link), pollMs: 20,
  });
  t.after(() => {
    bridge.stop();
    server.close();
    rmSync(dir, { recursive: true, force: true });
  });
  const [socket] = await connected;
  t.after(() => socket.destroy());
  const lines = createInterface({ input: socket })[Symbol.asyncIterator]();
  const next = async () => JSON.parse((await lines.next()).value);
  const send = obj => socket.write(JSON.stringify(obj) + '\n');
  const reply = (id, result) => send({ type: 'response', id, result });
  reply((await next()).id, ['session_sources_v1']);
  const reg = await next();
  assert.equal(reg.params.provider, 't3');
  assert.match(bridge.instance, /^[a-f0-9]{32}$/);
  assert.equal(bridge.instance, alias.instance);
  assert.equal(reg.params.instance, bridge.instance);
  assert.equal(reg.params.label, 'T3 Code ' + bridge.instance.slice(0, 6));
  assert.ok(!JSON.stringify(reg).includes(dir));
  reply(reg.id, { version: 1, lease: 5 });
  const replacement = await next();
  const session_id = replacement.params.sessions[0].id;
  const press = (activation_id, revision) => send({ type: 'event', event: 'activate_session',
    data: { activation_id, lease: 5, revision, session_id } });
  press(1, 1);
  reply(replacement.id, { revision: 1 });
  press(2, 2);
  press(3, 1);
  press(3, 1);
  socket.end();
  await once(socket, 'close');
  assert.deepEqual(opened, ['t3code://threads/env/a']);
});
