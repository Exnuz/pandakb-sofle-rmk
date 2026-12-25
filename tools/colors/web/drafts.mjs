// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
import { profiles, validateProject } from './protocol.mjs';

export const DRAFT_VERSION = 1;
export function draftKey(platform) {
  if (!profiles[platform]) throw new Error('Unknown draft platform');
  return `pandakb-colors:draft:${platform}`;
}

// Storage is resolved lazily: browsers can deny even access to localStorage.
// A failed load/save never changes the editor's working project.
export class Drafts {
  constructor(storage = () => globalThis.localStorage) { this.storage = storage; }
  load(platform) {
    let text;
    try { text = this.storage().getItem(draftKey(platform)); }
    catch { throw new Error('Local drafts are unavailable in this browser. Export a project file to keep your work.'); }
    if (text === null) return null;
    try {
      const draft = JSON.parse(text);
      if (draft?.format !== 'pandakb-colors-draft' || draft.version !== DRAFT_VERSION
          || typeof draft.savedAt !== 'string' || !Number.isFinite(Date.parse(draft.savedAt))) throw new Error();
      return { project: validateProject(draft.project, platform), savedAt: draft.savedAt };
    } catch { throw new Error('The saved local draft is damaged or uses an unsupported version. Your current project is unchanged.'); }
  }
  save(project) {
    const canonical = validateProject(project);
    const draft = { format: 'pandakb-colors-draft', version: DRAFT_VERSION,
      savedAt: new Date().toISOString(), project: canonical };
    try { this.storage().setItem(draftKey(canonical.platform), JSON.stringify(draft)); }
    catch { throw new Error('Could not save the local draft: browser storage may be full or blocked. Export a project file to keep your work.'); }
    return { project: canonical, savedAt: draft.savedAt };
  }
}
