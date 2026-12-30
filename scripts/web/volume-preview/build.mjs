// Version the viewer's small module graph from leaves to root. The iframe
// uses srcdoc so it cannot replace the PWA's cached navigation document.
import { windowBundle } from "./flex-build.mjs";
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
const css = transformSync(read('style.css'), { loader: 'css', minify: true }).code
  .replace('InterVariable-subset.woff2', '/dist/' + font);
// Keep this behind the existing on-demand host. Include the live decoder
// in the viewer to avoid another round trip after the iframe starts up.
const options = { format: 'esm', target: 'es2022', minify: true };
const viewer = buildSync({
  ...options, entryPoints: [fileURLToPath(new URL('app.mjs', import.meta.url))],
  bundle: true, external: ["./window-flex.mjs"], write: false,
});
const flex = asset("flex", windowBundle());
const script = viewer.outputFiles[0].text.replaceAll("./window-flex.mjs", "./" + flex);
// shellAssets follows the exact hashed import from the app to the React workspace.
// An unresolved local preview path would otherwise only fail when opening a volume.
if (!script.includes('./' + flex) || script.includes('window-flex.mjs'))
  throw Error('Missing bundled storm volume workspace');
const app = asset("app", script);
const html = read('index.html')
  .replace('<link rel="stylesheet" href="style.css" />', () => '<style>' + css + '</style>')
  .replace('src="app.mjs"', 'src="/dist/' + app + '"');
if (!html.includes('/dist/' + app) || !html.includes('/dist/' + font))
  throw Error('Missing bundled storm volume script or styles');
const host = read('host.mjs').replace("frame.src = './volume/index.html?live';",
  () => 'frame.srcdoc = ' + JSON.stringify(html) + ';');
if (!host.includes('frame.srcdoc')) throw Error('Missing storm volume document');
console.log(asset('host', transformSync(host, options).code));
