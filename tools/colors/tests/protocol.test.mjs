// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import { profiles, newProject, validateProject, Transport, Colors, changedBlocks, layerDigest } from '../web/protocol.mjs';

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
    assert.equal(device.requests.length, 155); // One preflight read, one RGB write, complete 152-request readback, activation.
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
    assert.equal(device.requests.length, platform === 'rmk' ? 457 : 1009);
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


for (const platform of ['qmk', 'rmk']) {
  test(`${platform} preview uses only changed block SET/GET plus activation, unchanged reactivates after external mode changes`, async () => {
    const device = new Device(platform), colors = new Colors(new Transport(device), platform);
    await colors.identify();
    const project = newProject(platform);
    device.requests.length = 0;
    await colors.preview(project);
    assert.deepEqual(device.requests.map(r => r.slice(0, 2)), [[2, 0xa4]]);
    device.requests.length = 0;
    await colors.preview(project);
    assert.deepEqual(device.requests.map(r => r.slice(0, 2)), [[2, 0xa4]]);
    device.requests.length = 0;
    project.layers[0][0].rgb = [9, 8, 7];
    await colors.preview(project);
    assert.deepEqual(device.requests.map(r => r.slice(0, 5)), [[2, 0xa7, 0, 0, 9], [2, 0xa5, 0, 0, 9], [2, 0xa7, 0, 0, 9], [2, 0xa4, 0, 0, 0]]);
    assert.deepEqual(device.project, project);
    assert.equal(colors.getDiagnostics().canSave, true);
    assert.equal(colors.getDiagnostics().lastOperation.verification, 'changed-blocks');
    assert.equal(colors.getDiagnostics().lastOperation.changedBlocks, 1);
    // Save re-reads every palette field, even after a four-exchange preview.
    device.requests.length = 0;
    await colors.save(project);
    assert.equal(device.requests.length, 153);
    assert.equal(device.requests.at(-1)[1], 0xa6);
    assert.ok(device.requests.slice(0, -1).every(r => [0xa7, 0xa9, 0xab].includes(r[1])));
    assert.equal(colors.getDiagnostics().lastOperation.verification, 'full-palette');
  });

  test(`${platform} preview verifies RGB, blink and exact flag wire formats without changing other fields`, async () => {
    const device = new Device(platform), colors = new Colors(new Transport(device), platform);
    await colors.identify();
    const project = newProject(platform);
    project.layers[0][0].rgb = [11, 12, 13];
    project.layers[3][44].blink = [21, 22, 23];
    project.layers[7][71].flags = 15;
    device.requests.length = 0;
    await colors.preview(project);
    assert.equal(device.requests.length, 10);
    assert.deepEqual(device.project, project);
    const flags = device.requests.filter(r => r[1] === 0xa8 || r[1] === 0xa9);
    assert.deepEqual(flags.map(r => r.slice(0, 5)), platform === 'qmk'
      ? [[2, 0xa9, 7, 54, 18], [2, 0xa8, 7, 71, 15], [2, 0xa9, 7, 71, 1]]
      : [[2, 0xa9, 7, 54, 18], [2, 0xa8, 7, 54, 18], [2, 0xa9, 7, 54, 18]]);
    assert.equal(colors.getDiagnostics().lastOperation.changedBlocks, 3);
  });

  for (const command of [0xa5, 0xaa, 0xa8]) {
    test(`${platform} preview mismatch for ${command.toString(16)} stops without retries, activation or Save`, async () => {
      const device = new Device(platform), colors = new Colors(new Transport(device), platform);
      await colors.identify();
      const project = newProject(platform), key = command === 0xa5 ? 'rgb' : command === 0xaa ? 'blink' : 'flags';
      project.layers[0][0][key] = key === 'flags' ? 3 : [1, 2, 3];
      const send = device.sendReport.bind(device);
      device.sendReport = async (id, request) => {
        if (request[1] !== command) return send(id, request);
        device.requests.push(Array.from(request));
        // Device ACKs the write but deliberately leaves its palette unchanged.
        const event = new Event('inputreport'); event.data = new DataView(request.slice().buffer); device.dispatchEvent(event);
      };
      device.requests.length = 0;
      await assert.rejects(colors.preview(project), /Preview readback mismatch/);
      assert.equal(device.requests.filter(r => r[1] === command).length, 1);
      assert.equal(device.requests.length, 3);
      assert.equal(colors.verified, false);
      assert.equal(colors.snapshot, undefined);
      assert.equal(colors.appliedSnapshot, undefined);
      assert.equal(colors.getDiagnostics().canSave, false);
      assert.equal(colors.getDiagnostics().lastOperation.status, 'failed');
      const count = device.requests.length;
      await assert.rejects(colors.save(project), /Apply and verify/);
      await assert.rejects(colors.preview(project), /Identify and read/);
      assert.equal(device.requests.length, count);
    });
  }

  for (const method of ['apply', 'preview']) {
    test(`${platform} Save detects an external writer after ${method}, reads all fields and never persists a mismatch`, async () => {
      const device = new Device(platform), colors = new Colors(new Transport(device), platform);
      await colors.identify();
      const project = newProject(platform); project.layers[0][0].rgb = [1, 2, 3];
      await colors[method](project);
      // A different client changes a field outside the preview's changed block.
      device.project.layers[7][71].blink = [90, 91, 92];
      device.requests.length = 0;
      const writes = device.writes;
      await assert.rejects(colors.save(project), /Live palette changed/);
      assert.equal(device.requests.length, 152);
      assert.ok(device.requests.every(r => [0xa7, 0xa9, 0xab].includes(r[1])));
      assert.equal(device.writes, writes);
      assert.equal(colors.getDiagnostics().canSave, false);
      assert.equal(colors.verified, false);
      await assert.rejects(colors.save(project), /Apply and verify/);
      assert.equal(device.requests.length, 152);
    });
  }

  test(`${platform} palette operations reject competing callers while preserving the active session`, async () => {
    const device = new Device(platform), colors = new Colors(new Transport(device), platform);
    await colors.identify();
    const project = newProject(platform); project.layers[0][0].rgb = [4, 5, 6];
    const expected = structuredClone(project), send = device.sendReport.bind(device);
    let release, entered;
    const gate = new Promise(resolve => { release = resolve; });
    const started = new Promise(resolve => { entered = resolve; });
    device.sendReport = async (id, request) => {
      if (request[1] === 0xa5) { entered(); await gate; }
      return send(id, request);
    };
    device.requests.length = 0;
    const pending = colors.preview(project);
    await started;
    project.layers[0][0].rgb = [100, 101, 102];
    await assert.rejects(colors.preview(project), /in progress/);
    await assert.rejects(colors.apply(project), /in progress/);
    await assert.rejects(colors.save(expected), /in progress/);
    await assert.rejects(colors.identify(), /in progress/);
    await assert.rejects(colors.read(), /in progress/);
    assert.equal(colors.getDiagnostics().lastOperation.name, 'preview');
    assert.equal(colors.getDiagnostics().lastOperation.status, 'running');
    release(); await pending;
    assert.deepEqual(device.project, expected);
    assert.equal(device.requests.length, 4);
    assert.equal(colors.getDiagnostics().canSave, true);
    await colors.save(expected);
  });
}

test('differential block planning is pure and keeps complete bounded flag blocks', () => {
  const baseline = newProject('rmk'), project = structuredClone(baseline);
  project.layers[7][71].flags = 1;
  const before = JSON.stringify({ project, baseline });
  const blocks = changedBlocks(project, baseline, 'rmk');
  assert.equal(blocks.length, 1);
  assert.deepEqual([blocks[0].layer, blocks[0].offset, blocks[0].count], [7, 54, 18]);
  assert.equal(JSON.stringify({ project, baseline }), before);
  blocks[0].values[17] = 9;
  assert.equal(project.layers[7][71].flags, 1);
});

test('transport diagnostics are bounded metadata and retain stable median/p95 of the latest 64 successful RTTs', async () => {
  const device = new EventTarget(); let time = 0, count = 0;
  device.sendReport = async (id, request) => {
    time += ++count;
    const event = new Event('inputreport'); event.data = new DataView(request.slice().buffer); device.dispatchEvent(event);
  };
  const transport = new Transport(device, 2500, () => time);
  assert.equal(transport.getDiagnostics().requests, 0);
  for (let i = 0; i < 70; i++) await transport.exchange([2, 0xa4], r => r[0] === 2 && r[1] === 0xa4);
  const diagnostics = transport.getDiagnostics();
  assert.equal(diagnostics.requests, 70);
  assert.equal(diagnostics.successes, 70);
  assert.equal(diagnostics.pending, 0);
  assert.equal(diagnostics.rttSamples, 64);
  assert.equal(diagnostics.rttMedianMs, 38.5);
  assert.equal(diagnostics.rttP95Ms, 67);
  assert.equal(transport.samples.length, 64);
  assert.ok(Object.values(diagnostics).every(value => value === null || typeof value === 'number'));
  diagnostics.requests = 9999;
  assert.equal(transport.getDiagnostics().requests, 70);
});

test('transport diagnostics count stale success/FF, short reports, timeouts, rejections and send failures once', async () => {
  const device = new EventTarget();
  const emit = bytes => { const event = new Event('inputreport'); event.data = new DataView(bytes.buffer); device.dispatchEvent(event); };
  device.sendReport = async (id, request) => {
    emit(new Uint8Array(4));
    const stale = request.slice(); stale[5] = 99; emit(stale);
    stale[0] = 255; emit(stale);
    emit(request);
    throw new Error('Late send rejection after reply must not double count');
  };
  const colors = new Colors(new Transport(device), 'rmk');
  await colors.chunk(0xa5, 0, 0, 1, [1, 2, 3]);
  await new Promise(resolve => setImmediate(resolve));
  let diagnostics = colors.transport.getDiagnostics();
  assert.equal(diagnostics.ignoredReplies, 3);
  assert.equal(diagnostics.successes, 1);
  assert.equal(diagnostics.sendErrors, 0);
  device.sendReport = async () => {};
  await assert.rejects(colors.transport.exchange([2, 0xa4], r => r[0] === 2 && r[1] === 0xa4, 5), /timeout/);
  emit(new Uint8Array(4)); // No active listener: idle HID traffic is not recorded.
  device.sendReport = async (id, request) => { const error = request.slice(); error[0] = 255; emit(error); };
  await assert.rejects(colors.transport.exchange([2, 0xa4], r => r[0] === 2 && r[1] === 0xa4), /rejected/);
  device.sendReport = async () => { throw new Error('send failed'); };
  await assert.rejects(colors.transport.exchange([2, 0xa4], r => r[0] === 2 && r[1] === 0xa4), /send failed/);
  diagnostics = colors.transport.getDiagnostics();
  assert.deepEqual([diagnostics.requests, diagnostics.successes, diagnostics.timeouts, diagnostics.rejections, diagnostics.sendErrors, diagnostics.ignoredReplies, diagnostics.pending], [4, 1, 1, 1, 1, 3, 0]);
});

test('diagnostics do not query private USB fields or store palette/report contents before or after identification', async () => {
  const device = new Device('qmk');
  for (const key of ['serialNumber', 'productName', 'manufacturerName']) Object.defineProperty(device, key, { get() { throw new Error('Private USB data must not be read'); } });
  const colors = new Colors(new Transport(device), 'qmk');
  assert.equal(colors.getDiagnostics().transport.requests, 0);
  assert.equal(colors.getDiagnostics().capability, null);
  assert.equal(device.requests.length, 0);
  await colors.identify();
  const diagnostics = colors.getDiagnostics();
  assert.deepEqual(diagnostics.usb, { vendorId: profiles.qmk.vid, productId: profiles.qmk.pids[0] });
  assert.deepEqual(diagnostics.capability, { version: 1, layers: 8, ledsPerLayer: 72, ledMap: profiles.qmk.map, flagWrite: 'single' });
  assert.equal(diagnostics.transport.pending, 0);
  const serialized = JSON.stringify(diagnostics);
  assert.ok(!/"(?:serialNumber|productName|manufacturerName|rgb|blink|payload|report|keycode)"/i.test(serialized));
  diagnostics.capability.layers = 99;
  assert.equal(colors.getDiagnostics().capability.layers, 8);
});

test('queued transport reports capture caller bytes before another request completes', async () => {
  const device = new EventTarget(), seen = [];
  let release, entered;
  const gate = new Promise(resolve => { release = resolve; });
  const started = new Promise(resolve => { entered = resolve; });
  device.sendReport = async (id, request) => {
    seen.push(request.slice());
    if (request[0] === 1) { entered(); await gate; }
    const event = new Event('inputreport'); event.data = new DataView(request.slice().buffer); device.dispatchEvent(event);
  };
  const transport = new Transport(device);
  const first = transport.exchange([1], r => r[0] === 1);
  await started;
  const bytes = [2, 7];
  const second = transport.exchange(bytes, r => r[0] === 2);
  bytes[1] = 99;
  assert.equal(transport.getDiagnostics().pending, 2);
  release(); await Promise.all([first, second]);
  assert.equal(seen[1][1], 7);
  assert.equal(transport.getDiagnostics().pending, 0);
});


test('receiver USB endpoint and forwarded LEFT color target are separate diagnostic roles', async () => {
  const device = new Device('rmk'); device.productId = 0x5351;
  const colors = new Colors(new Transport(device), 'rmk');
  assert.equal(colors.getDiagnostics().usbEndpointRole, 'receiver');
  assert.equal(colors.getDiagnostics().colorTargetRole, null);
  await colors.identify();
  assert.equal(colors.getDiagnostics().usbEndpointRole, 'receiver');
  assert.equal(colors.getDiagnostics().colorTargetRole, 'left-central');
  assert.equal(colors.getDiagnostics().capability.version, 1);
  assert.equal('firmwareVersion' in colors.getDiagnostics(), false);
});

test('Save captures the verified project before asynchronous re-read and does not use mutable caller data', async () => {
  const device = new Device('qmk'), colors = new Colors(new Transport(device), 'qmk');
  await colors.identify();
  const project = newProject('qmk'); project.layers[0][0].rgb = [1, 2, 3];
  await colors.preview(project);
  const expected = structuredClone(project), send = device.sendReport.bind(device);
  let release, entered, delayed = false;
  const gate = new Promise(resolve => { release = resolve; });
  const started = new Promise(resolve => { entered = resolve; });
  device.sendReport = async (id, request) => {
    if (!delayed && request[1] === 0xa7) { delayed = true; entered(); await gate; }
    return send(id, request);
  };
  device.requests.length = 0;
  const saving = colors.save(project);
  await started;
  project.layers[0][0].rgb = [100, 101, 102];
  release(); await saving;
  assert.deepEqual(device.project, expected);
  assert.equal(device.requests.length, 153);
  assert.equal(device.requests.at(-1)[1], 0xa6);
  assert.deepEqual(colors.snapshot, expected);
  await assert.rejects(colors.save(project), /changed since Apply/);
});


for (const platform of ['qmk', 'rmk']) {
  test(`${platform} Preview cannot bypass identification or foreign-device gates`, async () => {
    const device = new Device(platform), colors = new Colors(new Transport(device), platform);
    await assert.rejects(colors.preview(newProject(platform)), /Identify and read/);
    assert.equal(device.requests.length, 0);
    device.vendorId = 1;
    await assert.rejects(colors.identify(), /USB identity/);
    await assert.rejects(colors.preview(newProject(platform)), /Identify and read/);
    assert.equal(device.requests.length, 0);
  });

  test(`${platform} preview read timeout never retries writes and requires a fresh identification`, async () => {
    const device = new Device(platform), colors = new Colors(new Transport(device), platform);
    await colors.identify();
    const project = newProject(platform); project.layers[0][0].rgb = [1, 2, 3];
    const send = device.sendReport.bind(device);
    device.sendReport = async (id, request) => {
      if (request[1] !== 0xa7 || !device.writes) return send(id, request);
      device.requests.push(Array.from(request));
    };
    colors.transport.timeout = 5;
    device.requests.length = 0;
    await assert.rejects(colors.preview(project), /timeout/);
    assert.deepEqual(device.requests.map(r => r[1]), [0xa7, 0xa5, 0xa7]);
    assert.equal(colors.getDiagnostics().canSave, false);
    assert.equal(colors.getDiagnostics().transport.timeouts, 1);
    await assert.rejects(colors.save(project), /Apply and verify/);
    assert.equal(device.requests.length, 3);
    colors.transport.timeout = 2500; device.sendReport = send;
    await colors.identify();
    await colors.preview(project);
    await colors.save(project);
  });
}


class ExtendedDevice extends Device {
 constructor(){super('rmk');this.revision=7;this.prefs=[8,20,0,255,128,0,0,0];this.persisted=0;}
 emit(reply){const event=new Event('inputreport');event.data=new DataView(reply.buffer);this.dispatchEvent(event);}
 async sendReport(id,request){
  const command=request[1];
  if(![0xac,0xad,0xae,0xaf,0xb0].includes(command))return super.sendReport(id,request);
  this.requests.push(Array.from(request));const r=request.slice(),view=new DataView(r.buffer);
  if(command===0xac)r.set([2,0xac,80,67,79,76,1,2,1,8,72,1,0x99,1]);
  if(command===0xad){view.setUint16(2,0x0909,true);view.setUint16(4,0x0908,true);r[8]=2;r.set(this.prefs,9);r[17]=this.active??3;r[18]=1;view.setUint32(19,this.revision,true);}
  if(command===0xae){if(this.rejectDigest)r[0]=255;else{view.setUint32(3,layerDigest(this.project.layers[request[2]]),true);view.setUint32(7,this.revision,true);if(this.changeRevision)this.revision++;}}
  if(command===0xaf){this.prefs=Array.from(request.slice(2,10));this.revision++;}
  if(command===0xb0){if(view.getUint32(2,true)!==this.revision||this.rejectCommit)r[0]=255;else this.persisted++;}
  this.emit(r);
 }
}
test('extended status/preview are capability gated and fast Save checks all8 hashes before revision commit',async()=>{
 assert.equal(layerDigest(newProject('rmk').layers[0]),0xb9f17f74); // independent Python zlib CRC32 fixture
 const device=new ExtendedDevice(),colors=new Colors(new Transport(device),'rmk');await colors.identify();
 assert.equal(colors.capability.extended,1);assert.equal(colors.statusSnapshot.versions.right,0x0908);assert.equal(colors.statusSnapshot.rightSync,2);
 const project=newProject('rmk');await colors.preview(project);device.requests.length=0;await colors.save(project);
 assert.deepEqual(device.requests.map(r=>r[1]),[...Array(8).fill(0xae),0xb0]);assert.equal(device.persisted,1);assert.equal(colors.getDiagnostics().lastOperation.verification,'all-layer-digests-and-revision');
 const preferences={mode:3,brightness:91,hue:19,saturation:22,speed:45,zone:2,flags:3,timeout:1};await colors.previewPreferences(preferences);assert.deepEqual(colors.statusSnapshot.preferences,preferences);
 const old=new Colors(new Transport(new Device('rmk')),'rmk');await old.identify();await assert.rejects(old.refreshStatus(),/extended/);
});
test('extended Save digest mismatch, mid-read revision change and rejected B0 never retry or send A6',async()=>{
 for(const failure of ['palette','revision','commit']){
  const device=new ExtendedDevice(),colors=new Colors(new Transport(device),'rmk');await colors.identify();const project=newProject('rmk');await colors.preview(project);
  if(failure==='palette')device.project.layers[7][71].flags=1;if(failure==='revision')device.changeRevision=true;if(failure==='commit')device.rejectCommit=true;
  device.requests.length=0;await assert.rejects(colors.save(project));assert.equal(device.persisted,0);assert.equal(colors.verified,false);assert.equal(device.requests.filter(r=>r[1]===0xb0).length,failure==='commit'?1:0);assert.ok(device.requests.every(r=>r[1]!==0xa6));
 }
});
test('advertised digest rejection blocks both commits even with a matching palette',async()=>{
 for(const device of [new ExtendedDevice(),new AdvancedDevice()]){
  const colors=new Colors(new Transport(device),'rmk'),p=await colors.identify();
  await colors.preview(p);device.rejectDigest=true;device.requests.length=0;
  await assert.rejects(colors.save(p),/rejected/);
  assert.deepEqual(device.requests.map(r=>r[1]),[0xae]);
  assert.equal(colors.verified,false);
 }
});

test('Save with expected preferences rejects menu changes before saving and guards status-to-digest revision',async()=>{
 for(const failure of ['preferences','after-status','none']){
  const device=new ExtendedDevice(),colors=new Colors(new Transport(device),'rmk');await colors.identify();const project=newProject('rmk');await colors.preview(project);
  const expected=structuredClone(colors.statusSnapshot.preferences);
  if(failure==='preferences')device.prefs[1]=99;
  if(failure==='after-status'){const send=device.sendReport.bind(device);device.sendReport=async(id,request)=>{await send(id,request);if(request[1]===0xad)device.revision++;};}
  device.requests.length=0;
  if(failure==='none'){await colors.save(project,expected);assert.equal(device.requests.length,10);assert.equal(device.persisted,1);}
  else{await assert.rejects(colors.save(project,expected),/preferences changed|revision changed/);assert.equal(device.persisted,0);assert.ok(device.requests.every(r=>![0xb0,0xa6].includes(r[1])));}
 }
});


test('preferences-only saving uses identified palette without A4 and preserves the selected effect',async()=>{
 const device=new ExtendedDevice(),colors=new Colors(new Transport(device),'rmk');await colors.identify();device.requests.length=0;const prefs={mode:3,brightness:70,hue:0,saturation:255,speed:128,zone:0,flags:0,timeout:0};await colors.previewPreferences(prefs);await colors.save(newProject('rmk'),prefs);
 assert.equal(device.prefs[0],3);assert.equal(device.persisted,1);assert.ok(device.requests.every(r=>r[1]!==0xa4));
});


const systemDefaults=[0,0,0,128,1,0,0,0,0,1,1,1,0,0,0,0,1,1,0,255,0,1,2,3,4,5,6,7];
class AdvancedDevice extends ExtendedDevice{
 constructor(){super();this.slotData=Array.from({length:5},()=>[8,20,0,255,128]);this.active=0;this.system=[...systemDefaults];this.sysRevision=11;}
 async sendReport(id,request){const command=request[1];if(![0xac,0xb1,0xb2,0xb3,0xb4,0xb5].includes(command))return super.sendReport(id,request);this.requests.push(Array.from(request));const r=request.slice(),v=new DataView(r.buffer);
 if(command===0xac)r.set([2,0xac,80,67,79,76,1,2,1,8,72,1,0x99,1,1]);
 if(command===0xb1){r.set(this.slotData.flat(),2);r[27]=this.active;v.setUint32(28,this.revision,true);}
 if(command===0xb2){this.slotData=Array.from({length:5},(_,i)=>Array.from(request.slice(2+5*i,7+5*i)));this.active=request[27];this.prefs.splice(0,5,...this.slotData[this.active]);this.revision++;}
 if(command===0xb3){r.set(this.system,2);v.setUint16(30,this.sysRevision,true);}
 if(command===0xb4){this.system=Array.from(request.slice(2,30));this.sysRevision++;}
 if(command===0xb5){if(v.getUint16(2,true)!==this.sysRevision||v.getUint32(4,true)!==this.revision||this.rejectCommit)r[0]=255;else this.persisted++;}
 this.emit(r);}
}
test('advanced all-slot/system interface is read-only on identify, bounded on preview and revision guarded on Save all',async()=>{
 const device=new AdvancedDevice(),colors=new Colors(new Transport(device),'rmk');await colors.identify();assert.equal(colors.capability.advanced,1);assert.deepEqual(colors.systemSnapshot,systemDefaults);assert.ok(device.requests.every(r=>![0xb2,0xb4,0xb5].includes(r[1])));
 const slots=structuredClone(colors.slotsSnapshot),system=[...colors.systemSnapshot];slots.slots[4]=[3,77,12,23,34];system[0]=1;system[3]=42;const prefs=structuredClone(colors.statusSnapshot.preferences);await colors.previewExtensions(slots,system,prefs);assert.deepEqual(device.slotData[4],[3,77,12,23,34]);assert.equal(device.persisted,0);device.requests.length=0;await colors.saveAll(newProject('rmk'),prefs,slots,system);assert.equal(device.persisted,1);assert.equal(device.requests.at(-1)[1],0xb5);assert.ok(device.requests.every(r=>![0xa4,0xa6,0xb2,0xb4].includes(r[1])));
 device.rejectCommit=true;await assert.rejects(colors.saveAll(newProject('rmk'),prefs,slots,system));assert.equal(device.persisted,1);
});
test('advanced invalid permutations and slot bounds are rejected before writes',async()=>{
 const device=new AdvancedDevice(),colors=new Colors(new Transport(device),'rmk');await colors.identify();const system=[...systemDefaults];system[27]=6;device.requests.length=0;await assert.rejects(colors.previewExtensions(colors.slotsSnapshot,system),/permutation/);assert.equal(device.requests.length,0);
 const slots=structuredClone(colors.slotsSnapshot);slots.slots[2][1]=101;await assert.rejects(colors.previewExtensions(slots,systemDefaults),/slot/);assert.equal(device.requests.length,0);
});


test('Save all rejects unverified palette bytes and setting changes before any B5',async()=>{
 for(const field of ['palette','system','slots']){
 const device=new AdvancedDevice(),colors=new Colors(new Transport(device),'rmk');await colors.identify();const project=newProject('rmk'),slots=structuredClone(colors.slotsSnapshot),system=[...colors.systemSnapshot],prefs=structuredClone(colors.statusSnapshot.preferences);
 if(field==='palette')device.project.layers[7][71].flags=1;if(field==='system'){device.system[0]=1;device.sysRevision++;}if(field==='slots'){device.slotData[4][1]=77;device.revision++;}
 device.requests.length=0;await assert.rejects(colors.saveAll(project,prefs,slots,system));assert.ok(device.requests.every(r=>r[1]!==0xb5));assert.equal(device.persisted,0);
 }
});


test('Save all rejects a non-active slot changed between B1 and AD',async()=>{
 const device=new AdvancedDevice(),colors=new Colors(new Transport(device),'rmk');await colors.identify();const project=newProject('rmk'),slots=structuredClone(colors.slotsSnapshot),system=[...colors.systemSnapshot],prefs=structuredClone(colors.statusSnapshot.preferences);const send=device.sendReport.bind(device);device.sendReport=async(id,request)=>{await send(id,request);if(request[1]===0xb1){device.slotData[4][1]=77;device.revision++;}};device.requests.length=0;await assert.rejects(colors.saveAll(project,prefs,slots,system),/Settings changed/);assert.ok(device.requests.every(r=>r[1]!==0xb5));
});
test('Save verifies selected slots even without expected active preferences',async()=>{
 const device=new AdvancedDevice(),colors=new Colors(new Transport(device),'rmk');
 await colors.identify();
 const project=newProject('rmk');
 await colors.apply(project);
 await colors.save(project,undefined,colors.slotsSnapshot);
 assert.ok(device.requests.some(r=>r[1]===0xb0));
});

test('RC9.14 diagnostics distinguish active TRRS from presses received first by wire',async()=>{
 const device=new AdvancedDevice(),colors=new Colors(new Transport(device),'rmk');
 await colors.identify();
 assert.equal(colors.getDiagnostics().firmwareStatus.splitLink,null);
 const emit=device.emit.bind(device);
 device.emit=r=>{if(r[1]===0xad){r.set([14,9],2);r.set([1,3,52,18],28);}emit(r);};
 await colors.statusRequest();
 assert.deepEqual(colors.getDiagnostics().firmwareStatus.splitLink,{ble:true,trrs:true,wireFirstPresses:4660});
});

test('RC9.49 keeps display options on old profile preview and peak reset, rejects stale edits',async()=>{
 class DisplayDevice extends AdvancedDevice {
  config=[0,0,0,100,100,100,100,0,0,1,1];
  flags=0; resets=0;
  emit(r){if(r[1]===0xac)r[15]=1;super.emit(r);}
  async sendReport(id,request){
   const r=request.slice(),op=r[1];
   if(op===186&&r[2]===253){r[3]=49;this.emit(r);return;}
   if(op<182||op>185)return super.sendReport(id,request);
   if(op===182)r.set([...this.config,this.sysRevision,0,1,49,this.flags&255,this.flags>>8],2);
   if(op===183){
    assert.equal(r[13],this.sysRevision);assert.equal(r[16],49);
    if(r[19]===1)this.resets++;
    else {this.config=Array.from(r.slice(2,13));this.flags=r[17]|r[18]<<8;this.sysRevision++;}
   }
   if(op>=184)r[2]=1;
   this.emit(r);
  }
 }
 const device=new DisplayDevice(),c=new Colors(new Transport(device),'rmk');
 await c.identify();
 const next=[...c.linkSettings];assert.equal(next.length,19);
 next[11]=1;next[18]=1;
 await c.previewLink(next);
 const bits=device.flags;assert.ok(bits);
 await c.previewLink(next.slice(0,11));
 await c.resetPeak();assert.equal(device.resets,1);assert.equal(device.flags,bits);
 device.flags=0;await assert.rejects(c.previewLink(next));assert.equal(device.flags,0);
});

test('RC9.20 link settings require a matching readback and reject stale save',async()=>{
 class LinkDevice extends AdvancedDevice {
  config=[0,0,0,100,100,100,100,0,0,1,1];
  emit(r){if(r[1]===0xac)r[15]=1;super.emit(r);}
  async sendReport(id,request){
   const r=request.slice(),op=r[1];
   if(op<182||op>185)return super.sendReport(id,request);
   if(op===182)r.set([...this.config,this.sysRevision,0,1],2);
   if(op===183){assert.equal(r[13],this.sysRevision++);this.config=Array.from(r.slice(2,13));}
   if(op>=184)r[2]=1;
   this.emit(r);
  }
 }
 const device=new LinkDevice(),c=new Colors(new Transport(device),'rmk');
 await c.identify();
 assert.equal(c.linkStats.mvRight,null);
 const next=[2,2,1,100,80,100,100,1,2,1,1];
 await assert.rejects(c.previewLink([...next,0]));
 await c.previewLink(next);
 assert.deepEqual(c.linkSettings,next);
 const save=()=>c.saveAll(newProject('rmk'),c.statusSnapshot.preferences,c.slotsSnapshot,c.systemSnapshot);
 await save();assert.equal(c.linkUnsaved,false);
 device.config[0]=1;await assert.rejects(save(),/link settings/);
 assert.equal(device.persisted,1);
});

test('RC9.26 activity reads dates, error ages and 60 counters only on request',async()=>{
 class ActivityDevice extends AdvancedDevice {
  emit(r){if(r[1]===0xac)r.set([1,1],15);super.emit(r);}
  async sendReport(id,request){
   const r=request.slice(),op=r[1],v=new DataView(r.buffer);
   if(op<182||op>187)return super.sendReport(id,request);
   if(op===182)r.set([0,3,1,100,100,100,100,0,0,1,45,this.sysRevision,0,1],2);
   if(op===184||op===185)r[2]=1;
   if(op===185){r[21]=3;v.setUint16(22,512,true);v.setUint16(24,0x91a,true);}
   if(op===186){
    if(!r[2])r.set([19,255,1],3);
    else if(r[2]<3){r[3]=1;if(r[2]===1){v.setUint16(4,20000,true);v.setUint32(6,123456,true);v.setUint32(10,80000,true);v.setUint16(13,123,true);v.setUint16(15,1000,true);}}
    else for(let j=0;j<6;j++)v.setUint32(4+j*4,6*(r[2]-3)+j,true);
   }
   if(op===187){this.date=v.getUint32(2,true);this.sec=v.getUint32(6,true);}
   this.emit(r);
  }
 }
 const device=new ActivityDevice(),c=new Colors(new Transport(device),'rmk');
 await c.identify();assert.equal(c.linkStats.receiverStack,2048);assert.equal(c.linkStats.receiverVersion,0x91a);
 assert.equal(device.date,undefined);
 const a=await c.activity(true,new Date(2026,0,1,10,20,30));
 assert.equal(device.sec,37230);assert.equal(device.date,20454);
 assert.deepEqual(a.days,[{date:'2024-10-04',chars:123456,seconds:80000,peak:123,presses:1000}]);
 assert.deepEqual(a.heat,Array.from({length:60},(_,i)=>i));
 assert.deepEqual(a.errors,[{code:19,age:511}]);
});

test('RC9.31 stale system, slot or Vial preferences block writes and preserve the connection',async()=>{
 for(const field of ['system','slot','prefs']){
   const device=new AdvancedDevice(),c=new Colors(new Transport(device),'rmk');
   await c.identify();
   const system=[...c.systemSnapshot],slots=structuredClone(c.slotsSnapshot),prefs=c.statusSnapshot.preferences;
   if(field==='system')device.system[0]=1;
   if(field==='slot')device.slotData[2][1]=99;
   if(field==='prefs')device.prefs[1]=80;
   device.requests.length=0;
   await assert.rejects(c.previewExtensions(slots,system,prefs),/changed on the keyboard/);
   await assert.rejects(c.previewPreferences(prefs),/changed on the keyboard/);
   assert.ok(device.requests.every(r=>![0xb2,0xb4,0xaf].includes(r[1])));
   assert.equal(c.verified,true);
   if(field==='prefs'){
     await assert.rejects(c.refreshStatus(),/Settings changed/);
     device.slotData[device.active][1]=80;
   }
   await c.refreshStatus();
   assert.deepEqual(c.systemSnapshot,device.system);
 }
});
test('RC9.31 activity retries mixed pages without repeating a clock write',async()=>{
 const device=new AdvancedDevice(),c=new Colors(new Transport(device),'rmk');
 await c.identify();c.capability.link=2;
 let starts=0,clock=0;
 c.transport.exchange=async bytes=>{
   if(bytes[1]===187){clock++;return;}
   const r=new Uint8Array(32);
   if(bytes[2]===0)r[27]=++starts;
   else r[30]=starts===1&&bytes[2]===5?9:starts;
   r[4]=starts;return r;
 };
 const report=await c.activity(true,new Date(2026,1,1));
 assert.equal(clock,1);assert.equal(starts,2);
 assert.equal(report.heat.length,60);assert.equal(report.heat[0],2);
});
test('RC9.31 refresh includes live B6 and wide transport counters',async()=>{
 const c=new Colors(new Transport(new AdvancedDevice()),'rmk');
 await c.identify();c.capability.link=2;
 c.statusRequest=async()=>{};
 c.transport.exchange=async bytes=>{
   const r=new Uint8Array(32);r[2]=1;
   if(bytes[1]===182)r.set([0,3,1,100,100,100,100,0,0,1,45,2,0,1],2);
   if(bytes[1]===185)r[26]=1;
   if(bytes[1]===186)new DataView(r.buffer).setUint32(3,70000,true);
   return r;
 };
 await c.readLink();assert.equal(c.linkSettings[1],3);assert.equal(c.linkStats.frames.physical,70000);
});

test('RC9.37 interrupted preview and checked downgrade never fall back to unguarded writes',async()=>{
 class Guarded extends AdvancedDevice {
   async sendReport(id,r){
     const op=r[1],v=new DataView(r.buffer);
     if(![0xbd,0xbe,0xbf,0xbc].includes(op))return super.sendReport(id,r);
     this.requests.push(Array.from(r));
     if(op===0xbe)this.sysRevision++;
     const reply=r.slice();
     if(op===0xbf&&v.getUint16(10,true)!==this.sysRevision)reply[0]=255;
     if(op===0xbc){
       assert.equal(v.getUint16(2,true),this.sysRevision);
       assert.equal(v.getUint32(4,true),this.revision);this.persisted++;
     }
     this.emit(reply);
   }
 }
 const device=new Guarded(),c=new Colors(new Transport(device),'rmk');
 await c.identify();c.capability.guarded=true;device.requests=[];
 await assert.rejects(c.previewExtensions(c.slotsSnapshot,c.systemSnapshot,c.statusSnapshot.preferences),/Preview rejected/);
 assert.equal(c.verified,true);
 assert.deepEqual(device.requests.slice(-3).map(r=>r[1]),[0xbd,0xbe,0xbf]);
 await c.saveAll(c.snapshot,c.statusSnapshot.preferences,c.slotsSnapshot,c.systemSnapshot,true);
 assert.equal(device.requests.filter(r=>r[1]===0xae).length,8);
 assert.equal(device.requests.at(-1)[1],0xbc);assert.equal(device.persisted,1);
});

test('RC9.49 link options round trip and reject unsupported bits',async()=>{
 const {validateLink,encodeDisplay,decodeDisplay}=await import('../web/link.mjs');
 const link=[0,3,1,100,100,100,100,0,0,1,45];
 assert.deepEqual(validateLink(link),link);
 for(let i=0;i<4096;i++){
   if((i&3)===3)assert.throws(()=>decodeDisplay(i));
   else assert.equal(encodeDisplay([...link,...decodeDisplay(i)]),i);
 }
 assert.throws(()=>decodeDisplay(4096));
 assert.throws(()=>encodeDisplay([...link,2,3,3,1,1,1,4,0]));
});

test('stale tab cannot overwrite an adjacent LED even after status refresh or a reused revision',async()=>{
 for(const method of ['preview','apply']){
  for(const d of [new Device('qmk'),new Device('rmk'),new ExtendedDevice(),new AdvancedDevice()]){
   const open=()=>new Colors(new Transport(d),d.platform);
   const one=open(),two=open(),p=await one.identify(),q=await two.identify();
   p.layers[7][71].rgb=[11,12,13];q.layers[7][70].rgb=[4,5,6];q.layers[0][0].blink=[8,9,10];
   await one[method](p);
   if(two.capability.extended){d.revision++;await assert.rejects(two.refreshStatus(),/Palette changed/);}
   const writes=d.writes;d.requests=[];
   await assert.rejects(two[method](q),/Palette changed/);
   assert.equal(d.writes,writes);assert.deepEqual(d.project,p);
   assert.ok(d.requests.every(r=>![0xa4,0xbf,0xb0,0xa6].includes(r[1])));
   assert.equal(two.verified,true);
   if(two.capability.extended)d.revision--;
   await assert.rejects(two[method](q),/Palette changed/);
   const merged=await two.identify();merged.layers[7][70].rgb=[4,5,6];await two[method](merged);
   assert.deepEqual(d.project,merged);
  }
 }
});

test('USB lock spans read, write and activation with no deferred second-tab write',async t=>{
 const previous=Object.getOwnPropertyDescriptor(globalThis,'navigator');
 let held=false;
 const locks={async request(name,options,fn){
  assert.equal(name,'pandakb-colors-hid');assert.equal(options.ifAvailable,true);
  if(held)return fn(null);
  held=true;try{return await fn({name});}finally{held=false;}
 }};
 Object.defineProperty(globalThis,'navigator',{configurable:true,value:{locks}});
 t.after(()=>previous?Object.defineProperty(globalThis,'navigator',previous):delete globalThis.navigator);
 const d=new AdvancedDevice(),a=new Colors(new Transport(d),'rmk'),b=new Colors(new Transport(d),'rmk');
 const p=await a.identify(),q=await b.identify();p.layers[0][0].rgb=[1,2,3];q.layers[0][1].rgb=[3,4,5];
 const send=d.sendReport.bind(d);d.sendReport=(id,r)=>{assert.equal(held,true);return send(id,r);};
 const pending=a.preview(p);
 await assert.rejects(b.apply(q),/Another Colors tab/);await pending;
 assert.equal(held,false);assert.equal(d.writes,1);assert.deepEqual(d.project,p);
 await assert.rejects(b.apply(q),/Palette changed/);
 await a.previewPreferences({...a.statusSnapshot.preferences,brightness:22});
 await a.apply(p);assert.equal(d.writes,1);
});

test('BA 253 marker gates diagnostics, including zero and unavailable readings',async()=>{
 const device=new AdvancedDevice(),c=new Colors(new Transport(device),'rmk');
 await c.identify();c.linkSettings=Array(19).fill(0);
 let extra=[];
 const send=device.sendReport.bind(device);
 device.sendReport=async(id,r)=>{
  if(r[1]<184||r[1]>186)return send(id,r);
  const reply=r.slice();
  if(r[1]===186&&r[2]===252)reply.set([57,3,2,1,2,4,0,1,2,0,255,255],3);
  else if(r[1]===186){assert.equal(r[2],253);reply[3]=49;reply.set(extra,23);}
  else reply[2]=1;
  device.emit(reply);
 };
 for(const [bytes,expected] of [
  [[53,0,0,0,0,0,0,0],{fps:0,ageMs:0,initialSyncMs:0,overflows:0}],
  [[53,30,254,255,1,2,0,1],{fps:30,ageMs:65534,initialSyncMs:513,overflows:256}],
  [[53,255,255,255,255,255,255,255],{fps:null,ageMs:null,initialSyncMs:null,overflows:65535}],
  [[],undefined]
 ]){
  extra=bytes;await c.metricsRequest();assert.deepEqual(c.getDiagnostics().link.display,expected);
  assert.equal(c.getDiagnostics().link.paths,undefined);
 }
 extra=[53,0,0,0,0,0,0,0,57];await c.metricsRequest();
 assert.deepEqual(c.getDiagnostics().link.paths,{ble:true,trrs:true,last:'TRRS',left:{rx:513,tx:4},right:{rx:2,tx:65535}});
});

test('connection backup and refresh reject mixed profiles, stale revisions and unready link atomically',async()=>{
 class BackupDevice extends AdvancedDevice {
   emit(r){
     if(r[1]===0xac)r[15]=1;
     if(r[1]===0xb1&&this.fault==='slot revision')r[28]++;
     if(r[1]===0xb1&&this.fault==='slot values')r[3]++;
     if(r[1]===0xb1&&this.fault==='profile')r[27]=1;
     if(r[1]===0xae&&r[2]===7){
       if(this.fault==='digest')r[3]++;
       if(this.fault==='palette revision')r[7]++;
       if(this.fault==='late switch')this.active=2;
     }
     super.emit(r);
   }
   async sendReport(id,r){
     if(r[1]===0xb6)r.set([0,0,0,100,100,100,100,0,0,1,1,this.sysRevision+Number(this.fault==='system'),0,Number(this.fault!=='ready')],2);
     else if([0xb8,0xb9].includes(r[1]))r[2]=1;
     else return super.sendReport(id,r);
     this.emit(r);
   }
 }
 for(const fault of ['slot revision','slot values','profile','digest','palette revision','late switch','system','ready']){
   const device=new BackupDevice(),c=new Colors(new Transport(device),'rmk');
   device.fault=fault;
   await assert.rejects(c.identify(),/changed/);
   assert.equal(c.verified,false);assert.equal(c.snapshot,undefined);
   device.fault=null;device.active=0;await c.identify();
   const state=()=>structuredClone([c.snapshot,c.baseline,c.statusSnapshot,c.slotsSnapshot,c.systemSnapshot,c.linkSettings]);
   const original=state();device.system[0]=1;device.sysRevision++;device.fault=fault;
   await assert.rejects(c.refreshStatus(),/changed/);
   assert.deepEqual(state(),original);assert.equal(c.verified,true);
   device.fault=null;device.active=3;device.revision++;
   await c.refreshStatus();assert.equal(c.slotsSnapshot.active,3);assert.equal(c.systemSnapshot[0],1);
   assert.equal(device.writes,0);assert.equal(device.persisted,0);
 }
});
