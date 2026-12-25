// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import { convertLegacy, inspectLegacy, LEGACY_FORMAT } from '../web/legacy.mjs';

function fixture() {
  return {
    format: LEGACY_FORMAT, keyboardName: 'Panda Sofle', ledCount: 72, layerCount: 8,
    colors: Array.from({ length: 8 }, (_, layer) => Array.from({ length: 72 }, (_, led) =>
      '#' + [layer, led, 255 - led].map(n => n.toString(16).padStart(2, '0')).join(''))),
    blinkColors: Array.from({ length: 8 }, () => Array(72).fill('#A1b2C3')),
    lockFlags: Array.from({ length: 8 }, () => Array.from({ length: 72 }, (_, led) => led % 16)),
  };
}

for (const platform of ['rmk', 'qmk']) {
  test(`legacy ${platform} conversion preserves every LED, layer, RGB channel and flag combination`, () => {
    const original = fixture(), before = structuredClone(original);
    const { project, source, warnings } = convertLegacy(original, platform, { confirmedMap: true });
    assert.equal(project.platform, platform);
    assert.equal(project.ledMap, 'pandakb-sofle-rgb-72-v1');
    assert.equal(source.keyboardName, 'Panda Sofle');
    assert.equal(warnings.length, 1);
    for (let layer = 0; layer < 8; layer++) {
      for (let led = 0; led < 72; led++) {
        assert.deepEqual(project.layers[layer][led], { rgb: [layer, led, 255 - led], blink: [161, 178, 195], flags: led % 16 });
      }
    }
    project.layers[0][0].rgb[0] = 50;
    assert.deepEqual(original, before, 'conversion must not mutate or share source arrays');
  });
}

test('legacy mapping requires explicit confirmation even for a plausible keyboard name', () => {
  const value = fixture();
  assert.throws(() => convertLegacy(value, 'rmk'), /Confirm/);
  assert.throws(() => convertLegacy(value, 'rmk', { confirmedMap: 'yes' }), /Confirm/);
  assert.equal(inspectLegacy(value, 'rmk').project.platform, 'rmk');
  assert.throws(() => inspectLegacy(value, 'unknown'), /Unknown platform/);
});

test('pre-blink exports use an explicit black default and report it', () => {
  const value = fixture(); delete value.blinkColors;
  const { project, warnings } = convertLegacy(value, 'qmk', { confirmedMap: true });
  assert.deepEqual(project.layers[7][71].blink, [0, 0, 0]);
  assert.equal(project.layers[7][71].flags, 7);
  assert.equal(warnings.length, 2);
});

test('legacy conversion rejects partial arrays, malformed colors, coercions and unknown flags', () => {
  const mutations = [
    v => { v.format = 'unrelated'; }, v => { v.ledCount = '72'; }, v => { v.layerCount = 7; },
    v => { v.colors.pop(); }, v => { v.colors[3].pop(); }, v => { v.colors[2][4] = '#fff'; },
    v => { v.colors[0][0] = '#000000<script>'; }, v => { v.lockFlags[4][2] = 16; },
    v => { v.lockFlags[4][2] = false; }, v => { v.lockFlags[4].pop(); },
    v => { v.blinkColors = null; }, v => { v.blinkColors[7][71] = null; },
  ];
  for (const mutate of mutations) {
    const value = fixture(); mutate(value);
    assert.throws(() => inspectLegacy(value, 'rmk'));
  }
});
