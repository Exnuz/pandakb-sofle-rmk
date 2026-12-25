// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
import { profiles, newProject, validateProject, Transport, Colors } from './protocol.mjs';
import { Drafts, DraftConflict } from './drafts.mjs';
import { LEGACY_FORMAT, inspectLegacy, convertLegacy } from './legacy.mjs';
const $ = id => document.getElementById(id);
let project = newProject('qmk'), backup, client, busy = false, history = [], modified = false;
let projectRevision = 0, appliedRevision = null;
let protectedSnapshot = JSON.stringify(project), draftAvailable = false, draftStatus = '';
let pendingExportSnapshot = null;
let lastDiagnostics;
let openingDevice, connectionGeneration = 0;
const drafts = new Drafts();
const pausedDrafts = new Set();
const selected = new Set();
const message = text => { $('status').textContent = text; };
const unprotected = () => JSON.stringify(project) !== protectedSnapshot;
const confirmReplacement = text => !unprotected() || globalThis.confirm(text);
function refreshDraft() {
  try {
    const saved = drafts.load(project.platform); draftAvailable = !!saved;
    draftStatus = saved ? `Local draft available (${new Date(saved.savedAt).toLocaleString()}). Restore is optional and only edits this project.` : 'No local draft for this firmware profile. Edits are saved in this browser when storage is available.';
  } catch (error) { draftAvailable = false; draftStatus = error.message; }
}
function autosaveDraft() {
  if (pausedDrafts.has(project.platform)) { draftStatus = 'Existing draft preserved. Current edits are not autosaved; export the project or restore the saved draft.'; return; }
  try {
    const saved = drafts.save(project); draftAvailable = true;
    draftStatus = `Local draft saved (${new Date(saved.savedAt).toLocaleString()}). Export a file for a portable backup.`;
  } catch (error) {
    if (error instanceof DraftConflict) {
      if (globalThis.confirm('Replace the existing local draft with the current project? This discards the saved draft, including an unreadable or newer-version draft. Cancel preserves it and keeps current edits in the editor for Export.')) {
        try { drafts.save(project, { replaceToken: error.token }); draftAvailable = true; draftStatus = 'Local draft explicitly replaced. Export a file for a portable backup.'; return; }
        catch (retry) { draftStatus = retry.message; }
      } else draftStatus = 'Existing draft preserved. Current edits are not autosaved; export the project or restore the saved draft.';
      pausedDrafts.add(project.platform);
    } else draftStatus = error.message;
  }
}
const board = await fetch('./board-map.json').then(response => {
  if (!response.ok) throw new Error('Cannot load the board map');
  return response.json();
}).catch(error => { message(`Cannot initialize the editor: ${error.message}`); $('connect').disabled = true; throw error; });
if (board.id !== profiles.qmk.map || board.leds.length !== 72) throw new Error('Unsupported board map');
for (let i = 0; i < 8; i++) { $('layer').add(new Option(String(i), String(i))); $('copy-target').add(new Option(String(i), String(i))); }
$('copy-target').value = '1';
const flagIds = ['flag-num', 'flag-caps', 'flag-scroll', 'flag-blink'];
const hex = rgb => `#${rgb.map(n => n.toString(16).padStart(2, '0')).join('')}`;
function renderFields() {
  const leds = [...selected].map(index => project.layers[Number($('layer').value)][index]);
  for (const [property, input, state] of [['rgb', 'color', 'primary-state'], ['blink', 'blink', 'blink-state']]) {
    const first = leds[0]?.[property], mixed = first && leds.some(led => led[property].some((value, i) => value !== first[i]));
    if (first && !mixed) $(input).value = hex(first);
    $(state).textContent = !first ? 'Select LEDs to inspect' : mixed ? 'Mixed — Apply replaces this field only' : hex(first);
  }
  flagIds.forEach((id, bit) => {
    if (!leds.length) return;
    const count = leds.filter(led => led.flags & (1 << bit)).length;
    $(id).checked = count === leds.length; $(id).indeterminate = count > 0 && count < leds.length;
  });
  const mixedFlags = leds.some(led => led.flags !== leds[0].flags);
  $('flags-state').textContent = !leds.length ? 'Select LEDs to inspect' : mixedFlags ? 'Mixed flags — unchanged boxes keep each LED’s value' : `Flags ${leds[0].flags} / 15`;
}
function renderDiagnostics() {
  if (client?.getDiagnostics) lastDiagnostics = client.getDiagnostics();
  const diagnostic = lastDiagnostics;
  $('export-report').disabled = busy || !diagnostic;
  if (!diagnostic) { $('diagnostics').textContent = 'Connect to view local USB operation statistics. No key events or color payloads are recorded.'; return; }
  const operation = diagnostic.lastOperation, transport = diagnostic.transport;
  const rows = [`${client ? 'Current' : 'Last disconnected'} session · profile ${diagnostic.platform} · identity ${diagnostic.verified ? 'verified' : 'unverified'}`];
  if (diagnostic.usbEndpointRole || diagnostic.colorTargetRole) rows.push(`USB endpoint: ${diagnostic.usbEndpointRole ?? 'unknown'} · color target: ${diagnostic.colorTargetRole ?? 'unknown'}`);
  if (diagnostic.capability) rows.push(`Color protocol capability version ${diagnostic.capability.version} · ${diagnostic.capability.layers} layers × ${diagnostic.capability.ledsPerLayer} LEDs (this does not identify a firmware build)`);
  if (operation) rows.push(`Last: ${operation.name} · ${operation.status} · ${operation.verification} · ${Math.round(operation.elapsedMs)} ms · ${operation.changedBlocks} changed blocks`);
  if (transport) rows.push(`USB requests ${transport.requests} · replies ${transport.successes} · ignored ${transport.ignoredReplies} · timeouts ${transport.timeouts} · rejected ${transport.rejections} · send errors ${transport.sendErrors}`,
    `Round trip median ${transport.rttMedianMs == null ? 'no samples' : `${Number(transport.rttMedianMs).toFixed(1)} ms`} · p95 ${transport.rttP95Ms == null ? 'no samples' : `${Number(transport.rttP95Ms).toFixed(1)} ms`}`);
  $('diagnostics').textContent = rows.join('\n');
}
function render() {
  const focusedLed = document.activeElement?.getAttribute?.('data-led');
  let replacementFocus;
  $('leds').replaceChildren();
  const keys = document.createElement('section'); keys.className = 'keyboard'; keys.setAttribute('aria-label', 'Physical keys');
  const underglow = document.createElement('section'); underglow.className = 'underglow'; underglow.setAttribute('aria-label', 'Underglow LEDs');
  for (let i = 0; i < 72; i++) {
      const position = board.leds[i];
      const led = project.layers[Number($('layer').value)][i], button = document.createElement('button');
      button.textContent = String(i); button.className = 'led'; button.style.backgroundColor = `rgb(${led.rgb.join(',')})`;
      button.setAttribute('aria-label', position.matrix ? `Key row ${position.matrix[0]} column ${position.matrix[1]}, LED ${i}` : `Underglow LED ${i}`);
      button.setAttribute('data-led', String(i));
      if (focusedLed === String(i)) replacementFocus = button;
      button.title = button.getAttribute('aria-label'); button.setAttribute('aria-pressed', String(selected.has(i)));
      button.disabled = busy; button.onclick = () => { selected.has(i) ? selected.delete(i) : selected.add(i); render(); };
      if (position.matrix) {
        button.style.left = `${position.x / 224 * 94}%`; button.style.top = `${position.y / 64 * 78}%`;
        keys.append(button);
      } else underglow.append(button);
  }
  $('leds').append(keys, underglow);
  if (!busy) replacementFocus?.focus?.({ preventScroll: true });
  $('selection').textContent = `${selected.size} selected`;
  renderFields();
  for (const id of ['platform', 'import', 'file', 'layer', 'copy-target', 'copy-layer', 'paint', 'paint-blink', 'paint-flags', 'all', 'none', 'export', 'color', 'blink', ...flagIds]) $(id).disabled = busy || (id === 'platform' && !!client);
  $('connect').disabled = busy || !!client;
  $('disconnect').disabled = busy || !client;
  $('backup').disabled = busy || !backup;
  $('undo').disabled = busy || !history.length;
  $('apply').disabled = busy || !client;
  $('preview').disabled = busy || !client;
  $('save').disabled = busy || !client || appliedRevision !== projectRevision;
  $('restore-draft').disabled = busy || !draftAvailable;
  $('confirm-export').disabled = busy || pendingExportSnapshot === null || pendingExportSnapshot !== JSON.stringify(project);
  $('draft-status').textContent = draftStatus;
  $('export-status').textContent = unprotected() ? 'Changes have no confirmed downloaded backup or keyboard Save.' : 'No changes awaiting a confirmed backup or keyboard Save.';
  renderDiagnostics();
}
function edit(next) { if (JSON.stringify(next) === JSON.stringify(project)) return; history.push(structuredClone(project)); if (history.length > 30) history.shift(); project = next; projectRevision++; modified = true; appliedRevision = null; pendingExportSnapshot = null; autosaveDraft(); render(); message('Project modified locally. Preview or Apply to update the keyboard.'); }
function download(value, name) {
  const url = URL.createObjectURL(new Blob([JSON.stringify(value, null, 2)], { type: 'application/json' }));
  const anchor = document.createElement('a'); anchor.href = url; anchor.download = name;
  try { anchor.click(); } finally { setTimeout(() => URL.revokeObjectURL(url), 1000); }
}
async function operation(action, disconnectOnError = true) {
  if (busy) return;
  const startedSession = client, generation = connectionGeneration;
  busy = true; render();
  try { await action(); } catch (error) {
    if (disconnectOnError) {
      appliedRevision = null;
      if (client) { lastDiagnostics = client.getDiagnostics?.(); const device = client.transport.device; client = undefined; await device.close().catch(() => {}); }
    }
    message(error.message);
  } finally {
    // A disconnect can leave the last cached report at "running". Refresh the
    // completed operation's own session without replacing a newer attempt.
    if (startedSession && connectionGeneration === generation && (!client || client === startedSession)) lastDiagnostics = startedSession.getDiagnostics?.();
    busy = false; render();
  }
}
$('platform').onchange = () => {
  const platform = $('platform').value;
  if (busy || client || !confirmReplacement('Switch firmware profile? Current changes have no confirmed downloaded backup or keyboard Save. A local draft may be recoverable in this browser, but is not a portable backup.')) { $('platform').value = project.platform; return; }
  project = newProject(platform); projectRevision++; history = []; selected.clear(); modified = false; appliedRevision = null; backup = undefined;
  pendingExportSnapshot = null;
  lastDiagnostics = undefined;
  protectedSnapshot = JSON.stringify(project); $('layer').value = '0'; refreshDraft(); render(); message('New offline project for the selected firmware. Use Restore local draft to recover edits for this profile.');
};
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
$('paint-flags').onclick = () => {
  if (!selected.size) { message('Select LEDs first.'); return; }
  const next = structuredClone(project);
  for (const index of selected) {
    const led = next.layers[Number($('layer').value)][index];
    flagIds.forEach((id, bit) => { if (!$(id).indeterminate) led.flags = $(id).checked ? led.flags | (1 << bit) : led.flags & ~(1 << bit); });
  }
  edit(next);
};
for (const id of flagIds) $(id).onchange = () => { $(id).indeterminate = false; };
$('undo').onclick = () => { if (busy || !history.length) return; project = history.pop(); projectRevision++; modified = true; appliedRevision = null; pendingExportSnapshot = null; autosaveDraft(); render(); message('Previous project restored locally.'); };
$('copy-layer').onclick = () => {
  if (busy) return;
  const source = Number($('layer').value), target = Number($('copy-target').value);
  if (source === target) { message('Choose a different destination layer.'); return; }
  const next = structuredClone(project); next.layers[target] = structuredClone(project.layers[source]); edit(next);
  message(`Copied layer ${source} to layer ${target} locally. Undo restores the previous destination.`);
};
$('export').onclick = () => {
  if (busy) return;
  pendingExportSnapshot = null;
  try {
    download(project, `keyboard-${project.platform}-colors.json`); pendingExportSnapshot = JSON.stringify(project);
    message('Project download started. Check the file in Downloads, then choose Confirm downloaded backup. The warning remains until you confirm.');
  } catch (error) { message(`Could not start the project download: ${error.message}. Your project remains in the editor.`); }
  render();
};
$('confirm-export').onclick = () => {
  if (busy || pendingExportSnapshot === null || pendingExportSnapshot !== JSON.stringify(project)) return;
  protectedSnapshot = pendingExportSnapshot; pendingExportSnapshot = null; render(); message('Downloaded backup confirmed for this project. Keep the file in a safe location.');
};
$('backup').onclick = () => download(backup, `keyboard-${backup.platform}-connection-backup.json`);
$('export-report').onclick = () => {
  if (busy) return;
  renderDiagnostics(); if (!lastDiagnostics) return;
  download(lastDiagnostics, `keyboard-${project.platform}-operation-report.json`);
  message('Operation report export started. This report does not include your palette or protect unexported project changes.');
};
$('import').onclick = () => { $('file').value = ''; $('file').click(); };
$('file').onchange = () => operation(async () => {
  if (!$('file').files[0]) return;
  const value = JSON.parse(await $('file').files[0].text());
  if (value?.format === LEGACY_FORMAT) {
    const inspected = inspectLegacy(value, project.platform);
    if (!globalThis.confirm(`Import the old color file into ${profiles[project.platform].name}?\n\n${inspected.warnings.join('\n')}\n\n${unprotected() ? 'This replaces changes without a confirmed downloaded backup or keyboard Save. ' : ''}Continue only if this file uses the Panda Sofle RGB 72-LED ordering. This edits the local project only; no keyboard settings are changed.`)) return;
    edit(convertLegacy(value, project.platform, { confirmedMap: true }).project);
    message('Legacy palette converted locally. Check every layer and export a new project file before applying.');
  } else {
    const next = validateProject(value, project.platform);
    if (JSON.stringify(next) !== JSON.stringify(project) && !confirmReplacement('Replace the current project with this imported file? Current changes have no confirmed downloaded backup or keyboard Save. This import only edits the local project; Undo is available.')) return;
    edit(next);
  }
}, false);
$('restore-draft').onclick = () => operation(async () => {
  const saved = drafts.load(project.platform);
  if (!saved) { refreshDraft(); return; }
  if (!confirmReplacement('Restore the saved local draft? Current changes have no confirmed downloaded backup or keyboard Save. Undo can restore the current project.')) return;
  drafts.adopt(saved.project); pausedDrafts.delete(project.platform); selected.clear(); edit(saved.project); message('Local draft restored. No keyboard settings were changed. Undo restores the previous project.');
}, false);
$('connect').onclick = () => operation(async () => {
  if (!navigator.hid) throw new Error('WebHID unavailable. Open this page in desktop Chrome or Edge on localhost.');
  const profile = profiles[project.platform];
  const devices = await navigator.hid.requestDevice({ filters: profile.pids.map(productId => ({ vendorId: profile.vid, productId, usagePage: 0xff60, usage: 0x61 })) });
  if (!devices.length) return;
  const device = devices[0], generation = ++connectionGeneration;
  openingDevice = device;
  let candidate;
  const requireCurrentConnection = () => {
    if (openingDevice !== device || connectionGeneration !== generation) throw new Error('USB disconnected while connecting. Reconnect and read the keyboard.');
  };
  try {
    await device.open(); requireCurrentConnection();
    candidate = new Colors(new Transport(device), project.platform);
    message('Checking keyboard identity and reading all layers…');
    const snapshot = await candidate.identify(); requireCurrentConnection();
    backup = snapshot; client = candidate;
    // Keep an edited offline project. An untouched project adopts the keyboard snapshot.
    if (!modified) { project = structuredClone(backup); projectRevision++; protectedSnapshot = JSON.stringify(project); pendingExportSnapshot = null; }
    appliedRevision = null; message('Connected. Export the connection backup before applying this project.');
  } catch (error) {
    if (candidate) lastDiagnostics = candidate.getDiagnostics?.();
    await device.close().catch(() => {}); throw error;
  } finally { if (openingDevice === device) openingDevice = undefined; }
});
$('disconnect').onclick = () => operation(async () => { lastDiagnostics = client.getDiagnostics?.(); await client.transport.device.close(); client = undefined; appliedRevision = null; message('Disconnected. Project remains available offline.'); });
function sendProject(method) { return operation(async () => {
  const session = client, revision = projectRevision, snapshot = structuredClone(project);
  appliedRevision = null;
  message(method === 'preview' ? 'Previewing and checking changed blocks…' : 'Applying and reading back all palettes…');
  await session[method](snapshot, (n, total) => message(`${method === 'preview' ? 'Previewing' : 'Applying'} layer ${n}/${total}…`));
  if (client !== session || projectRevision !== revision) throw new Error(`Project or connection changed during ${method === 'preview' ? 'Preview' : 'Apply'}. Reconnect and verify again.`);
  appliedRevision = revision; message(method === 'preview' ? 'Preview checked the changed blocks. Save verifies the complete palette before storing it.' : 'Complete live palette verified. Save verifies it again before storing it.');
}); }
$('apply').onclick = () => sendProject('apply');
$('preview').onclick = () => sendProject('preview');
$('save').onclick = () => operation(async () => {
  if (appliedRevision !== projectRevision) throw new Error('Apply and verify this project revision before saving.');
  const session = client, revision = projectRevision, snapshot = structuredClone(project);
  message('Verifying all palettes and saving…'); await session.save(snapshot);
  if (client !== session || projectRevision !== revision) throw new Error('Project or connection changed during Save. Reconnect and verify again.');
  protectedSnapshot = JSON.stringify(snapshot); pendingExportSnapshot = null; message('Firmware acknowledged Save. Confirm persistence after a power cycle.');
});
navigator.hid?.addEventListener('disconnect', event => {
  if (openingDevice === event.device) {
    openingDevice = undefined; connectionGeneration++;
    message('USB disconnected while connecting. Reconnect and read the keyboard.'); render();
  }
  if (client?.transport.device === event.device) { lastDiagnostics = client.getDiagnostics?.(); client = undefined; appliedRevision = null; message('USB disconnected. Reconnect and read the keyboard.'); render(); }
});
globalThis.addEventListener?.('beforeunload', event => { if (unprotected()) { event.preventDefault(); event.returnValue = ''; } });
refreshDraft();
render();
