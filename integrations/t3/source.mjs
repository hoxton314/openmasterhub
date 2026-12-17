import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';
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
  titles = false,
  list = async signal => JSON.parse((await run('t3', ['thread', 'list', '--project', resolve(project), '--json'],
    { signal, timeout: 10000, maxBuffer: 8 * 1024 * 1024 })).stdout),
  activate = link => run(process.platform === 'darwin' ? 'open' : 'xdg-open', [link], { timeout: 5000 }),
  ...options
} = {}) {
  return startSource({
    provider: 't3', instance: opaque(resolve(project)), label: 'T3 Code',
    snapshot: async signal => projectRows(await list(signal), titles),
    activate,
  }, { pollMs: 5000, retryMs: 5000, ...options });
}
