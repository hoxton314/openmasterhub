import { randomUUID } from 'node:crypto';
import { createConnection } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { history, opaque, snapshot } from './sessions.js';

const MAX_LINE = 1024 * 1024;
const positive = n => Number.isSafeInteger(n) && n > 0;

function readLines(socket, receive) {
  const decoder = new TextDecoder('utf-8', { fatal: true });
  let parts = [], size = 0;
  socket.on('data', chunk => {
    try {
      let start = 0;
      while (start < chunk.length && !socket.destroyed) {
        const end = chunk.indexOf(10, start);
        const part = chunk.subarray(start, end < 0 ? chunk.length : end);
        size += part.length;
        if (size > MAX_LINE) return socket.destroy();
        parts.push(part);
        if (end < 0) return;
        receive(JSON.parse(decoder.decode(Buffer.concat(parts, size))));
        size = 0;
        parts = [];
        start = end + 1;
      }
    } catch {
      socket.destroy();
    }
  });
}

export function start({ client, ui }, {
  path = join(process.env.XDG_RUNTIME_DIR || tmpdir(), 'openmasterhub.sock'),
  instance = process.env.OPENMASTERHUB_OPENCODE_INSTANCE || randomUUID(),
  pollMs = 1000, retryMs = 2000, timeoutMs = 15000,
  onPublished,
} = {}) {
  const { observe, visits } = history();
  const source = opaque(instance);
  let stopped = false, retry, disconnect;

  function connect() {
    const socket = createConnection({ path });
    const controller = new AbortController();
    const seen = new Set();
    let timer, pending, lease, routes, previous;
    let id = 0, revision = 0;
    function close() {
      clearTimeout(timer);
      socket.destroy();
      controller.abort();
    }
    disconnect = close;
    socket.on('error', close);
    socket.once('end', close);
    socket.once('close', () => {
      close();
      if (!stopped) retry = setTimeout(connect, retryMs);
    });

    // One deadline at a time, independent of unrelated daemon broadcasts.
    function schedule(fn, delay) {
      clearTimeout(timer);
      timer = setTimeout(fn, delay);
    }
    function request(method, params, accept) {
      const line = JSON.stringify({ id: ++id, method, params });
      if (Buffer.byteLength(line) > MAX_LINE) return close();
      pending = accept;
      schedule(close, timeoutMs);
      socket.write(line + '\n');
    }
    schedule(close, timeoutMs);
    socket.once('connect', () => {
      request('get_capabilities', undefined, caps => {
        if (!Array.isArray(caps) || !caps.includes('session_sources_v1')) return close();
        request('register_session_source', {
          version: 1, provider: 'opencode', instance: source, label: 'OpenCode ' + source.slice(0, 6),
        }, result => {
          if (result.version !== 1 || !positive(result.lease)) return close();
          lease = result.lease;
          void publish();
        });
      });
    });

    async function publish() {
      schedule(close, timeoutMs);
      try {
        const next = await snapshot(client, visits, controller.signal);
        if (socket.destroyed) return;
        const key = JSON.stringify(next.data);
        if (key === previous) return schedule(publish, pollMs);
        // Neither revision is safe to route while replacement is unacknowledged.
        routes = undefined;
        request('replace_sessions', { lease, revision: ++revision, ...next.data }, result => {
          if (result.revision !== revision) return close();
          routes = next.routes;
          previous = key;
          onPublished?.({ lease, revision, ...next.data });
          schedule(publish, pollMs);
        });
      } catch {
        close();
      }
    }

    readLines(socket, message => {
      if (message.type === 'response') {
        if (!pending || message.id !== id) return;
        const accept = pending;
        pending = undefined;
        if (message.error != null || message.result == null) return close();
        accept(message.result);
        return;
      }
      if (message.type !== 'event' || message.event !== 'activate_session') return;
      const event = message.data;
      if (!routes || event?.lease !== lease || event.revision !== revision ||
          !routes.has(event.session_id) || !positive(event.activation_id) ||
          seen.has(event.activation_id)) return;
      if (seen.size >= 65536) return close();
      seen.add(event.activation_id);
      const sessionID = routes.get(event.session_id);
      try {
        const current = ui.router.current();
        if (current.type === 'session' && current.sessionID === sessionID) return;
        Promise.resolve(ui.router.navigate({ type: 'session', sessionID })).catch(() => {});
      } catch {
        // Navigation is best effort. Only the TUI route observer records visits.
      }
    });
  }
  connect();
  return {
    observe,
    stop() {
      stopped = true;
      clearTimeout(retry);
      disconnect();
    },
  };
}
