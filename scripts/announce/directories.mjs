import { fileURLToPath } from "node:url";

const API = "https://api.github.com";
const RAW = "https://raw.githubusercontent.com";
const WINGET = "manifests/d/d4vid87";
const HACS_REPO = "d4vid87/ha-stormdesk";
const PRODUCTS = [
  { id: "hookecho", name: "HookEcho", appImagePr: 6695 },
  { id: "stormdesk", name: "StormDesk", appImagePr: 6236 },
];
const VERSION = /^v?(\d+\.\d+\.\d+)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z.-]+)?$/;
const digits = /^\d+$/;

function compareVersions(a, b) {
  const [, aCore, aPre] = a.match(VERSION);
  const [, bCore, bPre] = b.match(VERSION);
  const left = aCore.split(".").map(Number);
  const right = bCore.split(".").map(Number);
  const coreOrder = (left[0] - right[0]) || (left[1] - right[1]) || (left[2] - right[2]);
  if (coreOrder || aPre === bPre) return coreOrder;
  if (!aPre || !bPre) return aPre ? -1 : 1;

  const aLabels = aPre.split(".");
  const bLabels = bPre.split(".");
  for (let i = 0; i < Math.min(aLabels.length, bLabels.length); i++) {
    const x = aLabels[i];
    const y = bLabels[i];
    if (x === y) continue;
    if (digits.test(x) && digits.test(y)) return Number(x) - Number(y);
    if (digits.test(x) !== digits.test(y)) return digits.test(x) ? -1 : 1;
    return x < y ? -1 : 1;
  }
  return aLabels.length - bLabels.length;
}

async function windowsReleaseVersion(request, id) {
  const release = await (await request(`${API}/repos/d4vid87/${id}/releases/latest`)).json();
  if (!release.assets?.some(({ name }) => /[-_]setup(?:[-_][\w.-]+)?\.exe$/i.test(name))) throw new Error("No Windows installer");
  let version = release.tag_name;
  // HookEcho's promoted builds use a commit tag. Its release workflow stamps installers from Cargo.toml.
  if (id === "hookecho" && /^build-[a-f0-9]{40}$/.test(version)) {
    const cargo = await (await request(`${RAW}/d4vid87/hookecho/${version}/Cargo.toml`)).text();
    version = cargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  }
  if (!VERSION.test(version)) throw new Error("Unrecognized release version");
  return version.replace(/^v/, "");
}

async function installerNotes(request, id, path, version) {
  if (!version) return [];
  const manifest = `${RAW}/microsoft/winget-pkgs/master/${path}/${version}/d4vid87.${id}.installer.yaml`;
  const response = await request(manifest).catch(() => null);
  if (!response) return [];
  const yaml = await response.text();
  const releasePrefix = `https://github.com/d4vid87/${id}/releases/download/`;
  const urls = [...yaml.matchAll(/^\s*InstallerUrl:\s*["']?([^\s"']+)/gm)].map(([, url]) => url);
  const projectAssets = urls.filter((url) => url.startsWith(releasePrefix) &&
    /^[\w.+-]+\/[\w.+-]+\.(?:exe|msi|zip|msix(?:bundle)?)$/i.test(url.slice(releasePrefix.length)));
  const checked = await Promise.all([...new Set(projectAssets)].slice(0, 8).map((url) =>
    request(url, { method: "HEAD", allowMissing: true }).catch(() => null)));
  const missing = checked.filter((result) => result?.status === 404).length;
  if (missing === 1) return ["1 project installer link returned 404"];
  return missing ? [`${missing} project installer links returned 404`] : [];
}

async function winget(request, id) {
  const path = `${WINGET}/${id}`;
  const url = `https://github.com/microsoft/winget-pkgs/tree/master/${path}`;
  const manifests = async () => {
    const response = await request(`${API}/repos/microsoft/winget-pkgs/contents/${path}`, { allowMissing: true });
    if (response.status === 404) return null;
    const entries = await response.json();
    const versions = entries.filter(({ name, type }) => type === "dir" && VERSION.test(name)).map(({ name }) => name);
    if (!versions.length) throw new Error("Unrecognized WinGet manifest versions");
    return versions.sort(compareVersions).at(-1);
  };
  const [installed, published] = await Promise.allSettled([manifests(), windowsReleaseVersion(request, id)]);
  const listedVersion = installed.value ?? null;
  const releaseVersion = published.value ?? null;
  let state = "unavailable";
  if (installed.status === "fulfilled" && listedVersion === null) state = "unlisted";
  if (listedVersion && releaseVersion) {
    const order = compareVersions(listedVersion, releaseVersion);
    state = order < 0 ? "lagging" : order > 0 ? "ahead" : "current";
  }
  const notes = await installerNotes(request, id, path, listedVersion).catch(() => []);
  return { state, listedVersion, releaseVersion, url, ...(notes.length && { notes }) };
}

async function appimagehub(request, { id, name, appImagePr }) {
  const catalog = `https://appimage.github.io/${name}/`;
  const url = `https://github.com/AppImage/appimage.github.io/pull/${appImagePr}`;
  try {
    const result = await request(catalog, { allowMissing: true });
    if (result.ok) {
      const html = await result.text();
      const notes = [];
      if (id === "stormdesk" && /<meta name="description" content="Tempest weather dashboard"/i.test(html)) {
        notes.push("Listed as Tempest-only");
      }
      const downloadLink = [...html.matchAll(/<a\b[^>]*\bhref="([^"]+)"[^>]*>([\s\S]*?)<\/a>/gi)]
        .find(([, , label]) => label.replace(/<[^>]+>/g, "").trim().toLowerCase() === "download")?.[1];
      const releaseRoot = `https://github.com/d4vid87/${id}/releases`;
      const valid = downloadLink === releaseRoot || downloadLink === `${releaseRoot}/latest` ||
        (downloadLink?.startsWith(`${releaseRoot}/download/`) &&
          /^[\w.-]+\/[\w.-]+\.AppImage$/i.test(downloadLink.slice(`${releaseRoot}/download/`.length)));
      if (!valid) {
        notes.push("Download link does not point to a project release");
      } else {
        const download = await request(downloadLink, { method: "HEAD", allowMissing: true }).catch(() => null);
        if (download?.status === 404) notes.push("Project download link returned 404");
      }
      return { state: "listed", url: catalog, ...(notes.length && { notes }) };
    }
    const pr = await (await request(`${API}/repos/AppImage/appimage.github.io/pulls/${appImagePr}`)).json();
    if (pr.state === "open" || pr.merged) return { state: "pending", url };
    if (pr.state === "closed") return { state: "closed", url };
  } catch {
    return { state: "unavailable", url };
  }
  return { state: "unavailable", url };
}

async function hacs(request) {
  const url = `https://github.com/${HACS_REPO}`;
  try {
    const integrations = await (await request(`${RAW}/hacs/default/master/integration`)).json();
    if (integrations.some((entry) => entry.toLowerCase() === HACS_REPO)) {
      return { state: "listed", url: "https://github.com/hacs/default/blob/master/integration" };
    }
    const query = `repo:hacs/default is:pr "${HACS_REPO}" in:title,body`;
    const search = await (await request(`${API}/search/issues?q=${encodeURIComponent(query)}&sort=created&order=desc&per_page=10`)).json();
    const pr = search.items.find(({ title }) => title.toLowerCase().includes(HACS_REPO)) ?? search.items[0];
    if (pr) return { state: pr.state === "open" || pr.pull_request?.merged_at ? "pending" : "closed", url: pr.html_url };
    if (!search.incomplete_results) return { state: "unlisted", url };
  } catch {
    return { state: "unavailable", url };
  }
  return { state: "unavailable", url };
}

export async function collectDirectories({ fetcher = fetch, token = process.env.GITHUB_TOKEN } = {}) {
  async function request(url, { method = "GET", allowMissing = false } = {}) {
    const headers = { "user-agent": "HookEcho directory monitor (https://github.com/d4vid87/hookecho)" };
    if (token && url.startsWith(`${API}/`)) headers.authorization = `Bearer ${token}`;
    const response = await fetcher(url, { method, headers, signal: AbortSignal.timeout(10_000) });
    if (!response.ok && !(allowMissing && response.status === 404)) throw new Error(`HTTP ${response.status}`);
    return response;
  }

  return Object.fromEntries(await Promise.all(PRODUCTS.map(async (product) => {
    const [windows, linux, integration] = await Promise.all([
      winget(request, product.id), appimagehub(request, product), product.id === "stormdesk" ? hacs(request) : undefined,
    ]);
    return [product.id, { winget: windows, appimagehub: linux, ...(integration && { hacs: integration }) }];
  })));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  console.log(JSON.stringify(await collectDirectories(), null, 2));
}
