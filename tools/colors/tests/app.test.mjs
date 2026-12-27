// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { Colors, newProject } from '../web/protocol.mjs';
import {deviceBundle,validateDeviceBundle} from '../web/extended.mjs';
import {profileBundle} from '../web/editor.mjs';
import { draftKey } from '../web/drafts.mjs';

let instance = 0;
function deferred() {
  let resolve;
  const promise = new Promise(done => { resolve = done; });
  return { promise, resolve };
}

class MemoryStorage {
  constructor() { this.data = new Map(); }
  getItem(key) { if (this.failGet) throw new Error('Storage blocked'); return this.data.get(key) ?? null; }
  setItem(key, value) { if (this.failSet) throw new Error('QuotaExceededError'); this.data.set(key, value); }
}
async function createApp(t, initial = newProject('qmk'), applying, options = {}) {
  const html = await readFile(new URL('../web/index.html', import.meta.url), 'utf8');
  const board = JSON.parse(await readFile(new URL('../web/board-map.json', import.meta.url), 'utf8'));
  class Element {
    constructor() { this.children = []; this.attributes = {}; this.style = {}; this.value = ''; this.checked = false; this.indeterminate = false; }
    set id(value){this._id=value;elements.set(value,this);}
    get id(){return this._id;}
    append(...children) { this.children.push(...children); }
    replaceChildren(...children) { this.children = children; }
    setAttribute(key, value) { this.attributes[key] = value; }
    getAttribute(key) { return this.attributes[key]; }
    add(option) { this.children.push(option); if (this.children.length === 1) this.value = option.value; }
    click() { this.clicked = true; }
    focus() { globalThis.document.activeElement = this; }
  }
  const elements = new Map(Array.from(html.matchAll(/\bid="([^"]+)"/g), m => [m[1], new Element()]));
  elements.get('color').value = '#123456'; elements.get('blink').value = '#000000'; elements.get('platform').value = 'qmk';
  const downloads = [],blobs=[];
  const originalCreateURL=URL.createObjectURL;URL.createObjectURL=blob=>{blobs.push(blob);return originalCreateURL(blob);};t.after(()=>URL.createObjectURL=originalCreateURL);
  globalThis.document = { getElementById: id => elements.get(id), createElement: tag => { const element = new Element(); if (tag === 'a') downloads.push(element); return element; } };
  globalThis.Option = class { constructor(text, value) { this.value = value; } };
  globalThis.fetch = async () => ({ ok: true, json: async () => board });
  const calls = { applied: [], previewed: [], saved: [], closed: 0, identifying: 0, opening: 0 };
  const device = {vendorId:options.detectPlatform==='rmk'?0x4c4b:0xfc32,productId:options.detectPlatform==='rmk'?0x5351:0x0287, open: async () => { calls.opening++; await options.opening?.promise; }, close: async () => { calls.closed++; } };
  const listeners = new Map();
  const storage = options.storage ?? new MemoryStorage(), dialogs = { answer: true, messages: [] };
  Object.defineProperty(globalThis, 'localStorage', { value: storage, configurable: true });
  globalThis.confirm = message => { dialogs.messages.push(message); return dialogs.answer; };
  globalThis.addEventListener = (name, callback) => listeners.set(name, callback);
  Object.defineProperty(globalThis, 'navigator', { value: { hid: {
    requestDevice: async () => [device],
    addEventListener: (name, callback) => listeners.set(name, callback),
  } }, configurable: true });
  const previous = Object.fromEntries(['identify', 'apply', 'preview', 'save', 'getDiagnostics', 'previewPreferences', 'refreshStatus', 'previewExtensions', 'saveAll'].map(name => [name, Colors.prototype[name]]));
  Colors.prototype.identify = async function() { calls.identifying++; await options.identifying?.promise; if(options.extended){this.capability={extended:1,...(options.advanced?{advanced:1}:{})};this.statusSnapshot={versions:{left:0x0909,right:0x0908,receiver:0},rightSync:2,profile:0,activeLayer:0,preferences:{mode:8,brightness:20,hue:0,saturation:255,speed:128,zone:0,flags:0,timeout:0}};}if(options.advanced){this.slotsSnapshot={slots:Array.from({length:5},()=>[8,20,0,255,128]),active:0};this.systemSnapshot=[0,0,0,128,1,0,0,0,0,1,1,1,0,0,0,0,1,1,0,255,0,1,2,3,4,5,6,7];}this.snapshot=structuredClone(initial);return structuredClone(initial); };
  Colors.prototype.previewPreferences=async function(prefs){calls.preferences=structuredClone(prefs);this.statusSnapshot.preferences=structuredClone(prefs);return structuredClone(this.statusSnapshot);};
  Colors.prototype.refreshStatus=async function(){return structuredClone(this.statusSnapshot);};
  Colors.prototype.previewExtensions=async function(slots,system,prefs){calls.extensions={slots:structuredClone(slots),system:[...system]};this.slotsSnapshot=structuredClone(slots);this.systemSnapshot=[...system];this.statusSnapshot.preferences=structuredClone(prefs);return{...calls.extensions,status:structuredClone(this.statusSnapshot)};};
  Colors.prototype.saveAll=async function(...args){calls.all=args.map(v=>structuredClone(v));};
  Colors.prototype.apply = async value => { calls.applied.push(structuredClone(value)); await applying?.promise; };
  Colors.prototype.preview = async value => { calls.previewed.push(structuredClone(value)); await applying?.promise; };
  Colors.prototype.save = async value => { calls.saved.push(structuredClone(value)); };
  Colors.prototype.getDiagnostics = () => ({ platform: 'qmk', verified: true, canSave: true,
    firmwareStatus:{splitLink:{ble:true,trrs:true,wireFirstPresses:123}},
    usbEndpointRole: 'receiver', colorTargetRole: 'left-central', capability: { version: 1, layers: 8, ledsPerLayer: 72 },
    lastOperation: { name: 'preview', status: 'success', verification: 'changed-blocks', elapsedMs: 42, changedBlocks: 1 },
    transport: { requests: 4, successes: 4, ignoredReplies: 1, timeouts: 0, rejections: 0, sendErrors: 0, rttMedianMs: 2, rttP95Ms: 4 } });
  t.after(() => Object.assign(Colors.prototype, previous));
  await import(`../web/app.mjs?test=${instance++}`);
  return { elements, board, calls, device, listeners, storage, dialogs, downloads, blobs };
}

test('real app entry renders board mapping and edits offline without HID', async t => {
  const { elements, board } = await createApp(t);
  assert.equal(board.leds.length, 72);
  assert.equal(board.id, 'pandakb-sofle-rgb-72-v1');
  assert.equal(new Set(board.leds.filter(p => p.matrix).map(p => p.matrix.join(','))).size, 58);
  let [keys, underglow] = elements.get('leds').children;
  assert.equal(keys.children.length, 58); assert.equal(underglow.children.length, 14);
  const first = keys.children[0]; assert.match(first.getAttribute('aria-label'), /Key row/);
  first.focus(); first.onclick(); assert.equal(elements.get('selection').textContent, '1 selected');
  assert.notEqual(document.activeElement, first); assert.equal(document.activeElement.getAttribute('data-led'), first.getAttribute('data-led'));
  assert.equal(document.activeElement.getAttribute('aria-pressed'), 'true');
  elements.get('color').value = '#123456';
  elements.get('paint').onclick();
  [keys] = elements.get('leds').children;
  assert.equal(keys.children[0].style.backgroundColor, 'rgb(18,52,86)');
  assert.equal(elements.get('apply').disabled, true);
  elements.get('undo').onclick();
  [keys] = elements.get('leds').children;
  assert.equal(keys.children[0].style.backgroundColor, 'rgb(32,32,32)');
  elements.get('platform').value = 'rmk'; elements.get('platform').onchange();
  assert.equal(elements.get('undo').disabled, true);
  assert.equal(elements.get('selection').textContent, '0 selected');
});

test('primary, blink and flags edits preserve other LED properties and invalidate Save', async t => {
  const initial = newProject('qmk');
  // LED 7 is the first key LED in the bundled board map.
  initial.layers[0][7] = { rgb: [1, 2, 3], blink: [12, 34, 56], flags: 10 };
  const { elements, calls } = await createApp(t, initial);
  await elements.get('connect').onclick();
  elements.get('leds').children[0].children[0].onclick();
  assert.equal(elements.get('color').value, '#010203'); assert.equal(elements.get('blink').value, '#0c2238');
  assert.equal(elements.get('flag-caps').checked, true); assert.equal(elements.get('flag-blink').checked, true);
  elements.get('color').value = '#123456';
  elements.get('paint').onclick();
  await elements.get('apply').onclick();
  assert.deepEqual(calls.applied[0].layers[0][7], { rgb: [18, 52, 86], blink: [12, 34, 56], flags: 10 });
  assert.equal(elements.get('save').disabled, false);
  await elements.get('save').onclick();
  assert.deepEqual(calls.saved[0], calls.applied[0]);
  elements.get('blink').value = '#abcdef'; elements.get('paint-blink').onclick();
  assert.equal(elements.get('save').disabled, true);
  await elements.get('apply').onclick();
  assert.deepEqual(calls.applied[1].layers[0][7], { rgb: [18, 52, 86], blink: [171, 205, 239], flags: 10 });
  elements.get('flag-caps').checked = false; elements.get('paint-flags').onclick();
  assert.equal(elements.get('save').disabled, true);
  await elements.get('apply').onclick();
  assert.deepEqual(calls.applied[2].layers[0][7], { rgb: [18, 52, 86], blink: [171, 205, 239], flags: 8 });
});

test('deferred import blocks concurrent Apply and Save until imported revision is verified', async t => {
  const { elements, calls } = await createApp(t);
  await elements.get('connect').onclick(); await elements.get('apply').onclick();
  assert.equal(elements.get('save').disabled, false);
  const reading = deferred();
  const imported = newProject('qmk'); imported.layers[0][0].rgb = [9, 8, 7];
  elements.get('file').files = [{ text: () => reading.promise }];
  const importing = elements.get('file').onchange();
  assert.equal(elements.get('apply').disabled, true);
  assert.equal(elements.get('save').disabled, true);
  assert.equal(elements.get('file').disabled, true);
  await elements.get('apply').onclick(); // The handler guard also rejects reentrant calls.
  assert.equal(calls.applied.length, 1);
  reading.resolve(JSON.stringify(imported)); await importing;
  assert.equal(elements.get('save').disabled, true);
  await elements.get('apply').onclick();
  assert.deepEqual(calls.applied[1], imported);
  assert.equal(elements.get('save').disabled, false);
  await elements.get('save').onclick();
  assert.deepEqual(calls.saved[0], imported);
});

test('an import event during Apply is ignored and disconnect cannot mark it verified', async t => {
  const applying = deferred();
  const { elements, calls, device, listeners } = await createApp(t, newProject('qmk'), applying);
  await elements.get('connect').onclick();
  const running = elements.get('apply').onclick();
  let reads = 0;
  elements.get('file').files = [{ text: async () => { reads++; return JSON.stringify(newProject('qmk')); } }];
  await elements.get('file').onchange();
  assert.equal(reads, 0);
  assert.equal(calls.applied.length, 1);
  listeners.get('disconnect')({ device });
  applying.resolve(); await running;
  assert.equal(elements.get('save').disabled, true);
  assert.match(elements.get('status').textContent, /connection changed/);
});

test('disconnect during pending device.open or identify cannot install a stale connection or backup', async t => {
  for (const stage of ['opening', 'identifying']) {
    const waiting = deferred();
    const { elements, calls, device, listeners } = await createApp(t, newProject('qmk'), undefined, { [stage]: waiting });
    const connecting = elements.get('connect').onclick();
    await new Promise(resolve => setImmediate(resolve)); assert.equal(calls[stage], 1);
    listeners.get('disconnect')({ device }); waiting.resolve(); await connecting;
    assert.match(elements.get('status').textContent, /disconnected while connecting/);
    assert.equal(elements.get('connect').disabled, false); assert.equal(elements.get('apply').disabled, true);
    assert.equal(elements.get('preview').disabled, true); assert.equal(elements.get('save').disabled, true);
    assert.equal(elements.get('backup').disabled, true); assert.equal(calls.closed, 1);
    assert.equal(calls.identifying, stage === 'opening' ? 0 : 1);
    // The failed attempt is cleared. A fresh explicit Connect remains usable.
    await elements.get('connect').onclick(); assert.equal(elements.get('apply').disabled, false);
  }
});

test('invalid local import preserves connection and previously verified revision', async t => {
  const { elements, calls } = await createApp(t);
  await elements.get('connect').onclick(); await elements.get('apply').onclick();
  elements.get('file').files = [{ text: async () => '{invalid' }];
  await elements.get('file').onchange();
  assert.equal(calls.closed, 0);
  assert.equal(elements.get('save').disabled, false);
  await elements.get('save').onclick();
  assert.deepEqual(calls.saved[0], calls.applied[0]);
});

test('local drafts survive reload, require explicit restore and stay separate by platform', async t => {
  const first = await createApp(t);
  first.elements.get('leds').children[0].children[0].onclick();
  first.elements.get('color').value = '#0102fe'; first.elements.get('paint').onclick();
  const storedQmk = first.storage.getItem(draftKey('qmk'));
  assert.equal(JSON.parse(storedQmk).version, 1);
  const reloaded = await createApp(t, newProject('qmk'), undefined, { storage: first.storage });
  const { elements, calls, storage } = reloaded;
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(32,32,32)');
  assert.equal(elements.get('restore-draft').disabled, false);
  await elements.get('restore-draft').onclick();
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(1,2,254)');
  const restoredQmk = storage.getItem(draftKey('qmk'));
  elements.get('platform').value = 'rmk'; elements.get('platform').onchange();
  assert.equal(elements.get('restore-draft').disabled, true);
  elements.get('leds').children[0].children[0].onclick();
  elements.get('color').value = '#abcdef'; elements.get('paint').onclick();
  assert.equal(storage.getItem(draftKey('qmk')), restoredQmk);
  assert.equal(JSON.parse(storage.getItem(draftKey('rmk'))).project.platform, 'rmk');
  elements.get('platform').value = 'qmk'; elements.get('platform').onchange();
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(32,32,32)');
  await elements.get('restore-draft').onclick();
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(1,2,254)');
  assert.equal(calls.applied.length + calls.previewed.length + calls.saved.length, 0);
});

test('quota and blocked storage preserve the working project and last stored draft', async t => {
  const { elements, storage } = await createApp(t);
  elements.get('leds').children[0].children[0].onclick();
  elements.get('color').value = '#112233'; elements.get('paint').onclick();
  const stored = storage.getItem(draftKey('qmk')); storage.failSet = true;
  elements.get('color').value = '#445566'; elements.get('paint').onclick();
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(68,85,102)');
  assert.equal(storage.getItem(draftKey('qmk')), stored);
  assert.match(elements.get('draft-status').textContent, /full or blocked/);
  storage.failGet = true;
  await elements.get('restore-draft').onclick();
  assert.match(elements.get('status').textContent, /unavailable/);
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(68,85,102)');
});

test('damaged and future-version drafts never replace the working project', async t => {
  for (const text of ['{broken', JSON.stringify({ format: 'pandakb-colors-draft', version: 99, savedAt: new Date().toISOString(), project: newProject('qmk') })]) {
    const storage = new MemoryStorage(); storage.setItem(draftKey('qmk'), text);
    const { elements, calls } = await createApp(t, newProject('qmk'), undefined, { storage });
    assert.equal(elements.get('restore-draft').disabled, true);
    assert.match(elements.get('draft-status').textContent, /damaged|unsupported/);
    assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(32,32,32)');
    await elements.get('connect').onclick(); await elements.get('apply').onclick();
    assert.deepEqual(calls.applied[0], newProject('qmk'));
  }
});

test('cancelled profile switches preserve edits and autosave does not suppress the export warning', async t => {
  const { elements, dialogs, listeners, storage } = await createApp(t);
  elements.get('layer').value = '3'; elements.get('layer').onchange();
  elements.get('leds').children[0].children[0].onclick();
  elements.get('color').value = '#010203'; elements.get('paint').onclick();
  const stored = storage.getItem(draftKey('qmk'));
  dialogs.answer = false; elements.get('platform').value = 'rmk'; elements.get('platform').onchange();
  assert.equal(elements.get('platform').value, 'qmk'); assert.equal(elements.get('selection').textContent, '1 selected');
  assert.equal(elements.get('layer').value, '3');
  assert.equal(elements.get('undo').disabled, false); assert.equal(storage.getItem(draftKey('qmk')), stored);
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(1,2,3)');
  let prevented = false;
  const event = { preventDefault() { prevented = true; } }; listeners.get('beforeunload')(event);
  assert.equal(prevented, true); assert.equal(event.returnValue, '');
  elements.get('export').onclick();
  assert.equal(elements.get('confirm-export').disabled, false);
  prevented = false; listeners.get('beforeunload')({ preventDefault() { prevented = true; } });
  assert.equal(prevented, true, 'Starting a download is not proof of a saved backup');
  elements.get('confirm-export').onclick();
  prevented = false; listeners.get('beforeunload')({ preventDefault() { prevented = true; } });
  assert.equal(prevented, false);
  const prompts = dialogs.messages.length;
  elements.get('platform').value = 'rmk'; elements.get('platform').onchange();
  assert.equal(elements.get('platform').value, 'rmk'); assert.equal(dialogs.messages.length, prompts);
});

test('download cancellation or blocked storage cannot silently clear the dirty guard, and stale confirmation is ignored', async t => {
  const { elements, storage, listeners } = await createApp(t);
  storage.failSet = true;
  elements.get('leds').children[0].children[0].onclick(); elements.get('color').value = '#112233'; elements.get('paint').onclick();
  assert.match(elements.get('draft-status').textContent, /full or blocked/);
  const warned = () => { let prevented = false; listeners.get('beforeunload')({ preventDefault() { prevented = true; } }); return prevented; };
  elements.get('export').onclick(); // The fake browser does not persist the download, just as cancellation would not.
  assert.equal(warned(), true); assert.equal(elements.get('confirm-export').disabled, false);
  elements.get('color').value = '#445566'; elements.get('paint').onclick();
  assert.equal(elements.get('confirm-export').disabled, true); elements.get('confirm-export').onclick();
  assert.equal(warned(), true, 'An acknowledgement for the previous project must not protect the new one');
  const createElement = document.createElement;
  document.createElement = tag => { const element = createElement(tag); if (tag === 'a') element.click = () => { throw new Error('Download blocked'); }; return element; };
  elements.get('export').onclick();
  assert.match(elements.get('status').textContent, /Could not start/); assert.equal(elements.get('confirm-export').disabled, true); assert.equal(warned(), true);
  document.createElement = createElement;
  elements.get('export').onclick(); elements.get('confirm-export').onclick();
  assert.equal(warned(), false); assert.equal(elements.get('confirm-export').disabled, true);
});

test('all sixteen flag combinations are editable without altering full-precision colors', async t => {
  const initial = newProject('qmk'); initial.layers[0][7] = { rgb: [1, 2, 254], blink: [10, 123, 245], flags: 15 };
  const { elements, storage } = await createApp(t, initial);
  await elements.get('connect').onclick(); elements.get('leds').children[0].children[0].onclick();
  for (let flags = 0; flags < 16; flags++) {
    ['flag-num', 'flag-caps', 'flag-scroll', 'flag-blink'].forEach((id, bit) => { elements.get(id).checked = !!(flags & (1 << bit)); elements.get(id).onchange(); });
    elements.get('paint-flags').onclick();
    assert.deepEqual(JSON.parse(storage.getItem(draftKey('qmk'))).project.layers[0][7], { rgb: [1, 2, 254], blink: [10, 123, 245], flags });
  }
});

test('mixed selection shows fields and preserves mixed flag bits until explicitly changed', async t => {
  const initial = newProject('qmk');
  initial.layers[0][7] = { rgb: [1, 2, 3], blink: [10, 11, 12], flags: 1 };
  initial.layers[0][8] = { rgb: [4, 5, 6], blink: [10, 11, 12], flags: 2 };
  const { elements, calls } = await createApp(t, initial);
  await elements.get('connect').onclick();
  elements.get('leds').children[0].children[0].onclick(); elements.get('leds').children[0].children[1].onclick();
  assert.match(elements.get('primary-state').textContent, /Mixed/); assert.equal(elements.get('blink').value, '#0a0b0c');
  assert.equal(elements.get('flag-num').indeterminate, true); assert.equal(elements.get('flag-caps').indeterminate, true);
  elements.get('flag-blink').checked = true; elements.get('flag-blink').onchange(); elements.get('paint-flags').onclick();
  elements.get('color').value = '#abcdef'; elements.get('paint').onclick();
  await elements.get('apply').onclick();
  assert.deepEqual(calls.applied[0].layers[0][7], { rgb: [171, 205, 239], blink: [10, 11, 12], flags: 9 });
  assert.deepEqual(calls.applied[0].layers[0][8], { rgb: [171, 205, 239], blink: [10, 11, 12], flags: 10 });
});

test('copy layer uses the explicit destination, preserves other layers and supports Undo', async t => {
  const initial = newProject('qmk'); initial.layers[0][7] = { rgb: [1, 2, 254], blink: [9, 8, 7], flags: 15 };
  const { elements, calls } = await createApp(t, initial);
  await elements.get('connect').onclick(); elements.get('copy-target').value = '2'; elements.get('copy-layer').onclick();
  await elements.get('apply').onclick();
  assert.deepEqual(calls.applied[0].layers[2], initial.layers[0]);
  assert.deepEqual(calls.applied[0].layers[1], initial.layers[1]);
  elements.get('undo').onclick(); await elements.get('apply').onclick();
  assert.deepEqual(calls.applied[1], initial);
  elements.get('copy-target').value = '0'; elements.get('copy-layer').onclick();
  assert.match(elements.get('status').textContent, /different destination/);
  assert.equal(elements.get('undo').disabled, true);
});

test('Fast preview enables Save only for its revision and shows operation diagnostics', async t => {
  const { elements, calls, listeners, downloads } = await createApp(t);
  await elements.get('connect').onclick();
  elements.get('leds').children[0].children[0].onclick(); elements.get('color').value = '#112233'; elements.get('paint').onclick();
  await elements.get('preview').onclick();
  assert.equal(calls.previewed.length, 1); assert.equal(calls.applied.length, 0);
  assert.equal(elements.get('save').disabled, false); assert.match(elements.get('diagnostics').textContent, /changed-blocks/);
  assert.match(elements.get('diagnostics').textContent, /42 ms/); assert.match(elements.get('diagnostics').textContent, /median 2.0 ms/);
  assert.match(elements.get('diagnostics').textContent, /Split BLE ON .*TRRS ON .*RIGHT.*123/);
  assert.match(elements.get('diagnostics').textContent, /USB endpoint: receiver · color target: left-central/);
  assert.match(elements.get('diagnostics').textContent, /capability version 1/);
  elements.get('export-report').onclick(); assert.match(downloads.at(-1).download, /operation-report.json$/);
  let prevented = false; listeners.get('beforeunload')({ preventDefault() { prevented = true; } });
  assert.equal(prevented, true, 'Preview does not make an edited project durable');
  await elements.get('save').onclick(); assert.deepEqual(calls.saved[0], calls.previewed[0]);
  prevented = false; listeners.get('beforeunload')({ preventDefault() { prevented = true; } });
  assert.equal(prevented, false, 'Successful Save protects the exact revision');
  elements.get('color').value = '#010203'; elements.get('paint').onclick();
  assert.equal(elements.get('save').disabled, true);
});

test('diagnostic reports remain available offline and unknown RTT is never shown as zero latency', async t => {
  const { elements } = await createApp(t);
  Colors.prototype.getDiagnostics = () => ({ platform: 'rmk', verified: true, transport: { requests: 0, successes: 0,
    ignoredReplies: 0, timeouts: 0, rejections: 0, sendErrors: 0, rttMedianMs: null, rttP95Ms: null } });
  await elements.get('connect').onclick(); assert.match(elements.get('diagnostics').textContent, /median no samples/);
  await elements.get('disconnect').onclick(); assert.match(elements.get('diagnostics').textContent, /Last disconnected session/);
  assert.equal(elements.get('export-report').disabled, false);
});

test('a disconnected Preview report advances from running to failed when its operation later rejects', async t => {
  const { elements, listeners, device } = await createApp(t);
  const waiting = deferred(); let status = 'idle';
  Colors.prototype.preview = async () => { status = 'running'; await waiting.promise; status = 'failed'; throw new Error('HID timeout'); };
  Colors.prototype.getDiagnostics = () => ({ platform: 'qmk', verified: status !== 'failed',
    lastOperation: { name: 'preview', status, verification: 'changed-blocks', elapsedMs: status === 'failed' ? 2500 : 0, changedBlocks: 1 } });
  await elements.get('connect').onclick(); const previewing = elements.get('preview').onclick();
  listeners.get('disconnect')({ device }); assert.match(elements.get('diagnostics').textContent, /preview · running/);
  waiting.resolve(); await previewing;
  assert.match(elements.get('diagnostics').textContent, /Last disconnected session/);
  assert.match(elements.get('diagnostics').textContent, /preview · failed/); assert.match(elements.get('diagnostics').textContent, /2500 ms/);
  assert.equal(elements.get('export-report').disabled, false); assert.equal(elements.get('save').disabled, true);
});

test('cancelled explicit draft restore preserves project, history, layer and verified revision', async t => {
  const { elements, storage, dialogs, calls } = await createApp(t);
  await elements.get('connect').onclick();
  elements.get('layer').value = '2'; elements.get('layer').onchange();
  elements.get('leds').children[0].children[0].onclick(); elements.get('color').value = '#112233'; elements.get('paint').onclick();
  await elements.get('apply').onclick();
  const replacement = JSON.parse(storage.getItem(draftKey('qmk'))); replacement.project.layers[2][7].rgb = [255, 0, 0];
  storage.setItem(draftKey('qmk'), JSON.stringify(replacement)); dialogs.answer = false;
  await elements.get('restore-draft').onclick();
  assert.equal(elements.get('layer').value, '2'); assert.equal(elements.get('selection').textContent, '1 selected');
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(17,34,51)');
  assert.equal(elements.get('undo').disabled, false); assert.equal(elements.get('save').disabled, false);
  await elements.get('save').onclick(); assert.deepEqual(calls.saved[0], calls.applied[0]);
  assert.deepEqual(JSON.parse(storage.getItem(draftKey('qmk'))), replacement);
});

test('modern import validates before its dirty guard and cancellation preserves the verified working project', async t => {
  const { elements, dialogs, storage, calls } = await createApp(t);
  await elements.get('connect').onclick();
  elements.get('layer').value = '3'; elements.get('layer').onchange();
  elements.get('leds').children[0].children[0].onclick(); elements.get('color').value = '#112233'; elements.get('paint').onclick();
  await elements.get('apply').onclick(); const beforeDraft = storage.getItem(draftKey('qmk'));
  const imported = newProject('qmk'); imported.layers[3][7].rgb = [255, 0, 0];
  elements.get('file').files = [{ text: async () => JSON.stringify(imported) }]; dialogs.answer = false;
  await elements.get('file').onchange();
  assert.match(dialogs.messages.at(-1), /Replace the current project/);
  assert.equal(elements.get('layer').value, '3'); assert.equal(elements.get('selection').textContent, '1 selected');
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(17,34,51)');
  assert.equal(storage.getItem(draftKey('qmk')), beforeDraft); assert.equal(elements.get('save').disabled, false);
  const prompts = dialogs.messages.length; imported.layers.pop(); await elements.get('file').onchange();
  assert.equal(dialogs.messages.length, prompts); assert.equal(calls.closed, 0); assert.equal(elements.get('save').disabled, false);
  await elements.get('save').onclick(); assert.deepEqual(calls.saved[0], calls.applied[0]);
});

test('legacy import validates before confirmation, cancellation is inert and conversion is local', async t => {
  const { elements, calls, dialogs, storage } = await createApp(t);
  await elements.get('connect').onclick(); await elements.get('apply').onclick();
  const legacy = { format: 'webgui-key-colors-v1', ledCount: 72, layerCount: 8,
    colors: Array.from({ length: 8 }, () => Array(72).fill('#0102fe')),
    lockFlags: Array.from({ length: 8 }, () => Array(72).fill(15)) };
  elements.get('file').files = [{ text: async () => JSON.stringify(legacy) }];
  dialogs.answer = false; await elements.get('file').onchange();
  assert.match(dialogs.messages[0], /72-LED ordering/); assert.match(dialogs.messages[0], /no blinkColors/);
  assert.equal(elements.get('save').disabled, false); assert.equal(storage.getItem(draftKey('qmk')), null);
  assert.equal(calls.applied.length, 1);
  legacy.colors[0].pop(); const prompts = dialogs.messages.length;
  await elements.get('file').onchange(); assert.equal(dialogs.messages.length, prompts);
  assert.equal(elements.get('save').disabled, false); assert.match(elements.get('status').textContent, /exactly 8 layers/);
  legacy.colors[0].push('#0102fe'); dialogs.answer = true; await elements.get('file').onchange();
  assert.equal(elements.get('save').disabled, true); assert.equal(calls.applied.length, 1);
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor, 'rgb(1,2,254)');
  assert.deepEqual(JSON.parse(storage.getItem(draftKey('qmk'))).project.layers[0][7], { rgb: [1, 2, 254], blink: [0, 0, 0], flags: 15 });
});


test('unrestored drafts survive real edits and no-op edits without repeated prompts', async t => {
  const storage = new MemoryStorage();
  const saved = newProject('qmk'); saved.layers[0][7].rgb = [201,202,203];
  const raw = JSON.stringify({format:'pandakb-colors-draft', version:1, savedAt:new Date().toISOString(), project:saved});
  storage.setItem(draftKey('qmk'), raw);
  const {elements,dialogs,listeners} = await createApp(t, newProject('qmk'), undefined, {storage});
  elements.get('leds').children[0].children[0].onclick();
  elements.get('color').value='#202020'; elements.get('paint').onclick();
  assert.equal(storage.getItem(draftKey('qmk')),raw); assert.equal(dialogs.messages.length,0);
  dialogs.answer=false; elements.get('color').value='#112233'; elements.get('paint').onclick();
  assert.equal(storage.getItem(draftKey('qmk')),raw); assert.equal(dialogs.messages.length,1);
  elements.get('color').value='#445566'; elements.get('paint').onclick();
  assert.equal(storage.getItem(draftKey('qmk')),raw); assert.equal(dialogs.messages.length,1);
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor,'rgb(68,85,102)');
  let warned=false; listeners.get('beforeunload')({preventDefault(){warned=true;}}); assert.equal(warned,true);
  dialogs.answer=true; await elements.get('restore-draft').onclick();
  assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor,'rgb(201,202,203)');
  elements.get('leds').children[0].children[0].onclick();
  elements.get('color').value='#010203'; elements.get('paint').onclick();
  assert.deepEqual(JSON.parse(storage.getItem(draftKey('qmk'))).project.layers[0][7].rgb,[1,2,3]);
});

test('unreadable draft replacement requires consent and no-op paint preserves verified Save', async t => {
  const storage=new MemoryStorage(); storage.setItem(draftKey('qmk'),'{unreadable');
  const {elements,dialogs}=await createApp(t,newProject('qmk'),undefined,{storage});
  await elements.get('connect').onclick(); await elements.get('apply').onclick();
  elements.get('leds').children[0].children[0].onclick();
  elements.get('color').value='#202020'; elements.get('paint').onclick();
  assert.equal(elements.get('save').disabled,false); assert.equal(storage.getItem(draftKey('qmk')),'{unreadable');
  assert.equal(dialogs.messages.length,0);
  elements.get('color').value='#010203'; elements.get('paint').onclick();
  assert.equal(dialogs.messages.length,1); assert.match(dialogs.messages[0],/unreadable or newer-version/);
  assert.deepEqual(JSON.parse(storage.getItem(draftKey('qmk'))).project.layers[0][7].rgb,[1,2,3]);
});


test('named projects, Undo/Redo shortcuts and underglow selections use real handlers offline',async t=>{
 const {elements,listeners,calls}=await createApp(t);
 elements.get('select-under').onclick();assert.equal(elements.get('selection').textContent,'14 selected');
 elements.get('color').value='#010203';elements.get('paint').onclick();
 elements.get('project-name').value='Night';elements.get('project-save').onclick();assert.equal(elements.get('project-list').value,'Night');
 elements.get('color').value='#aabbcc';elements.get('paint').onclick();
 let prevented=0;listeners.get('keydown')({key:'z',ctrlKey:true,target:{tagName:'INPUT'},preventDefault(){prevented++;}});assert.equal(prevented,0);
 listeners.get('keydown')({key:'z',ctrlKey:true,target:{tagName:'BUTTON'},preventDefault(){prevented++;}});assert.equal(prevented,1);
 assert.equal(elements.get('leds').children[1].children[0].style.backgroundColor,'rgb(1,2,3)');
 listeners.get('keydown')({key:'y',ctrlKey:true,preventDefault(){}});assert.equal(elements.get('leds').children[1].children[0].style.backgroundColor,'rgb(170,187,204)');
 elements.get('project-open').onclick();assert.equal(elements.get('leds').children[1].children[0].style.backgroundColor,'rgb(1,2,3)');assert.equal(elements.get('undo').disabled,false);
 assert.equal(calls.applied.length,0);assert.equal(calls.saved.length,0);
 elements.get('select-left').onclick();assert.equal(elements.get('selection').textContent,'36 selected');elements.get('select-keys').onclick();assert.equal(elements.get('selection').textContent,'58 selected');
});
test('selection clipboard, mirror, gradient and recent colors preserve undoable local state',async t=>{
 const {elements,storage}=await createApp(t);
 elements.get('leds').children[0].children[0].onclick();elements.get('color').value='#0102fe';elements.get('paint').onclick();
 elements.get('copy-leds').onclick();elements.get('mirror-leds').onclick();
 let p=JSON.parse(storage.getItem(draftKey('qmk'))).project;assert.deepEqual(p.layers[0][43].rgb,[1,2,254]);
 elements.get('select-under').onclick();elements.get('paste-leds').onclick();p=JSON.parse(storage.getItem(draftKey('qmk'))).project;assert.deepEqual(p.layers[0][0].rgb,[1,2,254]);assert.deepEqual(p.layers[0][36].rgb,[1,2,254]);
 elements.get('color').value='#000001';elements.get('gradient-end').value='#fefdfc';elements.get('gradient-axis').value='x';elements.get('gradient').onclick();assert.ok(elements.get('recent-colors').children.length>=2);
 elements.get('undo').onclick();assert.equal(elements.get('leds').children[1].children[0].style.backgroundColor,'rgb(1,2,254)');elements.get('redo').onclick();assert.equal(elements.get('redo').disabled,true);
});
test('full RGB profile preferences import is local, guarded, undoable and survives connect until explicitly previewed',async t=>{
 const {elements,calls,listeners}=await createApp(t,newProject('rmk'),undefined,{extended:true});
 elements.get('platform').value='rmk';elements.get('platform').onchange();
 const prefs={mode:3,brightness:77,hue:19,saturation:23,speed:45,zone:2,flags:3,timeout:1};
 const bundle=profileBundle(newProject('rmk'),prefs);elements.get('file').files=[{text:async()=>JSON.stringify(bundle)}];await elements.get('file').onchange();
 assert.equal(elements.get('pref-brightness').value,'77');assert.equal(calls.applied.length,0);assert.equal(calls.preferences,undefined);
 let warned=false;listeners.get('beforeunload')({preventDefault(){warned=true;}});assert.equal(warned,true);
 await elements.get('connect').onclick();assert.equal(elements.get('pref-brightness').value,'77');await elements.get('preview').onclick();assert.equal(elements.get('save').disabled,true);
 await elements.get('preview-preferences').onclick();assert.deepEqual(calls.preferences,prefs);assert.equal(elements.get('save').disabled,false);await elements.get('save').onclick();
 warned=false;listeners.get('beforeunload')({preventDefault(){warned=true;}});assert.equal(warned,false);
 assert.match(elements.get('firmware-status').textContent,/RIGHT 9.8/);assert.match(elements.get('firmware-status').textContent,/acknowledged/);
 elements.get('pref-brightness').value='45';elements.get('pref-brightness').onchange();assert.equal(elements.get('save').disabled,true);elements.get('undo').onclick();assert.equal(elements.get('pref-brightness').value,'77');
});


test('legacy QMK can save palettes after profile import without falsely protecting unsupported preferences',async t=>{
 const {elements,calls,listeners}=await createApp(t);
 const preferences={mode:3,brightness:77,hue:19,saturation:23,speed:45,zone:2,flags:3,timeout:1};
 const value=profileBundle(newProject('qmk'),preferences);elements.get('file').files=[{text:async()=>JSON.stringify(value)}];await elements.get('file').onchange();
 await elements.get('connect').onclick();await elements.get('preview').onclick();assert.equal(elements.get('save').disabled,false);assert.equal(elements.get('preview-preferences').disabled,true);assert.equal(elements.get('pref-mode').disabled,true);
 await elements.get('save').onclick();assert.equal(calls.saved.length,1);let warned=false;listeners.get('beforeunload')({preventDefault(){warned=true;}});assert.equal(warned,true);
});


test('brightness-only offline edit reads the actual keyboard palette and Undo remains preference-only',async t=>{
 const initial=newProject('rmk');initial.layers[0][7].rgb=[99,88,77];const {elements,calls}=await createApp(t,initial,undefined,{extended:true});elements.get('platform').value='rmk';elements.get('platform').onchange();
 elements.get('pref-brightness').value='70';elements.get('pref-brightness').onchange();await elements.get('connect').onclick();assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor,'rgb(99,88,77)');
 await elements.get('preview-preferences').onclick();assert.equal(elements.get('save').disabled,false);assert.equal(calls.previewed.length,0);assert.equal(calls.applied.length,0);
 elements.get('undo').onclick();assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor,'rgb(99,88,77)');await elements.get('preview').onclick();assert.equal(elements.get('save').disabled,true);
});
test('explicit no-op import retains project intent, local validation never closes USB and backup captures preferences',async t=>{
 const initial=newProject('rmk');initial.layers[0][7].rgb=[99,88,77];const {elements,calls,blobs}=await createApp(t,initial,undefined,{extended:true});elements.get('platform').value='rmk';elements.get('platform').onchange();elements.get('file').files=[{text:async()=>JSON.stringify(newProject('rmk'))}];await elements.get('file').onchange();await elements.get('connect').onclick();
 assert.equal(elements.get('leds').children[0].children[0].style.backgroundColor,'rgb(32,32,32)');elements.get('pref-brightness').value='101';elements.get('pref-brightness').onchange();await elements.get('preview-preferences').onclick();assert.equal(calls.closed,0);assert.equal(calls.preferences,undefined);
 elements.get('backup').onclick();const saved=JSON.parse(await blobs.at(-1).text());assert.equal(saved.format,'pandakb-rgb-profile');assert.deepEqual(saved.project,initial);assert.equal(saved.preferences.brightness,20);assert.equal(elements.get('editor-main').inert,false);
});


test('USB autodetect selects supported RMK receiver without another chooser and device profile stays local until preview',async t=>{
 const {elements,calls,blobs}=await createApp(t,newProject('rmk'),undefined,{extended:true,advanced:true,detectPlatform:'rmk'});await elements.get('detect').onclick();assert.equal(elements.get('platform').value,'rmk');assert.equal(calls.opening,1);assert.equal(elements.get('preview-device').disabled,false);
 elements.get('backup').onclick();const backup=JSON.parse(await blobs.at(-1).text());assert.equal(backup.format,'pandakb-device-profile');assert.equal(backup.slots.slots.length,5);assert.equal(backup.system.length,28);
 elements.get('sys-0').value='1';elements.get('sys-0').onchange();assert.equal(calls.extensions,undefined);assert.equal(elements.get('save-all').disabled,true);
 await elements.get('preview-device').onclick();assert.equal(calls.extensions.system[0],1);assert.equal(elements.get('save-all').disabled,false);await elements.get('save-all').onclick();assert.equal(calls.all.length,4);
 assert.equal(elements.get('ram-diff').textContent.includes('0/576'),true);
});


test('RGB Save protects only RGB data; system edits retain the dirty guard until Save all',async t=>{
 const {elements,listeners}=await createApp(t,newProject('rmk'),undefined,{extended:true,advanced:true});elements.get('platform').value='rmk';elements.get('platform').onchange();await elements.get('connect').onclick();elements.get('sys-0').value='1';elements.get('sys-0').onchange();await elements.get('preview-device').onclick();await elements.get('save').onclick();
 let warned=false;listeners.get('beforeunload')({preventDefault(){warned=true;}});assert.equal(warned,true);await elements.get('save-all').onclick();warned=false;listeners.get('beforeunload')({preventDefault(){warned=true;}});assert.equal(warned,false);
});
test('mass palette RAM updates require confirmation and decimal firmware versions display correctly',async t=>{
 const {elements,calls,dialogs}=await createApp(t,newProject('rmk'),undefined,{extended:true});elements.get('platform').value='rmk';elements.get('platform').onchange();const identify=Colors.prototype.identify;Colors.prototype.identify=async function(){const p=await identify.call(this);this.statusSnapshot.versions.left=0x090b;return p;};await elements.get('connect').onclick();assert.match(elements.get('firmware-status').textContent,/LEFT 9.11/);
 const p=newProject('rmk');p.layers.forEach(layer=>layer.forEach(led=>led.rgb=[1,2,3]));elements.get('file').files=[{text:async()=>JSON.stringify(p)}];await elements.get('file').onchange();dialogs.answer=false;await elements.get('preview').onclick();assert.equal(calls.previewed.length,0);assert.match(dialogs.messages.at(-1),/576\/576/);
});

test('RC9.31 fresh link Save RGB disabled and clean reconnect adopts keyboard changes',async t=>{
 const {elements,calls}=await createApp(t,newProject('rmk'),undefined,{extended:true,advanced:true});
 const identify=Colors.prototype.identify;
 Colors.prototype.identify=async function(){
   const p=await identify.call(this);this.capability.link=2;
   if(calls.identifying>1){this.systemSnapshot[0]=2;this.statusSnapshot.preferences.brightness=33;}
   return p;
 };
 elements.get('platform').value='rmk';elements.get('platform').onchange();
 await elements.get('connect').onclick();assert.equal(elements.get('save').disabled,true);
 await elements.get('save').onclick();assert.equal(calls.closed,0);
 await elements.get('disconnect').onclick();await elements.get('connect').onclick();
 assert.equal(elements.get('sys-0').value,'2');
 assert.equal(elements.get('pref-brightness').value,'33');
});
test('RC9.31 heat map contains 58 LED positions and two encoder switches',async()=>{
 const {activityMap}=await import('../web/link.mjs');
 const board=JSON.parse(await readFile(new URL('../web/board-map.json',import.meta.url),'utf8'));
 const heat=Array(60).fill(0);heat[29]=3;heat[59]=1;
 const map=activityMap(board,heat);
 assert.equal(new Set(map.keys.map(k=>k.matrix.join())).size,60);
 assert.deepEqual(map.keys.filter(k=>k.encoder).map(k=>k.percent),[75,25]);
 assert.deepEqual([map.left,map.right],[3,1]);
});
test('RC9.31 named link drafts reject stale writes and clears across tabs',async()=>{
 const {LinkDraft}=await import('../web/link.mjs');
 const store=new MemoryStorage();store.removeItem=k=>store.data.delete(k);
 const a=new LinkDraft('A',store),b=new LinkDraft('A',store),c=new LinkDraft('B',store);
 a.read();b.read();c.read();
 const values=[0,3,1,100,100,100,100,0,0,1,45];
 a.write(values);
 assert.throws(()=>b.write(null),/Another tab/);
 assert.throws(()=>b.write([1,...values.slice(1)]),/Another tab/);
 assert.equal(c.read(),null);assert.deepEqual(a.read(),values);
 store.failSet=true;assert.throws(()=>c.write(values),/Quota/);
});

test('RC9.37 offline brightness merges into the active slot and undo keeps a real device profile',async t=>{
 const {elements:e,calls}=await createApp(t,newProject('rmk'),undefined,{extended:true,advanced:true});
 e.get('platform').value='rmk';e.get('platform').onchange();
 e.get('pref-brightness').value='67';e.get('pref-brightness').onchange();
 await e.get('connect').onclick();await e.get('preview-device').onclick();
 assert.equal(calls.extensions.slots.slots[0][1],67);
 e.get('undo').onclick();await e.get('preview-device').onclick();
 assert.equal(calls.extensions.slots.slots[0][1],20);
 await e.get('disconnect').onclick();await e.get('connect').onclick();
 assert.equal(e.get('redo').disabled,true);
});
test('RC9.37 a palette download cannot confirm an earlier all-settings export',async t=>{
 const {elements:e}=await createApp(t,newProject('rmk'),undefined,{extended:true,advanced:true,detectPlatform:'rmk'});
 await e.get('detect').onclick();
 e.get('sys-0').value='1';e.get('sys-0').onchange();
 e.get('export-device').onclick();e.get('export').onclick();e.get('confirm-export').onclick();
 assert.match(e.get('export-status').textContent,/no confirmed/);
 e.get('export-device').onclick();e.get('confirm-export').onclick();
 assert.match(e.get('export-status').textContent,/No changes/);
});

test('failed cross-platform detection leaves the connection backup, project and undo stack intact',async t=>{
 const initial=newProject('qmk');
 const {elements:e,device,blobs}=await createApp(t,initial);
 await e.get('connect').onclick();await e.get('disconnect').onclick();
 e.get('leds').children[0].children[0].onclick();e.get('color').value='#123456';e.get('paint').onclick();
 device.vendorId=0x4c4b;device.productId=0x5351;
 Colors.prototype.identify=async function(){assert.equal(this.platform,'rmk');throw new Error('Rejected UID');};
 await e.get('detect').onclick();
 assert.match(e.get('status').textContent,/Rejected UID/);
 assert.equal(e.get('platform').value,'qmk');
 assert.equal(e.get('backup').disabled,false);
 e.get('backup').onclick();assert.deepEqual(JSON.parse(await blobs.at(-1).text()),initial);
 const color=()=>e.get('leds').children[0].children[0].style.backgroundColor;
 assert.equal(color(),'rgb(18,52,86)');
 e.get('undo').onclick();assert.equal(color(),'rgb(32,32,32)');
 e.get('redo').onclick();assert.equal(color(),'rgb(18,52,86)');
});

test('invalid live controls block preview and save until repaired without closing the session',async t=>{
 const {elements:e,calls}=await createApp(t,newProject('rmk'),undefined,{extended:true,advanced:true,detectPlatform:'rmk'});
 await e.get('detect').onclick();await e.get('preview').onclick();
 for(const [id,bad] of [['sys-21','0'],['slot-brightness',''],['sys-3',''],['pref-hue','300']]){
   const field=e.get(id),original=field.value;
   assert.equal(e.get('save-all').disabled,false);
   field.value=bad;field.oninput();field.onchange();
   for(const action of ['preview-device','preview-preferences','preview','apply','save-all','save']){
     assert.equal(e.get(action).disabled,true,action);await e.get(action).onclick();
   }
   if(id==='sys-21'){
     e.get('slot-edit').value='1';e.get('slot-edit').onchange();
     assert.equal(e.get('save-all').disabled,true);
   }
   assert.equal(field.value,bad);assert.equal(calls.closed,0);assert.equal(calls.all,undefined);
   assert.equal(calls.extensions,undefined);assert.equal(calls.preferences,undefined);
   assert.equal(calls.previewed.length,1);assert.equal(calls.saved.length,0);assert.equal(calls.applied.length,0);
   field.value=original;field.onchange();
 }
 await e.get('save-all').onclick();assert.equal(calls.all.length,4);
});
test('contradictory device import leaves project, history, connection and active slot untouched',async t=>{
 const {elements:e,calls,blobs}=await createApp(t,newProject('rmk'),undefined,{extended:true,advanced:true,detectPlatform:'rmk'});
 await e.get('detect').onclick();e.get('backup').onclick();
 const profile=JSON.parse(await blobs.at(-1).text());
 profile.slots.active=2;profile.system[0]=2;profile.project.layers[0][0].flags=1;
 for(let i=0;i<5;i++){
   profile.slots.slots[2][i]^=1;
   e.get('file').files=[{text:async()=>JSON.stringify(profile)}];await e.get('file').onchange();
   assert.match(e.get('status').textContent,/Active RGB slot/);
   assert.equal(e.get('undo').disabled,true);assert.equal(calls.closed,0);
   assert.equal(e.get('slot-active').value,'0');assert.equal(e.get('sys-0').value,'0');
   profile.slots.slots[2][i]^=1;
 }
 await e.get('preview').onclick();assert.equal(calls.previewed[0].layers[0][0].flags,0);
});

test('keeping local device edits across a profile switch exports a coherent, reimportable slot bank',async t=>{
 const {elements:e,blobs,dialogs}=await createApp(t,newProject('rmk'),undefined,{extended:true,advanced:true,detectPlatform:'rmk'});
 await e.get('detect').onclick();
 e.get('sys-0').value='1';e.get('sys-0').onchange();
 Colors.prototype.refreshStatus=async function(){
   this.statusSnapshot.profile=this.slotsSnapshot.active=2;
   this.statusSnapshot.preferences.brightness=this.slotsSnapshot.slots[2][1]=75;
 };
 document.documentElement={lang:'en'};
 await e.get('refresh-status').onclick();assert.match(dialogs.messages.at(-1),/Settings differ/);
 e.get('export-device').onclick();
 const local=validateDeviceBundle(JSON.parse(await blobs.at(-1).text()),'rmk');
 assert.equal(local.system[0],1);assert.equal(local.preferences.brightness,20);
 dialogs.answer=false;await e.get('refresh-status').onclick();e.get('export-device').onclick();
 const live=validateDeviceBundle(JSON.parse(await blobs.at(-1).text()),'rmk');
 assert.equal(live.slots.active,2);assert.equal(live.preferences.brightness,75);
});
