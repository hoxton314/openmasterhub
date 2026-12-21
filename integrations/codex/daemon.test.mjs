import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { openStore, start } from './source.mjs';

const daemon = process.env.MASTERHUBD_TEST_BIN;

test('isolated daemon and publisher restart independently and missed ends clear without hooks', {
  skip: !daemon || process.platform !== 'linux', timeout: 15000,
}, async t => {
  const dir = mkdtempSync(join(tmpdir(), 'omh-codex-'));
  const config = join(dir, 'config.toml');
  writeFileSync(config, '[[profile]]\nname="Test"\n');
  let child, store, bridge, time = Date.now();
  const clock = () => time;
  const launch = async () => {
    child = spawn(resolve(daemon), ['--no-modules', '--config', config], {
      env: { PATH: process.env.PATH, HOME: dir, XDG_RUNTIME_DIR: dir }, stdio: 'ignore',
    });
    await once(child, 'spawn');
  };
  async function shutdown() {
    if (child?.pid && child.exitCode === null && child.signalCode === null) {
      const closed = once(child, 'close');
      child.kill();
      await closed;
    }
  }
  t.after(async () => {
    bridge?.stop();
    store?.close();
    await shutdown();
    rmSync(dir, { recursive: true, force: true });
  });
  let published;
  const next = () => new Promise(resolve => { published = resolve; });
  function connect() {
    store = openStore(dir, clock);
    bridge = start(store, { path: join(dir, 'openmasterhub.sock'), pollMs: 25, retryMs: 50,
      onPublished: msg => published(msg) });
  }

  const hook = openStore(dir, clock);
  hook.record({ session_id: 'local', hook_event_name: 'PermissionRequest' }, {});
  hook.record({ session_id: 'hosted', hook_event_name: 'SessionStart' }, { T3CODE_THREAD_ID: 't3' });
  hook.close();
  await launch();
  connect();
  const first = await next();
  assert.equal(first.sessions.length, 1);
  assert.equal(first.sessions[0].state, 'waiting');

  bridge.stop();
  store.close();
  connect();
  const restored = await next();
  assert.notEqual(restored.lease, first.lease);
  assert.equal(restored.revision, 1);
  assert.deepEqual(restored.sessions, first.sessions);

  await shutdown();
  await launch();
  const reconnect = await next();
  assert.equal(reconnect.revision, 1);
  assert.deepEqual(reconnect.sessions, first.sessions);
  time += 3600000;
  const cleared = await next();
  assert.equal(cleared.revision, 2);
  assert.deepEqual(cleared.sessions, []);
});
