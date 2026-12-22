// Component test: SETTINGS > General > Terrain memory reaches Rust and is kept.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { startApp } from "../test/harness";

beforeEach(() => localStorage.clear());

const sent = (app: Awaited<ReturnType<typeof startApp>>) =>
  app
    .commands()
    .filter((c) => c.cmd === "set_terrain_memory")
    .map((c) => c.args.megabytes);

describe("terrain memory setting", () => {
  it("sends the chosen limit and saves it", async () => {
    const app = await startApp();
    const { TerrainMemorySetting } = await import("./TerrainMemorySetting");
    const { getTerrainMemory } = await import("../core/terrainMemory");
    render(<TerrainMemorySetting />);
    const select = screen.getByRole("combobox", { name: /SRTM squares kept in memory/ });
    expect(select).toHaveValue("200");
    fireEvent.change(select, { target: { value: "800" } });
    expect(select).toHaveValue("800");
    await waitFor(() => expect(sent(app)).toEqual([800]));
    expect(getTerrainMemory()).toBe(800);
  });

  it("falls back to the default for a limit it doesn't offer", async () => {
    const app = await startApp();
    const { setSetting } = await import("../core/settings");
    const { applyTerrainMemory } = await import("../core/terrainMemory");
    setSetting("terrain.memoryMb", -5);
    await applyTerrainMemory();
    expect(sent(app)).toEqual([200]);
  });
});
