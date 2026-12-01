// The update notice: asks GitHub for the project's releases (at most every six hours) and offers
// the newest one that is newer than this build. It only tells; installing stays with the user.
// The two switches live in Settings › About and are remembered on this computer.

import pkg from '../../package.json';
import { newestFor, readReleases, type Release } from './updates';

export const RELEASES_URL = 'https://api.github.com/repos/hoxton314/openmasterhub/releases?per_page=30';
const OFF_KEY = 'omh.update.off';
const EXPERIMENTAL_KEY = 'omh.update.experimental';
const CACHE_KEY = 'omh.update.releases';
const CHECKED_KEY = 'omh.update.checked';
const SKIPPED_KEY = 'omh.update.skipped';
const FRESH_MS = 6 * 60 * 60 * 1000;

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
    // Without storage the choice lasts until the app closes.
  }
};

export const updates = $state({
  /** Tell about new versions (on unless switched off). */
  notify: read(OFF_KEY) !== '1',
  /** Also tell about pre-releases (off unless switched on). */
  experimental: read(EXPERIMENTAL_KEY) === '1',
  status: 'idle' as 'idle' | 'checking' | 'ok' | 'error',
  checked: Number(read(CHECKED_KEY)) || 0,
  error: undefined as string | undefined,
  /** The newest release newer than this build, under the current switches. */
  latest: undefined as Release | undefined,
  /** The notice is open. */
  open: false,
});

let releases: Release[] = [];
/** The version answered with "Later": not offered again until the app restarts. */
let later: string | undefined;

function pick(announce: boolean) {
  updates.latest = updates.notify ? newestFor(releases, pkg.version, updates.experimental) : undefined;
  const v = updates.latest?.version;
  if (announce && v && v !== later && v !== read(SKIPPED_KEY)) updates.open = true;
  if (!v) updates.open = false;
}

/** Ask for the releases when the last answer is over six hours old, or now with `force`. */
export async function checkForUpdates(force = false): Promise<void> {
  if (!updates.notify || updates.status === 'checking') return;
  if (!force && Date.now() - updates.checked < FRESH_MS) {
    try {
      releases = readReleases(JSON.parse(read(CACHE_KEY) ?? '[]'));
      return pick(true);
    } catch {
      // An unreadable cache: ask again.
    }
  }
  updates.status = 'checking';
  updates.error = undefined;
  try {
    const res = await fetch(RELEASES_URL, { headers: { Accept: 'application/vnd.github+json' }, cache: 'no-cache', signal: AbortSignal.timeout(10_000) });
    if (!res.ok) throw new Error(`GitHub answered ${res.status}`);
    const json = await res.json();
    releases = readReleases(json);
    write(CACHE_KEY, JSON.stringify(releases.map((r) => ({ tag_name: r.version, prerelease: r.experimental, html_url: r.url, body: r.notes, published_at: r.published }))));
    updates.checked = Date.now();
    write(CHECKED_KEY, String(updates.checked));
    updates.status = 'ok';
    pick(true);
  } catch (e) {
    updates.status = 'error';
    updates.error = e instanceof TypeError || (typeof navigator !== 'undefined' && !navigator.onLine) ? 'offline' : e instanceof Error ? e.message : String(e);
  }
}

export function setUpdateNotify(on: boolean): void {
  updates.notify = on;
  write(OFF_KEY, on ? null : '1');
  if (on) void checkForUpdates(true);
  else pick(false);
}

export function setUpdateExperimental(on: boolean): void {
  updates.experimental = on;
  write(EXPERIMENTAL_KEY, on ? '1' : null);
  pick(false);
  if (on) void checkForUpdates(true);
}

/** Close the notice: `skip` never offers this version again, otherwise it returns with the next start. */
export function dismissUpdate(skip = false): void {
  const v = updates.latest?.version;
  if (v && skip) write(SKIPPED_KEY, v);
  later = v;
  updates.open = false;
}

/** Open the notice again (from Settings), whatever was skipped. */
export function showUpdate(): void {
  if (updates.latest) updates.open = true;
}
