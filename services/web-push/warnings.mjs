// The sender uses actual, storm-based NWS warnings with authoritative inline geometry.
const hazards = new Set(['Tornado Warning', 'Severe Thunderstorm Warning']);
const token = /^[A-Za-z0-9_-]+$/;
export const ownerKey = /^[0-9a-f]{64}$/;

export function pushEndpoint(value) {
  if (typeof value !== 'string' || value.length > 2048) return null;
  try {
    const url = new URL(value);
    if (url.href !== value || url.protocol !== 'https:' || url.port ||
        url.username || url.password || url.hash) return null;
    const {hostname, pathname, search} = url;
    if (hostname === 'fcm.googleapis.com' && !search && /^\/(?:fcm\/send|wp)\/[\w:-]+$/.test(pathname)) return value;
    if (['updates.push.services.mozilla.com', 'push.services.mozilla.com'].includes(hostname) &&
        !search && /^\/wpush\/(?:v[12]\/)?[\w-]+$/.test(pathname)) return value;
    if (hostname === 'web.push.apple.com' && !search && /^\/[\w-]+$/.test(pathname)) return value;
    if (/^wns\d+-[a-z0-9]+\.notify\.windows\.com$/.test(hostname) && pathname === '/w/' &&
        /^\?token=(?:[\w+/-]|%[a-fA-F0-9]{2}|=)+$/.test(search)) return value;
  } catch { /* Malformed URL. */ }
  return null;
}

function keyBytes(value) {
  return Uint8Array.from(atob(value.replaceAll('-', '+').replaceAll('_', '/')), char => char.charCodeAt(0));
}

function usablePoint(lat, lon) {
  return Number.isFinite(lat) && Math.abs(lat) <= 90 && Number.isFinite(lon) && Math.abs(lon) <= 180;
}

export async function validateSubscription(subscription) {
  const endpoint = pushEndpoint(subscription?.endpoint);
  const {p256dh, auth} = subscription?.keys ?? {};
  const expirationTime = subscription?.expirationTime ?? null;
  if (!endpoint || typeof p256dh !== 'string' || p256dh.length !== 87 || !token.test(p256dh) ||
      typeof auth !== 'string' || auth.length !== 22 || !token.test(auth) ||
      !(expirationTime === null || (Number.isFinite(expirationTime) && expirationTime > Date.now()))) return null;
  try {
    // Checking that the point lies on P-256 keeps bogus keys out of repeated send attempts.
    await crypto.subtle.importKey('raw', keyBytes(p256dh), {name: 'ECDH', namedCurve: 'P-256'}, false, []);
    if (keyBytes(auth).length !== 16) return null;
  } catch { return null; }
  return {endpoint, expirationTime, keys: {p256dh, auth}};
}

export async function subscriptionRequest(body) {
  if (typeof body?.owner !== 'string' || !ownerKey.test(body.owner)) return null;
  const subscription = await validateSubscription(body.subscription);
  if (!subscription) return null;
  if (!Array.isArray(body.places) || !body.places.length || body.places.length > 20) return null;
  const places = [];
  for (const place of body.places) {
    const {id, revision, lat, lon} = place ?? {};
    if (typeof id !== 'string' || !/^[\w-]{1,64}$/.test(id) ||
        typeof revision !== 'string' || !/^[0-9a-f]{32}$/.test(revision) || !usablePoint(lat, lon) ||
        places.some(p => p.id === id)) return null;
    places.push({id, revision, lat, lon});
  }
  return {owner: body.owner, subscription, places};
}

export function bulletinId(value) {
  if (typeof value !== 'string') return null;
  try {
    const path = value.match(/^https:\/\/api\.weather\.gov\/alerts\/([^/?#]+)$/)?.[1];
    const id = path === undefined ? value : decodeURIComponent(path);
    return /^[\w.:-]{1,256}$/.test(id) ? id : null;
  } catch { return null; }
}

function warningMessage(feature, include) {
  const props = feature?.properties;
  if (!include(props?.event) || props.status !== 'Actual' ||
      !['Alert', 'Update', 'Cancel'].includes(props.messageType)) return null;
  const id = bulletinId(props.id) ?? bulletinId(feature.id);
  const sent = Date.parse(props.sent);
  if (!id || !Number.isFinite(sent)) return null;
  const references = (Array.isArray(props.references) ? props.references : [])
    .map(ref => ({id: bulletinId(ref?.identifier) ?? bulletinId(ref?.['@id']), sent: Date.parse(ref?.sent)}))
    .filter(ref => ref.id && ref.id !== id)
    .sort((a, b) => (a.sent || 0) - (b.sent || 0) || a.id.localeCompare(b.id));
  return {id, sent, references, props, geometry: feature.geometry};
}

function expiry(props) {
  const expires = Date.parse(props.expires);
  const ends = Date.parse(props.ends);
  return Number.isFinite(ends) ? Math.min(expires, ends) : expires;
}

function threatOf(props) {
  const tag = (props.event === 'Tornado Warning' ? props.parameters?.tornadoDamageThreat
    : props.parameters?.thunderstormDamageThreat)?.[0]?.toUpperCase?.();
  if (tag === 'DESTRUCTIVE' || tag === 'CATASTROPHIC') return 2;
  return tag === 'CONSIDERABLE' ? 1 : 0;
}

function rings(geometry) {
  const coords = geometry?.coordinates;
  if (!Array.isArray(coords)) return [];
  const polys = geometry.type === 'Polygon' ? [coords] : geometry.type === 'MultiPolygon' ? coords : [];
  return polys.filter(poly => Array.isArray(poly) && poly.length && poly.every(ring =>
    Array.isArray(ring) && ring.length >= 4 && ring.every(p => Array.isArray(p) && usablePoint(p[1], p[0])) &&
    ring[0][0] === ring.at(-1)[0] && ring[0][1] === ring.at(-1)[1]));
}

export function activeWarnings(features, now, policy = {}) {
  const include = policy.include ?? (event => hazards.has(event));
  const messages = new Map(features.map(feature => warningMessage(feature, include)).filter(m => m && m.sent <= now).map(m => [m.id, m]));
  const superseded = new Set();
  for (const message of messages.values()) {
    if (Date.parse(message.props.effective) > now) continue;
    for (const {id} of message.references) {
      if ((messages.get(id)?.sent ?? 0) <= message.sent) superseded.add(id);
    }
  }
  const warnings = [];
  for (const message of messages.values()) {
    if (superseded.has(message.id)) continue;
    let incident = message.id;
    const visited = new Set();
    while (!visited.has(incident)) {
      visited.add(incident);
      const previous = messages.get(incident)?.references[0]?.id;
      if (!previous) break;
      incident = previous;
    }
    const {id, sent, props, geometry} = message;
    const expires = expiry(props);
    const polygons = rings(geometry);
    const vtec = props.parameters?.VTEC;
    const terminated = Array.isArray(vtec) && vtec.length &&
      vtec.every(code => typeof code === 'string' && /^\/O\.(?:CAN|EXP|UPG)\./.test(code));
    const zones = !geometry && policy.zones && Array.isArray(props.geocode?.UGC)
      ? props.geocode.UGC.filter(code => /^[A-Z]{2}[CZ]\d{3}$/.test(code)) : [];
    if (expires > now && Date.parse(props.effective) <= now && (polygons.length || zones.length) &&
        props.messageType !== 'Cancel' && !terminated) {
      const instruction = typeof props.instruction === 'string' ? props.instruction.trim().replace(/\s+/g, ' ') : '';
      warnings.push({incident, id, sent, event: props.event, expires, polygons, instruction, threat: threatOf(props), ...(zones.length ? {zones} : {})});
    }
  }
  return warnings.sort((a, b) => b.sent - a.sent || b.threat - a.threat || a.id.localeCompare(b.id));
}

// Returns boundary = 0, outside = -1, inside = 1.
export function inRing(x, y, ring) {
  let inside = false;
  for (let i = 1; i < ring.length; i++) {
    const [ax, ay] = ring[i - 1];
    const [bx, by] = ring[i];
    const cross = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
    if (Math.abs(cross) < 1e-10 && Math.min(ax, bx) <= x && x <= Math.max(ax, bx) &&
        Math.min(ay, by) <= y && y <= Math.max(ay, by)) return 0;
    if ((ay > y) !== (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax) inside = !inside;
  }
  return inside ? 1 : -1;
}

export function matchingPlaces(warning, places) {
  return places.filter(({lat, lon}) => warning.polygons.some(([outer, ...holes]) =>
    inRing(lon, lat, outer) >= 0 && !holes.some(hole => inRing(lon, lat, hole) === 1)));
}

export function planNotification(warning, places, old) {
  const matches = places.map(p => JSON.stringify([p.id, p.revision]));
  const state = {matches, instruction: warning.instruction, threat: warning.threat};
  let change = null;
  if (matches.length) {
    if (!old) change = 'Warning';
    else if (warning.threat > old.threat) change = 'Increased damage threat';
    else if (matches.some(id => !old.matches.includes(id))) change = 'Newly covered place';
    else if (warning.instruction && warning.instruction !== old.instruction) change = 'Updated instructions';
  }
  return {state, change};
}
