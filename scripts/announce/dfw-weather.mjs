import {execFile} from "node:child_process";
import {createHash} from "node:crypto";
import {mkdtemp, rm, writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {promisify} from "node:util";
import {archiveLink} from "../../site/src/data/archive-link.mjs";

const NWS = "https://api.weather.gov";
const SITE = "https://hookecho.io";
const APP = "https://app.hookecho.io";
const HOUR = 3600000;
const DAY = 24 * HOUR;
const TEN_MINUTES = 600000;
const counties = [
  ["Dallas", "048113", "TXC113", "TXZ119"],
  ["Tarrant", "048439", "TXC439", "TXZ118"],
  ["Collin", "048085", "TXC085", "TXZ104"],
  ["Denton", "048121", "TXC121", "TXZ103"],
];
const zones = counties.flatMap(([, , ...zoneIds]) => zoneIds).join(",");
const centralTime = new Intl.DateTimeFormat("en-US", {timeZone: "America/Chicago",
  hour: "numeric", minute: "2-digit", timeZoneName: "short"});
const centralDay = new Intl.DateTimeFormat("en-US", {timeZone: "America/Chicago", month: "short", day: "numeric"});
const joined = new Intl.ListFormat("en-US", {type: "conjunction"});
const replayCheck = fileURLToPath(new URL("check-replay.cjs", import.meta.url));
const exec = promisify(execFile);
const iso = time => new Date(time).toISOString();
const digest = parts => createHash("sha256").update(JSON.stringify(parts)).digest("hex").slice(0, 24);
const publicAlertUrl = url => /^https:\/\/api\.weather\.gov\/alerts\/urn:oid:[0-9a-f.]+$/.test(url || "");

async function request(fetchImpl, url) {
  const response = await fetchImpl(url, {redirect: "error", headers: {"User-Agent": `HookEcho DFW Weather (${SITE})`,
    "Cache-Control": "no-cache"}, signal: AbortSignal.timeout(15000)});
  if (!response.ok) throw new Error(`${new URL(url).hostname} HTTP ${response.status}`);
  return response;
}

async function features(fetchImpl, url) {
  const data = await (await request(fetchImpl, url)).json();
  if (data?.type !== "FeatureCollection" || !Array.isArray(data.features)) throw new Error("Invalid weather feed");
  return data;
}

function textTime(at, now) {
  const time = centralTime.format(at);
  return centralDay.format(at) === centralDay.format(now) ? time : `${centralDay.format(at)} at ${time}`;
}

function countyNames(names) {
  return `${joined.format(names)} ${names.length === 1 ? "County" : "counties"}`;
}

function affectedCounties(properties) {
  const same = new Set(properties.geocode?.SAME ?? []);
  const ugc = new Set(properties.geocode?.UGC ?? []);
  return counties.filter(([, fips, county, zone]) => same.has(fips) || ugc.has(county) || ugc.has(zone))
    .map(([name]) => name);
}

function alertRecord(feature) {
  const p = feature?.properties;
  const source = [feature?.id, p?.["@id"]].find(publicAlertUrl);
  if (!p || !source || p.status !== "Actual" || p.sender !== "w-nws.webmaster@noaa.gov" ||
      !["Alert", "Update", "Cancel"].includes(p.messageType) || !/ (Warning|Emergency)$/.test(p.event)) return null;
  const sent = Date.parse(p.sent);
  if (!Number.isFinite(sent)) return null;
  const ends = Date.parse(p.ends ?? p.expires);
  const references = (p.references ?? []).map(entry => entry["@id"] || `${NWS}/alerts/${entry.identifier}`)
    .filter(publicAlertUrl);
  const vtec = p.parameters?.VTEC?.[0]?.match(/^\/O\.([A-Z]{3})\.([A-Z]{4}\.[A-Z]{2}\.[A-Z]\.[0-9]{4})\.(\d{2})\d{4}T\d{4}Z-\d{6}T\d{4}Z\/$/);
  const root = [...references].at(-1) || source;
  const year = vtec?.[3] && vtec[3] !== "00" ? vtec[3] : iso(sent).slice(2, 4);
  const event = p.event;
  const emergency = ["Tornado", "Flash Flood"].find(prefix => event === `${prefix} Emergency` ||
    (event === `${prefix} Warning` && (p.parameters?.[prefix === "Tornado" ? "tornadoDamageThreat" : "flashFloodDamageThreat"]
      ?.includes("CATASTROPHIC") || [p.headline, ...(p.parameters?.NWSheadline ?? [])]
        .some(text => new RegExp(`\\b${prefix} Emergency\\b`, "i").test(text)))));
  const label = emergency ? `${emergency} Emergency` : event;
  const changedSource = p.parameters?.tornadoDetection?.includes("OBSERVED") ? "NWS reports an observed tornado." : "";
  const office = /^NWS [A-Za-z .-]{2,40}$/.test(p.senderName) ? p.senderName : "NWS Fort Worth";
  return {key: vtec ? `${year}:${vtec[2]}` : root, source, references, event, label, office, sent, ends,
    effective: Date.parse(p.effective ?? p.sent), messageExpires: Date.parse(p.expires),
    severity: p.severity, qualifying: Boolean(emergency) || p.severity === "Extreme",
    action: p.messageType === "Cancel" || vtec?.[1] === "CAN" ? "cancelled" : vtec?.[1] === "UPG" ? "ended" : "active",
    counties: affectedCounties(p), partial: ["Polygon", "MultiPolygon"].includes(feature.geometry?.type), changedSource};
}

function sharedKey(record, shared) {
  const entries = Object.entries(shared);
  const match = entries.find(([, previous]) => record.source === previous.source) ||
    entries.find(([, previous]) => record.references.includes(previous.source) && overlaps(record, previous));
  const segmentRoot = record.references.at(-1) || record.source;
  return match?.[0] ?? `${record.key}:${digest([segmentRoot, record.counties])}`;
}

const overlaps = (first, second) => first.counties.some(name => second.counties.includes(name));
const covers = (first, second) => second.counties.every(name => first.counties.includes(name));

function warningCandidate(record, previous, now, action) {
  const ended = action !== "active";
  const names = ended ? previous.counties : record.counties;
  const expiresAt = iso(ended ? record.sent + 2 * HOUR : record.ends);
  const warning = {key: record.key, action, counties: names, expiresAt, event: record.event, label: record.label,
    severity: record.severity, source: record.source, office: record.office, sentAt: iso(record.sent), references: record.references,
    partial: record.partial, changedSource: record.changedSource};
  if (previous && Date.parse(previous.sentAt) >= record.sent && previous.source !== record.source) return null;
  const materialFields = ({action, counties, event, label, expiresAt, partial, changedSource, severity}) =>
    [action, counties, event, label, action === "active" ? expiresAt : null, partial, changedSource, severity];
  const fingerprint = materialFields(warning);
  if (previous && JSON.stringify(materialFields(previous)) === JSON.stringify(fingerprint)) return null;
  const area = countyNames(names);
  const prefix = `${record.office}${previous ? " update" : ""} · `;
  const severityNote = previous && previous.severity !== record.severity &&
    ["Extreme", "Severe", "Moderate", "Minor"].includes(record.severity) ? ` NWS severity is now ${record.severity}.` : "";
  const text = action === "cancelled" ? `${record.office} cancelled the ${previous.event} for ${area}, TX, at ${textTime(record.sent, now)}.` :
    action === "removed" ? `${prefix}${area}, TX, ${names.length === 1 ? "is" : "are"} no longer included in the ${previous.event} as of ${textTime(record.sent, now)}.` :
      `${prefix}${record.label} for ${record.partial ? "parts of " : ""}${area}, TX, until ${textTime(record.ends, now)}.${severityNote} ${record.changedSource}`.trim();
  const kind = ended ? (action === "cancelled" ? "warning-cancel" : "warning-update") : previous ? "warning-update" : "warning";
  return {id: `dfw-warning-${digest([record.key, record.source, fingerprint])}`, group: "emergency", kind,
    text: `Automated relay · ${text}\n${record.source}`, expiresAt, warning};
}

function warnings(active, history, shared, now) {
  const activeRecords = active.map(alertRecord).filter(record => record && record.sent <= now && record.effective <= now);
  const recent = [...activeRecords, ...history.map(alertRecord)]
    .filter(record => record && record.sent <= now && record.effective <= now && now - record.sent < 2 * HOUR)
    .sort((a, b) => b.sent - a.sent);
  // An ETN can span several CAP segments. A referenced revision supersedes only the counties it covers.
  const current = activeRecords.filter(record => record.action === "active" && record.counties.length &&
    record.ends > now && record.messageExpires > now).map(record => {
    const revised = activeRecords.filter(next => next.action === "active" && next.sent >= record.sent &&
      next.references.includes(record.source));
    const cancelled = recent.filter(next => next.action === "cancelled" && next.sent > record.sent &&
      next.references.includes(record.source));
    const uncovered = record.counties.filter(name => ![...revised, ...cancelled].some(next => next.counties.includes(name)));
    return {...record, counties: uncovered};
  }).filter(record => record.counties.length);
  const candidates = [];
  const byKey = new Map();
  for (const record of current) {
    const candidateKey = sharedKey(record, shared);
    const sharedSource = shared[candidateKey]?.source;
    const split = sharedSource && sharedSource !== record.source && current.some(other => other.source === sharedSource);
    const key = split ? sharedKey(record, {}) : candidateKey;
    const other = byKey.get(key);
    if (!other || record.sent > other.sent || record.references.includes(other.source)) {
      byKey.set(key, {...record, key});
    }
  }
  for (const [key, record] of byKey) {
    if (!record.qualifying && !shared[key]) continue;
    const next = warningCandidate(record, shared[key], now, "active");
    if (next) candidates.push(next);
  }
  for (const [key, previous] of Object.entries(shared)) {
    if (byKey.has(key) || previous.action !== "active") continue;
    const record = recent.find(item => item.references.includes(previous.source) && item.sent > Date.parse(previous.sentAt) &&
      ((item.action === "cancelled" && covers(item, previous)) || (item.action === "active" && !item.counties.length)));
    if (!record) continue;
    const next = warningCandidate({...record, key}, previous, now, record.action === "cancelled" ? "cancelled" : "removed");
    if (next) candidates.push(next);
  }
  return {candidates, activeEmergency: current.some(record => record.qualifying), activeWarning: current.length > 0};
}

async function activeWarnings(fetchImpl) {
  const data = await features(fetchImpl, `${NWS}/alerts/active?status=actual&zone=${zones}`);
  return data.features;
}

export async function dfwMarketingAllowed(fetchImpl = fetch, now = Date.now(), kind = "report") {
  try {
    const time = +new Date(now);
    if (!Number.isFinite(time)) return false;
    const active = await activeWarnings(fetchImpl);
    const {activeEmergency, activeWarning} = warnings(active, [], {}, time);
    return !activeEmergency && (kind !== "report" || !activeWarning);
  } catch {
    return false;
  }
}

async function recentWarnings(fetchImpl, now) {
  const start = iso(now - 2 * HOUR);
  let url = `${NWS}/alerts?status=actual&area=TX&start=${start}&limit=500`;
  const history = [];
  for (let page = 0; page < 5; page++) {
    const data = await features(fetchImpl, url);
    history.push(...data.features);
    url = data.pagination?.next;
    if (!url) return history;
    if (new URL(url).origin !== NWS || new URL(url).pathname !== "/alerts") throw new Error("Invalid NWS pagination");
  }
  throw new Error("Incomplete NWS warning history");
}

function wetness(observation) {
  const text = observation.textDescription ?? "";
  if (/\brain\b/i.test(text) || observation.presentWeather?.some(({weather}) => /^rain$/i.test(weather))) return "rain";
  if (!observation.presentWeather?.length &&
      /^(?:Clear|Fair|Sunny|Cloudy|Overcast|(?:Mostly|Partly|Partially) (?:Clear|Sunny|Cloudy)|A Few Clouds)(?: and (?:Breezy|Windy))?$/i.test(text)) return "dry";
  return "unknown";
}

function mph(quantity) {
  if (!Number.isFinite(quantity?.value) || quantity.value < 0) return NaN;
  const factor = {"wmoUnit:km_h-1": 1 / 1.609344, "wmoUnit:m_s-1": 3600 / 1609.344, "wmoUnit:kt": 1.150779448}[quantity.unitCode];
  return quantity.value * factor;
}

async function stationCandidate(fetchImpl, station, airport, now) {
  const data = await features(fetchImpl, `${NWS}/stations/${station}/observations?limit=8`);
  const rows = data.features.map(({properties}) => ({...properties, time: Date.parse(properties?.timestamp)}))
    .filter(row => row.stationId === station && row.time <= now && row.time > now - 3 * HOUR)
    .sort((first, second) => second.time - first.time);
  const [latest, previous, earlier] = [...new Map(rows.toReversed().map(row => [row.time, row])).values()].reverse();
  const available = Boolean(latest && now - latest.time < HOUR);
  if (!available || !previous) return {available};
  const rain = earlier && wetness(latest) === "rain" && [previous, earlier].every(row => wetness(row) === "dry");
  const gust = mph(latest.windGust);
  const earlierGust = mph(previous.windGust?.value === null ? previous.windSpeed : previous.windGust);
  const threshold = gust >= 35 && earlierGust < 35;
  if (!rain && !threshold) return {available};
  const what = joined.format([rain && "rain", threshold && `a ${Math.round(gust)} mph gust`].filter(Boolean));
  return {available, candidate: {id: `dfw-observation-${station}-${latest.time}`, group: "marketing", kind: "observation",
    text: `NOAA observed ${what} at ${airport} (${station}) at ${textTime(latest.time, now)}. Open the DFW dashboard in StormDesk.\n${SITE}/go/dfw-observation/x`,
    expiresAt: iso(latest.time + HOUR)}};
}

const stormTypes = new Map([["TORNADO", "a tornado"], ["FUNNEL CLOUD", "a funnel cloud"], ["HAIL", "hail"],
  ["TSTM WND GST", "a thunderstorm wind gust"], ["TSTM WND DMG", "thunderstorm wind damage"],
  ["FLASH FLOOD", "flash flooding"], ["FLOOD", "flooding"], ["HEAVY RAIN", "heavy rain"]]);

function stormReport(feature, now) {
  const p = feature.properties;
  const time = Date.parse(p?.valid);
  const type = stormTypes.get(p?.typetext);
  const county = counties.find(([name]) => name.toUpperCase() === p?.county?.toUpperCase())?.[0];
  const [lon, lat] = feature.geometry?.coordinates ?? [];
  if (!type || !county || p.state !== "TX" || p.wfo !== "FWD" || !/^\d{12}-KFWD-NWUS\d\d-LSRFWD$/.test(p.product_id ?? "") ||
      !(now - time >= HOUR && now - time < DAY) || feature.geometry?.type !== "Point" ||
      !Number.isFinite(lon) || lon < -98 || lon > -96 || !Number.isFinite(lat) || lat < 32.4 || lat > 33.5) return null;
  return {id: `dfw-report-${digest([time, county, type, lon, lat])}`, group: "marketing", kind: "report",
    stormKey: `dfw-storm-${Math.floor(time / (6 * HOUR))}`, eventAt: iso(time), county,
    expiresAt: iso(time + DAY), time, type, lon, lat};
}

async function archiveVolumes(fetchImpl, day) {
  const prefix = `${day.replaceAll("-", "/")}/KFWS`;
  const xml = await (await request(fetchImpl,
    `${APP}/proxy/unidata-nexrad-level2.s3.amazonaws.com/?list-type=2&prefix=${encodeURIComponent(prefix)}`)).text();
  if (!xml.includes("<ListBucketResult") || !xml.includes("<IsTruncated>false</IsTruncated>")) throw new Error("Incomplete archive index");
  return Array.from(xml.matchAll(/<Key>(\d{4}\/\d{2}\/\d{2})\/KFWS\/(KFWS\d{8}_(\d{2})(\d{2})(\d{2})_V\d{2}(?:\.gz)?)<\/Key>/g),
    ([, ymd, object, hour, minute, second]) => ({object, scan: Date.parse(`${ymd.replaceAll("/", "-")}T${hour}:${minute}:${second}Z`)}));
}

async function verifyMobileArchive(campaign) {
  const directory = await mkdtemp(join(tmpdir(), "hookecho-dfw-replay-"));
  try {
    const file = join(directory, "campaign.json");
    await writeFile(file, JSON.stringify(campaign));
    await exec(process.execPath, [replayCheck, file], {timeout: 180000});
    return true;
  } finally {
    await rm(directory, {recursive: true, force: true});
  }
}

async function reportCandidate(fetchImpl, now, verifyArchive, skipCandidate) {
  const params = new URLSearchParams({wfos: "FWD", sts: iso(now - DAY), ets: iso(now)});
  const data = await features(fetchImpl, `https://mesonet.agron.iastate.edu/geojson/lsr.py?${params}`);
  const reports = data.features.map(feature => stormReport(feature, now)).filter(report => report && !skipCandidate(report))
    .sort((first, second) => second.time - first.time || first.id.localeCompare(second.id));
  const listings = new Map();
  for (const {time, lon, lat, type, ...report} of reports) {
    const days = new Set([time - TEN_MINUTES, time + TEN_MINUTES].map(value => iso(value).slice(0, 10)));
    for (const day of days) if (!listings.has(day)) listings.set(day, archiveVolumes(fetchImpl, day));
    const volumes = (await Promise.all([...days].map(day => listings.get(day)))).flat();
    const closest = volumes.filter(({scan}) => Math.abs(scan - time) <= TEN_MINUTES)
      .sort((a, b) => Math.abs(a.scan - time) - Math.abs(b.scan - time) || a.scan - b.scan)[0];
    if (!closest) continue;
    const scan = iso(closest.scan);
    const link = archiveLink({site: "KFWS", lon, lat, zoom: 8, at: scan, extras: ["REF"]});
    if (!await verifyArchive({link, station: "KFWS", exactArchive: closest.object})) return null;
    const cta = `${SITE}/go/dfw-replay/x?${new URLSearchParams({scan, lon, lat})}`;
    return {...report, archive: link,
      text: `NWS Fort Worth preliminary report of ${type} in ${report.county} County on ${centralDay.format(time)} at ${centralTime.format(time)}. View the nearby KFWS radar scan from ${centralTime.format(closest.scan)} in HookEcho.\n${cta}`};
  }
  return null;
}

export async function gatherDfwWeather({now = new Date(), state = {}, fetchImpl = fetch, verifyArchive = verifyMobileArchive,
  skipCandidate = () => false} = {}) {
  const time = +new Date(now);
  if (!Number.isFinite(time)) throw new Error("Invalid DFW weather evaluation time");
  const shared = state.sharedWarnings ?? {};
  const entries = state.entries ?? {};
  const pendingOrSent = Object.values(entries).filter(item => ["reserved", "accepted", "sent"].includes(item.status));
  const skip = candidate => {
    const entry = entries[candidate.id];
    if (entry && !(entry.status === "failed" && entry.attempts < 2)) return true;
    return skipCandidate(candidate) || (candidate.kind === "report" && pendingOrSent.some(item => item.kind === "report" &&
      (item.stormKey === candidate.stormKey || Math.abs(Date.parse(item.eventAt) - Date.parse(candidate.eventAt)) < 4 * HOUR)));
  };
  const needsHistory = Object.values(shared).some(item => item.action === "active" && Date.parse(item.expiresAt) > time - 2 * HOUR);
  const observations = Promise.allSettled([
    stationCandidate(fetchImpl, "KDFW", "DFW International Airport", time),
    stationCandidate(fetchImpl, "KDAL", "Dallas Love Field", time),
  ]);
  const [active, history] = await Promise.allSettled([
    activeWarnings(fetchImpl), needsHistory ? recentWarnings(fetchImpl, time) : [],
  ]);
  const readings = await observations;
  const observationsAvailable = readings.every(row => row.status === "fulfilled" && row.value.available);
  if (active.status !== "fulfilled") return {candidates: [], activeEmergency: false, warningsAvailable: false, observationsAvailable};
  const {candidates, activeEmergency, activeWarning} = warnings(active.value, history.value ?? [], shared, time);
  const warningsAvailable = history.status === "fulfilled";
  if (activeEmergency || !warningsAvailable || candidates.length) {
    return {candidates: candidates.filter(candidate => !skip(candidate)), activeEmergency, warningsAvailable, observationsAvailable};
  }

  const marketing = readings.flatMap(row => row.status === "fulfilled" && row.value.candidate && !skip(row.value.candidate)
    ? [row.value.candidate] : []);
  if (!activeWarning) {
    const report = await reportCandidate(fetchImpl, time, verifyArchive, skip).catch(() => null);
    if (report) marketing.push(report);
  }
  return {candidates: marketing, activeEmergency, warningsAvailable, observationsAvailable};
}
