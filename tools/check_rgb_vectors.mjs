// SPDX-License-Identifier: MIT
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { layerDigest } from './colors/web/protocol.mjs';

const reports = readFileSync(0, 'utf8').trim().split(/\r?\n/).map(line => Buffer.from(JSON.parse(line)));
assert.equal(reports.length, 8);
for (const [layer, reply] of reports.entries()) {
  assert.equal(reply.length, 32);
  assert.deepEqual([...reply.subarray(0, 3)], [2, 0xae, layer]);
  const leds = Array.from({length: 72}, (_, i) => {
    const flags = (i + layer) % 16;
    return {rgb: [flags, 0xa5, i], blink: [flags, 0xaa, i], flags};
  });
  assert.equal(reply.readUInt32LE(3), layerDigest(leds));
}
console.log('PASS firmware and editor RGB digests match on all 8 layers');
