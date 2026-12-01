// Pure helpers of the update notice: version order, which release to offer, release notes as text.

/** One GitHub release, as much as the notice needs. */
export interface Release {
  version: string;
  /** A pre-release ("experimental"). */
  experimental: boolean;
  url: string;
  notes: string;
  published?: string;
}

const parse = (v: string) => {
  const [core, pre] = v.replace(/^v/, '').split('+')[0].split(/-(.*)/s);
  return { core: core.split('.').map((x) => parseInt(x, 10) || 0), pre: pre ? pre.split('.') : [] };
};

/** Semver order: negative when `a` is older than `b`. `2.1.0-beta.2` < `2.1.0-beta.10` < `2.1.0`. */
export function compareVersions(a: string, b: string): number {
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if ((x.core[i] ?? 0) !== (y.core[i] ?? 0)) return (x.core[i] ?? 0) - (y.core[i] ?? 0);
  if (!x.pre.length || !y.pre.length) return (x.pre.length ? 0 : 1) - (y.pre.length ? 0 : 1);
  for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i++) {
    const [p, q] = [x.pre[i], y.pre[i]];
    if (p === undefined || q === undefined) return p === undefined ? -1 : 1;
    const [n, m] = [/^\d+$/.test(p) ? Number(p) : NaN, /^\d+$/.test(q) ? Number(q) : NaN];
    if (!Number.isNaN(n) && !Number.isNaN(m)) {
      if (n !== m) return n - m;
    } else if (Number.isNaN(n) !== Number.isNaN(m)) return Number.isNaN(n) ? 1 : -1;
    else if (p !== q) return p < q ? -1 : 1;
  }
  return 0;
}

/** The releases of a GitHub `/releases` answer that this app can read; drafts and odd tags are left out. */
export function readReleases(json: unknown): Release[] {
  if (!Array.isArray(json)) throw new Error('not a list of releases');
  const out: Release[] = [];
  for (const r of json) {
    if (!r || typeof r !== 'object' || r.draft || typeof r.tag_name !== 'string' || !/^v?\d+\.\d+\.\d+/.test(r.tag_name)) continue;
    const version = r.tag_name.replace(/^v/, '');
    // Only links to the project's own release pages are opened.
    const url = typeof r.html_url === 'string' && r.html_url.startsWith(RELEASES_PAGE) ? r.html_url : `${RELEASES_PAGE}/tag/${encodeURIComponent(r.tag_name)}`;
    out.push({ version, experimental: !!r.prerelease || version.includes('-'), url, notes: typeof r.body === 'string' ? r.body.slice(0, 20_000) : '', published: typeof r.published_at === 'string' ? r.published_at : undefined });
  }
  return out;
}

export const RELEASES_PAGE = 'https://github.com/hoxton314/openmasterhub/releases';

/** The newest release that is newer than `current`; experimental ones only when asked for. */
export function newestFor(releases: Release[], current: string, experimental: boolean): Release | undefined {
  return releases
    .filter((r) => (experimental || !r.experimental) && compareVersions(r.version, current) > 0)
    .sort((a, b) => compareVersions(b.version, a.version))[0];
}

export type NoteLine = { kind: 'heading' | 'item' | 'text'; text: string };

/** Release notes (Markdown) as plain lines: images dropped, links and emphasis reduced to their text. */
export function noteLines(markdown: string, max = 60): NoteLine[] {
  const out: NoteLine[] = [];
  for (const raw of markdown.split(/\r?\n/)) {
    const line = raw
      .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
      .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
      .replace(/<[^>]+>/g, '')
      .replace(/(\*\*|__|`)/g, '')
      .trim();
    if (!line || /^[-=*_]{3,}$/.test(line)) continue;
    const h = /^#{1,6}\s+(.*)$/.exec(line);
    const li = /^(?:[-*+]|\d+\.)\s+(.*)$/.exec(line);
    out.push(h ? { kind: 'heading', text: h[1] } : li ? { kind: 'item', text: li[1] } : { kind: 'text', text: line });
    if (out.length >= max) break;
  }
  return out;
}
