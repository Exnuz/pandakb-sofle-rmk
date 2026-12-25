// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
import { profiles, newProject, validateProject, Transport, Colors } from './protocol.mjs';
const $ = id => document.getElementById(id);
let project = newProject('qmk'), backup, client, busy = false, history = [], modified = false;
let projectRevision = 0, appliedRevision = null;
const selected = new Set();
const message = text => { $('status').textContent = text; };
const board = await fetch('./board-map.json').then(response => {
  if (!response.ok) throw new Error('Cannot load the board map');
  return response.json();
}).catch(error => { message(`Cannot initialize the editor: ${error.message}`); $('connect').disabled = true; throw error; });
if (board.id !== profiles.qmk.map || board.leds.length !== 72) throw new Error('Unsupported board map');
for (let i = 0; i < 8; i++) $('layer').add(new Option(String(i), String(i)));
function render() {
  $('leds').replaceChildren();
  const keys = document.createElement('section'); keys.className = 'keyboard'; keys.setAttribute('aria-label', 'Physical keys');
  const underglow = document.createElement('section'); underglow.className = 'underglow'; underglow.setAttribute('aria-label', 'Underglow LEDs');
  for (let i = 0; i < 72; i++) {
      const position = board.leds[i];
      const led = project.layers[Number($('layer').value)][i], button = document.createElement('button');
      button.textContent = String(i); button.className = 'led'; button.style.backgroundColor = `rgb(${led.rgb.join(',')})`;
      button.setAttribute('aria-label', position.matrix ? `Key row ${position.matrix[0]} column ${position.matrix[1]}, LED ${i}` : `Underglow LED ${i}`);
      button.title = button.getAttribute('aria-label'); button.setAttribute('aria-pressed', String(selected.has(i)));
      button.disabled = busy; button.onclick = () => { selected.has(i) ? selected.delete(i) : selected.add(i); render(); };
      if (position.matrix) {
        button.style.left = `${position.x / 224 * 94}%`; button.style.top = `${position.y / 64 * 78}%`;
        keys.append(button);
      } else underglow.append(button);
  }
  $('leds').append(keys, underglow);
  $('selection').textContent = `${selected.size} selected`;
  for (const id of ['platform', 'import', 'file', 'layer', 'paint', 'paint-blink', 'paint-flags', 'all', 'none', 'export', 'color', 'blink', 'flags']) $(id).disabled = busy || (id === 'platform' && !!client);
  $('connect').disabled = busy || !!client;
  $('disconnect').disabled = busy || !client;
  $('backup').disabled = busy || !backup;
  $('undo').disabled = busy || !history.length;
  $('apply').disabled = busy || !client;
  $('save').disabled = busy || !client || appliedRevision !== projectRevision;
}
function edit(next) { history.push(structuredClone(project)); if (history.length > 30) history.shift(); project = next; projectRevision++; modified = true; appliedRevision = null; render(); message('Project modified. Apply to update the keyboard.'); }
function download(value, name) {
  const url = URL.createObjectURL(new Blob([JSON.stringify(value, null, 2)], { type: 'application/json' }));
  const anchor = document.createElement('a'); anchor.href = url; anchor.download = name; anchor.click(); setTimeout(() => URL.revokeObjectURL(url), 1000);
}
async function operation(action, disconnectOnError = true) {
  if (busy) return;
  busy = true; render();
  try { await action(); } catch (error) {
    if (disconnectOnError) {
      appliedRevision = null;
      if (client) { const device = client.transport.device; client = undefined; await device.close().catch(() => {}); }
    }
    message(error.message);
  } finally { busy = false; render(); }
}
$('platform').onchange = () => { project = newProject($('platform').value); projectRevision++; history = []; selected.clear(); modified = false; appliedRevision = null; backup = undefined; render(); message('New offline project for the selected firmware.'); };
$('layer').onchange = render;
$('all').onclick = () => { for (let i = 0; i < 72; i++) selected.add(i); render(); };
$('none').onclick = () => { selected.clear(); render(); };
function paintSelected(property, value) {
  if (!selected.size) { message('Select LEDs first.'); return; }
  const next = structuredClone(project);
  for (const i of selected) next.layers[Number($('layer').value)][i][property] = structuredClone(value);
  edit(next);
}
const readColor = id => $(id).value.slice(1).match(/../g).map(n => parseInt(n, 16));
$('paint').onclick = () => paintSelected('rgb', readColor('color'));
$('paint-blink').onclick = () => paintSelected('blink', readColor('blink'));
$('paint-flags').onclick = () => paintSelected('flags', Number($('flags').value));
$('undo').onclick = () => { project = history.pop(); projectRevision++; modified = true; appliedRevision = null; render(); message('Previous project restored locally.'); };
$('export').onclick = () => download(project, `pandakb-${project.platform}-colors.json`);
$('backup').onclick = () => download(backup, `pandakb-${backup.platform}-connection-backup.json`);
$('import').onclick = () => { $('file').value = ''; $('file').click(); };
$('file').onchange = () => operation(async () => {
  if (!$('file').files[0]) return;
  edit(validateProject(JSON.parse(await $('file').files[0].text()), project.platform));
}, false);
$('connect').onclick = () => operation(async () => {
  if (!navigator.hid) throw new Error('WebHID unavailable. Open this page in desktop Chrome or Edge on localhost.');
  const profile = profiles[project.platform];
  const devices = await navigator.hid.requestDevice({ filters: profile.pids.map(productId => ({ vendorId: profile.vid, productId, usagePage: 0xff60, usage: 0x61 })) });
  if (!devices.length) return;
  const device = devices[0]; await device.open();
  const candidate = new Colors(new Transport(device), project.platform);
  try {
    message('Checking keyboard identity and reading all layers…');
    backup = await candidate.identify(); client = candidate;
    // Keep an edited offline project. An untouched project adopts the keyboard snapshot.
    if (!modified) { project = structuredClone(backup); projectRevision++; }
    appliedRevision = null; message('Connected. Export the connection backup before applying this project.');
  } catch (error) { await device.close().catch(() => {}); throw error; }
});
$('disconnect').onclick = () => operation(async () => { await client.transport.device.close(); client = undefined; appliedRevision = null; message('Disconnected. Project remains available offline.'); });
$('apply').onclick = () => operation(async () => {
  const session = client, revision = projectRevision, snapshot = structuredClone(project);
  appliedRevision = null;
  message('Applying and reading back palettes…');
  await session.apply(snapshot, (n, total) => message(`Applying layer ${n}/${total}…`));
  if (client !== session || projectRevision !== revision) throw new Error('Project or connection changed during Apply. Reconnect and verify again.');
  appliedRevision = revision; message('Live palette verified. Save to persist it.');
});
$('save').onclick = () => operation(async () => {
  if (appliedRevision !== projectRevision) throw new Error('Apply and verify this project revision before saving.');
  message('Saving…'); await client.save(structuredClone(project)); message('Firmware acknowledged Save. Confirm persistence after a power cycle.');
});
navigator.hid?.addEventListener('disconnect', event => {
  if (client?.transport.device === event.device) { client = undefined; appliedRevision = null; message('USB disconnected. Reconnect and read the keyboard.'); render(); }
});
render();
