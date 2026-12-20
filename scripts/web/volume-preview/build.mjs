// Version the viewer's small module graph from leaves to root. The iframe
// uses srcdoc so it cannot replace the PWA's cached navigation document.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const { buildSync, transformSync } = createRequire(new URL('../bundler/package.json', import.meta.url))('esbuild');
const read = (file) => readFileSync(new URL(file, import.meta.url), 'utf8');
function asset(name, body, ext = 'js') {
  const hash = createHash('sha256').update(body).digest('hex').slice(0, 8);
  const url = 'volume-' + name + '-' + hash + '.' + ext;
  writeFileSync('web/dist/' + url, body);
  return url;
}
const font = asset('inter', readFileSync('site/public/fonts/InterVariable-subset.woff2'), 'woff2');
const css = read('style.css').replace('InterVariable-subset.woff2', '/dist/' + font);
// Keep this behind the existing on-demand host. Include the live decoder
// in the viewer to avoid another round trip after the iframe starts up.
const options = { format: 'esm', target: 'es2022', minify: true };
const viewer = buildSync({
  ...options, entryPoints: [fileURLToPath(new URL('app.mjs', import.meta.url))],
  bundle: true, write: false,
});
const app = asset('app', viewer.outputFiles[0].contents);
const html = read('index.html')
  .replace('<link rel="stylesheet" href="style.css" />', () => '<style>' + css + '</style>')
  .replace('src="app.mjs"', 'src="/dist/' + app + '"');
const host = read('host.mjs').replace("frame.src = './volume/index.html?live';",
  () => 'frame.srcdoc = ' + JSON.stringify(html) + ';');
if (!host.includes('frame.srcdoc')) throw Error('Missing storm volume document');
console.log(asset('host', transformSync(host, options).code));
