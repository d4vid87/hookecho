import { decode, deriveWind, restrictArea } from './data.mjs';

// Start with the intense core when there is one. Lower the cutoff for
// sparse returns without sorting a whole volume or changing the samples.
export function initialMinimum({ meta, values, sorted }) {
  const bins = new Uint32Array(56);
  for (const id of sorted) {
    const dbz = Math.floor(values[id]);
    if (dbz >= -5) bins[Math.min(50, dbz) + 5]++;
  }
  let count = 0;
  let floor = 50;
  while (floor > -5 && (count += bins[floor + 5]) < 1200) floor--;
  return Math.max(-32, Math.min(floor, Math.floor(meta.peak - 3)));
}

// Reject stale responses for a different site, focus, or acquisition before
// replacing a usable snapshot. A newer volume is always installed atomically.
export function unpack(packet, location, previous, now) {
  const size = new DataView(packet.buffer, packet.byteOffset, packet.byteLength).getUint32(0, true);
  if (!size || size > 65536 || size + 4 >= packet.length) throw Error('Invalid scan header');
  const meta = JSON.parse(new TextDecoder().decode(packet.subarray(4, size + 4)));
  const { station, lon, lat } = location;
  if (
    meta.station !== station ||
    (location.archive && location.archive !== meta.object) ||
    (meta.product ?? 'ref') !== (location.product ?? 'ref') ||
    !meta.object?.startsWith(station) ||
    !(Math.abs(meta.map?.[0] - lon) < 1e-8 && Math.abs(meta.map?.[1] - lat) < 1e-8) ||
    !(meta.cuts?.length >= 2) ||
    !(meta.first < meta.last && meta.last <= meta.completeMs && meta.completeMs <= now + 30000) ||
    (previous && (meta.first <= previous.first || meta.completeMs <= previous.completeMs))
  ) {
    throw Error('Unexpected scan identity or time');
  }
  return decode(meta, packet.subarray(size + 4));
}

export function freshness(meta, now, error) {
  if (!meta) return error ? 'Unavailable' : 'Checking';
  const mins = Math.max(0, Math.floor((now - meta.last) / 60000));
  return (error ? 'Refresh failed · ' : mins >= 15 ? 'Stale · ' : '') + mins + ' min ago';
}

// The center is the reference point of the 80 km study window, never a
// tornado position. Use immutable NOAA archive names, not a nearest-day lookup.
export const cases = {
  dallas: { station: 'KFWS', lon: -96.75, lat: 32.91, archive: 'KFWS20191021_021306_V06' },
  moore: { station: 'KTLX', lon: -97.5, lat: 35.33, archive: 'KTLX20130520_201643_V06.gz' },
  reno: { station: 'KTLX', lon: -97.93, lat: 35.48, archive: 'KTLX20130531_232345_V06.gz' },
  bridge: { station: 'KTLX', lon: -97.74, lat: 35.23, archive: 'KTLX19990503_235123.gz' },
};

export function archiveObjects(xml, stationDay) {
  return Array.from(xml.matchAll(/<Key>([^<]+)<\/Key>/g), (m) => m[1].split('/').pop()).filter(
    (name) => name.startsWith(stationDay + '_') && /^[A-Z0-9]{4}\d{8}_\d{6}(_V\d\d)?(\.gz)?$/.test(name),
  );
}

// Only offer nearby complete files for the same radar and UTC day.
export function neighbors(xml, anchor) {
  if (!/^[A-Z0-9]{4}\d{8}_\d{6}/.test(anchor)) return [];
  const seconds = (name) =>
    Number(name.slice(13, 15)) * 3600 + Number(name.slice(15, 17)) * 60 + Number(name.slice(17, 19));
  const files = archiveObjects(xml, anchor.slice(0, 12))
    .filter((name) => Math.abs(seconds(name) - seconds(anchor)) <= 1800)
    .sort();
  const i = files.indexOf(anchor);
  return i < 0 ? [] : files.slice(Math.max(0, i - 3), i + 4);
}

export function scanMotion(vector, scanTime) {
  if (
    !vector ||
    !(vector.at <= scanTime && scanTime < vector.until) ||
    !(vector.toward >= 0 && vector.toward < 360 && vector.knots > 1 && vector.knots <= 200)
  )
    return null;
  return {
    values: [vector.toward, vector.knots],
    label: vector.source + ' · ' + new Date(vector.at).toISOString().slice(11, 16) + ' UTC',
  };
}

export function follow(host, present) {
  const $ = (id) => document.getElementById(id);
  const badge = document.querySelector('.archive'),
    refresh = $('refresh');
  const choices = $('cases'),
    picker = $('product');
  let previous,
    busy = false,
    failed = false,
    checked = 0;
  const manual = new Map();
  let key = 'map',
    product = 'ref',
    dismiss;
  let files = [],
    catalogKey;
  const steps = $('steps');
  function archiveSteps() {
    const point = files.indexOf(previous.object);
    steps.hidden = files.length < 2 || point < 0;
    if (steps.hidden) return;
    const indices = { first: 0, prev: point - 1, next: point + 1, last: files.length - 1 };
    for (const [id, i] of Object.entries(indices)) {
      $(id).disabled = !files[i] || i === point;
      $(id).onclick = () => poll(key, product, null, files[i]);
    }
    $('history').textContent = 'Scan ' + (point + 1) + ' / ' + files.length;
    steps.title = 'Nearby archive scans · ' + previous.object;
  }
  async function catalog(source) {
    const anchor = source.archive;
    catalogKey = anchor;
    files = [];
    if (!anchor) return;
    const prefix = [anchor.slice(4, 8), anchor.slice(8, 10), anchor.slice(10, 12), source.station, ''].join(
      '/',
    );
    try {
      const response = await fetch(
        '/proxy/unidata-nexrad-level2.s3.amazonaws.com/?list-type=2&prefix=' + prefix,
      );
      if (!response.ok) return;
      const list = neighbors(await response.text(), anchor);
      if (catalogKey === anchor) {
        files = list;
        archiveSteps();
      }
    } catch {
      /* The pinned scan remains usable offline. */
    }
  }
  function age() {
    const now = Date.now();
    const archive = key !== 'map' || host.archive;
    badge.textContent = archive ? 'Archive' : freshness(previous, now, failed);
    badge.classList.toggle('recent', !archive && !!previous && !failed && now - previous.last < 900000);
    refresh.hidden = !!archive && !!previous;
  }
  async function poll(nextKey = key, nextProduct = product, proposed, step) {
    if (busy || document.hidden) return;
    const switching = nextKey !== key || nextProduct !== product || !!proposed || !!step;
    const source = nextKey === 'map' ? host : cases[nextKey];
    // Re-use the exact live file on a product switch, even at a scan boundary.
    const archive = step || (nextKey === key && switching && previous ? previous.object : source.archive);
    const measured = ['rot', 'srv'].includes(nextProduct) ? 'vel' : nextProduct;
    const target = {
      station: source.station,
      lon: source.lon,
      lat: source.lat,
      archive,
      product: measured,
    };
    steps.inert = busy = $('applyMotion').disabled = refresh.disabled = choices.disabled = true;
    refresh.textContent = 'Checking…';
    picker.disabled = true;
    picker.value = product;
    const notice = $('notice');
    clearTimeout(dismiss);
    notice.hidden = !switching;
    notice.textContent =
      nextKey === key
        ? 'Preparing ' +
          picker.querySelector('option[value="' + nextProduct + '"]').textContent.toLowerCase() +
          '…'
        : 'Loading Level II scan…';
    choices.value = key;
    let timer;
    try {
      const deadline = new Promise((_, reject) => {
        timer = setTimeout(() => {
          host.cancel();
          reject(Error('Request timed out'));
        }, 90000);
      });
      const packet = await Promise.race([
        host.read(switching ? '' : previous?.object || '', measured, target),
        deadline,
      ]);
      if (packet) {
        let data = unpack(packet, target, switching ? null : previous, Date.now());
        const imported = nextKey === 'map' && scanMotion(host.options?.motion, data.meta.completeMs);
        const custom = proposed ?? manual.get(nextKey);
        const motion = custom ?? imported?.values ?? [60, 25];
        const origin = custom ? 'Manual' : (imported?.label ?? 'Example');
        if (measured !== nextProduct) {
          data = deriveWind(data, nextProduct, ...motion);
          data.example = origin === 'Example';
          data.motionSource = origin;
        }
        if (nextKey === 'map') data = restrictArea(data, host.options?.span);
        data.archived = !!source.archive;
        present(data, nextKey !== key, switching);
        if (proposed) manual.set(nextKey, proposed);
        $('motionSource').textContent =
          origin + (origin === 'Example' ? ' · no matching motion for this scan' : '');
        $('toward').value = motion[0];
        $('knots').value = motion[1];
        previous = data.meta;
        key = nextKey;
        product = nextProduct;
        if (source.archive !== catalogKey) catalog(source);
        else if (source.archive) archiveSteps();
        $('station').textContent = target.station;
        $('date').textContent =
          target.lat.toFixed(3) +
          '°, ' +
          target.lon.toFixed(3) +
          '°' +
          (data.meta.span ? ' · ' + data.meta.span + ' km square' : '');
        notice.hidden = true;
      } else if (switching || !previous) throw Error('Missing initial volume');
      failed = false;
    } catch (e) {
      failed = !switching || !previous;
      console.warn('Storm volume:', e);
      if (switching && previous) {
        notice.hidden = false;
        notice.textContent = 'Scan or product unavailable. Keeping the previous view.';
        dismiss = setTimeout(() => {
          notice.hidden = true;
        }, 6000);
      } else if (!previous) {
        $('loading').textContent = String(e).includes('No samples in selected area')
          ? 'No measurements in this area. Return to the map and draw a larger box.'
          : String(e).includes('No measured echoes')
            ? 'No measured echoes here. Center the map on nearby radar returns.'
            : 'No complete scan available. Retry or choose a different radar.';
      }
    } finally {
      clearTimeout(timer);
      checked = Date.now();
      steps.inert = busy = $('applyMotion').disabled = refresh.disabled = choices.disabled = false;
      choices.value = key;
      picker.value = product;
      picker.disabled = !previous;
      for (const option of picker.options) {
        option.disabled = ['cc', 'zdr', 'kdp'].includes(option.value) && !!previous?.legacy;
        option.title = option.disabled ? 'No dual polarization in this scan' : '';
        option.label = option.textContent + (option.disabled ? ' · No dual polarization' : '');
      }
      refresh.textContent = failed ? 'Retry' : 'Refresh';
      age();
    }
  }
  document.body.classList.add('live');
  $('motion').hidden =
    $('products').hidden =
    choices.hidden =
    $('back').hidden =
    $('location').hidden =
      false;
  choices.options[0].textContent = host.archive ? 'Map replay' : 'Live radar';
  $('applyMotion').onclick = () => {
    if (busy || !$('toward').reportValidity() || !$('knots').reportValidity()) return;
    poll(key, 'srv', [+$('toward').value, +$('knots').value]);
  };
  choices.onchange = () => poll(choices.value, 'ref');
  const selectProduct = async (value) => {
    if (value !== product) await poll(key, value);
    return product === value;
  };
  picker.onchange = () => selectProduct(picker.value);
  $('back').onclick = host.close;
  if (host.setSplit) {
    const split = $('split');
    const size = window.parent.matchMedia('(min-width: 820px)');
    function layout(enabled) {
      host.setSplit(enabled);
      split.hidden = !size.matches;
      $('splitLabel').textContent = enabled ? 'Expand' : 'Split';
      split.setAttribute('aria-pressed', enabled);
      split.title = enabled ? 'Full screen volume' : 'View map and storm together';
    }
    split.hidden = !size.matches;
    split.onclick = () => layout(!host.split);
    const onSize = () => layout(false);
    size.addEventListener('change', onSize);
    window.addEventListener('pagehide', () => size.removeEventListener('change', onSize), { once: true });
  }
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && !event.defaultPrevented && !$('guide').open) host.close();
  });
  $('scan').parentElement.hidden = true;
  $('station').textContent = host.station;
  $('period').textContent = host.archive ? 'Archived Level II volume' : 'Latest completed Level II volume';
  $('loading').textContent = 'Loading Level II volume…';
  $('selection').hidden = $('peak').disabled = true;
  $('guide').querySelector('.kicker').textContent = 'NEXRAD · Level II';
  $('guide')
    .querySelector('h2')
    .insertAdjacentHTML(
      'afterend',
      '<p>Live checks every minute for a completed scan around the map center. Age uses the last included ray. The 2D map can show newer partial sweeps. Historical cases open one full scan. When available, use the arrows to compare up to three earlier and three later scans within 30 minutes on the same UTC day. Return to Map for other times and locations.</p>',
    );
  refresh.onclick = () => poll();
  $('hint').textContent = '80 × 80 km around map center';
  function tick() {
    age();
    if (!checked || (!host.archive && key === 'map' && Date.now() - checked >= 60000)) poll();
  }
  document.addEventListener('visibilitychange', tick);
  setInterval(tick, 10000);
  tick();
  return selectProduct;
}
