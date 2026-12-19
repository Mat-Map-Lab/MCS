// The time the HUD's clock shows: now, or while a log plays the moment of the flight shown (the
// log's first message, Unix ms, plus the position: a .tlog's times are when it was recorded, a
// DataFlash log's its GPS time).
import type { PlaybackStatus } from "../../core/generated";
import { tlogStore } from "../../core/tlog";

export function hudClockTime(now: Date, playback: PlaybackStatus | null = tlogStore.get().playback): Date {
  return playback ? new Date(playback.startTime + playback.position * 1000) : now;
}
