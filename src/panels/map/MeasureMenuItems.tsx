// Right-click menu entries for measuring distance (Flight Map and Planner Map).
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
          <MenuItem onClick={act(() => tool.finish())} title={t`Stop measuring and keep the line on the map (or double-click / Enter)`}>
            <Trans>Finish measuring</Trans>
          </MenuItem>
          <MenuItem onClick={act(() => tool.clear())} title={t`Remove the measurement (Esc)`}>
            <Trans>Cancel measuring</Trans>
          </MenuItem>
        </>
      ) : (
        <>
          <MenuItem onClick={act(() => tool.start(props.lat, props.lon))} title={t`Click to add points; double-click or Enter to finish, Esc to cancel`}>
            <Trans>Measure distance from here</Trans>
          </MenuItem>
          {state.shown && (
            <MenuItem onClick={act(() => tool.clear())}>
              <Trans>Clear measurement</Trans>
            </MenuItem>
          )}
        </>
      )}
    </>
  );
}
