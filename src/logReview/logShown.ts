// The log each Log Map last moved to, in 2D or 3D (a .tlog linked is the same log: the view stays;
// a map back in Review mode, or switched between 2D and 3D, doesn't move again).
import type { Map as MlMap } from "maplibre-gl";

export const fittedTo = new WeakMap<MlMap, number>();
