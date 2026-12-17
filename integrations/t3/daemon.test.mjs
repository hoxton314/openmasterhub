import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { start } from './source.mjs';

const daemon = process.env.MASTERHUBD_TEST_BIN;
test('publish to an isolated daemon, clear rows, then reclaim the project', {
  skip: !daemon || process.platform !== 'linux', timeout: 15000,
}, async t => {
  const dir = mkdtempSync(join(tmpdir(), 'omh-t3-'));
  const config = join(dir, 'config.toml');
  writeFileSync(config, '[[profile]]\nname="Test"\n');
  const child = spawn(resolve(daemon), ['--no-modules', '--config', config], {
    env: { PATH: process.env.PATH, HOME: dir, XDG_RUNTIME_DIR: dir },
    stdio: 'ignore',
  });
  let bridge;
  t.after(async () => {
    bridge?.stop();
    if (child.pid && child.exitCode === null && child.signalCode === null) {
      const closed = once(child, 'close');
      child.kill();
      await closed;
    }
    rmSync(dir, { recursive: true, force: true });
  });
  await once(child, 'spawn');
  let rows = [{ threadId: 'a', link: 'https://app.t3.codes/threads/env/a', waitingForInput: true }];
  const options = { path: join(dir, 'openmasterhub.sock'), pollMs: 25, retryMs: 50, list: async () => rows };
  const warnings = [];
  let attempts = 0;
  const published = [];
  await new Promise(done => {
    bridge = start(dir, {
      ...options, warn: message => warnings.push(message),
      async list() {
        if (++attempts <= 2) throw new Error('private CLI output');
        if (attempts === 3) return {};
        return rows;
      },
      onPublished(msg) {
        published.push(msg);
        rows = [];
        if (published.length === 2) done();
      },
    });
  });
  assert.equal(warnings.length, 1);
  assert.match(warnings[0], /t3 thread list/);
  assert.doesNotMatch(warnings[0], /private/);
  assert.equal(published[0].sessions[0].state, 'waiting');
  assert.deepEqual(published[1].sessions, []);
  assert.equal(published[1].revision, 2);
  bridge.stop();
  const fresh = await new Promise(done => {
    bridge = start(dir, { ...options, onPublished: done });
  });
  assert.notEqual(fresh.lease, published[0].lease);
  assert.equal(fresh.revision, 1);
});
