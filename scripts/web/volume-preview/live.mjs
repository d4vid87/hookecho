import { decode } from './data.mjs';

// Reject stale responses for a different site, focus, or acquisition before
// replacing a usable snapshot. A newer volume is always installed atomically.
export function unpack(packet, location, previous, now) {
  const size = new DataView(packet.buffer, packet.byteOffset, packet.byteLength).getUint32(0, true);
  if (!size || size > 65536 || size + 4 >= packet.length) throw Error('Invalid scan header');
  const meta = JSON.parse(new TextDecoder().decode(packet.subarray(4, size + 4)));
  const { station, lon, lat } = location;
  if (
    meta.station !== station ||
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

export function follow(host, present) {
  const $ = (id) => document.getElementById(id);
  const badge = document.querySelector('.archive');
  const refresh = $('refresh');
  let previous,
    busy = false,
    failed = false,
    checked = 0;
  function age() {
    const now = Date.now();
    badge.textContent = freshness(previous, now, failed);
    badge.classList.toggle('recent', !!previous && !failed && now - previous.last < 900000);
  }
  async function poll() {
    if (busy || document.hidden) return;
    busy = refresh.disabled = true;
    refresh.textContent = 'Checking…';
    let timer;
    try {
      const deadline = new Promise((_, reject) => {
        timer = setTimeout(() => {
          host.cancel();
          reject(Error('Request timed out'));
        }, 90000);
      });
      const packet = await Promise.race([host.read(previous?.object || ''), deadline]);
      if (packet) {
        const data = unpack(packet, host, previous, Date.now());
        present(data);
        previous = data.meta;
      } else if (!previous) throw Error('Missing initial volume');
      failed = false;
    } catch (e) {
      failed = true;
      console.warn('Storm volume:', e);
      if (!previous) {
        $('loading').textContent = String(e).includes('No measured echoes')
          ? 'No measured echoes here. Center the map on nearby radar returns.'
          : 'No complete scan available. Retry or choose a different radar.';
      }
    } finally {
      clearTimeout(timer);
      checked = Date.now();
      busy = refresh.disabled = false;
      refresh.textContent = failed ? 'Retry' : 'Refresh';
      age();
    }
  }
  document.body.classList.add('live');
  $('back').hidden = $('location').hidden = false;
  $('back').onclick = host.close;
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && !$('guide').open) host.close();
  });
  $('scan').parentElement.hidden = true;
  $('station').textContent = host.station;
  $('period').textContent = 'Latest completed Level II volume';
  $('date').textContent = host.lat.toFixed(3) + '°, ' + host.lon.toFixed(3) + '°';
  $('loading').textContent = 'Loading Level II volume…';
  $('selection').hidden = $('peak').disabled = true;
  $('guide').querySelector('.kicker').textContent = 'Level II · Auto-refresh';
  $('guide')
    .querySelector('h2')
    .insertAdjacentHTML(
      'afterend',
      '<p>Each minute we check for a completed scan around the map center. The age uses the last included reflectivity ray. The 2D map can show newer partial sweeps. Return to the map to change location.</p>',
    );
  refresh.onclick = poll;
  $('hint').textContent = '80 × 80 km around map center';
  $('threshold').textContent = $('floor').value + ' dBZ';
  function tick() {
    age();
    if (Date.now() - checked >= 60000) poll();
  }
  document.addEventListener('visibilitychange', tick);
  setInterval(tick, 10000);
  tick();
}
