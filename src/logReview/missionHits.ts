// The Log Map's mission flags, in 2D and 3D: a numbered one where the vehicle was as each mission
// item started (.bin) or was reached (.tlog). Pointing at one shows its moment everywhere, a click
// keeps it, a right-click offers Play from here and Add bookmark here; the last one before the
// moment pointed at is lit.
import { t } from "@lingui/core/macro";
import type { ReviewSummary } from "../core/types";
import type { BookmarkMenuAt } from "./BookmarkMenu";
import { mainPath, poseAt } from "./logGeometry";
import { cursorStore, fmtTime, hoverMoment, latestAt, missionEventText, showMoment } from "./reviewStore";

/** Most flags drawn (a long loiter mission can start the same items many times). */
const MAX_HITS = 500;

export type MissionHit = ReviewSummary["missionEvents"][number] & {
  lon: number;
  lat: number;
  /** The vehicle's altitude then (its main track's, m AMSL as logged; null: no track). */
  alt: number | null;
};

/** The log's mission events in time order (a .bin keeps file order, which can step back after a
 *  clock reset; equal times keep their order). */
export const missionEventsByTime = (summary: ReviewSummary | null) => [...(summary?.missionEvents ?? [])].sort((a, b) => a.time - b.time);

/** The events whose place is known, in time order. */
export function missionHits(summary: ReviewSummary | null): MissionHit[] {
  const p = mainPath(summary);
  const out: MissionHit[] = [];
  for (const e of missionEventsByTime(summary)) {
    if (e.lat === null || e.lon === null) continue;
    if (out.length === MAX_HITS) break;
    out.push({ ...e, lat: e.lat, lon: e.lon, alt: poseAt(p, e.time)?.alt ?? null });
  }
  return out;
}

/** Point at `time()` while the pointer is on `el`; a click keeps it (and not the map's click). */
export function pointAtMoment(el: HTMLElement, time: () => number) {
  el.addEventListener("mouseenter", () => hoverMoment(time()));
  el.addEventListener("mouseleave", () => hoverMoment(null));
  el.addEventListener("click", (ev) => {
    ev.stopPropagation();
    showMoment(time());
  });
}

/** A flag's element (positioned by its map). */
export function missionHitEl(doc: Document, e: MissionHit, onMenu: (at: BookmarkMenuAt) => void): HTMLElement {
  const el = doc.createElement("div");
  el.className = "log-wp-hit";
  el.textContent = String(e.seq);
  const event = missionEventText(e);
  const time = fmtTime(e.time);
  el.title = t({ message: `${event} at ${time}`, comment: "event: e.g. WP 3 WAYPOINT reached; time: when in the log" });
  pointAtMoment(el, () => e.time);
  el.addEventListener("contextmenu", (ev) => {
    ev.preventDefault();
    ev.stopPropagation();
    onMenu({ x: ev.clientX, y: ev.clientY, passes: [e.time] });
  });
  return el;
}

/** Keeps the element of the latest of `times` (sorted) at the moment pointed at lit (class
 *  "current"); `elOf`: the element of each. Returns the stop function. */
export function lightLatest(times: number[], elOf: (i: number) => HTMLElement | undefined): () => void {
  let lit: HTMLElement | undefined;
  const follow = () => {
    const i = latestAt(times, cursorStore.get());
    const now = i < 0 ? undefined : elOf(i);
    if (now === lit) return;
    lit?.classList.remove("current");
    now?.classList.add("current");
    lit = now;
  };
  follow();
  return cursorStore.subscribe(follow);
}
