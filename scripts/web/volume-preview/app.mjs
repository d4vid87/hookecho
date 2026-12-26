import { decode, visibleCells, transect, sectionCells, remember } from './data.mjs';
import { camera, prepare, render, rgb } from './render.mjs';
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
  Object.assign(state, { angle: -0.37, tilt: 0.51, zoom: 1, focus: null });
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
  state.zoom = Math.min(5, Math.max(1.45, 34 / Math.max(radius, 1)));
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
  if (selected < 0 || !$('profile').clientWidth) return;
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
  if (id < 0) toggleProfile(false);
  $('selection').hidden = id < 0;
  $('empty').hidden = id >= 0;
  $('peak').disabled = id < 0;
  if (id >= 0) {
    const b = data.beam(id);
    $('dbz').textContent = b.dbz.toFixed(1);
    $('dbz').style.color = 'color-mix(in srgb, ' + rgb(b.dbz) + ' 70%, white)';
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
  $('section').hidden = view !== 'slice' || Boolean(state.line);
  $('shell').hidden = view !== '3d';
  $('shell').setAttribute('aria-pressed', Boolean(state.shell));
  canvas.classList.toggle('drawing', !!state.drawing);
  $('peak').hidden = !!state.drawing;
  $('peak').title = view === 'slice' ? 'Strongest return in this slice' : 'Focus strongest return';
  $('cut').textContent = state.drawing ? 'Cancel drawing' : state.line ? 'Reset slice' : 'Draw slice';
  $('cut').setAttribute('aria-pressed', Boolean(state.drawing));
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
  if (state.drawing)
    $('hint').textContent = state.start ? 'Tap B at least 1 km from A' : 'Drag a line or tap two points';
  if (state.line && view === 'slice') $('hint').textContent = 'A → B   ·   Measured section';
  const visible =
    view === 'slice' && state.line
      ? sectionCells(data, floor, state.line)
      : visibleCells(data, floor, view === 'slice' ? slice : null);
  state.envelope =
    view === '3d' && state.shell ? visibleCells(data, Math.max(-32, floor - 15), null).cells : null;
  if (state.envelope)
    $('hint').textContent =
      'Shell from ' + Math.max(-32, floor - 15) + ' dBZ   ·   Core from ' + floor + ' dBZ';
  state.visible = visible;
  $('stats').textContent = visible.cells.length.toLocaleString('en-US') + ' cells in filter · 500 m grid';
  const id =
    selected >= 0 && data.values[selected] >= floor && (view !== 'slice' || visible.cells.includes(selected))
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
  state.beforeCut = state.line = state.drawing = state.start = state.end = null;
  toggleProfile(false);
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
    focusEcho(state.selected);
  } catch (e) {
    if (!signal.aborted) {
      $('loading').textContent = 'Archive unavailable. Choose another scan or reload.';
      console.error(e);
    }
  }
}
function zoom(factor) {
  state.zoom = Math.min(8, Math.max(0.6, state.zoom * factor));
  draw();
}
$('scan').onchange = load;
$('views').onclick = (e) => {
  const b = e.target.closest('[data-view]');
  if (!b || b.dataset.view === state.view) return;
  state.beforeCut = state.drawing = state.start = state.end = state.line = null;
  state.view = b.dataset.view;
  state.focus = null;
  state.zoom = 1;
  if (state.view === 'slice' && state.selected >= 0) state.slice = state.data.xy(state.selected)[1];
  update();
  if (state.view === '3d' && state.data) focusEcho(state.selected);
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
$('cut').onclick = () => {
  if (!state.data) return;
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
    state.beforeCut = { view: state.view, slice: state.slice, zoom: state.zoom, focus: state.focus };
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
  $('inspector').hidden = !open;
  $('profileToggle').setAttribute('aria-expanded', open);
  if (open) profile();
}
$('profileToggle').onclick = () => toggleProfile($('inspector').hidden);
document.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape' || $('guide').open) return;
  if (!$('inspector').hidden) toggleProfile(false);
  else if (state.drawing) $('cut').click();
  else return;
  event.stopImmediatePropagation();
});
document.addEventListener('pointerdown', (e) => {
  if (!e.target.closest('aside') && !$('inspector').hidden) toggleProfile(false);
});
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
const contacts = new Map();
let pinch, stroke;
function slicePoint(e) {
  const box = canvas.getBoundingClientRect();
  const { k } = camera(state, box.width, box.height);
  return [(e.clientX - box.left - box.width / 2) / k, (box.height / 2 - 6 - e.clientY + box.top) / k];
}
function finishSlice(point) {
  const line = transect(state.start, point);
  if (!line) return;
  state.line = line;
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
canvas.onpointerdown = (e) => {
  if (!pick) return;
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
  drag = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: false };
};
canvas.onpointermove = (e) => {
  if (state.drawing && state.start) {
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
  if (state.view === '3d') rotate(dx, dy);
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
    if (id >= 0) inspect(id, 'Selected cell maximum');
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
canvas.onpointercancel = (e) => {
  contacts.delete(e.pointerId);
  stroke = null;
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
    const scans = [];
    let timer,
      index = 0;
    const replay = $('replay');

    const showScan = (data) => {
      if (state.data !== data) state.selected = -1;
      const { meta } = data;
      const first = !state.data;
      if (first) {
        if (host.section) state.view = 'slice';
        state.floor = Math.max(-32, Math.min(35, Math.floor(meta.peak - 3)));
        // On sparse scans, reveal enough actual weaker echoes for context.
        // Compute only on first load. A user-adjusted minimum survives refresh.
        if (!host.section) {
          const bins = new Uint32Array(41);
          for (const i of data.sorted) {
            const dbz = Math.floor(data.values[i]);
            if (dbz >= -5) bins[Math.min(35, dbz) + 5]++;
          }
          let count = 0;
          for (let dbz = 35; dbz >= -5; dbz--) {
            count += bins[dbz + 5];
            state.floor = Math.min(state.floor, dbz);
            if (count >= 1200) break;
          }
        }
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
      $('history').textContent = timer
        ? 'Replay ' + (index + 1) + ' / ' + scans.length
        : scans.length + (scans.length === 1 ? ' scan' : ' scans');
      document.body.classList.toggle('replaying', !!timer);
      update();
      if (first) focusEcho(state.selected);
    };
    replay.onclick = () => {
      if (timer) {
        clearInterval(timer);
        timer = null;
        replay.textContent = 'Loop scans';
        showScan(scans.at(-1));
      } else {
        index = scans.length - 1;
        replay.textContent = 'Back to live';
        timer = setInterval(() => {
          if (!document.hidden && !drag && !state.drawing) {
            index = (index + 1) % scans.length;
            showScan(scans[index]);
          }
        }, 1100);
      }
    };
    follow(host, (data) => {
      remember(scans, data);
      replay.hidden = replay.disabled = scans.length < 2;
      if (timer && replay.disabled) replay.onclick();
      if (!timer) showScan(data);
    });
  }
} else load();
