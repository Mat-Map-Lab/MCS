// Component test: SYSTEM > Settings > Terrain heights. A second change made before Rust has
// acknowledged the first is made to the first, not to the old setting.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { startApp } from "../test/harness";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

describe("terrain heights setting", () => {
  it("keeps both choices when the second is made while the first is still on its way", async () => {
    localStorage.clear();
    const answers: (() => void)[] = [];
    const app = await startApp({
      reply: (cmd) => (cmd === "set_terrain_settings" ? new Promise<null>((r) => answers.push(() => r(null))) : undefined),
    });
    const { TerrainSourceSetting } = await import("./TerrainSourceSetting");
    const { terrainStore } = await import("../core/terrainSource");
    render(<TerrainSourceSetting />);
    const tiles = screen.getByRole("radio", { name: /Terrain Tiles \(AWS\)/ });
    const mission = screen.getByRole("checkbox", { name: /Mission checks/ });

    fireEvent.click(tiles);
    expect(tiles).toBeChecked(); // shown before Rust answers
    fireEvent.click(mission);
    expect(tiles).toBeChecked();
    expect(mission).toBeChecked();

    // Answered one at a time (the second is sent once the first is answered).
    for (let i = 0; i < 2; i++) {
      await settle();
      answers.shift()?.();
      await settle();
    }
    const sent = app.commands().filter((c) => c.cmd === "set_terrain_settings").map((c) => c.args.settings);
    expect(sent).toHaveLength(2);
    expect(sent[1]).toMatchObject({ dataset: "terrainTiles", fillGaps: { mission: true } });
    expect(terrainStore.get()).toMatchObject({ dataset: "terrainTiles", fillGaps: { mission: true } });
    expect(tiles).toBeChecked();
    expect(mission).toBeChecked();
  });
});
