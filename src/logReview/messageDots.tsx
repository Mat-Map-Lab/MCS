// The log's messages on the Log Map, in 2D and 3D: a dot where the vehicle was at each (colored by
// level), and the tooltip that lists the messages under the pointer.
import { Trans } from "@lingui/react/macro";
import type { CSSProperties } from "react";
import type { ReviewSummary } from "../core/types";
import type { ThemeVar } from "../core/theme";
import { mainPath, poseAt } from "./logGeometry";
import { type Level, SEVERITY_NAMES, fmtTime, levelOf } from "./reviewStore";

/** A level's dot color: a theme variable. */
export const LEVEL_COLORS: Record<Level, ThemeVar> = { error: "danger", warn: "warn", info: "text-muted" };

/** At most this many messages in the tooltip (then "and N more"). */
export const MAX_TIP = 6;

export interface MessageDot {
  time: number;
  /** "WARN", "" when the log doesn't say. */
  severity: string;
  level: Level;
  text: string;
  color: string;
  /** Where the vehicle was (on its main track; m AMSL as logged). */
  lon: number;
  lat: number;
  alt: number;
}

/** Each message of a level shown, where the vehicle was then (none before its first position). */
export function messageDots(summary: ReviewSummary | null, levels: Record<Level, boolean>, colors: Record<ThemeVar, string>): MessageDot[] {
  const p = mainPath(summary);
  if (!p?.time.length) return [];
  const out: MessageDot[] = [];
  for (const t of summary?.texts ?? []) {
    const level = levelOf(t.severity);
    if (!levels[level] || t.time < p.time[0]) continue;
    const at = poseAt(p, t.time);
    if (!at) continue;
    out.push({
      time: t.time,
      severity: t.severity === null ? "" : String(SEVERITY_NAMES[t.severity] ?? t.severity),
      level,
      text: t.text,
      color: colors[LEVEL_COLORS[level]],
      lon: at.lon,
      lat: at.lat,
      alt: at.alt,
    });
  }
  return out;
}

/** The messages under the pointer: in time order, the same one once. */
export function tipLines(dots: readonly Pick<MessageDot, "time" | "severity" | "level" | "text">[]) {
  const seen = new Set<string>();
  return [...dots]
    .sort((a, b) => a.time - b.time)
    .filter((l) => {
      const k = `${l.time}|${l.text}`;
      return !seen.has(k) && !!seen.add(k);
    });
}

/** The tooltip at (x, y) in a box w × h: it opens toward the side with more room, so it isn't
 *  cut off at the edge. */
export function MessageTip({ x, y, w, h, lines }: { x: number; y: number; w: number; h: number; lines: ReturnType<typeof tipLines> }) {
  const style: CSSProperties = {
    ...(x < w / 2 ? { left: x + 14 } : { right: w - x + 14 }),
    ...(y < h / 2 ? { top: y + 14 } : { bottom: h - y + 14 }),
  };
  const more = Math.max(0, lines.length - MAX_TIP);
  return (
    <div className="log-map-tip" role="tooltip" style={style}>
      {lines.slice(0, MAX_TIP).map((l, i) => (
        <div key={i}>
          <span className="log-message-time">{fmtTime(l.time)}</span>
          {l.severity && <span className={`log-severity ${l.level}`}>{l.severity}</span>}
          {l.text}
        </div>
      ))}
      {more > 0 && (
        <div className="log-map-tip-more">
          <Trans>and {more} more</Trans>
        </div>
      )}
    </div>
  );
}
