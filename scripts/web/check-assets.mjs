import {createHash} from 'node:crypto';
import {readFile} from 'node:fs/promises';
import {shellAssets, verifyDeployment} from './shell-assets.mjs';

// Check production aliases too: a healthy deployment URL can hide a poisoned CDN response.
for (const origin of process.argv.slice(2)) {
  const page = await fetch(origin);
  if (!page.ok) throw new Error(`${origin}: HTTP ${page.status}`);
  const html = await page.text();
  if (process.env.HOOKECHO_EXPECT_INDEX) {
    verifyDeployment(await readFile(process.env.HOOKECHO_EXPECT_INDEX, 'utf8'), html);
  }
  const paths = await shellAssets(html, async path => {
    const response = await fetch(new URL(path, origin));
    if (!response.ok || !response.headers.get('content-type')?.includes('javascript')) {
      throw new Error(`${origin} ${path}: ${response.status} ${response.headers.get('content-type')}`);
    }
    return response.text();
  }, {includeScreenshots: true});
  // Optional assets must be served by Pages without entering the offline shell.
  if (paths.some(path => path.includes('/voice/tinyasr-'))) throw new Error('Voice must be opt-in');
  for (const file of [
    'worker.js', 'capture.js', 'decoder.js', 'decoder_bg.wasm', 'licenses.txt',
    'en-ru-uk.tzf.gz.part-00', 'en-ru-uk.tzf.gz.part-01', 'silero_vad.onnx.gz.part-00',
  ]) paths.push('/voice/tinyasr-0b8ad96c-v1/' + file);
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
