// Keep the canonical URL and uncompressed asset for streaming compilation,
// offline caches, range requests and clients without Brotli support.
import { readFileSync, writeFileSync } from "node:fs";
import { brotliCompressSync, brotliDecompressSync, constants } from "node:zlib";

for (const path of process.argv.slice(2)) {
  const original = readFileSync(path);
  const compressed = brotliCompressSync(original, {
    params: {
      [constants.BROTLI_PARAM_QUALITY]: 10,
      [constants.BROTLI_PARAM_LGWIN]: 24,
      [constants.BROTLI_PARAM_SIZE_HINT]: original.length,
    },
  });
  if (!brotliDecompressSync(compressed).equals(original)) {
    throw new Error(`Brotli round trip failed for ${path}`);
  }
  writeFileSync(path + ".br", compressed);
  console.log(`${path}: ${original.length} raw, ${compressed.length} Brotli`);
}
