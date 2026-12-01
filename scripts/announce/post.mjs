// One no-dependency promotion entry point: prepare factual campaigns, then publish one channel.
// Public posting is disabled for scheduled/weather work until PROMOTION_ENABLED=true. Stable
// HookEcho releases keep the behaviour they had before this system existed.
import { createHash } from "node:crypto";
import { educationCampaign, educationLink, educationText, educationWinner, PILOT_END, PILOT_START, radarClicks } from "./radar-education.mjs";
import { DAY, DESK, DESK_APP, SOCIAL, deskLanding, focusFormat, nextDeskEdition, postDay, radarEdition, readEditorialState } from "./editorial.mjs";
import { DFW_STATE_FILE } from "./dfw-campaign.mjs";
import { appendFileSync, readFileSync, statSync, writeFileSync } from "node:fs";
import {
  CHANNELS,
  PRODUCTS,
  PROMOTION_START,
  campaignForDate,
  composeText,
  isPaused,
  pickWeatherCampaign,
  releaseCampaign,
  trackedUrl,
  weatherCapAllows,
} from "./campaigns.mjs";

const UA = "HookEcho promotion (https://github.com/d4vid87/hookecho)";
const GRAPH = process.env.META_GRAPH_VERSION || "v25.0";

export function markerName(campaign, channel) {
  return `promo-${campaign.id}-${channel}`.replace(/[^A-Za-z0-9_.-]/g, "-").slice(0, 240);
}

export function channelSecrets(channel, product, env = process.env) {
  const suffix = product.toUpperCase();
  if (channel === "bluesky") return env.BSKY_HANDLE && env.BSKY_APP_PASSWORD;
  if (channel === "mastodon") return env.MASTODON_URL && env.MASTODON_TOKEN;
  if (channel === "discord") return env.DISCORD_WEBHOOK_URL;
  if (channel === "youtube") return env.GOOGLE_OAUTH_CLIENT_ID && env.GOOGLE_OAUTH_CLIENT_SECRET && env[`YOUTUBE_${suffix}_REFRESH_TOKEN`];
  if (channel === "facebook") return env[`META_${suffix}_PAGE_ID`] && env[`META_${suffix}_PAGE_TOKEN`];
  if (channel === "instagram") return env[`META_${suffix}_IG_USER_ID`] && (env[`META_${suffix}_IG_TOKEN`] || env[`META_${suffix}_PAGE_TOKEN`]);
  return false;
}

export async function retryingFetch(url, init, fetchFn = fetch, sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))) {
  let last;
  for (let attempt = 0; attempt < 4; attempt++) {
    let delay = 500 * 2 ** attempt;
    try {
      const response = await fetchFn(url, init);
      if (response.ok || (response.status !== 429 && response.status < 500)) return response;
      const retryAfter = response.headers?.get("retry-after");
      if (retryAfter) {
        const wait = /^\d+$/.test(retryAfter) ? Number(retryAfter) * 1000 : Date.parse(retryAfter) - Date.now();
        if (wait > 10000) return response;
        if (Number.isFinite(wait)) delay = Math.max(delay, wait);
      }
      last = new Error(`${response.status} ${await response.text()}`);
      last.status = response.status;
    } catch (error) {
      last = error;
    }
    if (attempt < 3) await sleep(delay);
  }
  throw last;
}

async function request(url, init = {}, fetchFn = fetch) {
  const response = await retryingFetch(url, {
    ...init,
    headers: { "user-agent": UA, ...(init.headers || {}) },
  }, fetchFn);
  const body = await response.text();
  if (!response.ok) {
    const error = new Error(`${response.status} ${url}: ${body.slice(0, 300)}`);
    error.status = response.status;
    throw error;
  }
  return body ? JSON.parse(body) : {};
}

async function combinedStars() {
  const values = await Promise.all(Object.values(PRODUCTS).map(async ({ repo }) => {
    try {
      return (await request(`https://api.github.com/repos/${repo}`, githubHeaders())).stargazers_count || 0;
    } catch {
      return 0;
    }
  }));
  return values.reduce((sum, value) => sum + value, 0);
}

function githubHeaders() {
  return process.env.GITHUB_TOKEN
    ? { headers: { authorization: `Bearer ${process.env.GITHUB_TOKEN}`, accept: "application/vnd.github+json" } }
    : {};
}

async function listArtifacts() {
  const { GITHUB_TOKEN, GITHUB_REPOSITORY } = process.env;
  if (!GITHUB_TOKEN || !GITHUB_REPOSITORY) return [];
  const artifacts = [];
  for (let page = 1; page <= 5; page++) {
    const data = await request(
      `https://api.github.com/repos/${GITHUB_REPOSITORY}/actions/artifacts?per_page=100&page=${page}`,
      githubHeaders(),
    );
    artifacts.push(...(data.artifacts || []));
    if ((data.artifacts || []).length < 100) break;
  }
  return artifacts.filter((artifact) => !artifact.expired);
}

function campaignLink(campaign, channel) {
  if (campaign.product === "stormdesk") return deskLanding(campaign, channel);
  if (campaign.format === "release") return `https://hookecho.io/go/web/${channel}?slot=${campaign.day}`;
  return educationLink(campaign, channel);
}

function editorialText(campaign, channel) {
  if (campaign.product === "hookecho" && campaign.format !== "release") return educationText(campaign, channel);
  const link = campaignLink(campaign, channel);
  const action = campaign.product === "stormdesk" ? "Explore StormDesk" : "Open HookEcho";
  const heading = `${campaign.title}\n\n`;
  const footer = `\n\n${action} ${link}`;
  const limit = 300 - [...heading + footer].length;
  if (limit < 35) throw new Error("Editorial title and link are too long");
  const chars = [...campaign.body];
  const body = chars.length <= limit ? campaign.body : chars.slice(0, limit - 1).join("").replace(/\s+\S*$/, "") + "…";
  return heading + body + footer;
}

function editorialState() {
  return readEditorialState(request, githubHeaders(), process.env.GITHUB_REPOSITORY || "d4vid87/hookecho");
}

async function newEditorialRelease(product, day, used) {
  const release = await request(`https://api.github.com/repos/${PRODUCTS[product].repo}/releases/latest`, {
    ...githubHeaders(), signal: AbortSignal.timeout(15000),
  }).catch(error => {
    if (error.status === 404) return null;
    throw error;
  });
  const tag = release?.tag_name;
  const published = Date.parse(release?.published_at);
  if (!/^v?\d+\.\d+\.\d+$/.test(tag ?? "") || release.draft || release.prerelease ||
      !Number.isFinite(published) || published < PILOT_START || published > Date.parse(day) + 16 * 3600000 ||
      published < Date.parse(day) - 28 * DAY) return null;
  const edition = `${product}-${tag}`;
  if (used.has(edition)) return null;
  const notes = (release.body ?? "").split("\n")
    .map(line => line.replace(/^[-*]\s+/, "").replace(/\[([^\]]+)\]\([^)]+\)/g, "$1").replace(/[*`]/g, "").trim())
    .find(line => /^[A-Z]/.test(line) && line.length >= 35 && !/^(https?|Downloads|Installation|Full Changelog)/i.test(line));
  if (!notes) return null;
  return {edition, id: `${edition}-${day}`, title: `${PRODUCTS[product].name} ${tag.replace(/^v/, "")}`, body: notes,
    kind: "education", product, day, format: "release"};
}

async function selectEditorial(day, entries, rehearsal) {
  const elapsed = Date.parse(day) - PILOT_START;
  const weekday = new Date(day).getUTCDay();
  const used = new Set(Object.values(entries).map(entry => entry.edition));
  let rows = [];
  let useDfwResults = false;
  if (elapsed >= 28 * DAY) {
    try {
      rows = await radarClicks(Date.parse(day) - 28 * DAY, Date.parse(day));
      if (!rehearsal) {
        const dfw = await (await editorialState()).read(DFW_STATE_FILE);
        useDfwResults = Date.parse(day) - Date.parse(dfw?.startedAt) >= 28 * DAY;
      }
    } catch (error) {
      console.warn(error.message);
    }
  }
  const releaseEligible = elapsed >= 28 * DAY && weekday !== 6;
  if (weekday === 4) {
    const manifest = await request(`${DESK}/promotion.json`, {signal: AbortSignal.timeout(15000)});
    if (!Array.isArray(manifest.records)) throw new Error("StormDesk promotion manifest is invalid");
    // A dated rehearsal starts from an empty future ledger. Simulate earlier successful pilot slots.
    if (rehearsal && elapsed < 28 * DAY) {
      for (let offset = 2 * DAY; offset < elapsed; offset += 7 * DAY) {
        const priorDay = new Date(PILOT_START + offset).toISOString().slice(0, 10);
        if (entries[priorDay]) continue;
        const prior = nextDeskEdition(priorDay, manifest.records, used);
        if (prior) used.add(prior.edition);
      }
    }
    const favorite = focusFormat(rows, ["desk-dashboard-guide", "desk-dashboard-tour"], 1,
      useDfwResults ? {"desk-dashboard-guide": "dfw-observation"} : {});
    const guide = nextDeskEdition(day, manifest.records, used, favorite);
    const release = releaseEligible ? await newEditorialRelease("stormdesk", day, used) : null;
    if (release) {
      const image = nextDeskEdition(day, manifest.records, new Set(), "tour");
      if (image) return {...release, slug: image.slug, media: image.media, alt: image.alt, landing: `${DESK}/updates/`, link: DESK_APP};
    }
    return guide;
  }
  const pilotWinner = elapsed >= 28 * DAY && elapsed < 35 * DAY ? educationWinner(rows) : undefined;
  const favorite = focusFormat(rows, ["education-tip", "education-replay"], useDfwResults ? 1 : 40,
    useDfwResults ? {"education-replay": "dfw-replay"} : {});
  const slot = radarEdition(day, used, pilotWinner, favorite);
  const release = releaseEligible ? await newEditorialRelease("hookecho", day, used) : null;
  if (!slot && !release) return null;
  const manifest = await request("https://hookecho.io/radar-education.json", {signal: AbortSignal.timeout(15000)});
  if (release) {
    const record = manifest["moore-2013"];
    if (record?.media === "/education/moore-2013.jpg") return {...release, link: "https://app.hookecho.io/",
      slug: "moore-2013", alt: "Archived HookEcho radar capture from KTLX at Moore, Oklahoma, May 20, 2013.", media: record.media};
  }
  if (!slot) return null;
  const record = manifest[slot.slug];
  if (!record?.link?.startsWith("https://app.hookecho.io/#goto=") || record.media !== `/education/${slot.slug}.jpg`) {
    throw new Error(`Archive entry missing or invalid: ${slot.slug}`);
  }
  return educationCampaign(slot, record);
}

async function head(url) {
  return fetch(url, {method: "HEAD", redirect: "manual", headers: {"user-agent": UA}, signal: AbortSignal.timeout(15000)});
}

async function prepareEducation(output, value) {
  if (value && process.env.GITHUB_ACTIONS && process.env.DRY_RUN !== "true") throw new Error("Dated editorial runs are for rehearsal only");
  const day = postDay(value || Date.now());
  if (!day) return false;
  if (process.env.GITHUB_ACTIONS && process.env.DRY_RUN !== "true") {
    const enabled = new Date(day).getUTCDay() === 4 ? process.env.STORMDESK_EDITORIAL_ENABLED : process.env.HOOKECHO_EDUCATION_ENABLED;
    if (enabled !== "true") return false;
  }
  const {entries} = await editorialState();
  const campaign = entries[day]?.campaign ?? await selectEditorial(day, entries, Boolean(value && process.env.DRY_RUN === "true"));
  if (!campaign) return false;
  for (const channel of SOCIAL) {
    const response = await head(campaignLink(campaign, channel));
    if (campaign.product === "stormdesk" ? !response.ok :
        response.status !== 302 || response.headers.get("location") !== campaign.link) {
      throw new Error(`Public destination mismatch: ${campaign.id}`);
    }
    editorialText(campaign, channel);
  }
  const image = await fetch(new URL(campaign.media, "https://hookecho.io"), {
    redirect: "error", headers: {"user-agent": UA}, signal: AbortSignal.timeout(15000),
  });
  const type = image.headers.get("content-type")?.split(";")[0];
  const size = Number(image.headers.get("content-length"));
  if (!image.ok || !["image/jpeg", "image/png", "image/webp"].includes(type) || size > 1000000) {
    throw new Error(`Invalid editorial image: ${campaign.id}`);
  }
  const data = Buffer.from(await image.arrayBuffer());
  if (data.length < 1024 || data.length > 1000000) throw new Error("Invalid editorial image size");
  writeFileSync("education.jpg", data);
  writeFileSync(output, JSON.stringify({...campaign, type}, null, 2));
  return true;
}

export async function deliverEditorial(campaign, media, channels, state, deliver) {
  const {entries, write} = state;
  const day = campaign.day;
  let row = entries[day];
  if (!row) {
    row = entries[day] = {edition: campaign.edition, campaign, receipts: {}};
    await write("editions.json", entries);
  }
  if (row.campaign?.id !== campaign.id) throw new Error("Editorial slot already reserved");
  const errors = [];
  for (const channel of channels) {
    if (row.receipts[channel]) continue;
    try {
      const receipt = await deliver(campaign, channel, editorialText(campaign, channel), media);
      row.receipts[channel] = receipt;
      try {
        await write("editions.json", entries);
      } catch (error) {
        delete row.receipts[channel];
        throw error;
      }
      console.log(`${channel}: verified ${receipt}`);
    } catch (error) {
      errors.push(`${channel}: ${error.message}`);
    }
  }
  if (Object.keys(row.receipts).length &&
      (campaign.product === "stormdesk" || campaign.format === "replay")) {
    const latest = Object.values(entries).filter(entry => Object.keys(entry.receipts).length &&
      entry.campaign.product === campaign.product &&
      (entry.campaign.product === "stormdesk" || entry.campaign.format === "replay"))
      .sort((a, b) => b.campaign.day.localeCompare(a.campaign.day))[0].campaign;
    const kind = latest.format === "release" ? {format: "release", title: latest.title} : {};
    await write(`latest-${campaign.product}.json`, {slug: latest.slug, day: latest.day, ...kind});
  }
  if (errors.length) throw new Error(errors.join("\n"));
}

async function publishEditorial(path, media, dryRun) {
  const campaign = JSON.parse(readFileSync(path, "utf8"));
  if (dryRun) {
    for (const channel of SOCIAL) console.log(`[dry-run] ${channel} ${campaign.id}\n${editorialText(campaign, channel)}`);
    return;
  }
  if (campaign.day !== postDay(Date.now())) throw new Error("Only the current editorial slot can be published");
  const channels = SOCIAL.filter(channel => process.env.EDUCATION_CHANNELS?.split(/\s+/).includes(channel) &&
    !isPaused(channel, process.env.PROMOTION_PAUSES));
  if (!channels.length) return;
  await deliverEditorial(campaign, media, channels, await editorialState(), publishEducation);
}

async function prepareScheduled(output, date = new Date().toISOString(), saturday) {
  const artifacts = await listArtifacts();
  const selected = [saturday, latestSaturdayProduct(artifacts), process.env.SATURDAY_PRODUCT].find((value) => PRODUCTS[value]) || "hookecho";
  const campaign = campaignForDate(date, selected);
  if (!campaign) return false;
  campaign.combinedStars = await combinedStars();
  writeFileSync(output, JSON.stringify(campaign, null, 2));
  return true;
}

async function prepareRelease(output, product, tag, changelogPath) {
  const changelog = readFileSync(changelogPath, "utf8");
  const campaign = releaseCampaign(product, tag, changelog);
  campaign.combinedStars = await combinedStars();
  writeFileSync(output, JSON.stringify(campaign, null, 2));
  return true;
}

async function prepareLatestRelease(output, product) {
  if (!PRODUCTS[product]) throw new Error("unknown product");
  const releases = await request(`https://api.github.com/repos/${PRODUCTS[product].repo}/releases?per_page=100`, githubHeaders());
  const release = releases.find(release => !release.draft && !release.prerelease && /^v?\\d+\\.\\d+\\.\\d+$/.test(release.tag_name));
  if (!release) return false;
  if (release.draft || release.prerelease || !release.tag_name || new Date(release.published_at) < new Date(`${PROMOTION_START}T00:00:00Z`)) return false;
  const version = release.tag_name.replace(/^v/, "");
  const heading = product === "stormdesk" ? `## [${version}]` : `## ${version}`;
  const campaign = releaseCampaign(product, release.tag_name, `${heading}\n${release.body || "- A new stable release is ready."}`);
  campaign.combinedStars = await combinedStars();
  writeFileSync(output, JSON.stringify(campaign, null, 2));
  return true;
}

async function prepareWeather(output) {
  const artifacts = await listArtifacts();
  const today = new Date().toISOString().slice(0, 10);
  const monitorName = `weather-monitor-${today}`;
  writeOutput("monitor_marker", artifacts.some((artifact) => artifact.name === monitorName) ? "" : monitorName);

  const nws = await request("https://api.weather.gov/alerts/active?status=actual&message_type=alert", {
    headers: { accept: "application/geo+json" },
  });
  if (!Array.isArray(nws.features)) throw new Error("NWS returned a malformed alert feed");
  const nhcUrls = ["index-at.xml", "index-ep.xml", "index-cp.xml"].map((name) => `https://www.nhc.noaa.gov/${name}`);
  const nhc = await Promise.all(nhcUrls.map(async (url) => {
    try {
      const response = await retryingFetch(url, { headers: { "user-agent": UA } });
      return response.ok ? response.text() : "";
    } catch {
      return "";
    }
  }));
  if (nhc.some((xml) => !/<rss\b/i.test(xml) || !/<\/rss>/i.test(xml))) throw new Error("NHC returned a missing or malformed feed");

  const monitorDays = new Set(
    artifacts.map((artifact) => artifact.name.match(/^weather-monitor-(\d{4}-\d{2}-\d{2})$/)?.[1]).filter(Boolean),
  );
  monitorDays.add(today);
  writeOutput("monitor_days", String(monitorDays.size));
  if (monitorDays.size < 7) return false;

  const published = publishedWeather(artifacts);
  if (!weatherCapAllows(published)) return false;
  const ids = new Set(published.map((item) => item.id));
  const campaign = pickWeatherCampaign(nws.features, nhc, ids);
  if (!campaign) return false;
  campaign.combinedStars = await combinedStars();
  writeFileSync(output, JSON.stringify(campaign, null, 2));
  return true;
}

function publishedWeather(artifacts) {
  const found = new Map();
  for (const artifact of artifacts) {
    const match = artifact.name.match(/^promo-(weather-[a-f0-9]{10}-[a-f0-9]{10})-(?:bluesky|mastodon|facebook)$/);
    if (match && !found.has(match[1])) found.set(match[1], { id: match[1], createdAt: artifact.created_at });
  }
  return [...found.values()];
}

async function publishFile(path, channel, media, dryRun = false) {
  const campaign = JSON.parse(readFileSync(path, "utf8"));
  if (!PRODUCTS[campaign.product] || !campaign.id || !campaign.title || !campaign.body) throw new Error("invalid campaign file");
  if (![...CHANNELS, "discord"].includes(channel)) throw new Error("unknown channel");
  const marker = markerName(campaign, channel);
  writeOutput("marker", marker);

  if (campaign.kind === "weather" && !["bluesky", "mastodon", "facebook"].includes(channel)) return skipped(channel, "weather is text-only");
  if (["youtube", "instagram"].includes(channel) && !media) return skipped(channel, "media missing");
  const education = campaign.kind === "education";
  if (education && !["bluesky", "mastodon"].includes(channel)) return skipped(channel, "education channel");
  const text = education ? educationText(campaign, channel) : composeText(campaign, channel);
  if (dryRun || process.env.DRY_RUN === "true") {
    console.log(`[dry-run] ${channel} ${marker}\n${text}`);
    return false;
  }

  const artifacts = await listArtifacts();
  if (isPaused(channel, process.env.PROMOTION_PAUSES) || (!education && artifactPaused(channel, artifacts))) return skipped(channel, "paused");
  if (artifacts.some((artifact) => artifact.name === marker)) return skipped(channel, "already posted");
  if (!channelSecrets(channel, campaign.product)) return skipped(channel, "secrets unset");
  if (education && process.env.HOOKECHO_EDUCATION_ENABLED !== "true") return skipped(channel, "education disabled");
  if (!education && campaign.kind !== "release" && process.env.PROMOTION_ENABLED !== "true" && process.env.MANUAL_TEST !== "true") return skipped(channel, "promotion disabled");
  if (channel === "youtube" && process.env.YOUTUBE_PUBLIC_UPLOADS !== "true" && process.env.YOUTUBE_TEST_UPLOADS !== "true") {
    return skipped(channel, "YouTube audit not enabled");
  }

  try {
    if (education) {
      const result = await publishEducation(campaign, channel, text, media);
      writeOutput("receipt", result);
    } else if (channel === "bluesky") await postBluesky(text);
    else if (channel === "mastodon") await postMastodon(text);
    else if (channel === "discord") await postDiscord(text);
    else if (channel === "youtube") await postYouTube(campaign, text, media);
    else if (channel === "facebook") await postFacebook(campaign, text, media);
    else if (channel === "instagram") await postInstagram(campaign, text, media);
  } catch (error) {
    writeFileSync("promotion-failure.txt", `${new Date().toISOString()} ${campaign.id} ${channel} ${error.status || "error"}\n`);
    const kind = error.status === 401 || error.status === 403 ? "promo-auth-failure" : "promo-failure";
    writeOutput("failure_marker", `${kind}-${channel}-${Date.now()}`);
    throw error;
  }
  writeOutput("posted", "true");
  console.log(`${channel}: posted ${campaign.id}`);
  return true;
}

function latestSaturdayProduct(artifacts) {
  return [...artifacts]
    .sort((a, b) => String(b.created_at).localeCompare(String(a.created_at)))
    .map(({ name }) => name.match(/^promotion-saturday-(hookecho|stormdesk)-/)?.[1])
    .find(Boolean);
}

function artifactPaused(channel, artifacts) {
  return artifacts.some(({ name, created_at }) =>
    name.startsWith("promotion-pauses-")
    && name.split("-").includes(channel)
    && Date.now() - new Date(created_at).valueOf() < 14 * 86_400_000,
  );
}

const BSKY = "https://bsky.social/xrpc";
const BSKY_ACCOUNT = "d4vid87.bsky.social";

function authenticated(token) {
  return {authorization: `Bearer ${token}`};
}

function jsonPost(value, headers = {}) {
  return {method: "POST", headers: {"content-type": "application/json", ...headers}, body: JSON.stringify(value)};
}

async function blueskySession() {
  return request(`${BSKY}/com.atproto.server.createSession`, jsonPost({
    identifier: process.env.BSKY_HANDLE, password: process.env.BSKY_APP_PASSWORD,
  }));
}

async function educationAccount(channel) {
  if (!channelSecrets(channel, "hookecho")) throw new Error("Publishing credentials are missing");
  if (channel === "bluesky") {
    const session = await blueskySession();
    if (session.handle !== BSKY_ACCOUNT) throw new Error("Bluesky account is not HookEcho's project profile");
    return {id: session.did, headers: authenticated(session.accessJwt), profile: `https://bsky.app/profile/${BSKY_ACCOUNT}`};
  }
  const base = new URL(process.env.MASTODON_URL).origin;
  if (!base.startsWith("https://")) throw new Error("Mastodon requires HTTPS");
  const headers = authenticated(process.env.MASTODON_TOKEN);
  const account = await request(`${base}/api/v1/accounts/verify_credentials`, {headers});
  const linked = [account.note, ...(account.fields || []).map(field => field.value)].some(
    value => /https:\/\/hookecho\.io(?:[/"<]|$)/i.test(value || ""),
  );
  const branded = [account.display_name, account.username].some(
    name => name?.replace(/[^a-z0-9]/gi, "").toLowerCase() === "hookecho",
  );
  if (account.username?.toLowerCase() !== "hookecho" || (!linked && !branded)) {
    throw new Error("Mastodon account is not HookEcho's project profile");
  }
  return {base, id: account.id, headers, profile: account.url};
}

export async function publishEducation(campaign, channel, text, media, connect = educationAccount, send = request) {
  const account = await connect(channel);
  const key = createHash("sha256").update(campaign.id).digest("hex");
  const bytes = readFileSync(media);
  const type = campaign.type || "image/jpeg";
  if (channel === "bluesky") {
    const collection = "app.bsky.feed.post";
    const repo = account.id;
    // A stable TID keeps a lost HTTP response from creating a second feed record.
    const micros = BigInt(Date.parse(`${campaign.day}T16:00:00Z`)) * 1000n;
    let bits = (micros << 10n) | 171n;
    let rkey = "";
    for (let index = 0; index < 13; index++) {
      rkey = "234567abcdefghijklmnopqrstuvwxyz"[Number(bits & 31n)] + rkey;
      bits >>= 5n;
    }
    const params = new URLSearchParams({repo, collection, rkey});
    const existing = await send(`${BSKY}/com.atproto.repo.getRecord?${params}`, {headers: account.headers})
      .catch(error => {
        if (error.status === 404 || (error.status === 400 && /RecordNotFound/.test(error.message))) return null;
        throw error;
      });
    const receipt = `${account.profile}/post/${rkey}`;
    if (existing) {
      if (!existing.value?.text?.includes(campaignLink(campaign, channel))) throw new Error("Bluesky slot already holds a different post");
      return receipt;
    }
    const {blob} = await send(`${BSKY}/com.atproto.repo.uploadBlob`, {
      method: "POST", headers: {...account.headers, "content-type": type}, body: bytes,
    });
    await send(`${BSKY}/com.atproto.repo.createRecord`, jsonPost({
      repo, collection, rkey, record: {
        $type: collection, text, facets: linkFacets(text), createdAt: `${campaign.day}T16:00:00.000Z`,
        embed: {$type: "app.bsky.embed.images", images: [
          {image: blob, alt: campaign.alt},
        ]},
      },
    }, account.headers));
    {
      const record = await send(`${BSKY}/com.atproto.repo.getRecord?${params}`, {headers: account.headers});
      if (!record.value?.text?.includes(campaignLink(campaign, channel))) throw new Error("Bluesky post verification failed");
    }
    return receipt;
  }

  const recent = await send(`${account.base}/api/v1/accounts/${encodeURIComponent(account.id)}/statuses?limit=20&exclude_replies=true&exclude_reblogs=true`, {headers: account.headers});
  const link = campaignLink(campaign, channel);
  const existing = recent.find(status => status.content?.replaceAll("&amp;", "&").includes(link));
  if (existing?.visibility === "public" && existing.url) return existing.url;

  const form = new FormData();
  form.append("file", new Blob([bytes], {type}), `editorial.${type.split("/")[1]}`);
  form.append("description", campaign.alt);
  // The v1 upload endpoint returns after processing, so the media is immediately attachable.
  const attachment = await send(`${account.base}/api/v1/media`, {method: "POST", headers: account.headers, body: form});
  const status = await send(`${account.base}/api/v1/statuses`, jsonPost({
    status: text, visibility: "public", media_ids: [attachment.id],
  }, {...account.headers, "Idempotency-Key": key}));
  {
    const readback = await send(`${account.base}/api/v1/statuses/${encodeURIComponent(status.id)}`);
    if (readback.visibility !== "public" || !readback.content?.replaceAll("&amp;", "&").includes(link)) {
      throw new Error("Mastodon post verification failed");
    }
  }
  return status.url;
}

async function postBluesky(text) {
  const api = "https://bsky.social/xrpc";
  const session = await request(`${api}/com.atproto.server.createSession`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ identifier: process.env.BSKY_HANDLE, password: process.env.BSKY_APP_PASSWORD }),
  });
  await request(`${api}/com.atproto.repo.createRecord`, {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${session.accessJwt}` },
    body: JSON.stringify({
      repo: session.did,
      collection: "app.bsky.feed.post",
      record: { $type: "app.bsky.feed.post", text, facets: linkFacets(text), createdAt: new Date().toISOString() },
    }),
  });
}

export function linkFacets(text) {
  return [...text.matchAll(/https?:\/\/\S+/g)].map((match) => {
    const uri = match[0].replace(/[.,)]+$/, "");
    const byteStart = Buffer.byteLength(text.slice(0, match.index));
    return {
      index: { byteStart, byteEnd: byteStart + Buffer.byteLength(uri) },
      features: [{ $type: "app.bsky.richtext.facet#link", uri }],
    };
  });
}

async function postMastodon(text) {
  await request(`${process.env.MASTODON_URL.replace(/\/$/, "")}/api/v1/statuses`, {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${process.env.MASTODON_TOKEN}` },
    body: JSON.stringify({ status: text }),
  });
}

async function postDiscord(text) {
  await request(process.env.DISCORD_WEBHOOK_URL, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ content: text }),
  });
}

async function googleToken(product) {
  const suffix = product.toUpperCase();
  const body = new URLSearchParams({
    client_id: process.env.GOOGLE_OAUTH_CLIENT_ID,
    client_secret: process.env.GOOGLE_OAUTH_CLIENT_SECRET,
    refresh_token: process.env[`YOUTUBE_${suffix}_REFRESH_TOKEN`],
    grant_type: "refresh_token",
  });
  return (await request("https://oauth2.googleapis.com/token", {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body,
  })).access_token;
}

async function postYouTube(campaign, text, media) {
  const token = await googleToken(campaign.product);
  const size = statSync(media).size;
  const privacyStatus = process.env.YOUTUBE_PUBLIC_UPLOADS === "true" ? "public" : "private";
  const response = await retryingFetch(
    "https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status",
    {
      method: "POST",
      headers: {
        "user-agent": UA,
        authorization: `Bearer ${token}`,
        "content-type": "application/json",
        "x-upload-content-length": String(size),
        "x-upload-content-type": "video/mp4",
      },
      body: JSON.stringify({
        snippet: { title: campaign.title.slice(0, 100), description: text, categoryId: "28" },
        status: { privacyStatus, selfDeclaredMadeForKids: false },
      }),
    },
  );
  if (!response.ok) throw Object.assign(new Error(`YouTube ${response.status}: ${(await response.text()).slice(0, 300)}`), { status: response.status });
  const upload = response.headers.get("location");
  if (!upload) throw new Error("YouTube returned no upload URL");
  const done = await retryingFetch(upload, {
    method: "PUT",
    headers: { authorization: `Bearer ${token}`, "content-type": "video/mp4", "content-length": String(size) },
    body: readFileSync(media),
  });
  if (!done.ok) throw Object.assign(new Error(`YouTube upload ${done.status}: ${(await done.text()).slice(0, 300)}`), { status: done.status });
}

function metaCredentials(product, instagram = false) {
  const suffix = product.toUpperCase();
  return instagram
    ? { id: process.env[`META_${suffix}_IG_USER_ID`], token: process.env[`META_${suffix}_IG_TOKEN`] || process.env[`META_${suffix}_PAGE_TOKEN`] }
    : { id: process.env[`META_${suffix}_PAGE_ID`], token: process.env[`META_${suffix}_PAGE_TOKEN`] };
}

async function postFacebook(campaign, text, media) {
  const { id, token } = metaCredentials(campaign.product);
  if (!media) {
    await request(`https://graph.facebook.com/${GRAPH}/${id}/feed`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({ message: text, access_token: token }),
    });
    return;
  }
  const start = await request(`https://graph.facebook.com/${GRAPH}/${id}/video_reels`, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ upload_phase: "start", access_token: token }),
  });
  const bytes = readFileSync(media);
  const type = campaign.type || "image/jpeg";
  const upload = await retryingFetch(start.upload_url, {
    method: "POST",
    headers: { authorization: `OAuth ${token}`, offset: "0", file_size: String(bytes.length), "content-type": "application/octet-stream" },
    body: bytes,
  });
  if (!upload.ok) throw Object.assign(new Error(`Facebook upload ${upload.status}: ${(await upload.text()).slice(0, 300)}`), { status: upload.status });
  await request(`https://graph.facebook.com/${GRAPH}/${id}/video_reels`, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      upload_phase: "finish",
      video_id: String(start.video_id),
      video_state: "PUBLISHED",
      description: text,
      access_token: token,
    }),
  });
}

async function postInstagram(campaign, text, media) {
  const { id, token } = metaCredentials(campaign.product, true);
  const container = await request(`https://graph.facebook.com/${GRAPH}/${id}/media`, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ media_type: "REELS", upload_type: "resumable", caption: text, access_token: token }),
  });
  const bytes = readFileSync(media);
  const type = campaign.type || "image/jpeg";
  const uploaded = await retryingFetch(container.uri, {
    method: "POST",
    headers: { authorization: `OAuth ${token}`, offset: "0", file_size: String(bytes.length), "content-type": "application/octet-stream" },
    body: bytes,
  });
  if (!uploaded.ok) throw Object.assign(new Error(`Instagram upload ${uploaded.status}: ${(await uploaded.text()).slice(0, 300)}`), { status: uploaded.status });
  for (let attempt = 0; attempt < 24; attempt++) {
    const status = await request(`https://graph.facebook.com/${GRAPH}/${container.id}?fields=status_code&access_token=${encodeURIComponent(token)}`);
    if (status.status_code === "FINISHED") break;
    if (status.status_code === "ERROR" || status.status_code === "EXPIRED") throw new Error(`Instagram container ${status.status_code}`);
    if (attempt === 23) throw new Error("Instagram processing timed out");
    await new Promise((resolve) => setTimeout(resolve, 5000));
  }
  await request(`https://graph.facebook.com/${GRAPH}/${id}/media_publish`, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ creation_id: String(container.id), access_token: token }),
  });
}

function skipped(channel, reason) {
  console.log(`${channel}: skipped (${reason})`);
  writeOutput("posted", "false");
  return false;
}

function writeOutput(name, value) {
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `${name}=${value}\n`);
}

async function notify(text) {
  if (!process.env.DISCORD_WEBHOOK_URL) return console.log(`discord: skipped (${text})`);
  await postDiscord(text.slice(0, 1900));
}

async function main(args = process.argv.slice(2)) {
  const [command, ...rest] = args;
  let made = false;
  if (command === "publish-editorial") return publishEditorial(rest[0], rest[1], process.env.DRY_RUN === "true");
  if (command === "verify-education-account") {
    const account = await educationAccount(rest[0]);
    console.log(`${rest[0]} verified: ${account.profile}`);
    return;
  }
  if (command === "prepare-education") made = await prepareEducation(rest[0], rest[1], rest[2]);
  else if (command === "prepare-scheduled") made = await prepareScheduled(rest[0], rest[1], rest[2]);
  else if (command === "prepare-release") made = await prepareRelease(rest[0], rest[1], rest[2], rest[3]);
  else if (command === "prepare-latest-release") made = await prepareLatestRelease(rest[0], rest[1]);
  else if (command === "prepare-weather") made = await prepareWeather(rest[0]);
  else if (command === "publish") return publishFile(rest[0], rest[1], rest[2] || "", rest.includes("--dry-run"));
  else if (command === "notify") return notify(rest.join(" "));
  else throw new Error("usage: post.mjs prepare-scheduled|prepare-release|prepare-latest-release|prepare-weather|publish|notify …");
  writeOutput("has_campaign", String(made));
  if (made) console.log(`prepared ${JSON.parse(readFileSync(rest[0], "utf8")).id}`);
}

const invoked = process.argv[1] && import.meta.url === new URL(`file://${process.argv[1]}`).href;
if (invoked) main().catch((error) => {
  console.error(`::error::${error.message}`);
  process.exitCode = 1;
});

export { main, prepareLatestRelease, prepareRelease, prepareScheduled, prepareWeather, publishFile, trackedUrl };
