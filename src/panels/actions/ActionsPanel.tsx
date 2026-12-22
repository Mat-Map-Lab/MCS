// "Actions" tab: a grid of action tiles (arm, safety switch, flight modes, mission item, speed /
// altitude / loiter radius…), arranged on LAYOUT > Actions tab only (actionsGrid.ts,
// actionTiles.tsx). Nothing on the tab can be moved. The grid always fills the panel: tiles and
// their text scale with it instead of scrolling. Risky buttons confirm in the style chosen on
// LAYOUT > Confirmations. The grid is the preset for the vehicle's type (LAYOUT > Actions tab).
import { Trans } from "@lingui/react/macro";
import { useLayoutEffect, useRef, useState } from "react";
import { useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import type { ModeInfo, VehicleState } from "../../core/types";
import { buttonColor } from "../../shell/buttonColor";
import { type ActionsGrid, useTabGrid } from "./actionsGrid";
import { TILE_BY_TYPE, useModes } from "./actionTiles";

const GAP = 4;
const PAD = 6;
/** A row at full size (an ordinary MCS button) and the text size that goes with it (rows never
 *  grow past this, however tall the panel). */
const ROW = 30;
const FONT = 13;

export function ActionsPanel() {
  const v = useThrottledStore(vehicleStore, 200);
  const modes = useModes(v);
  const grid = useTabGrid(v?.vehicleClass);
  if (!v)
    return (
      <div className="panel-empty">
        <Trans>No vehicle connected.</Trans>
      </div>
    );
  return <ActionsGridView grid={grid} v={v} modes={modes} />;
}

/** The tiles in a CSS grid. Rows have the normal button height (ROW) and the grid stays that size
 *  in a big panel; only when the panel is too short for every row do the rows and their text
 *  shrink to fit, so there is never a scroll bar. `preview` = LAYOUT's picture of it (not
 *  clickable). */
export function ActionsGridView(props: { grid: ActionsGrid; v: VehicleState; modes: ModeInfo[]; preview?: boolean }) {
  const { grid, v, modes } = props;
  const ref = useRef<HTMLDivElement>(null);
  const [row, setRow] = useState(ROW);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const fit = () => {
      const room = (el.clientHeight - 2 * PAD - GAP * (grid.rows - 1)) / grid.rows;
      if (room > 0) setRow(Math.min(ROW, Math.floor(room * 2) / 2));
    };
    fit();
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    return () => ro.disconnect();
  }, [grid.rows, grid.cols]);
  // Text shrinks with the rows (never below 8 px).
  const font = Math.max(8, Math.round(((FONT * row) / ROW) * 2) / 2);

  return (
    <div
      ref={ref}
      className={`act-grid ${props.preview ? "preview" : ""}`}
      style={{
        gridTemplateColumns: `repeat(${grid.cols}, minmax(0, 1fr))`,
        gridTemplateRows: `repeat(${grid.rows}, ${row}px)`,
        alignContent: "start",
        gap: GAP,
        padding: PAD,
        fontSize: font,
      }}
    >
      {grid.tiles.map((t) => {
        const def = TILE_BY_TYPE.get(t.type);
        if (!def) return null;
        const color = buttonColor(def.color ? (t.color ?? def.defaultColor) : null);
        return (
          <div
            key={t.key}
            className={`act-tile act-${t.type} ${color.className}`}
            style={{ ...color.style, gridColumn: `${t.x + 1} / span ${t.w}`, gridRow: `${t.y + 1} / span ${t.h}` }}
          >
            {def.render({ v, modes, tile: t })}
          </div>
        );
      })}
    </div>
  );
}
