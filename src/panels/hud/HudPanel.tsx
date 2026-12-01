// HUD panel on the DATA screen: the shared HUD canvas. Clicking Not Ready to Arm / EKF / VIBE
// opens that detail panel floating next to the HUD (an ordinary dock panel, so it can be moved,
// tiled, docked or popped out). The layout is edited on the LAYOUT screen.
import { useRef } from "react";
import { showPanel } from "../../shell/Workspace";
import { HudCanvas } from "./HudCanvas";

/** The DATA screen's workspace id (FlightDataView imports the registry, so no import here). */
const DATA_WORKSPACE_ID = "flightData";
const DETAIL_SIZE: Record<string, { width: number; height: number }> = {
  prearm: { width: 420, height: 300 },
  ekf: { width: 430, height: 340 },
  vibe: { width: 420, height: 230 },
};

export function HudPanel() {
  const hostRef = useRef<HTMLDivElement>(null);

  const openDetail = (id: string) => {
    const size = DETAIL_SIZE[id] ?? { width: 420, height: 300 };
    const host = hostRef.current;
    const ws = host?.closest(".workspace");
    // Next to the HUD; when the HUD is popped out into its own window, MCS picks the place.
    if (!host || !ws || host.ownerDocument !== document) return showPanel(DATA_WORKSPACE_ID, id, size);
    const h = host.getBoundingClientRect();
    const w = ws.getBoundingClientRect();
    const x = Math.round(h.right - w.left + 8 + size.width <= w.width ? h.right - w.left + 8 : h.left - w.left + (h.width - size.width) / 2);
    const y = Math.round(h.top - w.top + h.height * 0.15);
    showPanel(DATA_WORKSPACE_ID, id, { ...size, x: Math.max(0, x), y: Math.max(0, y) });
  };

  return (
    <div className="hud-host" ref={hostRef}>
      <HudCanvas onWidgetClick={openDetail} />
    </div>
  );
}
