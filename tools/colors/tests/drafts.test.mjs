// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import { Drafts, draftKey } from '../web/drafts.mjs';
import { newProject } from '../web/protocol.mjs';

function memory() {
  const data = new Map();
  return { data, getItem: key => data.get(key) ?? null, setItem: (key, value) => data.set(key, value) };
}

test('draft envelopes validate on both save and load and keep independent platform slots', () => {
  const storage = memory(), drafts = new Drafts(() => storage);
  assert.equal(drafts.load('qmk'), null);
  const qmk = newProject('qmk'), rmk = newProject('rmk');
  qmk.layers[0][7] = { rgb: [1, 2, 254], blink: [10, 123, 245], flags: 15 };
  drafts.save(qmk); drafts.save(rmk);
  qmk.layers[0][7].rgb[0] = 99;
  const saved = drafts.load('qmk');
  assert.deepEqual(saved.project.layers[0][7], { rgb: [1, 2, 254], blink: [10, 123, 245], flags: 15 });
  assert.deepEqual(drafts.load('rmk').project, rmk);
  assert.equal(JSON.parse(storage.getItem(draftKey('qmk'))).version, 1);
  assert.ok(Number.isFinite(Date.parse(saved.savedAt)));
});

test('corrupt, future-version, foreign-platform and invalid LED drafts are rejected without writes', () => {
  const storage = memory(), drafts = new Drafts(() => storage); drafts.save(newProject('qmk'));
  const valid = JSON.parse(storage.getItem(draftKey('qmk')));
  for (const mutate of [value => { value.version = 2; }, value => { value.savedAt = 'invalid'; },
    value => { value.project.platform = 'rmk'; }, value => { value.project.layers[0][0].flags = 16; }, value => { value.project.layers.pop(); }]) {
    const value = structuredClone(valid); mutate(value);
    const text = JSON.stringify(value); storage.setItem(draftKey('qmk'), text);
    assert.throws(() => drafts.load('qmk'), /damaged|unsupported/);
    assert.equal(storage.getItem(draftKey('qmk')), text);
  }
  storage.setItem(draftKey('qmk'), '{broken');
  assert.throws(() => drafts.load('qmk'), /damaged/);
  assert.equal(storage.getItem(draftKey('qmk')), '{broken');
});

test('storage access and quota failures are explicit and preserve caller data', () => {
  const project = newProject('qmk'), before = structuredClone(project);
  const blocked = new Drafts(() => { throw new Error('SecurityError'); });
  assert.throws(() => blocked.load('qmk'), /unavailable/);
  assert.throws(() => blocked.save(project), /unavailable/);
  const quota = new Drafts(() => ({ getItem() {return null;}, setItem() { throw new Error('QuotaExceededError'); } }));
  assert.throws(() => quota.save(project), /full or blocked/);
  assert.deepEqual(project, before);
  const storage = memory(), drafts = new Drafts(() => storage);
  const invalid = structuredClone(project); invalid.layers[0][0].rgb[1] = -1;
  assert.throws(() => drafts.save(invalid), /triplet/);
  assert.equal(storage.data.size, 0);
});


test('draft ownership detects another tab and explicit replacement is compare-and-swap', () => {
  const storage=memory(), first=new Drafts(()=>storage), second=new Drafts(()=>storage);
  const a=newProject('qmk'); first.save(a);
  const b=structuredClone(a); b.layers[0][0].rgb=[1,2,3]; second.adopt(a); second.save(b);
  let conflict; try {first.save(a);} catch(error) {conflict=error;}
  assert.match(conflict.message,/another tab/);
  const c=structuredClone(a); c.layers[0][1].rgb=[4,5,6]; second.save(c);
  assert.throws(()=>first.save(a,{replaceToken:conflict.token}),/another tab/);
  assert.deepEqual(second.load('qmk').project,c);
});
