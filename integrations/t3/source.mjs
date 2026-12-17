import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { realpathSync } from 'node:fs';
import { promisify } from 'node:util';
import { startSource } from '../session-source.mjs';

const run = promisify(execFile);
const opaque = text => createHash('sha256').update(text).digest('hex').slice(0, 32);
const valid = id => typeof id === 'string' && /^[A-Za-z0-9][A-Za-z0-9_:.%-]{0,1023}$/.test(id);

function state(row) {
  if (row.waitingForInput) return 'waiting';
  if (row.blockedOnThreadWait) return 'blocked';
  switch (row.status) {
    case 'pending': case 'running': case 'waiting': return 'running';
    case 'completed': return 'completed';
    case 'failed': return 'failed';
    default: return 'idle';
  }
}

export function projectRows(rows, titles = false) {
  if (!Array.isArray(rows)) throw new Error('Expected t3 thread list --json');
  const sessions = [], routes = new Map();
  for (const row of rows) {
    if (!row || row.settled || row.snoozed || !valid(row.threadId)) continue;
    if (typeof row.link !== 'string') continue;
    const match = /^https:\/\/app\.t3\.codes\/threads\/([A-Za-z0-9_-]+)\/(.+)$/.exec(row.link);
    if (!match || match[1].length > 1024 || match[2] !== encodeURIComponent(row.threadId)) continue;
    const id = opaque(match[1] + '/' + row.threadId);
    if (routes.has(id)) continue;
    const title = titles && typeof row.title === 'string'
      ? Array.from(row.title.replace(/[\p{Cc}\s]+/gu, ' ').trim()).slice(0, 64).join('') : '';
    sessions.push({ id, title: title || 'T3 ' + id.slice(0, 6), state: state(row) });
    routes.set(id, 't3code://threads/' + match[1] + '/' + match[2]);
    if (sessions.length === 1024) break;
  }
  return { data: { sessions, visits: [] }, routes };
}

export function start(project, {
  titles = false, warn = console.error,
  list = async signal => JSON.parse((await run('t3', ['thread', 'list', '--project', project, '--json'],
    { signal, timeout: 10000, maxBuffer: 8 * 1024 * 1024 })).stdout),
  activate = link => run(process.platform === 'darwin' ? 'open' : 'xdg-open', [link], { timeout: 5000 }),
  ...options
} = {}) {
  project = realpathSync(project);
  const instance = opaque(project);
  let failed = false;
  const source = startSource({
    provider: 't3', instance, label: 'T3 Code ' + instance.slice(0, 6),
    async snapshot(signal) {
      try {
        const result = projectRows(await list(signal), titles);
        failed = false;
        return result;
      } catch (error) {
        // CLI errors can include the project path, stderr or private thread data.
        if (!signal.aborted && !failed) {
          failed = true;
          warn(error?.code === 'ENOENT' ? 'T3 Code: t3 missing from PATH, retrying.'
            : 'T3 Code: cannot list threads, check t3 thread list --project DIRECTORY --json. Retrying.');
        }
        throw error;
      }
    },
    async activate(link) {
      try {
        await activate(link);
      } catch {
        warn('T3 Code: cannot open thread, check the desktop t3code:// handler.');
      }
    },
  }, { pollMs: 5000, retryMs: 5000, ...options });
  return { instance, stop: source.stop };
}
