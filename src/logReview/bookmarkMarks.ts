// The log's bookmarks on the Log Map, in 2D and 3D: a numbered mark where the vehicle was at each
// (on its main track). Pointing at one shows its moment everywhere, a click keeps it, a right-click
// offers Play from here and Remove bookmark (BookmarkMenu.tsx).
import { t } from "@lingui/core/macro";
import { type Bookmark, bookmarkStore, bookmarksOf } from "../core/openLog";
import { useStore } from "../core/store";
import type { ReviewSummary } from "../core/types";
import type { BookmarkMenuAt } from "./BookmarkMenu";
import { mainPath, poseAt } from "./logGeometry";
import { docStore, fmtTime, hoverMoment, showMoment } from "./reviewStore";

export interface BookmarkMark extends Bookmark {
  /** Where the vehicle was (m AMSL as logged). */
  lon: number;
  lat: number;
  alt: number;
}

/** Each bookmark of the log where the vehicle was then (none before its first position). */
export function bookmarkMarks(summary: ReviewSummary | null, list: readonly Bookmark[]): BookmarkMark[] {
  const p = mainPath(summary);
  if (!p?.time.length) return [];
  const out: BookmarkMark[] = [];
  for (const b of list) {
    if (b.time < p.time[0]) continue;
    const at = poseAt(p, b.time);
    if (at) out.push({ ...b, lon: at.lon, lat: at.lat, alt: at.alt });
  }
  return out;
}

/** The open log's bookmark marks, kept up to date (none when `on` is false). */
export function useBookmarkMarks(on = true): BookmarkMark[] {
  const { summary } = useStore(docStore);
  useStore(bookmarkStore);
  return on && summary ? bookmarkMarks(summary, bookmarksOf(summary.path)) : [];
}

/** A mark's element (positioned by its map): its number; pointing, a click, a right-click
 *  (`onMenu`) as the file's head says. */
export function bookmarkMarkEl(doc: Document, b: Bookmark, onMenu: (at: BookmarkMenuAt) => void): HTMLElement {
  const el = doc.createElement("div");
  el.className = "log-bookmark-mark";
  el.textContent = String(b.n);
  const n = b.n;
  const time = fmtTime(b.time, 1);
  el.title = t`Bookmark ${n} (${time}): click to show it; right-click to play from it or remove it`;
  el.addEventListener("mouseenter", () => hoverMoment(b.time));
  el.addEventListener("mouseleave", () => hoverMoment(null));
  el.addEventListener("click", (e) => {
    e.stopPropagation();
    showMoment(b.time);
  });
  el.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    e.stopPropagation();
    onMenu({ x: e.clientX, y: e.clientY, passes: [b.time], bookmark: { n: b.n, time: b.time } });
  });
  return el;
}
