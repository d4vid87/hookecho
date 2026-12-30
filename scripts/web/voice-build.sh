#!/usr/bin/env bash
# Optional client-side speech worker. Keep weights and inference out of the
# application shell, and keep individual assets below the Pages file limit.
set -euo pipefail
cd "$(dirname "$0")/../.."
pack=target/tinyasr
out=web/voice/tinyasr-0b8ad96c-v1
mkdir -p "$pack" "$out"
base=https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models
stage() {
  if ! echo "$2  $pack/$1" | sha256sum -c --status 2>/dev/null; then
    curl -fsSL --retry 3 "$base/$1" -o "$pack/$1.tmp"
    echo "$2  $pack/$1.tmp" | sha256sum -c -
    mv "$pack/$1.tmp" "$pack/$1"
  fi
  split -b 20M -d -a 2 "$pack/$1" "$out/$1.part-"
}
stage en-ru-uk.tzf.gz 5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53
stage silero_vad.onnx.gz 4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13
# Isolate SIMD and the cross-compiled dependencies from desktop release builds.
RUSTFLAGS="-C target-feature=+simd128" cargo build --locked --release --target-dir "$pack/build" \
  --target wasm32-unknown-unknown -p hookecho-voice --lib
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name decoder \
  "$pack/build/wasm32-unknown-unknown/release/hookecho_voice.wasm"
cp scripts/web/voice/{worker,capture}.js "$out/"
cat vendor/tinyasr/{UPSTREAM.md,LICENSE,SILERO-LICENSE} > "$out/licenses.txt"
