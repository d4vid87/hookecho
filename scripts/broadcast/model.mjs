export const D = Math.PI / 180;
export const presets = {
  dallas: {
    site: 'KFWS',
    day: '2019-10-21',
    object: 'KFWS20191021_021306_V06',
    lon: -96.78,
    lat: 32.91,
    z: 10.65,
    place: 'Dallas, TX',
  },
  moore: {
    site: 'KTLX',
    day: '2013-05-20',
    object: 'KTLX20130520_202511_V06.gz',
    lon: -97.49,
    lat: 35.33,
    z: 10.8,
    place: 'Moore, OK',
  },
};
export function point(lon, lat, z) {
  const w = 256 * 2 ** z;
  return [((lon + 180) / 360) * w, ((1 - Math.asinh(Math.tan(lat * D)) / Math.PI) * w) / 2];
}
export function coords(x, y, z) {
  const w = 256 * 2 ** z;
  return [(x / w) * 360 - 180, Math.atan(Math.sinh(Math.PI * (1 - (2 * y) / w))) / D];
}
export function motion(a, b) {
  const [x, y] = a.xy,
    [u, v] = b.xy;
  const p = (u - x) * D,
    seconds = (b.time - a.time) / 1000;
  if (!(seconds > 0)) return null;
  const r = Math.sin(((v - y) * D) / 2) ** 2 + Math.cos(y * D) * Math.cos(v * D) * Math.sin(p / 2) ** 2;
  const km = 12742 * Math.asin(Math.sqrt(r));
  const heading =
    (Math.atan2(
      Math.sin(p) * Math.cos(v * D),
      Math.cos(y * D) * Math.sin(v * D) - Math.sin(y * D) * Math.cos(v * D) * Math.cos(p),
    ) /
      D +
      360) %
    360;
  return { km, mph: (km * 3600) / seconds / 1.609344, heading, seconds };
}
export const rings = (f) =>
  f.geometry?.type === 'MultiPolygon'
    ? f.geometry.coordinates.flat()
    : f.geometry?.type === 'Polygon'
      ? f.geometry.coordinates
      : [];
export function warnings(json, at, site, live) {
  if (!Array.isArray(json.features) || json.pagination?.next) throw Error('Incomplete warning feed');
  const events = new Map();
  for (const f of json.features) {
    const p = f.properties,
      params = p.parameters || {};
    const title = live ? p.event : p.ps;
    const priority = ['Tornado Warning', 'Severe Thunderstorm Warning', 'Flash Flood Warning'].indexOf(
      title,
    );
    if (priority < 0) continue;
    const vtec = params.VTEC?.[0]?.match(/\.([A-Z]{4})\.(TO|SV|FF)\.W\.(\d{4})\./);
    const id = live
      ? vtec?.slice(1).join('.') || f.id
      : [p.wfo, p.phenomena, p.eventid, p.year].join('.');
    const sent = Date.parse(live ? p.sent : p.polygon_begin),
      expires = Date.parse(live ? p.ends || p.expires : p.expire);
    const cancel =
      p.messageType === 'Cancel' ||
      ['CAN', 'EXP'].includes(p.status) ||
      params.VTEC?.some((line) => /\.(CAN|EXP)\./.test(line));
    const previous = events.get(id);
    if (
      !Number.isFinite(sent) ||
      sent > at ||
      previous?.sent > sent ||
      (previous?.sent === sent && !cancel)
    )
      continue;
    // A revision can withdraw the previous polygon or move it out of range.
    events.set(id, { sent, cancel: true });
    if (cancel || !(expires > at)) continue;
    const paths = rings(f);
    const pts = paths.flat();
    if (!pts.length) continue;
    const xs = pts.map((a) => a[0]),
      ys = pts.map((a) => a[1]);
    const lon = (Math.min(...xs) + Math.max(...xs)) / 2,
      lat = (Math.min(...ys) + Math.max(...ys)) / 2;
    const km = motion({ xy: [site.lon, site.lat], time: 0 }, { xy: [lon, lat], time: 1 }).km;
    if (km > 240) continue;
    const office = live ? vtec?.[1] || p.senderName : p.wfo;
    const evidence =
      (live
        ? params.tornadoDetection?.[0] || params.thunderstormDamageThreat?.[0]
        : p.tornadotag || p.damagetag) || '';
    const label = live ? p.areaDesc : office + ' #' + p.eventid;
    events.set(id, {
      id,
      title,
      office,
      label,
      sent,
      expires,
      evidence,
      paths,
      lon,
      lat,
      km,
      priority,
      color: ['#ff4650', '#ffcf38', '#38ed88'][priority],
      motion: params.eventMotionDescription?.[0] || '',
      cancel: false,
    });
  }
  return [...events.values()]
    .filter((a) => !a.cancel && a.expires > at)
    .sort((a, b) => a.priority - b.priority || a.km - b.km);
}
export function check(s, now) {
  if (!s) return 'No staged shot';
  if (s.live) {
    if (
      !Number.isFinite(s.time) ||
      s.time > now + 60000 ||
      (s.expiry === undefined && now - (s.oldest ?? s.time) > 15 * 60000)
    )
      return 'Check source time';
    if (s.expiry !== undefined && !(now < s.expiry)) return 'Outlook expired';
    if (s.alerts.length && now - s.checked > 90000) return 'Warnings need refresh';
    if (s.alerts.some((a) => a.expires <= now)) return 'Warning expired';
  }
  if (s.cams.some((c) => !c.ready())) return 'Check camera';
  return '';
}
export const precip = (value) =>
  ({ 1: 'Rain', 10: 'Rain', 91: 'Rain', 96: 'Rain', 3: 'Snow', 6: 'Convective', 7: 'Hail' })[value];
