import fs from 'node:fs/promises';
import {fixtureRadar} from './radar.mjs';

export async function installSweepLoop(page, base) {
  // The live viewer checks observation age separately from listing times.
  // Replay one sweep under six neighboring keys to isolate display handoffs.
  const scan = await fs.readFile(new URL('../../../crates/wxdata/tests/data/kdmx-one-sweep.bin', import.meta.url));
  const slot = (scan.readUInt32BE(12) - 1) * 86400000 + scan.readUInt32BE(16);
  const times = Array.from({length: 6}, (_, i) =>
    new Date(slot - (5 - i) * 60000).toISOString().slice(11, 19).replaceAll(':', ''));
  await page.evaluateOnNewDocument(epoch => {
    const OriginalDate = Date;
    const offset = epoch - OriginalDate.now();
    globalThis.Date = class extends OriginalDate {
      static now() { return OriginalDate.now() + offset; }
      constructor(...args) { super(...(args.length ? args : [OriginalDate.now() + offset])); }
    };
  }, slot + 360000);
  const networkState = {};
  const requests = await fixtureRadar(page, {
    networkState, appOrigin: new URL(base).origin,
    recordedVolumes: Object.fromEntries(times.map(time => [time, scan])),
    recordedDates: Object.fromEntries(times.map(time => [time, new Date(slot).toISOString().slice(0, 10)])),
    vector: true, emptyOverlays: true,
    warningArchiveResponse: () => ({status: 200, contentType: 'application/geo+json',
      body: JSON.stringify({type: 'FeatureCollection', features: []})}),
  });
  return {times, requests, networkState};
}
