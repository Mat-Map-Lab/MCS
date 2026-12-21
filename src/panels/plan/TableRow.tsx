// A row of the mission table, made again only when something it shows changed. Any click, edit or
// hover re-renders the table, and a long mission's rows are thousands of elements: making them all
// again is what made its fields slow.
import { type ReactNode, memo } from "react";

interface TableRowProps {
  /** Everything `render` reads that can change, compared one by one: a value left out shows stale.
   *  (WaypointTablePanel.test.tsx compares the table with a freshly made one after random edits.) */
  deps: readonly unknown[];
  /** Leave the row as it is for now, whatever changed (the table does this to the rows out of view
   *  while a waypoint is dragged); it catches up at the first render without it. */
  hold?: boolean;
  /** Makes the row. Its event handlers live as long as the row does: what they need of the table's
   *  latest state they read when they run, not from the render they were made in. */
  render: () => ReactNode;
}

const asShown = (a: TableRowProps, b: TableRowProps) => !!b.hold || (a.deps.length === b.deps.length && a.deps.every((d, i) => Object.is(d, b.deps[i])));

export const TableRow = memo(function TableRow(props: TableRowProps) {
  return props.render();
}, asShown);
