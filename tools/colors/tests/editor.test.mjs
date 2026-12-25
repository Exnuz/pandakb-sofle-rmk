// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {newProject} from '../web/protocol.mjs';
import {copySelection,pasteSelection,mirrorSelection,gradientSelection,ProjectLibrary,profileBundle,validateBundle} from '../web/editor.mjs';
const board=JSON.parse(await readFile(new URL('../web/board-map.json',import.meta.url)));
test('copy/paste preserves all LED properties and mirror is snapshot-based',()=>{
 const p=newProject('rmk');p.layers[0][7]={rgb:[1,2,3],blink:[4,5,6],flags:15};p.layers[0][43].rgb=[9,8,7];
 const clipboard=copySelection(p,0,[7]);const next=pasteSelection(p,1,[8,9],clipboard);assert.deepEqual(next.layers[1][8],p.layers[0][7]);assert.deepEqual(next.layers[1][9],p.layers[0][7]);
 clipboard[0].rgb[0]=255;assert.equal(next.layers[1][8].rgb[0],1);
 const mirror=mirrorSelection(p,0,[7,43]);assert.deepEqual(mirror.layers[0][43],p.layers[0][7]);assert.deepEqual(mirror.layers[0][7],p.layers[0][43]);
 assert.throws(()=>pasteSelection(p,0,[1,2],copySelection(p,0,[1,2,3])),/same number/);
});
test('gradients use physical coordinates, full precision and preserve blink/flags',()=>{
 const p=newProject('qmk');p.layers[0][8].flags=13;p.layers[0][8].blink=[3,4,5];
 const next=gradientSelection(p,0,[8,44,7],[1,2,3],[254,253,252],board);
 assert.deepEqual(next.layers[0][8],{rgb:[1,2,3],blink:[3,4,5],flags:13});assert.deepEqual(next.layers[0][44].rgb,[254,253,252]);assert.deepEqual(p.layers[0][8].rgb,[32,32,32]);
});
test('project library separates platforms, validates before writes and preserves corrupt/quota data',()=>{
 const data=new Map(),storage={getItem:k=>data.get(k)??null,setItem:(k,v)=>data.set(k,v)},lib=new ProjectLibrary(()=>storage);
 const p=newProject('rmk');lib.save('Night',p);assert.equal(lib.list('rmk')[0].name,'Night');assert.deepEqual(lib.list('qmk'),[]);
 assert.throws(()=>lib.save('',p),/name/);const raw=data.get(lib.key('rmk'));storage.setItem=()=>{throw new Error();};assert.throws(()=>lib.save('Other',p),/full or blocked/);assert.equal(data.get(lib.key('rmk')),raw);
 data.set(lib.key('rmk'),'{bad');assert.throws(()=>lib.save('Night',p),/damaged/);assert.equal(data.get(lib.key('rmk')),'{bad');
});
test('full RGB profile validates portable boundaries independently from Vial',()=>{
 const prefs={mode:8,brightness:77,hue:123,saturation:19,speed:255,zone:2,flags:3,timeout:3};const b=profileBundle(newProject('rmk'),prefs);
 assert.deepEqual(validateBundle(JSON.parse(JSON.stringify(b)),'rmk'),b);assert.throws(()=>validateBundle(b,'qmk'),/Incompatible/);b.preferences.brightness=101;assert.throws(()=>validateBundle(b,'rmk'),/brightness/);
});
