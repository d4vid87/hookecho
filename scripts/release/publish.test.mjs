import {test} from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {releaseCopy, supersededBuild, releasePlan, collectReleaseFiles, requiredFiles} from './publish.mjs';

test('main releases are stable with immutable tags; explicit prerelease tags stay prereleases', () => {
  const sha = 'a'.repeat(40);
  assert.deepEqual(releasePlan('refs/heads/main', sha), {tag: `build-${sha}`, title: 'HookEcho', prerelease: false});
  assert.equal(releasePlan('refs/tags/v1.2.3', sha).prerelease, false);
  assert.equal(releasePlan('refs/tags/v1.2.3-beta.1', sha).prerelease, true);
  assert.throws(() => releasePlan('refs/heads/other', sha));
  assert.throws(() => releasePlan('refs/heads/main', 'short'));
});
test('publishing refuses incomplete, empty, or duplicate platform packages', async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'hookecho-release-'));
  try {
    await assert.rejects(collectReleaseFiles(root), /Missing/);
    for (const name of requiredFiles) await fs.writeFile(path.join(root, name), 'package');
    assert.equal((await collectReleaseFiles(root)).size, requiredFiles.length);
    await fs.writeFile(path.join(root, requiredFiles[0]), '');
    await assert.rejects(collectReleaseFiles(root), /Empty/);
    await fs.writeFile(path.join(root, requiredFiles[0]), 'package');
    await fs.mkdir(path.join(root, 'duplicate'));
    await fs.writeFile(path.join(root, 'duplicate', requiredFiles[0]), 'package');
    await assert.rejects(collectReleaseFiles(root), /Duplicate/);
  } finally { await fs.rm(root, {recursive: true, force: true}); }
});

test('failed uploads remain drafts, retry finishes, and published packages are never overwritten', async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'hookecho-publish-'));
  try {
    const artifacts = path.join(root, 'artifacts');
    const bin = path.join(root, 'bin');
    await fs.mkdir(artifacts); await fs.mkdir(bin);
    for (const name of requiredFiles) await fs.writeFile(path.join(artifacts, name), 'package');
    await fs.writeFile(path.join(root, 'Cargo.toml'), '[workspace.package]\nversion = "0.13.0"\n');
    await fs.writeFile(path.join(root, 'CHANGELOG.md'), '## 0.13.0 - 2026-12-16\n\n- New tools\n\n## Older\nold content');
    const state = path.join(root, 'state.json');
    const log = path.join(root, 'commands.jsonl');
    await fs.writeFile(path.join(bin, 'gh.cjs'), `
const fs = require('node:fs');
const args = process.argv.slice(2);
fs.appendFileSync(process.env.FAKE_LOG, JSON.stringify(args) + '\\n');
const state = process.env.FAKE_STATE;
if (args[0] === 'api') {
  if (args[1].endsWith('/git/ref/heads/main')) { console.log(JSON.stringify({object:{sha:process.env.FAKE_MAIN_SHA || process.env.GITHUB_SHA}})); process.exit(0); }
  if (args[1].endsWith('/tags/latest')) { console.error('HTTP 404'); process.exit(1); }
  if (!fs.existsSync(state)) { console.error('HTTP 404'); process.exit(1); }
  console.log(fs.readFileSync(state, 'utf8'));
} else if (args[1] === 'create') {
  fs.writeFileSync(state, JSON.stringify({draft:true,target_commitish:process.env.GITHUB_SHA,body:fs.readFileSync(args[args.indexOf('--notes-file')+1], 'utf8')}));
} else if (args[1] === 'upload') {
  if (!JSON.parse(fs.readFileSync(state)).draft) throw new Error('published upload');
  if (process.env.FAKE_FAIL === '1') process.exit(1);
} else if (args[1] === 'edit') {
  const release = JSON.parse(fs.readFileSync(state)); release.draft = false;
  fs.writeFileSync(state, JSON.stringify(release));
} else throw new Error('unexpected command');
`);
    const env = {...process.env, GITHUB_REF: 'refs/heads/main', GITHUB_SHA: 'a'.repeat(40), GITHUB_REPOSITORY: 'owner/repo', FAKE_STATE: state, FAKE_LOG: log};
    const script = fileURLToPath(new URL('./publish.mjs', import.meta.url));
    // Intercept child_process before importing the release script, including on Windows.
    const runner = path.join(bin, 'run.mjs');
    await fs.writeFile(runner, `
      import cp from 'node:child_process';
      import {syncBuiltinESMExports} from 'node:module';
      import {pathToFileURL, fileURLToPath} from 'node:url';
      const exec = cp.execFileSync;
      cp.execFileSync = (cmd, args, opts) => {
        if (cmd !== 'gh') throw new Error('unexpected executable');
        return exec(process.execPath, [fileURLToPath(new URL('./gh.cjs', import.meta.url)), ...args], opts);
      };
      syncBuiltinESMExports();
      process.argv.splice(1, 1);
      await import(pathToFileURL(process.argv[1]));
    `);
    const run = extra => spawnSync(process.execPath, [runner, script, artifacts], {cwd: root, env: {...env, ...extra}, encoding: 'utf8'});
    const failed = run({FAKE_FAIL: '1'});
    assert.notEqual(failed.status, 0);
    assert.match(await fs.readFile(log, 'utf8'), /"release","upload"/, failed.stderr);
    assert.equal(JSON.parse(await fs.readFile(state)).draft, true);
    const retry = run({}); assert.equal(retry.status, 0, retry.stderr);
    assert.equal(JSON.parse(await fs.readFile(state)).draft, false);
    const before = await fs.readFile(log, 'utf8');
    const commands = before.trim().split('\n').map(line => JSON.parse(line));
    const published = commands.find(args => args.includes('--draft=false'));
    assert(published.includes('--prerelease=false'));
    assert(published.includes('--latest=true'));
    assert.equal(published[published.indexOf('--title') + 1], 'HookEcho 0.13.0 · aaaaaaaa');
    assert(!JSON.parse(await fs.readFile(state)).body.includes('preview'));
    assert.equal(run({}).status, 0);
    const added = (await fs.readFile(log, 'utf8')).slice(before.length);
    assert(!added.includes('upload'));
    assert.equal((await fs.readFile(path.join(root, 'dist/publish/SHA256SUMS'), 'utf8')).trim().split('\n').length, requiredFiles.length);
    await fs.rm(state);
    await fs.writeFile(log, '');
    const oldCommit = run({FAKE_MAIN_SHA: 'b'.repeat(40)});
    assert.equal(oldCommit.status, 0, oldCommit.stderr);
    const oldPublish = (await fs.readFile(log, 'utf8')).trim().split('\n').map(line => JSON.parse(line)).find(args => args.includes('--draft=false'));
    assert(oldPublish.includes('--prerelease=false'));
    assert(oldPublish.includes('--latest=false'));
  } finally { await fs.rm(root, {recursive: true, force: true}); }
});

test('rolling notes include only the first entry and tags select their own version', () => {
  const log = '## 0.13.0 - 2026-12-16\n- Forecast tools\n## 0.12.0 - 2026-11-11\n- Old notes';
  const manifest = '[workspace.package]\nversion = "0.13.0"\n';
  const sha = 'a'.repeat(40);
  const main = releaseCopy(releasePlan('refs/heads/main', sha), manifest, log);
  assert.match(main.notes, /Forecast tools/);
  assert.doesNotMatch(main.notes, /Old notes/);
  assert.match(releaseCopy(releasePlan('refs/tags/v0.12.0', sha), manifest, log).notes, /Old notes/);
  assert.throws(() => releaseCopy(releasePlan('refs/tags/v0.9.0', sha), manifest, log));
});
test('only a fully uploaded latest replacement deprecates the previous build and retains its notes', () => {
  const previous = {tag_name: 'build-' + 'a'.repeat(40), body: 'Original commit'};
  const tag = 'build-' + 'b'.repeat(40);
  const assets = [...requiredFiles, 'SHA256SUMS'].map(name => ({name, state: 'uploaded', size: 100}));
  const current = {tag_name: tag, assets};
  const patch = supersededBuild(previous, current, tag, 'owner/repo');
  assert.match(patch.body, /owner\/repo\/releases\/latest/);
  assert.match(patch.body, /Original commit/);
  for (const bad of [{draft:true}, {prerelease:true}, {tag_name:'unrelated'}, {assets:assets.slice(1)}])
    assert.equal(supersededBuild(previous, {...current, ...bad}, tag, 'owner/repo'), null);
  assert.equal(supersededBuild(current, current, tag, 'owner/repo'), null);
});
