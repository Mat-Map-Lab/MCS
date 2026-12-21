// The right-click menu of the Log Graph and the Log Map (2D and 3D), at the moment there: Play
// from here (the log plays from it; never replacing a vehicle link) and Add bookmark here (the
// log's bookmarks: playing or not, core/openLog.ts). Where a track passes the spot more than once
// (a loiter circle), each item's moments are a submenu: pointing at one shows it everywhere,
// clicking it acts on it.
import { useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { logName } from "../core/tlog";
import { useMenuDismiss } from "../panels/map/useMenuDismiss";
import { toast } from "../shell/toast";
import { docStore, fmtTime, hoverMoment, showMoment } from "./reviewStore";
import { bookmarkHere, playHere } from "./timeline";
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
  const box = useRef<HTMLElement | null>(container);
  box.current = container;
  const close = () => {
    hoverMoment(null);
    onClose();
  };
  useMenuDismiss(true, close, box);
  const { passes } = at;
  const win = container.ownerDocument.defaultView ?? window;
  // The item whose submenu of moments is open (only with several).
  const [flyout, setFlyout] = useState<string | null>(null);
  // Kept on screen: up from the pointer near the window's bottom, the submenu up as far as it
  // needs.
  const menuEl = useRef<HTMLDivElement>(null);
  const flyEl = useRef<HTMLDivElement>(null);
  const [top, setTop] = useState(at.y);
  const [flyUp, setFlyUp] = useState(0);
  useLayoutEffect(() => {
    const h = menuEl.current?.offsetHeight ?? 0;
    setTop(Math.max(4, Math.min(at.y, win.innerHeight - h - 4)));
  }, [at.y, win]);
  useLayoutEffect(() => {
    const r = flyEl.current?.getBoundingClientRect();
    setFlyUp(r ? Math.max(0, r.bottom + flyUp - win.innerHeight + 4) : 0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [flyout, top, win]);
  const play = (t: number) => {
    showMoment(t);
    const path = docStore.get().summary?.path;
    playHere(t)?.catch((e) => toast(`Could not play ${path ? logName(path) : "the log"}: ${e instanceof Error ? e.message : e}`));
  };
  const item = (label: string, act: (t: number) => void, title?: string) =>
    passes.length > 1 ? (
      <div key={label} className="menu-sub" onMouseEnter={() => setFlyout(label)} onMouseLeave={() => setFlyout(null)}>
        <button role="menuitem" aria-haspopup="menu" aria-expanded={flyout === label} onClick={() => setFlyout(label)} title={title}>
          {label} <span className="menu-sub-arrow">▸</span>
        </button>
        {flyout === label && (
          <div
            className={`context-menu menu-flyout${at.x > win.innerWidth - 420 ? " menu-flyout-left" : ""}`}
            role="menu"
            ref={flyEl}
            style={flyUp ? { top: -5 - flyUp } : undefined}
          >
            {passes.map((t) => (
              <button
                key={t}
                role="menuitem"
                onMouseEnter={() => hoverMoment(t)}
                onMouseLeave={() => hoverMoment(null)}
                onClick={() => {
                  close();
                  act(t);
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
        key={label}
        role="menuitem"
        disabled={!passes.length}
        title={passes.length ? title : "Right-click a track or a message dot: its moment"}
        onClick={() => {
          close();
          act(passes[0]);
        }}
      >
        {label}
      </button>
    );
  return createPortal(
    <div className="context-menu" role="menu" ref={menuEl} style={{ left: at.x, top }}>
      {passes.length === 1 && <div className="menu-coords">{fmtTime(passes[0], 1)}</div>}
      {item("Play from here", play, "Play the log from this moment: every panel shows the recorded flight. Not while a vehicle is connected.")}
      {item("Add bookmark here", (t) => void bookmarkHere(t), "Bookmark this moment, to play from it later (kept while this log is open or playing)")}
    </div>,
    container.ownerDocument.body,
  );
}
