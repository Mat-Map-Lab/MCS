import { afterEach, describe, expect, it } from "vitest";
import type { PlaybackStatus } from "./types";
import { playbackRate, tlogStore } from "./tlog";

const playback = (o: Partial<PlaybackStatus>): PlaybackStatus => ({
  path: "C:/logs/a.tlog",
  startTime: 0,
  position: 0,
  duration: 60,
  playing: true,
  speed: 1,
  ended: false,
  epoch: 0,
  generation: 0,
  logOffset: 0,
  messages: 100,
  ...o,
});

describe("playbackRate", () => {
  afterEach(() => tlogStore.set({ recording: null, playback: null }));

  it("is 1 live", () => {
    expect(playbackRate()).toBe(1);
  });

  it("is the speed while a log plays", () => {
    tlogStore.set({ recording: null, playback: playback({ speed: 25 }) });
    expect(playbackRate()).toBe(25);
  });

  it("is 0 paused", () => {
    tlogStore.set({ recording: null, playback: playback({ playing: false, speed: 25 }) });
    expect(playbackRate()).toBe(0);
  });
});
