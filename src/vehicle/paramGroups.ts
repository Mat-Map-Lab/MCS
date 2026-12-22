// User parameter groups (besides favorites): named lists of parameter names, e.g. "Tuning",
// "Failsafes". Added to from the parameter right-click menu; shown in the parameter tree and the
// Param Groups panel (which can also add, rename and delete groups). Kept in settings, by name
// only, so they work for any vehicle / file.
import { t } from "@lingui/core/macro";
import { getSetting, setSetting, useSetting } from "../core/settings";

export interface ParamGroup {
  name: string;
  /** Parameter names, in the order they were added. */
  params: string[];
}

const KEY = "params.groups";
/** Groups a new user starts with. */
const STARTER_GROUPS = 3;
export const MAX_GROUPS = 20;

function read(): ParamGroup[] {
  const saved = getSetting<ParamGroup[] | null>(KEY, null);
  if (!Array.isArray(saved)) return Array.from({ length: STARTER_GROUPS }, (_, i) => ({ name: `Group ${i + 1}`, params: [] }));
  return saved.map((g, i) => ({
    name: typeof g?.name === "string" && g.name.trim() ? g.name : `Group ${i + 1}`,
    params: Array.isArray(g?.params) ? g.params.filter((p) => typeof p === "string") : [],
  }));
}

export function useParamGroups(): ParamGroup[] {
  useSetting(KEY, null); // re-render on change
  return read();
}

const write = (groups: ParamGroup[]) => setSetting(KEY, groups);

/** A group's name as shown: a built-in "Group N" (stored in English) in the UI's language, a
 *  name the user gave as it is. */
export function groupLabel(name: string): string {
  const m = /^Group (\d+)$/.exec(name);
  if (!m) return name;
  const n = m[1];
  return t({ message: `Group ${n}`, comment: "a parameter group the user hasn't renamed" });
}

export function addToGroup(index: number, name: string) {
  const g = read();
  if (!g[index] || g[index].params.includes(name)) return;
  g[index] = { ...g[index], params: [...g[index].params, name] };
  write(g);
}

export function removeFromGroup(index: number, name: string) {
  const g = read();
  if (!g[index]) return;
  g[index] = { ...g[index], params: g[index].params.filter((p) => p !== name) };
  write(g);
}

export function renameGroup(index: number, name: string) {
  const g = read();
  const n = name.trim();
  if (!g[index] || !n) return;
  g[index] = { ...g[index], name: n.slice(0, 40) };
  write(g);
}

/** Add an empty group ("Group N", N not already used); returns its index, or -1 at the limit. */
export function newGroup(): number {
  const g = read();
  if (g.length >= MAX_GROUPS) return -1;
  let n = g.length + 1;
  while (g.some((x) => x.name === `Group ${n}`)) n++;
  write([...g, { name: `Group ${n}`, params: [] }]);
  return g.length;
}

/** Delete a group (its parameters are untouched; only the list goes). */
export function deleteGroup(index: number) {
  const g = read();
  if (!g[index]) return;
  write(g.filter((_, i) => i !== index));
}

/** Tree / filter key for a group ("@group:0") or favorites ("@fav"); prefixes are never "@…". */
export const groupKey = (index: number) => `@group:${index}`;
export const FAV_KEY = "@fav";
export const groupIndexOf = (key: string): number | null => (key.startsWith("@group:") ? Number(key.slice(7)) : null);
