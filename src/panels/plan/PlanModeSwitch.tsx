// Command (the mission) / Fence / Rally / Overlay / Survey / GCS switch (like Mission Planner's mission-type
// drop-down, plus map overlays, survey areas and the ground stations for Antenna LOS). One shared mode: switching it in any Mission panel (PLAN or the DATA screen)
// switches what the PLAN map and table show everywhere. A dot marks a vehicle
// list with unsaved changes.
import { t } from "@lingui/core/macro";
import { useStore } from "../../core/store";
import { gcsStore } from "../../mission/gcs";
import { overlayStore } from "../../mission/overlays";
import { KINDS, type PlanMode, docStore, planStore, setPlanMode, usePlanMode } from "../../mission/planStore";

const HINTS: Record<PlanMode, string> = {
  get mission() {
    return t`Plan the mission (waypoints and commands)`;
  },
  get fence() {
    return t`Plan the geofence: inclusion / exclusion polygons and circles, return point`;
  },
  get rally() {
    return t`Plan rally points: alternative places to return to instead of home`;
  },
  get overlay() {
    return t`Map overlays loaded from KML files (lines for reference only): show / hide, color, remove`;
  },
  get survey() {
    return t`Survey areas: draw an area on the map (or start from a fence or KML polygon) and cover it with lines, a crosshatch or rings of waypoints`;
  },
  get gcs() {
    return t`Ground stations: home and other crews' antennas Antenna LOS (a map in 3D) checks the path from, and their radio (never sent to the vehicle)`;
  },
};

export function PlanModeSwitch() {
  const mode = usePlanMode();
  const overlays = useStore(overlayStore).length;
  const surveys = useStore(planStore).surveys?.length ?? 0;
  const gcsPoints = useStore(gcsStore).points.length;
  const dirty = {
    mission: useStore(docStore("mission")).dirty,
    fence: useStore(docStore("fence")).dirty,
    rally: useStore(docStore("rally")).dirty,
  };
  const modes: { id: PlanMode; label: string }[] = [
    ...KINDS,
    { id: "overlay", label: t({ message: "Overlay", context: "plan mode tab: map overlays" }) },
    { id: "survey", label: t({ message: "Survey", context: "plan mode tab: survey areas" }) },
    { id: "gcs", label: t({ message: "GCS", context: "plan mode tab: ground stations" }) },
  ];
  return (
    <div className="mode-switch" role="tablist">
      {modes.map((k) => {
        const isDirty = k.id !== "overlay" && k.id !== "survey" && k.id !== "gcs" && dirty[k.id];
        return (
          <button
            key={k.id}
            role="tab"
            aria-selected={mode === k.id}
            className={`mode-${k.id} ${mode === k.id ? "active" : ""}`}
            title={isDirty ? `${HINTS[k.id]} ${t`(unsaved changes)`}` : HINTS[k.id]}
            onClick={() => setPlanMode(k.id)}
          >
            {k.label}
            {k.id === "overlay" && overlays > 0 && <span className="count">{overlays}</span>}
            {k.id === "survey" && surveys > 0 && <span className="count">{surveys}</span>}
            {k.id === "gcs" && gcsPoints > 0 && <span className="count">{gcsPoints}</span>}
            {isDirty && <span className="dirty-dot" />}
          </button>
        );
      })}
    </div>
  );
}
