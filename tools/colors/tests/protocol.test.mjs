// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import { profiles, newProject, validateProject, Transport, Colors } from '../web/protocol.mjs';

class Device extends EventTarget {
  constructor(platform) {
    super(); this.platform = platform; this.vendorId = profiles[platform].vid;
    this.productId = profiles[platform].pids[0]; this.collections = [{ usagePage: 0xff60, usage: 0x61 }];
    this.project = newProject(platform); this.writes = 0; this.rejectSave = false; this.requests = [];
  }
  async sendReport(id, request) {
    assert.equal(id, 0); assert.equal(request.length, 32);
    this.requests.push(Array.from(request));
    const r = request.slice(), [family, command, layer, offset, count] = r;
    if (family === 0xfe) {
      r.fill(0); r[0] = 6;
      r.set(profiles[this.platform].uid.match(/../g).map(n => parseInt(n, 16)), 4);
    } else if (family === 0x11) r[1] = 8;
    else if (command === 0xac) r.set([2, 0xac, 80, 67, 79, 76, 1, this.platform === 'qmk' ? 1 : 2, this.platform === 'qmk' ? 0 : 1, 8, 72, 1]);
    else if (command === 0xa6) { if (this.rejectSave) r[0] = 255; }
    else if (command !== 0xa4) {
      const key = command === 0xa8 || command === 0xa9 ? 'flags' : command === 0xaa || command === 0xab ? 'blink' : 'rgb';
      if ([0xa7, 0xa9, 0xab].includes(command)) {
        const values = this.project.layers[layer].slice(offset, offset + count).flatMap(led => led[key]);
        r.set(values, 5);
      } else {
        this.writes++;
        if (key === 'flags') {
          const length = this.platform === 'qmk' ? 1 : count;
          for (let i = 0; i < length; i++) this.project.layers[layer][offset + i].flags = this.platform === 'qmk' ? r[4] : r[5 + i];
        } else for (let i = 0; i < count; i++) this.project.layers[layer][offset + i][key] = Array.from(r.slice(5 + i * 3, 8 + i * 3));
      }
    }
    // Reply synchronously, before sendReport resolves, to catch listener races.
    const event = new Event('inputreport'); event.data = new DataView(r.buffer); this.dispatchEvent(event);
  }
}

for (const platform of ['qmk', 'rmk']) {
  test(`${platform} ignores stale successful and FF write echoes with different payloads`, async () => {
    for (const command of [0xa5, 0xaa, ...(platform === 'rmk' ? [0xa8] : [])]) {
      for (const errorReply of [false, true]) {
        const device = new EventTarget();
        const colors = new Colors(new Transport(device), platform);
        const emit = bytes => { const event = new Event('inputreport'); event.data = new DataView(bytes.buffer); device.dispatchEvent(event); };
        let current, started;
        const sent = new Promise(resolve => { started = resolve; });
        device.sendReport = async (id, request) => {
          current = request.slice();
          const stale = request.slice(); stale[5] ^= 1;
          if (errorReply) stale[0] = 255;
          emit(stale); started();
        };
        let settled = false;
        const pending = colors.chunk(command, 0, 0, 1, command === 0xa8 ? [10] : [1, 2, 3]);
        pending.then(() => { settled = true; }, () => { settled = true; });
        await sent; await new Promise(resolve => setImmediate(resolve));
        assert.equal(settled, false, `${command.toString(16)} stale ${errorReply ? 'FF' : 'success'} must not complete the request`);
        // A nonzero padding byte is not the echo of our zero-padded request.
        const wrongPadding = current.slice(); wrongPadding[31] = 1;
        if (errorReply) wrongPadding[0] = 255;
        emit(wrongPadding);
        await new Promise(resolve => setImmediate(resolve));
        assert.equal(settled, false);
        emit(current);
        assert.deepEqual(await pending, current);
      }
    }
  });
  test(`${platform} identify, all palette fields, framing and persistence rejection`, async () => {
    const device = new Device(platform), colors = new Colors(new Transport(device), platform);
    const backup = await colors.identify(); assert.equal(device.writes, 0);
    const project = newProject(platform);
    project.layers[0][0] = { rgb: [11, 22, 33], blink: [44, 55, 66], flags: 10 };
    project.layers[7][71] = { rgb: [1, 2, 255], blink: [3, 4, 5], flags: 15 };
    await colors.apply(project); assert.deepEqual(device.project, project);
    assert.deepEqual(backup, newProject(platform));
    await colors.save(); device.rejectSave = true;
    await assert.rejects(colors.save(), /rejected/);
    const writes = device.writes, malformed = structuredClone(project); malformed.layers[7][71].rgb[2] = 256;
    await assert.rejects(colors.apply(malformed), /triplet/); assert.equal(device.writes, writes);
  });
  test(`${platform} sends only changed blocks and refuses a different project at Save`, async () => {
    const device = new Device(platform), colors = new Colors(new Transport(device), platform);
    const initial = await colors.identify();
    await assert.rejects(colors.save(), /Apply and verify/);
    initial.layers[7][71].rgb = [255, 255, 255]; // The caller must not mutate the cached device baseline.
    const project = newProject(platform); project.layers[0][0].rgb = [9, 8, 7];
    device.requests.length = 0;
    await colors.apply(project);
    assert.equal(device.requests.length, 154); // One RGB write, complete 152-request readback, activation.
    assert.equal(device.requests.filter(r => r[1] === 0xa5).length, 1);
    assert.equal(device.requests.filter(r => r[1] === 0xa8 || r[1] === 0xaa).length, 0);
    const changed = structuredClone(project); changed.layers[0][0].rgb[0] = 100;
    const requests = device.requests.length;
    await assert.rejects(colors.save(changed), /changed since Apply/);
    assert.equal(device.requests.length, requests);
    await colors.save(project);
    device.requests.length = 0;
    await colors.apply(project);
    assert.equal(device.requests.length, 153); // Unchanged palette still receives complete readback.
  });
  test(`${platform} full-palette write budget and flag chunk boundaries`, async () => {
    const device = new Device(platform), colors = new Colors(new Transport(device), platform);
    await colors.identify();
    const project = newProject(platform);
    for (const layer of project.layers) for (const led of layer) {
      led.rgb = [90, 80, 70]; led.blink = [1, 2, 3]; led.flags = 15;
    }
    device.requests.length = 0;
    await colors.apply(project);
    assert.deepEqual(device.project, project);
    assert.equal(device.requests.length, platform === 'rmk' ? 305 : 857);
    const flags = device.requests.filter(r => r[1] === 0xa8);
    assert.equal(flags.length, platform === 'rmk' ? 24 : 576);
    if (platform === 'rmk') {
      assert.deepEqual(flags.slice(0, 3).map(r => [r[3], r[4]]), [[0, 27], [27, 27], [54, 18]]);
    } else assert.ok(flags.every(r => r[4] === 15));
  });
}

test('foreign devices and legacy echo capabilities never enable writes', async () => {
  const device = new Device('qmk'), colors = new Colors(new Transport(device), 'qmk');
  device.vendorId = 1; await assert.rejects(colors.identify(), /USB identity/);
  device.vendorId = profiles.qmk.vid;
  const send = device.sendReport.bind(device);
  device.sendReport = async (id, r) => {
    if (r[1] !== 0xac) return send(id, r);
    const event = new Event('inputreport'); event.data = new DataView(r.buffer); device.dispatchEvent(event);
  };
  await assert.rejects(colors.identify(), /capabilities/);
  await assert.rejects(colors.apply(newProject('qmk')), /Identify/);
  assert.equal(device.writes, 0);
});

test('transport matches replies, serializes requests and cleans timeout listeners', async () => {
  const device = new EventTarget(); let outstanding = 0, maximum = 0;
  device.sendReport = async (id, r) => {
    outstanding++; maximum = Math.max(maximum, outstanding);
    setTimeout(() => {
      const unrelated = new Event('inputreport'); unrelated.data = new DataView(new Uint8Array(32).buffer); device.dispatchEvent(unrelated);
      const event = new Event('inputreport'); event.data = new DataView(r.buffer); outstanding--; device.dispatchEvent(event);
    }, 3);
  };
  const transport = new Transport(device);
  await Promise.all([transport.exchange([1], r => r[0] === 1), transport.exchange([2], r => r[0] === 2)]);
  assert.equal(maximum, 1);
  device.sendReport = async () => {};
  await assert.rejects(transport.exchange([3], r => r[0] === 3, 5), /timeout/);
});

test('transport ignores unrelated FF replies and rejects only a matching error', async () => {
  const device = new EventTarget();
  const emit = bytes => { const event = new Event('inputreport'); event.data = new DataView(bytes.buffer); device.dispatchEvent(event); };
  device.sendReport = async (id, request) => {
    const unrelated = request.slice(); unrelated[0] = 255; unrelated[1] = 0x99; emit(unrelated);
    const wrongOffset = request.slice(); wrongOffset[0] = 255; wrongOffset[3] = 9; emit(wrongOffset);
    emit(request);
  };
  const transport = new Transport(device);
  await transport.exchange([2, 0xa7, 0, 0, 1], r => r[0] === 2 && r[1] === 0xa7 && r[2] === 0 && r[3] === 0 && r[4] === 1);
  device.sendReport = async (id, request) => { const rejected = request.slice(); rejected[0] = 255; emit(rejected); };
  await assert.rejects(transport.exchange([2, 0xa6], r => r[0] === 2 && r[1] === 0xa6), /rejected/);
  await assert.rejects(transport.exchange([0xfe, 0], r => r[0] === 6), /rejected/);
});

test('failed Apply invalidates baseline and Save until a new identification', async () => {
  const device = new Device('rmk'), colors = new Colors(new Transport(device), 'rmk');
  await colors.identify();
  const send = device.sendReport.bind(device);
  device.sendReport = async (id, request) => {
    if (request[1] !== 0xa5) return send(id, request);
    const rejected = request.slice(); rejected[0] = 255;
    const event = new Event('inputreport'); event.data = new DataView(rejected.buffer); device.dispatchEvent(event);
  };
  const project = newProject('rmk'); project.layers[0][0].rgb = [4, 5, 6];
  await assert.rejects(colors.apply(project), /rejected/);
  assert.equal(colors.verified, false);
  await assert.rejects(colors.save(), /Apply and verify/);
  await assert.rejects(colors.apply(project), /Identify and read/);
  device.sendReport = send;
  await colors.identify(); await colors.apply(project); await colors.save(project);
});

test('strict import rejects foreign maps, malformed layers and flags before mutation', () => {
  for (const mutate of [p => p.layers.pop(), p => p.layers[0].pop(), p => p.layers[0][0].flags = 16, p => p.ledMap = 'other', p => p.version = 2]) {
    const p = newProject('qmk'); mutate(p); assert.throws(() => validateProject(p));
  }
  assert.throws(() => validateProject(newProject('qmk'), 'rmk'));
  const reordered = JSON.parse(JSON.stringify(newProject('qmk')));
  reordered.layers[0][0] = { flags: 0, blink: [0, 0, 0], rgb: [32, 32, 32] };
  assert.deepEqual(validateProject(reordered), newProject('qmk'));
});
