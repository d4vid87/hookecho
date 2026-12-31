import {buildPushPayload} from '@block65/webcrypto-web-push';
import {activeWarnings, bulletinId, matchingPlaces, ownerKey, planNotification, pushEndpoint, subscriptionRequest} from './warnings.mjs';

const STORE_NAME = 'web-push';
const NWS = 'https://api.weather.gov/alerts/active?event=Tornado%20Warning,Severe%20Thunderstorm%20Warning';
const LEASE = 90 * 24 * 60 * 60 * 1000;
const MAX_DEVICES = 1200; // shortcut: one pilot Durable Object, shard if this capacity is reached.
const MAX_DELIVERIES = 40; // Leave room for the NWS fetch within Workers Free subrequest limits.
const SEND_TTL = 90;
const SNAPSHOT_AGE = 150000;
const headers = {'cache-control': 'private, no-store', 'x-content-type-options': 'nosniff'};
const json = (value, status = 200) => Response.json(value, {status, headers});
const empty = status => new Response(null, {status, headers});
export const hexHash = async value => Array.from(new Uint8Array(await crypto.subtle.digest(
  'SHA-256', new TextEncoder().encode(value))), byte => byte.toString(16).padStart(2, '0')).join('');

export function vapid(env) {
  const {VAPID_SUBJECT: subject, VAPID_PUBLIC_KEY: publicKey, VAPID_PRIVATE_KEY: privateKey} = env;
  if (!/^mailto:[^@\s]+@[^@\s]+$/.test(subject ?? '') || !/^[\w-]{87}$/.test(publicKey ?? '') ||
      !/^[\w-]{43}$/.test(privateKey ?? '') || !env.NWS_USER_AGENT) return null;
  return {subject, publicKey, privateKey};
}

export async function boundedJson(source, limit) {
  const contentLength = Number(source.headers.get('content-length') || 0);
  if (contentLength > limit || !source.body) throw new Error('Body too large or missing');
  const reader = source.body.getReader();
  const decoder = new TextDecoder('utf-8', {fatal: true});
  let size = 0;
  let text = '';
  try {
    for (;;) {
      const {value, done} = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > limit) throw new Error('Body too large');
      text += decoder.decode(value, {stream: true});
    }
    return JSON.parse(text + decoder.decode());
  } catch (error) {
    void reader.cancel().catch(() => {});
    throw error;
  }
}

export async function sendPush(delivery, keys, fetcher = fetch) {
  const endpoint = pushEndpoint(delivery.subscription.endpoint);
  const ttl = Math.min(SEND_TTL, Math.floor((delivery.payload.expires - Date.now()) / 1000));
  if (!endpoint || ttl <= 0) return 0;
  const init = await buildPushPayload({
    data: JSON.stringify({...delivery.payload, validUntil: Date.now() + ttl * 1000}),
    options: {ttl, topic: delivery.payload.tag, urgency: 'high'},
  }, delivery.subscription, keys);
  init.headers = new Headers(init.headers);
  if (new URL(endpoint).hostname.endsWith('.notify.windows.com')) {
    init.headers.set('X-WNS-Type', 'wns/raw');
    init.headers.set('Content-Type', 'application/octet-stream');
  }
  const result = await fetcher(endpoint, {...init, redirect: 'error', signal: AbortSignal.timeout(8000)});
  if (result.body) void result.body.cancel().catch(() => {});
  return result.status;
}

export class PushStore {
  constructor(ctx, env) {
    this.env = env;
    this.storage = ctx.storage;
    this.db = ctx.storage.sql;
    this.checking = false;
    this.db.exec(`
      CREATE TABLE IF NOT EXISTS devices (
        owner TEXT PRIMARY KEY, endpoint TEXT NOT NULL UNIQUE, browser TEXT NOT NULL,
        places TEXT NOT NULL, version TEXT NOT NULL, expires INTEGER NOT NULL
      );
      CREATE TABLE IF NOT EXISTS deliveries (
        owner TEXT NOT NULL, incident TEXT NOT NULL, state TEXT, expires INTEGER NOT NULL,
        retry_at INTEGER NOT NULL DEFAULT 0, failures INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (owner, incident)
      );
      CREATE TABLE IF NOT EXISTS active (
        incident TEXT NOT NULL, bulletin TEXT NOT NULL, expires INTEGER NOT NULL, checked INTEGER NOT NULL,
        PRIMARY KEY (incident, bulletin)
      );`);
  }

  deleteDevice(owner, version = null) {
    if (version && !this.db.exec('SELECT version FROM devices WHERE owner = ? AND version = ?', owner, version).toArray().length) return;
    this.db.exec('DELETE FROM devices WHERE owner = ?', owner);
    this.db.exec('DELETE FROM deliveries WHERE owner = ?', owner);
  }

  async updateDevice(request) {
    let body;
    try { body = await boundedJson(request, 10000); } catch { return json({error: 'Invalid settings'}, 400); }
    if (typeof body?.owner !== 'string' || !ownerKey.test(body.owner)) return json({error: 'Invalid settings'}, 400);
    const owner = await hexHash(body.owner);
    if (request.method === 'DELETE') {
      this.deleteDevice(owner);
      return empty(204);
    }
    const record = await subscriptionRequest(body);
    if (!record) return json({error: 'Unsupported subscription or saved places'}, 400);
    const {subscription, places} = record;
    const endpointOwner = this.db.exec('SELECT owner FROM devices WHERE endpoint = ?', subscription.endpoint).toArray()[0]?.owner;
    if (endpointOwner && endpointOwner !== owner) return json({error: 'This browser subscription needs to be reset'}, 409);
    const exists = this.db.exec('SELECT version FROM devices WHERE owner = ?', owner).toArray().length;
    if (!exists && this.db.exec('SELECT count(*) AS total FROM devices').one().total >= MAX_DEVICES) {
      return json({error: 'Notification service is at capacity'}, 503);
    }
    const expires = Math.min(Date.now() + LEASE, subscription.expirationTime ?? Infinity);
    this.db.exec(`INSERT INTO devices VALUES (?, ?, ?, ?, ?, ?)
      ON CONFLICT(owner) DO UPDATE SET endpoint = excluded.endpoint, browser = excluded.browser,
      places = excluded.places, version = excluded.version, expires = excluded.expires`,
    owner, subscription.endpoint, JSON.stringify(subscription), JSON.stringify(places), crypto.randomUUID(), expires);
    return empty(204);
  }

  async fetch(request) {
    const url = new URL(request.url);
    const keys = vapid(this.env);
    if (url.pathname === '/web-push/config' && request.method === 'GET') {
      return json({publicKey: keys?.publicKey ?? null});
    }
    if (url.pathname === '/web-push/subscription' && ['PUT', 'DELETE'].includes(request.method)) {
      if (request.method === 'PUT' && !keys) return empty(503);
      return this.updateDevice(request);
    }
    if (url.pathname === '/web-push/current' && request.method === 'GET') {
      const incident = bulletinId(url.searchParams.get('incident'));
      const bulletin = bulletinId(url.searchParams.get('bulletin'));
      const now = Date.now();
      const row = incident && bulletin && this.db.exec(
        'SELECT bulletin FROM active WHERE incident = ? AND bulletin = ? AND checked >= ? AND expires > ?',
        incident, bulletin, now - SNAPSHOT_AGE, now).toArray()[0];
      return json({bulletin: row?.bulletin ?? null});
    }
    if (url.pathname === '/poll' && request.method === 'POST') {
      if (keys && !this.checking) {
        this.checking = true;
        try { await this.poll(keys); } finally { this.checking = false; }
      }
      return empty(204);
    }
    return empty(404);
  }

  // Continue a burst in a fresh invocation with its own subrequest budget.
  // A cold start or an old snapshot always goes through the normal feed check.
  async alarm() {
    const keys = vapid(this.env);
    if (!keys || this.checking) return;
    this.checking = true;
    try {
      if (this.snapshot && Date.now() - this.snapshot.checked < 60000) {
        await this.dispatch(keys, this.snapshot.warnings);
      } else {
        await this.poll(keys);
      }
    } finally { this.checking = false; }
  }

  async poll(keys) {
    this.snapshot = null;
    const now = Date.now();
    for (const {owner} of this.db.exec('SELECT owner FROM devices WHERE expires <= ?', now).toArray()) this.deleteDevice(owner);
    this.db.exec('DELETE FROM deliveries WHERE expires <= ?', now);
    if (!this.db.exec('SELECT 1 FROM devices LIMIT 1').toArray().length) return;
    let warnings;
    try {
      const response = await fetch(NWS, {redirect: 'error', signal: AbortSignal.timeout(12000), headers: {
        'user-agent': this.env.NWS_USER_AGENT, accept: 'application/geo+json',
      }});
      if (!response.ok) throw new Error('NWS unavailable');
      const feed = await boundedJson(response, 6 * 1024 * 1024);
      const updated = Date.parse(feed.updated);
      if (!Array.isArray(feed.features) || feed.pagination?.next ||
          (Number.isFinite(updated) && updated < Date.now() - SNAPSHOT_AGE)) throw new Error('Incomplete or stale NWS feed');
      warnings = activeWarnings(feed.features, Date.now());
    } catch {
      // Keep delivery state through a failed check. No message is generated from an older snapshot.
      console.warn('Web Push could not refresh NWS warnings.');
      return;
    }

    const checked = Date.now();
    this.db.exec('DELETE FROM active');

    for (const warning of warnings) {
      this.db.exec('INSERT INTO active VALUES (?, ?, ?, ?)', warning.incident, warning.id, warning.expires, checked);
    }
    this.snapshot = {warnings, checked};
    await this.dispatch(keys, warnings);
  }

  match(part, places) {
    return matchingPlaces(part, places);
  }

  async dispatch(keys, warnings, page = null) {
    const checked = Date.now();
    const groups = new Map();
    for (const warning of warnings) {
      if (!groups.has(warning.incident)) groups.set(warning.incident, []);
      groups.get(warning.incident).push(warning);
    }
    if (!warnings.length) return page?.budget;

    const devices = page?.devices ?? this.db.exec('SELECT * FROM devices ORDER BY owner').toArray().map(device =>
      ({...device, places: JSON.parse(device.places)}));
    const rows = page?.deliveries ?? this.db.exec('SELECT * FROM deliveries').toArray();
    const delivered = new Map(rows.map(row => [row.owner + ':' + row.incident, row]));
    let remaining = page?.budget ?? MAX_DELIVERIES;
    let batch = [];
    for (const [incident, parts] of groups) {
      for (const part of parts) {
        if (part.expires <= checked) continue;
        // Sibling bulletins may cover different places and expire independently.
        // Preserve the incident key for ordinary single-bulletin updates.
        const key = parts.length === 1 ? incident : JSON.stringify([incident, part.id]);
        const tag = (await hexHash(key)).slice(0, 32);
        const record = {incident: key, expires: part.expires};
        for (const device of devices) {
          const old = delivered.get(device.owner + ':' + key);
          const oldState = old?.state ? JSON.parse(old.state) : undefined;
          const places = this.match(part, device.places);
          if (!places.length && !old) continue;
          const plan = planNotification(part, places, oldState);
          if (!plan.change) {
            const state = JSON.stringify(plan.state);
            if ((state !== old?.state || part.expires !== old?.expires) && this.currentDevice(device)) {
              this.saveDelivery(device, record, state, 0, 0);
            }
            continue;
          }
          if (old?.retry_at > checked || !this.currentDevice(device)) continue;
          if (!remaining) {
            await Promise.all(batch);
            // A paged caller owns its alarm and replays this page using delivery receipts.
            if (page) return -1;
            await this.storage.setAlarm(Date.now() + 1000);
            return;
          }
          remaining--;
          const delivery = {subscription: JSON.parse(device.browser), payload: {
            incident, bulletin: part.id, tag, expires: part.expires, hazard: part.event,
            places: places.map(({id, revision}) => ({id, revision})), change: plan.change,
          }};
          batch.push(this.deliver(device, record, plan.state, old, delivery, keys));
          if (batch.length === 6) {
            await Promise.all(batch);
            batch = [];
          }
        }
      }
    }
    await Promise.all(batch);
    return remaining;
  }

  currentDevice(device) {
    return this.db.exec('SELECT 1 FROM devices WHERE owner = ? AND version = ? AND expires > ?',
      device.owner, device.version, Date.now()).toArray().length > 0;
  }

  saveDelivery(device, warning, state, retryAt, failures) {
    this.db.exec(`INSERT INTO deliveries VALUES (?, ?, ?, ?, ?, ?)
      ON CONFLICT(owner, incident) DO UPDATE SET state = excluded.state, expires = excluded.expires,
      retry_at = excluded.retry_at, failures = excluded.failures`, device.owner, warning.incident,
    state, warning.expires, retryAt, failures);
  }

  send(delivery, keys) { return sendPush(delivery, keys); }

  async deliver(device, warning, state, old, delivery, keys) {
    // A Worker reset after the provider accepts a send gives this attempt a short retry lease.
    // The topic and service-worker tag collapse retransmission of the same official bulletin.
    const failures = (old?.failures ?? 0) + 1;
    this.saveDelivery(device, warning, old?.state ?? null, Date.now() + 60000 * Math.min(2 ** (failures - 1), 10), failures);
    let status = 0;
    try { status = await this.send(delivery, keys); } catch { /* Transient failure waits for the next retry. */ }
    if (!this.currentDevice(device)) return;
    if (status >= 200 && status < 300) this.saveDelivery(device, warning, JSON.stringify(state), 0, 0);
    if (status === 404 || status === 410) this.deleteDevice(device.owner, device.version);
  }
}

export default {
  fetch(request, env) {
    if (!['/web-push/config', '/web-push/subscription', '/web-push/current'].includes(new URL(request.url).pathname)) {
      return empty(404);
    }
    return env.PUSH_STORE.get(env.PUSH_STORE.idFromName(STORE_NAME)).fetch(request);
  },
  scheduled(_controller, env, ctx) {
    ctx.waitUntil(env.PUSH_STORE.get(env.PUSH_STORE.idFromName(STORE_NAME)).fetch(
      'https://hookecho-web-push.internal/poll', {method: 'POST'}).then(result => {
      if (!result.ok) throw new Error('Web Push poll failed');
    }));
  },
};
