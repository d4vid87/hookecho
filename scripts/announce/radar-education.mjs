import catalog from "../../site/src/data/radar-education.json" with { type: "json" };

const DAY = 86400000;

export function educationSlot(value, winner) {
  const date = new Date(value);
  const day = date.toISOString().slice(0, 10);
  const elapsed = (Date.parse(day) - Date.parse(catalog.start)) / DAY;
  const entry = catalog.cases[Math.floor(elapsed / 7)];
  const weekday = date.getUTCDay();
  if (!entry || ![2, 6].includes(weekday)) return null;

  let format = weekday === 2 ? "tip" : "replay";
  let text = entry[format];
  // Reallocate one of the eight second-month slots to a winner once the pilot reaches its goal.
  if (elapsed === 28 && winner === "replay") {
    format = "replay";
    text = entry.alternateReplay;
  } else if (elapsed === 32 && winner === "tip") {
    format = "tip";
    text = entry.alternateTip;
  }

  return {id: `education-${day}-${entry.slug}`, slug: entry.slug, day, format, text, view: entry.view};
}

export function educationCampaign(slot, record) {
  const label = `Archive · ${record.station} · ${record.date}`;
  return {
    ...slot,
    kind: "education",
    product: "hookecho",
    title: label,
    body: slot.text,
    alt: `${label}. HookEcho capture of ${slot.view}.`,
    media: record.media,
    link: record.link,
    station: record.station,
  };
}

export function educationWinner(rows) {
  const count = target => rows.filter(row => row.target === target && ["bluesky", "mastodon"].includes(row.placement)).reduce((sum, row) => sum + Number(row.clicks), 0);
  const tips = count("education-tip");
  const replays = count("education-replay");
  if (tips + replays < 40 || tips === replays) return null;
  return tips > replays ? "tip" : "replay";
}

export function educationLink(campaign, channel) {
  return `https://hookecho.io/go/education-${campaign.format}/${channel}/${campaign.slug}?slot=${campaign.day}`;
}

export function educationText(campaign, channel) {
  const text = `${campaign.title}\n\n${campaign.body}\n\nOpen in HookEcho ${educationLink(campaign, channel)}`;
  if ([...text].length > 300) throw new Error("Education post exceeds 300 characters");
  return text;
}

export const PILOT_START = Date.parse(catalog.start);
export const PILOT_END = PILOT_START + 28 * DAY;

export async function radarClicks(from, to) {
  const {CLOUDFLARE_ACCOUNT_ID, CLOUDFLARE_API_TOKEN} = process.env;
  if (!CLOUDFLARE_ACCOUNT_ID || !CLOUDFLARE_API_TOKEN) throw new Error("CTA analytics unavailable");
  const boundary = (time) => new Date(time).toISOString().slice(0, 19).replace("T", " ");
  const sql = `SELECT blob1 AS target, blob2 AS placement, SUM(double1 * _sample_interval) AS clicks
    FROM hookecho_cta
    WHERE timestamp >= toDateTime('${boundary(from)}') AND timestamp < toDateTime('${boundary(to)}')
      AND (blob1 IN ('web', 'education-tip', 'education-replay', 'editorial-release') OR blob1 LIKE 'desk-%' OR blob1 LIKE 'dfw-%')
    GROUP BY target, placement`;
  const response = await fetch(`https://api.cloudflare.com/client/v4/accounts/${CLOUDFLARE_ACCOUNT_ID}/analytics_engine/sql`, {
    method: "POST",
    headers: {authorization: `Bearer ${CLOUDFLARE_API_TOKEN}`, "content-type": "text/plain"},
    body: sql,
    signal: AbortSignal.timeout(15000),
  });
  if (!response.ok) throw new Error(`CTA analytics returned ${response.status}`);
  return (await response.json()).data || [];
}
