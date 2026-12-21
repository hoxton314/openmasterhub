import { randomUUID } from 'node:crypto';
import { startSource } from '../session-source.mjs';
import { history, opaque, snapshot } from './sessions.js';

export function start({ client, ui }, {
  instance = process.env.OPENMASTERHUB_OPENCODE_INSTANCE || randomUUID(),
  ...options
} = {}) {
  const { observe, visits } = history();
  const source = opaque(instance);
  const bridge = startSource({
    provider: 'opencode', instance: source, label: 'OpenCode ' + source.slice(0, 6),
    snapshot: signal => snapshot(client, visits, signal),
    activate(sessionID) {
      const current = ui.router.current();
      if (current.type === 'session' && current.sessionID === sessionID) return;
      return ui.router.navigate({ type: 'session', sessionID });
    },
  }, options);
  return { observe, stop: bridge.stop };
}
