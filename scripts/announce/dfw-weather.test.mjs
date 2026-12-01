import assert from "node:assert/strict";
import test from "node:test";
import {dfwMarketingAllowed, gatherDfwWeather} from "./dfw-weather.mjs";

const now = "2026-06-03T18:00:00Z";
const noWarningState = {};
const featureCollection = features => Response.json({type: "FeatureCollection", features});
const feature = properties => ({type: "Feature", properties});
const alertUrl = id => `https://api.weather.gov/alerts/urn:oid:2.49.0.1.840.0.${id}`;

function observation(time, textDescription = "Clear", kmh = null) {
  return feature({timestamp: `2026-06-03T${time}:00Z`, stationId: "KDFW", textDescription,
    windSpeed: {unitCode: "wmoUnit:km_h-1", value: 18.5},
    windGust: {unitCode: "wmoUnit:km_h-1", value: kmh}});
}

function warning(id, changes = {}) {
  return {...feature({status: "Actual", sender: "w-nws.webmaster@noaa.gov", messageType: "Alert",
    event: "Tornado Warning", severity: "Severe", senderName: "NWS Fort Worth TX", sent: "2026-06-03T17:35:00Z",
    effective: "2026-06-03T17:35:00Z", expires: "2026-06-03T19:15:00Z", ends: "2026-06-03T18:35:00Z",
    geocode: {SAME: ["048113", "048439", "048251"]},
    parameters: {VTEC: ["/O.NEW.KFWD.TO.W.0001.260603T1735Z-260603T1835Z/"],
      tornadoDamageThreat: ["CATASTROPHIC"]}, ...changes}), id: alertUrl(id), geometry: {type: "Polygon"}};
}

const report = {...feature({wfo: "FWD", state: "TX", county: "Dallas", typetext: "HAIL",
  valid: "2026-06-03T15:04:00Z", product_id: "202606031615-KFWD-NWUS54-LSRFWD"}),
  geometry: {type: "Point", coordinates: [-96.8, 32.8]}};
const archive = (...objects) => `<?xml version="1.0"?><ListBucketResult><IsTruncated>false</IsTruncated>${objects.map((name) =>
  `<Contents><Key>2026/06/03/KFWS/${name}</Key></Contents>`).join("")}</ListBucketResult>`;

function weather({active = [], history = [], observations = [], reports = [], listing = archive()} = {}) {
  return async value => {
    const url = new URL(value);
    switch (url.pathname) {
      case "/alerts/active": return active === null ? new Response("unavailable", {status: 503}) : featureCollection(active);
      case "/alerts": return featureCollection(history);
      case "/stations/KDFW/observations": return featureCollection(observations);
      case "/stations/KDAL/observations": return featureCollection([feature({...observation("17:50").properties, stationId: "KDAL"})]);
      case "/geojson/lsr.py": return featureCollection(reports);
      case "/proxy/unidata-nexrad-level2.s3.amazonaws.com/": return new Response(listing);
      default: throw new Error(`Unexpected fixture request ${url}`);
    }
  };
}

test("a new rain observation uses the latest reading and two prior dry readings", async () => {
  const observations = [observation("16:55"), observation("17:45", "Light Rain"), observation("17:30", "Mostly Cloudy")];
  const {candidates} = await gatherDfwWeather({now, fetchImpl: weather({observations})});
  assert.equal(candidates.length, 1);
  assert.equal(candidates[0].kind, "observation");
  assert.equal(candidates[0].group, "marketing");
  assert.match(candidates[0].text, /rain.*DFW International.*12:45 PM CDT/i);
  assert.match(candidates[0].text, /Open the DFW dashboard in StormDesk/);
  assert.match(candidates[0].text, /https:\/\/hookecho.io\/go\/dfw-observation\/x/);
  assert.equal(candidates[0].expiresAt, "2026-06-03T18:45:00.000Z");
  for (const input of [
    [observation("17:20", "Rain"), ...observations],
    [observation("17:00", "Rain"), observation("16:45"), observation("15:45")],
    [observation("17:45", "Rain"), observation("17:30", "Fog"), observation("16:55", "Unknown")],
  ]) assert.deepEqual((await gatherDfwWeather({now, fetchImpl: weather({observations: input})})).candidates, []);
});

test("35 mph gust trigger requires a previous subthreshold reading and compares unrounded data", async () => {
  const candidates = async (latest, previous) => (await gatherDfwWeather({now, fetchImpl: weather({observations: [
    observation("17:45", "Cloudy", latest), observation("17:30", "Cloudy", previous),
  ]})})).candidates;
  assert.match((await candidates(57, 55))[0].text, /35 mph gust/i);
  assert.match((await candidates(60, null))[0].text, /37 mph gust/i);
  assert.deepEqual(await candidates(56, 54), []);
  assert.deepEqual(await candidates(60, 58), []);
});

test("an active NWS emergency uses official counties and event end, and suppresses weather marketing", async () => {
  const active = [warning("0123.001.1")];
  const observations = [observation("17:45", "Rain"), observation("17:30"), observation("16:55")];
  const result = await gatherDfwWeather({now, state: noWarningState, fetchImpl: weather({active, observations, reports: [report]})});
  assert.equal(result.activeEmergency, true);
  assert.equal(result.warningsAvailable, true);
  assert.equal(result.candidates.length, 1);
  const [candidate] = result.candidates;
  assert.equal(candidate.kind, "warning");
  assert.equal(candidate.group, "emergency");
  assert.equal(candidate.expiresAt, "2026-06-03T18:35:00.000Z");
  assert.match(candidate.text, /NWS Fort Worth TX.*Tornado Emergency.*Dallas and Tarrant counties.*1:35 PM CDT/);
  assert.match(candidate.text, /Automated relay/);
  assert(candidate.text.endsWith(alertUrl("0123.001.1")));
  assert.doesNotMatch(candidate.text, /HookEcho|Johnson|hookecho\.io/);
});

test("warning candidates dedupe CAP revisions with no material change and announce newly effective corrections", async () => {
  const original = warning("0123.001.1");
  const initial = (await gatherDfwWeather({now, fetchImpl: weather({active: [original]})})).candidates[0];
  const state = {sharedWarnings: {[initial.warning.key]: initial.warning}};
  const revised = warning("0123.002.1", {messageType: "Update", sent: "2026-06-03T17:45:00Z",
    references: [{"@id": original.id}]});
  const unchanged = await gatherDfwWeather({now, state, fetchImpl: weather({active: [revised]})});
  assert.equal(unchanged.activeEmergency, true);
  assert.deepEqual(unchanged.candidates, []);
  const changed = warning("0123.003.1", {...revised.properties, sent: "2026-06-03T17:55:00Z",
    ends: "2026-06-03T18:45:00Z", geocode: {UGC: ["TXC113"]}});
  const update = (await gatherDfwWeather({now, state, fetchImpl: weather({active: [changed]})})).candidates[0];
  assert.equal(update.kind, "warning-update");
  assert.equal(update.warning.key, initial.warning.key);
  assert.notEqual(update.id, initial.id);
  assert.match(update.text, /Dallas County.*1:45 PM CDT/);
  assert.doesNotMatch(update.text, /Tarrant/);
});

test("the newest CAP revision can remove emergency status", async () => {
  const initial = warning("0123.001.1");
  const [posted] = (await gatherDfwWeather({now, fetchImpl: weather({active: [initial]})})).candidates;
  const downgrade = warning("0123.002.1", {messageType: "Update", sent: "2026-06-03T17:55:00Z",
    references: [{"@id": initial.id}], parameters: {VTEC: ["/O.CON.KFWD.TO.W.0001.000000T0000Z-260603T1835Z/"]}});
  const result = await gatherDfwWeather({now, state: {sharedWarnings: {[posted.warning.key]: posted.warning}},
    fetchImpl: weather({active: [initial, downgrade]})});
  assert.equal(result.activeEmergency, false);
  assert.equal(result.candidates[0]?.kind, "warning-update");
  assert.match(result.candidates[0].text, /Tornado Warning/);
  assert(result.candidates[0].text.endsWith(downgrade.id));
});

test("same-ETN CAP segments retain independent emergency coverage", async () => {
  const dallas = warning("0123.001.1", {geocode: {SAME: ["048113"]}});
  const tarrant = warning("0123.001.2", {geocode: {SAME: ["048439"]}, parameters: {VTEC: dallas.properties.parameters.VTEC}});
  for (const active of [[tarrant, dallas], [dallas, tarrant]]) {
    const fetchImpl = weather({active, observations: [observation("17:45", "Rain"), observation("17:30"), observation("16:55")]});
    const result = await gatherDfwWeather({now, fetchImpl});
    assert.equal(result.activeEmergency, true);
    assert.equal(await dfwMarketingAllowed(fetchImpl, now, "observation"), false);
    assert.deepEqual(result.candidates.map(candidate => candidate.warning?.counties), [["Dallas"]]);
    assert(result.candidates[0].text.endsWith(dallas.id));
  }

  const [dallasPost] = (await gatherDfwWeather({now, fetchImpl: weather({active: [dallas]})})).candidates;
  const state = {sharedWarnings: {[dallasPost.warning.key]: dallasPost.warning}};
  const result = await gatherDfwWeather({now, state, fetchImpl: weather({active: [dallas, warning("0123.002.2", {
    geocode: {SAME: ["048439"]}, sent: "2026-06-03T17:50:00Z", references: [{"@id": dallas.id}],
  })]})});
  assert.equal(result.activeEmergency, true);
  assert.equal(result.candidates[0]?.kind, "warning");
  assert.notEqual(result.candidates[0]?.warning.key, dallasPost.warning.key);
  assert.deepEqual(result.candidates[0]?.warning.counties, ["Tarrant"]);
});

test("a referenced Tarrant-only update preserves the Dallas portion of an older warning", async () => {
  const older = warning("0123.001.1");
  const tarrant = warning("0123.002.1", {messageType: "Update", sent: "2026-06-03T17:50:00Z",
    geocode: {SAME: ["048439"]}, references: [{"@id": older.id}], parameters: {VTEC: older.properties.parameters.VTEC}});
  const fetchImpl = weather({active: [older, tarrant]});
  const result = await gatherDfwWeather({now, fetchImpl});
  assert.equal(result.activeEmergency, true);
  assert.equal(await dfwMarketingAllowed(fetchImpl, now, "observation"), false);
  assert.deepEqual(result.candidates.map(candidate => candidate.warning?.counties), [["Dallas"]]);

  const [posted] = (await gatherDfwWeather({now, fetchImpl: weather({active: [older]})})).candidates;
  const state = {sharedWarnings: {[posted.warning.key]: posted.warning}};
  const update = await gatherDfwWeather({now, fetchImpl, state});
  assert.deepEqual(update.candidates.map(candidate => [candidate.kind, candidate.warning?.counties]), [["warning-update", ["Dallas"]]]);
});

test("only an official cancellation for a previously shared warning is relayed", async () => {
  const original = warning("0123.001.1");
  const initial = (await gatherDfwWeather({now, fetchImpl: weather({active: [original]})})).candidates[0];
  const state = {sharedWarnings: {[initial.warning.key]: initial.warning}};
  const cancelled = warning("0123.009.1", {messageType: "Cancel", sent: "2026-06-03T17:55:00Z",
    references: [{"@id": original.id}], parameters: {VTEC: ["/O.CAN.KFWD.TO.W.0001.260603T1735Z-260603T1835Z/"]}});
  assert.deepEqual((await gatherDfwWeather({now, fetchImpl: weather({history: [cancelled]})})).candidates, []);
  assert.deepEqual((await gatherDfwWeather({now, state, fetchImpl: weather()})).candidates, []);
  const result = await gatherDfwWeather({now, state, fetchImpl: weather({active: [original], history: [cancelled]})});
  assert.equal(result.activeEmergency, false);
  assert.equal(result.candidates.length, 1);
  assert.equal(result.candidates[0].kind, "warning-cancel");
  assert.match(result.candidates[0].text, /NWS.*cancelled.*Dallas and Tarrant counties/i);
  assert(result.candidates[0].text.endsWith(cancelled.id));
});

test("ordinary local warnings block post-event reports and active feed failures block all marketing", async () => {
  const active = [warning("0123.002.1", {parameters: {}})];
  const options = {now, verifyArchive: async () => true};
  const result = await gatherDfwWeather({...options, fetchImpl: weather({active, reports: [report]})});
  assert.equal(result.activeEmergency, false);
  assert.deepEqual(result.candidates, []);
  const failed = await gatherDfwWeather({...options, fetchImpl: weather({active: null, reports: [report],
    observations: [observation("17:45", "Rain"), observation("17:30"), observation("16:55")]})});
  assert.equal(failed.warningsAvailable, false);
  assert.deepEqual(failed.candidates, []);
});

test("send-time checks close marketing when warnings cannot be verified", async () => {
  assert.equal(await dfwMarketingAllowed(weather(), now), true);
  assert.equal(await dfwMarketingAllowed(weather({active: null}), now), false);
  const emergency = weather({active: [warning("0123.001.1")]});
  assert.equal(await dfwMarketingAllowed(emergency, now, "observation"), false);
  const localWarning = weather({active: [warning("0123.001.1", {parameters: {}})]});
  assert.equal(await dfwMarketingAllowed(localWarning, now), false);
  assert.equal(await dfwMarketingAllowed(localWarning, now, "observation"), true);
});

test("use a real nearest KFWS volume and require a verified mobile archive before queuing a report", async () => {
  const fetchImpl = weather({reports: [report], listing: archive(
    "KFWS20260603_150359_V06_MDM", "KFWS20260603_150310_V06", "KFWS20260603_150451_V06",
  )});
  const outcome = await gatherDfwWeather({now, fetchImpl, verifyArchive: async ({link, station, exactArchive}) =>
    link === "https://app.hookecho.io/#goto=KFWS,-96.8,32.8,8,2026-06-03T15:03:10.000Z,REF" &&
      station === "KFWS" && exactArchive === "KFWS20260603_150310_V06"});
  assert.equal(outcome.candidates.length, 1);
  const [candidate] = outcome.candidates;
  assert.equal(candidate.kind, "report");
  assert.equal(candidate.eventAt, "2026-06-03T15:04:00.000Z");
  assert.match(candidate.text, /NWS Fort Worth.*hail.*Dallas County/i);
  assert.match(candidate.text, /preliminary/i);
  assert.match(candidate.text, /scan=2026-06-03T15%3A03%3A10.000Z&lon=-96.8&lat=32.8/);
  for (const verifyArchive of [async () => false, async () => { throw new Error("mobile failure"); }]) {
    assert.deepEqual((await gatherDfwWeather({now, fetchImpl, verifyArchive})).candidates, []);
  }
  const outside = weather({reports: [report], listing: archive("KFWS20260603_145359_V06")});
  assert.deepEqual((await gatherDfwWeather({now, fetchImpl: outside, verifyArchive: async () => true})).candidates, []);
});

test("successfully gathered real observation inputs are tracked separately from triggers", async () => {
  const ok = await gatherDfwWeather({now, fetchImpl: weather({observations: [observation("17:45")]})});
  assert.equal(ok.observationsAvailable, true);
  assert.deepEqual(ok.candidates, []);
  assert.equal((await gatherDfwWeather({now, fetchImpl: weather()})).observationsAvailable, false);
  const missing = await gatherDfwWeather({now, fetchImpl: async (url) => {
    if (new URL(url).pathname.startsWith("/stations/KDAL")) return new Response(null, {status: 503});
    return weather()(url);
  }});
  assert.equal(missing.observationsAvailable, false);
});

test("durable state suppresses a published candidate and a second report from the same storm", async () => {
  const sameStorm = {...report, properties: {...report.properties, valid: "2026-06-03T15:06:00Z"}};
  const listing = archive("KFWS20260603_150451_V06");
  const [posted] = (await gatherDfwWeather({now, fetchImpl: weather({reports: [report], listing}), verifyArchive: async () => true})).candidates;
  const state = {entries: {[posted.id]: {...posted, status: "sent"}}};
  const result = await gatherDfwWeather({now, state, fetchImpl: weather({reports: [report, sameStorm], listing}),
    verifyArchive: async () => true});
  assert.deepEqual(result.candidates, []);
});
