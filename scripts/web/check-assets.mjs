import {createHash} from 'node:crypto';
import {shellAssets} from './shell-assets.mjs';

// Check production aliases too: a healthy deployment URL can hide a poisoned CDN response.
for (const origin of process.argv.slice(2)) {
  const page = await fetch(origin);
  if (!page.ok) throw new Error(`${origin}: HTTP ${page.status}`);
  const html = await page.text();
  const paths = await shellAssets(html, async path => {
    const response = await fetch(new URL(path, origin));
    if (!response.ok || !response.headers.get('content-type')?.includes('javascript')) {
      throw new Error(`${origin} ${path}: ${response.status} ${response.headers.get('content-type')}`);
    }
    return response.text();
  });
  // HLS is optional and loads on demand; verify its deployment without precaching it.
  paths.push('/vendor/hls-1.7.3.min.js');
  for (const path of paths.filter(path => path !== '/')) {
    // Exercise the same compressed representation a browser can negotiate.
    // fetch decodes Content-Encoding before exposing the response body.
    const binary = path.match(/-([a-f0-9]{8})\.(?:wasm|ttf)$/);
    const response = await fetch(new URL(path, origin),
      binary ? {headers: {'accept-encoding': 'br'}} : {});
    const type = response.headers.get('content-type') || '';
    const expected = path.includes('.wasm') ? 'application/wasm' : path.includes('.js') ? 'javascript' : null;
    if (!response.ok || (expected ? !type.includes(expected) : type.includes('text/html'))) {
      throw new Error(`${origin} ${path}: ${response.status} ${type}`);
    }
    if (binary) {
      const digest = createHash('sha256').update(new Uint8Array(await response.arrayBuffer())).digest('hex');
      if (!digest.startsWith(binary[1])) throw new Error(`${origin} ${path}: decoded asset hash mismatch`);
    } else {
      await response.body.cancel();
    }
  }
  console.log(`${origin}: complete app shell assets OK`);
}
