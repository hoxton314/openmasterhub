import assert from 'node:assert/strict';
import test from 'node:test';
import { history, opaque, snapshot } from './sessions.js';
import { fixture } from './fixture.js';

test('paged families reconcile pending input, child activity, outcomes and real visits', async () => {
  const { client, rows, forms, permissions, active } = fixture();
  let time = 100;
  const { observe, visits } = history(() => time++);
  const read = async () => (await snapshot(client, visits, new AbortController().signal)).data;
  assert.deepEqual((await read()).visits, []);
  for (const sessionID of ['build', 'nested', 'nested', 'unknown'])
    observe({ type: 'session', sessionID });
  const data = await read();
  assert.equal(data.sessions.length, 2);
  assert.deepEqual(data.visits, [{ session_id: opaque('build'), at_ms: 101 }]);
  assert.doesNotMatch(JSON.stringify(data), /PRIVATE|build|review|nested|task/);
  assert.equal(data.sessions[0].state, 'waiting');
  permissions.pop();
  assert.equal((await read()).sessions[0].state, 'waiting');
  forms.pop();
  assert.equal((await read()).sessions[0].state, 'running');
  active.task.type = 'blocked';
  assert.equal((await read()).sessions[0].state, 'blocked');
  delete active.task;
  assert.equal((await read()).sessions[0].state, 'completed');
  rows[0].outcome = 'failed';
  assert.equal((await read()).sessions[0].state, 'failed');
  rows[0].outcome = 'interrupted';
  assert.equal((await read()).sessions[0].state, 'idle');
  assert.deepEqual((await read()).visits, data.visits);
  observe({ type: 'session', sessionID: 'build' });
  observe({ type: 'home' });
  observe({ type: 'session', sessionID: 'build' });
  assert.equal((await read()).visits[0].at_ms, 104);
  rows.shift();
  rows.push({ id: 'x', parentID: 'y' }, { id: 'y', parentID: 'x' }, { id: 'z', archived: true });
  assert.deepEqual((await read()).sessions.map(s => s.id), [opaque('review')]);
  assert.deepEqual((await read()).visits, []);
});

test('large lists keep old visited and waiting roots and stay within wire bounds', async () => {
  const { client, rows } = fixture();
  for (let i = 0; i < 1100; i++) rows.push({ id: String(i), time: { created: i + 10 } });
  const { data, routes } = await snapshot(client, new Map([['review', 12]]), new AbortController().signal);
  assert.equal(data.sessions.length, 1024);
  assert.ok(Buffer.byteLength(JSON.stringify(data)) < 1024 * 1024);
  assert.equal(routes.get(opaque('build')), 'build');
  assert.equal(routes.get(opaque('review')), 'review');
  assert.equal(routes.has(opaque('0')), false);
});

test('repeated pagination cursor fails the entire poll', async () => {
  const { client } = fixture();
  client.session.list = async () => ({ data: [], cursor: { next: 'loop' } });
  await assert.rejects(snapshot(client, new Map(), new AbortController().signal), /cursor/);
});
