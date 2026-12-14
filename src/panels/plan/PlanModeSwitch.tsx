// Mission / Fence / Rally / Overlay / Survey switch (like Mission Planner's mission-type
// drop-down, plus map overlays and survey areas). One shared mode: switching it in any Mission panel (PLAN or the DATA screen)
// switches what the PLAN map and table show everywhere. A dot marks a vehicle
// list with unsaved changes.
import { useStore } from "../../core/store";
import { overlayStore } from "../../mission/overlays";
import { KINDS, type PlanMode, docStore, planStore, setPlanMode, usePlanMode } from "../../mission/planStore";

const HINTS: Record<PlanMode, string> = {
  mission: "Plan the mission (waypoints and commands)",
  fence: "Plan the geofence: inclusion / exclusion polygons and circles, return point",
  rally: "Plan rally points: alternative places to return to instead of home",
  overlay: "Map overlays loaded from KML files (lines for reference only): show / hide, color, remove",
  survey: "Survey areas: draw an area on the map (or start from a fence or KML polygon) and cover it with lines, a crosshatch or rings of waypoints",
};

export function PlanModeSwitch() {
  const mode = usePlanMode();
  const overlays = useStore(overlayStore).length;
  const surveys = useStore(planStore).surveys?.length ?? 0;
  const dirty = {
    mission: useStore(docStore("mission")).dirty,
    fence: useStore(docStore("fence")).dirty,
    rally: useStore(docStore("rally")).dirty,
  };
  const modes: { id: PlanMode; label: string }[] = [...KINDS, { id: "overlay", label: "Overlay" }, { id: "survey", label: "Survey" }];
  return (
    <div className="mode-switch" role="tablist">
      {modes.map((k) => {
        const isDirty = k.id !== "overlay" && k.id !== "survey" && dirty[k.id];
        return (
          <button
            key={k.id}
            role="tab"
            aria-selected={mode === k.id}
            className={`mode-${k.id} ${mode === k.id ? "active" : ""}`}
            title={HINTS[k.id] + (isDirty ? " (unsaved changes)" : "")}
            onClick={() => setPlanMode(k.id)}
          >
            {k.label}
            {k.id === "overlay" && overlays > 0 && <span className="count">{overlays}</span>}
            {k.id === "survey" && surveys > 0 && <span className="count">{surveys}</span>}
            {isDirty && <span className="dirty-dot" />}
          </button>
        );
      })}
    </div>
  );
}
