import { test } from 'node:test';
import assert from 'node:assert/strict';
import { midnight, validLayout, move } from './layout.mjs';

test('Midnight defaults are independent and every group can change docks', () => {
  for (const mode of ['presenter', 'director']) {
    const base = midnight(mode);
    assert.equal(base.share, mode === 'presenter' ? 67 : 50);
    for (const keys of [
      ['preview', 'program', 'bottom'],
      ['tabs', 'other'],
      ['tools'],
      ['products'],
    ]) {
      for (const from of keys)
        for (const id of base[from])
          for (const to of keys) {
            const next = move(base, from, id, to, 0);
            assert.equal(next[to][0], id);
            assert.ok(validLayout(next));
          }
    }
    assert.deepEqual(base, midnight(mode));
  }
});
test('Import rejects missing, repeated, misplaced and private data', () => {
  const base = midnight();
  for (const patch of [
    { version: 2 },
    { share: 76 },
    { share: 34 },
    { share: 50.5 },
    { reverse: 'yes' },
    { token: 'secret' },
    { tools: [] },
    { products: [...base.products, 'REF'] },
    { preview: ['shots', 'products', 'playback'] },
    { tabs: [], other: base.tabs },
    { tabs: 'radar' },
    { other: null },
  ]) {
    assert.equal(validLayout({ ...base, ...patch }), false);
  }
  assert.equal(validLayout(null), false);
});

test('Optional panel sizes accept only bounded geometry and known groups', () => {
  const base = midnight();
  for (const sizes of [
    { tools: { width: 20, height: 0 }, panels: { width: 100, height: 1200 } },
    { playback: { width: 50, height: 48 } },
  ])
    assert.ok(validLayout({ ...base, sizes }));
  for (const sizes of [
    null,
    [],
    { cameras: { width: 50, height: 0 } },
    { products: { width: 19, height: 0 } },
    { products: { width: 101, height: 48 } },
    { extra: { width: 70.5, height: 64 } },
    { shots: { width: 100, height: 1201 } },
    { panels: { width: 70, height: 1 } },
    { tools: { width: 100, height: 0, url: '' } },
  ])
    assert.equal(validLayout({ ...base, sizes }), false);
});

test('FlexLayout imports keep both monitors visible and include every control exactly once', () => {
  const base = midnight();
  const group = (...tabs) => ({ w: 50, selected: 0, tabs });
  const flex = {
    w: 100,
    children: [
      { w: 70, children: [group('preview'), group('tools', 'products', 'playback')] },
      { w: 30, children: [group('program'), group(...base.tabs, 'shots')] },
    ],
  };
  assert.equal(validLayout({ ...base, flex }), true);
  for (const corrupt of [
    tree => tree.children.pop(),
    tree => tree.children[0].children[1].tabs.push('shots'),
    tree => tree.children[0].children[0].tabs.push(tree.children[0].children[1].tabs.pop()),
    tree => tree.children[1].children[1].selected = 99,
    tree => tree.children[1].w = 0,
    tree => tree.children[1].children[0].url = 'private',
  ]) {
    const copy = structuredClone(flex);
    corrupt(copy);
    assert.equal(validLayout({ ...base, flex: copy }), false);
  }
});
