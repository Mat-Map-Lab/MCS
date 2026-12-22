// The right-click menu of the Log Graph and the Log Map (2D and 3D), at the moment there: Play
// from here (the log plays from it; never replacing a vehicle link) and Add bookmark here (the
// log's bookmarks: playing or not, core/openLog.ts); on a bookmark, Remove bookmark instead. Where
// a track passes the spot more than once (a loiter circle), each item's moments are a submenu:
// pointing at one shows it everywhere, clicking it acts on it. The map's Bookmark tool asks the
// same way which pass a click meant (`pick`).
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
  const play = (time: number) => {
    showMoment(time);
    const path = docStore.get().summary?.path;
    playHere(time)?.catch((e) => {
      const error = e instanceof Error ? e.message : String(e);
      if (path) {
        const name = logName(path);
        toast(t`Could not play ${name}: ${error}`);
      } else toast(t`Could not play the log: ${error}`);
    });
  };
  const item = (label: string, act: (time: number) => void, title: string) =>
    passes.length > 1 ? (
      <SubMenu key={label} label={label} title={title}>
        {passes.map((time) => (
          <MenuItem
            key={time}
            onMouseEnter={() => hoverMoment(time)}
            onMouseLeave={() => hoverMoment(null)}
            onFocus={() => hoverMoment(time)}
            onClick={() => {
              close();
              act(time);
            }}
          >
            {fmtTime(time, 1)}
          </MenuItem>
        ))}
      </SubMenu>
    ) : (
      <MenuItem
        key={label}
        disabled={!passes.length}
        title={passes.length ? title : t`Right-click a track or a message dot: its moment`}
        onClick={() => {
          close();
          act(passes[0]);
        }}
      >
        {label}
      </MenuItem>
    );
  const { bookmark } = at;
  const bookmarkN = bookmark?.n;
  const bookmarkTime = bookmark ? fmtTime(bookmark.time, 1) : "";
  if (at.pick)
    return (
      <ContextMenu x={at.x} y={at.y} container={container} onClose={close} aria-label={t`Bookmark which pass`}>
        <div className="menu-coords">
          <Trans>Bookmark which pass?</Trans>
        </div>
        {passes.map((time) => (
          <MenuItem
            key={time}
            onMouseEnter={() => hoverMoment(time)}
            onMouseLeave={() => hoverMoment(null)}
            onFocus={() => hoverMoment(time)}
            onClick={() => {
              close();
              bookmarkHere(time);
            }}
          >
            {fmtTime(time, 1)}
          </MenuItem>
        ))}
      </ContextMenu>
    );
  return (
    <ContextMenu x={at.x} y={at.y} container={container} onClose={close}>
      {bookmark ? (
        <div className="menu-coords">
          <Trans>
            Bookmark {bookmarkN}, {bookmarkTime}
          </Trans>
        </div>
      ) : (
        passes.length === 1 && <div className="menu-coords">{fmtTime(passes[0], 1)}</div>
      )}
      {item(t`Play from here`, play, t`Play the log from this moment: every panel shows the recorded flight. Not while a vehicle is connected.`)}
      {bookmark ? (
        <MenuItem
          onClick={() => {
            close();
            const path = docStore.get().summary?.path;
            if (path) removeBookmark(path, bookmark.n);
          }}
        >
          <Trans>Remove bookmark {bookmarkN}</Trans>
        </MenuItem>
      ) : (
        item(t`Add bookmark here`, (time) => void bookmarkHere(time), t`Bookmark this moment, to play from it later (kept while this log is open or playing)`)
      )}
    </ContextMenu>
  );
}
