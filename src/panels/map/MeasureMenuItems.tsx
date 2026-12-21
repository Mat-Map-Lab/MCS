// Right-click menu entries for measuring distance (Flight Map and Planner Map).
import { MenuItem } from "../../shell/ContextMenu";
import type { MeasureTool } from "./measure";

export function MeasureMenuItems(props: {
  tool: MeasureTool | null;
  state: { measuring: boolean; shown: boolean };
  lat: number;
  lon: number;
  /** Close the menu. */
  done: () => void;
}) {
  const { tool, state } = props;
  if (!tool) return null;
  const act = (fn: () => void) => () => {
    fn();
    props.done();
  };
  return (
    <>
      <hr />
      {state.measuring ? (
        <>
          <MenuItem onClick={act(() => tool.finish())} title="Stop measuring and keep the line on the map (or double-click / Enter)">
            Finish measuring
          </MenuItem>
          <MenuItem onClick={act(() => tool.clear())} title="Remove the measurement (Esc)">
            Cancel measuring
          </MenuItem>
        </>
      ) : (
        <>
          <MenuItem onClick={act(() => tool.start(props.lat, props.lon))} title="Click to add points; double-click or Enter to finish, Esc to cancel">
            Measure distance from here
          </MenuItem>
          {state.shown && <MenuItem onClick={act(() => tool.clear())}>Clear measurement</MenuItem>}
        </>
      )}
    </>
  );
}
