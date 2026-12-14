// Writes the built-in icon set the service draws and the app's picker shows, from the installed
// lucide-svelte: `node app/scripts/gen-icons.mjs` after updating it. One icon per line, so an
// update reads as a diff.
import { copyFileSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const lucide = new URL('../node_modules/lucide-svelte/', import.meta.url);
const assets = new URL('../../crates/masterhub-core/assets/', import.meta.url);
const escape = (v) => String(v).replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');

const lines = [];
for (const file of readdirSync(new URL('dist/icons/', lucide)).filter((f) => f.endsWith('.svelte')).sort()) {
  const source = readFileSync(new URL(`dist/icons/${file}`, lucide), 'utf8');
  const node = source.match(/^const iconNode = (\[.*\]);$/m);
  if (!node) continue; // an alias of another icon
  const body = JSON.parse(node[1])
    .map(([tag, attrs]) => `<${tag}${Object.entries(attrs).map(([k, v]) => ` ${k}="${escape(v)}"`).join('')}/>`)
    .join('');
  lines.push(`${JSON.stringify(file.replace('.svelte', ''))}:${JSON.stringify(body)}`);
}
writeFileSync(new URL('lucide.json', assets), `{\n${lines.join(',\n')}\n}\n`);
copyFileSync(new URL('LICENSE', lucide), new URL('LUCIDE_LICENSE', assets));
console.log(`${lines.length} icons → ${fileURLToPath(assets)}lucide.json`);
