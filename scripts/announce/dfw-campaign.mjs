const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const RETENTION = 45 * DAY;
export const DFW_STATE_FILE = "dfw-weather.json";

function correction(entry) {
  return entry.kind === "warning-update" || entry.kind === "warning-cancel";
}

function safePostLink(link) {
  return /^https:\/\/(?:www\.)?(?:x|twitter)\.com\/[A-Za-z0-9_]+\/status\/\d+$/.test(link ?? "");
}

export async function runDfwCampaign({
  now = new Date(), clock = () => now, mode, load, save, gather, connect, canMarket = async () => true,
}) {
  const state = await load() ?? {};
  state.days ??= {};
  state.entries ??= {};
  state.sharedWarnings ??= {};
  const day = now.toISOString().slice(0, 10);
  const previousDays = Object.keys(state.days).filter(date => date < day && Date.parse(date) >= +now - 21 * DAY);
  const ready = previousDays.length >= 7;
  let result = await gather({now, state});
  if (mode === "dry") return {...result, ready, observationDays: previousDays.length};
  if (result.warningsAvailable && result.observationsAvailable !== false && !state.days[day]) {
    state.days[day] = true;
    for (const key of Object.keys(state.days)) if (Date.parse(key) < +now - RETENTION) delete state.days[key];
    for (const [id, entry] of Object.entries(state.entries)) {
      if (Date.parse(entry.attemptedAt) < +now - RETENTION) delete state.entries[id];
    }
    for (const [key, warning] of Object.entries(state.sharedWarnings)) {
      if (Date.parse(warning.expiresAt) < +now - RETENTION) delete state.sharedWarnings[key];
    }
    await save(state);
  }
  const summary = {ready, observationDays: previousDays.length, warningsAvailable: result.warningsAvailable,
    observationsAvailable: result.observationsAvailable, candidates: result.candidates.length, sent: 0,
    deliveryFailures: 0, reconciliationFailures: 0};
  const buffered = Object.values(state.entries).filter(entry => ["reserved", "accepted"].includes(entry.status));
  if (mode !== "live" || !ready) return summary;
  if (!buffered.length && !result.candidates.length) return summary;
  const buffer = await connect();
  if (!state.startedAt) {
    state.startedAt = clock().toISOString();
    await save(state);
  }

  async function capture(entry, remote) {
    if (!remote) return false;
    if (remote.id) entry.bufferId = remote.id;
    if (remote.status === "sent" && safePostLink(remote.externalLink)) {
      entry.status = "sent";
      entry.sentAt = remote.sentAt || clock().toISOString();
      entry.url = remote.externalLink;
      if (entry.warning) {
        const prior = state.sharedWarnings[entry.warning.key];
        if (!prior || !prior.sentAt || entry.warning.sentAt >= prior.sentAt) {
          state.sharedWarnings[entry.warning.key] = entry.warning;
        }
      }
      summary.sent++;
    } else if (remote.status === "error") {
      entry.status = "failed";
      entry.failedAt = clock().toISOString();
      summary.deliveryFailures++;
    } else {
      entry.status = "accepted";
    }
    await save(state);
    return entry.status === "sent";
  }

  let warningsChanged = false;
  for (const entry of buffered) {
    // A missing result does not prove the earlier mutation failed. Hold that edition and surface it.
    if (+now - Date.parse(entry.attemptedAt) > DAY) continue;
    let remote;
    try {
      remote = await buffer.find(entry);
    } catch {
      summary.reconciliationFailures++;
      continue;
    }
    if (await capture(entry, remote) && entry.warning) warningsChanged = true;
  }
  if (warningsChanged) result = await gather({now: clock(), state});
  if (!result.warningsAvailable) return summary;

  const candidates = result.candidates.filter(item => item.group === "emergency" || !result.activeEmergency)
    .sort((a, b) => Number(correction(b)) - Number(correction(a)) ||
      Number(b.group === "emergency") - Number(a.group === "emergency"));
  for (const item of candidates) {
    if (!(Date.parse(item.expiresAt) > +clock())) continue;
    const prior = state.entries[item.id];
    if (prior && (prior.status !== "failed" || prior.attempts >= 2 || prior.attemptedAt >= now.toISOString())) continue;
    const recent = Object.values(state.entries).filter(entry => entry.id !== item.id && !correction(entry) &&
      !["failed", "expired"].includes(entry.status) && +clock() - Date.parse(entry.sentAt || entry.attemptedAt) < DAY);
    if (!correction(item) && (recent.length >= 2 ||
        recent.some(entry => +clock() - Date.parse(entry.sentAt || entry.attemptedAt) < 6 * HOUR))) continue;
    if (item.stormKey && recent.some(entry => entry.kind === "report" && (entry.stormKey === item.stormKey ||
        entry.eventAt && Math.abs(Date.parse(entry.eventAt) - Date.parse(item.eventAt)) < 4 * HOUR))) continue;

    if (item.group === "marketing" && !await canMarket(item.kind)) continue;
    const entry = {...item, status: "reserved", attemptedAt: clock().toISOString(), attempts: (prior?.attempts ?? 0) + 1};
    state.entries[item.id] = entry;
    await save(state);
    if (Date.parse(item.expiresAt) <= +clock()) {
      entry.status = "expired";
      await save(state);
      continue;
    }
    await capture(entry, await buffer.create(entry));
  }
  return summary;
}
