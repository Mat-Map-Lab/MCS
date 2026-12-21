// The right-click menu of the Log Graph and the Log Map (2D and 3D), at the moment there: Play
// from here (the log plays from it; never replacing a vehicle link) and Add bookmark here (the
// log's bookmarks: playing or not, core/openLog.ts); on a bookmark, Remove bookmark instead. Where
// a track passes the spot more than once (a loiter circle), each item's moments are a submenu:
// pointing at one shows it everywhere, clicking it acts on it. The map's Bookmark tool asks the
// same way which pass a click meant (`pick`).
import { logName } from "../core/tlog";
import { ContextMenu, MenuItem, SubMenu } from "../shell/ContextMenu";
import { toast } from "../shell/toast";
import { removeBookmark } from "../core/openLog";
import { docStore, fmtTime, hoverMoment, showMoment } from "./reviewStore";
import { bookmarkHere, playHere } from "./timeline";
import "./logReview.css";

export interface BookmarkMenuAt {
  /** Where it opens (client pixels). */
  x: number;
  y: number;
  /** The moments there (none: not on a track). */
  passes: number[];
  /** A bookmark's mark or line was right-clicked: it (its moment is `passes`'). */
  bookmark?: { n: number; time: number };
  /** The Bookmark tool's click where the track passes more than once: just its passes, each
   *  bookmarking its moment. */
  pick?: boolean;
}

/** A ContextMenu (shell/ContextMenu.tsx): on the body of `container`'s window, kept on screen,
 *  closed on Escape, a press elsewhere, or `container` hidden. */
export function BookmarkMenu({ at, container, onClose }: { at: BookmarkMenuAt; container: HTMLElement; onClose: () => void }) {
  const close = () => {
    hoverMoment(null);
    onClose();
  };
  const { passes } = at;
  const play = (t: number) => {
    showMoment(t);
    const path = docStore.get().summary?.path;
    playHere(t)?.catch((e) => toast(`Could not play ${path ? logName(path) : "the log"}: ${e instanceof Error ? e.message : e}`));
  };
  const item = (label: string, act: (t: number) => void, title: string) =>
    passes.length > 1 ? (
      <SubMenu key={label} label={label} title={title}>
        {passes.map((t) => (
          <MenuItem
            key={t}
            onMouseEnter={() => hoverMoment(t)}
            onMouseLeave={() => hoverMoment(null)}
            onFocus={() => hoverMoment(t)}
            onClick={() => {
              close();
              act(t);
            }}
          >
            {fmtTime(t, 1)}
          </MenuItem>
        ))}
      </SubMenu>
    ) : (
      <MenuItem
        key={label}
        disabled={!passes.length}
        title={passes.length ? title : "Right-click a track or a message dot: its moment"}
        onClick={() => {
          close();
          act(passes[0]);
        }}
      >
        {label}
      </MenuItem>
    );
  const { bookmark } = at;
  if (at.pick)
    return (
      <ContextMenu x={at.x} y={at.y} container={container} onClose={close} aria-label="Bookmark which pass">
        <div className="menu-coords">Bookmark which pass?</div>
        {passes.map((t) => (
          <MenuItem
            key={t}
            onMouseEnter={() => hoverMoment(t)}
            onMouseLeave={() => hoverMoment(null)}
            onFocus={() => hoverMoment(t)}
            onClick={() => {
              close();
              bookmarkHere(t);
            }}
          >
            {fmtTime(t, 1)}
          </MenuItem>
        ))}
      </ContextMenu>
    );
  return (
    <ContextMenu x={at.x} y={at.y} container={container} onClose={close}>
      {bookmark ? (
        <div className="menu-coords">
          Bookmark {bookmark.n}, {fmtTime(bookmark.time, 1)}
        </div>
      ) : (
        passes.length === 1 && <div className="menu-coords">{fmtTime(passes[0], 1)}</div>
      )}
      {item("Play from here", play, "Play the log from this moment: every panel shows the recorded flight. Not while a vehicle is connected.")}
      {bookmark ? (
        <MenuItem
          onClick={() => {
            close();
            const path = docStore.get().summary?.path;
            if (path) removeBookmark(path, bookmark.n);
          }}
        >
          Remove bookmark {bookmark.n}
        </MenuItem>
      ) : (
        item("Add bookmark here", (t) => void bookmarkHere(t), "Bookmark this moment, to play from it later (kept while this log is open or playing)")
      )}
    </ContextMenu>
  );
}
