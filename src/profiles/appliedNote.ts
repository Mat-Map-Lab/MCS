// What the window shows after the reload that applied a UI profile: which parts came in and what
// couldn't. Tiny on purpose: LayoutView reads it at startup; the profile code loads on demand.
import { createStore } from "../core/store";

export const APPLIED_NOTE_KEY = "mcs.profile.applied";

export interface AppliedNote {
  name: string;
  applied: string[];
  warnings: string[];
}

export const appliedNoteStore = createStore<AppliedNote | null>(null);

/** The note left by applyImport before the reload, once (then it's gone). */
export function takeAppliedNote(): AppliedNote | null {
  try {
    const raw = sessionStorage.getItem(APPLIED_NOTE_KEY);
    if (!raw) return null;
    sessionStorage.removeItem(APPLIED_NOTE_KEY);
    const n = JSON.parse(raw) as Partial<AppliedNote>;
    return { name: String(n.name ?? "profile"), applied: Array.isArray(n.applied) ? n.applied.map(String) : [], warnings: Array.isArray(n.warnings) ? n.warnings.map(String) : [] };
  } catch {
    return null;
  }
}
