// Use the web build's locked React runtime even when the Broadcast toolchain isn't installed.
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { writeFileSync } from 'node:fs';
const require = createRequire(new URL('../bundler/package.json', import.meta.url));
const { buildSync } = require('esbuild');
export function windowBundle() {
  const path = (name) => fileURLToPath(new URL('../bundler/node_modules/' + name, import.meta.url));
  return buildSync({
    stdin: {
      contents:
        "export { mountChrome } from '../bundler/volume'; export { mountWindow } from '../../broadcast/ui/window-flex';",
      resolveDir: fileURLToPath(new URL('.', import.meta.url)),
    },
    alias: {
      react: path('react'),
      'react-dom': path('react-dom'),
      'flexlayout-react': path('flexlayout-react'),
    },
    loader: { '.css': 'text' },
    jsx: 'automatic',
    bundle: true,
    minify: true,
    legalComments: 'inline',
    target: 'es2022',
    format: 'esm',
    write: false,
  }).outputFiles[0].contents;
}
if (process.argv[1] === fileURLToPath(import.meta.url)) writeFileSync(process.argv[2], windowBundle());
