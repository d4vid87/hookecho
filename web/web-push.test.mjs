import assert from 'node:assert/strict';
import {test} from 'node:test';
import {reconcilePlaces, serverPlaces, preview} from './web-push.js';

test('only opted-in coordinates leave the browser, and a move invalidates queued matches', () => {
  const chosen = {id: '1234', name: 'Home', lat: 35, lon: -97, showName: true, revision: 'old'};
  const next = () => 'new';
  const markers = [['1234', 'Cabin', 35, -97], ['5678', 'Work', 40, -90]];
  const renamed = reconcilePlaces([chosen], markers, next);
  assert.deepEqual(renamed, [{...chosen, name: 'Cabin'}]);
  assert.deepEqual(serverPlaces(renamed), [{id: '1234', lat: 35, lon: -97, revision: 'old'}]);
  markers[0][2] = 37;
  assert.equal(reconcilePlaces([chosen], markers, next)[0].revision, 'new');
  assert.deepEqual(reconcilePlaces([chosen], [['1234', 'Home', 35, -96]], next),
    [{...chosen, lon: -96, revision: 'new'}]);
  for (const [lat, lon] of [[NaN, 0], [0, Infinity], [null, -96], [91, 0], [0, -181]]) {
    assert.deepEqual(reconcilePlaces([chosen], [['1234', 'Home', lat, lon]], next), []);
  }
  assert.deepEqual(reconcilePlaces([chosen], [markers[1]], next), []);
});

test('the lock-screen preview uses a generic label unless a nickname is explicitly shared', () => {
  assert.match(preview('Cabin', false), /one of your saved places/);
  assert.doesNotMatch(preview('Cabin', false), /Cabin/);
  assert.match(preview('Cabin', true), /Cabin/);
  assert.equal(preview('  A\u0000B\u202eC  ', true), 'Tornado Warning — A B C');
  assert.equal(preview('\u0000\u202e', true), preview('', false));
});
