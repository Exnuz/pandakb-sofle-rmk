// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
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

export class Transport {
  constructor(device, timeout = 2500) { this.device = device; this.timeout = timeout; this.tail = Promise.resolve(); }
  exchange(bytes, match, timeout = this.timeout) {
    const operation = this.tail.then(() => this.request(bytes, match, timeout));
    this.tail = operation.catch(() => {});
    return operation;
  }
  request(bytes, match, timeout) {
    if (bytes.length > 32) return Promise.reject(new Error('Report too large'));
    const report = new Uint8Array(32); report.set(bytes);
    return new Promise((resolve, reject) => {
      const cleanup = () => { clearTimeout(timer); this.device.removeEventListener('inputreport', receive); };
      const fail = error => { cleanup(); reject(error); };
      const receive = event => {
        const reply = new Uint8Array(event.data.buffer, event.data.byteOffset, event.data.byteLength);
        if (reply.length !== 32) return;
        if (reply[0] === 255) {
          // Errors echo the complete request except its command byte. A
          // same-header error for older write data must not reject this write.
          if (report.every((value, index) => index === 0 || reply[index] === value)) {
            fail(new Error('Firmware rejected request. Close Vial and reconnect before retrying.'));
          }
          return;
        }
        if (!match(reply)) return;
        cleanup(); resolve(reply.slice());
      };
      const timer = setTimeout(() => fail(new Error('HID timeout. Close Vial and reconnect.')), timeout);
      this.device.addEventListener('inputreport', receive);
      Promise.resolve().then(() => this.device.sendReport(0, report)).catch(fail);
    });
  }
}

export class Colors {
  constructor(transport, platform) {
    this.transport = transport;
    this.platform = platform;
    this.verified = false;
    this.snapshot = undefined;
    this.appliedSnapshot = undefined;
  }
  async identify() {
    this.verified = false;
    this.snapshot = undefined;
    this.appliedSnapshot = undefined;
    const profile = profiles[this.platform], device = this.transport.device;
    if (device.vendorId !== profile.vid || !profile.pids.includes(device.productId)) throw new Error('USB identity does not match selected platform');
    if (!device.collections.some(c => c.usagePage === 0xff60 && c.usage === 0x61)) throw new Error('Color HID interface missing');
    const identity = await this.transport.exchange([0xfe, 0], r => r[0] >= 1 && r[0] <= 9 && r[1] === 0 && r[2] === 0 && r[3] === 0);
    const uid = Array.from(identity.slice(4, 12), n => n.toString(16).padStart(2, '0')).join('');
    if (uid !== profile.uid) throw new Error('Unsupported Vial keyboard UID');
    const layers = await this.transport.exchange([0x11], r => r[0] === 0x11);
    if (layers[1] !== 8) throw new Error('Expected 8 firmware layers');
    const capability = await this.transport.exchange([2, 0xac], r => r[0] === 2 && r[1] === 0xac);
    const expected = [80, 67, 79, 76, 1, this.platform === 'qmk' ? 1 : 2, this.platform === 'qmk' ? 0 : 1, 8, 72, 1];
    if (!expected.every((v, i) => capability[i + 2] === v)) throw new Error('Firmware needs Panda Colors capabilities v1. Install the matching prepared firmware.');
    const snapshot = await this.read();
    this.verified = true;
    return snapshot;
  }
  chunk(command, layer, offset, count, data = []) {
    const bytes = [2, command, layer, offset, count, ...data];
    if ([0xa5, 0xaa, 0xa8].includes(command)) return this.transport.exchange(bytes, echoOf(bytes));
    return this.transport.exchange(bytes, r => r[0] === 2 && r[1] === command && r[2] === layer && r[3] === offset && r[4] === count);
  }
  async read(progress = () => {}) {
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
    const snapshot = validateProject(project, this.platform);
    this.snapshot = structuredClone(snapshot);
    return snapshot;
  }
  async apply(value, progress = () => {}) {
    const project = validateProject(value, this.platform);
    if (!this.verified || !this.snapshot) throw new Error('Identify and read the device first');
    const baseline = this.snapshot;
    this.appliedSnapshot = undefined;
    try {
      for (let layer = 0; layer < 8; layer++) {
        for (const [command, key] of [[0xa5, 'rgb'], [0xaa, 'blink']]) {
          for (let offset = 0; offset < 72; offset += 9) {
            const block = project.layers[layer].slice(offset, offset + 9);
            const changed = block.some((led, i) => led[key].some((value, channel) => value !== baseline.layers[layer][offset + i][key][channel]));
            if (changed) await this.chunk(command, layer, offset, 9, block.flatMap(led => led[key]));
          }
        }
        const flagSize = this.platform === 'rmk' ? 27 : 1;
        for (let offset = 0; offset < 72; offset += flagSize) {
          const block = project.layers[layer].slice(offset, offset + flagSize);
          if (!block.some((led, i) => led.flags !== baseline.layers[layer][offset + i].flags)) continue;
          const flags = block.map(led => led.flags);
          if (this.platform === 'rmk') {
            await this.chunk(0xa8, layer, offset, block.length, flags);
          } else {
            // QMK A8 carries one flag value in byte 4, not a count.
            const bytes = [2, 0xa8, layer, offset, flags[0]];
            await this.transport.exchange(bytes, echoOf(bytes));
          }
        }
        progress(layer + 1, 8);
      }
      const actual = await this.read();
      if (JSON.stringify(actual) !== JSON.stringify(project)) throw new Error('Live readback mismatch. Reconnect and read the keyboard.');
      await this.transport.exchange([2, 0xa4], r => r[0] === 2 && r[1] === 0xa4);
      this.appliedSnapshot = structuredClone(actual);
    } catch (error) {
      this.verified = false;
      this.snapshot = undefined;
      throw error;
    }
  }
  async save(value = this.appliedSnapshot) {
    if (!this.verified || !this.appliedSnapshot) throw new Error('Apply and verify the project before saving');
    if (JSON.stringify(this.snapshot) !== JSON.stringify(this.appliedSnapshot)
        || JSON.stringify(validateProject(value, this.platform)) !== JSON.stringify(this.appliedSnapshot)) {
      throw new Error('Project or device palette changed since Apply. Apply and verify it again.');
    }
    await this.transport.exchange([2, 0xa6], r => r[0] === 2 && r[1] === 0xa6, 15000);
  }
}

// Color writes echo the entire padded report on both supported platforms.
function echoOf(bytes) {
  const report = new Uint8Array(32); report.set(bytes);
  return reply => report.every((value, index) => reply[index] === value);
}
