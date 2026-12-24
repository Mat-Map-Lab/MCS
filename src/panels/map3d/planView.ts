// The 3D Flight Map with no vehicle: the plan being edited (PLAN, the Planner Map), seen around
// its home, else around the last home used.
import { useEffect, useState } from "react";
import { getSetting } from "../../core/settings";
import type { Mission, MissionItem } from "../../core/types";
import { noHome } from "../../mission/homeMatch";
import { type HomePlace, LAST_HOME_KEY, planHome } from "../../mission/lastHome";
import { planStore, rallyStore } from "../../mission/planStore";
import { defaultView, isRealPlace } from "../map/baseMap";

/** The plan is taken over at most this often (a drag on the Planner Map changes it many times a
 *  second, and the route is worked out again each time). */
export const PLAN_MS = 100;

/** Where the view is with no vehicle: the plan's home, else the last one used, else where the 2D
 *  maps start. */
export function planPlace(): HomePlace {
  const last = getSetting<HomePlace | null>(LAST_HOME_KEY, null);
  const [lon, lat] = defaultView().center;
  return planHome() ?? (last && isRealPlace(last.lat, last.lon) && Number.isFinite(last.alt) ? last : { lat, lon, alt: 0 });
}

export interface PlanShown {
  mission: { home: MissionItem | null; items: MissionItem[] };
  rally: MissionItem[];
}

const read = (): PlanShown => {
  const { home, items } = planStore.get();
  return { mission: { home, items }, rally: rallyStore.get().items };
};

/** While a 3D map edits the plan: the plan is taken over at most this often (a drag there
 *  follows the pointer). */
export const PLAN_EDIT_MS = 16;

/** The vehicle's mission as the 3D maps draw it. Heights above home need a home: the mission's, else
 *  the one the vehicle reports (`vehicleHasHome`), else, with neither (no position yet), the plan's
 *  (`fromPlan`: the map says so), so its waypoints don't vanish. */
export function drawnVehicleMission(mission: Mission, vehicleHasHome: boolean, home: MissionItem | null): { mission: Mission; fromPlan: boolean } {
  const fromPlan = noHome(mission.home) && !vehicleHasHome && !noHome(home) && mission.items.length > 0;
  return { mission: fromPlan ? { ...mission, home } : mission, fromPlan };
}

/** The plan to draw while `on`, else null, taken over at most every `ms`. The same object until
 *  its home, items or rally points change (not for a selection). */
export function usePlanShown(on: boolean, ms = PLAN_MS): PlanShown | null {
  const [plan, setPlan] = useState(read);
  useEffect(() => {
    if (!on) return;
    let timer = 0;
    const take = () => {
      timer = 0;
      const now = read();
      setPlan((was) => (was.mission.home === now.mission.home && was.mission.items === now.mission.items && was.rally === now.rally ? was : now));
    };
    const later = () => {
      timer ||= window.setTimeout(take, ms);
    };
    take();
    const unsubs = [planStore.subscribe(later), rallyStore.subscribe(later)];
    return () => {
      window.clearTimeout(timer);
      for (const u of unsubs) u();
    };
  }, [on, ms]);
  return on ? plan : null;
}
