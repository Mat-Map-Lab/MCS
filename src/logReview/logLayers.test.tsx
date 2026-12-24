// The Log Map's Layers: one list for 2D and 3D (both embed LogLayerSections), and the flags where
// mission items started or were reached.
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import type { ReviewSummary } from "../core/types";
import { startApp } from "../test/harness";

const event = (time: number, seq: number, at: [number, number] | null) => ({
  time,
  seq,
  command: 16,
  name: "WAYPOINT",
  lat: at?.[0] ?? null,
  lon: at?.[1] ?? null,
  reached: false,
});
const SUMMARY = {
  format: "bin",
  paths: [
    { name: "GPS", label: "GPS 1", time: [0, 10], lat: [1, 2], lon: [3, 4], alt: [90, 190] },
    { name: "POS", label: "EKF position", time: [0, 10], lat: [1, 2], lon: [3, 4], alt: [100, 200] },
  ],
  mission: [],
  missionEvents: [event(8, 3, [1.8, 3.8]), event(5, 2, [1.5, 3.5]), event(6, 9, null)],
} as unknown as ReviewSummary;

beforeEach(async () => {
  await startApp({ connected: false });
});

async function open(summary: ReviewSummary) {
  const { docStore } = await import("./reviewStore");
  const { LogLayerSections, useLogLayers } = await import("./logLayers");
  docStore.set({ ...docStore.get(), summary });
  const Panel = () => <LogLayerSections layers={useLogLayers()} />;
  return render(<Panel />);
}
const box = (name: string) => screen.getByRole<HTMLInputElement>("checkbox", { name });

describe("LogLayerSections", () => {
  it("switches every layer of the map, and keeps each choice for the other view", async () => {
    const first = await open(SUMMARY);
    const names = ["GPS 1", "EKF position", "Mission", "Waypoints", "Waypoints started", "Terrain warnings", "Messages", "Bookmarks", "Overlays"];
    expect(screen.getAllByRole("checkbox").map((c) => c.closest("label")!.textContent)).toEqual(names);
    for (const n of names) expect(box(n).checked).toBe(true);
    for (const n of ["GPS 1", "Waypoints started", "Bookmarks"]) fireEvent.click(box(n));
    first.unmount();
    await open(SUMMARY);
    expect(names.filter((n) => !box(n).checked)).toEqual(["GPS 1", "Waypoints started", "Bookmarks"]);
  });

  it("grays the mission's layers while Mission is off, and brings them back as they were", async () => {
    await open(SUMMARY);
    fireEvent.click(box("Waypoints"));
    fireEvent.click(box("Mission"));
    for (const n of ["Waypoints", "Waypoints started", "Terrain warnings"]) expect(box(n)).toMatchObject({ checked: false, disabled: true });
    expect(box("Bookmarks").disabled).toBe(false);
    fireEvent.click(box("Mission"));
    expect(box("Waypoints").checked).toBe(false);
    expect(box("Waypoints started").checked).toBe(true);
  });

  it.each(["tlog", "ulg"] as const)("says reached for a .%s", async (format) => {
    await open({ ...SUMMARY, format });
    expect(box("Waypoints reached").checked).toBe(true);
  });
});

describe("missionHits", () => {
  it("in time order, at the main track's altitude, none without a place", async () => {
    const { missionHits } = await import("./missionHits");
    expect(missionHits(SUMMARY).map((h) => [h.seq, h.lat, h.lon, h.alt])).toEqual([
      [2, 1.5, 3.5, 150],
      [3, 1.8, 3.8, 180],
    ]);
  });
});
