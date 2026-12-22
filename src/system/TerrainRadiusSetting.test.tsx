// Component test: SETTINGS > General > Map and terrain data > 3D terrain radius. The 3D Flight Map
// and Synthetic Vision each have their own, 30 km by default; set by slider or typed in km (miles /
// nautical miles with those distance units), kept in meters within 5-100 km; an open 3D view's
// terrain follows a change (tile URLs and the range Rust is asked for).
import { fireEvent, render, screen } from "@testing-library/react";
import { act } from "react";
import { describe, expect, it } from "vitest";
import { startApp } from "../test/harness";

describe("3D terrain radius", () => {
  it("is set per view, in the user's long distance unit, kept in meters within its limits", async () => {
    localStorage.clear();
    await startApp({ connected: false });
    const { TerrainRadiusSetting } = await import("./TerrainRadiusSetting");
    const { getTerrainRadius } = await import("../panels/map3d/terrainRadius");
    const { setUnit } = await import("../core/units");
    render(<TerrainRadiusSetting />);
    const box = (name: string) => screen.getByRole("textbox", { name: new RegExp(`^${name} terrain radius`) }) as HTMLInputElement;
    const slider = (name: string) => screen.getByRole("slider", { name: `${name} terrain radius` }) as HTMLInputElement;
    const type = (el: HTMLInputElement, v: string) => {
      fireEvent.focus(el);
      fireEvent.change(el, { target: { value: v } });
      fireEvent.blur(el);
    };
    expect(getTerrainRadius("map3d")).toBe(30_000);
    expect(getTerrainRadius("synthVision")).toBe(30_000);
    expect(box("3D Flight Map").value).toBe("30");
    const [mapDefault, svDefault] = screen.getAllByRole("button", { name: "Default (30 km)" });
    expect(mapDefault).toBeDisabled();

    // Each view its own.
    type(box("Synthetic Vision"), "12.5");
    expect(getTerrainRadius("synthVision")).toBe(12_500);
    expect(getTerrainRadius("map3d")).toBe(30_000);
    expect(svDefault).toBeEnabled();
    fireEvent.change(slider("3D Flight Map"), { target: { value: "60000" } });
    expect(getTerrainRadius("map3d")).toBe(60_000);
    expect(box("3D Flight Map").value).toBe("60");

    // Out of limits: brought within them.
    type(box("3D Flight Map"), "500");
    expect(getTerrainRadius("map3d")).toBe(100_000);
    type(box("3D Flight Map"), "1");
    expect(getTerrainRadius("map3d")).toBe(5_000);
    // Not a number, or Escape: unchanged.
    type(box("3D Flight Map"), "far");
    expect(getTerrainRadius("map3d")).toBe(5_000);
    fireEvent.focus(box("3D Flight Map"));
    fireEvent.change(box("3D Flight Map"), { target: { value: "40" } });
    fireEvent.keyDown(box("3D Flight Map"), { key: "Escape" });
    expect(getTerrainRadius("map3d")).toBe(5_000);

    // Feet or miles: statute miles; nautical miles: nm. Kept in meters.
    act(() => setUnit("dist", "ft"));
    expect(box("Synthetic Vision").value).toBe("7.8");
    expect(screen.getAllByRole("button", { name: "Default (18.6 mi)" })).toHaveLength(2);
    type(box("Synthetic Vision"), "20");
    expect(getTerrainRadius("synthVision")).toBe(32_200);
    act(() => setUnit("dist", "nm"));
    expect(box("Synthetic Vision").value).toBe("17.4");

    fireEvent.click(screen.getAllByRole("button", { name: /^Default/ })[1]);
    expect(getTerrainRadius("synthVision")).toBe(30_000);
  });

  it("an open 3D view's terrain follows it: its tiles and range are asked for within the radius", async () => {
    localStorage.clear();
    const app = await startApp({ connected: false });
    const { TerrainFollower } = await import("../panels/map3d/terrain3d");
    const { getTerrainRadius, setTerrainRadius, subscribeTerrainRadius } = await import("../panels/map3d/terrainRadius");
    // A map that only records what the follower does with it.
    const sources = new Map<string, { tiles?: string[]; setTiles: (t: string[]) => void; setData: () => void }>();
    const map = {
      getSource: (id: string) => sources.get(id),
      addSource: (id: string, s: { tiles?: string[] }) => sources.set(id, { ...s, setTiles: (t: string[]) => (sources.get(id)!.tiles = t), setData: () => {} }),
      addLayer: () => {},
      getLayer: () => undefined,
      setTerrain: () => {},
      setLayoutProperty: () => {},
      setPaintProperty: () => {},
    };
    const terrain = new TerrainFollower(map as never, { exaggeration: () => 1, radius: () => getTerrainRadius("map3d"), ramp: () => null });
    const unsub = subscribeTerrainRadius("map3d", () => terrain.setRadius(getTerrainRadius("map3d")));
    terrain.follow(41.5, -87.5);
    expect(sources.get("Terrain3d")!.tiles![0]).toContain("/Terrain3d/41.5000,-87.5000,30000/");
    act(() => setTerrainRadius("map3d", 45_000));
    expect(sources.get("Terrain3d")!.tiles![0]).toContain("/Terrain3d/41.5000,-87.5000,45000/");
    expect(sources.get("TerrainContours")!.tiles![0]).toContain("/TerrainContours/41.5000,-87.5000,45000/");
    await act(() => new Promise((r) => setTimeout(r, 0)));
    const asked = app.commands().filter((c) => c.cmd === "terrain_range_around");
    expect(asked.at(-1)?.args).toMatchObject({ lat: 41.5, lon: -87.5, radius: 45_000 });
    unsub();
    terrain.dispose();
  });
});
