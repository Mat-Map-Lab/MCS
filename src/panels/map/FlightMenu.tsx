// The right-click menu of a map that shows the flight, the same on the 2D Flight Map
// (FlightMode.tsx) and in its 3D view (map3d/Map3dPanel.tsx): the position, Fly To Here, measure,
// Jump to, the simulator's start, Edit plan and Clear track. Nothing in it edits the plan.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { formatPosition, positionTitle, useCoordFormat } from "../../core/coords";
import { ContextMenu, MenuItem } from "../../shell/ContextMenu";
import { SimStartMenuItem } from "../sim/simStart";
import { type FlyToPoint, FlyToMenuItems } from "./FlyTo";
import { JumpToMenuItem } from "./JumpTo";
import { MAP_KEYS } from "./mapModes";
import type { MeasureTool } from "./measure";
import { MeasureMenuItems } from "./MeasureMenuItems";
import { ClearTrackMenuItem } from "./TrackControls";

/** Where the map was right-clicked: on screen, and on the ground. */
export interface FlightMenuAt extends FlyToPoint {
  x: number;
  y: number;
}

export function FlightMenu({
  menu,
  container,
  measure,
  measuring,
  onAskAlt,
  onJump,
  onEditPlan,
  onClose,
}: {
  menu: FlightMenuAt;
  container: HTMLElement | null;
  measure: MeasureTool | null;
  measuring: { measuring: boolean; shown: boolean };
  /** "Fly To Here Alt…": opens its window for that point. */
  onAskAlt: (p: FlyToPoint) => void;
  /** Opens the "Jump to" window. */
  onJump: () => void;
  /** Switches the map to Plan mode (as the Edit plan tool). */
  onEditPlan?: () => void;
  onClose: () => void;
}) {
  const coords = useCoordFormat();
  const { lat, lon } = menu;
  return (
    <ContextMenu x={menu.x} y={menu.y} container={container} onClose={onClose}>
      <div className="menu-coords" title={positionTitle(lat, lon)}>
        {formatPosition(lat, lon, 7, coords)}
      </div>
      <FlyToMenuItems point={{ lat, lon }} onAskAlt={() => onAskAlt({ lat, lon })} done={onClose} />
      <MeasureMenuItems tool={measure} state={measuring} lat={lat} lon={lon} done={onClose} />
      <JumpToMenuItem onOpen={onJump} done={onClose} />
      <SimStartMenuItem lat={lat} lon={lon} layer={MAP_KEYS.flightHidden} done={onClose} />
      <hr />
      {onEditPlan && (
        <MenuItem
          title={t`Edit plan: switch this map to Plan mode to change the mission, geofence and rally points (Done switches back)`}
          onClick={() => {
            onEditPlan();
            onClose();
          }}
        >
          <Trans>Edit plan</Trans>
        </MenuItem>
      )}
      <ClearTrackMenuItem done={onClose} />
    </ContextMenu>
  );
}
