// Keeps the library's templates current between app releases: reads the index that the
// repository publishes after each merge (`.github/workflows/library.yml`) and remembers it on this
// computer, so the last synced set also shows offline. Integrations are code and come with the app.

import pkg from '../../../package.json';
import { setSynced } from './index';
import { readIndex } from './validate';

export const INDEX_URL = 'https://raw.githubusercontent.com/hoxton314/openmasterhub/library-index/index.json';
const CACHE_KEY = 'omh.library.index';
const CHECKED_KEY = 'omh.library.checked';
const OFF_KEY = 'omh.library.syncOff';
/** How long a check stays fresh. */
const FRESH_MS = 60 * 60 * 1000;

const read = (key: string) => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};
const write = (key: string, value: string | null) => {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    // Storage can be unavailable; the sync then simply does not persist.
  }
};

export const library = $state({
  /** Bumped when the template list changed: read it to re-list. */
  rev: 0,
  enabled: read(OFF_KEY) !== '1',
  status: 'idle' as 'idle' | 'checking' | 'ok' | 'error',
  /** Unix ms of the last successful check; 0 = never. */
  checked: Number(read(CHECKED_KEY)) || 0,
  error: undefined as string | undefined,
});

function apply(text: string | null): boolean {
  if (!text) return false;
  setSynced(readIndex(JSON.parse(text), pkg.version));
  library.rev++;
  return true;
}

/** Show the templates remembered from the last sync (called once at startup). */
export function loadCachedLibrary(): void {
  try {
    apply(read(CACHE_KEY));
  } catch {
    write(CACHE_KEY, null);
  }
}

/** Fetch the index when the last check is over an hour old, or now with `force`. */
export async function syncLibrary(force = false): Promise<void> {
  if (!library.enabled || library.status === 'checking') return;
  if (!force && Date.now() - library.checked < FRESH_MS) return;
  library.status = 'checking';
  library.error = undefined;
  try {
    const res = await fetch(INDEX_URL, { cache: 'no-cache', signal: AbortSignal.timeout(10_000) });
    if (!res.ok) throw new Error(`GitHub answered ${res.status}`);
    const text = await res.text();
    apply(text);
    write(CACHE_KEY, text);
    library.checked = Date.now();
    write(CHECKED_KEY, String(library.checked));
    library.status = 'ok';
  } catch (e) {
    library.status = 'error';
    library.error = e instanceof TypeError || (typeof navigator !== 'undefined' && !navigator.onLine) ? 'offline' : e instanceof Error ? e.message : String(e);
  }
}

/** Turn syncing on or off; off keeps the templates of the last sync and stops asking for new ones. */
export function setLibrarySync(on: boolean): void {
  library.enabled = on;
  write(OFF_KEY, on ? null : '1');
  if (on) void syncLibrary(true);
  else library.status = 'idle';
}

/** "5 min ago", "3 h ago", "2 days ago". */
export function ago(ms: number, now = Date.now()): string {
  const min = Math.max(0, Math.round((now - ms) / 60_000));
  if (min < 1) return 'just now';
  if (min < 60) return `${min} min ago`;
  const h = Math.round(min / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  return `${d} day${d === 1 ? '' : 's'} ago`;
}
