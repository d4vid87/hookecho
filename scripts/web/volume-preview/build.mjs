// Version the viewer's small module graph from leaves to root. The iframe
// uses srcdoc so it cannot replace the PWA's cached navigation document.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
const read = (file) => readFileSync(new URL(file, import.meta.url), 'utf8');
function asset(name, body, ext = 'js') {
  const hash = createHash('sha256').update(body).digest('hex').slice(0, 8);
  const url = 'volume-' + name + '-' + hash + '.' + ext;
  writeFileSync('web/dist/' + url, body);
  return url;
}
const font = asset('inter', readFileSync('site/public/fonts/InterVariable-subset.woff2'), 'woff2');
const css = read('style.css').replace('InterVariable-subset.woff2', '/dist/' + font);
const modules = new Map();
for (const name of ['data', 'render', 'live', 'app']) {
  let source = read(name + '.mjs');
  for (const [file, url] of modules) source = source.replaceAll('./' + file, './' + url);
  if (source.includes('.mjs')) throw Error('Unversioned volume import in ' + name);
  modules.set(name + '.mjs', asset(name, source));
}
const html = read('index.html')
  .replace('<link rel="stylesheet" href="style.css" />', () => '<style>' + css + '</style>')
  .replace('src="app.mjs"', 'src="/dist/' + modules.get('app.mjs') + '"');
const host = read('host.mjs').replace("frame.src = './volume/index.html?live';",
  () => 'frame.srcdoc = ' + JSON.stringify(html) + ';');
if (!host.includes('frame.srcdoc')) throw Error('Missing storm volume document');
console.log(asset('host', host));
