// The flight track's length setting and Clear track (track.ts, TrackControls.tsx), shared by the
// Flight Map and the 3D Flight Map.
import { describe, expect, it, beforeEach } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { snapshotStore } from "../../core/telemetry";
import { setSetting } from "../../core/settings";
import type { VehicleState } from "../../core/types";
import { DEFAULT_TRACK_LENGTH, MAX_TRACK_LENGTH, TRACK_LENGTH_KEY, trackLength, trackStore } from "./track";
import { ClearTrackTool, TrackLengthOption } from "./TrackControls";

/** Positions about 11 m apart heading north (each a new track point). */
const fly = (n: number, from = 0) => {
  for (let i = from; i < from + n; i++) {
    snapshotStore.set({
      version: i,
      link: 1,
      components: [],
      playbackMs: null,
      vehicles: [{ sysid: 1, hasPosition: true, lat: 41.87 + i * 1e-4, lon: -87.61 } as VehicleState],
    });
  }
};

beforeEach(() => {
  localStorage.clear();
  setSetting(TRACK_LENGTH_KEY, DEFAULT_TRACK_LENGTH);
  trackStore.clear();
});

describe("flight track", () => {
  it("keeps at most the chosen number of points, the newest", () => {
    setSetting(TRACK_LENGTH_KEY, 200);
    fly(250);
    const t = trackStore.points(1).flat();
    expect(t.length).toBe(200);
    expect(t[t.length - 1][1]).toBeCloseTo(41.87 + 249e-4, 6);
  });

  it("a shorter length trims the track at once", () => {
    setSetting(TRACK_LENGTH_KEY, 1000);
    fly(300);
    const before = trackStore.version();
    setSetting(TRACK_LENGTH_KEY, 200);
    expect(trackStore.count(1)).toBe(200);
    expect(trackStore.version()).not.toBe(before);
  });

  it("Clear track empties it and tells the other maps", () => {
    fly(5);
    let told = 0;
    const off = trackStore.onClear(() => told++);
    render(<ClearTrackTool />);
    fireEvent.click(screen.getByRole("button", { name: "Clear track" }));
    expect(trackStore.size()).toBe(0);
    expect(told).toBe(1);
    off();
  });

  it("the length is chosen in the Layers panel and saved", () => {
    render(<TrackLengthOption />);
    const select = screen.getByRole("combobox", { name: "Track length" });
    expect(select).toHaveValue("500");
    fireEvent.change(select, { target: { value: "1000" } });
    expect(JSON.parse(localStorage.getItem("mcs.map.trackLength")!)).toBe(1000);
  });

  it("a saved length that is not one of the choices stays shown", () => {
    setSetting(TRACK_LENGTH_KEY, 750);
    render(<TrackLengthOption />);
    expect(screen.getByRole("combobox", { name: "Track length" })).toHaveValue("750");
  });

  it("a saved length that isn't a number (null from a profile) is the default, and the field still shows", () => {
    setSetting(TRACK_LENGTH_KEY, null);
    expect(trackLength()).toBe(DEFAULT_TRACK_LENGTH);
    render(<TrackLengthOption />);
    expect(screen.getByRole("combobox", { name: "Track length" })).toHaveValue(String(DEFAULT_TRACK_LENGTH));
  });

  it("a saved length above the largest choice keeps the largest", () => {
    setSetting(TRACK_LENGTH_KEY, 1e9);
    expect(trackLength()).toBe(MAX_TRACK_LENGTH);
    render(<TrackLengthOption />);
    expect(screen.getByRole("combobox", { name: "Track length" })).toHaveValue(String(MAX_TRACK_LENGTH));
  });
});
