import assert from "node:assert/strict";
import test from "node:test";
import { collectDirectories } from "./directories.mjs";

const API = "https://api.github.com";
const raw = "https://raw.githubusercontent.com";
const hookTag = `build-${"a".repeat(40)}`;
const winGetPath = "/repos/microsoft/winget-pkgs/contents/manifests/d/d4vid87";
const stormDeskCatalog = "https://appimage.github.io/StormDesk/";
const stormDeskReleases = "https://github.com/d4vid87/stormdesk/releases";
const listing = (description, download) => `<meta name="description" content="${description}" /><a href="${download}" class="button green"><span class="octicon"></span> Download</a>`;

function fixture(overrides = {}, requests = []) {
  const responses = {
    [`${API}${winGetPath}/hookecho`]: [{ name: "0.12.0", type: "dir" }, { name: "0.12.0-beta.2", type: "dir" }],
    [`${API}${winGetPath}/stormdesk`]: [{ name: "4.9.0", type: "dir" }, { name: "4.10.0", type: "dir" }],
    [`${API}/repos/d4vid87/hookecho/releases/latest`]: { tag_name: hookTag, assets: [{ name: "HookEcho-setup-x86_64.exe" }] },
    [`${API}/repos/d4vid87/stormdesk/releases/latest`]: { tag_name: "v4.13.3", assets: [{ name: "StormDesk_4.13.3_x64-setup.exe" }] },
    [`${raw}/d4vid87/hookecho/${hookTag}/Cargo.toml`]: '[workspace.package]\nversion = "0.12.0"',
    "https://appimage.github.io/HookEcho/": 404,
    [stormDeskCatalog]: listing("Local weather dashboard", stormDeskReleases),
    [stormDeskReleases]: 200,
    [`${API}/repos/AppImage/appimage.github.io/pulls/6695`]: { state: "open", merged: false },
    [`${raw}/hacs/default/master/integration`]: ["example/integration"],
    hacsSearch: { items: [{ state: "open", title: "Adds new integration [d4vid87/ha-stormdesk]", html_url: "https://github.com/hacs/default/pull/42" }] },
    ...overrides,
  };
  return collectDirectories({ token: "test-token", fetcher: async (url, { headers, signal }) => {
    requests.push(url);
    assert.ok(signal instanceof AbortSignal);
    assert.equal(headers.authorization, url.startsWith(`${API}/`) ? "Bearer test-token" : undefined);
    const entry = url.startsWith(`${API}/search/issues?`) ? responses.hacsSearch : responses[url];
    if (typeof entry === "number") return new Response(null, { status: entry });
    if (typeof entry === "string") return new Response(entry);
    return Response.json(entry ?? null);
  } });
}

test("compares WinGet with the published Windows packages, including HookEcho build tags", async () => {
  const report = await fixture();
  assert.deepEqual(report.hookecho.winget, {
    state: "current", listedVersion: "0.12.0", releaseVersion: "0.12.0",
    url: "https://github.com/microsoft/winget-pkgs/tree/master/manifests/d/d4vid87/hookecho",
  });
  assert.deepEqual(report.stormdesk.winget, {
    state: "lagging", listedVersion: "4.10.0", releaseVersion: "4.13.3",
    url: "https://github.com/microsoft/winget-pkgs/tree/master/manifests/d/d4vid87/stormdesk",
  });
});

test("distinguishes live AppImageHub entries from submissions and checks HACS independently", async () => {
  const report = await fixture();
  assert.deepEqual(report.hookecho.appimagehub, {
    state: "pending", url: "https://github.com/AppImage/appimage.github.io/pull/6695",
  });
  assert.deepEqual(report.stormdesk.appimagehub, {
    state: "listed", url: "https://appimage.github.io/StormDesk/",
  });
  assert.deepEqual(report.stormdesk.hacs, {
    state: "pending", url: "https://github.com/hacs/default/pull/42",
  });
});

test("reports source failures independently and trusts the live HACS catalog", async () => {
  const report = await fixture({
    [`${API}${winGetPath}/hookecho`]: 503,
    "https://appimage.github.io/HookEcho/": 502,
    [`${raw}/hacs/default/master/integration`]: ["d4vid87/ha-stormdesk"],
  });
  assert.equal(report.hookecho.winget.state, "unavailable");
  assert.equal(report.hookecho.appimagehub.state, "unavailable");
  assert.equal(report.stormdesk.winget.state, "lagging");
  assert.equal(report.stormdesk.hacs.state, "listed");
});


test("flags the outdated StormDesk listing description and a broken release link", async () => {
  const report = await fixture({
    [stormDeskCatalog]: listing("Tempest weather dashboard", stormDeskReleases),
    [stormDeskReleases]: 404,
  });
  assert.deepEqual(report.stormdesk.appimagehub, {
    state: "listed", url: stormDeskCatalog,
    notes: ["Listed as Tempest-only", "Project download link returned 404"],
  });
});

test("ignores transient release errors and never visits links outside the project", async () => {
  const transient = await fixture({ [stormDeskReleases]: 503 });
  assert.deepEqual(transient.stormdesk.appimagehub, { state: "listed", url: stormDeskCatalog });
  const requests = [];
  const externalLink = "https://example.com/install";
  const unrelated = await fixture({ [stormDeskCatalog]: listing("Local weather dashboard", externalLink) }, requests);
  assert.ok(!requests.includes(externalLink));
  assert.deepEqual(unrelated.stormdesk.appimagehub.notes, ["Download link does not point to a project release"]);
});

test("checks only project release assets from the latest WinGet installer manifest", async () => {
  const installer = `${stormDeskReleases}/download/v4.10.0/StormDesk_4.10.0_x64-setup.exe`;
  const unrelated = "https://example.com/stormdesk.exe";
  const manifest = `${raw}/microsoft/winget-pkgs/master/manifests/d/d4vid87/stormdesk/4.10.0/d4vid87.stormdesk.installer.yaml`;
  const requests = [];
  const report = await fixture({
    [manifest]: `Installers:\n- Architecture: x64\n  InstallerUrl: ${installer}\n- Architecture: arm64\n  InstallerUrl: ${unrelated}`,
    [installer]: 404,
  }, requests);
  assert.equal(report.stormdesk.winget.state, "lagging");
  assert.deepEqual(report.stormdesk.winget.notes, ["1 project installer link returned 404"]);
  assert.ok(!requests.includes(unrelated));
});
