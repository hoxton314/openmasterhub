// Optional end-to-end test. Never connect to the user's service or open hardware.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { start } from './bridge.js';
import { fixture } from './fixture.js';

const daemon = process.env.MASTERHUBD_TEST_BIN;
test('two terminals publish to a real daemon and reclaim disconnected leases', {
  skip: !daemon || process.platform !== 'linux',
  timeout: 15000,
}, async t => {
  const dir = mkdtempSync(join(tmpdir(), 'omh-source-'));
  const config = join(dir, 'config.toml');
  writeFileSync(config, '[[profile]]\nname="Demo"\n[[profile.page]]\nname="Sessions"\n');
  const child = spawn(resolve(daemon), ['--no-modules', '--config', config], {
    env: { PATH: process.env.PATH, HOME: dir, XDG_CONFIG_HOME: dir, XDG_STATE_HOME: dir, XDG_RUNTIME_DIR: dir },
    stdio: ['ignore', 'ignore', 'inherit'],
  });
  const sources = [];
  t.after(async () => {
    for (const source of sources) source.stop();
    if (child.exitCode === null && child.signalCode === null && child.pid) {
      const closed = once(child, 'close');
      child.kill();
      await closed;
    }
    rmSync(dir, { recursive: true, force: true });
  });
  await once(child, 'spawn');
  function connect(instance) {
    return new Promise(resolve => {
      const source = start({ client: fixture().client }, {
        path: join(dir, 'openmasterhub.sock'), instance, retryMs: 50,
        onPublished: data => resolve({ source, data }),
      });
      source.observe({ type: 'session', sessionID: 'review' });
      sources.push(source);
    });
  }
  const [a, b] = await Promise.all([connect('a'), connect('b')]);
  assert.notEqual(a.data.lease, b.data.lease);
  assert.equal(a.data.visits.length, 1);
  assert.deepEqual(a.data.sessions.map(s => s.state), ['waiting', 'running']);
  assert.deepEqual(a.data.sessions, b.data.sessions);
  a.source.stop();
  const replacement = await connect('a');
  assert.notEqual(a.data.lease, replacement.data.lease);
  assert.equal(replacement.data.revision, 1);
});
