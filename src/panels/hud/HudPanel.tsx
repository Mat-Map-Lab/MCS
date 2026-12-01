// HUD panel: the shared HUD canvas. Clicking Not Ready to Arm / EKF / VIBE opens that detail
// panel as a tab beside the HUD, on the screen this HUD is on (an ordinary dock panel, so it can
// be moved or popped out). The layout is edited on the LAYOUT screen.
import { useRef } from "react";
import { showPanel, workspaces } from "../../shell/Workspace";
import { HudCanvas } from "./HudCanvas";

/** The DATA screen's workspace id (FlightDataView imports the registry, so no import here). */
const DATA_WORKSPACE_ID = "flightData";
/** Details open as a tab with the first of these that is open in the grid, not over the HUD or map. */
const DETAIL_TAB_WITH = ["prearm", "ekf", "vibe", "quick", "actions", "messages", "status"];

export function HudPanel() {
  const ref = useRef<HTMLDivElement>(null);
  const openDetail = (id: string) => {
    // The workspace this HUD is in (DATA by default; a popped-out HUD lives in another document,
    // so then the first workspace with a HUD).
    const all = Object.values(workspaces.get());
    const ws =
      all.find((w) => ref.current && w.el.contains(ref.current)) ??
      all.find((w) => w.api.getPanel("hud")) ??
      workspaces.get()[DATA_WORKSPACE_ID];
    if (ws) showPanel(ws.def.id, id, { tabWith: DETAIL_TAB_WITH, below: "hud" });
  };
  return (
    <div className="hud-host" ref={ref}>
      <HudCanvas onWidgetClick={openDetail} />
    </div>
  );
}
