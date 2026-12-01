import { createHash, randomBytes } from "node:crypto";
import { createInterface } from "node:readline/promises";
import { pathToFileURL } from "node:url";

const TOKEN_URL = "https://auth.buffer.com/token";
const POST_FIELDS = "id status externalLink sentAt createdAt text";
const SECRET_KEY = "buffer-oauth";

function required(env, ...keys) {
  for (const key of keys) if (!env[key]) throw new Error(`${key} is required for Buffer setup`);
}

async function exchange(env, params, now, fetchImpl) {
  required(env, "BUFFER_CLIENT_ID");
  const result = await fetchImpl(TOKEN_URL, {
    method: "POST", redirect: "error", signal: AbortSignal.timeout(12000),
    headers: {"content-type": "application/x-www-form-urlencoded"},
    body: new URLSearchParams({client_id: env.BUFFER_CLIENT_ID, ...params}),
  });
  if (!result.ok) throw new Error(`Buffer authorization returned HTTP ${result.status}`);
  const token = await result.json();
  if (!token.refresh_token || !token.access_token || !Number.isFinite(token.expires_in)) {
    throw new Error("Buffer did not return a renewable grant");
  }
  return {refresh_token: token.refresh_token, access_token: token.access_token, expiresAt: now + token.expires_in * 1000};
}

export function bufferVault(env, fetchImpl = fetch) {
  required(env, "CLOUDFLARE_ACCOUNT_ID", "BUFFER_KV_NAMESPACE_ID", "BUFFER_KV_API_TOKEN");
  for (const key of ["CLOUDFLARE_ACCOUNT_ID", "BUFFER_KV_NAMESPACE_ID"]) {
    if (!/^[a-f0-9]{32}$/i.test(env[key])) throw new Error(`Invalid ${key}`);
  }
  const route = `https://api.cloudflare.com/client/v4/accounts/${env.CLOUDFLARE_ACCOUNT_ID}/storage/kv/namespaces/${env.BUFFER_KV_NAMESPACE_ID}/values/${SECRET_KEY}`;
  async function request(method, body) {
    return fetchImpl(route, {method, body, redirect: "error", signal: AbortSignal.timeout(12000),
      headers: {authorization: `Bearer ${env.BUFFER_KV_API_TOKEN}`, "content-type": "application/json"}});
  }
  return {
    async get() {
      const response = await request("GET");
      if (!response.ok) throw new Error(`Buffer grant store read returned HTTP ${response.status}`);
      return response.json();
    },
    async put(tokens) {
      // Repeating a write to KV is safe. Repeating the OAuth refresh would invalidate the grant.
      for (let attempt = 0; attempt < 3; attempt++) {
        try {
          const response = await request("PUT", JSON.stringify(tokens));
          if (response.ok && (await response.json()).success) return;
        } catch { /* Try writing the same grant again. */ }
      }
      throw new Error("Could not persist the rotated Buffer grant. Reauthorize before enabling publication.");
    },
  };
}

export async function refreshBufferGrant({env, vault, now = Date.now(), fetchImpl = fetch}) {
  const prior = await vault.get();
  if (prior.access_token && prior.expiresAt > now + 90_000) return prior.access_token;
  if (!prior.refresh_token) throw new Error("Buffer refresh grant is missing");
  const next = await exchange(env, {grant_type: "refresh_token", refresh_token: prior.refresh_token}, now, fetchImpl);
  await vault.put(next);
  return next.access_token;
}

export async function bufferX({env, token, fetchImpl = fetch, discover = false}) {
  required(env, "BUFFER_X_HANDLE");
  if (!discover) required(env, "BUFFER_X_ORG", "BUFFER_X_CHANNEL");
  const handle = env.BUFFER_X_HANDLE.replace(/^@/, "").toLowerCase();
  if (!/^[a-z0-9_]{1,15}$/.test(handle)) throw new Error("Invalid project X handle");
  async function graphql(query, variables) {
    const response = await fetchImpl("https://api.buffer.com", {
      method: "POST", redirect: "error", signal: AbortSignal.timeout(12000),
      headers: {authorization: `Bearer ${token}`, "content-type": "application/json"},
      body: JSON.stringify({query, variables}),
    });
    if (!response.ok) throw new Error(`Buffer API returned HTTP ${response.status}`);
    const payload = await response.json();
    if (payload.errors?.length || !payload.data) throw new Error("Buffer API returned a GraphQL error");
    return payload.data;
  }

  const fields = "id organizationId service name isLocked isDisconnected";
  const matches = channel => channel && channel.service === "twitter" &&
    !channel.isLocked && !channel.isDisconnected && channel.name?.replace(/^@/, "").toLowerCase() === handle;
  if (discover) {
    const {account} = await graphql("query { account { organizations { id } } }");
    const channels = await Promise.all(account.organizations.map(org =>
      graphql(`query ($input: ChannelsInput!) { channels(input: $input) { ${fields} } }`,
        {input: {organizationId: org.id}}).then(result => result.channels)));
    const found = channels.flat().filter(matches);
    if (found.length !== 1) throw new Error("Connect exactly one matching project X channel in Buffer");
    return found[0];
  }
  const {channel} = await graphql(`query ($input: ChannelInput!) { channel(input: $input) { ${fields} } }`,
    {input: {id: env.BUFFER_X_CHANNEL}});
  if (!matches(channel) || channel.id !== env.BUFFER_X_CHANNEL || channel.organizationId !== env.BUFFER_X_ORG) {
    throw new Error("Buffer channel does not match the connected project X account");
  }
  return {
    async create(entry) {
      const {createPost} = await graphql(`mutation ($input: CreatePostInput!) {
        createPost(input: $input) {
          __typename
          ... on PostActionSuccess { post { ${POST_FIELDS} } }
        }
      }`, {input: {channelId: channel.id, text: entry.text, mode: "shareNow", schedulingType: "automatic"}});
      if (createPost.post?.id) return createPost.post;
      if (["InvalidInputError", "PostInvalidInputError", "PostLimitReachedError", "LimitReachedError", "UnauthorizedError",
        "ChannelDisconnectedError", "NotFoundError"].includes(createPost.__typename)) return {status: "error"};
      throw new Error("Buffer create result could not be confirmed");
    },
    async find(entry) {
      if (entry.bufferId) {
        const {post} = await graphql(`query ($input: PostInput!) { post(input: $input) { ${POST_FIELDS} channelId } }`,
          {input: {id: entry.bufferId}});
        return post?.channelId === channel.id ? post : null;
      }
      let after;
      const startDate = new Date(Date.parse(entry.attemptedAt) - 5000).toISOString();
      const text = entry.text.trim().replace(/\s+/g, " ");
      do {
        const {posts} = await graphql(`query ($input: PostsInput!, $after: String) {
          posts(input: $input, after: $after, first: 50) {
            edges { node { ${POST_FIELDS} } }
            pageInfo { hasNextPage endCursor }
          }
        }`, {after, input: {organizationId: channel.organizationId, filter: {channelIds: [channel.id], startDate}}});
        const match = posts.edges.map(edge => edge.node).find(post => post.createdAt >= startDate &&
          post.text.trim().replace(/\s+/g, " ") === text);
        if (match) return match;
        after = posts.pageInfo.hasNextPage ? posts.pageInfo.endCursor : null;
      } while (after);
      return null;
    },
  };
}

async function authorize(env) {
  const vault = bufferVault(env);
  required(env, "BUFFER_CLIENT_ID", "BUFFER_X_HANDLE");
  const redirect = "https://localhost:8766/buffer-callback";
  const verifier = randomBytes(32).toString("base64url");
  const state = randomBytes(24).toString("base64url");
  const url = new URL("https://auth.buffer.com/auth");
  url.search = new URLSearchParams({
    client_id: env.BUFFER_CLIENT_ID, response_type: "code", redirect_uri: redirect,
    scope: "account:read posts:read posts:write offline_access", state, prompt: "consent",
    code_challenge: createHash("sha256").update(verifier).digest("base64url"),
    code_challenge_method: "S256",
  });
  console.log(url.href);
  const input = createInterface({input: process.stdin, terminal: false});
  try {
    const [line] = await new Promise(resolve => input.once("line", value => resolve([value])));
    let callback;
    try { callback = new URL(line); } catch { throw new Error("Invalid Buffer callback URL"); }
    if (callback.origin + callback.pathname !== redirect || callback.searchParams.get("state") !== state ||
        !callback.searchParams.has("code")) throw new Error("Buffer callback did not match the requested authorization");
    const tokens = await exchange(env, {grant_type: "authorization_code", code: callback.searchParams.get("code"),
      redirect_uri: redirect, code_verifier: verifier}, Date.now(), fetch);
    const channel = await bufferX({env, token: tokens.access_token, discover: true});
    await vault.put(tokens);
    console.log(`Verified @${channel.name.replace(/^@/, "")}\nBUFFER_X_ORG=${channel.organizationId}\nBUFFER_X_CHANNEL=${channel.id}`);
  } finally {
    input.close();
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv[2] !== "authorize") throw new Error("Use buffer-x.mjs authorize");
  await authorize(process.env);
}
