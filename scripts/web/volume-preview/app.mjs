import {
  decode,
  visibleCells,
  volumeFilter,
  horizontal,
  transect,
  swing,
  sectionCells,
  remember,
  parallel,
  products,
  reading,
  included,
} from './data.mjs';
import { camera, prepare, render, rgb } from './render.mjs';
import { groundStyle } from './ground.mjs';
// Follow the radar's active colorway, including while the map and volume are split.
function syncTheme() {
  let current, colors, ground;
  try {
    const theme = window.parent.__hookechoTheme;
    if (theme) {
      current = theme.current;
      ground = theme.ground;
      colors = theme.themes.find(([key]) => key === current)?.[3];
    } else if (window.parent === window) {
      ({ current, colors, ground } = JSON.parse(localStorage.getItem('hookecho-ui-ink') || '{}'));
    }
  } catch { /* A standalone study can run without access to radar preferences. */ }
  const picker = $('basemap');
  if (state.theme !== current) picker.value = 'radar';
  state.theme = current;
  const radar = groundStyle(ground);
  picker.options[0].textContent = 'Radar · ' + radar.name;
  state.ground = groundStyle(radar, picker.value);
  canvas.dataset.basemap = state.ground.slug;
  $('mapSource').textContent = state.ground.name + ' · Basemap';
  // Raster attribution and tile failures are already painted by ground().
  $('mapSource').hidden = ['aerial', 'ridge', 'orbit'].includes(state.ground.slug);
  if (state.data) draw();
  if (!Array.isArray(colors) || colors.length !== 7 ||
      !colors.every(c => /^#[0-9a-f]{6}([0-9a-f]{2})?$/i.test(c))) return;
  const root = document.documentElement;
  root.toggleAttribute('data-themed', current !== 'Midnight');
  root.style.colorScheme = parseInt(colors[0].slice(1, 3), 16) > 160 ? 'light' : 'dark';
  ['--ground', '--panel', '--text', '--accent', '--line', '--selected'].forEach((key, i) =>
    root.style.setProperty(key, current === 'Midnight' ? '' : colors[i]));
  if (state.data) profile();
}
const $ = (id) => document.getElementById(id);
import { mountChrome } from './window-flex.mjs';
import { volumeVoice } from './voice.mjs';
const canvas = $('scene'),
  layer = document.createElement('canvas');
import { editor } from './opacity.mjs';
import { arrange } from './layout.mjs';
const state = {
  redraw: () => draw(),
  marker: false,
  view: '3d',
  iso: false,
  slice: 0,
  scale: 1,
  floor: 35,
  selected: -1,
};
mountChrome(products, volumeVoice($, state));
syncTheme();
$('basemap').onchange = syncTheme;
if (window.parent === window) {
  window.addEventListener('storage', (event) => {
    if (event.key === 'hookecho-ui-ink' || event.key === null) syncTheme();
  });
} else {
  // The host owns the listener lifetime, even if a frame closes mid-load.
  window.addEventListener('hookecho-theme', syncTheme);
}
import { evolution } from './evolution.mjs';
let updateTrends;
import { loadGeography } from './geography.mjs';
state.overlays = {};
for (const toggle of $('groundLayers').querySelectorAll('input')) {
  state.overlays[toggle.id] = toggle.checked;
  toggle.onchange = () => {
    state.overlays[toggle.id] = toggle.checked;
    if (state.geo) refreshGround();
  };
}
function refreshGround() {
  updateTrends?.();
  const geo = state.geo;
  $('coverage').textContent = Object.entries(geo.status)
    .map(([k, v]) => k + ' ' + (geo[k]?.length ?? v))
    .join(' · ');
  const missing = Object.keys(geo.status).filter(
    (k) =>
      geo.status[k] === 'Unavailable' &&
      (state.overlays[k] ||
        (k === 'map' && (state.overlays.roads || state.overlays.towns || state.overlays.borders))),
  );
  $('credits').textContent =
    (missing.length ? missing.join(', ') + ' unavailable · ' : '') + '© OpenStreetMap · OpenFreeMap · IEM';
  if (state.data) draw();
}
const setCurve = editor($, state, draw, rgb, products, reading);
function legend() {
  const product = state.data?.product ?? 'ref';
  const { unit, label, min, max, step, ticks, description, name } = products[product];
  Object.assign($('floor'), { min, max, step });
  $('fieldName').textContent = name;
  $('product').title = name;
  $('profileField').textContent = name + ' · ' + unit;
  $('units').textContent = product === 'vel' ? 'm/s' : unit;
  $('unit').textContent = unit;
  $('minimum').textContent = label;
  $('aggregation').textContent = description;
  $('profile').setAttribute('aria-label', name + ' by height. Select a bar or use up and down arrows.');
  $('empty').textContent = 'No samples in filter. Adjust the threshold or slice.';
  $('ramp').style.background =
    'linear-gradient(90deg,' + ticks.map((v) => rgb(v, product, state.alternate)).join(',') + ')';
  $('ticks').replaceChildren(
    ...ticks.map((v, i) => {
      const span = document.createElement('span');
      span.style.left = 100 * (v - ticks[0]) / (ticks.at(-1) - ticks[0]) + '%';
      if (v === 0) span.className = 'zero';
      span.textContent = (i === 0 ? '≤' : i === ticks.length - 1 ? '≥' : '') + v;
      return span;
    }),
  );
  $('direction').hidden = !['vel', 'srv'].includes(product);
  setCurve(product);
}
const clock = (t) => new Date(t).toISOString().slice(11, 19);
let frame,
  settle,
  pick,
  drag,
  request,
  profileRows = [];
function reset() {
  Object.assign(state, { angle: -0.37, tilt: 0.28, zoom: 1, focus: null });
  draw();
}
// Frame the echo, leaving the full 80 km window accessible with Fit.
// A bounded histogram avoids sorting the grid to estimate the typical radius.
function focusEcho(id) {
  const { data, visible } = state;
  if (id < 0 || state.line || state.drawing || state.view === 'slice') return;
  const pivot = data.xy(id);
  const n = data.meta.n;
  const x = id % n,
    y = Math.floor(id / n) % n;
  const radii = new Uint32Array(42);
  for (const i of visible.cells) {
    const dx = ((i % n) - x) * 0.5;
    const dy = ((Math.floor(i / n) % n) - y) * 0.5;
    radii[Math.min(41, Math.ceil(Math.hypot(dx, dy)))]++;
  }
  // Exclude distant clusters from the zoom calculation when the peak is isolated.
  const nearby = radii.slice(0, 16).reduce((a, b) => a + b, 0);
  const isolated = nearby > 0 && nearby < visible.cells.length * 0.2;
  let radius = 0,
    remaining = (isolated ? nearby : visible.cells.length) * 0.8;
  while (radius < 41 && (remaining -= radii[radius]) > 0) radius++;
  state.focus = pivot;
  state.zoom = Math.min(5, Math.max($('stage').clientWidth < 600 ? 2.1 : 1.45, 34 / Math.max(radius, 1)));
  draw();
}
function draw(interacting = false) {
  cancelAnimationFrame(frame);
  clearTimeout(settle);
  if (interacting) settle = setTimeout(() => draw(), 120);
  frame = requestAnimationFrame(() => {
    if (state.data) pick = render(canvas, layer, state, Boolean(drag?.moved || interacting));
  });
}
function profile() {
  const { data, selected, floor } = state;
  if (!data || selected < 0 || !$('profile').clientWidth) return;
  const ink = getComputedStyle(document.documentElement);
  const grid = ink.getPropertyValue('--line');
  const label = ink.getPropertyValue('--text');
  const highlight = ink.getPropertyValue('--selected');
  const { n, nz } = data.meta;
  const { ctx, w, h } = prepare($('profile'), 2);
  const [min, max] = products[data.product].domain;
  const x = (d) => 29 + ((Math.min(max, Math.max(min, d)) - min) / (max - min)) * (w - 44),
    dy = (h - 27) / nz,
    y = (k) => 5 + dy * (nz - 0.5 - k);
  ctx.font = '10px Inter, sans-serif';
  ctx.textAlign = 'center';
  for (const d of data.product === 'cc'
    ? [0, 0.2, 0.4, 0.6, 0.8, 1]
    : data.product === 'zdr'
      ? [-8, -4, 0, 4, 8]
      : data.product === 'kdp'
        ? [-10, -5, 0, 5, 10, 15]
        : data.product === 'sw'
          ? [0, 15, 30, 45, 60]
          : data.product === 'rot'
            ? [-40, -20, 0, 20, 40]
            : ['vel', 'srv'].includes(data.product)
              ? [-80, -40, 0, 40, 80]
              : [-20, 0, 20, 40, 60, 80]) {
    ctx.fillStyle = grid;
    ctx.fillRect(x(d), 0, 1, h - 17);
    ctx.fillStyle = label;
    ctx.fillText(d, x(d), h - 3);
  }
  profileRows = [];
  for (let k = 0; k < nz; k++) {
    const id = (selected % (n * n)) + k * n * n,
      d = data.values[id];
    if (k % 6 === 0) {
      ctx.fillStyle = label;
      ctx.fillText(k / 2, 10, y(k) + 3);
    }
    if (!Number.isFinite(d)) continue;
    if (id === selected) {
      ctx.fillStyle = highlight;
      ctx.globalAlpha = 0.22;
      ctx.fillRect(20, y(k) - dy / 2, w - 20, dy);
      ctx.globalAlpha = 1;
    }
    ctx.fillStyle = rgb(d, data.product, state.alternate);
    ctx.globalAlpha = included(data.product, d, floor) ? 1 : 0.27;
    const base = ['vel', 'srv', 'rot', 'kdp', 'zdr'].includes(data.product) ? 0 : min;
    ctx.fillRect(
      Math.min(x(base), x(d)),
      y(k) - dy * 0.39,
      Math.max(2, Math.abs(x(d) - x(base))),
      Math.max(1, dy * 0.78),
    );
    ctx.globalAlpha = 1;
    if (id === selected) {
      ctx.fillStyle = 'white';
      ctx.beginPath();
      ctx.arc(x(d), y(k), 3, 0, 2 * Math.PI);
      ctx.fill();
    }
    profileRows.push({ id, y: y(k), d });
  }
  const times = profileRows.map((r) => data.beam(r.id).time);
  const span = (Math.max(...times) - Math.min(...times)) / 1000;
  $('spread').textContent =
    times.length > 1 ? 'Samples span ' + span.toFixed(1) + ' s.' : 'One sampled level.';
}
function inspect(id, mode) {
  state.selected = id;
  const { data } = state;
  if (id < 0 && !$('inspector').hidden) panels.clearProfile();
  $('profileToggle').disabled = $('profileBody').hidden = $('selection').hidden = id < 0;
  $('noProfile').hidden = id >= 0;
  $('empty').hidden = id >= 0;
  $('peak').disabled = id < 0;
  if (id >= 0) {
    const b = data.beam(id);
    $('dbz').textContent = b.dbz.toFixed(products[data.product].digits);
    $('status').textContent = mode;
    $('height').textContent = b.height.toFixed(2) + ' km';
    $('feet').textContent = Math.round(b.height * 3280.84).toLocaleString('en-US') + ' ft';
    $('time').textContent = clock(b.time);
    $('source').replaceChildren();
    const sensitivity =
      Math.hypot(
        6371 + b.slant * Math.sin((b.el * Math.PI) / 180),
        b.slant * Math.cos((b.el * Math.PI) / 180),
      ) -
      6371 -
      b.height;
    for (const [key, value] of Object.entries({
      ...(b.raw !== undefined ? { 'Raw velocity': reading(b.raw, 'vel') } : {}),
      'Scan pattern': 'VCP ' + data.meta.vcp,
      'Cut · gate (from 0)': b.cut + ' · ' + b.gate,
      Azimuth: b.az.toFixed(2) + '°',
      Elevation: b.el.toFixed(2) + '°',
      'Slant range': b.slant.toFixed(3) + ' km',
      'Horizontal offset from node': Math.round(b.offset * 1000) + ' m',
      'Estimated beam depth': b.depth.toFixed(2) + ' km',
      'Beam model': '4/3 Earth',
      'Height shift at 1× Earth': Math.round(sensitivity * 1000) + ' m',
    })) {
      const term = document.createElement('dt'),
        def = document.createElement('dd');
      term.textContent = key;
      def.textContent = value;
      $('source').append(term, def);
    }
    profile();
  } else {
    profileRows = [];
  }
  draw();
}
$('heightMode').onclick = () => {
  state.levelMode = !state.levelMode;
  update();
};
$('level').oninput = () => update();
const filterCore = volumeFilter();
const filterShell = volumeFilter();
function update() {
  $('credits').hidden = !state.geo || state.view === 'slice' || !!state.orbit;
  $('stage').classList.toggle('section-view', state.view === 'slice' || !!state.orbit);
  const { view, scale, floor, slice, data, selected } = state;
  const product = data?.product ?? 'ref';
  const line = state.line;
  const cutting = view === 'slice' || state.orbit;
  const top = view === 'top' && !state.drawing;
  const horizontalCut = top && state.levelMode;
  $('levelBar').hidden = !top;
  $('levelPicker').hidden = !horizontalCut;
  $('heightMode').setAttribute('aria-pressed', !!horizontalCut);
  const km = Number($('level').value);
  $('levelText').textContent = km + ' km · ' + (km / 0.3048).toFixed(1) + ' kft';
  $('iso').hidden = view !== '3d' || !!cutting;
  $('iso').setAttribute('aria-pressed', !!state.iso);
  $('mode').value = state.iso ? 'iso' : 'lit';
  $('transfer').hidden = !!state.iso;
  $('derived').hidden = !['srv', 'rot'].includes(product);
  $('derived').textContent =
    product === 'rot'
      ? 'Estimated shear · Raw velocity can fold'
      : product === 'srv'
        ? 'Storm toward ' +
          data.motion[0] +
          '° at ' +
          data.motion[1] +
          ' kt · ' +
          (data.motionSource ? data.motionSource + ' · ' : '') +
          'Edit in Display'
        : '';
  $('saveImage').disabled = !data;
  $('threshold').textContent = reading(floor, product);
  $('threshold').setAttribute('aria-label', 'Edit ' + products[product].label.toLowerCase() + ', ' + $('threshold').textContent);
  $('floor').value = floor;
  $('floor').setAttribute('aria-valuetext', $('threshold').textContent);
  $('preset').parentElement.hidden = product !== 'ref';
  $('preset').value = String(floor);
  if ($('preset').selectedIndex < 0) $('preset').value = '';
  $('section').hidden = !cutting;
  $('pivot').hidden = !cutting || !line;
  $('angleValue').textContent = $('swing').value + '°';
  $('orbit').hidden = !cutting;
  $('orbit').setAttribute('aria-pressed', !!state.orbit);
  $('orbit').textContent = state.orbit ? 'Flat slice' : 'Orbit slice';
  $('position').textContent = line ? 'Offset A–B' : 'North–south position';
  $('slice').min = line ? state.parallel.min : -40;
  $('slice').max = line ? state.parallel.max : 40;
  $('slice').disabled = $('slice').min === $('slice').max;
  $('shell').hidden = view !== '3d' || cutting || product !== 'ref';
  $('opacity').parentElement.hidden = $('shell').hidden;
  $('shell').setAttribute('aria-pressed', Boolean(state.shell));
  canvas.classList.toggle('drawing', !!state.drawing);
  $('peak').hidden = !!state.drawing;
  const peak =
    product === 'cc'
      ? 'Lowest CC'
      : ({
          vel: 'Fastest radial speed',
          srv: 'Fastest relative speed',
          zdr: 'Highest ZDR',
          kdp: 'Highest estimated KDP',
          sw: 'Largest spectrum width',
          rot: 'Largest absolute shear',
        }[product] ?? 'Strongest return');
  $('peak').title = peak + (horizontalCut ? ' at this altitude' : cutting ? ' in slice' : ' in volume');
  $('peak').setAttribute('aria-label', $('peak').title);
  $('peakLabel').textContent = product === 'cc' ? 'Low' : 'Peak';
  $('drawLabel').textContent = state.drawing ? 'Cancel drawing' : state.line ? 'Reset slice' : 'Draw slice';
  $('cut').setAttribute('aria-pressed', Boolean(state.drawing));
  $('slice').value = line ? state.offset : slice;
  $('distance').textContent = slice === 0 ? 'Center' : Math.abs(slice) + ' km ' + (slice > 0 ? 'N' : 'S');
  if (line) $('distance').textContent = (state.offset > 0 ? '+' : '') + state.offset + ' km';
  $('hint').textContent =
    view === '3d'
      ? (state.iso ? 'Isosurface' : 'Lit volume') + '   ·   Drag to turn   ·   Tap an echo'
      : view === 'slice'
        ? 'West to east   ·   One 500 m row'
        : 'North up   ·   Highest visible sample';
  for (const b of document.querySelectorAll('[data-view]'))
    b.setAttribute('aria-pressed', b.dataset.view === (state.orbit ? 'slice' : view));
  for (const b of document.querySelectorAll('[data-scale]'))
    b.setAttribute('aria-pressed', Number(b.dataset.scale) === scale);
  $('scales').parentNode.hidden = view === 'top';
  if (!data) return;
  if (state.drawing)
    $('hint').textContent = state.start ? 'Tap B at least 1 km from A' : 'Drag a line or tap two points';
  if (state.line && view === 'slice') $('hint').textContent = 'A → B   ·   Measured section';
  if (horizontalCut) $('hint').textContent = '500 m layer · Height above radar';
  const visible = horizontalCut
    ? horizontal(data, floor, km)
    : cutting && state.line
      ? sectionCells(data, floor, state.line)
      : cutting
        ? visibleCells(data, floor, slice)
        : filterCore(data, floor);
  state.envelope =
    !$('shell').hidden && state.shell ? filterShell(data, Math.max(-32, floor - 15)).cells : null;
  if (state.envelope)
    $('hint').textContent =
      'Shell from ' + Math.max(-32, floor - 15) + ' dBZ   ·   Core from ' + floor + ' dBZ';
  if (state.orbit) $('hint').textContent = 'Drag to orbit   ·   Move slider to sweep';
  $('hint').classList.toggle('routine', view === '3d' && !state.orbit && !state.envelope);
  state.visible = visible;
  $('stats').textContent = visible.cells.length.toLocaleString('en-US') + ' cells in filter · 500 m grid';
  const id =
    selected >= 0 &&
    included(product, data.values[selected], floor) &&
    (!(cutting || horizontalCut) || visible.cells.includes(selected))
      ? selected
      : visible.peak;
  inspect(id, id === visible.peak ? $('peak').title : 'Selected cell');
}
async function load() {
  request?.abort();
  request = new AbortController();
  const signal = request.signal,
    station = $('scan').value;
  prepare(canvas, 1);
  state.beforeCut = state.line = state.drawing = state.start = state.end = null;
  panels.clearProfile();
  state.data = null;
  pick = null;
  drag = null;
  profileRows = [];
  state.selected = -1;
  $('loading').hidden = false;
  $('loading').textContent = 'Loading Level II archive…';
  $('profileToggle').disabled = $('profileBody').hidden = $('selection').hidden = true;
  $('noProfile').hidden = false;
  $('empty').hidden = true;
  $('peak').disabled = true;
  for (const id of ['date', 'period', 'stats']) $(id).textContent = '';
  try {
    const get = async (ext) => {
      const res = await fetch(station + '.' + ext, { signal });
      if (!res.ok) throw Error('Missing archive');
      return ext === 'bin' ? res.arrayBuffer() : res.json();
    };
    const [meta, bytes] = await Promise.all([get('json'), get('bin')]);
    if (signal.aborted) return;
    if (meta.station !== station) throw Error('Mismatched archive');
    state.data = decode(meta, bytes);
    $('date').textContent = new Date(meta.first).toLocaleDateString('en-US', {
      timeZone: 'UTC',
      year: 'numeric',
      month: 'short',
      day: 'numeric',
    });
    $('period').textContent =
      station +
      '   ·   ' +
      clock(meta.first) +
      '–' +
      clock(meta.last) +
      ' UTC   ·   ' +
      meta.cuts.length +
      ' tilts';
    $('loading').hidden = true;
    state.orbit = false;
    state.view = '3d';
    legend();
    state.scale = 1;
    state.floor = station === 'KTLH' ? 38 : 35;
    reset();
    update();
  } catch (e) {
    if (!signal.aborted) {
      $('loading').textContent = 'Archive unavailable. Choose another scan or reload.';
      console.error(e);
    }
  }
}
function zoom(factor) {
  canvas.classList.add('interacted');
  state.zoom = Math.min(8, Math.max(0.6, state.zoom * factor));
  draw(true);
}
$('scan').onchange = load;
$('views').onclick = (e) => {
  const b = e.target.closest('[data-view]');
  if (!b || (b.dataset.view === state.view && !state.orbit)) return;
  if (state.orbit && b.dataset.view === 'slice') return $('orbit').click();
  state.orbit = false;
  state.beforeCut = state.drawing = state.start = state.end = state.line = null;
  state.view = b.dataset.view;
  state.focus = null;
  state.zoom = 1;
  if (state.view === 'slice' && state.selected >= 0) state.slice = state.data.xy(state.selected)[1];
  update();
};
$('scales').onclick = (e) => {
  if (e.target.dataset.scale) {
    state.scale = Number(e.target.dataset.scale);
    update();
  }
};
$('preset').onchange = (e) => {
  state.floor = Number(e.target.value);
  update();
};
$('floor').oninput = (e) => {
  state.floor = Number(e.target.value);
  update();
  draw(true);
};
$('swing').oninput = () => {
  if (!state.line) return;
  const rotated = swing(state.baseLine, Number($('swing').value));
  if (!rotated) {
    $('swing').value = state.swing;
    return;
  }
  state.swing = Number($('swing').value);
  state.parallel = parallel(rotated);
  state.offset = Math.min(state.parallel.max, Math.max(state.parallel.min, state.offset));
  state.line = state.parallel.at(state.offset);
  state.selected = -1;
  if (state.orbit) {
    const { a, b } = state.line;
    state.focus = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 9];
  }
  update();
};
$('slice').oninput = (e) => {
  if (state.line) {
    state.offset = Number(e.target.value);
    state.line = state.parallel.at(state.offset);
    if (state.orbit && state.focus) {
      const { a, b } = state.line;
      state.focus = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 9];
    }
  } else state.slice = Number(e.target.value);
  update();
};
$('cut').onclick = () => {
  if (!state.data) return;
  if (state.orbit) {
    state.orbit = false;
    state.view = 'slice';
    state.focus = null;
  }
  if (state.line || state.drawing) {
    state.line = state.drawing = state.start = state.end = null;
    state.slice = state.selected >= 0 ? state.data.xy(state.selected)[1] : 0;
    if (state.beforeCut) {
      Object.assign(state, state.beforeCut);
      state.beforeCut = null;
      update();
      return;
    }
  } else {
    state.beforeCut = { view: state.view, slice: state.slice, zoom: state.zoom, focus: state.focus, selected: state.selected };
    state.drawing = true;
    state.view = 'top';
  }
  state.focus = null;
  state.zoom = 1;
  update();
};
$('shell').onclick = () => {
  state.shell = !state.shell;
  update();
};
$('peak').onclick = () => {
  state.zoom = 1;
  state.selected = -1;
  state.focus = null;
  update();
  focusEcho(state.selected);
};
function toggleProfile(open) {
  if (open && state.selected < 0) return;
  panels.show('profile', open);
  if (open) profile();
}
$('profileToggle').onclick = () => toggleProfile($('inspector').hidden);
$('profileClose').onclick = () => toggleProfile(false);
$('about').onclick = () => $('guide').showModal();
$('plus').onclick = () => zoom(1.2);
$('minus').onclick = () => zoom(1 / 1.2);
$('reset').onclick = reset;
canvas.onwheel = (e) => {
  e.preventDefault();
  zoom(Math.exp(-e.deltaY * 0.001));
};
function rotate(dx, dy) {
  canvas.classList.add('interacted');
  state.angle += dx * 0.009;
  state.tilt = Math.max(0.04, Math.min(1.54, state.tilt + dy * 0.008));
  draw();
}
canvas.onkeydown = (e) => {
  if (e.key === '+' || e.key === '=') zoom(1.2);
  else if (e.key === '-') zoom(1 / 1.2);
  else if (e.key === 'Home') reset();
  else if (state.view === '3d' && e.key.startsWith('Arrow')) {
    e.preventDefault();
    rotate({ ArrowLeft: -12, ArrowRight: 12 }[e.key] || 0, { ArrowUp: 12, ArrowDown: -12 }[e.key] || 0);
  }
};
const contacts = new Map();
let pinch, stroke;
function slicePoint(e) {
  const box = canvas.getBoundingClientRect();
  const { k } = camera(state, box.width, box.height);
  return [(e.clientX - box.left - box.width / 2) / k, (box.height / 2 - 6 - e.clientY + box.top) / k];
}
function finishSlice(point) {
  beginSlice(transect(state.start, point));
}
$('through').onclick = () => {
  if (state.selected < 0) return;
  const [x, y] = state.data.xy(state.selected);
  // Keep the pivot fixed even when the scan boundary clips one side.
  const axis = { a: [x - 40, y], b: [x + 40, y], dx: 80, dy: 0 };
  toggleProfile(false);
  beginSlice(swing(axis, 0), axis);
};
function beginSlice(line, base = line) {
  if (!line) {
    $('hint').textContent = 'Choose a second point at least 1 km from A';
    return;
  }
  state.orbit = false;
  state.focus = null;
  state.line = line;
  state.baseLine = base;
  state.swing = 0;
  $('swing').value = 0;
  state.parallel = parallel(line);
  state.offset = 0;
  state.beforeCut = null;
  state.drawing = state.start = state.end = null;
  state.view = 'slice';
  state.zoom = 1;
  state.selected = -1;
  update();
}
function separation() {
  const [a, b] = contacts.values();
  return Math.max(1, Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY));
}
canvas.oncontextmenu = (e) => e.preventDefault();
canvas.onpointerdown = (e) => {
  if (!pick || (state.drawing && stroke)) return;
  canvas.classList.add('interacted');
  canvas.setPointerCapture(e.pointerId);
  if (state.drawing) {
    const point = slicePoint(e);
    if (point.some((x) => Math.abs(x) > 40)) return;
    if (!state.start) {
      state.start = point;
      stroke = e;
      update();
    } else finishSlice(point);
    return;
  }
  contacts.set(e.pointerId, e);
  if (contacts.size >= 2) {
    drag = null;
    pinch = separation();
    return;
  }
  drag = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: false, pan: e.shiftKey || e.button === 2 };
};
canvas.onpointermove = (e) => {
  if (state.drawing && state.start && (!stroke || stroke.pointerId === e.pointerId)) {
    state.end = slicePoint(e).map((n) => Math.max(-40, Math.min(40, n)));
    draw();
    return;
  }
  if (contacts.has(e.pointerId)) contacts.set(e.pointerId, e);
  if (contacts.size >= 2) {
    const distance = separation();
    zoom(distance / pinch);
    pinch = distance;
    return;
  }
  if (drag?.id !== e.pointerId) return;
  const dx = e.clientX - drag.x,
    dy = e.clientY - drag.y;
  if (!drag.moved && Math.hypot(dx, dy) < 4) return;
  drag.moved = true;
  drag.x = e.clientX;
  drag.y = e.clientY;
  if (state.view === '3d' && !state.orbit && drag.pan) {
    const [x, y, z] = state.focus ?? [0, 0, 9];
    const { k, c, s, u, v } = camera(
      { ...state, perspective: true },
      canvas.clientWidth,
      canvas.clientHeight,
    );
    if (!state.focus) state.zoom *= 107 / 133;
    const clamp = (t) => Math.max(-40, Math.min(40, t));
    state.focus = [
      clamp(x + (s * v * dy - c * dx) / k),
      clamp(y + (c * v * dy + s * dx) / k),
      Math.max(0, Math.min(18, z + (dy * u) / (state.scale * k))),
    ];
    draw();
  } else if (state.view === '3d') rotate(dx, dy);
};
canvas.onpointerup = (e) => {
  contacts.delete(e.pointerId);
  if (stroke?.pointerId === e.pointerId) {
    if (
      state.drawing &&
      state.start &&
      Math.hypot(e.clientX - stroke.clientX, e.clientY - stroke.clientY) > 9
    )
      finishSlice(slicePoint(e).map((n) => Math.max(-40, Math.min(40, n))));
    stroke = null;
  }
  if (e.pointerId !== drag?.id) return;
  if (!drag.moved) {
    const rect = canvas.getBoundingClientRect(),
      id = pick(e.clientX - rect.left, e.clientY - rect.top);
    if (id >= 0) {
      state.marker = $('marker').checked = true;
      inspect(id, 'Selected cell');
    }
  }
  drag = null;
  draw();
};
canvas.ondblclick = (e) => {
  if (!pick || state.drawing) return;
  const rect = canvas.getBoundingClientRect();
  const id = pick(e.clientX - rect.left, e.clientY - rect.top);
  if (id >= 0) focusEcho(id);
};
function cancelGesture() {
  contacts.clear();
  if (stroke) {
    state.start = state.end = stroke = null;
    update();
  }
  drag = null;
  draw();
}
canvas.onpointercancel = cancelGesture;
canvas.onlostpointercapture = (e) => {
  if (contacts.has(e.pointerId) || stroke?.pointerId === e.pointerId) cancelGesture();
};
window.addEventListener('blur', cancelGesture);
function row(r) {
  if (!r) return;
  if (!included(state.data.product, r.d, state.floor)) {
    state.floor = state.data.product === 'cc' ? Math.ceil(r.d * 200) / 200 : Math.abs(r.d);
    if (['ref', 'kdp', 'zdr'].includes(state.data.product)) state.floor = r.d;
    update();
  }
  state.marker = $('marker').checked = true;
  if (state.view === 'top' && state.levelMode) {
    $('level').value = state.data.xy(r.id)[2];
    update();
  }
  inspect(r.id, 'Selected profile level');
}
$('profile').onclick = (e) => {
  const y = e.clientY - $('profile').getBoundingClientRect().top;
  const closest = profileRows.findLast(
    (r) => Math.abs(r.y - y) < Math.max(2, ($('profile').clientHeight - 27) / 74),
  );
  row(closest);
};
$('profile').onkeydown = (e) => {
  if (!['ArrowUp', 'ArrowDown'].includes(e.key)) return;
  e.preventDefault();
  row(profileRows[profileRows.findIndex((r) => r.id === state.selected) + (e.key === 'ArrowUp' ? 1 : -1)]);
};
$('orbit').onclick = () => {
  state.orbit = !state.orbit;
  state.view = state.orbit ? '3d' : 'slice';
  state.focus = null;
  state.zoom = 1;
  if (state.orbit) {
    state.tilt = 0.38;
    if (state.line) {
      const { a, b, length } = state.line;
      state.focus = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 9];
      state.zoom = Math.min(2.5, 78 / length, 2.8 / state.scale);
    }
    state.angle = state.line ? -Math.atan2(state.line.dy, state.line.dx) + 0.4 : 0.4;
  }
  update();
};
const panels = arrange($, cancelGesture, () => {
  if (!state.drawing) return false;
  $('cut').click();
  return true;
});
$('appearance').onclick = () => panels.show('looks', $('looks').hidden);
$('done').onclick = () => panels.show('looks', false);
$('iso').onclick = () => {
  state.iso = !state.iso;
  update();
};
$('mode').onchange = (e) => {
  state.iso = e.target.value === 'iso';
  update();
};
for (const key of ['freezing', 'ice'])
  $(key).oninput = (e) => {
    state[key] = e.target.validity.valid ? e.target.valueAsNumber : NaN;
    draw();
  };
$('marker').onchange = (e) => {
  state.marker = e.target.checked;
  draw();
};
for (const key of ['azimuth', 'elevation'])
  $(key).oninput = (e) => {
    state[key] = +e.target.value;
    $(key + 'Out').textContent = state[key] + '°';
    draw(true);
  };
$('saveImage').onclick = () => {
  if (!state.data) return;
  clearTimeout(settle);
  cancelAnimationFrame(frame);
  pick = render(canvas, layer, state, false);
  const image = document.createElement('canvas'),
    ctx = image.getContext('2d');
  const { meta, product, motion } = state.data;
  const title = [
    meta.station,
    new Date(meta.first).toISOString().slice(0, 19).replace('T', ' ') + ' UTC',
    products[product].name,
    products[product].label + ' ' + reading(state.floor, product),
    product === 'srv'
      ? motion[0] + '° at ' + motion[1] + ' kt' + (state.data.example ? ' (example)' : '')
      : '',
    state.view === 'top'
      ? state.levelMode
        ? $('levelText').textContent + ' above radar'
        : 'Top'
      : state.orbit || state.view === 'slice'
        ? 'Slice'
        : state.iso
          ? 'Isosurface'
          : 'Lit volume',
    state.view === 'top' ? '' : state.scale + '× height',
  ]
    .filter(Boolean)
    .join('  ·  ');
  image.width = canvas.width;
  image.height = canvas.height + 38;
  ctx.fillStyle = '#202020';
  ctx.fillRect(0, 0, image.width, image.height);
  ctx.drawImage(canvas, 0, 38);
  ctx.fillStyle = 'white';
  ctx.font = '15px sans-serif';
  ctx.fillText(title, 10, 24, image.width - 20);
  if (!$('credits').hidden) ctx.fillText($('credits').textContent, 10, image.height - 8);
  image.toBlob((blob) => {
    if (!blob) return;
    const a = document.createElement('a');
    a.download = (meta.object ?? meta.station + '-' + meta.first) + '-' + product + '.png';
    a.href = URL.createObjectURL(blob);
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 10000);
  });
};
$('light').oninput = (e) => {
  state.light = Number(e.target.value) / 100;
  $('lighting').textContent = e.target.value + '%';
  draw(true);
};
$('opacity').oninput = (e) => {
  state.opacity = Number(e.target.value) / 100;
  $('alpha').textContent = e.target.value + '%';
  if (!state.shell && !$('shell').hidden) $('shell').click();
  else draw();
};
$('palette').onchange = (e) => {
  state.alternate = e.target.selectedIndex === 1;
  legend();
  if (state.data) update();
};
$('footprint').onchange = (e) => {
  state.footprint = e.target.checked;
  draw();
};
$('grid').onchange = (e) => {
  state.grid = e.target.checked;
  draw();
};
legend();
const layout = new ResizeObserver((entries) => {
  if (entries.some((entry) => entry.target === canvas.parentElement)) cancelGesture();
  else draw();
  profile();
});
layout.observe($('stage'));
layout.observe($('profile'));
document.fonts.ready.then(() => {
  draw();
  profile();
});
if (window.frameElement?.liveVolume || new URLSearchParams(location.search).has('live')) {
  const host = window.frameElement?.liveVolume;
  if (!host) {
    $('loading').textContent = 'Open Live storm volume from the radar map.';
    $('scan').disabled = true;
  } else {
    const { follow, cases, initialMinimum } = await import('./live.mjs');
    updateTrends = evolution($, state, host, panels);
    const scans = [];
    let timer,
      index = 0;
    const replay = $('replay');
    let browsing = false;
    function seek(i) {
      clearInterval(timer);
      timer = null;
      index = Math.max(0, Math.min(scans.length - 1, i));
      browsing = index < scans.length - 1;
      replay.textContent = browsing ? 'Back to live' : 'Loop scans';
      showScan(scans[index]);
    }
    function liveSteps() {
      $('steps').removeAttribute('title');
      $('first').onclick = () => seek(0);
      $('prev').onclick = () => seek(index - 1);
      $('next').onclick = () => seek(index + 1);
      $('last').onclick = () => seek(scans.length - 1);
    }

    const thresholds = new Map();
    const showScan = (data) => {
      if (state.data?.meta.object !== data.meta.object) {
        state.selected = -1;
        state.marker = $('marker').checked = false;
      }
      const { meta } = data;
      const first = !state.data;
      const changed = first || state.data.product !== data.product;
      if (changed && !first) thresholds.set(state.data.product, state.floor);
      if (first) {
        if (host.section && meta.station === host.station) state.view = 'slice';
        reset();
        // Only an explicitly drawn area should override the full-scan camera.
        if (meta.span && state.view === '3d') {
          state.zoom = Math.min(6, 80 / meta.span);
          state.focus = [0, 0, 6];
        }
      }
      state.data = data;
      loadGeography(state, meta, () => queueMicrotask(refreshGround));
      if (changed) {
        if (['zdr', 'kdp'].includes(data.product))
          state.floor = Math.max(products[data.product].min, Math.min(1, Math.floor(meta.peak)));
        if (data.product === 'sw') state.floor = Math.min(5, meta.peak);
        if (data.product === 'rot') state.floor = Math.min(6, Math.abs(meta.peak));
        if (['vel', 'srv'].includes(data.product)) state.floor = Math.min(12, Math.abs(meta.peak));
        if (data.product === 'cc') state.floor = Math.max(0.9, Math.ceil(meta.peak * 200) / 200);
        if (data.product === 'ref' && !thresholds.has('ref'))
          state.floor =
            state.view === 'slice'
              ? Math.max(-32, Math.min(35, Math.floor(meta.peak - 3)))
              : initialMinimum(data);
        state.floor = thresholds.get(data.product) ?? state.floor;
        legend();
      }
      pick = drag = null;
      profileRows = [];
      $('loading').hidden = true;
      const date = (t) =>
        new Date(t).toLocaleDateString('en-US', {
          month: 'short',
          day: 'numeric',
          year: data.archived ? 'numeric' : undefined,
          timeZone: 'UTC',
        });
      $('station').title = meta.object;
      $('period').textContent =
        date(meta.first) +
        '  ' +
        clock(meta.first) +
        '–' +
        (date(meta.first) === date(meta.last) ? '' : date(meta.last) + '  ') +
        clock(meta.last) +
        ' UTC';
      $('tilts').textContent = meta.cuts.length +
        (meta.legacy ? ' sweeps · Legacy' : ' tilts');
      if (!timer && !browsing) index = scans.length - 1;
      $('first').disabled = $('prev').disabled = index === 0;
      $('next').disabled = $('last').disabled = index === scans.length - 1;
      $('history').textContent =
        timer || browsing
          ? 'Replay ' + (index + 1) + ' / ' + scans.length
          : scans.length + (scans.length === 1 ? ' scan' : ' scans');
      document.body.classList.toggle('replaying', !!timer || browsing);
      // The source selector follows the latest live scan, not the loop cursor.
      $('motion').inert = $('products').inert = !!timer || browsing;
      $('products').title = timer || browsing ? 'Return to live to switch products' : '';
      if (
        first &&
        !meta.span &&
        meta.object === cases.dallas.archive &&
        data.product === 'ref' &&
        meta.map[0] === cases.dallas.lon &&
        meta.map[1] === cases.dallas.lat
      ) {
        // The volume maximum is in a separate storm southwest of Dallas.
        // Inspect the strongest sample within 15 km without moving the camera.
        state.selected = -1;
        let strongest = -Infinity;
        for (const id of data.sorted) {
          const value = data.values[id];
          if (value <= strongest || value < state.floor) continue;
          const [x, y] = data.xy(id);
          if (x * x + y * y <= 225) {
            strongest = value;
            state.selected = id;
          }
        }
      }
      update();
    };
    state.looping = () => !!timer;
    state.playLoop = (play) => {
      if (play === !!timer) return;
      if (!play) return seek(index);
      if (!browsing) index = scans.length - 1;
      replay.textContent = 'Back to live';
      $('motion').inert = $('products').inert = true;
      $('products').title = 'Return to live to switch products';
      timer = setInterval(() => {
        if (!document.hidden && !drag && !state.drawing) {
          index = (index + 1) % scans.length;
          showScan(scans[index]);
        }
      }, 1100);
    };
    replay.onclick = () => {
      if (timer || browsing) seek(scans.length - 1);
      else state.playLoop(true);
    };
    state.selectProduct = follow(host, (data, newSource, switching) => {
      if (switching) {
        browsing = false;
        clearInterval(timer);
        timer = null;
        replay.textContent = 'Loop scans';
        scans.length = 0;
      }
      if (newSource) {
        thresholds.clear();
        state.marker = $('marker').checked = false;
        for (const key of ['freezing', 'ice']) {
          state[key] = NaN;
          $(key).value = '';
        }
        state.data = state.line = state.start = state.end = state.drawing = state.beforeCut = null;
        state.orbit = false;
        state.view = '3d';
        state.slice = 0;
        panels.clearProfile();
      }
      if (!data.archived) liveSteps();
      remember(scans, data);
      $('steps').hidden = replay.hidden = replay.disabled = scans.length < 2;
      if ((timer || browsing) && replay.disabled) return seek(0);
      if (browsing || timer) {
        index = Math.max(0, scans.indexOf(state.data));
        showScan(scans[index]);
      } else showScan(data);
    });
  }
} else load();
