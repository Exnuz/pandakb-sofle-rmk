// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
import {validateLink,decodeLink,decodeDisplay,encodeDisplay} from './link.mjs';
import {validateSlots,validateSystem} from './extended.mjs';
export const profiles = {
  qmk: { name: 'RP2040 / QMK COLORS RC1.1+', vid: 0xfc32, pids: [0x0287], uid: '05cd9f8af4dfdeb2', map: 'pandakb-sofle-rgb-72-v1' },
  rmk: { name: 'nRF52840 / RMK UI RC8.1+', vid: 0x4c4b, pids: [0x5350, 0x5351], uid: '50534c524d4b5332', map: 'pandakb-sofle-rgb-72-v1' },
};

export function newProject(platform) {
  if (!profiles[platform]) throw new Error('Unknown platform');
  return { format: 'pandakb-colors', version: 1, platform, ledMap: profiles[platform].map,
    layers: Array.from({ length: 8 }, () => Array.from({ length: 72 }, () => ({ rgb: [32, 32, 32], blink: [0, 0, 0], flags: 0 }))) };
}

export function validateProject(value, platform = value?.platform) {
  if (!profiles[platform] || value?.platform !== platform || value.format !== 'pandakb-colors' || value.version !== 1 || value.ledMap !== profiles[platform].map) throw new Error('Incompatible project format, platform or LED map');
  if (!Array.isArray(value.layers) || value.layers.length !== 8) throw new Error('Expected 8 layers');
  for (const layer of value.layers) {
    if (!Array.isArray(layer) || layer.length !== 72) throw new Error('Expected 72 LEDs per layer');
    for (const led of layer) {
      for (const key of ['rgb', 'blink']) {
        if (!Array.isArray(led?.[key]) || led[key].length !== 3 || !led[key].every(n => Number.isInteger(n) && n >= 0 && n <= 255)) throw new Error('Invalid RGB triplet');
      }
      if (!Number.isInteger(led.flags) || led.flags < 0 || led.flags > 15) throw new Error('Invalid LED flags');
    }
  }
  const project = newProject(platform);
  project.layers = value.layers.map(layer => layer.map(led => ({ rgb: [...led.rgb], blink: [...led.blink], flags: led.flags })));
  return project;
}

export function layerDigest(layer) {
  return crc32([...layer.flatMap(led=>led.rgb),...layer.flatMap(led=>led.blink),...layer.map(led=>led.flags)]);
}
function crc32(data){
  let crc=0xffffffff;
  for(const byte of data) {
    crc^=byte;for(let bit=0;bit<8;bit++)crc=(crc>>>1)^((crc&1)?0xedb88320:0);
  }
  return (crc^0xffffffff)>>>0;
}
const u32=(bytes,offset)=>new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength).getUint32(offset,true);
const clock = () => globalThis.performance?.now() ?? Date.now();
const sameProject = (left, right) => JSON.stringify(left) === JSON.stringify(right);
const endpointRole = device => device.vendorId === profiles.qmk.vid && profiles.qmk.pids.includes(device.productId)
  ? 'hardware-handed-qmk'
  : device.vendorId === profiles.rmk.vid && device.productId === 0x5350 ? 'left-central'
    : device.vendorId === profiles.rmk.vid && device.productId === 0x5351 ? 'receiver' : 'unknown';

export class Transport {
  constructor(device, timeout = 2500, now = clock) {
    this.device = device;
    this.timeout = timeout;
    this.tail = Promise.resolve();
    this.now = now;
    this.started = now();
    this.samples = [];
    this.measurements = { requests: 0, successes: 0, timeouts: 0, rejections: 0, sendErrors: 0, ignoredReplies: 0, pending: 0 };
  }
  exchange(bytes, match, timeout = this.timeout) {
    if (bytes.length > 32) return Promise.reject(new Error('Report too large'));
    // Capture queued arguments now; callers cannot alter a later request.
    const captured = Array.from(bytes);
    this.measurements.pending++;
    const operation = this.tail.then(() => this.request(captured, match, timeout)).then(
      reply => { this.measurements.pending--; return reply; },
      error => { this.measurements.pending--; throw error; },
    );
    this.tail = operation.catch(() => {});
    return operation;
  }
  getDiagnostics() {
    const samples = [...this.samples].sort((a, b) => a - b), length = samples.length;
    const median = length ? (samples[Math.floor((length - 1) / 2)] + samples[Math.floor(length / 2)]) / 2 : null;
    return { ...this.measurements, sessionElapsedMs: Math.max(0, this.now() - this.started), rttSamples: length,
      rttMedianMs: median, rttP95Ms: length ? samples[Math.ceil(length * 0.95) - 1] : null };
  }
  request(bytes, match, timeout) {
    const report = new Uint8Array(32); report.set(bytes);
    this.measurements.requests++;
    const started = this.now();
    return new Promise((resolve, reject) => {
      let settled = false;
      const cleanup = () => { clearTimeout(timer); this.device.removeEventListener('inputreport', receive); };
      const fail = (error, counter) => {
        if (settled) return;
        settled = true; cleanup(); this.measurements[counter]++; reject(error);
      };
      const receive = event => {
        const reply = new Uint8Array(event.data.buffer, event.data.byteOffset, event.data.byteLength);
        if (reply.length !== 32) { this.measurements.ignoredReplies++; return; }
        if (reply[0] === 255) {
          // Errors echo the complete request except its command byte. A
          // same-header error for older write data must not reject this write.
          if (report.every((value, index) => index === 0 || reply[index] === value)) {
            fail([0xbd,0xbe,0xbf].includes(report[1]) ? new SettingsConflict('Preview rejected. Refresh settings and check for other edits.') : new Error('Firmware rejected request. Close Vial and reconnect before retrying.'), 'rejections');
          } else this.measurements.ignoredReplies++;
          return;
        }
        if (!match(reply)) { this.measurements.ignoredReplies++; return; }
        if (settled) return;
        settled = true; cleanup(); this.measurements.successes++;
        this.samples.push(Math.max(0, this.now() - started));
        if (this.samples.length > 64) this.samples.shift();
        resolve(reply.slice());
      };
      const timer = setTimeout(() => fail(new Error('HID timeout. Close Vial and reconnect.'), 'timeouts'), timeout);
      this.device.addEventListener('inputreport', receive);
      Promise.resolve().then(() => this.device.sendReport(0, report)).catch(error => fail(error, 'sendErrors'));
    });
  }
}

// A block describes one wire write and its corresponding readback. QMK A8
// writes a single flag in byte 4; RMK writes a counted flag chunk in byte 5+.
export function changedBlocks(project, baseline, platform) {
  const blocks = [];
  for (let layer = 0; layer < 8; layer++) {
    for (const [command, readCommand, key, width, size] of [[0xa5, 0xa7, 'rgb', 3, 9], [0xaa, 0xab, 'blink', 3, 9], [0xa8, 0xa9, 'flags', 1, platform === 'rmk' ? 27 : 1]]) {
      for (let offset = 0; offset < 72; offset += size) {
        const values = project.layers[layer].slice(offset, offset + size).flatMap(led => led[key]);
        const old = baseline.layers[layer].slice(offset, offset + size).flatMap(led => led[key]);
        if (values.some((value, index) => value !== old[index])) {
          blocks.push({ command, readCommand, layer, offset, count: values.length / width, values });
        }
      }
    }
  }
  return blocks;
}

export class SettingsConflict extends Error {}
export class Colors {
  constructor(transport, platform) {
    this.transport = transport;
    this.platform = platform;
    this.verified = false;
    this.snapshot = undefined;
    this.appliedSnapshot = undefined;
    this.capability = null;
    this.statusSnapshot = null;
    this.colorTargetRole = null;
    this.activated = false;
    this.busy = false;
    this.lastOperation = null;
  }
  getDiagnostics() {
    const device = this.transport.device;
    return { schemaVersion: 1, platform: this.platform,
      link:this.linkStats?{...structuredClone(this.linkStats),settings:[...this.linkSettings]}:null,
      usb: { vendorId: device.vendorId, productId: device.productId },
      usbEndpointRole: endpointRole(device), colorTargetRole: this.colorTargetRole,
      firmwareStatus: this.statusSnapshot ? {versions:{...this.statusSnapshot.versions},rightSync:this.statusSnapshot.rightSync,profile:this.statusSnapshot.profile,activeLayer:this.statusSnapshot.activeLayer,revision:this.statusSnapshot.revision,batteries:{...this.statusSnapshot.batteries},flashFault:this.statusSnapshot.flashFault,reconnects:this.statusSnapshot.reconnects,retries:this.statusSnapshot.retries,splitLink:this.statusSnapshot.splitLink ? {...this.statusSnapshot.splitLink} : null} : null,
      capability: this.capability ? { ...this.capability } : null,
      verified: this.verified,
      canSave: !this.busy && this.verified && !!this.appliedSnapshot && sameProject(this.snapshot, this.appliedSnapshot),
      lastOperation: this.lastOperation ? { ...this.lastOperation } : null,
      transport: this.transport.getDiagnostics() };
  }
  invalidate() {
    this.verified = false;
    this.snapshot = undefined;
    this.appliedSnapshot = undefined;
    this.activated = false;
  }
  async operation(name, verification, action) {
    // Serialize whole palette operations, not just individual HID packets.
    // A competing caller must retry explicitly; no writes are auto-retried.
    if (this.busy) throw new Error('Another palette operation is in progress. Wait for it to finish.');
    this.busy = true;
    const started = clock();
    this.lastOperation = { name, status: 'running', verification, elapsedMs: 0, changedBlocks: 0 };
    try {
      // LEFT can be reached directly or through the receiver. Both share
      // the same lock, including reads (HID replies are broadcast).
      const locks=globalThis.navigator?.locks;
      if(globalThis.navigator?.hid&&!locks)throw new SettingsConflict('Web Locks unavailable. Open Colors on localhost in Chrome or Edge.');
      const value=locks?await locks.request('pandakb-colors-hid',{ifAvailable:true},lock=>{
        if(!lock)throw new SettingsConflict('Another Colors tab is using USB. Wait for it to finish.');
        return action();
      }):await action();
      this.lastOperation.status = 'success';
      return value;
    } catch (error) {
      if (!(error instanceof SettingsConflict)) this.invalidate();
      this.lastOperation.status = 'failed';
      throw error;
    } finally {
      this.lastOperation.elapsedMs = Math.max(0, clock() - started);
      this.busy = false;
    }
  }
  async identify() {
    return this.operation('identify', 'full-palette', async () => {
      this.invalidate(); this.capability = null; this.statusSnapshot = null; this.colorTargetRole = null;
      const profile = profiles[this.platform], device = this.transport.device;
      if (!profile || device.vendorId !== profile.vid || !profile.pids.includes(device.productId)) throw new Error('USB identity does not match selected platform');
      if (!device.collections.some(c => c.usagePage === 0xff60 && c.usage === 0x61)) throw new Error('Color HID interface missing');
      const identity = await this.transport.exchange([0xfe, 0], r => r[0] >= 1 && r[0] <= 9 && r[1] === 0 && r[2] === 0 && r[3] === 0);
      const uid = Array.from(identity.slice(4, 12), n => n.toString(16).padStart(2, '0')).join('');
      if (uid !== profile.uid) throw new Error('Unsupported Vial keyboard UID');
      const layers = await this.transport.exchange([0x11], r => r[0] === 0x11);
      if (layers[1] !== 8) throw new Error('Expected 8 firmware layers');
      const capability = await this.transport.exchange([2, 0xac], r => r[0] === 2 && r[1] === 0xac);
      const expected = [80, 67, 79, 76, 1, this.platform === 'qmk' ? 1 : 2, this.platform === 'qmk' ? 0 : 1, 8, 72, 1];
      if (!expected.every((v, i) => capability[i + 2] === v)) throw new Error('Firmware needs color capabilities v1. Install the matching supported firmware.');
      this.colorTargetRole = capability[8] === 0 ? 'hardware-handed-qmk' : 'left-central';
      this.capability = { version: 1, layers: 8, ledsPerLayer: 72, ledMap: profile.map, flagWrite: this.platform === 'qmk' ? 'single' : 'chunked' };
      if (this.platform === 'rmk' && capability[12] === 0x99 && capability[13] === 1) {this.capability.extended = 1;if(capability[14]===1)this.capability.advanced=1;}
      if(this.capability.advanced && capability[18]===17)this.capability.effects=17;
      if(this.capability.advanced && capability[17]===1)this.capability.guarded=true;
      if(this.capability.advanced && capability[15]===1)this.capability.link=capability[16]===1?2:1;
      this.linkSettings=null;this.linkStats=null;this.linkUnsaved=false;this.linkEdited=false;
      const snapshot = await this.readPalette();
      if(this.capability.extended)await this.readCoherentSettings(snapshot);
      if(this.capability.link)await this.metricsRequest();
      this.snapshot = structuredClone(snapshot);
      this.verified = true;
      this.acceptSettings();
      return snapshot;
    });
  }
  chunk(command, layer, offset, count, data = []) {
    const bytes = [2, command, layer, offset, count, ...data];
    if ([0xa5, 0xaa, 0xa8].includes(command)) return this.transport.exchange(bytes, echoOf(bytes));
    return this.transport.exchange(bytes, r => r[0] === 2 && r[1] === command && r[2] === layer && r[3] === offset && r[4] === count);
  }
  async readPalette(progress = () => {}) {
    const project = newProject(this.platform);
    for (let layer = 0; layer < 8; layer++) {
      for (const [command, key, width, size] of [[0xa7, 'rgb', 3, 9], [0xab, 'blink', 3, 9], [0xa9, 'flags', 1, 27]]) {
        for (let offset = 0; offset < 72; offset += size) {
          const count = Math.min(size, 72 - offset), reply = await this.chunk(command, layer, offset, count);
          for (let i = 0; i < count; i++) project.layers[layer][offset + i][key] = width === 1 ? reply[5 + i] : Array.from(reply.slice(5 + i * 3, 8 + i * 3));
        }
      }
      progress(layer + 1, 8);
    }
    return validateProject(project, this.platform);
  }
  async read(progress = () => {}) {
    return this.operation('read', 'full-palette', async () => {
      const snapshot = await this.readPalette(progress);
      this.snapshot = structuredClone(snapshot);
      this.appliedSnapshot = undefined;
      return snapshot;
    });
  }
  requireBaseline() {
    if (!this.verified || !this.snapshot) throw new Error('Identify and read the device first');
  }
  async prepareBlocks(project) {
    this.requireBaseline();
    const blocks=changedBlocks(project,this.snapshot,this.platform);
    const conflict=()=>new SettingsConflict('Palette changed on the keyboard. Export local edits and reconnect before applying.');
    if(this.capability?.extended){
      // A status refresh can adopt settings, never the palette. Compare all
      // layers at one live revision even after a reset reuses the same number.
      await this.checkSettings();
      await this.verifyPalette(this.snapshot,this.statusSnapshot.revision);
    }else{
      // Legacy devices have no revision. Check every affected byte before
      // writing anything, including adjacent LEDs in a shared block.
      // A9 can read 27 flags even though QMK A8 writes one at a time.
      const checked=new Set();
      for(const block of blocks){
        const {readCommand,layer}=block;
        let {offset,count}=block;
        if(readCommand===0xa9&&this.platform==='qmk'){
          offset-=offset%27;
          const address=layer*72+offset;
          if(checked.has(address))continue;
          checked.add(address);
          count=Math.min(27,72-offset);
        }
        const reply=await this.chunk(readCommand,layer,offset,count);
        const key=readCommand===0xa7?'rgb':readCommand===0xab?'blink':'flags';
        const expected=this.snapshot.layers[layer].slice(offset,offset+count).flatMap(led=>led[key]);
        if(expected.some((v,i)=>v!==reply[5+i]))throw conflict();
      }
    }
    return blocks;
  }
  async writeBlock(block) {
    if (this.platform === 'qmk' && block.command === 0xa8) {
      const bytes = [2, 0xa8, block.layer, block.offset, block.values[0]];
      await this.transport.exchange(bytes, echoOf(bytes));
    } else await this.chunk(block.command, block.layer, block.offset, block.count, block.values);
  }
  acceptSettings(){
    this.baseline=structuredClone({slots:this.slotsSnapshot,system:this.systemSnapshot,preferences:this.statusSnapshot?.preferences});
  }
  async checkSettings(){
    const before=this.baseline;
    if(this.capability.advanced)await this.extensionsRequest();
    const status=await this.statusRequest();
    if(!before || !sameProject(before.preferences,status.preferences) ||
        (this.capability.advanced && (this.slotsRevision!==status.revision ||
         !sameProject(before.system,this.systemSnapshot) || !sameProject(before.slots,this.slotsSnapshot)))) {
      throw new SettingsConflict('Settings changed on the keyboard. Refresh status and review before previewing.');
    }
  }
  async activate() {
    await this.transport.exchange([2, 0xa4], r => r[0] === 2 && r[1] === 0xa4);
    this.activated = true;
  }
  async activateChecked(project){
    if(this.capability?.guarded){
      this.snapshot=structuredClone(project);
      await this.checkSettings();
      const prefs={...this.baseline.preferences,mode:8};
      await this.guardedPreview(Object.values(prefs));
      const slots=structuredClone(this.baseline.slots);
      slots.slots[slots.active][0]=8;
      await this.extensionsRequest();
      const status=await this.statusRequest();
      if(this.slotsRevision!==status.revision||!sameProject(status.preferences,prefs)||
         !sameProject(this.slotsSnapshot,slots)||!sameProject(this.systemSnapshot,this.baseline.system)){
        throw new SettingsConflict('Settings changed during activation. Refresh and review.');
      }
      this.activated=true;
      this.acceptSettings();
      return;
    }
    await this.activate();
    if(this.capability?.advanced)await this.extensionsRequest();
    if(this.capability?.extended){await this.statusRequest();this.acceptSettings();}
  }
  async apply(value, progress = () => {}) {
    const project = validateProject(value, this.platform);
    return this.operation('apply', 'full-palette', async () => {
      const blocks = await this.prepareBlocks(project);
      this.lastOperation.changedBlocks = blocks.length;
      this.appliedSnapshot = undefined;
      for (let layer = 0; layer < 8; layer++) {
        for (const block of blocks.filter(block => block.layer === layer)) await this.writeBlock(block);
        progress(layer + 1, 8);
      }
      const actual = await this.readPalette();
      if (!sameProject(actual, project)) throw new Error('Live readback mismatch. Reconnect and read the keyboard.');
      await this.activateChecked(project);
      this.snapshot = structuredClone(actual);
      this.appliedSnapshot = structuredClone(actual);
    });
  }
  async preview(value, progress = () => {}) {
    const project = validateProject(value, this.platform);
    return this.operation('preview', 'changed-blocks', async () => {
      const blocks = await this.prepareBlocks(project);
      this.lastOperation.changedBlocks = blocks.length;
      this.appliedSnapshot = undefined;
      for (let layer = 0; layer < 8; layer++) {
        for (const block of blocks.filter(block => block.layer === layer)) {
          await this.writeBlock(block);
          const reply = await this.chunk(block.readCommand, block.layer, block.offset, block.count);
          if (!block.values.every((value, index) => reply[5 + index] === value)) {
            throw new Error('Preview readback mismatch. Reconnect and read the keyboard.');
          }
        }
        progress(layer + 1, 8);
      }
      // Physical RGB controls and Vial can change the effect independently.
      // Activation is one request even when the palette itself is unchanged.
      await this.activateChecked(project);
      this.snapshot = structuredClone(project);
      this.appliedSnapshot = structuredClone(project);
    });
  }
  async statusRequest() {
    if (!this.capability?.extended) throw new Error('Firmware status and RGB preferences require extended nRF protocol support.');
    const r=await this.transport.exchange([2,0xad],r=>r[0]===2&&r[1]===0xad);
    const preferences={mode:r[9],brightness:r[10],hue:r[11],saturation:r[12],speed:r[13],zone:r[14],flags:r[15],timeout:r[16]};
    const limits={mode:16,brightness:100,hue:255,saturation:255,speed:255,zone:2,flags:3,timeout:3};
    for(const [key,max] of Object.entries(limits))if(preferences[key]>max)throw new Error('Firmware returned invalid RGB preferences.');
    if(r[8]>3||r[17]>4||r[18]>7)throw new Error('Firmware returned invalid status.');
    this.statusSnapshot={versions:{left:r[2]|r[3]<<8,right:r[4]|r[5]<<8,receiver:r[6]|r[7]<<8},rightSync:r[8],preferences,profile:r[17],activeLayer:r[18],revision:u32(r,19),batteries:{left:this.capability.advanced?r[23]:255,right:this.capability.advanced?r[24]:255},flashFault:this.capability.advanced?r[25]:null,reconnects:this.capability.advanced?r[26]:null,retries:this.capability.advanced?r[27]:null,
      splitLink:this.capability.advanced && r[28]===1 && (r[2]|r[3]<<8)>=0x090e
        ? {ble:!!(r[29]&1),trrs:!!(r[29]&2),wireFirstPresses:r[30]|r[31]<<8} : null};
    return structuredClone(this.statusSnapshot);
  }
  async linkRequest(){
    if(!this.capability?.link)throw new Error('Requires RC9.20');
    const r=await this.transport.exchange([2,0xb6],r=>r[0]===2&&r[1]===0xb6);
    const values=Array.from(r.slice(2,13));
    if(r[16]===49)values.push(...decodeDisplay(r[17]|r[18]<<8));
    return {values:validateLink(values),revision:r[13]|r[14]<<8,ready:r[15]===1};
  }
  async metricsRequest(){
    const read=cmd=>this.transport.exchange([2,cmd],r=>r[0]===2&&r[1]===cmd);
    const metrics=await read(0xb8), faults=await read(0xb9);
    this.linkStats=decodeLink(metrics,faults);
    if(this.linkSettings?.length===19){
      const p=await this.transport.exchange([2,0xba,253],r=>r[0]===2&&r[1]===0xba&&r[2]===253&&r[3]===49);
      const n=i=>p[i]|p[i+1]<<8;
      this.linkStats.live={depth:p[4],repairs:u32(p,5),switches:u32(p,9),maxWire:n(13),maxBle:n(15),ble:n(17),gaps:u32(p,19)};
      if(p[23]===53){
        const ms=i=>n(i)===65535?null:n(i);
        if(p[31]===57){
          const q=await this.transport.exchange([2,0xba,252],r=>r[0]===2&&r[1]===0xba&&r[2]===252&&r[3]===57);
          const counts=i=>({rx:q[i]|q[i+1]<<8,tx:q[i+2]|q[i+3]<<8});
          this.linkStats.paths={ble:!!(q[4]&1),trrs:!!(q[4]&2),last:q[5]===2?'TRRS':q[5]===1?'BLE':null,
            left:counts(6),right:q[10]===1?counts(11):null};
        }
        this.linkStats.display={fps:p[24]===255?null:p[24],ageMs:ms(25),initialSyncMs:ms(27),overflows:n(29)};
      }
    }
    if(faults[26]===1){
      const p=await this.transport.exchange([2,0xba,254],r=>r[0]===2&&r[1]===0xba&&r[2]===254);
      this.linkStats.frames=Object.fromEntries(['physical','accepted','duplicate','rejected','fallback','errors','pending'].map((k,i)=>[k,u32(p,3+i*4)]));
    }
  }
  async activity(sync=false,date=new Date()){
    return this.operation('activity','read',async()=>{
      this.requireBaseline();
      if(this.capability?.link!==2)throw new Error('Requires RC9.26');
      if(sync){
        const d=Math.floor(Date.UTC(date.getFullYear(),date.getMonth(),date.getDate())/86400000);
        const sec=date.getHours()*3600+date.getMinutes()*60+date.getSeconds();
        if(!(d>=1&&d<=65534))throw new Error('Check computer date');
        const b=[2,187,...[d,sec].flatMap(x=>[x&255,x>>8&255,x>>16&255,0])];
        await this.transport.exchange(b,echoOf(b));
      }
      for(let attempt=0;attempt<3;attempt++){
      let generation=0;
      const result={days:[],heat:[],errors:[],synced:false};
      for(let i=0;i<13;i++){
        const r=await this.transport.exchange([2,186,i],r=>r[0]===2&&r[1]===186&&r[2]===i);
        if(i && generation && generation!==(r[30]|r[31]<<8))break;
        if(i===0){
          generation=r[27]|r[28]<<8;
          for(let j=3;j<27;j+=3)if(r[j])result.errors.push({code:r[j],age:r[j+1]|r[j+2]<<8});
        }else if(i<=2){
          result.synced=r[3]===1;
          for(let j=4;j<30;j+=13){
            const day=r[j]|r[j+1]<<8;
            if(day)result.days.push({date:new Date(day*86400000).toISOString().slice(0,10),chars:u32(r,j+2),seconds:u32(r,j+6)&0xffffff,peak:r[j+9]|r[j+10]<<8,presses:r[j+11]|r[j+12]<<8});
          }
        }else for(let j=4;j<28;j+=4)result.heat.push(u32(r,j));
      }
      if(result.heat.length===60)return result;
      }
      throw new SettingsConflict('Activity changed during transfer. Read again.');
    });
  }
  async refreshLinkSettings(){
    const link=await this.linkRequest();
    if(!link.ready)return;
    if(!sameProject(link.values,this.linkSettings)){
      this.linkSettings=link.values;
      this.linkChanged=true;
    }
  }
  async readLink(){
    return this.operation('link-status','read',async()=>{
      this.requireBaseline();if(!this.capability?.link)throw new Error('Requires RC9.20');
      await this.statusRequest();await this.refreshLinkSettings();await this.metricsRequest();
    });
  }
  async resetPeak(){
    if(this.linkSettings?.length!==19)throw new Error('Requires RC9.49');
    return this.operation('reset-peak','none',async()=>{
      this.requireBaseline();
      const old=await this.linkRequest();
      if(!old.ready||!sameProject(old.values,this.linkSettings))throw new SettingsConflict('Read link settings again.');
      const bytes=[2,0xb7,...old.values.slice(0,11),old.revision&255,old.revision>>>8,0,49,0,0,1];
      await this.transport.exchange(bytes,echoOf(bytes));
    });
  }
  async previewLink(next){
    let values=validateLink(next);
    if(values.length===19&&this.linkSettings?.length!==19)throw new Error('Requires RC9.49');
    if(values.length===11&&this.linkSettings?.length===19)values.push(...this.linkSettings.slice(11));
    if(this.capability?.link!==2&&(values[1]>2||values[10]!==1))throw new Error('These settings need RC9.26');
    return this.operation('link-preview','read-back',async()=>{
      this.requireBaseline();const old=await this.linkRequest();
      if(!old.ready||!sameProject(old.values,this.linkSettings))throw new SettingsConflict('Link settings changed or unavailable. Read the device again.');
      const bytes=[2,0xb7,...values.slice(0,11),old.revision&255,old.revision>>>8];
      if(values.length===19){
        const bits=encodeDisplay(values);bytes.push(0,49,bits&255,bits>>>8);
      }
      await this.transport.exchange(bytes,echoOf(bytes));
      const actual=await this.linkRequest();
      if(!sameProject(actual.values,values))throw new Error('Link settings did not match.');
      this.linkSettings=values;this.linkUnsaved=true;
    });
  }
  async verifyPalette(project,revision){
    for(let layer=0;layer<8;layer++){
      const reply=await this.transport.exchange([2,0xae,layer],r=>r[0]===2&&r[1]===0xae&&r[2]===layer);
      if(u32(reply,7)!==revision||u32(reply,3)!==layerDigest(project.layers[layer]))
        throw new SettingsConflict('Palette changed on the keyboard. Export local edits and reconnect before applying.');
    }
  }
  async readCoherentSettings(project){
    // Stage reads separately. A failed refresh must leave the entire prior baseline intact.
    const staged=new Colors(this.transport,this.platform);
    staged.capability=this.capability;
    const before=await staged.statusRequest();
    const conflict=()=>new SettingsConflict('Settings changed or unavailable during read. Read again.');
    if(this.capability.advanced){
      const {slots}=await staged.extensionsRequest();
      if(staged.slotsRevision!==before.revision||slots.active!==before.profile||
         !sameProject(slots.slots[slots.active],Object.values(before.preferences).slice(0,5)))throw conflict();
    }
    await staged.verifyPalette(project,before.revision);
    const link=this.capability.link?await staged.linkRequest():null;
    if(link&&(!link.ready||link.revision!==staged.systemRevision))throw conflict();
    const after=await staged.statusRequest();
    if(after.revision!==before.revision||after.profile!==before.profile||
       !sameProject(after.preferences,before.preferences))throw conflict();
    if(link){
      if(this.linkSettings&&!sameProject(this.linkSettings,link.values))this.linkChanged=true;
      this.linkSettings=link.values;
    }
    for(const key of ['statusSnapshot','slotsSnapshot','slotsRevision','systemSnapshot','systemRevision'])this[key]=staged[key];
    return after;
  }
  async refreshStatus(){
    return this.operation('status','none',async()=>{
      this.requireBaseline();
      const status=await this.readCoherentSettings(this.snapshot);
      this.acceptSettings();
      return status;
    });
  }
  async previewPreferences(value){
    const keys=['mode','brightness','hue','saturation','speed','zone','flags','timeout'];
    const limits=[16,100,255,255,255,2,3,3];
    if(!value||keys.some((key,i)=>!Number.isInteger(value[key])||value[key]<0||value[key]>limits[i]))throw new Error('Invalid RGB preferences.');
    if(value.mode>=10&&!this.capability?.effects)throw new SettingsConflict('New effects require RC9.38.');
    const rgb=keys.map(key=>value[key]);
    return this.operation('preferences','none',async()=>{
      this.requireBaseline();if(!this.capability?.extended)throw new Error('RGB preferences require extended nRF protocol support.');
      await this.checkSettings();
      if(this.capability.guarded)await this.guardedPreview(rgb);
      else {const bytes=[2,0xaf,...rgb];await this.transport.exchange(bytes,echoOf(bytes));}
      const status=await this.statusRequest();
      if(this.capability?.advanced)await this.extensionsRequest();
      if(this.capability.guarded&&(!sameProject(keys.map(k=>status.preferences[k]),rgb)||status.revision!==this.slotsRevision||!sameProject(this.baseline.system,this.systemSnapshot)))throw new SettingsConflict('Settings changed during preview. Refresh and review.');
      this.acceptSettings();this.appliedSnapshot=structuredClone(this.snapshot);return status;
    });
  }
  async guardedPreview(rgb,slots,system){
    const data=slots?[...slots.slots.flat(),slots.active,...system]:[];
    if(slots){
      if(!sameProject(slots.slots[slots.active],rgb.slice(0,5)))throw new SettingsConflict('Active RGB slot differs from RGB preferences.');
      for(const bytes of [[2,0xbd,...data.slice(0,26)],[2,0xbe,...system]]){
        await this.transport.exchange(bytes,echoOf(bytes));
      }
    }
    const bytes=new Uint8Array(32),v=new DataView(bytes.buffer);
    bytes.set([2,0xbf,...rgb]);
    v.setUint16(10,this.systemRevision,true);
    v.setUint32(12,this.slotsRevision,true);
    v.setUint32(16,crc32(data),true);
    bytes[20]=Number(!!slots);
    await this.transport.exchange(bytes,echoOf(bytes));
  }
  async extensionsRequest(){
    if(!this.capability?.advanced)throw new Error('Five RGB slots and system settings require RC9.13 interface support.');
    const slots=await this.transport.exchange([2,0xb1],r=>r[0]===2&&r[1]===0xb1);
    this.slotsSnapshot=validateSlots({slots:Array.from({length:5},(_,i)=>Array.from(slots.slice(2+i*5,7+i*5))),active:slots[27]});this.slotsRevision=u32(slots,28);
    const system=await this.transport.exchange([2,0xb3],r=>r[0]===2&&r[1]===0xb3);
    this.systemSnapshot=validateSystem(Array.from(system.slice(2,30)));this.systemRevision=system[30]|system[31]<<8;
    return {slots:structuredClone(this.slotsSnapshot),system:[...this.systemSnapshot]};
  }
  async previewExtensions(slots,system,preferences){
    const capturedSlots=validateSlots(slots),capturedSystem=validateSystem(system);
    const keys=['mode','brightness','hue','saturation','speed','zone','flags','timeout'],limits=[16,100,255,255,255,2,3,3];
    const capturedPreferences=preferences===undefined?undefined:Object.fromEntries(keys.map(key=>[key,preferences?.[key]]));if(capturedPreferences&&keys.some((key,i)=>!Number.isInteger(capturedPreferences[key])||capturedPreferences[key]<0||capturedPreferences[key]>limits[i]))throw new Error('Invalid RGB preferences.');
    if(!this.capability?.effects&&(capturedSlots.slots.some(s=>s[0]>=10)||capturedPreferences?.mode>=10))throw new SettingsConflict('New effects require RC9.38.');
    return this.operation('device-preferences','none',async()=>{this.requireBaseline();if(!this.capability?.advanced)throw new Error('Extended device settings unavailable.');
      await this.checkSettings();
      if(this.capability.guarded){
        const rgb=capturedPreferences?keys.map(key=>capturedPreferences[key]):[...capturedSlots.slots[capturedSlots.active],...keys.slice(5).map(k=>this.statusSnapshot.preferences[k])];
        await this.guardedPreview(rgb,capturedSlots,capturedSystem);
      }else{
      const slotBytes=[2,0xb2,...capturedSlots.slots.flat(),capturedSlots.active];await this.transport.exchange(slotBytes,echoOf(slotBytes));
      const systemBytes=[2,0xb4,...capturedSystem];await this.transport.exchange(systemBytes,echoOf(systemBytes));
      if(capturedPreferences){const bytes=[2,0xaf,...keys.map(key=>capturedPreferences[key])];await this.transport.exchange(bytes,echoOf(bytes));}
      }
      const actual=await this.extensionsRequest();if(!sameProject(actual.slots,capturedSlots)||!sameProject(actual.system,capturedSystem))throw new Error('Device preferences readback mismatch. Reconnect before saving.');
      const status=await this.statusRequest();
      if(this.slotsRevision!==status.revision || (capturedPreferences&&!sameProject(capturedPreferences,status.preferences)))throw new SettingsConflict('RGB readback mismatch. Refresh and review.');
      this.acceptSettings();this.appliedSnapshot=structuredClone(this.snapshot);return { ...actual,status };
    });
  }
  async saveAll(value,preferences,slots,system,legacy=false){
    if(legacy&&!this.capability?.guarded)throw new SettingsConflict('Downgrade preparation requires RC9.37.');
    const project=validateProject(value,this.platform),expectedSlots=validateSlots(slots),expectedSystem=validateSystem(system),expectedPrefs=structuredClone(preferences);
    return this.operation('save-all','all-layer-digests-and-revision',async()=>{this.requireBaseline();if(!this.capability?.advanced)throw new Error('Save all requires RC9.13 interface support.');
      const actual=await this.extensionsRequest(),status=await this.statusRequest();
      if(this.slotsRevision!==status.revision||!sameProject(actual.slots,expectedSlots)||!sameProject(actual.system,expectedSystem)||!sameProject(status.preferences,expectedPrefs))throw new SettingsConflict('Settings changed since Preview. Preview intended values again.');
      const rgbRevision=status.revision,sysRevision=this.systemRevision;
      if(this.capability.link){const link=await this.linkRequest();
        if(!link.ready||this.linkEdited||link.revision!==sysRevision||!sameProject(this.linkSettings,link.values))throw new SettingsConflict('Preview and verify link settings before saving.');
      }
      for(let layer=0;layer<8;layer++){const reply=await this.transport.exchange([2,0xae,layer],r=>r[0]===2&&r[1]===0xae&&r[2]===layer);if(u32(reply,3)!==layerDigest(project.layers[layer])||u32(reply,7)!==rgbRevision)throw new Error('Palette changed during Save all. Reconnect and verify.');}
      const bytes=[2,legacy?0xbc:0xb5,sysRevision&255,sysRevision>>>8,...Array.from({length:4},(_,i)=>(rgbRevision>>>(8*i))&255)];await this.transport.exchange(bytes,r=>bytes.every((v,i)=>r[i]===v),15000);
      this.linkUnsaved=false;
      this.snapshot=structuredClone(project);this.appliedSnapshot=structuredClone(project);
    });
  }
  async save(value = this.appliedSnapshot, expectedPreferences, expectedSlots) {
    if (this.busy) throw new Error('Another palette operation is in progress. Wait for it to finish.');
    if (!this.verified || !this.appliedSnapshot) throw new SettingsConflict('Apply and verify the project before saving');
    const project = validateProject(value, this.platform);
    const capturedSlots=expectedSlots===undefined?undefined:validateSlots(expectedSlots);
    const prefLimits={mode:16,brightness:100,hue:255,saturation:255,speed:255,zone:2,flags:3,timeout:3};
    const capturedPreferences=expectedPreferences===undefined ? undefined : Object.fromEntries(Object.keys(prefLimits).map(key=>[key,expectedPreferences?.[key]]));
    if(capturedPreferences&&Object.entries(prefLimits).some(([key,max])=>!Number.isInteger(capturedPreferences[key])||capturedPreferences[key]<0||capturedPreferences[key]>max))throw new Error('Invalid expected RGB preferences.');
    if (!sameProject(this.snapshot, this.appliedSnapshot) || !sameProject(project, this.appliedSnapshot)) {
      throw new Error('Project or device palette changed since Apply. Apply and verify it again.');
    }
    return this.operation('save', 'full-palette', async () => {
      // Both Preview and Apply must reverify all fields immediately before A6.
      // No automatic write retry, repair, activation or other command intervenes.
      if (this.capability?.extended) {
        let revision;
        if(capturedPreferences!==undefined){const status=await this.statusRequest();if(!sameProject(status.preferences,capturedPreferences))throw new SettingsConflict('Live RGB preferences changed since Preview. Refresh status or preview the intended preferences before saving.');revision=status.revision;}
        if(this.capability.advanced&&capturedSlots){await this.extensionsRequest();revision ??= this.slotsRevision;if(!sameProject(this.slotsSnapshot,capturedSlots)||this.slotsRevision!==revision)throw new SettingsConflict('RGB slots changed since Preview. Preview intended slots again.');}
        for(let layer=0;layer<8;layer++) {
          const reply=await this.transport.exchange([2,0xae,layer],r=>r[0]===2&&r[1]===0xae&&r[2]===layer);
          if(u32(reply,3)!==layerDigest(project.layers[layer]))throw new Error('Live palette digest changed since Apply or Preview. Reconnect and read the keyboard before saving.');
          const current=u32(reply,7);if(revision!==undefined&&revision!==current)throw new Error('Palette revision changed during verification. Reconnect before saving.');revision=current;
        }
        const bytes=[2,0xb0,...Array.from({length:4},(_,i)=>(revision>>>(i*8))&255)];
        await this.transport.exchange(bytes,r=>bytes.every((value,i)=>r[i]===value),15000);
        this.lastOperation.verification='all-layer-digests-and-revision';
        this.snapshot=structuredClone(project);return;
      }
      const actual = await this.readPalette();
      if (!sameProject(actual, project)) throw new Error('Live palette changed since Apply or Preview. Reconnect and read the keyboard before saving.');
      await this.transport.exchange([2, 0xa6], r => r[0] === 2 && r[1] === 0xa6, 15000);
      this.snapshot = structuredClone(actual);
    });
  }
}

// Color writes echo the entire padded report on both supported platforms.
function echoOf(bytes) {
  const report = new Uint8Array(32); report.set(bytes);
  return reply => report.every((value, index) => reply[index] === value);
}
