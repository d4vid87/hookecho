import { decode, visibleCells } from './data.mjs';
import { prepare, render, rgb } from './render.mjs';
const $ = (id) => document.getElementById(id);
const canvas = $('scene'),
  layer = document.createElement('canvas');
const state = { view: '3d', slice: 0, scale: 1, floor: 35, selected: -1 };
const clock = (t) => new Date(t).toISOString().slice(11, 19);
let frame,
  pick,
  drag,
  request,
  profileRows = [];
function reset() {
  Object.assign(state, { angle: -0.37, tilt: 0.51, zoom: 1 });
  draw();
}
function draw() {
  cancelAnimationFrame(frame);
  frame = requestAnimationFrame(() => {
    if (state.data) pick = render(canvas, layer, state, Boolean(drag?.moved));
  });
}
function profile() {
  const { data, selected, floor } = state;
  if (selected < 0) return;
  const { n, nz } = data.meta;
  const { ctx, w, h } = prepare($('profile'), 2);
  const x = (d) => 29 + ((d + 32) / 112) * (w - 44),
    dy = (h - 27) / nz,
    y = (k) => 5 + dy * (nz - 0.5 - k);
  ctx.font = '10px Inter, sans-serif';
  ctx.textAlign = 'center';
  for (let d = -20; d <= 80; d += 20) {
    ctx.fillStyle = '#23394f';
    ctx.fillRect(x(d), 0, 1, h - 17);
    ctx.fillStyle = '#afc5d9';
    ctx.fillText(d, x(d), h - 3);
  }
  profileRows = [];
  for (let k = 0; k < nz; k++) {
    const id = (selected % (n * n)) + k * n * n,
      d = data.values[id];
    if (k % 6 === 0) {
      ctx.fillStyle = '#afc5d9';
      ctx.fillText(k / 2, 10, y(k) + 3);
    }
    if (!Number.isFinite(d)) continue;
    if (id === selected) {
      ctx.fillStyle = '#284568';
      ctx.fillRect(20, y(k) - dy / 2, w - 20, dy);
    }
    ctx.fillStyle = rgb(d);
    ctx.globalAlpha = d < floor ? 0.27 : 1;
    ctx.fillRect(x(-32), y(k) - dy * 0.39, Math.max(2, x(d) - x(-32)), Math.max(1, dy * 0.78));
    ctx.globalAlpha = 1;
    if (id === selected) {
      ctx.fillStyle = 'white';
      ctx.beginPath();
      ctx.arc(Math.max(x(-32) + 2, x(d)), y(k), 3, 0, 2 * Math.PI);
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
  $('selection').hidden = id < 0;
  $('empty').hidden = id >= 0;
  $('peak').disabled = id < 0;
  if (id >= 0) {
    const b = data.beam(id);
    $('dbz').textContent = b.dbz.toFixed(1);
    $('dbz').style.color = rgb(b.dbz);
    $('status').textContent = mode;
    $('height').textContent = b.height.toFixed(2) + ' km';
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
function update() {
  const { view, scale, floor, slice, data, selected } = state;
  $('threshold').textContent = Number(floor) + ' dBZ';
  $('floor').value = floor;
  $('section').hidden = view !== 'slice';
  $('slice').value = slice;
  $('distance').textContent = slice === 0 ? 'Center' : Math.abs(slice) + ' km ' + (slice > 0 ? 'N' : 'S');
  $('hint').textContent =
    view === '3d'
      ? 'Drag to orbit   ·   Select an echo to inspect'
      : view === 'slice'
        ? 'West to east   ·   One 500 m row'
        : 'North up   ·   Highest visible sample';
  for (const b of document.querySelectorAll('[data-view]'))
    b.setAttribute('aria-pressed', b.dataset.view === view);
  for (const b of document.querySelectorAll('[data-scale]'))
    b.setAttribute('aria-pressed', Number(b.dataset.scale) === scale);
  $('scales').parentNode.style.display = view === 'top' ? 'none' : '';
  if (!data) return;
  const visible = visibleCells(data, floor, view === 'slice' ? slice : null);
  state.visible = visible;
  $('stats').textContent = visible.cells.length.toLocaleString('en-US') + ' cells in filter · 500 m grid';
  const id =
    selected >= 0 && data.values[selected] >= floor && (view !== 'slice' || data.xy(selected)[1] === slice)
      ? selected
      : visible.peak;
  inspect(
    id,
    id === visible.peak
      ? view === 'slice'
        ? 'Strongest return in slice'
        : 'Strongest return in volume'
      : 'Selected cell maximum',
  );
}
async function load() {
  request?.abort();
  request = new AbortController();
  const signal = request.signal,
    station = $('scan').value;
  prepare(canvas, 1);
  state.data = null;
  pick = null;
  drag = null;
  profileRows = [];
  state.selected = -1;
  $('loading').hidden = false;
  $('loading').textContent = 'Loading Level II archive…';
  $('selection').hidden = true;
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
    state.view = '3d';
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
  state.zoom = Math.min(4, Math.max(0.6, state.zoom * factor));
  draw();
}
$('scan').onchange = load;
$('views').onclick = (e) => {
  const b = e.target.closest('[data-view]');
  if (!b || b.dataset.view === state.view) return;
  state.view = b.dataset.view;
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
$('floor').oninput = (e) => {
  state.floor = Number(e.target.value);
  update();
};
$('slice').oninput = (e) => {
  state.slice = Number(e.target.value);
  update();
};
$('peak').onclick = () => {
  state.zoom = 1;
  state.selected = -1;
  update();
};
$('about').onclick = () => $('guide').showModal();
$('plus').onclick = () => zoom(1.2);
$('minus').onclick = () => zoom(1 / 1.2);
$('reset').onclick = reset;
canvas.onwheel = (e) => {
  e.preventDefault();
  zoom(Math.exp(-e.deltaY * 0.001));
};
function rotate(dx, dy) {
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
canvas.onpointerdown = (e) => {
  if (!pick || drag) return;
  canvas.setPointerCapture(e.pointerId);
  drag = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: false };
};
canvas.onpointermove = (e) => {
  if (drag?.id !== e.pointerId) return;
  const dx = e.clientX - drag.x,
    dy = e.clientY - drag.y;
  if (!drag.moved && Math.hypot(dx, dy) < 4) return;
  drag.moved = true;
  drag.x = e.clientX;
  drag.y = e.clientY;
  if (state.view === '3d') rotate(dx, dy);
};
canvas.onpointerup = (e) => {
  if (e.pointerId !== drag?.id) return;
  if (!drag.moved) {
    const rect = canvas.getBoundingClientRect(),
      id = pick(e.clientX - rect.left, e.clientY - rect.top);
    if (id >= 0) inspect(id, 'Selected cell maximum');
  }
  drag = null;
  draw();
};
canvas.onpointercancel = () => {
  drag = null;
  draw();
};
function row(r) {
  if (!r) return;
  if (r.d < state.floor) {
    state.floor = r.d;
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
$('ramp').style.background =
  'linear-gradient(90deg,' + Array.from({ length: 12 }, (_, i) => rgb(15 + i * 5)).join(',') + ')';
for (let i = 15; i <= 70; i += 5) {
  const span = document.createElement('span');
  span.textContent = i === 15 ? '≤15' : i === 70 ? '≥70' : i;
  $('ticks').append(span);
}
const layout = new ResizeObserver(() => {
  draw();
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
    const { follow } = await import('./live.mjs');
    follow(host, (data) => {
      const { meta } = data;
      if (!state.data) {
        if (host.section) state.view = 'slice';
        state.floor = Math.max(-32, Math.min(35, Math.floor(meta.peak - 3)));
        reset();
      } else if (state.selected === state.visible.peak) state.selected = -1;
      state.data = data;
      pick = drag = null;
      profileRows = [];
      $('loading').hidden = true;
      const date = (t) =>
        new Date(t).toLocaleDateString('en-US', { month: 'short', day: 'numeric', timeZone: 'UTC' });
      $('station').title = meta.object;
      $('period').textContent =
        date(meta.first) +
        '  ' +
        clock(meta.first) +
        '–' +
        (date(meta.first) === date(meta.last) ? '' : date(meta.last) + '  ') +
        clock(meta.last) +
        ' UTC  ·  ' +
        meta.cuts.length +
        ' tilts';
      update();
    });
  }
} else load();
