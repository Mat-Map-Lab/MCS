// Right-click menu entries for measuring distance (Flight Map and Planner Map).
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
          <button onClick={act(() => tool.finish())} title="Stop measuring and keep the line on the map (or double-click / Enter)">
            Finish measuring
          </button>
          <button onClick={act(() => tool.clear())} title="Remove the measurement (Esc)">Cancel measuring</button>
        </>
      ) : (
        <>
          <button
            onClick={act(() => tool.start(props.lat, props.lon))}
            title="Click to add points; double-click or Enter to finish, Esc to cancel"
          >
            Measure distance from here
          </button>
          {state.shown && <button onClick={act(() => tool.clear())}>Clear measurement</button>}
        </>
      )}
    </>
  );
}
