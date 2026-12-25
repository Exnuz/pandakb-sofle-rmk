// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { Colors, newProject } from '../web/protocol.mjs';

let instance = 0;
function deferred() {
  let resolve;
  const promise = new Promise(done => { resolve = done; });
  return { promise, resolve };
}

async function createApp(t, initial = newProject('qmk'), applying) {
  const html = await readFile(new URL('../web/index.html', import.meta.url), 'utf8');
  const board = JSON.parse(await readFile(new URL('../web/board-map.json', import.meta.url), 'utf8'));
  class Element {
    constructor() { this.children = []; this.attributes = {}; this.style = {}; this.value = ''; }
    append(...children) { this.children.push(...children); }
    replaceChildren(...children) { this.children = children; }
    setAttribute(key, value) { this.attributes[key] = value; }
    getAttribute(key) { return this.attributes[key]; }
    add(option) { this.children.push(option); if (this.children.length === 1) this.value = option.value; }
  }
  const elements = new Map(Array.from(html.matchAll(/\bid="([^"]+)"/g), m => [m[1], new Element()]));
  elements.get('color').value = '#123456'; elements.get('blink').value = '#000000'; elements.get('flags').value = '0';
  globalThis.document = { getElementById: id => elements.get(id), createElement: () => new Element() };
  globalThis.Option = class { constructor(text, value) { this.value = value; } };
  globalThis.fetch = async () => ({ ok: true, json: async () => board });
  const calls = { applied: [], saved: [], closed: 0 };
  const device = { open: async () => {}, close: async () => { calls.closed++; } };
  const listeners = new Map();
  Object.defineProperty(globalThis, 'navigator', { value: { hid: {
    requestDevice: async () => [device],
    addEventListener: (name, callback) => listeners.set(name, callback),
  } }, configurable: true });
  const previous = { identify: Colors.prototype.identify, apply: Colors.prototype.apply, save: Colors.prototype.save };
  Colors.prototype.identify = async () => structuredClone(initial);
  Colors.prototype.apply = async value => { calls.applied.push(structuredClone(value)); await applying?.promise; };
  Colors.prototype.save = async value => { calls.saved.push(structuredClone(value)); };
  t.after(() => Object.assign(Colors.prototype, previous));
  await import(`../web/app.mjs?test=${instance++}`);
  return { elements, board, calls, device, listeners };
}

test('real app entry renders board mapping and edits offline without HID', async t => {
  const { elements, board } = await createApp(t);
  assert.equal(board.leds.length, 72);
  assert.equal(board.id, 'pandakb-sofle-rgb-72-v1');
  assert.equal(new Set(board.leds.filter(p => p.matrix).map(p => p.matrix.join(','))).size, 58);
  let [keys, underglow] = elements.get('leds').children;
  assert.equal(keys.children.length, 58); assert.equal(underglow.children.length, 14);
  const first = keys.children[0]; assert.match(first.getAttribute('aria-label'), /Key row/);
  first.onclick(); assert.equal(elements.get('selection').textContent, '1 selected');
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
  elements.get('flags').value = '8'; elements.get('paint-flags').onclick();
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
