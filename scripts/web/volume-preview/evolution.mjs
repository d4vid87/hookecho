import { archiveObjects } from './live.mjs';

// Cell reports cover up to an hour and can cross UTC midnight. Match only
// unambiguous report minutes, independently of the viewer's seven-step catalog.
export async function historyFiles(rows, station, object, request = fetch) {
  const files = new Set([object]);
  const days = new Set(
    rows
      .filter((row) => !row.sampled)
      .map((row) => new Date(row.time).toISOString().slice(0, 10).replaceAll('-', '')),
  );
  await Promise.all(
    [...days].map(async (day) => {
      const prefix = [day.slice(0, 4), day.slice(4, 6), day.slice(6), station, ''].join('/');
      try {
        const response = await request(
          '/proxy/unidata-nexrad-level2.s3.amazonaws.com/?list-type=2&prefix=' + prefix,
          {
            signal: AbortSignal.timeout(20000),
          },
        );
        if (response.ok) {
          for (const file of archiveObjects(await response.text(), station + day)) {
            if (file.slice(0, 19) <= object.slice(0, 19)) files.add(file);
          }
        }
      } catch {
        // The pinned scan and other dates are still usable.
      }
    }),
  );
  return [...files];
}

const fields = [
  ['dbz', 'Max return', ' dBZ', 0],
  ['top', 'Storm top', ' kft', 1],
  ['hail', 'Est. hail', ' in', 2],
  ['vil', 'VIL', ' kg/m²', 0],
  ['speed', 'Speed', ' kt', 0],
  ['toward', 'Toward', '°', 0],
  ['rotation', 'Rotation', ' m/s', 1],
  ['cc', 'CC', '', 3],
];
const clock = (t) => new Date(t).toISOString().slice(11, 16);
export function historyFor(rows, id, end) {
  const list = [];
  for (let i = rows.length - 1; i >= 0; i--) {
    const r = rows[i],
      last = list.at(-1);
    if (r.id !== id || r.time > end) continue;
    if (!last && r.time !== end) break;
    if (last) {
      const minutes = (last.time - r.time) / 60000;
      if (
        minutes <= 0 ||
        minutes > 12 ||
        Math.hypot(last.xy[0] - r.xy[0], last.xy[1] - r.xy[1]) > 3 + 3 * minutes
      )
        break;
    }
    list.push(r);
  }
  return list.reverse();
}
export function trend(rows, i) {
  const now = rows[i]?.dbz,
    then = rows[i - 2]?.dbz;
  if (!Number.isFinite(now) || !Number.isFinite(then)) return 'Need 3 scans';
  return now - then >= 3 ? 'Stronger echoes' : now - then <= -3 ? 'Weaker echoes' : 'Steady echoes';
}
function graph(rows, index, key) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 120 34');
  svg.setAttribute('preserveAspectRatio', 'none');
  svg.setAttribute('aria-hidden', 'true');
  function shape(tag, props) {
    const el = document.createElementNS(svg.namespaceURI, tag);
    for (const [name, v] of Object.entries(props)) el.setAttribute(name, v);
    svg.append(el);
  }
  const vals = rows.map((r) => r[key]).filter(Number.isFinite);
  const start = rows[0].time,
    span = rows.at(-1).time - start;
  const low = key === 'toward' ? 0 : Math.min(...vals),
    high = key === 'toward' ? 360 : Math.max(...vals);
  const x = (r) => (span ? 3 + (114 * (r.time - start)) / span : 60);
  const y = (v) => (high === low ? 17 : 29 - (24 * (v - low)) / (high - low));
  shape('line', { x1: x(rows[index]), x2: x(rows[index]), y1: 1, y2: 33, stroke: '#776f35' });
  rows.forEach((row, i) => {
    const v = row[key],
      prev = rows[i - 1]?.[key];
    if (!Number.isFinite(v)) return;
    if (Number.isFinite(prev) && !(key === 'toward' && Math.abs(v - prev) > 180))
      shape('line', {
        x1: x(rows[i - 1]),
        x2: x(row),
        y1: y(prev),
        y2: y(v),
        stroke: '#98c696',
        'stroke-width': 1.5,
      });
    shape('circle', {
      cx: x(row),
      cy: y(v),
      r: i === index ? 3 : 1.8,
      fill: i === index ? '#f8ea70' : '#39ff14',
    });
  });
  return svg;
}
export function evolution($, state, host, panels) {
  const open = $('trendOpen'),
    panel = $('trends'),
    choice = $('stormId'),
    cursor = $('timeSlider'),
    load = $('loadMetrics');
  let geo,
    rows = [],
    current = [],
    version = 0;
  function paint() {
    const i = +cursor.value;
    $('timePoint').textContent = clock(rows[i].time) + ' UTC';
    $('trendSummary').textContent = trend(rows, i);
    cursor.setAttribute('aria-valuetext', $('timePoint').textContent);
    $('plots').replaceChildren(
      ...fields.map(([key, label, unit, digits]) => {
        const line = document.createElement('div'),
          v = rows[i][key],
          value = document.createElement('strong');
        value.textContent = Number.isFinite(v) ? v.toFixed(digits) + unit : '—';
        line.append(label, graph(rows, i, key), value);
        return line;
      }),
    );
  }
  function select() {
    version++;
    state.focusCell = choice.value;
    state.redraw();
    rows = historyFor(geo.rows, choice.value, geo.end);
    cursor.max = String(rows.length - 1);
    cursor.value = cursor.max;
    cursor.disabled = rows.length === 1;
    $('timeStart').textContent = clock(rows[0].time);
    $('timeEnd').textContent = clock(geo.end);
    load.disabled = false;
    const sampled = rows.slice(-4).filter((r) => r.sampled).length;
    load.textContent = sampled ? 'Check radar history again' : 'Load rotation & CC';
    $('metricStatus').textContent = sampled
      ? 'Sampled ' + sampled + ' recent scans. — means unavailable or no detection.'
      : 'Optional · up to four Level II scans. Missing readings appear as —.';
    paint();
  }
  function refresh() {
    open.hidden = false;
    if (panel.hidden || !state.geo) return;
    if (geo !== state.geo) {
      version++;
      geo = state.geo;
      state.focusCell = null;
      current = [];
    }
    const tracks = geo.tracks;
    $('cellData').hidden = !tracks?.length;
    $('trendNotice').textContent =
      geo.status.tracks === 'Loading'
        ? 'Looking up cell reports…'
        : !tracks
          ? 'Cell reports unavailable for this scan.'
          : !tracks.length
            ? 'No matching tracked cells in this scan area.'
            : state.data.meta.station +
              ' · ' +
              new Date(geo.end).toISOString().slice(0, 10) +
              ' · IEM cell reports';
    if (!tracks?.length || current === tracks) return;
    current = tracks;
    const last = choice.value;
    choice.replaceChildren(...tracks.map((r) => new Option('Cell ' + r.id, r.id)));
    if (tracks.some((r) => r.id === last)) choice.value = last;
    select();
  }
  open.onclick = () => panels.show('trends', panel.hidden);
  $('trendClose').onclick = () => panels.show('trends', false);
  panels.onTrends((visible) => {
    if (visible) refresh();
    else {
      version++;
      current = [];
      state.focusCell = null;
      state.redraw();
    }
  });
  cursor.oninput = paint;
  choice.onchange = select;
  load.onclick = async () => {
    const stamp = ++version;
    const { station, object } = state.data.meta;
    load.disabled = true;
    const msg = $('metricStatus');
    msg.textContent = 'Matching scan times…';
    const recent = rows.slice(-4).reverse();
    const files = await historyFiles(recent, station, object);
    if (version !== stamp) return;
    let count = 0;
    for (const row of recent) {
      if (row.sampled) {
        count++;
        continue;
      }
      const stampUTC = new Date(row.time).toISOString().replace(/[-:]/g, '').replace('T', '_').slice(0, 13);
      const match = files.filter((file) => file.slice(4, 17) === stampUTC);
      if (match.length !== 1) continue;
      msg.textContent = 'Sampling ' + clock(row.time) + ' UTC…';
      try {
        const pair = await host.metrics(station, row.lon, row.lat, match[0]);
        if (version !== stamp) return;
        if (!pair) continue;
        [row.rotation, row.cc] = pair;
        row.sampled = true;
        paint();
        count++;
      } catch {
        if (version !== stamp) return;
      }
    }
    msg.textContent = count
      ? 'Sampled ' +
        count +
        ' of ' +
        Math.min(4, rows.length) +
        ' recent scans. — means unavailable or no detection.'
      : 'No matching Level II scans available.';
    load.disabled = false;
    load.textContent = 'Check radar history again';
  };
  return refresh;
}
