// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import {sampleColor} from '../web/previews.mjs';
import {frames} from '../web/oled.mjs';

test('Each selectable OLED sample contains a complete 32 by 128 frame',()=>{
  assert.equal(frames.length,28);
  assert.equal(new Set(frames.slice(21)).size,7);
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

test('RC9.38 previews keep the key map intact and animate both halves',()=>{
 const led={rgb:[123,0,1],blink:[1,2,3],flags:10};
 for(let mode=10;mode<=16;mode++){
   const p={mode,brightness:100,zone:0,speed:127,hue:30,saturation:255};
   for(const base of [0,36]){
     const frame=t=>Array.from({length:36},(_,i)=>sampleColor(led,i+base,0,p,t)).join('/');
     const still=frame(0);
     assert(!still.includes('NaN'));
     assert.equal(Array.from({length:120},(_,i)=>i*33).some(t=>frame(t)!==still),mode!==10);
     assert.equal(sampleColor(led,base,0,{...p,zone:1},0),'#111824');
   }
 }
 assert.deepEqual(led,{rgb:[123,0,1],blink:[1,2,3],flags:10});
});
