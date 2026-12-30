export function openVolume(
  latest_storm_volume,
  station,
  lon,
  lat,
  section = false,
  archive = '',
  options = {},
) {
  if (document.querySelector('#storm-volume') || !/^[A-Z0-9]{4}$/.test(station)) return;
  const modal = document.createElement('dialog'),
    frame = document.createElement('iframe');
  modal.id = 'storm-volume';
  modal.style.cssText =
    'inset:0;margin:0;padding:0;border:none;background:#000;width:100%;height:100%;max-width:100%;max-height:100%';
  frame.style.cssText = 'display:block;width:100%;height:100%;border:none';
  frame.title = station + ' storm volume';
  modal.setAttribute('aria-label', frame.title);
  let job,
    generation = 0;
  function cancel() {
    generation++;
    job?.cancel?.();
    job = null;
  }
  let cached, sampleJob;
  let split = false, drag;
  function ratioKey() {
    const device = window.matchMedia('(pointer: coarse)').matches
      ? Math.min(innerWidth, innerHeight) < 600 ? 'phone-' : 'tablet-'
      : '';
    return 'hookecho-volume-split-v1-' + device + (innerWidth > innerHeight ? 'wide' : 'tall');
  }
  const session = new Map();
  function preferred() {
    try {
      const key = ratioKey();
      if (session.has(key)) return session.get(key);
      const value = Number(localStorage.getItem(key));
      if (value > 0 && value < 1) return value;
    } catch { /* Session only */ }
    return 0.49;
  }
  let share;
  function save() {
    const key = ratioKey();
    session.set(key, share);
    try { localStorage.setItem(key, String(share)); } catch { /* Session only */ }
  }
  function cancelDrag() {
    if (!drag) return;
    share = drag.share;
    drag = null;
    if (split) resize();
  }
  function resized() {
    cancelDrag();
    share = preferred();
    resize();
  }
  // Keep the user's preferred ratio when the window temporarily gets narrower.
  function resize() {
    const width = Math.min(innerWidth - 260, Math.max(380, Math.round(innerWidth * share)));
    modal.style.width = width + 'px';
    // Let the radar dock recompute all panel and canvas bounds as one unit.
    document.body.style.setProperty('--volume-width', width + 'px');
    const percent = (value) => Math.round((100 * value) / innerWidth);
    divider.setAttribute('aria-valuemin', percent(380));
    divider.setAttribute('aria-valuemax', percent(innerWidth - 260));
    divider.setAttribute('aria-valuenow', percent(width));
  }
  function setSplit(enabled) {
    split = enabled;
    if (enabled) {
      share = preferred();
      resize();
      window.addEventListener('resize', resized);
    } else {
      cancelDrag();
      window.removeEventListener('resize', resized);
      modal.style.width = '100%';
      document.body.style.removeProperty('--volume-width');
    }
    modal.style.left = enabled ? 'auto' : '0';
    modal.style.borderLeft = enabled ? '1px solid #575b60' : 'none';
    modal.style.paddingLeft = enabled ? '9px' : '0';
    if (divider) divider.hidden = !enabled;
  }
  let divider;
  if (modal.show) {
    modal.style.position = 'fixed';
    modal.style.zIndex = '2147483646';
    modal.style.boxSizing = 'border-box';
    modal.style.overflow = 'hidden';
    divider = document.createElement('div');
    divider.hidden = true;
    divider.tabIndex = 0;
    divider.setAttribute('role', 'separator');
    divider.setAttribute('aria-label', 'Resize radar views');
    divider.setAttribute('aria-orientation', 'vertical');
    divider.style.cssText =
      'position:absolute;inset:0 auto 0 0;width:9px;cursor:col-resize;touch-action:none;background:linear-gradient(#777,#777) center/3px 44px no-repeat';
    const move = (width) => {
      share = Math.min(innerWidth - 260, Math.max(380, width)) / innerWidth;
      resize();
    };
    divider.onpointerdown = (e) => {
      if (drag || e.button !== 0) return;
      divider.setPointerCapture(e.pointerId);
      drag = { id: e.pointerId, share };
    };
    divider.onpointermove = (e) => {
      if (drag?.id === e.pointerId) move(innerWidth - e.clientX);
    };
    divider.onpointercancel = divider.onlostpointercapture = (e) => {
      if (drag?.id === e.pointerId) cancelDrag();
    };
    divider.onpointerup = (e) => {
      if (drag?.id !== e.pointerId) return;
      drag = null;
      save();
    };
    divider.onkeydown = (e) => {
      if (e.key === 'Escape') return drag ? cancelDrag() : modal.close();
      if (!['ArrowLeft', 'ArrowRight'].includes(e.key)) return;
      e.preventDefault();
      move(modal.offsetWidth + (e.key === 'ArrowLeft' ? 32 : -32));
      save();
    };
    modal.append(divider);
  }
  frame.liveVolume = {
    setSplit,
    get split() {
      return split;
    },
    options,
    archive,
    section,
    station,
    lon,
    lat,
    cancel,
    close: () => modal.close(),
    // The history panel reads only a few exact Level II scans on request.
    // Do not replace the interactive product cache or cancel its worker.
    async metrics(station, lon, lat, archive) {
      const token = generation;
      if (!modal.open) return;
      const reuse = cached?.object === archive;
      const packet = reuse ? cached.bytes.slice() : await latest_storm_volume(station, lon, lat, '', archive);
      if (!modal.open || generation !== token || !packet.length) return;
      const offset = packet.length - 18 - packet.at(-2);
      const coords = new DataView(packet.buffer, packet.byteOffset + offset, 16);
      coords.setFloat64(0, lon, true);
      coords.setFloat64(8, lat, true);
      packet[packet.length - 1] = 6;
      const work = (sampleJob = globalThis.__decodeVolume(packet, 'measured-volume', station));
      try {
        return JSON.parse(new TextDecoder().decode(await work));
      } finally {
        if (sampleJob === work) sampleJob = null;
      }
    },
    async read(previous, product = 'ref', source = this) {
      if (!modal.open) return null;
      const token = ++generation;
      const { station, lon, lat, archive } = source;
      const mode = ['ref', 'vel', 'cc', 'sw', 'zdr', 'kdp'].indexOf(product);
      if (mode < 0) throw Error('Unknown product');
      const key = JSON.stringify([station, lon, lat, archive]);
      // Retain just one compressed scan for re-gridding different products.
      // A live refresh always consults the catalog.
      const pinned = archive && cached?.key === key;
      if (pinned && cached.products.has(mode)) return cached.products.get(mode);
      const bytes = pinned
        ? cached.bytes
        : await latest_storm_volume(station, lon, lat, previous, archive || undefined);
      if (token !== generation || !modal.open || !bytes.length) return null;
      // The trailer contains the exact object name even for a live lookup.
      const length = bytes.at(-2);
      const object = new TextDecoder().decode(bytes.subarray(-2 - length, -2));
      if (!pinned)
        cached = {
          object,
          key: JSON.stringify([station, lon, lat, object]),
          bytes,
          products: new Map(),
          size: 0,
        };
      const transfer = bytes.slice();
      transfer[transfer.length - 1] = mode;
      job = globalThis.__decodeVolume(transfer, 'measured-volume', station);
      try {
        const result = await job;
        if (token !== generation || !modal.open) return null;
        // The viewer reads these packets without mutating them. A repeat
        // product visit should not decompress and grid a full scan again.
        if (cached.size + result.byteLength <= 24 * 1024 * 1024) {
          cached.products.set(mode, result);
          cached.size += result.byteLength;
        }
        return result;
      } finally {
        if (token === generation) job = null;
      }
    },
  };
  const syncTheme = () => frame.contentWindow?.dispatchEvent(new Event('hookecho-theme'));
  globalThis.addEventListener?.('hookecho-theme', syncTheme);
  modal.onclose = () => {
    frame.contentWindow?.dispatchEvent(new Event('hookecho-voice-reset'));
    globalThis.removeEventListener?.('hookecho-theme', syncTheme);
    if (split) setSplit(false);
    cancel();
    sampleJob?.cancel?.();
    modal.remove();
    document.getElementById('hookecho')?.focus();
  };
  frame.src = './volume/index.html?live';
  // Release the map decoder and any pending turn before the frame takes focus.
  globalThis.dispatchEvent?.(new Event('hookecho-voice-reset'));
  modal.append(frame);
  document.body.append(modal);
  if (modal.show) modal.show();
  else modal.showModal();
  frame.focus();
}
