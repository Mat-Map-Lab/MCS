// The right-click menu of the Log Graph and the Log Map (2D and 3D): Add bookmark here, at the
// moment there. Where a track passes the spot more than once (a loiter circle), the moments are a
// submenu: pointing at one shows it everywhere, clicking it bookmarks it.
import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useMenuDismiss } from "../panels/map/useMenuDismiss";
import { fmtTime, hoverMoment } from "./reviewStore";
import { bookmarkHere, playbackHere } from "./timeline";
import "./logReview.css";

export interface BookmarkMenuAt {
  /** Where it opens (client pixels). */
  x: number;
  y: number;
  /** The moments there (none: not on a track). */
  passes: number[];
}

/** In the page's body (of `container`'s window): a panel kept rendered sits in a transformed
 *  layer, where a fixed menu would be placed from the layer's corner, not the window's. It closes
 *  on Escape, a press elsewhere, or `container` hidden. */
export function BookmarkMenu({ at, container, onClose }: { at: BookmarkMenuAt; container: HTMLElement; onClose: () => void }) {
  const [flyout, setFlyout] = useState(false);
  const box = useRef<HTMLElement | null>(container);
  box.current = container;
  const close = () => {
    hoverMoment(null);
    onClose();
  };
  useMenuDismiss(true, close, box);
  const playing = !!playbackHere();
  const { passes } = at;
  const win = container.ownerDocument.defaultView ?? window;
  return createPortal(
    <div className="context-menu" role="menu" style={{ left: at.x, top: at.y }}>
      {passes.length === 1 && <div className="menu-coords">{fmtTime(passes[0], 1)}</div>}
      {passes.length > 1 && playing ? (
        <div className="menu-sub" onMouseEnter={() => setFlyout(true)} onMouseLeave={() => setFlyout(false)}>
          <button role="menuitem" aria-haspopup="menu" aria-expanded={flyout} onClick={() => setFlyout(true)}>
            Add bookmark here <span className="menu-sub-arrow">▸</span>
          </button>
          {flyout && (
            <div className={`context-menu menu-flyout${at.x > win.innerWidth - 420 ? " menu-flyout-left" : ""}`} role="menu">
              {passes.map((t) => (
                <button
                  key={t}
                  role="menuitem"
                  onMouseEnter={() => hoverMoment(t)}
                  onMouseLeave={() => hoverMoment(null)}
                  onClick={() => {
                    bookmarkHere(t);
                    close();
                  }}
                >
                  {fmtTime(t, 1)}
                </button>
              ))}
            </div>
          )}
        </div>
      ) : (
        <button
          role="menuitem"
          disabled={!passes.length || !playing}
          title={
            !passes.length
              ? "Right-click a track or a message dot: its moment"
              : playing
                ? undefined
                : "Bookmarks are of the log playing: load this log in Log Playback first"
          }
          onClick={() => {
            bookmarkHere(passes[0]);
            close();
          }}
        >
          Add bookmark here
        </button>
      )}
    </div>,
    container.ownerDocument.body,
  );
}
