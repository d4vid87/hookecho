import { mountDesk, mountWindow } from './desk.mjs';
import { createDeskEditor, labels, midnight } from './layout.mjs';
import { get, field, paintBase, projection, probe, descriptor, surface, W, H } from './radar.mjs';
import { draw, stamp, slate } from './graphics.mjs';
import { warnings, check, presets, motion } from './model.mjs';

// Only the operator controls inherit the theme. Program and clean feed stay unchanged.
const ink = new URLSearchParams(location.hash.slice(1)).get('ink');
if (ink && /^(?:[0-9a-f]{6},){6}[0-9a-f]{6}$/i.test(ink)) {
  const root = document.documentElement, colors = ink.split(',');
  root.toggleAttribute('data-themed', true);
  root.style.colorScheme = parseInt(colors[0].slice(0, 2), 16) > 160 ? 'light' : 'dark';
  ['--ground', '--surface', '--text', '--gold', '--line', '--green'].forEach((key, i) =>
    root.style.setProperty(key, '#' + colors[i]));
}

const $ = (id) => document.getElementById(id),
  all = (q) => Array.from(document.querySelectorAll(q));
const set = (id, text) => {
  if ($(id).textContent !== String(text)) $(id).textContent = text;
};
const msg = (text) => set('message', text);
const pv = $('pv'),
  pg = $('pg'),
  siteList = await (await get('/sites')).json();
const local = ['REF', 'VEL', 'CC', 'ZDR', 'SW', 'KDP'];
let s = {
  ...presets.dallas,
  scenario: 'dallas',
  zone: 'America/Chicago',
  tilt: 0,
  product: 'VEL',
  wipe: 0.5,
  second: 'CC',
  compare: false,
  polys: true,
  labels: true,
  brand: 'HookEcho',
  side: '',
  headline: '',
  alt: false,
  view: '3d',
  pitch: 0.44,
  angle: -0.37,
  floor: 50,
  slice: 0,
  iso: false,
  ink: [],
  focusId: 'auto',
};
let sequence = 0,
  playout;
let pvShot,
  program,
  prior,
  version = 0,
  tool = 'pan',
  playing = false,
  loopTimer,
  drag,
  measure,
  feeds = [],
  token = '',
  sending = false,
  dirty = true,
  heldFrame = null,
  epoch = 0;
const station = (site) => siteList.find((v) => v.id === site),
  isLive = () => s.scenario === 'live';
const copies = (shot) =>
  shot && { ...shot, s: structuredClone(shot.s), cams: shot.cams.slice(), polling: false };
function choose(query, key, value) {
  for (const b of all(query)) {
    const selected = b.dataset[key] === value;
    b.classList.toggle('on', selected);
    b.setAttribute('aria-pressed', selected);
  }
}
let arrangement = midnight('presenter'),
  opened = ['warnings'];
function arrangeControls(layout, previous, restore) {
  arrangement = layout;
  opened = [];
  for (const group of [layout.tabs, layout.other]) {
    const active = group.find((id) => previous.includes(id)) || (!restore && group[0]);
    if (active) opened.push(active);
    for (const id of group) $(id).hidden = id !== active;
  }
  renderControls();
}
function tab(id, collapse = false) {
  if (!collapse) desk.select(id);
  const group = arrangement.tabs.includes(id) ? arrangement.tabs : arrangement.other;
  const next = opened.filter((item) => !group.includes(item));
  if (!collapse) next.push(id);
  arrangeControls(arrangement, next, true);
}
function activate(id) {
  tool = id;
  renderControls();
  pv.style.cursor = id === 'pan' ? 'grab' : 'crosshair';
  measure = null;
  msg(
    {
      track: 'Select a storm feature, advance one scan and select the same feature again.',
      probe: 'Select a radar gate to inspect it privately.',
      pen: 'Draw in Preview. Take to show your marks.',
      circle: 'Drag from the center to set the radius.',
      arrow: 'Drag from the tail to the tip.',
      path: 'Drag along the storm path. This manual illustration will be labeled on Program.',
    }[id] || '',
  );
}
function stop() {
  clearTimeout(loopTimer);
  if (playing) {
    playing = false;
    renderControls();
  }
}
function sourceLabel(shot) {
  if (!shot.live) return stamp(shot.time, shot.s.zone, true);
  const elapsed = Date.now() - (shot.oldest ?? shot.time);
  const age = Math.floor(elapsed / 60000);
  if (!Number.isFinite(age) || age < -1) return 'Check source clock';
  if (shot.expiry) return 'Valid until ' + stamp(shot.expiry, shot.s.zone);
  return (elapsed > 600000 ? 'Delayed · ' : '') + Math.max(0, age) + ' min old';
}
function ready() {
  const failed = !pvShot && $('ready').textContent === 'Unavailable';
  const problem = check(pvShot, Date.now());
  renderControls();
  const issue = failed
    ? 'Preview unavailable. Check station, product and tilt.'
    : pvShot &&
      (problem ||
        (pvShot.failed && 'Warnings unavailable. Verify the official feed.') ||
        (pvShot.partial && 'Map incomplete. Check the connection.'));
  $('issue').hidden = !issue;
  $('ready').title = issue || '';
  set('reason', issue || '');
  if (pvShot)
    set(
      'mode',
      (pvShot.live
        ? 'Live data'
        : { dallas: 'Dallas replay', moore: 'Moore replay', studio: 'Studio replay' }[
            pvShot.s.scenario
          ]) +
        ' · ' +
        sourceLabel(pvShot),
    );
  set(
    'held',
    program
      ? (program.live ? 'Held scan' : 'Replay') +
          ' · ' +
          stamp(program.time, program.s.zone, false, true) +
          ' · ' +
          sourceLabel(program)
      : 'Standby slate',
  );
  set(
    'ready',
    failed ? 'Unavailable' : !pvShot ? 'Preparing' : problem || (issue ? 'Check source' : 'Ready'),
  );
  $('ready').style.color = problem || issue ? 'var(--gold)' : 'var(--green)';
}
function programDraw() {
  draw(pg, program);
  dirty = true;
  set('gm', program ? summary(program) : 'Standby slate');
}
function stopPlayout() {
  sequence++;
  clearTimeout(playout);
  setSequence('idle');
}
function cut(next, automated = false) {
  if (!automated) stopPlayout();
  if (next && check(next, Date.now())) return;
  prior = program;
  program = copies(next);
  programDraw();
  ready();
}
function summary(shot) {
  return [
    shot.f.nx ? 'MRMS' : shot.f.json ? 'SPC' : shot.s.site,
    descriptor(shot.f, shot.s).name + (shot.other ? ' / ' + shot.other.p : ''),
  ].join('  ·  ');
}
function busy(text) {
  pvShot = null;
  set('ready', 'Preparing');
  ready();
  $('wait').hidden = false;
  set('wait', text);
  set('pm', '');
}
// Only pass UI data to the desk. The radar frames, cameras and output lease stay here.
let angles = [],
  source = '',
  recap = '',
  connecting = false,
  follow = true;
let saved = [],
  selectedShot = null,
  nextShot = 0,
  sequenceState = 'idle';
function renderControls() {
  const now = Date.now();
  const localProduct = local.includes(s.product);
  const scans = localProduct || s.product === 'VOLUME';
  const alerts = pvShot?.alerts ?? [];
  const focused = alerts.find((a) => a.id === s.focusId);
  renderDesk(
    {
      layout: arrangement,
      opened,
      tool,
      view: { ...s },
      local: localProduct,
      hasPreview: !!pvShot,
      canTake: !drag && !check(pvShot, now),
      canRestore: !check(prior, now),
      canSave: !!pvShot && !drag,
      canUndo: !!s.ink.length && !drag,
      source,
      playing,
      angles,
      index: s.scans?.indexOf(s.object) ?? -1,
      scans: scans ? s.scans?.length || 0 : 0,
      when: scans ? s.object.slice(13, 15) + ':' + s.object.slice(15, 17) + 'Z' : 'Latest',
      alerts,
      failed: !!pvShot?.failed,
      at: pvShot?.live ? now : (pvShot?.time ?? now),
      evidence: focused
        ? [focused.office, 'Until ' + stamp(focused.expires, s.zone), focused.motion]
            .filter(Boolean)
            .join('  ·  ')
        : '',
      shots: saved,
      selected: selectedShot,
      sequence: sequenceState,
      recap,
      connecting,
    },
    bindings,
  );
}
async function bulletin(s, time) {
  const live = s.scenario === 'live';
  // A slow archive lookup must not hold up a rehearsal for the full upstream retry cycle.
  const options = live ? undefined : { signal: AbortSignal.timeout(5000) };
  const json = await (await get('/warnings?time=' + (live ? 'live' : time), options)).json();
  if (live && !(Math.abs(Date.now() - Date.parse(json.updated)) < 120000))
    throw Error('Alert snapshot out of date');
  return warnings(json, live ? Date.now() : time, station(s.site), live);
}
function frameWarning(a) {
  if (!a || !pvShot?.alerts.includes(a)) return;
  stop();
  Object.assign(s, {
    lon: a.lon,
    lat: a.lat,
    z: 10,
    focusId: a.id,
    place: a.label,
    polys: true,
    ink: [],
    product: local.includes(s.product) ? s.product : 'REF',
  });
  stage();
}
function diagnose() {
  s.second = 'CC';
  s.compare = true;
  s.wipe = 0.5;
  product('VEL');
}
$('retry').onclick = () => $('refresh').click();
function refreshGraphics() {
  if (!pvShot) return;
  pvShot.s = structuredClone(s);
  draw(pv, pvShot);
  ready();
}
async function prepare(state, cams) {
  const snapshot = structuredClone(state);
  const [f, other] = await Promise.all([
    field(snapshot),
    snapshot.compare ? field(snapshot, snapshot.second) : null,
  ]);
  const live = snapshot.scenario === 'live';
  const time = Math.max(f.time, other?.time || 0);
  snapshot.zone = f.tz || snapshot.zone || 'UTC';
  const [map, list] = await Promise.all([
    paintBase(snapshot, f, other),
    bulletin(snapshot, time).catch(() => null),
  ]);
  if (list && snapshot.focusId === 'auto') snapshot.focusId = list[0]?.id || '';
  return {
    ...map,
    s: snapshot,
    live,
    oldest: other ? Math.min(f.time, other.time) : undefined,
    time,
    expiry: f.expiry,
    f,
    other,
    alerts: list || [],
    failed: !list,
    checked: Date.now(),
    cams: cams.slice(),
  };
}
async function stage({ reload = false, initial = false, latest = false, cueId = null } = {}) {
  cancelDrag();
  clearTimeout(loopTimer);
  const current = ++version;
  selectedShot = cueId;
  recap = '';
  set('detail', '');
  set('mode', isLive() ? 'Live data' : 'Replay');
  busy('Preparing ' + s.site + '  ·  ' + s.product + '…');
  msg('');
  try {
    if (reload) {
      const now = Date.now(),
        day = isLive() ? new Date(now).toISOString().slice(0, 10) : s.day;
      const lookup = async (day) => (await get('/scans?site=' + s.site + '&day=' + day)).json();
      let names = await lookup(day);
      if (current !== version) return;
      if (isLive() && names.length < 6)
        names = (await lookup(new Date(now - 86400000).toISOString().slice(0, 10))).concat(names);
      if (current !== version) return;
      if (!names.length) throw Error('No completed scans. Try another radar.');
      const pos = names.indexOf(s.object);
      if (!isLive() && pos < 0) throw Error('Archive scan unavailable');
      s.scans = isLive() ? names.slice(-8) : names.slice(Math.max(0, pos - 4), pos + 5);
      if (latest || !s.scans.includes(s.object)) {
        if (s.object !== s.scans.at(-1)) s.ink = [];
        s.object = s.scans.at(-1);
      }
      renderControls();
    }
    if (!s.scans) throw Error('Refresh to load scans');
    const shot = await prepare(s, feeds);
    if (current !== version) return;
    s.zone = shot.s.zone;
    s.focusId = shot.s.focusId;
    if (shot.f.angles) angles = shot.f.angles;
    source = s.site + ' • ' + (shot.f.json ? 'SPC' : shot.f.nx ? 'MRMS' : 'Level II');
    pvShot = shot;
    // Carry only the primary radar view. Graphics, cameras and output stay here.
    const { site, lon, lat, z, product, tilt, object } = shot.s;
    const view = [site, lon, lat, z];
    // Radar seeks by volume start, even when the sweep ends nearer the next volume.
    if (!shot.live) {
      const start = object.slice(13, 19);
      view.push(`${shot.s.day}T${start.slice(0, 2)}:${start.slice(2, 4)}:${start.slice(4)}Z`);
    }
    if (local.includes(product)) view.push(product, tilt);
    else view.push('REF', 0);
    $('back-to-radar').hash = 'goto=' + view.join(',');
    refreshGraphics();
    $('wait').hidden = true;
    set('pm', summary(shot));
    const time = (f) => stamp(f.time, s.zone, false, true);
    set(
      'detail',
      [
        time(shot.f),
        shot.other ? time(shot.other) : '',
        shot.partial ? 'Map tiles incomplete' : '',
        shot.f.nx
          ? 'Regional display grid'
          : shot.f.json
            ? 'Forecast valid to ' + stamp(shot.expiry, s.zone)
            : s.product === 'VOLUME'
              ? 'Reflectivity • reconstructed volume'
              : s.product === 'VEL'
                ? 'Raw radial velocity • may alias'
                : 'Sweep end',
        check(shot, Date.now()),
      ]
        .filter(Boolean)
        .join('  ·  '),
    );
    if (initial && !program && epoch === 0 && s.scenario === 'dallas') {
      const first = await prepare({ ...s, product: 'REF', compare: false }, []);
      if (current !== version) return;
      if (!program && epoch === 0 && !token) {
        cut(first);
        save(first);
        save(shot);
      }
    }
    if (playing) loopTimer = setTimeout(() => step(1, true), 850);
  } catch (e) {
    if (current !== version) return;
    stop();
    if (!pvShot) {
      busy(e.message);
      set('ready', 'Unavailable');
      ready();
      set('detail', 'Check the product, tilt and station, then Refresh.');
    } else msg(e.message);
  }
}
function step(by, wrap = false) {
  if (!s.scans?.length) return;
  const i = s.scans.indexOf(s.object) + by;
  if (!wrap) stop();
  s.object = s.scans[(i + s.scans.length) % s.scans.length];
  s.ink = [];
  stage();
}
function product(id) {
  stop();
  s.product = id;
  if (!local.includes(id)) s.compare = false;
  if (s.compare && s.second === id) s.second = id === 'VEL' ? 'REF' : 'VEL';
  s.ink = [];
  stage();
}
function setSequence(value) {
  sequenceState = value;
  desk.updateAvailability();
  renderControls();
}
async function run() {
  if (sequenceState !== 'idle') return stopPlayout();
  const items = saved.map((item) => item.state);
  if (
    items.length < 2 ||
    items.some((item) => item.scenario === 'live' || item.object !== items[0].object)
  )
    return msg('Use at least two replay shots from one volume for a sequence.');
  const serial = ++sequence;
  setSequence('preparing');
  msg('Preparing replay shots…');
  const shots = [];
  try {
    for (const state of items) {
      const entry = await prepare(state, []);
      if (serial !== sequence) return;
      if (entry.failed || entry.partial) throw Error('Incomplete source. Program held.');
      shots.push(entry);
    }
    msg('Replay sequence running. Take, Restore previous or Standby interrupts it.');
    setSequence('playing');
    let index = 0;
    function advance() {
      if (serial !== sequence) return;
      cut(shots[index++ % shots.length], true);
      playout = setTimeout(advance, 5000);
    }
    advance();
  } catch (e) {
    if (serial === sequence) {
      stopPlayout();
      msg(e.message);
    }
  }
}
function cue(id) {
  const index = saved.findIndex((item) => item.id === selectedShot);
  const item =
    id == null ? saved[(index + 1) % saved.length] : saved.find((item) => item.id === id);
  if (!item) return;
  stop();
  feeds = [];
  measure = null;
  s = structuredClone(item.state);
  stage({ cueId: item.id });
}
function moveShot(id, by) {
  const index = saved.findIndex((item) => item.id === id);
  if (index < 0 || !saved[index + by]) return;
  stopPlayout();
  const next = saved.slice();
  const [item] = next.splice(index, 1);
  if (by) next.splice(index + by, 0, item);
  else if (selectedShot === id) selectedShot = null;
  saved = next;
  renderControls();
}
function save(shot) {
  if (!shot) return;
  if (saved.length >= 12) return msg('Remove a shot before adding another.');
  if (shot.cams.length)
    return msg('Choose Map only before saving. Cameras require a fresh rights check.');
  const state = structuredClone(shot.s);
  const full = surface(),
    thumb = document.createElement('canvas');
  draw(full, shot);
  thumb.width = 352;
  thumb.height = 198;
  thumb.getContext('2d').drawImage(full, 0, 0, 352, 198);
  saved = [
    ...saved,
    {
      id: ++nextShot,
      state,
      image: thumb.toDataURL('image/jpeg'),
      label: state.site + ' · ' + state.product + (state.compare ? ' / ' + state.second : ''),
      when: (shot.live ? 'Live' : 'Replay') + ' · ' + stamp(shot.time, state.zone),
      title: state.place + ' · ' + stamp(shot.time, state.zone, true),
    },
  ];
  renderControls();
}
function layout(id) {
  choose('[data-layout]', 'layout', id);
  document.body.classList.toggle('director', id === 'director');
  desk.switchMode(id);
}
for (const b of all('[data-layout]')) b.onclick = () => layout(b.dataset.layout);
function change(patch) {
  if ('side' in patch) s.ink = [];
  Object.assign(s, patch);
  if (
    'wipe' in patch ||
    'alt' in patch ||
    (s.product === 'VOLUME' &&
      ['view', 'iso', 'pitch', 'slice', 'angle', 'floor'].some((key) => key in patch))
  ) {
    stage();
  } else if (pvShot) refreshGraphics();
  else renderControls();
}
function scenario(scenario) {
  stop();
  measure = null;
  feeds = [];
  const site = station(s.site);
  Object.assign(s, presets[scenario] || { place: site.city, lon: site.lon, lat: site.lat, z: 9 }, {
    scenario,
    scans: null,
    product: 'REF',
    compare: false,
    tilt: 0,
    ink: [],
    focusId: scenario === 'live' ? '' : 'auto',
    headline: '',
  });
  stage({ reload: true, latest: isLive() });
}
function site(id) {
  stop();
  measure = null;
  const a = station(id);
  Object.assign(s, {
    site: a.id,
    lon: a.lon,
    lat: a.lat,
    z: 9,
    tilt: 0,
    place: a.city + ', ' + a.state,
    scans: null,
    focusId: '',
    ink: [],
    zone: a.tz,
  });
  stage({ reload: true, latest: true });
}
$('refresh').onclick = () => {
  stop();
  stage({ reload: true, latest: isLive() });
};
function tiltTo(value) {
  stop();
  s.tilt = value;
  s.ink = [];
  stage();
}
function compare(second) {
  s.compare = second ? true : !s.compare;
  if (second) s.second = second;
  product(local.includes(s.product) ? s.product : 'REF');
}
function region() {
  const a = station(s.site);
  Object.assign(s, {
    focusId: '',
    z: 8.2,
    lat: a.lat,
    lon: a.lon,
    place: a.city + ' area',
    tilt: 0,
    compare: false,
  });
  product('REF');
}
function volume() {
  tab('depth');
  product('VOLUME');
}
function loop() {
  if (playing) return stop();
  playing = true;
  step(1, true);
}
function scanTo(index) {
  if (!s.scans?.[index]) return;
  stop();
  s.object = s.scans[index];
  s.ink = [];
  stage();
}
function take() {
  if (drag || desk.editing || !pvShot) return;
  stop();
  epoch++;
  cut(pvShot);
}
function back() {
  if (prior && !desk.editing) {
    epoch++;
    cut(prior);
  }
}
function safe() {
  epoch++;
  if (program) cut(null);
  else stopPlayout();
}
function erase(clear) {
  cancelDrag();
  if (clear) s.ink = [];
  else s.ink.pop();
  refreshGraphics();
}
$('help').onclick = () => $('guide').showModal();
$('close').onclick = () => $('guide').close();
function zoom(delta) {
  if (s.product === 'VOLUME') return;
  s.z = Math.min(13.9, Math.max(5, s.z + delta));
  s.ink = [];
  stage();
}
pv.onwheel = (e) => {
  e.preventDefault();
  zoom(-0.35 * Math.sign(e.deltaY));
};
function position(e) {
  const r = pv.parentElement.getBoundingClientRect();
  return [((e.clientX - r.left) / r.width) * W, ((e.clientY - r.top) / r.height) * H];
}
pv.onpointerdown = (e) => {
  if (!pvShot || drag || e.button !== 0) return;
  stop();
  const [x, y] = position(e),
    offset = (s.side === 'left' ? 150 : s.side === 'right' ? -150 : 0) - (feeds.length ? 210 : 0);
  const xy = projection(s).geo(x - offset, y);
  if (tool === 'probe' || tool === 'track') {
    const left = s.side === 'left' ? 300 : 0,
      right = W - (s.side === 'right' ? 300 : 0) - (feeds.length ? 420 : 0);
    if (x < left || x > right) return msg('Select a point inside the map.');
    if (s.product === 'VOLUME') return msg('Return to a 2D product to measure.');
    const f = pvShot.other && x - offset > W * s.wipe ? pvShot.other : pvShot.f;
    if (tool === 'probe')
      return msg(
        [
          xy[1].toFixed(3) + '°, ' + xy[0].toFixed(3) + '°',
          f.p,
          probe(f, xy),
          stamp(f.time, s.zone, false, true),
        ].join('   ·   '),
      );
    if (!local.includes(f.p)) return msg('Choose a Level II product first.');
    const next = { xy, time: f.time, product: f.p, site: s.site, tilt: s.tilt };
    if (!measure) {
      measure = next;
      return msg('First point set. Advance to a later scan and select the same feature.');
    }
    const result = motion(measure, next);
    if (!result || measure.site !== s.site || measure.product !== f.p || measure.tilt !== s.tilt)
      return msg('Use a later scan of the same station, product and tilt.');
    measure = null;
    return msg(
      'Manual motion estimate  ·  ' +
        Math.round(result.mph) +
        ' mph toward ' +
        Math.round(result.heading) +
        '° true  ·  ' +
        result.km.toFixed(1) +
        ' km in ' +
        Math.round(result.seconds) +
        ' s  ·  Not official motion',
    );
  }
  pv.setPointerCapture(e.pointerId);
  drag = { x, y, tool, id: e.pointerId };
  ready();
  if (tool !== 'pan') drag.mark = { type: tool, points: [[x, y]] };
};
pv.onpointermove = (e) => {
  if (drag?.id !== e.pointerId || !pvShot) return;
  const [x, y] = position(e);
  if (drag.mark) {
    extendMark(drag.mark, x, y);
    draw(pv, { ...pvShot, s: { ...s, ink: [...s.ink, drag.mark] } });
  } else if (s.product !== 'VOLUME')
    pv.style.transform =
      'translate(' + ((x - drag.x) / W) * 100 + '%,' + ((y - drag.y) / H) * 100 + '%)';
};
function extendMark({ type, points }, x, y) {
  if (type === 'arrow' || type === 'circle') points[1] = [x, y];
  else points.push([x, y]);
}
function cancelDrag() {
  if (!drag) return;
  drag = null;
  pv.style.transform = '';
  refreshGraphics();
}
pv.onlostpointercapture = pv.onpointercancel = (e) => {
  if (drag?.id === e.pointerId) cancelDrag();
};
pv.onpointerup = (e) => {
  if (drag?.id !== e.pointerId) return;
  const [x, y] = position(e),
    dx = x - drag.x,
    dy = y - drag.y,
    pan = drag.tool === 'pan';
  if (drag.mark && (drag.mark.points.length > 2 || Math.hypot(dx, dy) > 2)) {
    extendMark(drag.mark, x, y);
    s.ink.push(drag.mark);
  }
  drag = null;
  pv.style.transform = '';
  if (pan && Math.abs(dx) + Math.abs(dy) > 4) {
    if (s.product === 'VOLUME') {
      s.angle = ((s.angle + dx / 220 + 3 * Math.PI) % (2 * Math.PI)) - Math.PI;
      s.pitch = Math.max(0.12, Math.min(1.45, s.pitch + dy / 250));
    } else {
      const [lon, lat] = projection(s).geo(W / 2 - dx, H / 2 - dy);
      s.lon = Math.max(-179, Math.min(179, lon));
      s.lat = Math.max(-80, Math.min(80, lat));
    }
    s.ink = [];
    stage();
  } else refreshGraphics();
};
// Stream Deck's System Hotkey sends the same focused browser shortcuts as a keyboard.
const commands = {
  cue: 'Cue next',
  take: 'Take to Program',
  back: 'Restore previous',
  safe: 'Standby',
  frame: 'Frame warning',
  diagnose: 'Velocity + CC',
  storm: 'Draw storm path',
  clear: 'Clear marks',
  save: 'Save shot',
  next: 'Next scan',
  prev: 'Previous scan',
  refresh: 'Refresh Preview',
  loop: 'Loop Preview',
  undo: 'Undo',
  off: 'Unassigned',
};
const defaults = ['cue', 'frame', 'diagnose', 'storm', 'clear', 'save', 'back', 'safe', 'take'];
let bindings = defaults.map((fallback, i) => {
  try {
    const value = localStorage.getItem('broadcast.hotkey.' + i);
    if (Object.hasOwn(commands, value)) return value;
  } catch {
    // Private windows can use in-memory bindings.
  }
  return fallback;
});
function bind(index, value) {
  bindings = bindings.with(index, value);
  try {
    localStorage.setItem('broadcast.hotkey.' + index, value);
  } catch {
    msg('Shortcuts are available for this session only.');
  }
}
document.onkeydown = (e) => {
  if (
    desk.editing ||
    (e.key === ' ' && e.target.matches('#editDesk,[data-layout]')) ||
    (drag && e.key !== 'Escape') ||
    document.querySelector('dialog[open]') ||
    e.repeat ||
    e.target.matches('input,textarea,select') ||
    e.ctrlKey ||
    e.metaKey ||
    e.altKey
  )
    return;
  if (e.shiftKey) {
    const slot = /^Digit([1-9])$/.exec(e.code);
    if (slot) {
      e.preventDefault();
      $(bindings[Number(slot[1]) - 1])?.click();
    }
    return;
  }
  const action = {
    ' ': 'take',
    b: 'back',
    c: 'clear',
    Escape: 'safe',
    ArrowLeft: 'prev',
    ArrowRight: 'next',
  }[e.key];
  if (action) {
    e.preventDefault();
    $(action).click();
  } else if (e.key === 'd' || e.key === 'p') activate(e.key === 'd' ? 'pen' : 'pan');
  // Numeric shortcuts keep their established product bindings after reordering.
  else if (/^[1-6]$/.test(e.key)) product(local[+e.key - 1]);
};

const cameras = new Set();
async function camera(el) {
  const [src, label, authorized] = el.querySelectorAll('input');
  if (!src.value) return;
  const url = new URL(src.value),
    credit = label.value.trim();
  if (!authorized.checked || !credit || url.protocol !== 'https:' || url.username || url.password)
    throw Error('Use an approved HTTPS source with credit.');
  const video = document.createElement('video');
  video.crossOrigin = 'anonymous';
  video.muted = true;
  video.playsInline = true;
  let hls,
    last = 0;
  const original = src.value;
  const feed = {
    video,
    credit,
    ready: () =>
      authorized.checked &&
      src.value === original &&
      label.value.trim() === credit &&
      video.readyState >= 2 &&
      !video.paused &&
      performance.now() - last < 2200,
    destroy: () => {
      hls?.destroy();
      video.pause();
      video.removeAttribute('src');
      video.load();
      cameras.delete(feed);
    },
  };
  if (url.pathname.endsWith('.m3u8') && !video.canPlayType('application/vnd.apple.mpegurl')) {
    if (!window.Hls)
      await new Promise((ok, fail) => {
        const js = document.createElement('script');
        js.src = '/hls.js';
        js.onload = ok;
        js.onerror = () => fail(Error('HLS unavailable'));
        document.head.append(js);
      });
    hls = new window.Hls();
    hls.loadSource(url.href);
    hls.attachMedia(video);
  } else video.src = url.href;
  try {
    await Promise.race([
      new Promise((ok, fail) => {
        let frames = 0;
        function frame() {
          last = performance.now();
          if (++frames === 3) ok();
          if (!video.paused) video.requestVideoFrameCallback(frame);
        }
        video.play().then(() => video.requestVideoFrameCallback(frame), fail);
      }),
      new Promise((_, fail) => setTimeout(() => fail(Error('Video stalled or blocked')), 10000)),
    ]);
    cameras.add(feed);
    return feed;
  } catch (e) {
    feed.destroy();
    throw e;
  }
}
async function connect() {
  connecting = true;
  renderControls();
  msg('Checking camera frames…');
  try {
    const next = await Promise.all(Array.from($('feeds').children, camera));
    feeds = next.filter(Boolean);
    if (!feeds.length) throw Error('Add an approved camera.');
    stage();
  } catch (e) {
    msg(e.message);
  } finally {
    connecting = false;
    renderControls();
  }
}
$('setup').onclick = () => {
  set('copied', '');
  $('obs').showModal();
};
$('done').onclick = () => $('obs').close();
$('address').value = location.origin + '/program';
$('copy').onclick = async () => {
  try {
    await navigator.clipboard.writeText($('address').value);
    set('copied', 'Address copied.');
  } catch {
    $('address').select();
    set('copied', 'Copy the selected address manually.');
  }
};
function connection(connected = false) {
  const status = !token ? 'Output off' : connected ? 'Feed connected' : 'Waiting for feed';
  set('output', token ? status : 'Local only');
  set('connection', status);
  set('obsState', status);
  $('setup').classList.toggle('connected', connected);
}
const post = async (path, body) => {
  const r = await fetch('/' + path, {
    method: 'POST',
    headers: { 'X-Director': token || 'request' },
    body,
    signal: AbortSignal.timeout(2500),
  });
  if (!r.ok) throw Error(await r.text());
  return r.json();
};
function armed(value) {
  $('arm').inert = desk.editing && !value;
  token = value;
  set('arm', token ? 'Disarm' : 'Arm output');
  $('arm').classList.toggle('on', !!token);
  document.body.classList.toggle('armed', !!token);
  connection();
  heldFrame = null;
  dirty = true;
}
$('arm').onclick = async () => {
  $('arm').disabled = true;
  try {
    if (token) {
      await post('stop');
      armed('');
    } else armed((await post('arm')).owner);
  } catch (e) {
    msg(e.message);
    armed('');
  } finally {
    $('arm').disabled = false;
  }
};
let heartbeat = 0;
setInterval(async () => {
  if (pvShot?.cams.some((c) => !c.ready())) {
    pvShot.cams = [];
    feeds = [];
    msg('Camera unavailable. Preview returned to the map.');
    draw(pv, pvShot);
    ready();
  }
  if (pvShot?.cams.length) {
    draw(pv, pvShot);
    ready();
  }
  if (program?.cams.some((c) => !c.ready())) {
    program.cams = [];
    programDraw();
    msg('Camera unavailable. Program returned to the map.');
  }
  if (program?.cams.length) programDraw();
  if (!token || sending || (!dirty && performance.now() - heartbeat < 1000)) return;
  sending = true;
  // Renew a held shot without waiting for another canvas encode. A redraw
  // during encoding must still publish on the next tick, including camera video.
  const session = token,
    frame = program,
    cached = dirty ? null : heldFrame;
  dirty = false;
  try {
    const blob = cached ?? (await new Promise((resolve) => pg.toBlob(resolve, 'image/jpeg', 0.94)));
    if (!blob || session !== token || frame !== program) return;
    heldFrame = blob;
    const status = await post('publish', blob);
    if (session === token) connection(status.connected);
    heartbeat = performance.now();
  } catch (e) {
    if (token === session) {
      armed('');
      msg(e.message);
    }
  } finally {
    sending = false;
  }
}, 100);
function updateLive(shot) {
  if (!shot?.live) return;
  const keep = shot.alerts.filter(
    (a) => a.expires > Date.now() && Date.now() - shot.checked < 90000,
  );
  if (keep.length !== shot.alerts.length || Date.now() - shot.checked >= 90000) {
    shot.alerts = keep;
    shot.failed = true;
  }
}
setInterval(() => {
  set('clock', stamp(Date.now(), 'UTC', false, true));
  for (const cam of cameras)
    if (
      !connecting &&
      !feeds.includes(cam) &&
      ![prior, program, pvShot].some((x) => x?.cams.includes(cam))
    )
      cam.destroy();
  for (const shot of [program, prior, pvShot]) updateLive(shot);
  if (program) {
    if (check(program, Date.now())) {
      cut(null);
      msg('Source expired. Program is on standby.');
    } else if (program.live) programDraw();
  }
  if (pvShot?.live && !drag) {
    draw(pv, pvShot);
  }
  ready();
}, 1000);
setInterval(async () => {
  for (const shot of [program, prior, pvShot]) {
    if (!shot?.live || shot.polling) continue;
    shot.polling = true;
    try {
      shot.alerts = await bulletin(shot.s, Date.now());
      shot.failed = false;
      shot.checked = Date.now();
      if (shot === program) programDraw();
      if (shot === pvShot && !drag) {
        draw(pv, shot);
        ready();
      }
    } catch {
      shot.failed = true;
    } finally {
      shot.polling = false;
    }
  }
  if (isLive() && follow && !playing && !drag && pvShot && s.object === s.scans?.at(-1))
    stage({ reload: true, latest: true });
}, 35000);
function report(text) {
  recap = text;
  renderControls();
}
async function reports() {
  const shot = pvShot;
  if (!shot) return msg('Wait for Preview first.');
  const at = shot.live ? Date.now() : shot.time;
  report('Loading local reports…');
  try {
    const json = await (await get('/reports?time=' + at)).json();
    if (shot !== pvShot) return;
    const st = station(shot.s.site);
    const lines = json.features
      .map((f) => f.properties)
      .filter((p) => {
        const id = p.product_id || '';
        const issued = Date.UTC(
          +id.slice(0, 4),
          +id.slice(4, 6) - 1,
          +id.slice(6, 8),
          +id.slice(8, 10),
          +id.slice(10, 12),
        );
        return (
          issued + 60000 <= at &&
          Date.parse(p.valid) <= at &&
          Date.parse(p.valid) >= at - 7200000 &&
          motion({ xy: [st.lon, st.lat], time: 0 }, { xy: [p.lon, p.lat], time: 1 }).km <= 240
        );
      })
      .sort((a, b) => Date.parse(b.valid) - Date.parse(a.valid))
      .map((p) => [stamp(p.valid, shot.s.zone), p.city, p.typetext, p.source].join(' · '));
    report(
      'IEM • Previous 2 hours • Preliminary reports\n' +
        ([...new Set(lines)].slice(0, 12).join('\n') || 'No matching reports returned.'),
    );
  } catch {
    if (shot === pvShot) report('Reports unavailable');
  }
}
const renderDesk = mountDesk(
  {
    tool: activate,
    zoom,
    erase,
    product,
    tab,
    step,
    loop,
    scan: scanTo,
    tilt: tiltTo,
    take,
    back,
    safe,
    scenario,
    site,
    region,
    compare,
    volume,
    change,
    follow: (value) => {
      follow = value;
    },
    frame: (id) => {
      const alerts = pvShot?.alerts;
      frameWarning(alerts?.find((a) => a.id === (id ?? s.focusId)) || (id == null && alerts?.[0]));
    },
    diagnose,
    connect,
    drop: () => {
      feeds = [];
      stage();
    },
    save: () => save(pvShot),
    cue,
    run,
    move: moveShot,
    reports,
    bind: (index, name) => {
      bind(index, name);
      renderControls();
    },
    reset: () => {
      defaults.forEach((name, i) => bind(i, name));
      renderControls();
    },
  },
  { sites: siteList, labels, commands },
);
const desk = createDeskEditor({
  mountWindow,
  openTabs: () => opened,
  arrangeControls,
  cancelDrag,
  msg,
  playingShots: () => sequenceState !== 'idle',
});
layout('presenter');
activate('pan');
tab('warnings');
slate(pg);
set('gm', 'Standby slate');
const params = new URLSearchParams(location.hash.slice(1)),
  launch = station(params.get('site')),
  scan = params.get('scan'),
  selected = params.get('product') || 'REF',
  tilt = Number(params.get('tilt'));
if (
  launch &&
  local.includes(selected) &&
  Number.isInteger(tilt) &&
  tilt >= 0 &&
  tilt <= 40 &&
  scan &&
  (scan === 'live' ||
    (scan.startsWith(launch.id) && /^[A-Z0-9]{4}\d{8}_\d{6}_V0\d(\.gz)?$/.test(scan)))
) {
  Object.assign(s, {
    scenario: scan === 'live' ? 'live' : 'studio',
    site: launch.id,
    object: scan,
    day: scan.slice(4, 8) + '-' + scan.slice(8, 10) + '-' + scan.slice(10, 12),
    place: launch.city,
    lat: launch.lat,
    lon: launch.lon,
    z: 9,
    zone: launch.tz,
    focusId: '',
    product: selected,
    tilt,
  });
} else if (params.has('site') || params.has('scan')) {
  busy('Invalid station, scan or product. Choose a scenario to continue.');
  set('ready', 'Unavailable');
}
if ($('ready').textContent !== 'Unavailable')
  stage({ reload: true, initial: true, latest: isLive() });
