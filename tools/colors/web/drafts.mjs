// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
import { profiles, validateProject } from './protocol.mjs';

export const DRAFT_VERSION = 1;
export class DraftConflict extends Error {
  constructor(token) { super('An existing local draft has not been restored, or another tab changed it.'); this.token = token; }
}
export function draftKey(platform) {
  if (!profiles[platform]) throw new Error('Unknown draft platform');
  return `pandakb-colors:draft:${platform}`;
}

// Storage is resolved lazily: browsers can deny even access to localStorage.
// A failed load/save never changes the editor's working project.
export class Drafts {
  constructor(storage = () => globalThis.localStorage) { this.storage = storage; this.written = new Map(); }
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
  adopt(project) {
    const canonical = validateProject(project), text = this.storage().getItem(draftKey(canonical.platform));
    if (text !== null) {
      let same = false;
      try { const old = JSON.parse(text); same = old.version === DRAFT_VERSION && old.format === 'pandakb-colors-draft' && JSON.stringify(validateProject(old.project, canonical.platform)) === JSON.stringify(canonical); } catch {}
      if (!same) throw new DraftConflict(text);
      this.written.set(canonical.platform, text);
    }
  }
  save(project, { replaceToken } = {}) {
    const canonical = validateProject(project);
    const draft = { format: 'pandakb-colors-draft', version: DRAFT_VERSION,
      savedAt: new Date().toISOString(), project: canonical };
    let storage, previous;
    try { storage = this.storage(); previous = storage.getItem(draftKey(canonical.platform)); }
    catch { throw new Error('Local drafts are unavailable in this browser. Export a project file to keep your work.'); }
    if (previous !== null && previous !== this.written.get(canonical.platform) && previous !== replaceToken) {
      let same = false;
      try { const old = JSON.parse(previous); same = old.format === draft.format && old.version === DRAFT_VERSION && JSON.stringify(validateProject(old.project, canonical.platform)) === JSON.stringify(canonical); } catch {}
      if (!same) throw new DraftConflict(previous);
    }
    const text = JSON.stringify(draft);
    try { storage.setItem(draftKey(canonical.platform), text); this.written.set(canonical.platform, text); }
    catch { throw new Error('Could not save the local draft: browser storage may be full or blocked. Export a project file to keep your work.'); }
    return { project: canonical, savedAt: draft.savedAt };
  }
}
