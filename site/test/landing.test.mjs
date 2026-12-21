import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const script = readFileSync(new URL("../src/landing/renderer.js", import.meta.url), "utf8");

// Run the real worker message loop without compiling a shader or requiring a GPU.
function storm(device) {
  const messages = [], draws = [], sizes = [];
  const gl = {
    getExtension: () => null,
    getParameter: () => device,
    clientWaitSync: () => gl.status,
    TIMEOUT_EXPIRED: 1, WAIT_FAILED: 2,
    fenceSync: () => ({}),
    isContextLost: () => false,
    deleteSync() {}, flush() {},
  };
  const canvas = gl.canvas = {
    width: 300, height: 150, addEventListener() {},
    getContext(type, options) {
      assert.equal(type, "webgl2");
      assert.ok(options.failIfMajorPerformanceCaveat);
      return gl;
    },
  };
  const self = { postMessage: message => messages.push(message) };
  const render = {
    size: (w, h) => sizes.push([w, h]),
    draw: (...args) => draws.push(args),
  };
  runInNewContext(script + "\ncreateStorm = () => render", {
    self, render, performance: { now: () => gl.now },
  });
  const send = async data => {
    await self.onmessage({ data });
    return messages.pop();
  };
  return {
    init: () => send({ canvas }),
    frame: (status, time, cloudWidth = 300, cloudHeight = 150) => {
      gl.status = status;
      gl.now = time;
      return send({ width: 300, height: 150, cloudWidth, cloudHeight, time, lift: 0 });
    },
    gl, draws, sizes,
  };
}

test("software WebGL goes straight to the poster without creating a render loop", async () => {
  for (const name of ["ANGLE (Google, Vulkan SwiftShader Device)", "Mesa llvmpipe", "Microsoft Basic Render Driver"]) {
    assert.equal(await storm(name).init(), "still");
  }
});

test("storm initializes the default-size viewport and never queues a second GPU frame", async () => {
  const { init, frame, gl, draws, sizes } = storm("hardware");
  assert.equal(await init(), "ready");
  assert.equal(await frame(0, 0), "drawn");
  assert.deepEqual(sizes, [[300, 150]]);
  assert.equal(await frame(gl.TIMEOUT_EXPIRED, 16), "busy");
  assert.equal(await frame(0, 32), "drawn");
  assert.equal(await frame(gl.WAIT_FAILED, 48), "still");
  assert.deepEqual(draws, [[0, 0, 300, 150], [32, 0, 300, 150]]);
  assert.equal(sizes.length, 1);
});

test("adaptive cloud resolution leaves the horizon and canvas at full size", async () => {
  const { init, frame, draws, sizes } = storm("hardware");
  await init();
  await frame(0, 0, 200, 100);
  await frame(0, 16, 150, 75);
  await frame(0, 32, 300, 150);
  assert.deepEqual(sizes, [[300, 150]]);
  assert.deepEqual(draws, [[0, 0, 200, 100], [16, 0, 150, 75], [32, 0, 300, 150]]);
});

test("permanently busy GPU falls back instead of polling indefinitely", async () => {
  const { init, frame, gl, draws } = storm("hardware");
  await init();
  await frame(0, 0);
  assert.equal(await frame(gl.TIMEOUT_EXPIRED, 50), "busy");
  assert.equal(await frame(gl.TIMEOUT_EXPIRED, 600), "still");
  assert.equal(draws.length, 1);
});
