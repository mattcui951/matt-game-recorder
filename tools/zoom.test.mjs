// npm test
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { nextZoom, resultZoom, wheelNotches, zoomKey } from '../src/lib/zoom.ts';

const run = (level, action, n, size = 100) => (n ? run(nextZoom(level, action, size), action, n - 1, size) : level);
const press = (key, code, mods = { ctrlKey: true }, mac = false) => zoomKey({ key, code, ctrlKey: false, metaKey: false, altKey: false, ...mods }, mac);

test('steps of 10, limits and reset', () => {
  assert.equal(nextZoom(100, 'in', 100), 110);
  assert.equal(nextZoom(100, 'out', 100), 90);
  assert.equal(run(100, 'in', 30), 200);
  assert.equal(run(100, 'out', 30), 50);
  assert.equal(nextZoom(170, 'reset', 100), 100);
});

test('size times level stays within 50 to 200', () => {
  // Size 150: level 130 gives 195 and is the last step in, 10 more points do not fit.
  assert.equal(resultZoom(150, 130), 195);
  assert.equal(run(100, 'in', 9, 150), 130);
  assert.equal(nextZoom(130, 'in', 150), 130);
  assert.equal(nextZoom(130, 'out', 150), 120);
  // Size 80: level 70 gives 56; 60 would give 48.
  assert.equal(run(100, 'out', 9, 80), 70);
  assert.equal(nextZoom(70, 'out', 80), 70);
});

test('after a size change the result is clamped and the opposite step shows at once', () => {
  // Size raised to 150 with level 140 or 160 saved.
  assert.equal(resultZoom(150, 140), 200);
  assert.equal(nextZoom(140, 'in', 150), 140);
  assert.equal(nextZoom(140, 'out', 150), 130);
  assert.equal(nextZoom(160, 'out', 150), 130);
  // Size lowered to 80 with level 60 or 50 saved.
  assert.equal(resultZoom(80, 60), 50);
  assert.equal(nextZoom(60, 'out', 80), 60);
  assert.equal(nextZoom(60, 'in', 80), 70);
  assert.equal(nextZoom(50, 'in', 80), 70);
  assert.equal(nextZoom(150, 'reset', 150), 100);
});

test('shortcuts', () => {
  for (const [key, code] of [['=', 'Equal'], ['+', 'Equal'], ['+', 'NumpadAdd']]) assert.equal(press(key, code), 'in');
  for (const [key, code] of [['-', 'Minus'], ['-', 'NumpadSubtract']]) assert.equal(press(key, code), 'out');
  for (const [key, code] of [['0', 'Digit0'], ['0', 'Numpad0'], ['Insert', 'Numpad0']]) assert.equal(press(key, code), 'reset');
  assert.equal(press('=', 'Equal', {}), null);
  assert.equal(press('Insert', 'Insert'), null);
  assert.equal(press('-', 'Minus', { ctrlKey: true, altKey: true }), null);
  assert.equal(press('=', 'Equal', { metaKey: true }, true), 'in');
  assert.equal(press('=', 'Equal', { ctrlKey: true }, true), null);
});

test('one step per wheel notch, small trackpad movements add up', () => {
  assert.deepEqual(wheelNotches(0, 120), { notches: 1, rest: 0 });
  assert.deepEqual(wheelNotches(0, -240), { notches: -2, rest: 0 });
  // Deltas as Chromium rounds them at 90% and 110%, scaled back.
  assert.equal(wheelNotches(0, 133 * 0.9).notches, 1);
  assert.equal(wheelNotches(0, -109 * 1.1).notches, -1);
  let rest = 0;
  let total = 0;
  for (let i = 0; i < 25; i++) {
    const r = wheelNotches(rest, 12);
    rest = r.rest;
    total += r.notches;
  }
  assert.equal(total, 2); // 300 units: two notches
  // Turning back starts afresh.
  assert.deepEqual(wheelNotches(100, -60), { notches: -0, rest: -60 });
});
