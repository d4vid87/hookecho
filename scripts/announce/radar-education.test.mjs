import assert from "node:assert/strict";
import test from "node:test";
import { educationSlot, educationCampaign, educationText, educationWinner } from "./radar-education.mjs";
import catalog from "../../site/src/data/radar-education.json" with { type: "json" };
import worker from "../../site/public/_worker.js";

test("first eight slots are paired, all 12 cases are unique, and a retry keeps the same ID", () => {
  const first = Date.parse(catalog.start);
  const seen = new Set();
  for (let week = 0; week < 12; week++) {
    const day = new Date(first + 7 * week * 86400000);
    const saturday = new Date(+day + 4 * 86400000);
    const tip = educationSlot(day);
    const replay = educationSlot(saturday);
    assert.equal(tip.slug, replay.slug);
    assert.equal(tip.format, "tip");
    assert.equal(replay.format, "replay");
    assert.notEqual(tip.id, replay.id);
    assert.deepEqual(educationSlot(new Date(+saturday + 3 * 3600000)), replay);
    const record = {station: "ABCD", date: "September 28, 2022", media: "/fake.jpg", link: ""};
    for (const slot of [tip, replay, educationSlot(day, "replay"), educationSlot(saturday, "tip")]) {
      for (const channel of ["bluesky", "mastodon"]) {
        assert([...educationText(educationCampaign(slot, record), channel)].length <= 300);
      }
    }
    seen.add(tip.slug);
  }
  assert.equal(seen.size, 12);
  assert.equal(educationSlot("2026-12-02T16:00:00Z"), null);
  assert.equal(educationSlot(new Date(first + 84 * 86400000)), null);
});

test("campaign and redirects share one archive destination and measure only GET", async () => {
  const slot = educationSlot(catalog.start);
  const link = "https://app.hookecho.io/#goto=KTLX,-97.4867,35.3395,10,2013-05-20T20:20:00Z,VEL";
  const caseData = { link, station: "KTLX", date: "May 20, 2013", media: "/education/moore-2013.jpg" };
  const campaign = educationCampaign(slot, caseData);
  assert.match(campaign.alt, /Archive.*KTLX.*May 20, 2013/);
  const results = [];
  const env = {
    ASSETS: {fetch: async () => Response.json({[slot.slug]:caseData})},
    CTA_ANALYTICS: {writeDataPoint: row => results.push(row)},
  };
  const url = `https://hookecho.io/go/education-tip/bluesky/${slot.slug}`;
  const response = await worker.fetch(new Request(url), env);
  assert.equal(response.status, 302);
  assert.equal(response.headers.get("location"), link);
  await worker.fetch(new Request(url, {method:"HEAD"}), env);
  assert.deepEqual(results, [{blobs:["education-tip","bluesky"],doubles:[1]}]);
  assert.equal((await worker.fetch(new Request(url.replace("bluesky", "bad")), env)).status, 404);
  assert.equal((await worker.fetch(new Request(url.replace(slot.slug, "unknown")), env)).status, 404);
});

test("one slot in the second month is allocated to a measured winner", () => {
  assert.equal(educationWinner([{target:"education-tip",placement:"bluesky",clicks:25},{target:"education-replay",placement:"mastodon",clicks:14}]), null);
  assert.equal(educationWinner([{target:"education-tip",placement:"bluesky",clicks:25},{target:"education-replay",placement:"mastodon",clicks:15}]), "tip");
  const original = educationSlot("2027-01-02T16:00:00Z");
  const adjusted = educationSlot("2027-01-02T16:00:00Z", "tip");
  assert.equal(original.id, adjusted.id);
  assert.equal(original.format, "replay");
  assert.equal(adjusted.format, "tip");
  assert.notEqual(original.text, adjusted.text);
});

test("social delivery attaches accessible media and retries without writing a duplicate", async () => {
  const {publishEducation} = await import("./post.mjs");
  const {educationLink} = await import("./radar-education.mjs");
  const {fileURLToPath} = await import("node:url");
  const media = fileURLToPath(new URL(import.meta.url));
  const campaign = educationCampaign(educationSlot(catalog.start), {
    station: "KTLX", date: "May 20, 2013", media, link: "https://app.hookecho.io/",
  });
  const account = async (channel) => {
    if (channel === "mastodon") throw new Error("Mastodon denied the account");
    return {id: "did:plc:example", headers: {}, profile: "https://bsky.app/profile/project"};
  };
  let record;
  const send = async (url, init) => {
    if (url.includes("getRecord")) {
      if (record) return {value: record.record};
      throw Object.assign(new Error("RecordNotFound"), {status: 400});
    }
    if (url.endsWith("uploadBlob")) {
      assert.equal(init.headers["content-type"], "image/jpeg");
      return {blob: {}};
    }
    assert.equal(record, undefined);
    record = JSON.parse(init.body);
    return {};
  };
  const text = educationLink(campaign, "bluesky");
  const [blue, mastodon] = await Promise.allSettled([
    publishEducation(campaign, "bluesky", text, media, account, send),
    publishEducation(campaign, "mastodon", educationLink(campaign, "mastodon"), media, account, send),
  ]);
  assert.equal(blue.status, "fulfilled");
  assert.equal(mastodon.status, "rejected");
  assert.match(record.rkey, /^[234567a-z]{13}$/);
  assert.equal(record.record.embed.images[0].alt, campaign.alt);
  assert.equal(await publishEducation(campaign, "bluesky", text, media, account, send), blue.value);

  const mastodonAccount = async () => ({id: "42", base: "https://example.social", headers: {}});
  const mastodonLink = educationLink(campaign, "mastodon");
  const calls = [];
  let published = false;
  const mastodonSend = async (url, init) => {
    calls.push(url);
    const status = {id: "1", visibility: "public", content: mastodonLink, url: "https://example.social/post/1"};
    if (url.includes("/accounts/")) return published ? [status] : [];
    if (url.endsWith("/statuses/1")) return status;
    if (url.endsWith("/media")) {
      assert.equal(init.body.get("description"), campaign.alt);
      return {id: "1"};
    }
    assert(init.headers["Idempotency-Key"]);
    assert.deepEqual(JSON.parse(init.body).media_ids, ["1"]);
    published = true;
    return status;
  };
  const receipt = await publishEducation(campaign, "mastodon", mastodonLink, media, mastodonAccount, mastodonSend);
  assert.equal(await publishEducation(campaign, "mastodon", mastodonLink, media, mastodonAccount, mastodonSend), receipt);
  assert.equal(calls.filter(url => url.endsWith("/media")).length, 1);
});
