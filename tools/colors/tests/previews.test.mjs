// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import {sampleColor} from '../web/previews.mjs';
import {frames} from '../web/oled.mjs';

test('Each selectable OLED sample contains a complete 32 by 128 frame',()=>{
  assert.equal(frames.length,26);
  assert.equal(new Set(frames.slice(21)).size,5);
  for(const frame of frames)assert.match(frame,/^[0-9a-f]{1024}$/i);
});
test('Simulation respects key zones, Caps and blink without changing the source',()=>{
  const led={rgb:[123,0,1],blink:[1,2,3],flags:10};
  const prefs={mode:8,brightness:100,zone:1,speed:127};
  assert.equal(sampleColor(led,2,0,prefs,900,true),'#111824');
  assert.equal(sampleColor(led,12,0,prefs,900,false),'#111824');
  assert.equal(sampleColor(led,12,0,prefs,900,true),'rgb(1,2,3)');
  assert.equal(sampleColor(led,12,0,prefs,0,true),'rgb(123,0,1)');
});
