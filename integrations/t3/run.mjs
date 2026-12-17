import { start } from './source.mjs';

const [project, flag, ...extra] = process.argv.slice(2);
if (!project || project.startsWith('-') || (flag && flag !== '--titles') || extra.length) {
  console.error('Usage: node integrations/t3/run.mjs PROJECT_DIRECTORY [--titles]');
  process.exit(1);
}
const source = start(project, { titles: flag === '--titles' });
for (const signal of ['SIGINT', 'SIGTERM']) process.once(signal, () => source.stop());
