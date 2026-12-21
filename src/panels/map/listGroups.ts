// Drawing the On vehicle and Plan groups of mission lists (what is drawn where, and how: listLayers.ts).
// Flight mode draws both groups read-only here; Plan mode draws the vehicle's here and its own
// editable plan itself (plan/PlanMode.tsx), told how strongly to draw it.
import { useEffect, useRef, useState } from "react";
import type { Map as MlMap } from "maplibre-gl";
import { selectedSysidStore, snapshotStore } from "../../core/telemetry";
import type { MissionItem, MissionKind } from "../../core/types";
import { currentFamily, docStore, planStore } from "../../mission/planStore";
import { autopilotParamValue } from "../../vehicle/paramStore";
import { vehicleListStore } from "../../mission/vehicleMission";
import { FenceOverlay, RallyOverlay } from "./fenceOverlay";
import type { Emphasis, LayerGroup } from "./layerGroups";
import { LIST_KINDS, LIST_LAYER_IDS, type ListDraw, emphasisOf, listDraw, listsNote, sameReturns } from "./listLayers";
import { MissionOverlay } from "./missionOverlay";

/** The style layer prefixes of the read-only views (listLayers' defs hide them by these). */
export const VIEW_IDS: Record<LayerGroup, { mission: string; fence: string }> = {
  vehicle: { mission: "vmission", fence: "vfence" },
  plan: { mission: "pview", fence: "pviewfence" },
};

export interface ListsData {
  mission: { home: MissionItem | null; items: MissionItem[]; current?: number | null } | null;
  fence: MissionItem[] | null;
  rally: MissionItem[] | null;
}

/** The vehicle's mission color, for MapLibre (which takes no CSS variables). */
export const vehicleMissionColor = () => getComputedStyle(document.documentElement).getPropertyValue("--mission-vehicle").trim() || "#36e2e2";

/** What the map's legend shows (ListsLegend.tsx): the groups drawn, and how they compare. */
export interface ListsLegendState {
  vehicle: boolean;
  plan: boolean;
  /** Both drawn: the plan's lines are dashed. */
  both: boolean;
  note: string | null;
}

/** One group's lists drawn read-only. */
export class ListsView {
  readonly mission: MissionOverlay;
  readonly fence: FenceOverlay;
  readonly rally: RallyOverlay;

  constructor(map: MlMap, group: LayerGroup) {
    const ids = VIEW_IDS[group];
    // The vehicle's mission in its own color (theme variable --mission-vehicle), the plan's yellow.
    const lineColor = group === "vehicle" ? vehicleMissionColor() : undefined;
    this.mission = new MissionOverlay(map, { id: ids.mission, editable: false, showHome: false, group, lineColor });
    this.fence = new FenceOverlay(map, { id: ids.fence, editable: false, group });
    this.rally = new RallyOverlay(map, { editable: false, group });
  }

  /** Draw `data` (a list null or not to be drawn: none of it). */
  update(data: ListsData, draw: Readonly<Record<MissionKind, boolean>>) {
    const m = draw.mission ? data.mission : null;
    this.mission.update(m?.home ?? null, m?.items ?? [], null, m?.current ?? null);
    this.fence.update(draw.fence ? (data.fence ?? []) : [], null);
    this.rally.update(draw.rally ? (data.rally ?? []) : [], null);
    // A RETURN_TO_LAUNCH's leg back goes to a rally point of the same group, if any.
    this.mission.setRally(data.rally);
  }

  setEmphasis(kind: MissionKind, e: Emphasis) {
    if (kind === "mission") this.mission.setEmphasis(e);
    else if (kind === "fence") this.fence.setEmphasis(e);
  }

  remove() {
    this.mission.remove();
    this.fence.remove();
    this.rally.remove();
  }
}

/** The selected vehicle's list of `kind`, null while not read (or none selected). */
function vehicleList(kind: MissionKind) {
  const l = vehicleListStore(kind).get();
  return l && l.sysid === selectedSysidStore.get() ? l.mission : null;
}

/** The item the selected, armed vehicle is flying to (an item index), else null. */
function currentItem(): number | null {
  const sel = selectedSysidStore.get();
  const v = snapshotStore.get().vehicles.find((x) => x.sysid === sel);
  if (!v?.armed) return null;
  // MISSION_CURRENT: ArduPilot counts home as item 0, PX4 doesn't.
  return v.firmware === "Px4" ? v.currentWp : v.currentWp - 1;
}

/**
 * Keeps the groups drawn on `map` in `mode` as the lists, the selected vehicle and the layer
 * switches (`hidden`: the hidden layer ids) change. Flight mode draws both groups; Plan mode the
 * vehicle's, calling `planEmphasis` for how to draw its own (always drawn there). Returns what the
 * map's legend shows.
 */
export function useListGroups(
  map: MlMap,
  mode: "flight" | "plan",
  hidden: ReadonlySet<string>,
  planEmphasis?: (kind: MissionKind, e: Emphasis) => void,
): ListsLegendState {
  const [legend, setLegend] = useState<ListsLegendState>({ vehicle: false, plan: mode === "plan", both: false, note: null });
  const hiddenRef = useRef(hidden);
  hiddenRef.current = hidden;
  const emphRef = useRef(planEmphasis);
  emphRef.current = planEmphasis;
  const redrawRef = useRef<(() => void) | null>(null);
  const hiddenKey = [...hidden].sort().join(",");

  useEffect(() => {
    const vehicleView = new ListsView(map, "vehicle");
    const planView = mode === "flight" ? new ListsView(map, "plan") : null;
    const el = map.getContainer();
    let current: number | null = null;

    const redraw = () => {
      const shown = (g: LayerGroup, k: MissionKind) => !hiddenRef.current.has(LIST_LAYER_IDS[g][k]);
      const vm = vehicleList("mission");
      const vehicle: ListsData = {
        mission: vm && { home: vm.home, items: vm.items, current: mode === "flight" ? current : null },
        fence: vehicleList("fence")?.items ?? null,
        rally: vehicleList("rally")?.items ?? null,
      };
      const plan: ListsData = {
        mission: { home: planStore.get().home, items: planStore.get().items },
        fence: docStore("fence").get().items,
        rally: docStore("rally").get().items,
      };
      const itemsOf = (d: ListsData, k: MissionKind) => (k === "mission" ? (d.mission?.items ?? null) : d[k]);
      const draws = {} as Record<MissionKind, ListDraw>;
      const nonEmpty = {} as Record<MissionKind, boolean>;
      const has = { vehicle: {}, plan: {} } as Record<LayerGroup, Record<MissionKind, boolean>>;
      for (const k of LIST_KINDS) {
        const v = itemsOf(vehicle, k);
        const p = itemsOf(plan, k) ?? [];
        // The same mission with a RETURN_TO_LAUNCH comes back to each group's own rally points.
        const drawnSame =
          k !== "mission" ||
          sameReturns(
            p,
            vehicle.rally,
            plan.rally ?? [],
            { family: currentFamily(), param: autopilotParamValue },
            {
              vehicle: vehicle.mission?.home ?? null,
              plan: plan.mission?.home ?? null,
            },
          );
        draws[k] = listDraw(mode, { vehicle: shown("vehicle", k), plan: shown("plan", k) }, v, p, drawnSame);
        has.vehicle[k] = (v?.length ?? 0) > 0;
        has.plan[k] = p.length > 0;
        nonEmpty[k] = has.vehicle[k] || has.plan[k];
      }
      const drawOf = (g: LayerGroup) => Object.fromEntries(LIST_KINDS.map((k) => [k, draws[k][g]])) as Record<MissionKind, boolean>;
      vehicleView.update(vehicle, drawOf("vehicle"));
      planView?.update(plan, drawOf("plan"));
      for (const k of LIST_KINDS) {
        vehicleView.setEmphasis(k, emphasisOf(draws[k], "vehicle"));
        if (planView) planView.setEmphasis(k, emphasisOf(draws[k], "plan"));
        else emphRef.current?.(k, emphasisOf(draws[k], "plan"));
        // Marker styles for a list drawn twice (styles.css).
        el.classList.toggle(`lists-both-${k}`, draws[k].both);
      }
      const drawn = (g: LayerGroup) => LIST_KINDS.some((k) => draws[k][g] && has[g][k]);
      const next: ListsLegendState = {
        vehicle: drawn("vehicle"),
        plan: mode === "plan" || drawn("plan"),
        both: LIST_KINDS.some((k) => draws[k].both),
        note: listsNote(draws, nonEmpty),
      };
      setLegend((l) => (l.vehicle === next.vehicle && l.plan === next.plan && l.both === next.both && l.note === next.note ? l : next));
    };
    redrawRef.current = redraw;
    redraw();

    const unsubs = [
      ...LIST_KINDS.map((k) => vehicleListStore(k).subscribe(redraw)),
      ...LIST_KINDS.map((k) => docStore(k).subscribe(redraw)),
      selectedSysidStore.subscribe(redraw),
    ];
    // The waypoint being flown to (Flight): only when it changes, not on every telemetry message.
    if (mode === "flight") {
      current = currentItem();
      unsubs.push(
        snapshotStore.subscribe(() => {
          const now = currentItem();
          if (now === current) return;
          current = now;
          redraw();
        }),
      );
    }
    return () => {
      unsubs.forEach((u) => u());
      redrawRef.current = null;
      vehicleView.remove();
      planView?.remove();
      for (const k of LIST_KINDS) {
        el.classList.remove(`lists-both-${k}`);
        emphRef.current?.(k, "normal");
      }
    };
  }, [map, mode]);

  // A layer switched on or off: draw again (a list shown in both groups may now be drawn once).
  useEffect(() => redrawRef.current?.(), [hiddenKey]);

  return legend;
}
