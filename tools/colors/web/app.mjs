// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
import {attachLink,validateLink} from './link.mjs';
import { profiles, newProject, validateProject, Transport, Colors, SettingsConflict } from './protocol.mjs';
import { Drafts, DraftConflict } from './drafts.mjs';
import { ProjectLibrary, copySelection, pasteSelection, mirrorSelection, gradientSelection, profileBundle, validateBundle, validatePreferences } from './editor.mjs';
import {systemFields,systemOptions,pageNames,validateSlots,validateSystem,deviceBundle,validateDeviceBundle,paletteDiff} from './extended.mjs';
import {applyLanguage} from './i18n.mjs';
import {simulate} from './previews.mjs';
import { LEGACY_FORMAT, inspectLegacy, convertLegacy } from './legacy.mjs';
const $ = id => document.getElementById(id);
let project = newProject('qmk'), backup, client, busy = false, history = [], future = [], modified = false;
let projectRevision = 0, appliedRevision = null, paletteChosen=false, backupPreferences;
let protectedSnapshot = JSON.stringify(project), draftAvailable = false, draftStatus = '';
let pendingExport=null,confirmedFull=null;
function captureExport(kind){
  return Object.freeze({kind,projectName,palette:JSON.stringify(project),
    rgb:kind==='palette'?undefined:JSON.stringify(preferences),
    settings:kind==='all'?JSON.stringify(extensions):undefined,
    link:kind==='all'?JSON.stringify(presentLink?.export()):undefined});
}
function matchesExport(entry){
  if(!entry)return false;
  try{return JSON.stringify(entry)===JSON.stringify(captureExport(entry.kind));}catch{return false;}
}
function alignSlot(ext,prefs){
  ext.slots.slots[ext.slots.active]=['mode','brightness','hue','saturation','speed'].map(key=>prefs[key]);
}
let protectedPreferences, preferencesPending=false, preferencesEdited=false;
let lastDiagnostics;
let openingDevice, connectionGeneration = 0;
const drafts = new Drafts();
const pausedDrafts = new Set();
const library = new ProjectLibrary();
let clipboard = [], recentColors = [], preferences = {mode:8,brightness:20,hue:0,saturation:255,speed:128,zone:0,flags:0,timeout:0};
protectedPreferences=JSON.stringify(preferences);
let extensions, protectedExtensions, extensionsPending=false, backupExtensions, backupLink;
let autoDetect=false;
let projectName='';
function adoptSettings(c,force=false){
  const next=c.capability?.advanced?{slots:structuredClone(c.slotsSnapshot),system:[...c.systemSnapshot]}:undefined;
  const changed=extensionsPending||preferencesPending||JSON.stringify(extensions)!==protectedExtensions||JSON.stringify(preferences)!==protectedPreferences;
  const different=(next&&JSON.stringify(extensions)!==JSON.stringify(next))||
    (c.statusSnapshot&&JSON.stringify(preferences)!==JSON.stringify(c.statusSnapshot.preferences));
  const keep=changed&&different&&!force;
  const differences=[];
  if(next&&extensions){
    next.system.forEach((v,i)=>{if(v!==extensions.system[i])differences.push((systemFields[i]?.[0]??('Page '+(i-20)))+' '+extensions.system[i]+' → '+v);});
    if(JSON.stringify(next.slots)!==JSON.stringify(extensions.slots))differences.push('RGB slots');
  }
  if(c.statusSnapshot)for(const [k,v] of Object.entries(c.statusSnapshot.preferences)){
    if(preferences[k]!==v)differences.push(k+' '+preferences[k]+' → '+v);
  }
  if(keep && backupPreferences && !globalThis.confirm(differences.join('\n')+'\n'+(document.documentElement.lang==='ru'?
    'Настройки отличаются. ОК — оставить правки для просмотра. Отмена — загрузить параметры клавиатуры.':
    'Settings differ. OK keeps local edits for review. Cancel loads keyboard settings.'))){
    return adoptSettings(c,true);
  }
  if(next){
    if(!keep||!extensions||(!extensionsPending&&JSON.stringify(extensions)===protectedExtensions)){extensions=next;protectedExtensions=JSON.stringify(next);}
    extensionsPending=JSON.stringify(extensions)!==JSON.stringify(next);showExtensions();
  }
  if(c.statusSnapshot){
    // Keep an edited slot bank and its active preferences together across a physical profile switch.
    const keptSlots=next&&JSON.stringify(extensions.slots)!==JSON.stringify(next.slots);
    if(!keep||(!keptSlots&&!preferencesEdited&&!preferencesPending&&JSON.stringify(preferences)===protectedPreferences)){preferences=structuredClone(c.statusSnapshot.preferences);protectedPreferences=JSON.stringify(preferences);preferencesEdited=false;}
    preferencesPending=JSON.stringify(preferences)!==JSON.stringify(c.statusSnapshot.preferences);showPreferences();
    if(next&&preferencesPending){
      extensions=structuredClone(extensions);alignSlot(extensions,preferences);
      extensionsPending=JSON.stringify(extensions)!==JSON.stringify(next);showExtensions();
    }
  }
}
function rememberEdit(){
  pendingExport=null;future=[];history.push(historyEntry());if(history.length>30)history.shift();
  $('undo').disabled=busy;$('redo').disabled=true;
  $('history-state').textContent=history.length+' Undo / 0 Redo (max 30, session only)';
}
function historyEntry(){
  return structuredClone({project,preferences,preferencesPending,preferencesEdited,paletteChosen,extensions,extensionsPending,projectName,link:presentLink?.snapshot()});
}

let libraryStatus = '';
function refreshLibrary() {
  const previous = $('project-list').value; $('project-list').replaceChildren();
  try { const entries=library.list(project.platform); for(const entry of entries) $('project-list').add(new Option(entry.name,entry.name));
    if(entries.some(entry=>entry.name===previous))$('project-list').value=previous;
    libraryStatus=entries.length ? `${entries.length}/8 saved projects for this firmware.` : 'No named projects for this firmware.';
  }catch(error){libraryStatus=error.message;}
}
function showPreferences(){for(const [key,value] of Object.entries(preferences))$(`pref-${key}`).value=String(value);}
function readPreferences(){return validatePreferences(Object.fromEntries(Object.keys(preferences).map(key=>{const value=$(`pref-${key}`).value;if(!value.trim())throw new Error(`Enter a value for ${key}.`);return [key,Number(value)];})));}
function localAction(action){if(busy)return;try{action();}catch(error){message(error.message);}}
function rememberColor(value){recentColors=[value,...recentColors.filter(c=>c!==value)].slice(0,10);}

const selected = new Set();
const message = text => { $('status').textContent = text; };
const unprotected = () => (project.platform==='rmk' && !matchesExport(confirmedFull) && (!!presentLink?.pending() || !!client?.linkEdited || !!client?.linkUnsaved)) || JSON.stringify(project) !== protectedSnapshot || JSON.stringify(preferences)!==protectedPreferences || JSON.stringify(extensions)!==protectedExtensions;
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
for(let i=0;i<5;i++){ $('slot-active').add(new Option(String(i),String(i)));$('slot-edit').add(new Option(String(i),String(i)));}
for(let i=0;i<28;i++){
 const labels=i>=20?pageNames:systemOptions[i];const label=document.createElement('label'),input=document.createElement(labels?'select':'input');if(labels)labels.forEach((text,n)=>input.add(new Option(text,String(n))));else input.type='number';input.id=`sys-${i}`;input.min=String(i<20 ? (systemFields[i][2]??0):0);input.max=String(i<20 ? systemFields[i][1]:7);
 label.textContent=i<20 ? systemFields[i][0] : `Page order ${i-20}`;label.append(input);$('system-fields').append(label);
 input.onchange=()=>localAction(()=>{if(!extensions)return;const next=structuredClone(extensions);next.system=Array.from({length:28},(_,j)=>{
   const value=$(`sys-${j}`).value;
   if(!value.trim())throw new Error('Empty system field');
   return Number(value);
 });validateSystem(next.system);edit(project,preferences,next);});
}
function showSlot(){
  if(!extensions)return;
  $('slot-active').value=String(extensions.slots.active);
  const slot=extensions.slots.slots[Number($('slot-edit').value)||0];
  ['mode','brightness','hue','saturation','speed'].forEach((key,i)=>$('slot-'+key).value=String(slot[i]));
}
function showExtensions(previous){
  if(!extensions)return;
  if(JSON.stringify(previous?.slots)!==JSON.stringify(extensions.slots))showSlot();
  if(JSON.stringify(previous?.system)!==JSON.stringify(extensions.system))
    extensions.system.forEach((v,i)=>$('sys-'+i).value=String(v));
}
$('slot-edit').onchange=showSlot;
for(const key of ['mode','brightness','hue','saturation','speed'])$(`slot-${key}`).onchange=()=>localAction(()=>{if(!extensions)return;const next=structuredClone(extensions);const index=Number($('slot-edit').value);next.slots.slots[index]=['mode','brightness','hue','saturation','speed'].map(k=>{const v=$(`slot-${k}`).value;if(!v.trim())throw new Error('Empty RGB slot field');return Number(v);});validateSlots(next.slots);const prefs={...preferences};if(index===next.slots.active)['mode','brightness','hue','saturation','speed'].forEach((key,i)=>prefs[key]=next.slots.slots[index][i]);edit(project,prefs,next);});
$('slot-active').onchange=()=>localAction(()=>{if(!extensions)return;const next=structuredClone(extensions);next.slots.active=Number($('slot-active').value);const prefs={...preferences};['mode','brightness','hue','saturation','speed'].forEach((key,i)=>prefs[key]=next.slots.slots[next.slots.active][i]);edit(project,prefs,next);});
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
let monitorTask;
const presentLink=attachLink($('link-host'),()=>client,operation,message,async action=>{
  if(busy||!client)return;
  const c=client;
  try{monitorTask=action();await monitorTask;if(c===client){presentLink?.(client,busy);renderFirmwareStatus();renderDiagnostics();}}
  catch(e){
    if(c!==client)return;
    if(e instanceof SettingsConflict){message(e.message);return;}
    lastDiagnostics=c.getDiagnostics();client=undefined;appliedRevision=null;
    await c.transport.device.close().catch(()=>{});message(e.message);render();
  }
  finally{monitorTask=undefined;}
},board,rememberEdit);
function renderFirmwareStatus(){
  const status=client?.statusSnapshot;
  const version=v=>v ? `${v>>8}.${v&255}` : 'not reported';
  $('firmware-status').textContent=status ? `LEFT ${version(status.versions.left)} / RIGHT ${version(status.versions.right)} / RECEIVER ${version(status.versions.receiver)} / RIGHT ${[status.splitLink?.trrs?'keys via TRRS, palette status unknown':'offline','waiting for palette','palette acknowledged','not applicable'][status.rightSync]} / RGB slot ${status.profile} / layer ${status.activeLayer}` : client ? 'Firmware does not report extended version/RIGHT status. Palette editing remains supported.' : 'Firmware status unavailable offline.';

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
  const link=diagnostic.firmwareStatus?.splitLink;
  if(link)rows.push(`Split BLE ${link.ble?'ON':'OFF'} / TRRS ${link.trrs?'ON':'OFF'} / TRRS first (RIGHT) ${link.wireFirstPresses}`);
  if(diagnostic.firmwareStatus){
    const s=diagnostic.firmwareStatus,m=diagnostic.link;
    const level=(n,usb)=>usb===true?'USB':Number.isInteger(n)&&n<=100?n+'%':'--';
    const right=m?.usbRight===null&&!s.splitLink?.ble&&!s.splitLink?.trrs?'OFF':level(s.batteries?.right,m?.usbRight);
    rows.push(`Batteries LEFT ${level(s.batteries?.left,m?.usbLeft)} / RIGHT ${right} / flash fault ${s.flashFault??'unknown'} / reconnects ${s.reconnects??'unknown'} / retries ${s.retries??'unknown'}`);}
  if (operation) rows.push(`Last: ${operation.name} · ${operation.status} · ${operation.verification} · ${Math.round(operation.elapsedMs)} ms · ${operation.changedBlocks} changed blocks`);
  if (transport) rows.push(`USB requests ${transport.requests} · replies ${transport.successes} · ignored ${transport.ignoredReplies} · timeouts ${transport.timeouts} · rejected ${transport.rejections} · send errors ${transport.sendErrors}`,
    `Round trip median ${transport.rttMedianMs == null ? 'no samples' : `${Number(transport.rttMedianMs).toFixed(1)} ms`} · p95 ${transport.rttP95Ms == null ? 'no samples' : `${Number(transport.rttP95Ms).toFixed(1)} ms`}`);
  $('diagnostics').textContent = rows.join('\n');
}
// Do not send the last valid model while the user sees different or invalid inputs.
function settingsMatchForm(){
  const matches=(id,v)=>{const raw=$(id).value;return !!raw.trim()&&Number(raw)===v;};
  if(project.platform!=='rmk')return true;
  if(Object.entries(preferences).some(([k,v])=>!matches('pref-'+k,v)))return false;
  if(!extensions)return true;
  const slot=extensions.slots.slots[Number($('slot-edit').value)];
  return !!slot&&matches('slot-active',extensions.slots.active)&&
    ['mode','brightness','hue','saturation','speed'].every((k,i)=>matches('slot-'+k,slot[i]))&&
    extensions.system.every((v,i)=>matches('sys-'+i,v));
}
const settingsActions=['preview-device','preview-preferences','apply','preview','save','save-all','export-device','prepare-legacy'];
function guardSettings(){
  if(settingsMatchForm())return;
  for(const id of settingsActions)$(id).disabled=true;
  const linkSave=$('link-save');if(linkSave)linkSave.disabled=true;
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
      } else {
        button.style.left = `${position.x / 224 * 100}%`;
        button.style.top = `${position.y / 70 * 100}%`;
        underglow.append(button);
      }
  }
  $('leds').append(keys, underglow);
  $('recent-colors').replaceChildren();
  for(const color of recentColors){const button=document.createElement('button');button.textContent=color;button.style.backgroundColor=color;button.disabled=busy;button.onclick=()=>{$('color').value=color;message('Recent color selected. Apply primary to paint the selection.');};$('recent-colors').append(button);}

  if (!busy) replacementFocus?.focus?.({ preventScroll: true });
  $('selection').textContent = `${selected.size} selected`;
  renderFields();
  for (const id of ['platform', 'import', 'file', 'layer', 'copy-target', 'copy-layer', 'paint', 'paint-blink', 'paint-flags', 'all', 'none', 'export', 'color', 'blink', ...flagIds]) $(id).disabled = busy || (id === 'platform' && !!client);
  $('connect').disabled = busy || !!client;
  $('disconnect').disabled = busy || !client;
  $('backup').disabled = busy || !backup;
  $('undo').disabled = busy || !history.length;
  $('redo').disabled = busy || !future.length;
  $('history-state').textContent=`${history.length} Undo / ${future.length} Redo (max 30, session only)`;
  for(const id of ['project-name','project-list','project-save','project-open','project-delete','select-keys','select-under','select-left','select-right','copy-leds','paste-leds','mirror-leds','gradient','gradient-end','gradient-axis','export-profile',...Object.keys(preferences).map(key=>`pref-${key}`)])$(id).disabled=busy;
  $('paste-leds').disabled=busy||!clipboard.length;
  $('library-status').textContent=libraryStatus;
  const extended=!!client?.capability?.extended;
  for(const key of Object.keys(preferences))$(`pref-${key}`).disabled=busy||project.platform==='qmk'||(!!client&&!extended);
  const changedSlot=client?.capability?.advanced&&extensions?.slots.active!==client.slotsSnapshot?.active;
  for(const id of ['pref-mode','slot-mode'])for(const option of $(id).options??[])if(Number(option.value)>=10)option.disabled=!!client&&!client.capability?.effects;
  $('preview-preferences').title=changedSlot?'Use Preview device settings to switch slots':'';
  $('preview-preferences').disabled=busy||!extended||changedSlot;$('refresh-status').disabled=busy||!extended;
  renderFirmwareStatus();
  $('apply').disabled = busy || !client;
  $('preview').disabled = busy || !client;
  $('save').disabled = busy || !client || (client.capability?.link && !client.appliedSnapshot) || appliedRevision !== projectRevision || (preferencesPending && !!client.capability?.extended) || (!!client?.capability?.advanced&&!!extensions&&JSON.stringify(extensions.slots)!==JSON.stringify(client.slotsSnapshot));
  $('restore-draft').disabled = busy || !draftAvailable;
  $('confirm-export').disabled = busy || !matchesExport(pendingExport);
  $('draft-status').textContent = draftStatus;
  $('export-status').textContent = unprotected() ? 'Changes have no confirmed downloaded backup or keyboard Save.' : 'No changes awaiting a confirmed backup or keyboard Save.';
  const advanced=!!client?.capability?.advanced;
  for(const id of ['slot-active','slot-edit','slot-mode','slot-brightness','slot-hue','slot-saturation','slot-speed',...Array.from({length:28},(_,i)=>`sys-${i}`)])$(id).disabled=busy||!extensions||(!!client&&!advanced);
  $('preview-device').disabled=busy||!advanced||!extensions;$('save-all').disabled=busy||!!client?.linkEdited||!advanced||!extensions||extensionsPending||preferencesPending||appliedRevision!==projectRevision;$('export-device').disabled=busy||!extensions;
  presentLink?.(client,busy);
  const legacy=$('prepare-legacy');
  legacy.hidden=!client?.capability?.guarded;
  legacy.disabled=legacy.hidden||$('save-all').disabled||!matchesExport(confirmedFull);
  guardSettings();
  legacy.textContent=document.documentElement?.lang==='ru'?'Подготовить откат до RC9.26':'Prepare RC9.26 downgrade';
  legacy.title=document.documentElement?.lang==='ru'?'Сначала экспортируйте все настройки и подтвердите файл':'Export all settings and confirm the backup first';
  $('device-settings-status').textContent=extensionsPending?'Local device settings are not previewed in RAM.':extensions?'Device settings loaded. Export a file before replacing them.':'Connect RC9.13 firmware or import a device profile to load these fields.';
  $('detect').disabled=busy||!!client;$('endpoint').disabled=busy||!!client;
  const diff=paletteDiff(project,client?.snapshot);$('ram-diff').textContent=diff?`${diff.leds}/576 LED entries differ from the last read/verified RAM snapshot (${diff.fields} fields). This is a cached comparison.`:'Connect to compare this project with verified RAM.';
  simulate(project,Number($('layer').value),preferences);
  renderDiagnostics();
}
function edit(next,nextPreferences=preferences,nextExtensions=extensions,link=null,name=projectName) {
  const paletteChanged=JSON.stringify(next)!==JSON.stringify(project),prefsChanged=JSON.stringify(nextPreferences)!==JSON.stringify(preferences);
  if(prefsChanged&&nextExtensions){nextExtensions=structuredClone(nextExtensions);nextExtensions.slots.slots[nextExtensions.slots.active]=['mode','brightness','hue','saturation','speed'].map(key=>nextPreferences[key]);}
  const extChanged=JSON.stringify(nextExtensions)!==JSON.stringify(extensions);
  if(!paletteChanged&&!prefsChanged&&!extChanged&&!link&&name===projectName)return;
  rememberEdit();
  if(name!==projectName){history=[];future=[];projectName=name;presentLink?.select(name);}
  if(link)presentLink?.stage(link);
  const wasApplied=appliedRevision===projectRevision;
  if(paletteChanged)paletteChosen=true;
  const previous=extensions;
  extensions=structuredClone(nextExtensions);if(extChanged){extensionsPending=true;showExtensions(previous);}
  project=next;preferences=structuredClone(nextPreferences);if(prefsChanged){preferencesPending=true;preferencesEdited=true;showPreferences();}
  projectRevision++;modified=true;appliedRevision=paletteChanged?null:wasApplied?projectRevision:null;pendingExport=null;
  if(paletteChanged)autosaveDraft();render();message('Project modified locally. Preview or Apply to update the keyboard.');
}
function download(value, name) {
  const url = URL.createObjectURL(new Blob([JSON.stringify(value, null, 2)], { type: 'application/json' }));
  const anchor = document.createElement('a'); anchor.href = url; anchor.download = name;
  try { anchor.click(); } finally { setTimeout(() => URL.revokeObjectURL(url), 1000); }
}
async function operation(action, disconnectOnError = true) {
  if (busy) return;
  const startedSession = client, generation = connectionGeneration;
  busy = true; render();
  try { if(monitorTask){await monitorTask.catch(()=>{});if(startedSession!==client)return;} await action(); } catch (error) {
    if (disconnectOnError && !(error instanceof SettingsConflict)) {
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
function resetPlatform(platform){
  extensions=undefined;protectedExtensions=undefined;extensionsPending=false;backupExtensions=undefined;backupLink=undefined;
  preferences={mode:8,brightness:20,hue:0,saturation:255,speed:128,zone:0,flags:0,timeout:0};preferencesPending=false;preferencesEdited=false;protectedPreferences=JSON.stringify(preferences);showPreferences();
  projectName='';presentLink?.resetReference();presentLink?.select(projectName);
  project = newProject(platform); projectRevision++; paletteChosen=false; history = []; future=[]; selected.clear(); modified = false; appliedRevision = null; backup = undefined;backupPreferences=undefined;
  pendingExport = null;
  lastDiagnostics = undefined;
  protectedSnapshot = JSON.stringify(project); $('layer').value = '0'; refreshDraft(); refreshLibrary();
}
$('platform').onchange = () => {
  const platform = $('platform').value;
  if (busy || client || !confirmReplacement('Switch firmware profile? Current changes have no confirmed downloaded backup or keyboard Save. A local draft may be recoverable in this browser, but is not a portable backup.')) { $('platform').value = project.platform; return; }
  resetPlatform(platform); render(); message('New offline project for the selected firmware. Use Restore local draft to recover edits for this profile.');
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
$('paint').onclick = () => {if(busy)return; const value=readColor('color');if(selected.size)rememberColor(hex(value));paintSelected('rgb', value);};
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
function travel(from,to,label){
  if(busy||!from.length)return;to.push(historyEntry());if(to.length>30)to.shift();
  const next=from.pop();
  projectName=next.projectName;$('project-name').value=projectName;presentLink?.select(projectName);presentLink?.restore(next.link);
  const paletteChanged=JSON.stringify(next.project)!==JSON.stringify(project);project=next.project;preferences=next.preferences;extensions=next.extensions;extensionsPending=!!extensions && (client?.capability?.advanced ? JSON.stringify(extensions.slots)!==JSON.stringify(client.slotsSnapshot)||JSON.stringify(extensions.system)!==JSON.stringify(client.systemSnapshot) : next.extensionsPending);showExtensions();paletteChosen=next.paletteChosen;preferencesEdited=next.preferencesEdited;preferencesPending=!!client?.capability?.extended ? JSON.stringify(preferences)!==JSON.stringify(client.statusSnapshot?.preferences) : next.preferencesPending;showPreferences();
  projectRevision++;modified=true;appliedRevision=null;pendingExport=null;if(paletteChanged)autosaveDraft();render();message(`${label} restored locally.`);
}
$('undo').onclick=()=>travel(history,future,'Previous project');
$('redo').onclick=()=>travel(future,history,'Next project');
for(const [id,predicate] of [['select-keys',p=>!!p.matrix],['select-under',p=>!p.matrix],['select-left',(p,i)=>i<36],['select-right',(p,i)=>i>=36]])$(id).onclick=()=>{if(busy)return;selected.clear();board.leds.forEach((p,i)=>{if(predicate(p,i))selected.add(i);});render();};
$('copy-leds').onclick=()=>localAction(()=>{clipboard=copySelection(project,Number($('layer').value),selected);render();message(`Copied ${clipboard.length} LEDs, including blink and flags.`);});
$('paste-leds').onclick=()=>localAction(()=>edit(pasteSelection(project,Number($('layer').value),selected,clipboard)));
$('mirror-leds').onclick=()=>localAction(()=>edit(mirrorSelection(project,Number($('layer').value),selected)));
$('gradient').onclick=()=>localAction(()=>{const start=readColor('color'),end=readColor('gradient-end');rememberColor(hex(start));rememberColor(hex(end));edit(gradientSelection(project,Number($('layer').value),selected,start,end,board,$('gradient-axis').value));});
$('project-save').onclick=()=>localAction(()=>{const name=$('project-name').value.trim();const existing=library.list(project.platform).some(entry=>entry.name===name);if(existing&&!globalThis.confirm('Replace this named project in browser storage? The exported files are unchanged.'))return;library.save(name,project,preferences);if(name!==projectName){history=[];future=[];pendingExport=null;}projectName=name;presentLink?.select(name,true);refreshLibrary();$('project-list').value=name;render();message('Named project saved in this browser. Export a file for a portable backup.');});
$('project-open').onclick=()=>localAction(()=>{const entry=library.list(project.platform).find(entry=>entry.name===$('project-list').value);if(!entry)throw new Error('Choose a saved project.');if(!confirmReplacement('Open this saved project and replace current changes? Changing projects clears Undo.'))return;paletteChosen=true;edit(entry.project,entry.preferences??preferences,extensions,null,entry.name);$('project-name').value=entry.name;});
$('project-delete').onclick=()=>localAction(()=>{const name=$('project-list').value;if(!name)return;if(!globalThis.confirm(`Delete saved project ${name} from this browser? The working project stays open.`))return;library.remove(project.platform,name);refreshLibrary();render();});
globalThis.addEventListener?.('keydown',event=>{if(busy||event.altKey||(!event.ctrlKey&&!event.metaKey)||event.target?.isContentEditable||['INPUT','TEXTAREA','SELECT'].includes(event.target?.tagName))return;const key=event.key?.toLowerCase();if(key==='z'||key==='y'){event.preventDefault();if(key==='y'||event.shiftKey)$('redo').onclick();else $('undo').onclick();}});
$('copy-layer').onclick = () => {
  if (busy) return;
  const source = Number($('layer').value), target = Number($('copy-target').value);
  if (source === target) { message('Choose a different destination layer.'); return; }
  const next = structuredClone(project); next.layers[target] = structuredClone(project.layers[source]); edit(next);
  message(`Copied layer ${source} to layer ${target} locally. Undo restores the previous destination.`);
};
$('export').onclick = () => {
  if (busy) return;
  pendingExport = null;
  try {
    download(project, `keyboard-${project.platform}-colors.json`);  pendingExport=captureExport('palette');
    message('Project download started. Check the file in Downloads, then choose Confirm downloaded backup. The warning remains until you confirm.');
  } catch (error) { message(`Could not start the project download: ${error.message}. Your project remains in the editor.`); }
  render();
};
$('confirm-export').onclick = () => {
  if (busy || !matchesExport(pendingExport)) return;
  protectedSnapshot=pendingExport.palette;
  if(pendingExport.rgb!==undefined)protectedPreferences=pendingExport.rgb;
  if(pendingExport.kind==='all'){protectedExtensions=pendingExport.settings;confirmedFull=pendingExport;}
  pendingExport=null; render(); message('Downloaded backup confirmed for this project. Keep the file in a safe location.');
};
$('backup').onclick = () => download(backupExtensions ? {...deviceBundle(backup,backupPreferences,backupExtensions.slots,backupExtensions.system),linkReference:backupLink} : backupPreferences ? profileBundle(backup,backupPreferences) : backup, `keyboard-${backup.platform}-connection-backup.json`);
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
  if(value?.format==='pandakb-device-profile'){
    const bundle=validateDeviceBundle(value,project.platform);const importedLink=value.linkReference==null?null:validateLink(value.linkReference);if(!confirmReplacement('Import all supported settings locally? This includes 5 RGB slots and system/power preferences, but no Vial layout, statistics or pairing.'))return;
    paletteChosen=true;edit(bundle.project,bundle.preferences,{slots:bundle.slots,system:bundle.system},project.platform==='rmk'?importedLink:null);message('Device profile imported locally. Preview and verify each intended section before Save all.');
  } else if(value?.format==='pandakb-rgb-profile'){
    const bundle=validateBundle(value,project.platform);
    if(!confirmReplacement('Import this RGB profile? It replaces the palette and local active RGB preferences; no Vial layout or other RGB slots are included. No USB write occurs until you explicitly apply or preview.'))return;
    paletteChosen=true;edit(bundle.project,bundle.preferences);message(project.platform==='qmk'?'RGB profile imported locally. QMK supports palette operations only; imported RGB preferences are local metadata and will not be written.':'RGB profile imported locally. Apply colors, then Preview preferences on extended firmware to choose its active effect.');
  } else if (value?.format === LEGACY_FORMAT) {
    const inspected = inspectLegacy(value, project.platform);
    if (!globalThis.confirm(`Import the old color file into ${profiles[project.platform].name}?\n\n${inspected.warnings.join('\n')}\n\n${unprotected() ? 'This replaces changes without a confirmed downloaded backup or keyboard Save. ' : ''}Continue only if this file uses the Panda Sofle RGB 72-LED ordering. This edits the local project only; no keyboard settings are changed.`)) return;
    paletteChosen=true;edit(convertLegacy(value, project.platform, { confirmedMap: true }).project);
    message('Legacy palette converted locally. Check every layer and export a new project file before applying.');
  } else {
    const next = validateProject(value, project.platform);
    if (JSON.stringify(next) !== JSON.stringify(project) && !confirmReplacement('Replace the current project with this imported file? Current changes have no confirmed downloaded backup or keyboard Save. This import only edits the local project; Undo is available.')) return;
    paletteChosen=true;edit(next);
  }
}, false);
$('restore-draft').onclick = () => operation(async () => {
  const saved = drafts.load(project.platform);
  if (!saved) { refreshDraft(); return; }
  if (!confirmReplacement('Restore the saved local draft? Current changes have no confirmed downloaded backup or keyboard Save. Undo can restore the current project.')) return;
  drafts.adopt(saved.project); paletteChosen=true; pausedDrafts.delete(project.platform); selected.clear(); edit(saved.project); message('Local draft restored. No keyboard settings were changed. Undo restores the previous project.');
}, false);
$('connect').onclick = () => operation(async () => {
  if (!navigator.hid) throw new Error('WebHID unavailable. Open this page in desktop Chrome or Edge on localhost.');
  const profile = profiles[project.platform];
  const useAuto=autoDetect;autoDetect=false;
  const endpoint=$('endpoint').value;
  const filters=useAuto?Object.values(profiles).flatMap(p=>p.pids.map(productId=>({vendorId:p.vid,productId,usagePage:0xff60,usage:0x61}))):profile.pids.filter(pid=>project.platform!=='rmk'||endpoint==='any'||!endpoint||pid===(endpoint==='receiver'?0x5351:0x5350)).map(productId => ({ vendorId: profile.vid, productId, usagePage: 0xff60, usage: 0x61 }));
  const devices = await navigator.hid.requestDevice({filters});
  if (!devices.length) return;
  const device = devices[0];
  const detected=useAuto?Object.keys(profiles).find(key=>profiles[key].vid===device.vendorId&&profiles[key].pids.includes(device.productId)):project.platform;
  if(!detected)throw new Error('Unsupported USB identity.');
  const switching=detected!==project.platform;
  if(switching&&!confirmReplacement('Detected another firmware platform. Switch to it and read the keyboard? Local changes can be exported first.'))return;
  const generation = ++connectionGeneration;
  openingDevice = device;
  let candidate;
  const requireCurrentConnection = () => {
    if (openingDevice !== device || connectionGeneration !== generation) throw new Error('USB disconnected while connecting. Reconnect and read the keyboard.');
  };
  try {
    await device.open(); requireCurrentConnection();
    candidate = new Colors(new Transport(device), detected);
    message('Checking keyboard identity and reading all layers…');
    const snapshot = await candidate.identify(); requireCurrentConnection();
    if(switching){$('platform').value=detected;resetPlatform(detected);}
    if(!candidate.capability?.link)presentLink?.resetReference();
    backupLink=candidate.linkSettings?.slice();
    backupExtensions=candidate.capability?.advanced?{slots:structuredClone(candidate.slotsSnapshot),system:[...candidate.systemSnapshot]}:undefined;
    if(backup){history=[];future=[];}
    else for(const entry of [...history,...future]){
      if(!entry.extensions&&backupExtensions){
        entry.extensions=structuredClone(backupExtensions);
        if(!entry.preferencesEdited&&!entry.preferencesPending)entry.preferences=structuredClone(candidate.statusSnapshot.preferences);
        else alignSlot(entry.extensions,entry.preferences);
      }
    }
    pendingExport=confirmedFull=null;
    adoptSettings(candidate);
    backup = snapshot; backupPreferences=candidate.statusSnapshot ? structuredClone(candidate.statusSnapshot.preferences) : undefined;client = candidate;

    // Keep an edited offline project. An untouched project adopts the keyboard snapshot.
    if (!paletteChosen) { for(const entry of [...history,...future])if(!entry.paletteChosen)entry.project=structuredClone(backup);project = structuredClone(backup); projectRevision++; protectedSnapshot = JSON.stringify(project); pendingExport = null; }
    appliedRevision = candidate.capability?.link && JSON.stringify(project)===JSON.stringify(snapshot) ? projectRevision : null; message('Connected. Export the connection backup before applying this project.');
  } catch (error) {
    if (candidate) lastDiagnostics = candidate.getDiagnostics?.();
    await device.close().catch(() => {}); throw error;
  } finally { if (openingDevice === device) openingDevice = undefined; }
});
$('detect').onclick=()=>{autoDetect=true;return $('connect').onclick();};
$('disconnect').onclick = () => operation(async () => { lastDiagnostics = client.getDiagnostics?.(); await client.transport.device.close(); client = undefined; appliedRevision = null; message('Disconnected. Project remains available offline.'); });
function sendProject(method) { return operation(async () => {
  const session = client, revision = projectRevision, snapshot = structuredClone(project);
  const diff=paletteDiff(snapshot,session.snapshot);if(diff?.leds>144&&!globalThis.confirm(`This will change ${diff.leds}/576 LED entries across the palette. Continue with the RAM update?`))return;
  appliedRevision = null;
  message(method === 'preview' ? 'Previewing and checking changed blocks…' : 'Applying and reading back all palettes…');
  await session[method](snapshot, (n, total) => message(`${method === 'preview' ? 'Previewing' : 'Applying'} layer ${n}/${total}…`));
  if (client !== session || projectRevision !== revision) throw new Error(`Project or connection changed during ${method === 'preview' ? 'Preview' : 'Apply'}. Reconnect and verify again.`);
  if(!preferencesPending){preferences={...preferences,mode:8};if(extensions){extensions=structuredClone(extensions);extensions.slots.slots[extensions.slots.active][0]=8;showExtensions();}showPreferences();}
  appliedRevision = revision; message(method === 'preview' ? 'Preview checked the changed blocks. Save verifies the complete palette before storing it.' : 'Complete live palette verified. Save verifies it again before storing it.');
}); }
for(const key of Object.keys(preferences))$(`pref-${key}`).onchange=()=>localAction(()=>edit(project,readPreferences()));
$('preview-preferences').onclick=()=>{
 if($('preview-preferences').disabled)return;
 let next;try{next=readPreferences();}catch(error){message(error.message);return;}
 return operation(async()=>{const session=client;const status=await session.previewPreferences(next);if(client!==session)throw new Error('Connection changed during RGB preview.');preferences=structuredClone(status.preferences);preferencesPending=false;
 if(session.capability?.advanced&&JSON.stringify(extensions?.slots)===JSON.stringify(session.slotsSnapshot)&&JSON.stringify(extensions?.system)===JSON.stringify(session.systemSnapshot))extensionsPending=false;
 if(JSON.stringify(project)===JSON.stringify(session.snapshot))appliedRevision=projectRevision;
 showPreferences();message('RGB preferences previewed against the verified RAM palette without switching effects. Save verifies and persists both.');});
};
$('refresh-status').onclick=()=>operation(async()=>{const c=client;await c.refreshStatus();if(client!==c)return;adoptSettings(c);message('Firmware status refreshed.');});
$('export-profile').onclick=()=>localAction(()=>{const bundle=profileBundle(project,readPreferences());pendingExport=null;download(bundle,`keyboard-${project.platform}-rgb-profile.json`);pendingExport=captureExport('rgb');render();message('RGB profile download started. Confirm downloaded backup after checking the file. Vial layouts and other RGB slots are excluded.');});
$('preview-device').onclick=()=>operation(async()=>{const session=client;const actual=await session.previewExtensions(extensions.slots,extensions.system,preferences);if(client!==session)throw new Error('Connection changed.');extensions={slots:actual.slots,system:actual.system};extensionsPending=false;preferences=structuredClone(actual.status.preferences);preferencesPending=false;preferencesEdited=true;showPreferences();showExtensions();if(JSON.stringify(project)===JSON.stringify(session.snapshot))appliedRevision=projectRevision;message('Device settings previewed and read back in RAM. Save all is a separate action.');});
$('save-all').onclick=()=>saveSettings(false);
$('prepare-legacy').onclick=()=>saveSettings(true);
function saveSettings(legacy){
 if(legacy&&($('prepare-legacy').disabled||!matchesExport(confirmedFull)))return;
 const warning=document.documentElement?.lang==='ru'?'Сохранить настройки для RC9.26? Сохраните раскладку Vial отдельно. После успеха сразу установите RC9.26. Повторное полное сохранение отменяет подготовку.':'Prepare settings for RC9.26? Back up Vial separately. Install RC9.26 immediately after success. Another full save cancels preparation.';
 if($('save-all').disabled||busy||!client?.capability?.advanced||!extensions)return;if(!globalThis.confirm(legacy?warning+(client.capability.effects?(document.documentElement?.lang==='ru'?' Новые эффекты заменятся на Per-key (8).':' New effects will become Per-key (8).'):''):'Save ALL current RGB slots, colors, link, system/power settings and current typing statistics to flash? This excludes Vial layout and Bluetooth bonds.'))return;return operation(async()=>{if(extensionsPending||preferencesPending||appliedRevision!==projectRevision)throw new Error('Preview and verify all edited sections first.');const session=client;await session.saveAll(project,preferences,extensions.slots,extensions.system,...(legacy?[true]:[]));if(client!==session)throw new Error('Connection changed.');protectedSnapshot=JSON.stringify(project);protectedPreferences=JSON.stringify(preferences);protectedExtensions=JSON.stringify(extensions);pendingExport=null;session.linkSaved=true;preferencesEdited=false;message(legacy?'RC9.26 ready. Install now without another save.':'All supported settings acknowledged. Verify after power cycling.');});};
$('export-device').onclick=()=>localAction(()=>{if(!extensions)return;pendingExport=null;download({...deviceBundle(project,preferences,extensions.slots,extensions.system),linkReference:project.platform==='rmk'?presentLink?.export():undefined},`keyboard-${project.platform}-all-settings.json`);pendingExport=captureExport('all');render();message('All-settings backup download started. Confirm downloaded backup after checking the file. It excludes Vial layout, statistics and pairing.');});
$('apply').onclick = () => sendProject('apply');
$('preview').onclick = () => sendProject('preview');
$('save').onclick = () => {if($('save').disabled)return;return operation(async () => {
  if (preferencesPending && client?.capability?.extended) throw new Error('Preview the edited RGB preferences before saving.');
  if (appliedRevision !== projectRevision) throw new Error('Apply and verify this project revision before saving.');
  const session = client, revision = projectRevision, snapshot = structuredClone(project);
  message('Verifying every layer and saving…'); await session.save(snapshot,structuredClone(preferences),session.capability?.advanced?extensions?.slots:undefined);
  if (client !== session || projectRevision !== revision) throw new Error('Project or connection changed during Save. Reconnect and verify again.');
  if(client.capability?.advanced&&extensions&&client.slotsSnapshot){let old={};try{old=JSON.parse(protectedExtensions??'{}');}catch{}protectedExtensions=JSON.stringify({slots:structuredClone(client.slotsSnapshot),system:old.system});}
  protectedSnapshot = JSON.stringify(snapshot); if(client.capability?.extended&&!preferencesPending)protectedPreferences=JSON.stringify(preferences); pendingExport = null; message('Firmware acknowledged Save. Confirm persistence after a power cycle.');
});};
navigator.hid?.addEventListener('disconnect', event => {
  if (openingDevice === event.device) {
    openingDevice = undefined; connectionGeneration++;
    message('USB disconnected while connecting. Reconnect and read the keyboard.'); render();
  }
  if (client?.transport.device === event.device) { lastDiagnostics = client.getDiagnostics?.(); client = undefined; appliedRevision = null; message('USB disconnected. Reconnect and read the keyboard.'); render(); }
});
globalThis.addEventListener?.('beforeunload', event => { if (unprotected()) { event.preventDefault(); event.returnValue = ''; } });
refreshDraft();
refreshLibrary();
showPreferences();
for(const id of [...Object.keys(preferences).map(k=>'pref-'+k),'slot-edit','slot-active','slot-mode','slot-brightness','slot-hue','slot-saturation','slot-speed',...Array.from({length:28},(_,i)=>'sys-'+i)]){
  const field=$(id),change=field.onchange;
  field.oninput=()=>{if(settingsMatchForm())render();else guardSettings();};
  field.onchange=()=>{const revision=projectRevision;change();if(revision===projectRevision)render();};
}
for(const id of settingsActions){
  const button=$(id),action=button.onclick;
  button.onclick=()=>{if(settingsMatchForm())return action();guardSettings();};
}
render();

// Preserve drafts and focus ownership by keeping the same controls mounted.
if(document.querySelectorAll){
 const tabs=[...document.querySelectorAll('[role=tab]')];
 function selectTab(next){
  for(const tab of tabs){
   const active=tab===next;
   tab.tabIndex=active?0:-1;
   tab.setAttribute('aria-selected',String(active));
   $(tab.getAttribute('aria-controls')).hidden=!active;
  }
  $('save').hidden=!['tab-keys','tab-effects'].includes(next.id);
  const sim=$('simulator').querySelector('details');
  if(sim)sim.open=next.id==='tab-effects';
  const link=$('link-panel');
  if(link)link.open=next.id==='tab-link';
 }
 tabs.forEach((tab,i)=>{
  tab.onclick=()=>selectTab(tab);
  tab.onkeydown=e=>{
   const index=({ArrowRight:(i+1)%tabs.length,ArrowLeft:(i+tabs.length-1)%tabs.length,Home:0,End:tabs.length-1})[e.key];
   if(index===undefined)return;
   e.preventDefault();selectTab(tabs[index]);tabs[index].focus();
  };
 });
}
$('editor-main').inert=false;

$('language').onchange=()=>{try{localStorage.setItem('pandakb-colors:language',$('language').value);}catch{}applyLanguage($('language').value);presentLink?.(client,busy);};
try{const lang=localStorage.getItem('pandakb-colors:language');$('language').value=lang==='ru'?'ru':'en';}catch{$('language').value='en';}applyLanguage($('language').value);
