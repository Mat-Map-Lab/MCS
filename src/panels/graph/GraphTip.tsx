// A graph's hover readout: what the graph shows at the point under the pointer, beside it on the
// side with more room (PLAN > Mission Graph, LOG REVIEW's graph). Inside the graph's plot, which
// is `position: relative`.
import { type ReactNode, useLayoutEffect, useRef } from "react";
import tipCss from "./GraphTip.css?inline";

/** The tip's styles, put into the window that shows it (a pop-out may have opened before the
 *  graph's code, and so its CSS, loaded: dockview copies styles only when it opens one). */
function ensureTipCss(doc: Document | undefined) {
  if (!doc || doc.getElementById("mcs-graph-tip-css")) return;
  const style = doc.createElement("style");
  style.id = "mcs-graph-tip-css";
  style.textContent = tipCss;
  doc.head.appendChild(style);
}

/** The readout beside `x` (px from the plot's left) in a plot `w` wide, `gap` px from it. */
export function GraphTip({ x, w, gap = 10, children }: { x: number; w: number; gap?: number; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => ensureTipCss(ref.current?.ownerDocument), []);
  return (
    <div ref={ref} className="graph-tip" style={x > w / 2 ? { right: w - x + gap } : { left: x + gap }}>
      {children}
    </div>
  );
}
