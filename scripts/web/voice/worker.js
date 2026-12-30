/* global URL, caches, fetch, postMessage, Response */
import init, { Decoder, intent, volume_intent } from "./decoder.js?v=7";

const urls = ["en-ru-uk.tzf.gz.part-00", "en-ru-uk.tzf.gz.part-01", "silero_vad.onnx.gz.part-00"].map(
  (name) => new URL(name, import.meta.url).href,
);
const worker = new URL(import.meta.url);
const wasm = new URL("decoder_bg.wasm" + worker.search, worker);
let decoder;
async function load(install) {
  const cache = await caches.open("voice-tinyasr-0b8ad96c");
  // Only clear an incomplete or corrupt pack. Offline and runtime errors
  // must leave a verified installation intact.
  const repair = async () => {
    await Promise.all(urls.map((url) => cache.delete(url)));
    postMessage({ state: "repair", label: "English pack damaged. Download it again." });
  };
  // Pinned pack, split at 20 MiB by voice-build.sh. Stream directly into
  // the decoder inputs instead of retaining another full copy of the pack.
  const joined = new Uint8Array(33400935);
  const parts = [joined.subarray(0, 20971520), joined.subarray(20971520), new Uint8Array(1936861)];
  for (const [i, url] of urls.entries()) {
    const r = (await cache.match(url)) || (install && (await fetch(url, { cache: "no-store" })));
    if (!r && !install) return repair();
    if (!r?.ok) throw Error("Download the English voice pack to begin.");
    if (!r.body) return repair();
    const reader = r.body.getReader();
    let offset = 0;
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      if (offset + value.length > parts[i].length) {
        await reader.cancel();
        return repair();
      }
      parts[i].set(value, offset);
      offset += value.length;
    }
    if (offset !== parts[i].length) return repair();
    postMessage({ state: "loading", label: "Loading English · " + (i + 1) + " of 3" });
  }
  await init({ module_or_path: wasm });
  // Rust verifies both compressed digests before decompressing or parsing.
  try {
    decoder = new Decoder(joined, parts[2]);
  } catch (error) {
    if (String(error).startsWith("Invalid English voice pack")) return repair();
    throw error;
  }
  // Upgrade the small runtime without discarding already verified model chunks.
  if (install || !(await cache.match(worker))) {
    await cache.addAll([
      worker.href, wasm.href,
      ...["capture.js?v=7", "decoder.js?v=7", "licenses.txt"].map((name) => new URL(name, worker).href),
    ]);
  }
  if (install) {
    for (const [i, url] of urls.entries()) await cache.put(url, new Response(parts[i]));
  }
  postMessage({ state: "ready" });
}
globalThis.onmessage = async ({ data }) => {
  try {
    if (data.load) return await load(data.install);
    const text = decoder.hear(data.samples);
    postMessage({ id: data.id, text, key: data.volume ? volume_intent(text) : intent(text) });
  } catch {
    postMessage({
      state: "error",
      label: data.load
        ? "Couldn’t load the English pack. Check storage and try downloading again."
        : "Couldn’t recognize speech. Try again.",
    });
  }
};
