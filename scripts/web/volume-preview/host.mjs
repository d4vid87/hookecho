// Same module instance and worker queue as the map. Only loaded by live.sh.
import { latest_storm_volume } from '../dist/hookecho.js?boot=2';

globalThis.__openStormVolume = (station, lon, lat) => {
  if (document.querySelector('#storm-volume') || !/^[A-Z0-9]{4}$/.test(station)) return;
  const modal = document.createElement('dialog'),
    frame = document.createElement('iframe');
  modal.id = 'storm-volume';
  modal.style.cssText =
    'inset:0;margin:0;padding:0;border:none;background:#050c16;width:100%;height:100%;max-width:100%;max-height:100%';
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
  frame.liveVolume = {
    station,
    lon,
    lat,
    cancel,
    close: () => modal.close(),
    async read(previous) {
      const token = ++generation;
      const bytes = await latest_storm_volume(station, lon, lat, previous);
      if (token !== generation || !modal.open || !bytes.length) return null;
      job = globalThis.__decodeVolume(bytes, 'measured-volume', station);
      try {
        return await job;
      } finally {
        if (token === generation) job = null;
      }
    },
  };
  modal.onclose = () => {
    cancel();
    modal.remove();
    document.getElementById('hookecho')?.focus();
  };
  frame.src = './volume/index.html?live';
  modal.append(frame);
  document.body.append(modal);
  modal.showModal();
  frame.focus();
};
