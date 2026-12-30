// Ship the same self-contained module in Cargo builds, even without Node installed.
import { build } from 'esbuild';
import { readFile, writeFile } from 'node:fs/promises';

const { outputFiles } = await build({
  entryPoints: ['desk.tsx'],
  bundle: true,
  loader: { '.css': 'text' },
  minify: true,
  format: 'esm',
  target: 'es2022',
  jsx: 'automatic',
  legalComments: 'inline',
  write: false,
});
const licenses = await Promise.all(
  ['react', 'react-dom', 'scheduler', 'flexlayout-react'].map(
    async (name) => name + '\n' + (await readFile('node_modules/' + name + '/LICENSE', 'utf8')),
  ),
);
for (const [file, contents] of [
  ['../vendor/desk.mjs', outputFiles[0].text],
  ['../vendor/desk.LICENSE', licenses.join('\n')],
]) {
  if (!process.argv.includes('--check')) await writeFile(file, contents);
  else if ((await readFile(file, 'utf8')) !== contents)
    throw Error(file + ' is stale. Run npm run build --prefix scripts/broadcast/ui.');
}
