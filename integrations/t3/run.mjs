import { start } from './source.mjs';

const [project, flag, ...extra] = process.argv.slice(2);
if (!project || project.startsWith('-') || (flag && flag !== '--titles') || extra.length) {
  console.error('Usage: node integrations/t3/run.mjs PROJECT_DIRECTORY [--titles]');
  process.exit(1);
}
let source;
try {
  source = start(project, { titles: flag === '--titles' });
} catch {
  console.error('T3 Code: cannot start source. Check that the project directory exists and is accessible.');
  process.exit(1);
}
console.error('T3 source instance ' + source.instance);
for (const signal of ['SIGINT', 'SIGTERM']) process.once(signal, () => source.stop());
