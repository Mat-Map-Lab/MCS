// The two groups of mission lists a map can draw (listLayers.ts): what is on the vehicle (as read
// from it, never editable) and the plan (MCS's own lists, edited in Plan mode). Every marker an
// overlay makes carries its group's class (lg-vehicle / lg-plan), so the Layers panel hides one
// group's markers without the other's (styles.css, "Hidden data layers").
export type LayerGroup = "vehicle" | "plan";

/** How strongly a list's lines are drawn: "loud" (the vehicle's, with the plan drawn too: what the
 *  aircraft will fly stands out), "quiet" (the plan's, beside the vehicle's: dashed, thinner),
 *  else "normal". */
export type Emphasis = "normal" | "loud" | "quiet";

export const groupClass = (g: LayerGroup | undefined) => (g ? ` lg-${g}` : "");
