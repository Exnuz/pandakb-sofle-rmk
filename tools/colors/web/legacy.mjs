// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
// Independent conversion of an exported data schema; no historical editor code.
import { newProject, validateProject } from './protocol.mjs';

export const LEGACY_FORMAT = 'webgui-key-colors-v1';

function table(value, label) {
  if (!Array.isArray(value) || value.length !== 8
      || value.some(row => !Array.isArray(row) || row.length !== 72)) {
    throw new Error(`Legacy ${label} must contain exactly 8 layers of 72 LEDs. Partial imports are unsupported.`);
  }
  return value;
}

function rgb(value, label) {
  if (typeof value !== 'string' || !/^#[0-9a-f]{6}$/i.test(value)) {
    throw new Error(`Invalid legacy ${label}; expected #RRGGBB.`);
  }
  return [1, 3, 5].map(offset => Number.parseInt(value.slice(offset, offset + 2), 16));
}

/** Inspect and validate offline. The returned project must not be applied to HID here. */
export function inspectLegacy(value, platform) {
  if (value?.format !== LEGACY_FORMAT || value.ledCount !== 72 || value.layerCount !== 8) {
    throw new Error('Unsupported legacy format or dimensions. Expected webgui-key-colors-v1, 72 LEDs and 8 layers.');
  }
  const project = newProject(platform);
  const colors = table(value.colors, 'colors');
  const flags = table(value.lockFlags, 'lockFlags');
  const blink = value.blinkColors === undefined ? undefined : table(value.blinkColors, 'blinkColors');
  for (let layer = 0; layer < 8; layer++) {
    for (let index = 0; index < 72; index++) {
      const flag = flags[layer][index];
      if (!Number.isInteger(flag) || flag < 0 || flag > 15) {
        throw new Error(`Invalid legacy flags at layer ${layer}, LED ${index}.`);
      }
      project.layers[layer][index] = {
        rgb: rgb(colors[layer][index], 'color'),
        blink: blink ? rgb(blink[layer][index], 'blink color') : [0, 0, 0],
        flags: flag,
      };
    }
  }
  const warnings = ['Legacy exports do not identify a verified LED map or controller platform. Confirm the Panda Sofle RGB 72-LED ordering.'];
  if (!blink) warnings.push('This export has no blinkColors field. Blink colors are set to black.');
  return {
    project: validateProject(project, platform),
    warnings,
    source: {
      format: LEGACY_FORMAT,
      keyboardName: typeof value.keyboardName === 'string' ? value.keyboardName.slice(0, 160) : 'Unknown',
    },
  };
}

export function convertLegacy(value, platform, options = {}) {
  const inspected = inspectLegacy(value, platform);
  if (options.confirmedMap !== true) {
    throw new Error('Confirm the legacy file uses the Panda Sofle RGB 72-LED map before conversion.');
  }
  return inspected;
}
