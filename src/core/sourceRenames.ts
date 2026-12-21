// Source ids (readouts and sources.rs) that were renamed, old → new: the user's saved choices (HUD
// user items, Tuning graph lines, profiles) keep the old id and are read with the new one.
const RENAMED = new Map<string, string>([
  // Issue #199: RC input 3 by its RC3_* parameters, not Mission Planner's name.
  ["ch3percent", "rcin3Percent"],
]);

/** The id a saved source id has now. */
export const currentSourceId = (id: string): string => RENAMED.get(id) ?? id;
