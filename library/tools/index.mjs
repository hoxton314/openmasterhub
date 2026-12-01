// Library tooling for CI (plain Node, no dependencies). The rules themselves are checked by the
// app's tests (`app/src/lib/templates/validate.ts`); this only packs and summarises.
//
//   node library/tools/index.mjs build <out.json>     the index the app syncs from
//   node library/tools/index.mjs commands [files...]  Markdown list of the commands templates run

import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dir = join(dirname(fileURLToPath(import.meta.url)), '..', 'templates');
const load = (file) => JSON.parse(readFileSync(file, 'utf8'));

/** Every `cmd` action in a template, without repeats. */
function commands(value, out = new Set()) {
  if (Array.isArray(value)) value.forEach((v) => commands(v, out));
  else if (value && typeof value === 'object') {
    for (const [k, v] of Object.entries(value)) {
      if (k === 'cmd' && typeof v === 'string') out.add(v);
      else commands(v, out);
    }
  }
  return out;
}

const [mode, ...args] = process.argv.slice(2);
if (mode === 'build') {
  const templates = readdirSync(dir).filter((f) => f.endsWith('.json')).sort().map((f) => load(join(dir, f)));
  writeFileSync(args[0], JSON.stringify({ schema: 1, commit: process.env.GITHUB_SHA ?? null, templates }));
  console.log(`${templates.length} templates → ${args[0]}`);
} else if (mode === 'commands') {
  const files = args.length ? args.filter((f) => f.endsWith('.json')) : readdirSync(dir).filter((f) => f.endsWith('.json')).map((f) => join(dir, f));
  console.log('## Commands in the changed templates\n');
  console.log('A `cmd` action runs on the computer of everyone who adds the template. Read each one.\n');
  let any = false;
  for (const file of files) {
    let t;
    try {
      t = load(file);
    } catch {
      continue; // deleted in this pull request, or not JSON (the tests report that)
    }
    const list = [...commands(t)];
    const by = t.author?.github ? `@${t.author.github}` : (t.author?.name ?? 'no author');
    console.log(`### \`${basename(file)}\` by \`${by}\`\n`);
    console.log(list.length ? list.map((c) => `- \`${c.replaceAll('`', "'")}\``).join('\n') : 'No commands.');
    console.log();
    any = true;
  }
  if (!any) console.log('No templates changed.');
} else {
  console.error('usage: index.mjs build <out.json> | commands [files...]');
  process.exit(2);
}
