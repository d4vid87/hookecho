import assert from "node:assert/strict";
import test from "node:test";
import { collectDirectories } from "./directories.mjs";

const API = "https://api.github.com";
const raw = "https://raw.githubusercontent.com";
const hookTag = `build-${"a".repeat(40)}`;
const winGetPath = "/repos/microsoft/winget-pkgs/contents/manifests/d/d4vid87";

function fixture(overrides = {}) {
  const responses = {
    [`${API}${winGetPath}/hookecho`]: [{ name: "0.12.0", type: "dir" }, { name: "0.12.0-beta.2", type: "dir" }],
    [`${API}${winGetPath}/stormdesk`]: [{ name: "4.9.0", type: "dir" }, { name: "4.10.0", type: "dir" }],
    [`${API}/repos/d4vid87/hookecho/releases/latest`]: { tag_name: hookTag, assets: [{ name: "HookEcho-setup-x86_64.exe" }] },
    [`${API}/repos/d4vid87/stormdesk/releases/latest`]: { tag_name: "v4.13.3", assets: [{ name: "StormDesk_4.13.3_x64-setup.exe" }] },
    [`${raw}/d4vid87/hookecho/${hookTag}/Cargo.toml`]: '[workspace.package]\nversion = "0.12.0"',
    "https://appimage.github.io/HookEcho/": 404,
    "https://appimage.github.io/StormDesk/": 200,
    [`${API}/repos/AppImage/appimage.github.io/pulls/6695`]: { state: "open", merged: false },
    [`${raw}/hacs/default/master/integration`]: ["example/integration"],
    hacsSearch: { items: [{ state: "open", title: "Adds new integration [d4vid87/ha-stormdesk]", html_url: "https://github.com/hacs/default/pull/42" }] },
    ...overrides,
  };
  return collectDirectories({ token: "test-token", fetcher: async (url, { headers, signal }) => {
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
