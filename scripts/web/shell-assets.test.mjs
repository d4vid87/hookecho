import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, mkdir, writeFile, readFile, rm} from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {pageAssets, shellAssets, buildShell, shellSize, verifyDeployment} from './shell-assets.mjs';

test('deployment must serve this UI even when the Rust wasm is unchanged', () => {
  const current = html + '<script>import("./dist/radar-ui-12345678.js")</script>';
  verifyDeployment(current, '<!-- CDN -->' + current);
  assert.throws(() => verifyDeployment(current, current.replace('ui-12345678', 'ui-87654321')), /Stale deployment/);
  assert.throws(() => verifyDeployment(current, html), /radar-ui/);
});

const html = `<link href="./dist/hookecho-12345678.js?boot=2">
<link href="./dist/hookecho_bg-abcdef01.wasm">
<script src="./dist/video-player-11111111.js"></script>
<script>import('./dist/decode-bridge-22222222.js'); new Worker(new URL('./dist/decode-worker-33333333.js?v=radar-fields', import.meta.url));
navigator.serviceWorker.register('/sw.js'); globalThis.__fontUrls={face:'/dist/font-Face-44444444.ttf'};
globalThis.__stormChimeUrl="/dist/severe-warning-chime-55555555.mp3";</script>`;
const glue = `import { offlineRead } from './snippets/hookecho/inline0-1234abcd.js';
import * as import1 from "./snippets/hookecho/inline1-abcd5678.js"
import { other } from './snippets/hookecho/inline0-1234abcd.js';`;

test('the CDN cannot turn a static engine preload into an unconditional Link header', async () => {
  const source = await readFile(new URL('../../web/index.src.html', import.meta.url), 'utf8');
  // Cloudflare extracts link tags even inside inert templates, before device detection.
  for (const [tag] of source.matchAll(/<link\b[^>]*>/gi)) {
    if (/\brel=["']?(?:module)?preload\b/i.test(tag)) assert.doesNotMatch(tag, /dist\/hookecho[_\-.]/i);
  }
});

test('the shell includes actual module imports, helper versions, fonts and the deep chime exactly once', async () => {
  const assets = await shellAssets(html, async () => glue);
  for (const asset of ['/dist/snippets/hookecho/inline0-1234abcd.js', '/dist/snippets/hookecho/inline1-abcd5678.js',
    '/dist/decode-worker-33333333.js?v=radar-fields', '/dist/decode-bridge-22222222.js', '/dist/font-Face-44444444.ttf',
    '/dist/severe-warning-chime-55555555.mp3']) {
    assert.equal(assets.filter(value => value === asset).length, 1, asset);
  }
  assert(!assets.includes('/sw.js'));
  await assert.rejects(shellAssets(html, async () => "import { read } from './snippets/hookecho/inline0.js';"), /content-hashed/);
  assert.throws(() => pageAssets('<html>error page</html>'), /bundle references/);
});

test('generation fails for a missing dependency and versions HTML/helper-only changes', async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), 'hookecho-shell-'));
  try {
    const assets = await shellAssets(html, async () => glue);
    for (const asset of assets) {
      const file = path.join(root, asset === '/' ? 'index.html' : asset.split('?')[0]);
      await mkdir(path.dirname(file), {recursive: true});
      await writeFile(file, asset === '/' ? html : asset.includes('hookecho-12345678.js') ? glue : 'asset');
    }
    await writeFile(path.join(root, 'sw.src.js'), 'const SHELL = __SHELL__; const CACHE = __VERSION__;');
    const manifest = await buildShell(root);
    const {total, scripts} = await shellSize(root);
    assert.equal(total.files, manifest.length);
    assert.equal(scripts.files, manifest.filter(asset => asset.includes('.js')).length);
    assert.equal(scripts.raw, glue.length + (scripts.files - 1) * 'asset'.length);
    assert.ok(scripts.gzip > 0 && scripts.gzip < total.gzip);
    assert.equal(total.brotliWithGzipFallback, total.gzip);
    const first = await readFile(path.join(root, 'sw.js'), 'utf8');
    await writeFile(path.join(root, 'dist/hookecho_bg-abcdef01.wasm.br'), 'br');
    assert((await shellSize(root)).total.brotliWithGzipFallback < total.gzip);
    assert.deepEqual(await buildShell(root), manifest);
    assert.equal(await readFile(path.join(root, 'sw.js'), 'utf8'), first);
    await writeFile(path.join(root, 'index.html'), html + '<!-- copy change -->');
    await buildShell(root);
    const second = await readFile(path.join(root, 'sw.js'), 'utf8');
    assert.notEqual(first, second);
    await writeFile(path.join(root, 'dist/video-player-11111111.js'), 'changed helper');
    await buildShell(root);
    assert.notEqual(second, await readFile(path.join(root, 'sw.js'), 'utf8'));
    await rm(path.join(root, 'dist/snippets/hookecho/inline1-abcd5678.js'));
    await assert.rejects(buildShell(root), /ENOENT/);
  } finally { await rm(root, {recursive: true, force: true}); }
});

test('cached storm viewer includes the FlexLayout workspace, nested modules and display font once', async () => {
  const files = {
    '/dist/volume-host-11111111.js': '/dist/volume-app-22222222.js /dist/volume-inter-33333333.woff2',
    '/dist/volume-app-22222222.js': "import './volume-flex-66666666.js'; ./volume-live-44444444.js ./volume-data-55555555.js",
    '/dist/volume-inter-33333333.woff2': '',
    '/dist/volume-flex-66666666.js': '',
    '/dist/volume-live-44444444.js': "import './volume-data-55555555.js'",
    '/dist/volume-data-55555555.js': '',
  };
  const assets = await shellAssets(html + '<script>import("./dist/volume-host-11111111.js")</script>',
    async path => files[path] ?? glue);
  assert.deepEqual(assets.filter(path => path.startsWith('/dist/volume-')), Object.keys(files));
});

test('the offline shell follows shared React and lazy dock imports once', async () => {
  const files = {
    '/dist/radar-ui-1234abcd.js': 'import "./radar-chunk-A123B456.js"; import("./radar-chunk-Z9Y8X7W6.js")',
    '/dist/radar-chunk-A123B456.js': 'export const react = {}',
    '/dist/radar-chunk-Z9Y8X7W6.js': 'import "./radar-chunk-A123B456.js"; const shots = ["./radar-preview-focus-thumb-D123B456.webp", "./radar-preview-focus-D765A432.webp"]',
    '/dist/radar-preview-focus-thumb-D123B456.webp': '',
  };
  const assets = await shellAssets(html + '<script>import("./dist/radar-ui-1234abcd.js")</script>',
    async path => files[path] ?? glue);
  assert.deepEqual(assets.filter(path => path.startsWith('/dist/radar-')), Object.keys(files));
  const deployed = await shellAssets(html + '<script>import("./dist/radar-ui-1234abcd.js")</script>',
    async path => files[path] ?? glue, {includeScreenshots: true});
  assert.deepEqual(deployed.filter(path => !assets.includes(path)), ['/dist/radar-preview-focus-D765A432.webp']);
});
