// Component test: the Mission panel's GCS mode. Home is a ground station with its height; the
// points placed are listed with their own; the radio and cruise speed are the plan's; what a 3D map
// found along the path is shown (map3d/antennaLos.ts losReportStore).
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { startApp } from "../../test/harness";

let gcs: typeof import("../../mission/gcs") & typeof import("../../mission/gcsEdit");
let los: typeof import("../map3d/antennaLos");
let GcsPanel: typeof import("./GcsPanel").GcsPanel;
const mid: [number, number, number] = [0, 0, 0];

beforeEach(async () => {
  await startApp({ connected: false });
  gcs = { ...(await import("../../mission/gcs")), ...(await import("../../mission/gcsEdit")) };
  los = await import("../map3d/antennaLos");
  GcsPanel = (await import("./GcsPanel")).GcsPanel;
  (await import("../../mission/planStore")).setPlanMode("gcs");
});

/** A 3D map's findings. */
function report(r: Partial<import("../map3d/antennaLos").LosReport>) {
  act(() =>
    los.losReportStore.set({
      owner: {},
      report: {
        stations: [{ key: "home", name: "Home", color: gcs.HOME_GCS_COLOR }],
        error: null,
        obstructed: [],
        overlapped: [],
        unknown: 0,
        overlapUnknown: 0,
        partial: false,
        live: [],
        vehicleCruise: null,
        ...r,
      },
    }),
  );
}

describe("PLAN > GCS", () => {
  it("home is a ground station, on by default, with its height; off, it isn't checked", () => {
    render(<GcsPanel />);
    const use = screen.getByRole("checkbox", { name: "Use home" }) as HTMLInputElement;
    expect(use.checked).toBe(true);
    expect(screen.getByText("No home yet")).toBeTruthy();
    expect(screen.getByDisplayValue("1.5")).toBeTruthy(); // 1.524 m
    fireEvent.click(use);
    expect(gcs.gcsStore.get().home).toBe(false);
    expect(screen.getByText(/0 ground stations checked/)).toBeTruthy();
  });

  it("a point placed: its row, a typed position (a bad one marked, not taken), Pick, remove", () => {
    render(<GcsPanel />);
    act(() => void gcs.addGcsPoint(41.8, -87.6));
    const field = screen.getByRole("textbox", { name: "GCS 2 position" });
    fireEvent.focus(field);
    fireEvent.change(field, { target: { value: "not a place" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(gcs.gcsStore.get().points[0].lat).toBe(41.8);
    fireEvent.change(field, { target: { value: "42.1, -88.2" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(gcs.gcsStore.get().points[0]).toMatchObject({ lat: 42.1, lon: -88.2 });
    fireEvent.click(screen.getByRole("button", { name: "Pick GCS 2 on the map" }));
    expect(gcs.gcsPickStore.get()).toBe(1);
    fireEvent.click(screen.getByRole("checkbox", { name: "Use GCS 2" }));
    expect(gcs.gcsStore.get().points[0].enabled).toBe(false);
    const row = screen.getByRole("textbox", { name: "GCS 2 position" }).closest("tr")!;
    fireEvent.click(within(row).getByRole("button", { name: "✕" }));
    fireEvent.click(within(row).getByRole("button", { name: "Remove?" }));
    expect(gcs.gcsStore.get().points).toEqual([]);
    expect(gcs.gcsPickStore.get()).toBeNull();
  });

  it("Escape puts back what was typed: the position, the name and the height aren't set", () => {
    render(<GcsPanel />);
    act(() => void gcs.addGcsPoint(41.8, -87.6));
    const row = screen.getByRole("textbox", { name: "GCS 2 position" }).closest("tr")!;
    const fields: [HTMLInputElement, string][] = [
      [screen.getByRole("textbox", { name: "GCS 2 position" }) as HTMLInputElement, "42.1, -88.2"],
      [screen.getByDisplayValue("GCS 2") as HTMLInputElement, "Ridge"],
      [within(row).getByDisplayValue("1.5") as HTMLInputElement, "9"],
    ];
    for (const [field, typed] of fields) {
      act(() => field.focus());
      fireEvent.change(field, { target: { value: typed } });
      act(() => void fireEvent.keyDown(field, { key: "Escape" }));
      expect(document.activeElement).not.toBe(field);
    }
    expect(gcs.gcsStore.get().points[0]).toMatchObject({ lat: 41.8, lon: -87.6, name: "GCS 2", height: 1.524 });
    // Enter still sets it.
    const [name] = fields[1];
    act(() => name.focus());
    fireEvent.change(name, { target: { value: "Ridge" } });
    act(() => void fireEvent.keyDown(name, { key: "Enter" }));
    expect(gcs.gcsStore.get().points[0].name).toBe("Ridge");
  });

  it("Add on map picks a new one; again puts it down", () => {
    render(<GcsPanel />);
    const add = screen.getByRole("button", { name: "Add on map" });
    fireEvent.click(add);
    expect(gcs.gcsPickStore.get()).toBe("new");
    fireEvent.click(add);
    expect(gcs.gcsPickStore.get()).toBeNull();
  });

  it("the custom criterion asks for its frequency and clearance", () => {
    render(<GcsPanel />);
    expect(screen.queryByRole("textbox", { name: "Frequency (MHz)" })).toBeNull();
    fireEvent.change(screen.getByRole("combobox", { name: "Obstruction criterion" }), { target: { value: "custom" } });
    expect(gcs.gcsStore.get().criterion).toBe("custom");
    expect(screen.getByRole("textbox", { name: "Frequency (MHz)" })).toBeTruthy();
    expect(screen.getByRole("textbox", { name: "Fresnel zone clearance (% of its radius)" })).toBeTruthy();
  });

  it("cruise: the vehicle's until one is typed; clearing it goes back to the vehicle's", () => {
    render(<GcsPanel />);
    expect(screen.getByPlaceholderText("Not known")).toBeTruthy();
    report({ vehicleCruise: 22 });
    const field = screen.getByDisplayValue("22");
    fireEvent.focus(field);
    fireEvent.change(field, { target: { value: "25" } });
    fireEvent.blur(field);
    expect(gcs.gcsStore.get().cruise).toBe(25);
    const typed = screen.getByDisplayValue("25");
    fireEvent.focus(typed);
    fireEvent.change(typed, { target: { value: "" } });
    fireEvent.blur(typed);
    expect(gcs.gcsStore.get().cruise).toBeNull();
    expect(screen.getByDisplayValue("22")).toBeTruthy();
  });

  it("says where to check while no 3D map does, then what it found", () => {
    render(<GcsPanel />);
    expect(screen.getByText(/turn Antenna LOS on in the Layers of a map in 3D/)).toBeTruthy();
    const obstructed = [
      { status: "blocked" as const, length: 900, mid },
      { status: "fresnel" as const, length: 300, mid },
    ];
    report({ vehicleCruise: 20, obstructed });
    expect(screen.getByText("2 stretches, ~1m00s in all")).toBeTruthy();
    report({ obstructed });
    expect(screen.getByText(/no cruise speed for a time/)).toBeTruthy();
    report({});
    expect(screen.getByText("Nowhere along the path")).toBeTruthy();
    // Some terrain not known yet: none found isn't "nowhere".
    report({ unknown: 0.25 });
    expect(screen.getByText("None found, terrain not known for 25% of the path")).toBeTruthy();
    // A Terrain-frame leg over unknown ground has no altitude: not in the check at all.
    report({ partial: true });
    expect(screen.getByText("None found, altitude or terrain not known for part of the path")).toBeTruthy();
    report({ unknown: null });
    expect(screen.getByText("Not checked yet")).toBeTruthy();
    report({ error: "terrain folder unreadable" });
    expect(screen.getByText("terrain folder unreadable")).toBeTruthy();
  });

  it("several stations: the handover windows, and each one's line to the vehicle now", () => {
    render(<GcsPanel />);
    act(() => void gcs.addGcsPoint(41.8, -87.6));
    const stations = [
      { key: "home" as const, name: "Home", color: gcs.HOME_GCS_COLOR },
      { key: 1, name: "GCS 2", color: "#a44fd8" },
    ];
    report({
      stations,
      vehicleCruise: 20,
      overlapped: [
        { length: 2400, mid },
        { length: 840, mid },
      ],
      live: [
        { status: "clear", clearance: 30 },
        { status: "fresnel", clearance: -2 },
      ],
    });
    expect(screen.getByText("2 stretches, shortest ~42s")).toBeTruthy();
    expect(within(screen.getByRole("textbox", { name: "GCS 2 position" }).closest("tr")!).getByText(/Fresnel zone obstructed/)).toBeTruthy();
    expect(screen.getByText(/^Clear/).closest("tr")?.textContent).toContain("Home");
    // One station: no overlap row.
    report({ stations: stations.slice(0, 1), overlapped: [{ length: 2400, mid }], vehicleCruise: 20 });
    expect(screen.queryByText("1 stretch, ~2m00s")).toBeNull();
  });
});
