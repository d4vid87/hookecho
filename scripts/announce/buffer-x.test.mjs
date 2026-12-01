import assert from "node:assert/strict";
import test from "node:test";
import { bufferX, refreshBufferGrant } from "./buffer-x.mjs";

const env = {BUFFER_CLIENT_ID: "client", BUFFER_X_ORG: "org", BUFFER_X_CHANNEL: "channel", BUFFER_X_HANDLE: "HookEcho"};
const channel = {id: "channel", organizationId: "org", name: "@HookEcho", service: "twitter", isLocked: false, isDisconnected: false};

test("rotates the Buffer grant once and persists before returning the access token", async () => {
  let saved;
  let requests = 0;
  const access = await refreshBufferGrant({
    env, now: 100_000, vault: {
      get: async () => ({refresh_token: "old"}),
      put: async next => { saved = next; },
    },
    fetchImpl: async (url, {body}) => {
      requests++;
      assert.equal(url, "https://auth.buffer.com/token");
      assert.equal(body.get("refresh_token"), "old");
      return Response.json({refresh_token: "new", access_token: "access", expires_in: 3600});
    },
  });
  assert.equal(requests, 1);
  assert.equal(access, "access");
  assert.deepEqual(saved, {refresh_token: "new", access_token: "access", expiresAt: 3_700_000});
});

test("accepts only the configured X destination and uses automatic immediate publishing", async () => {
  const client = await bufferX({env, token: "access", fetchImpl: async (_, {body}) => {
    const {variables, query} = JSON.parse(body);
    if (query.includes("channel(input:")) return Response.json({data: {channel}});
    assert.deepEqual(variables.input, {channelId: "channel", text: "Our update", mode: "shareNow", schedulingType: "automatic"});
    return Response.json({data: {createPost: {post: {id: "b1", status: "scheduled"}}}});
  }});
  assert.equal((await client.create({text: "Our update"})).id, "b1");
  await assert.rejects(bufferX({env, token: "access", fetchImpl: async () =>
    Response.json({data: {channel: {...channel, name: "@Different"}}})}), /does not match/);
});

test("reconciles a lost create response by matching current attempt text on the same channel", async () => {
  const matching = {id: "b1", text: "Our update", createdAt: "2026-12-01T00:00:04Z"};
  const client = await bufferX({env, token: "access", fetchImpl: async (_, {body}) => {
    const {query, variables} = JSON.parse(body);
    if (query.includes("channel(input:")) return Response.json({data: {channel}});
    assert.deepEqual(variables.input.filter.channelIds, ["channel"]);
    return Response.json({data: {posts: {edges: [{node: {...matching, id: "older", createdAt: "2026-11-30T23:00:00Z"}}, {node: matching}], pageInfo: {hasNextPage: false}}}});
  }});
  assert.equal((await client.find({text: "Our update", attemptedAt: "2026-12-01T00:00:00Z"})).id, "b1");
});
