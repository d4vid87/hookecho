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

test('the four README buttons target the matching package on GitHub Latest', async () => {
  const readme = await fs.readFile(new URL('../../README.md', import.meta.url), 'utf8');
  for (const [platform, file] of Object.entries({
    windows: 'HookEcho-setup-x86_64.exe', linux: 'HookEcho-x86_64.AppImage',
    android: 'HookEcho-arm64-v8a.apk', macos: 'HookEcho-macos.zip',
  })) {
    assert(requiredFiles.includes(file));
    assert(readme.includes(`href="https://github.com/d4vid87/hookecho/releases/latest/download/${file}"><img src="docs/tour/download-${platform}.svg"`), platform);
  }
});

test('publication, retries and Latest when main advances during packaging', async t => {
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
const latest = state + '.latest';
const sha = process.env.GITHUB_SHA;
if (args[0] === 'api') {
  if (args[1] === '--method' && args[2] === 'PATCH') process.exit(0);
  if (args[1].includes('/compare/')) {
    const range = args[1].split('/compare/')[1].split('?')[0];
    if (range === sha + '...main') console.log(process.env.FAKE_MAIN_STATUS || 'identical');
    else if (range === JSON.parse(fs.readFileSync(latest)).tag_name + '...' + sha) console.log(process.env.FAKE_PREVIOUS_STATUS || 'ahead');
    else throw new Error('unexpected range ' + range);
    process.exit(0);
  }
  const file = args[1].endsWith('/releases/latest') ? latest : state;
  if (args[1].endsWith('/tags/latest') || !fs.existsSync(file)) { console.error('HTTP 404'); process.exit(1); }
  console.log(fs.readFileSync(file, 'utf8'));
} else if (args[1] === 'create') {
  fs.writeFileSync(state, JSON.stringify({tag_name:args[2],draft:true,target_commitish:sha,body:fs.readFileSync(args[args.indexOf('--notes-file')+1], 'utf8')}));
} else if (args[1] === 'upload') {
  const release = JSON.parse(fs.readFileSync(state));
  if (!release.draft) throw new Error('published upload');
  if (process.env.FAKE_FAIL === '1') process.exit(1);
  release.assets = args.slice(args.indexOf('--clobber') + 1).map(file => ({
    name:require('node:path').basename(file), state:'uploaded', size:fs.statSync(file).size,
  }));
  if (process.env.FAKE_PARTIAL) release.assets.pop();
  fs.writeFileSync(state, JSON.stringify(release));
} else if (args[1] === 'view') {
  console.log(fs.readFileSync(state, 'utf8'));
} else if (args[1] === 'edit') {
  const release = JSON.parse(fs.readFileSync(state));
  if (args.includes('--draft=false')) release.draft = false;
  release.prerelease = args.includes('--prerelease=true');
  fs.writeFileSync(state, JSON.stringify(release));
  if (args.includes('--latest=true') && !process.env.FAKE_IGNORE_LATEST) fs.copyFileSync(state, latest);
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
    assert.notEqual(run({FAKE_PARTIAL: '1'}).status, 0);
    assert.equal(JSON.parse(await fs.readFile(state)).draft, true);
    const retry = run({}); assert.equal(retry.status, 0, retry.stderr);
    const publishedBuild = JSON.parse(await fs.readFile(state));
    assert.equal(publishedBuild.draft, false);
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
    assert(!added.includes('"edit"'));
    const latest = state + '.latest';
    const previous = {id: 77, tag_name: 'build-' + 'b'.repeat(40)};
    const reset = async () => {
      await fs.writeFile(latest, JSON.stringify(previous));
      await fs.writeFile(log, '');
    };
    await t.test('a newer commit without packages does not block promotion', async () => {
      await reset();
      await fs.rm(state);
      const result = run({FAKE_MAIN_STATUS: 'ahead'});
      assert.equal(result.status, 0, result.stderr);
      assert.equal(JSON.parse(await fs.readFile(latest)).tag_name, 'build-' + env.GITHUB_SHA);
      assert.match(await fs.readFile(log, 'utf8'), /"PATCH","repos\/owner\/repo\/releases\/77"/);
    });
    await t.test('a missed promotion fails loudly and retry repairs it without uploading again', async () => {
      await reset();
      assert.notEqual(run({FAKE_IGNORE_LATEST: '1'}).status, 0);
      assert.doesNotMatch(await fs.readFile(log, 'utf8'), /PATCH/);
      const result = run({FAKE_MAIN_STATUS: 'ahead'});
      assert.equal(result.status, 0, result.stderr);
      assert.equal(JSON.parse(await fs.readFile(latest)).tag_name, 'build-' + env.GITHUB_SHA);
      assert.doesNotMatch(await fs.readFile(log, 'utf8'), /"upload"|"create"/);
    });
    for (const [main, prior] of [['ahead', 'behind'], ['ahead', 'identical'], ['diverged', 'ahead'], ['ahead', 'diverged']]) {
      await t.test(`no rollback or divergent promotion (main ${main}, candidate ${prior})`, async () => {
        await reset();
        await fs.rm(state);
        for (let attempt = 0; attempt < 2; attempt++) {
          const result = run({FAKE_MAIN_STATUS: main, FAKE_PREVIOUS_STATUS: prior});
          assert.equal(result.status, 0, result.stderr);
          assert.deepEqual(JSON.parse(await fs.readFile(latest)), previous);
        }
        const commands = await fs.readFile(log, 'utf8');
        assert.match(commands, /--latest=false/);
        assert.doesNotMatch(commands, /PATCH|--latest=true/);
      });
    }
    for (const [tag, status, promote] of [
      ['v0.13.0', 'identical', true], ['v0.13.0', 'behind', false], ['v0.13.0-beta.1', 'ahead', false],
    ]) {
      await t.test(`version tag ${tag} (${status}) promotes: ${promote}`, async () => {
        await reset();
        await fs.rm(state);
        await fs.writeFile(path.join(root, 'CHANGELOG.md'), `## ${tag.slice(1)} - release notes\n- New tools`);
        const result = run({GITHUB_REF: 'refs/tags/' + tag, FAKE_PREVIOUS_STATUS: status});
        assert.equal(result.status, 0, result.stderr);
        assert.equal(JSON.parse(await fs.readFile(state)).prerelease, tag.includes('-'));
        assert.equal(JSON.parse(await fs.readFile(latest)).tag_name, promote ? tag : previous.tag_name);
      });
    }
    await t.test('never promote a deprecated, prerelease or incomplete published build', async () => {
      await reset();
      for (const changes of [{name:'Deprecated · HookEcho'}, {prerelease:true}, {assets:[]}]) {
        await fs.writeFile(state, JSON.stringify({...publishedBuild, ...changes}));
        const result = run({});
        assert.equal(result.status === 0, !changes.assets, result.stderr);
      }
      assert.doesNotMatch(await fs.readFile(log, 'utf8'), /"edit"|PATCH|upload/);
    });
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
