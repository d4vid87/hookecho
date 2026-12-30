import fs from 'node:fs/promises';
import path from 'node:path';
import {createHash} from 'node:crypto';
import {execFileSync} from 'node:child_process';
import {pathToFileURL} from 'node:url';
import {setTimeout as delay} from 'node:timers/promises';

export const requiredFiles = [
  'HookEcho-x86_64.AppImage', 'HookEcho-amd64.deb', 'hookecho-windows-x86_64.zip',
  'HookEcho-x86_64.msi', 'HookEcho-setup-x86_64.exe', 'HookEcho-macos.zip',
  'HookEcho-arm64-v8a.apk', 'HookEcho-arm64-v8a.aab',
];

export function releasePlan(ref, sha) {
  if (!/^[a-f0-9]{40}$/.test(sha ?? '')) throw new Error('Full commit SHA required');
  if (ref === 'refs/heads/main') return {tag: `build-${sha}`, title: 'HookEcho', prerelease: false};
  if (!/^refs\/tags\/v\d+\.\d+\.\d+(?:-[\w.-]+)?$/.test(ref ?? '')) throw new Error('Only main and version tags can publish');
  const tag = ref.slice('refs/tags/'.length);
  return {tag, title: tag, prerelease: tag.includes('-')};
}

export async function collectReleaseFiles(root) {
  const found = new Map();
  async function visit(dir) {
    for (const entry of await fs.readdir(dir, {withFileTypes: true})) {
      const file = path.join(dir, entry.name);
      if (entry.isDirectory()) await visit(file);
      else if (entry.isFile() && requiredFiles.includes(entry.name)) {
        if (found.has(entry.name)) throw new Error(`Duplicate release asset: ${entry.name}`);
        if ((await fs.stat(file)).size === 0) throw new Error(`Empty release asset: ${entry.name}`);
        found.set(entry.name, file);
      }
    }
  }
  await visit(root);
  for (const name of requiredFiles) if (!found.has(name)) throw new Error(`Missing release asset: ${name}`);
  return found;
}

export function releaseCopy(plan, manifest, changelog) {
  const main = plan.tag.startsWith('build-');
  const version = main
    ? manifest.split(/^\[workspace\.package\]\s*$/m)[1]?.split(/^\[/m)[0].match(/^version\s*=\s*"(\d+\.\d+\.\d+)"/m)?.[1]
    : plan.tag.slice(1);
  if (!version) throw new Error('Missing stable workspace version');
  const sections = changelog.split(/^## /m).slice(1);
  const section = main ? sections[0] : sections.find(text => text.startsWith(version + ' '));
  const notes = section?.split('\n').slice(1).join('\n').trim();
  if (!notes) throw new Error(`Missing release notes for ${version}`);
  const title = `HookEcho ${version}` + (main ? ` · ${plan.tag.slice(6, 14)}` : '');
  const links = '[Open radar](https://app.hookecho.io/) · [Installation and checksums](https://hookecho.io/docs/install/) · [Field guide](https://hookecho.io/docs/getting-started/)';
  return {title, notes: `${links}\n\n${notes}\n\nmacOS is experimental. Use the APK to install on Android.`};
}

function hasAllAssets(release) {
  return [...requiredFiles, 'SHA256SUMS'].every(name =>
    release.assets?.some(file => file.name === name && file.state === 'uploaded' && file.size > 0));
}

// Only retire a previous immutable build after its complete replacement is public.
export function supersededBuild(previous, current, tag, repo) {
  if (!previous || previous.draft || previous.prerelease || !/^build-[a-f0-9]{40}$/.test(previous.tag_name)
    || previous.tag_name === tag || previous.name?.startsWith('Deprecated ·') || current?.tag_name !== tag
    || current.draft || current.prerelease || !hasAllAssets(current)) return null;
  return {
    name: `Deprecated · HookEcho ${previous.tag_name.slice(6, 14)}`,
    body: `> [!WARNING]\n> This build is deprecated and kept for rollback. [Get the latest HookEcho release](https://github.com/${repo}/releases/latest).\n\n${previous.body ?? ''}`,
    make_latest: 'false',
  };
}

// A push can advance main while packages are being built. Only a newer
// published release should stop an eligible main build from becoming Latest.
function shouldPromote(plan, sha, previous, compare) {
  if (plan.prerelease || previous?.tag_name === plan.tag) return false;
  const rolling = plan.tag.startsWith('build-');
  if (rolling && !['ahead', 'identical'].includes(compare(sha, 'main'))) return false;
  if (!previous) return true;
  const change = compare(previous.tag_name, sha);
  // A stable version tag can supersede the rolling build of the same commit.
  return change === 'ahead' || (!rolling && change === 'identical' && previous.tag_name.startsWith('build-'));
}

async function publish() {
  const {GITHUB_REF: ref, GITHUB_SHA: sha, GITHUB_REPOSITORY: repo} = process.env;
  const plan = releasePlan(ref, sha);
  if (!repo) throw new Error('Repository required');
  const gh = args => execFileSync('gh', args, {encoding: 'utf8'});
  const getRelease = endpoint => {
    try { return JSON.parse(gh(['api', `repos/${repo}/releases/${endpoint}`])); }
    catch (error) { if (!String(error.stderr).includes('404')) throw error; }
  };
  const existing = getRelease(`tags/${encodeURIComponent(plan.tag)}`);
  const marker = `Commit: \`${sha}\``;
  if (existing && (existing.target_commitish !== sha || !existing.body?.includes(marker))) {
    throw new Error('This release belongs to a different build; refusing to overwrite it');
  }
  const published = existing && !existing.draft;
  if (published && (plan.prerelease || existing.prerelease || existing.name?.startsWith('Deprecated ·') || ref !== 'refs/heads/main')) {
    console.log(`Keeping existing release: ${existing.html_url}`);
    return;
  }
  const title = published ? existing.name : await uploadDraft(plan, sha, repo, existing, marker, gh);
  const candidate = published ? existing : JSON.parse(gh(['release', 'view', plan.tag, '--repo', repo, '--json', 'assets']));
  if (!hasAllAssets(candidate)) throw new Error(`Incomplete release assets for ${plan.tag}`);

  const previous = plan.prerelease ? null : getRelease('latest');
  const compare = (base, head) => {
    const range = `${encodeURIComponent(base)}...${head}`;
    const status = gh(['api', `repos/${repo}/compare/${range}?per_page=1`, '--jq', '.status']).trim();
    if (!['ahead', 'identical', 'behind', 'diverged'].includes(status)) throw new Error(`Could not compare ${range}`);
    return status;
  };
  const promote = shouldPromote(plan, sha, previous, compare);
  const edit = ['release', 'edit', plan.tag, '--repo', repo];
  if (!published) {
    gh([...edit, '--title', title, '--draft=false', `--prerelease=${plan.prerelease}`, `--latest=${promote}`]);
  } else if (promote) {
    gh([...edit, '--latest=true']);
  }
  if (promote) {
    let current = getRelease('latest');
    for (let attempt = 1; attempt <= 3 && current?.tag_name !== plan.tag; attempt++) {
      await delay(500 * attempt);
      current = getRelease('latest');
    }
    if (current?.tag_name !== plan.tag || current.draft || current.prerelease || !hasAllAssets(current)) {
      throw new Error(`GitHub Latest did not resolve to the complete release ${plan.tag}`);
    }
    const patch = supersededBuild(previous, current, plan.tag, repo);
    if (patch) execFileSync('gh', ['api', '--method', 'PATCH', `repos/${repo}/releases/${previous.id}`, '--input', '-'],
      {input: JSON.stringify(patch)});
  }
  // Retire the old mutable channel without removing its last downloadable packages.
  const legacy = getRelease('tags/latest');
  if (legacy && !legacy.draft && !legacy.prerelease) {
    gh(['release', 'edit', 'latest', '--repo', repo, '--prerelease', '--latest=false', '--title', 'Legacy preview (before immutable builds)']);
  }
  console.log(`Release ${plan.tag}: ${promote ? 'promoted to Latest' : 'Latest unchanged'}`);
}

async function uploadDraft(plan, sha, repo, existing, marker, gh) {
  const assets = await collectReleaseFiles(process.argv[2] ?? 'dist/artifacts');
  const stage = 'dist/publish';
  await fs.mkdir(stage, {recursive: true});
  const checksums = [];
  for (const [name, file] of assets) {
    const bytes = await fs.readFile(file);
    checksums.push(`${createHash('sha256').update(bytes).digest('hex')}  ${name}`);
    await fs.copyFile(file, path.join(stage, name));
  }
  await fs.writeFile(path.join(stage, 'SHA256SUMS'), checksums.sort().join('\n') + '\n');
  const {title, notes} = releaseCopy(plan, await fs.readFile('Cargo.toml', 'utf8'), await fs.readFile('CHANGELOG.md', 'utf8'));
  const image = `ghcr.io/${repo.toLowerCase()}:sha-${sha}`;
  await fs.writeFile(path.join(stage, 'notes.md'), `${notes}\n\n${marker}\n\nContainer: \`${image}\`\n`);
  if (!existing) gh(['release', 'create', plan.tag, '--repo', repo, '--target', sha, '--draft', '--title', title, '--notes-file', path.join(stage, 'notes.md')]);
  gh(['release', 'upload', plan.tag, '--repo', repo, '--clobber', ...requiredFiles.map(name => path.join(stage, name)), path.join(stage, 'SHA256SUMS')]);
  return title;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await publish();
