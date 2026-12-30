import { W, H, text, descriptor, outlines } from './radar.mjs';
export function stamp(ms, zone = 'UTC', date = false, seconds = false) {
  return new Date(ms).toLocaleString('en-US', {
    timeZone: zone,
    ...(date
      ? { month: 'short', day: 'numeric', year: 'numeric' }
      : {
          hour: 'numeric',
          minute: '2-digit',
          second: seconds ? '2-digit' : undefined,
          timeZoneName: 'short',
        }),
  });
}
function box(c, x, y, w, h, color = '#030507ef') {
  c.fillStyle = color;
  c.beginPath();
  c.roundRect(x, y, w, h, 7);
  c.fill();
}
export function slate(canvas) {
  const c = canvas.getContext('2d');
  c.fillStyle = 'black';
  c.fillRect(0, 0, W, H);
  text(c, 'Weather coverage', 640, 343, 36, 'white', 640, 'center');
  text(c, 'Standing by', 640, 395, 24, '#bbb', 480, 'center');
}
function legend(c, key, x, y, w) {
  if (key.categories) {
    const list = Object.entries(key.categories);
    list.forEach(([name, col], i) => {
      const dx = x + (i * w) / list.length;
      c.fillStyle = col;
      c.fillRect(dx, y - 12, 10, 12);
      text(c, name, dx + 14, y, 14, 'white', 620, 'left', w / list.length - 19);
    });
  } else {
    const lo = key.ticks[0],
      hi = key.ticks.at(-1);
    text(c, lo, x, y, 16);
    text(c, hi + ' ' + key.unit, x + w, y, 16, 'white', 600, 'right');
    for (let i = 0; i < 200; i++) {
      c.fillStyle = key.lookup(lo + ((hi - lo) * i) / 199) || '#444';
      c.fillRect(x + 42 + (i * (w - 125)) / 200, y - 13, (w - 125) / 200 + 1, 13);
    }
  }
}
function camera(c, cam, x, y, h) {
  const v = cam.video;
  const w = 398;
  const ratio = Math.min(v.videoWidth / w, v.videoHeight / (h - 56));
  box(c, x - 3, y - 3, w + 6, h + 6, 'black');
  if (ratio > 0)
    c.drawImage(
      v,
      (v.videoWidth - w * ratio) / 2,
      (v.videoHeight - (h - 56) * ratio) / 2,
      w * ratio,
      (h - 56) * ratio,
      x,
      y,
      w,
      h - 56,
    );
  text(c, cam.credit, x + 12, y + h - 31, 18, 'white', 650, 'left', w - 24);
  text(c, 'External video  /  Delay unknown', x + 12, y + h - 9, 15, '#ffd95a');
}
function drawMark(c, { type, points }) {
  const [x, y] = points[0],
    [u, v] = points.at(-1);
  c.save();
  function trace() {
    c.strokeStyle = '#080808cc';
    c.lineWidth = 10;
    c.stroke();
    c.strokeStyle = '#ffe769';
    c.lineWidth = 5;
    c.stroke();
  }
  if (type === 'path') {
    c.setLineDash([19, 10]);
    const left = Math.min(W - 169, Math.max(10, x - 75)),
      top = Math.min(H - 40, Math.max(90, y + 14));
    box(c, left, top, 154, 31);
    text(c, 'MANUAL PATH', left + 77, top + 22, 17, '#ffe769', 700, 'center');
  }
  c.beginPath();
  if (type === 'circle') c.arc(x, y, Math.hypot(u - x, v - y), 0, Math.PI * 2);
  else for (const point of points) c.lineTo(...point);
  trace();
  if (type === 'path' || type === 'arrow') {
    let i = points.length - 2;
    while (i > 0 && Math.hypot(u - points[i][0], v - points[i][1]) < 20) i--;
    const angle = Math.atan2(v - points[i][1], u - points[i][0]);
    c.setLineDash([]);
    c.beginPath();
    c.moveTo(u - 23 * Math.cos(angle - 0.5), v - 23 * Math.sin(angle - 0.5));
    c.lineTo(u, v);
    c.lineTo(u - 23 * Math.cos(angle + 0.5), v - 23 * Math.sin(angle + 0.5));
    trace();
  }
  c.restore();
}
export function draw(canvas, shot) {
  if (!shot) return slate(canvas);
  const { s, f, base, other, alerts, cams } = shot,
    c = canvas.getContext('2d');
  const zone = s.zone,
    focused = alerts.find((a) => a.id === s.focusId);
  c.reset();
  const volume = s.product === 'VOLUME';
  c.fillStyle = '#000';
  c.fillRect(0, 0, W, H);
  c.save();
  const gap = s.side ? 300 : 0,
    cam = cams.length ? 420 : 0,
    w = W - gap - cam,
    x = s.side === 'left' ? gap : 0;
  c.beginPath();
  c.rect(x, 0, w, H);
  c.clip();
  c.translate(x + (w - W) / 2, 0);
  c.drawImage(base, 0, 0);
  if (!volume && s.polys) outlines(c, s, alerts);
  if (other) {
    c.fillStyle = '#fff';
    c.fillRect(W * s.wipe - 1, 0, 3, H);
  }
  c.restore();
  c.lineCap = 'round';
  c.lineJoin = 'round';
  for (const mark of s.ink) drawMark(c, mark);
  if (cam)
    cams.forEach((cameraFeed, i) =>
      camera(c, cameraFeed, x + w + 10, 111 + i * 246, cams.length === 1 ? 280 : 231),
    );
  const left = x + 28,
    right = x + W - gap - 28;
  const span = (right - left - (other ? 12 : 0)) / (other ? 2 : 1);
  for (const [i, data] of [f, other].entries()) {
    if (!data) continue;
    const dx = left + i * (span + 12);
    const key = descriptor(data, s);
    const name =
      data.p === 'VOLUME'
        ? key.name + ' · ' + s.floor + ' dBZ · 1×'
        : data.nx || data.json
          ? key.name
          : s.site + '   ' + key.name + '   ' + data.elev.toFixed(1) + '°';
    const size = other ? Math.min(span, 550) : 544;
    box(c, dx, 24, size, 79);
    text(c, name, dx + 16, 56, 24, 'white', 730, 'left', size - 165);
    text(c, stamp(data.time, zone, false, true), dx + size - 14, 55, 18, '#ececee', 520, 'right');
    legend(c, key, dx + 16, 87, size - 32);
  }
  const meta = shot.live
    ? f.json
      ? 'FORECAST'
      : Date.now() - (shot.oldest ?? shot.time) > 600000
        ? 'DELAYED'
        : 'OBSERVED'
    : 'REPLAY';
  const bx = right - 286,
    by = other ? 115 : 24;
  box(c, bx, by, 286, 46);
  text(c, meta, bx + 14, by + 30, 19, shot.live ? '#fff' : '#ffe469', 770);
  text(c, stamp(shot.time, zone, true), right - 14, by + 30, 18, '#fff', 580, 'right');
  if (s.labels) {
    const a = s.polys && !volume ? focused : null;
    const color = a?.color || '#72ff4e';
    const title = a?.title || s.headline || s.place || descriptor(f, s).name;
    const line = a
      ? [
          s.place,
          a.evidence,
          'Until ' + stamp(a.expires, zone),
          Math.max(1, Math.ceil((a.expires - (shot.live ? Date.now() : shot.time)) / 60000)) +
            ' min',
        ]
          .filter(Boolean)
          .join('   •   ')
      : [
          s.headline ? s.place : '',
          volume
            ? (s.view === 'slice' ? 'Slice ' + s.slice + ' km  /  ' : 'Level II  /  ') +
              s.site +
              '  /  ' +
              stamp(f.data.meta.first, zone, false, true) +
              ' – ' +
              stamp(f.time, zone, false, true)
            : f.json
              ? 'Storm Prediction Center'
              : f.nx
                ? 'NOAA MRMS'
                : 'NEXRAD   /   ' + s.site,
        ]
          .filter(Boolean)
          .join('   •   ');
    const bottom = H - 161;
    box(c, left, bottom, Math.min(675, w - 56), 102);
    c.fillStyle = color;
    c.fillRect(left, bottom, 7, 102);
    if (a && s.headline) {
      box(c, left, bottom - 41, Math.min(675, w - 56), 40);
      text(c, s.headline, left + 14, bottom - 13, 20, 'white', 590, 'left', Math.min(645, w - 84));
    }
    text(c, title, left + 24, bottom + 44, 34, '#fff', 760, 'left', Math.min(628, w - 100));
    text(
      c,
      line,
      left + 24,
      bottom + 79,
      21,
      a ? color : '#e0e0e3',
      590,
      'left',
      Math.min(626, w - 100),
    );
    if (s.brand && s.brand.trim() && !cam) {
      box(c, right - 196, H - 119, 196, 60);
      text(c, s.brand, right - 98, H - 80, 26, 'white', 790, 'center', 168);
    }
  }
  if (shot.failed && s.polys && !volume) {
    box(c, left, other ? 170 : 114, 305, 35);
    text(c, 'Warning data unavailable', left + 12, other ? 194 : 138, 19, '#ffe469');
  }
  if (!volume) {
    c.font = '14px Inter';
    c.fillStyle = '#000c';
    c.fillRect(left, H - 30, 520, 26);
    text(
      c,
      'OpenFreeMap  © OpenStreetMap  •  ' +
        (f.json ? 'SPC' : f.nx ? 'MRMS' : 'NEXRAD') +
        (alerts.length && s.polys ? (shot.live ? '  /  NWS' : '  /  NWS via IEM') : ''),
      left + 8,
      H - 12,
      14,
      '#eee',
      480,
    );
  }
}
