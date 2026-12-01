// HUD panel on the DATA screen: the shared HUD canvas. Clicking Not Ready to Arm / EKF / VIBE
// opens that detail panel as a tab beside the HUD (an ordinary dock panel, so it can be moved or
// popped out). The layout is edited on the LAYOUT screen.
import { showPanel } from "../../shell/Workspace";
import { HudCanvas } from "./HudCanvas";

/** The DATA screen's workspace id (FlightDataView imports the registry, so no import here). */
const DATA_WORKSPACE_ID = "flightData";
/** Details open as a tab with the first of these that is open in the grid, not over the HUD or map. */
const DETAIL_TAB_WITH = ["prearm", "ekf", "vibe", "quick", "actions", "messages", "status"];

const openDetail = (id: string) => showPanel(DATA_WORKSPACE_ID, id, { tabWith: DETAIL_TAB_WITH, below: "hud" });

export function HudPanel() {
  return (
    <div className="hud-host">
      <HudCanvas onWidgetClick={openDetail} />
    </div>
  );
}
