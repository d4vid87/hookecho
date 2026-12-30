import test from 'node:test';
import assert from 'node:assert/strict';
import { volumeVoice } from './voice.mjs';

function workstation(t) {
  const replies = [], clicks = [];
  globalThis.window = new EventTarget();
  globalThis.document = { hidden: false };
  window.addEventListener('hookecho-voice', (e) => replies.push(e.detail));
  t.after(() => {
    delete globalThis.window;
    delete globalThis.document;
  });
  const controls = {
    cases: { value: 'map' }, guide: {}, volumeEditing: { hidden: true }, loading: { hidden: true },
    views: { querySelector: (s) => button(s) }, scales: { querySelector: (s) => button(s) },
  };
  function button(id) {
    return controls[id] ??= {
      active: false,
      closest() { return this.hidden || this.inert; },
      getAttribute() { return String(this.active); },
      click() { this.active = !this.active; clicks.push(id); },
    };
  }
  button('product').options = ['ref', 'vel', 'rot', 'cc'].map((value) => ({
    value, textContent: value.toUpperCase(), disabled: value === 'cc',
  }));
  const state = {
    data: { product: 'ref', meta: { object: 'scan1' } }, view: '3d',
    selectProduct: async (key) => { state.data.product = key; return true; },
  };
  const send = volumeVoice(button, state);
  let turn = 0;
  async function say(key) {
    await send('voice:begin', ++turn);
    await send('voice:heard:' + key, turn);
    return replies.at(-1)?.state;
  }
  return { button, state, send, say, clicks, replies };
}

test('volume products apply once, respect scan identity and only undo the latest turn', async (t) => {
  const { state, send, say, replies } = workstation(t);
  assert.equal(await say('product:ROT'), 'undo');
  assert.equal(state.data.product, 'rot');
  await send('voice:heard:product:VEL', 1);
  assert.equal(state.data.product, 'rot');
  await send('voice:undo', 1);
  assert.equal(state.data.product, 'ref');
  assert.equal(replies.at(-1).state, 'done');
  assert.equal(await say('product:VEL'), 'undo');
  state.data.meta.object = 'scan2';
  await send('voice:undo', 2);
  assert.equal(replies.at(-1).state, 'error');
  assert.equal(state.data.product, 'vel');
});

test('stale, cancelled, unavailable and map-only requests never fall through to an action', async (t) => {
  const { state, button, send, say, clicks, replies } = workstation(t);
  await send('voice:begin', 20);
  await send('voice:cancel', 20);
  await send('voice:heard:map', 20);
  assert.deepEqual(replies, []);
  await send('voice:begin', 21);
  state.view = 'slice';
  await send('voice:heard:product:VEL', 21);
  assert.equal(replies.at(-1).state, 'error');
  button('next').disabled = button('iso').hidden = button('prev').inert = true;
  for (const key of ['next', 'previous', 'product:CC', 'product:PHI', 'iso', 'play', 'places', 'view:dual'])
    assert.equal(await say(key), 'error', key);
  state.selectProduct = async () => false;
  assert.equal(await say('product:VEL'), 'error');
  button('volumeEditing').hidden = false;
  assert.equal(await say('map'), 'error');
  assert.deepEqual(clicks, []);
  assert.equal(state.data.product, 'ref');
});

test('a switch to an orbiting slice invalidates an in-flight 3D command', async (t) => {
  const { state, send, clicks, replies } = workstation(t);
  await send('voice:begin', 1);
  state.orbit = true;
  await send('voice:heard:peak', 1);
  assert.equal(replies.at(-1).state, 'error');
  assert.deepEqual(clicks, []);
});

test('volume views, camera, scan arrows and explicit display options target the local controls', async (t) => {
  const { state, say, clicks } = workstation(t);
  for (const key of ['top', 'slice', '3d', 'height2', 'peak', 'in', 'out', 'fit',
    'first', 'previous', 'next', 'last', 'split', 'split', 'expand', 'profile', 'hide-profile',
    'trends', 'hide-trends', 'iso', 'iso', 'hide-iso', 'shell', 'hide-shell', 'draw', 'draw'])
    assert.equal(await say(key), 'done', key);
  state.line = {};
  assert.equal(await say('draw'), 'error');
  assert.deepEqual(clicks, [
    '[data-view="top"]', '[data-view="slice"]', '[data-view="3d"]', '[data-scale="2"]',
    'peak', 'plus', 'minus', 'reset', 'first', 'prev', 'next', 'last', 'split', 'split',
    'profileToggle', 'profileToggle', 'trendOpen', 'trendOpen', 'iso', 'iso', 'shell', 'shell', 'cut',
  ]);
});

test('pause works across a live loop frame change, and a cancelled load cannot offer Undo', async (t) => {
  const { state, send, replies } = workstation(t);
  let playing = true;
  state.looping = () => playing;
  state.playLoop = (value) => { playing = value; };
  await send('voice:begin', 1);
  state.data.meta.object = 'scan2';
  await send('voice:heard:pause', 1);
  assert.equal(playing, false);
  let resolve;
  state.selectProduct = () => new Promise((finish) => { resolve = finish; });
  await send('voice:begin', 2);
  const request = send('voice:heard:product:ROT', 2);
  await send('voice:cancel', 2);
  resolve(true);
  await request;
  assert.deepEqual(replies.map((r) => r.state), ['done', 'applying']);
});
