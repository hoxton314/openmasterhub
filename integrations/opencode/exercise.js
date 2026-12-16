import { start } from './bridge.js';
import { fixture } from './fixture.js';

const [, , path, instance = 'synthetic-demo'] = process.argv;
if (!path?.startsWith('/')) {
  console.error('Usage: node exercise.js /absolute/isolated/openmasterhub.sock [instance]');
  process.exit(2);
}

let current = { type: 'session', sessionID: 'review' };
const router = {
  current: () => current,
  navigate(route) {
    console.log('Synthetic navigation', route);
    current = route;
    source.observe(route);
  },
};
const source = start({ client: fixture().client, ui: { router } }, {
  path, instance,
  onPublished(snapshot) { console.log('Acknowledged', JSON.stringify(snapshot)); },
});
source.observe(current);
console.log('Waiting for session_sources_v1. Press Ctrl+C to disconnect.');
process.once('SIGINT', source.stop);
process.once('SIGTERM', source.stop);
