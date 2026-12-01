import { createHash } from "node:crypto";
import catalog from "../../site/src/data/radar-education.json" with { type: "json" };
import { educationSlot, PILOT_END, PILOT_START } from "./radar-education.mjs";

export const DAY = 86_400_000;
export const DESK = "https://mystormdesk.com";
export const DESK_APP = "https://app.mystormdesk.com/";
export const SOCIAL = ["bluesky", "mastodon"];
const BRANCH = "promotion-state";

export function postDay(value) {
  const date = new Date(value);
  if (!Number.isFinite(+date) || date < PILOT_START || ![2, 4, 6].includes(date.getUTCDay())) return null;
  return date.toISOString().slice(0, 10);
}

function editionId(slug, text) {
  return `${slug}-${createHash("sha256").update(text).digest("hex").slice(0, 12)}`;
}

const FOLLOW_UPS = {
  "moore-2013": ["Velocity measures the component along the beam. Imagine a line from KTLX to the storm before judging the two colors.", "Find KTLX first, then look for adjacent inbound and outbound returns. Switch to reflectivity to locate the rain core."],
  "hurricane-harvey-2017": ["Heavy returns can persist over a place even while individual bands are moving. Compare two time steps at the same point near Houston.", "Use the timeline to see which side of Houston a particular band crosses first. Keep the map centered so the motion is easier to compare."],
  "midwest-derecho-2020": ["Reflectivity can help you find the leading edge of a line. Compare the same segment on three scans before estimating which way it moved.", "Pause the line over eastern Iowa. Switch fields to see which wind returns fall along the radar beam and which features stand out in reflectivity."],
  "joplin-2011": ["Map scale and radar range are different. Zooming in enlarges the image, but the original beam still samples the same slice of the storm.", "Center the Joplin storm and note its distance from KSGF. Zoom in and watch how the existing radar samples get larger on screen."],
  "hurricane-ian-2022": ["Use a fixed coastal landmark to follow the circulation. Zooming between frames makes the movement harder to judge.", "Track the inner bands relative to the coast in the Ian loop. Pause on landfall and step back a scan to see what changed."],
  "tuscaloosa-2011": ["The most intense rain return need not sit where velocity changes most sharply. Compare the two fields before picking a feature to track.", "Pause near Tuscaloosa. Note a landmark beside the storm before switching fields so you can return to the same location."],
  "mayfield-2021": ["A velocity couplet can change between successive scans. Step through the loop instead of drawing a conclusion from a single frame.", "Keep Mayfield on the map, pause on the archived scan, then compare what adjacent frames show in the same spot."],
  "katrina-2005": ["A radar loop makes a band’s movement easier to judge than a single image. Pick one coastal point and leave the view fixed.", "Look at one coastal landmark beside the Katrina circulation. Step back and watch which bands approach that point."],
  "greensburg-2007": ["Reflectivity is a map of return strength. When tracking a feature, note its shape and direction as well as its brightest colors.", "Pause near Greensburg and identify a recognizable shape. Step back one scan and find the same shape again before estimating its motion."],
  "el-reno-2013": ["Track features across scans instead of treating one radar image as an exact tornado location. Radar samples a volume above the ground.", "Center El Reno and compare two nearby scans. Follow the storm-scale feature that persists as individual pixels change."],
  "rolling-fork-2023": ["Check the scan time before comparing fields. Two nearby radar images may show the storm at slightly different moments.", "Pause on the Rolling Fork archive and compare the times when switching products. Note any offset before comparing the returns."],
  "bridge-creek-moore-1999": ["Historical radar scans can have coarser detail than modern scans. Use shapes and changes you can follow across frames.", "Pause the 1999 archive near Bridge Creek. Find a broad, recognizable return and see if you can follow it toward Moore."],
};

export function radarEdition(day, used, winner, favor) {
  const slot = educationSlot(day, winner);
  if (slot) {
    const edition = editionId(slot.slug, slot.text);
    return used.has(edition) ? null : {...slot, edition};
  }
  if (!postDay(day) || new Date(day).getUTCDay() === 4 || +new Date(day) < PILOT_END) return null;
  const format = new Date(day).getUTCDay() === 6 ? "replay" : (favor || "tip");
  for (const entry of catalog.cases) {
    const text = FOLLOW_UPS[entry.slug]?.[format === "tip" ? 0 : 1];
    if (!text) continue;
    const edition = editionId(entry.slug, text);
    if (!used.has(edition)) return {id: `education-${day}-${entry.slug}`, day, slug: entry.slug, format, text, view: entry.view, edition};
  }
  return null;
}

function deskUrl(value) {
  if (typeof value !== "string") return null;
  try {
    const url = new URL(value, DESK);
    return url.origin === DESK && !url.username && !url.password && !url.search && !url.hash ? url.href : null;
  } catch {
    return null;
  }
}

export function nextDeskEdition(day, records, used, favorite) {
  const eligible = records.flatMap(record => {
    if (!record || !/^[a-z0-9-]+$/.test(record.id) || !["guide", "video"].includes(record.format)) return [];
    if (![record.title, record.description, record.alt].every(value => typeof value === "string" && value.trim())) return [];
    const landing = deskUrl(record.url);
    const media = deskUrl(record.image);
    if (!landing || !media) return [];
    const edition = editionId(`desk-${record.id}`, record.description);
    if (used.has(edition)) return [];
    return [{
      kind: "education", product: "stormdesk", id: `desk-${day}-${record.id}`, edition, slug: record.id, day,
      title: `StormDesk · ${record.title}`, body: record.description, alt: record.alt,
      format: record.format === "video" ? "tour" : "guide", landing, media, link: DESK_APP,
    }];
  });
  return eligible.find(item => item.format === favorite) ?? eligible[0] ?? null;
}

export function deskLanding(campaign, channel) {
  const url = new URL(campaign.landing);
  url.searchParams.set("from", channel);
  url.searchParams.set("slot", campaign.day);
  if (campaign.format === "release") url.searchParams.set("edition", "release");
  return url.href;
}

export function focusFormat(rows, targets, minimum = 1, supplemental = {}) {
  const ranked = targets.map(target => ({
    format: target.split("-").at(-1),
    clicks: rows.filter(row => (row.target === target && SOCIAL.includes(row.placement)) ||
      (Object.hasOwn(supplemental, target) && row.target === supplemental[target] && row.placement === "x"))
      .reduce((sum, row) => sum + Number(row.clicks), 0),
  })).sort((a, b) => b.clicks - a.clicks);
  if (ranked.reduce((sum, item) => sum + item.clicks, 0) < minimum || ranked[0].clicks === ranked[1].clicks) return null;
  return ranked[0].format;
}

// One serialized Actions job owns mutations. The branch stores public campaign copy and receipts only.
export async function readEditorialState(request, headers, repo) {
  const api = `https://api.github.com/repos/${repo}/contents/state`;
  const read = async file => {
    try {
      const data = await request(`${api}/${file}?ref=${BRANCH}`, {...headers, signal: AbortSignal.timeout(15000)});
      return {sha: data.sha, value: JSON.parse(Buffer.from(data.content, "base64").toString())};
    } catch (error) {
      if (error.status !== 404) throw error;
      return null;
    }
  };
  let current = await read("editions.json");
  const entries = current?.value ?? {};
  return {
    entries,
    async read(file) {
      return (await read(file))?.value;
    },
    async write(file, value) {
      const previous = file === "editions.json" ? current : await read(file);
      if (previous && JSON.stringify(previous.value) === JSON.stringify(value) && file !== "editions.json") return;
      const updated = await request(`${api}/${file}`, {
        method: "PUT", signal: AbortSignal.timeout(15000),
        headers: {...headers.headers, "content-type": "application/json"},
        body: JSON.stringify({branch: BRANCH, message: `Record campaign ${file}`, sha: previous?.sha,
          content: Buffer.from(JSON.stringify(value)).toString("base64")}),
      });
      if (file === "editions.json") current = {sha: updated.content.sha, value};
    },
  };
}
