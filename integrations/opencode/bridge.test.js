import { tmpdir } from 'node:os';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:net';
import { createInterface } from 'node:readline';
import test from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { start } from './bridge.js';
import { fixture } from './fixture.js';
import { opaque } from './sessions.js';

async function until(check) {
  for (let i = 0; i < 400; i++) {
    if (check()) return;
    await delay(5);
  }
  assert.fail('Timed out waiting for ' + check);
}

async function daemon(t) {
  const dir = mkdtempSync(join(tmpdir(), 'omh-test-'));
  const path = dir + '/hub.sock';
  const peers = [], sources = [];
  const server = createServer(socket => {
    const requests = [];
    const send = msg => socket.write(JSON.stringify(msg) + '\n');
    socket.on('error', () => socket.destroy());
    createInterface({ input: socket }).on('line', line => requests.push(JSON.parse(line)));
    peers.push({
      socket, requests, send,
      reply(id, result) { send({ type: 'response', id, result }); },
      press(data = {}) {
        send({ type: 'event', event: 'activate_session', data: {
          lease: 42, revision: 1, session_id: opaque('build'), activation_id: 7, ...data,
        } });
      },
    });
  });
  t.after(async () => {
    for (const source of sources) source.stop();
    for (const peer of peers) peer.socket.destroy();
    await new Promise(resolve => server.close(resolve));
    rmSync(dir, { recursive: true, force: true });
  });
  server.listen(path);
  await once(server, 'listening');
  function launch(options = {}) {
    const mock = fixture();
    const calls = [];
    const router = {
      current: () => ({ type: 'home' }),
      navigate(route) { calls.push(route); return Promise.reject(new Error('offline')); },
    };
    const source = start({ client: mock.client, ui: { router } },
      { path, pollMs: 15, retryMs: 20, ...options });
    sources.push(source);
    return { ...mock, ...source, calls, router };
  }
  async function peer(index = 0) {
    await until(() => peers[index]?.requests.length);
    const p = peers[index];
    assert.deepEqual(p.requests[0], { id: 1, method: 'get_capabilities' });
    return p;
  }
  return { launch, peer, peers };
}

async function handshake(peer, lease = 42) {
  peer.reply(900, []);
  peer.socket.write('{"type":"response","id":1,');
  peer.socket.write('"result":["session_sources_v1"]}\n');
  await until(() => peer.requests.length >= 2);
  const registration = peer.requests[1];
  assert.equal(registration.method, 'register_session_source');
  assert.equal(registration.params.provider, 'opencode');
  assert.equal(registration.params.version, 1);
  peer.reply(2, { version: 1, lease });
  await until(() => peer.requests.length >= 3);
  const replacement = peer.requests[2];
  assert.equal(replacement.method, 'replace_sessions');
  assert.equal(replacement.params.lease, lease);
  assert.equal(replacement.params.revision, 1);
  assert.doesNotMatch(JSON.stringify(peer.requests), /PRIVATE/);
  return registration.params.instance;
}

test('only acknowledged live activations navigate once, only observations change recency', async t => {
  const { launch, peer } = await daemon(t);
  const a = launch({ instance: 'PRIVATE instance' });
  const p = await peer();
  await handshake(p);
  p.press({ activation_id: 1 });
  p.reply(3, { revision: 1 });
  p.press({ lease: 9, activation_id: 2 });
  p.press({ revision: 2, activation_id: 3 });
  p.press({ session_id: 'unknown', activation_id: 4 });
  p.press({ activation_id: -1 });
  p.press();
  p.press();
  await until(() => a.calls.length);
  await delay(65);
  assert.deepEqual(a.calls, [{ type: 'session', sessionID: 'build' }]);
  assert.equal(p.requests.length, 3);
  a.observe({ type: 'session', sessionID: 'task' });
  await until(() => p.requests.length === 4);
  const next = p.requests[3].params;
  assert.equal(next.revision, 2);
  assert.equal(next.visits[0].session_id, opaque('build'));
  assert.ok(next.visits[0].at_ms <= Date.now());
  p.press({ activation_id: 8 });
  p.reply(4, { revision: 2 });
  p.press({ revision: 2 });
  p.press({ activation_id: 9 });
  a.rows.length = 0;
  await until(() => p.requests.length === 5);
  assert.deepEqual(p.requests[4].params, { lease: 42, revision: 3, sessions: [], visits: [] });
  assert.equal(a.calls.length, 1);
});

test('two TUIs with identical sessions own separate leases, reconnect replays a fresh snapshot', async t => {
  const { launch, peer, peers } = await daemon(t);
  const a = launch({ instance: 'one' });
  const p = await peer();
  const id = await handshake(p);
  p.reply(3, { revision: 1 });
  const b = launch({ instance: 'two' });
  const q = await peer(1);
  assert.notEqual(await handshake(q, 43), id);
  q.reply(3, { revision: 1 });
  q.press();
  q.press({ lease: 43 });
  await until(() => b.calls.length);
  assert.equal(b.calls.length, 1);
  assert.equal(a.calls.length, 0);
  p.socket.end();
  a.observe({ type: 'session', sessionID: 'review' });
  const r = await peer(2);
  assert.equal(await handshake(r, 88), id);
  assert.equal(r.requests[2].params.visits[0].session_id, opaque('review'));
  r.reply(3, { revision: 1 });
  r.press();
  r.press({ lease: 88 });
  await until(() => a.calls.length);
  assert.equal(a.calls.length, 1);
  a.stop();
  b.stop();
  await until(() => peers.every(p => p.socket.destroyed));
  await delay(50);
  assert.equal(peers.length, 3);
});

test('unsupported, rejected, oversized and stalled connections fail closed before polling', async t => {
  const { launch, peer } = await daemon(t);
  const a = launch({ timeoutMs: 150 });
  let polls = 0;
  a.client.session.active = async () => { polls++; return {}; };
  const p = await peer();
  p.reply(1, ['other']);
  const q = await peer(1);
  assert.equal(p.requests.length, 1);
  q.reply(1, ['session_sources_v1']);
  await until(() => q.requests.length === 2);
  q.send({ type: 'response', id: 2, error: 'duplicate' });
  const r = await peer(2);
  r.socket.write('x'.repeat(1024 * 1024 + 1));
  await peer(3);
  const s = await peer(4);
  assert.equal(polls, 0);
  let signal;
  a.client.session.active = options => {
    signal = options.signal;
    return new Promise(() => {});
  };
  s.reply(1, ['session_sources_v1']);
  await until(() => s.requests.length === 2);
  s.reply(2, { version: 1, lease: 42 });
  await until(() => signal);
  a.stop();
  assert.equal(signal.aborted, true);
});
