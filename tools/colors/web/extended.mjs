// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
import {validateProject} from './protocol.mjs';
import {validatePreferences} from './editor.mjs';
export const systemFields=[['Power',2],['OLED sleep',3],['Menu timeout',3],['Contrast',255,1],['OLED enabled',1],['Pet animation',2],['Pet gear',6],['Idle gestures',3],['Debounce',3],['Mouse speed',2],['Scroll speed',2],['Mouse acceleration',1],['RGB animation',2],['Award duration',3],['Graph period',2],['Graph autoscale',1],['Record marker',1],['Comparison',1],['Page auto-return',3],['Page mask',255,1]];
export function validateSlots(value){if(!Array.isArray(value?.slots)||value.slots.length!==5||!Number.isInteger(value.active)||value.active<0||value.active>4)throw new Error('Expected 5 RGB slots and active slot 0–4.');const slots=value.slots.map(slot=>{if(!Array.isArray(slot)||slot.length!==5||slot.some((v,i)=>!Number.isInteger(v)||v<0||v>[16,100,255,255,255][i]))throw new Error('Invalid RGB slot.');return [...slot];});return {slots,active:value.active};}
export function validateSystem(value){if(!Array.isArray(value)||value.length!==28)throw new Error('Expected 28 system bytes.');systemFields.forEach(([,max,min=0],i)=>{if(!Number.isInteger(value[i])||value[i]<min||value[i]>max)throw new Error(`Invalid system field ${i}.`);});if(!(value[19]&1))throw new Error('Speed page must remain enabled.');const order=value.slice(20);if(new Set(order).size!==8||order.some(v=>!Number.isInteger(v)||v<0||v>7))throw new Error('Page order must be a permutation of 0–7.');return [...value];}
export function deviceBundle(project,preferences,slots,system){return {format:'pandakb-device-profile',version:1,project:validateProject(project),preferences:validatePreferences(preferences),slots:validateSlots(slots),system:validateSystem(system),scope:'Colors, 5 RGB slots and supported system settings only. Excludes Vial layout, stats and wireless bonds.'};}
export function validateDeviceBundle(value,platform){if(value?.format!=='pandakb-device-profile'||value.version!==1)throw new Error('Unsupported device profile.');const bundle=deviceBundle(validateProject(value.project,platform),value.preferences,value.slots,value.system);
  const active=bundle.slots.slots[bundle.slots.active];
  if(['mode','brightness','hue','saturation','speed'].some((key,i)=>bundle.preferences[key]!==active[i]))
    throw new Error('Active RGB slot differs from RGB preferences.');
  return bundle;
}
export function paletteDiff(project,ram){if(!ram)return null;let leds=0,fields=0;project.layers.forEach((layer,l)=>layer.forEach((led,i)=>{let changed=false;for(const key of ['rgb','blink','flags'])if(JSON.stringify(led[key])!==JSON.stringify(ram.layers[l][i][key])){fields++;changed=true;}if(changed)leds++;}));return {leds,fields};}

export const pageNames=['Speed','Session','Total','Level','Hands','Combo','Awards','Fingers'];
export const systemOptions={0:['Auto','Eco','Normal'],1:['Auto','Short','Long','Never'],2:['30 seconds','10 seconds','60 seconds','Never'],4:['Off','On'],5:['Normal','Slow','Still'],6:['Plain','Glasses','Headphones','Crown','Top hat','Microphone','Flower'],7:['Normal','Rare','Often','Off'],8:['8 ms','5 ms','12 ms','16 ms'],9:['Slow','Normal','Fast'],10:['Slow','Normal','Fast'],11:['Off','On'],12:['Normal','Slow','Still'],13:['Normal','Short','Long','Off'],14:['60 seconds','30 seconds','120 seconds'],15:['Off','On'],16:['Off','On'],17:['Off','On'],18:['Off','10 seconds','30 seconds','60 seconds']};
