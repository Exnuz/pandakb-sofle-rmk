// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
import { validateProject } from './protocol.mjs';
const copy = value => structuredClone(value);
function indexes(selection) {
  const result = [...new Set(selection)];
  if (!result.length || result.some(i => !Number.isInteger(i) || i < 0 || i >= 72)) throw new Error('Select valid LEDs first.');
  return result.sort((a,b)=>a-b);
}
export function copySelection(project, layer, selection) {
  const source = validateProject(project), ids = indexes(selection);
  return ids.map(i => copy(source.layers[layer][i]));
}
export function pasteSelection(project, layer, selection, clipboard) {
  const next = validateProject(project), ids = indexes(selection);
  if (!Array.isArray(clipboard) || !clipboard.length || (clipboard.length !== 1 && clipboard.length !== ids.length)) throw new Error('Select the same number of LEDs as the copied selection, or copy one LED to fill a selection.');
  ids.forEach((id,i)=>{next.layers[layer][id]=copy(clipboard[clipboard.length===1 ? 0 : i]);});
  return validateProject(next);
}
export function mirrorSelection(project, layer, selection) {
  const next=validateProject(project), ids=indexes(selection);
  // The documented Panda72 map places matching left/right LEDs 36 apart.
  for(const id of ids) next.layers[layer][id<36 ? id+36 : id-36]=copy(project.layers[layer][id]);
  return next;
}
export function gradientSelection(project,layer,selection,start,end,board,axis='x') {
  const next=validateProject(project), ids=indexes(selection);
  if(!['x','y'].includes(axis) || !Array.isArray(board?.leds) || board.leds.length!==72) throw new Error('Unsupported gradient map.');
  for(const color of [start,end]) if(!Array.isArray(color)||color.length!==3||!color.every(v=>Number.isInteger(v)&&v>=0&&v<=255)) throw new Error('Invalid gradient color.');
  const values=ids.map(id=>board.leds[id][axis]), low=Math.min(...values), span=Math.max(...values)-low;
  ids.forEach(id=>{const t=span ? (board.leds[id][axis]-low)/span : 0;next.layers[layer][id].rgb=start.map((v,c)=>Math.round(v+(end[c]-v)*t));});
  return next;
}
export class ProjectLibrary {
  constructor(storage=()=>globalThis.localStorage){this.storage=storage;}
  key(platform){return `pandakb-colors:projects:${platform}`;}
  list(platform){
    let raw;try{raw=this.storage().getItem(this.key(platform));}catch{throw new Error('Project library storage is unavailable. Export a file instead.');}
    if(raw===null)return [];
    try{const value=JSON.parse(raw);if(value.format!=='pandakb-color-library'||value.version!==1||!Array.isArray(value.projects)||value.projects.length>8)throw new Error();
      return value.projects.map(entry=>{if(typeof entry.name!=='string'||!entry.name.trim()||entry.name.length>60||typeof entry.savedAt!=='string'||!Number.isFinite(Date.parse(entry.savedAt)))throw new Error();return {name:entry.name,savedAt:entry.savedAt,project:validateProject(entry.project,platform),...(entry.preferences ? {preferences:validatePreferences(entry.preferences)} : {})};});
    }catch{throw new Error('The saved project library is damaged or unsupported. It has been preserved; use file Export for current work.');}
  }
  save(name,project,preferences){const value=validateProject(project),label=String(name).trim();if(!label||label.length>60)throw new Error('Use a project name of 1–60 characters.');
    const entries=this.list(value.platform),index=entries.findIndex(e=>e.name===label);if(index<0&&entries.length>=8)throw new Error('This profile already has 8 projects. Delete a saved project or export a file.');
    const entry={name:label,savedAt:new Date().toISOString(),project:value,...(preferences ? {preferences:validatePreferences(preferences)} : {})};if(index<0)entries.push(entry);else entries[index]=entry;
    this.write(value.platform,entries);return entry;
  }
  remove(platform,name){const entries=this.list(platform);this.write(platform,entries.filter(e=>e.name!==name));}
  write(platform,projects){try{this.storage().setItem(this.key(platform),JSON.stringify({format:'pandakb-color-library',version:1,projects}));}catch{throw new Error('Project library storage is full or blocked. Existing saved projects and working edits remain unchanged. Export a file instead.');}}
}

export function validatePreferences(value) {
  const limits={mode:16,brightness:100,hue:255,saturation:255,speed:255,zone:2,flags:3,timeout:3};
  const out={};for(const [key,max] of Object.entries(limits)){if(!Number.isInteger(value?.[key])||value[key]<0||value[key]>max)throw new Error(`Invalid RGB preference: ${key}`);out[key]=value[key];}return out;
}
export function profileBundle(project,preferences) {return {format:'pandakb-rgb-profile',version:1,project:validateProject(project),preferences:validatePreferences(preferences),scope:'Palette and active RGB preferences only; excludes Vial layout, other RGB slots, stats and wireless bonds.'};}
export function validateBundle(value,platform){if(value?.format!=='pandakb-rgb-profile'||value.version!==1)throw new Error('Unsupported RGB profile file.');return profileBundle(validateProject(value.project,platform),value.preferences);}
