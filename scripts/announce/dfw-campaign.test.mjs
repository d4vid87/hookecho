import assert from "node:assert/strict";
import test from "node:test";
import { runDfwCampaign } from "./dfw-campaign.mjs";

const at = new Date("2026-12-08T18:00:00Z");
const candidate = {
  id: "event", kind: "warning", group: "emergency",
  warning: {key: "official-1"}, text: "NWS warning https://api.weather.gov/alerts/event",
  expiresAt: "2026-12-08T18:30:00Z",
};
const post = {id: "buffer1", status: "sent", externalLink: "https://x.com/HookEcho/status/1", sentAt: at.toISOString()};
const days = Object.fromEntries(Array.from({length: 7}, (_, i) => [`2026-12-0${i + 1}`, true]));

function fixture(input = {}) {
  let state = {
    days, entries: {}, sharedWarnings: {},
    ...input.state,
  };
  let sent = 0;
  const options = {
    now: at,
    mode: "live",
    load: async () => structuredClone(state),
    save: async next => { state = structuredClone(next); },
    gather: async () => ({candidates: [candidate], activeEmergency: true, warningsAvailable: true}),
    connect: async () => ({
      create: async () => { sent++; return post; },
      find: async () => null,
    }),
    ...input,
  };
  return {options, state: () => state, sent: () => sent};
}

test("an expired warning is discarded even when the job starts with an eligible candidate", async () => {
  const f = fixture({clock: () => new Date("2026-12-08T18:31:00Z")});
  await runDfwCampaign(f.options);
  assert.equal(f.sent(), 0);
});

test("seven successful days record observation without any provider calls", async () => {
  const f = fixture({state: {days: {}}, connect: async () => { throw Error("must not connect"); }});
  await runDfwCampaign(f.options);
  assert.equal(f.state().days["2026-12-08"], true);
  assert.equal(f.sent(), 0);
});

test("reserves before delivery and preserves a single publication across reruns", async () => {
  const f = fixture();
  const result = await runDfwCampaign(f.options);
  assert.equal(result.sent, 1);
  await runDfwCampaign(f.options);
  assert.equal(f.sent(), 1);
  assert.equal(f.state().entries.event.status, "sent");
  assert.equal(f.state().sharedWarnings["official-1"].key, "official-1");
});

test("an uncertain create is reconciled against Buffer after a restart without another create", async () => {
  let calls = 0;
  let accepted;
  const f = fixture({connect: async () => ({
    create: async item => { calls++; accepted = item.id; throw Error("write timed out"); },
    find: async item => item.id === accepted ? post : null,
  })});
  await assert.rejects(runDfwCampaign(f.options), /timed out/);
  assert.equal(f.state().entries.event.status, "reserved");
  await runDfwCampaign(f.options);
  assert.equal(calls, 1);
  assert.equal(f.state().entries.event.status, "sent");
});

test("an official correction bypasses caps while marketing stays suppressed", async () => {
  const f = fixture({
    state: {entries: {recent: {...candidate, id: "recent", status: "sent", attemptedAt: at.toISOString()}},
      sharedWarnings: {"official-1": candidate.warning}},
    gather: async () => ({
      candidates: [{...candidate, id: "promo", kind: "observation", group: "marketing"},
        {...candidate, id: "correction", kind: "warning-update"}],
      activeEmergency: true, warningsAvailable: true,
    }),
  });
  await runDfwCampaign(f.options);
  assert.equal(f.sent(), 1);
  assert.equal(f.state().entries.correction.status, "sent");
  assert.equal(f.state().entries.promo, undefined);
});

test("dry runs never write receipts or contact Buffer", async () => {
  const f = fixture({mode: "dry", state: {days: {}},
    connect: async () => { throw Error("must not connect"); },
    save: async () => { throw Error("must not write"); }});
  const result = await runDfwCampaign(f.options);
  assert.equal(result.candidates[0].id, candidate.id);
});

test("the daily cap applies even when the newest post was more than six hours ago", async () => {
  const f = fixture({state: {entries: {
    early: {...candidate, id: "early", status: "sent", sentAt: "2026-12-08T01:00:00Z"},
    late: {...candidate, id: "late", status: "sent", sentAt: "2026-12-08T10:00:00Z"},
  }}});
  await runDfwCampaign(f.options);
  assert.equal(f.sent(), 0);
});

test("a receipt lookup failure cannot block an unrelated official correction", async () => {
  const item = {...candidate, id: "correction", kind: "warning-update"};
  const f = fixture({
    state: {entries: {
      held: {...candidate, id: "held", status: "accepted", attemptedAt: at.toISOString()},
      rejected: {...candidate, id: "rejected", status: "accepted", attemptedAt: at.toISOString()},
    }},
    connect: async () => ({
      find: async entry => {
        if (entry.id === "held") throw Error("missing from Buffer");
        return {id: "rejected", status: "error"};
      },
      create: async entry => { assert.equal(entry.id, "correction"); return post; },
    }),
    gather: async () => ({candidates: [item], activeEmergency: true, warningsAvailable: true}),
  });
  const result = await runDfwCampaign(f.options);
  assert.equal(result.reconciliationFailures, 1);
  assert.equal(result.deliveryFailures, 1);
  assert.equal(f.state().entries.rejected.failedAt, at.toISOString());
  assert.equal(f.state().entries.held.status, "accepted");
  assert.equal(f.state().entries.correction.status, "sent");
});
