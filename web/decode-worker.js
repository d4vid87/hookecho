// Radar, vector-tile and GOES decode, off the thread that draws the map.
// GIF export boots a separate instance of this worker, so encoding cannot hold up radar jobs.
//
// A volume is a gzip wrapper around ~130 bzip2 records — seconds of solid CPU, and on the main
// thread that is seconds of frozen map. The live stream pays a smaller version of the same bill
// at every sweep boundary, which is why it comes here too. This worker runs a second instance of
// the *same* wasm module the page already compiled (the page transfers the `WebAssembly.Module`
// itself, which is structured-cloneable, so there is no second download and no second compile)
// and calls the export selected by the job: radar decode/assembly, vector tessellation, or
// GOES ABI decode, projection and RGB composition. The app never boots here.
//
// The heap is the point as much as the thread: decoding peaks at well over 100 MB of scratch, and
// here that lives in a throwaway wasm memory instead of the one holding every texture and tile.
//
// Protocol, both directions over postMessage:
//   in   { module, glue, parallelRadar?, helper? } boot a decoder or an inflation helper
//   in   { op: "inflate", batch } independent, compressed Archive II records
//   out  { inflated }             record buffers, in batch order
//   in   { id, op, bytes }       run a job (bytes' buffer is transferred in). `op` is
//                                "bin", "mrms", "model", "model-point", "opera", "cwa", "kma", "assemble", "vector", "abi", "abi-project", "abi-rgb", "volume3d", "measured-volume", "import", or "decode".
//   out  { id, ok: ArrayBuffer, timing } postcard-encoded Scan (transferred out)
//   out  { id, err, fatal }      the job failed; `fatal` means a trap poisoned this heap
//   in   { id, op: "gif", frames, width, height, delayMs } transferable RGBA images
//   out  { id, progress }        completed GIF frames (followed by the normal result)

let ready = null;
let helperBoot = null;
const helpers = [];
let releaseTimer;

// Only split complete, modern LDM records. Let the normal decoder handle
// partial uploads, legacy files, gzip and unfamiliar live framing.
function radarRecords(bytes, live) {
  const view = new DataView(bytes);
  const parts = [];
  let pos = 0;
  let prefix;
  if (!live) {
    prefix = new Uint8Array(bytes, 0, 24);
    pos = 24;
  }
  while (pos < bytes.byteLength) {
    if (pos + 4 > bytes.byteLength || parts.length >= 192) return;
    const size = live ? view.getUint32(pos, true) : Math.abs(view.getInt32(pos)) + 4;
    if (live) pos += 4;
    if (size < 8 || pos + size > bytes.byteLength) return;
    if (!prefix) {
      prefix = new Uint8Array(bytes, pos, size);
    } else {
      if (view.getUint16(pos + 4) !== 0x425a || Math.abs(view.getInt32(pos)) !== size - 4) return;
      parts.push(new Uint8Array(bytes, pos, size));
    }
    pos += size;
  }
  if (prefix?.length >= 24 && prefix[0] === 65 && prefix[1] === 82 && prefix[2] === 50 && parts.length >= 4) {
    return {prefix, parts};
  }
}

function releaseHelpers() {
  for (const worker of helpers.splice(0)) worker.terminate();
}

// Use the same hashed worker and compiled module. Helpers only inflate small
// records, never an entire volume. Keep the original input for serial retry.
async function parallelRadar(wasm, bytes, live) {
  const nav = globalThis.navigator;
  if (!helperBoot || !wasm.finish_radar_records || typeof Worker !== "function" ||
      !(nav?.hardwareConcurrency >= 4) || !(nav.deviceMemory >= 4) ||
      nav.userAgentData?.mobile || bytes.byteLength < 512 * 1024) return;
  const records = radarRecords(bytes, live);
  if (!records) return;
  clearTimeout(releaseTimer);
  const {prefix, parts} = records;
  // Reserve at least half the logical cores for drawing, other tabs and the OS.
  // Limit extra WASM heaps on smaller machines or when only a few records arrived.
  const lanes = Math.min(Math.floor(nav.hardwareConcurrency / 2),
    nav.deviceMemory >= 8 && parts.length >= 12 ? 6 : 3);
  const count = lanes - 1;
  while (helpers.length > count) helpers.pop().terminate();
  const bodies = new Array(parts.length);
  // Balance compressed bytes, then restore the original order before decoding.
  const groups = Array.from({length: lanes}, () => ({size: 0, indices: []}));
  for (const i of parts.map((_, i) => i).sort((a, b) => parts[b].byteLength - parts[a].byteLength)) {
    const group = groups.reduce((a, b) => a.size <= b.size ? a : b);
    group.indices.push(i);
    group.size += parts[i].byteLength;
  }
  let deadline;
  try {
    const starting = Array.from({length: count - helpers.length}, () => new Promise((resolve, reject) => {
      const worker = new Worker(self.location.href, {type: "module"});
      helpers.push(worker);
      worker.onerror = e => { e.preventDefault(); reject(e); };
      worker.onmessageerror = reject;
      worker.onmessage = ({data}) => data.ready ? resolve() : reject(Error("worker boot failed"));
      worker.postMessage(helperBoot);
    }));
    const timeout = new Promise((_, reject) => {
      deadline = setTimeout(() => reject(Error("record worker stalled")), 5000);
    });
    // A nested worker can need the parent's event loop to finish startup.
    // Yield until each is ready before occupying this thread with bzip2.
    if (starting.length) await Promise.race([Promise.all(starting), timeout]);
    const jobs = helpers.map((worker, lane) => new Promise((resolve, reject) => {
      const indices = groups[lane].indices;
      worker.onerror = e => { e.preventDefault(); reject(e); };
      worker.onmessageerror = reject;
      worker.onmessage = ({data}) => {
        worker.onmessage = null;
        if (data.inflated?.length !== indices.length) return reject(Error("record decode failed"));
        indices.forEach((i, j) => { bodies[i] = data.inflated[j]; });
        resolve();
      };
      const batch = indices.map(i => parts[i].slice().buffer);
      worker.postMessage({op: "inflate", batch}, batch);
    }));
    jobs.push(Promise.resolve().then(() => {
      for (const i of groups[count].indices) bodies[i] = wasm.inflate_radar_record(parts[i]).buffer;
    }));
    await Promise.race([Promise.all(jobs), timeout]);
  } catch (error) {
    releaseHelpers();
    if (error instanceof WebAssembly.RuntimeError) throw error;
    helperBoot = null;
    return;
  } finally {
    clearTimeout(deadline);
    if (helpers.length) releaseTimer = setTimeout(releaseHelpers, 15000);
  }
  return wasm.finish_radar_records(prefix, bodies, live);
}

async function boot(module, glue) {
  // Dynamic import so this file names no content-hashed asset: the page, which does know the
  // hashed name, passes it in. That keeps decode-worker.js itself unhashed and cache-bustable.
  const wasm = await import(glue);
  await wasm.default({ module_or_path: module });
  return wasm;
}

self.onmessage = async (e) => {
  const msg = e.data;

  if (msg.module) {
    // Ordinary decoders choose lanes per scan and device. Helpers are leaves,
    // and constrained hosts such as Family Hub can opt out at startup.
    helperBoot = msg.helper || msg.parallelRadar === false
      ? null : {module: msg.module, glue: msg.glue, helper: true};
    ready = boot(msg.module, msg.glue);
    if (msg.helper) ready.then(() => self.postMessage({ready: true}), () => self.postMessage({ready: false}));
    // A boot failure must not become an unhandled rejection that kills the worker before the
    // page can hear about it; the first decode reports it instead.
    ready.catch(() => {});
    return;
  }

  const { id, bytes, op } = msg;
  let started = null;
  const timing = () => {
    if (started === null) return null;
    const ended = performance.now();
    return { workerStartAtUtcMs: performance.timeOrigin + started,
      workerEndAtUtcMs: performance.timeOrigin + ended, decodeMs: ended - started };
  };
  try {
    const wasm = await ready;
    started = performance.now();
    if (op === "inflate") {
      const inflated = msg.batch.map(part => wasm.inflate_radar_record(new Uint8Array(part)).buffer);
      self.postMessage({inflated}, inflated);
      return;
    }
    if (op === "gif") {
      const out = wasm.encode_gif_worker(msg.frames, msg.width, msg.height, msg.delayMs,
        progress => self.postMessage({ id, progress }));
      self.postMessage({ id, ok: out.buffer, timing: timing() }, [out.buffer]);
      return;
    }
    const run = op === "vector" ? wasm.tessellate_vector_tile
      : op === "assemble" ? wasm.assemble_live_chunks
      : op === "bin" ? wasm.bin_radar_display
      : op === "volume3d" ? wasm.build_volume3d
      : op === "measured-volume" ? wasm.measured_volume
      : op === "mrms" ? wasm.decode_mrms
      : op === "mrms-point" ? wasm.sample_mrms_precip_rate
      : op === "model-point" ? wasm.sample_model_point
      : op === "model" ? wasm.decode_model
      : op === "opera" ? wasm.decode_opera_composite
      : op === "cwa" ? wasm.decode_cwa
      : op === "kma" ? wasm.decode_kma
      : op === "abi" ? wasm.decode_goes_abi
      : op === "abi-rgb" ? wasm.compose_goes_rgb
      : op === "abi-project" ? wasm.project_goes_abi
      : op === "import" ? wasm.prepare_import_document : wasm.decode_archive2;
    const parallel = (op === "decode" || op === "assemble") && await parallelRadar(wasm, bytes, op === "assemble");
    const out = parallel || run(new Uint8Array(bytes));
    // Transfer rather than copy: a decoded volume is tens of MB and the worker is done with it.
    self.postMessage({ id, ok: out.buffer, timing: timing() }, [out.buffer]);
  } catch (err) {
    // A trap is not a bad volume: it has poisoned this instance's heap, and every later job here
    // would fail too. Say which it was so the page can decide whether to rebuild the worker.
    const fatal = err instanceof WebAssembly.RuntimeError;
    self.postMessage({ id, err: String((err && err.message) || err), fatal, timing: timing() });
  }
};
