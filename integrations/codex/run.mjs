import { openStore, start } from './source.mjs';

const [command, ...extra] = process.argv.slice(2);
if (extra.length || !['hook', 'serve'].includes(command)) {
  console.error('Usage: node integrations/codex/run.mjs hook|serve');
  process.exit(1);
}

if (command === 'hook') {
  // Always advisory. Never return a permission decision or echo hook data.
  try {
    const chunks = [];
    let bytes = 0;
    for await (const chunk of process.stdin) {
      bytes += chunk.length;
      if (bytes > 1024 * 1024) process.exit(0);
      chunks.push(chunk);
    }
    const event = JSON.parse(Buffer.concat(chunks).toString('utf8'));
    const store = openStore();
    try { store.record(event); } finally { store.close(); }
  } catch {
    // Even a failed hook must leave Codex in control.
  }
} else {
  const store = openStore();
  const source = start(store);
  function stop() {
    source.stop();
    store.close();
  }
  for (const signal of ['SIGINT', 'SIGTERM']) process.once(signal, stop);
}
