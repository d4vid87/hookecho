import {readFile, stat, writeFile} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
import {gzipSync} from 'node:zlib';

const origin = 'https://shell.invalid';
const localPath = value => {
  const url = new URL(value, origin);
  if (url.origin !== origin) throw new Error(`Shell asset is not local: ${value}`);
  return url.pathname + url.search;
};

export function pageAssets(html) {
  const assets = [...html.matchAll(/["']((?:\.\/|\/)[^\s"'<>]+\.(?:js|wasm|ttf|mp3|png|jpg|webmanifest)(?:\?[^\s"'<>]*)?)["']/g)]
    .map(match => localPath(match[1])).filter(asset => asset !== '/sw.js');
  if (!assets.some(asset => /^\/dist\/hookecho-[a-f0-9]+\.js\?boot=2$/.test(asset)) ||
      !assets.some(asset => /^\/dist\/hookecho_bg-[a-f0-9]+\.wasm$/.test(asset))) {
    throw new Error('Missing content-hashed app bundle references');
  }
  return [...new Set(['/', ...assets, '/icon-512.png'])];
}

export function verifyDeployment(expected, served) {
  const deployed = new Set(pageAssets(served));
  for (const asset of pageAssets(expected)) {
    if (asset.startsWith('/dist/') && !deployed.has(asset)) {
      throw new Error(`Stale deployment, expected ${asset}`);
    }
  }
}

export function glueImports(glue) {
  return [...new Set([...glue.matchAll(/^import .*? from ["']\.\/(snippets\/[^"']+\.js)["']/gm)].map(([, snippet]) => {
    if (!/inline\d+-[a-f0-9]{8}\.js$/.test(snippet)) throw new Error(`Snippet lacks a content-hashed URL: ${snippet}`);
    return localPath(`/dist/${snippet}`);
  }))];
}

// The build and deployed-asset checker follow the same module graph.
export async function shellAssets(html, read, {includeScreenshots = false} = {}) {
  const assets = pageAssets(html);
  const glue = assets.find(asset => /^\/dist\/hookecho-[a-f0-9]+\.js\?boot=2$/.test(asset));
  // Keep the iframe modules paired with the installed shell across deploys.
  // A previous worker may still be serving the older viewer after a release.
  const seen = new Set(assets);
  for (const asset of seen) {
    if (asset.startsWith('/dist/radar-') && asset.endsWith('.js')) {
      // Keep the picker usable offline. Full-size screenshots load only on request.
      const refs = /radar-(?:chunk-[A-Z0-9]{8}\.js|preview-[a-z]+(?:-thumb)?-[A-Z0-9]{8}\.webp)/g;
      for (const [name] of (await read(asset)).matchAll(refs)) {
        if (name.endsWith('.webp') && !name.includes('-thumb-') && !includeScreenshots) continue;
        seen.add('/dist/' + name);
      }
      continue;
    }
    if (!asset.startsWith('/dist/volume-') || !asset.endsWith('.js')) continue;
    for (const [name] of (await read(asset)).matchAll(/volume-[a-z]+-[a-f0-9]{8}\.(?:js|woff2)/g)) {
      seen.add('/dist/' + name);
    }
  }
  return [...new Set([...seen, ...glueImports(await read(glue))])];
}

export async function buildShell(root) {
  const read = asset => readFile(path.join(root, asset === '/' ? 'index.html' : new URL(asset, origin).pathname));
  const html = await readFile(path.join(root, 'index.html'), 'utf8');
  const assets = await shellAssets(html, async asset => (await read(asset)).toString());
  const source = await readFile(path.join(root, 'sw.src.js'), 'utf8');
  const version = createHash('sha256').update(source);
  for (const asset of assets) version.update(asset).update(await read(asset));
  const worker = source.replace('__SHELL__', JSON.stringify(assets))
    .replace('__PAGE_ASSETS__', JSON.stringify(pageAssets(html)))
    .replace('__VERSION__', JSON.stringify(version.digest('hex').slice(0, 16)));
  await writeFile(path.join(root, 'sw.js'), worker);
  return assets;
}

// Measure exactly the offline manifest, including lazy assets. Compress each
// resource separately, as a server would, and ignore unrelated files in dist.
export async function shellSize(root) {
  const worker = await readFile(path.join(root, 'sw.js'), 'utf8');
  const manifest = worker.match(/^const SHELL = (\[.*?\]);/m);
  if (!manifest) throw new Error('Missing offline manifest in sw.js. Build the web app first.');
  const assets = JSON.parse(manifest[1]);
  const total = {files: 0, raw: 0, gzip: 0, brotliWithGzipFallback: 0};
  const scripts = {...total};
  for (const asset of assets) {
    const file = asset === '/' ? 'index.html' : new URL(localPath(asset), origin).pathname;
    const body = await readFile(path.join(root, file));
    const compressed = gzipSync(body, {level: 9}).length;
    // Count one HTTP representation per URL. Use actual build artifacts for
    // negotiated assets and the same gzip estimate for everything else.
    let negotiated = compressed;
    if (/\.(wasm|ttf)$/.test(file)) {
      try {
        negotiated = (await stat(path.join(root, file + '.br'))).size;
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
    }
    for (const group of file.endsWith('.js') ? [total, scripts] : [total]) {
      group.files++;
      group.raw += body.length;
      group.gzip += compressed;
      group.brotliWithGzipFallback += negotiated;
    }
  }
  return {total, scripts};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv[2] === '--size') {
    console.log(JSON.stringify(await shellSize(process.argv[3] ?? 'web')));
  } else {
    const assets = await buildShell(process.argv[2] ?? 'web');
    console.log(`Offline shell: ${assets.length} assets verified`);
  }
}
