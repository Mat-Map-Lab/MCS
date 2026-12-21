// Synthetic Vision (issue #204): a panel of its own, apart from the 3D Flight Map, with one
// Layers button top left (MapControls' layersInTools) in place of Clear track and the cameras.
import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { MapControls } from "../map/MapControls";
import { MODULES } from "../registry";
import { PANEL_SETTING_KEYS } from "../../profiles/profile";

describe("Synthetic Vision", () => {
  it("is its own module with its own settings, not the 3D Flight Map's", () => {
    const sv = MODULES.find((m) => m.id === "synthVision");
    expect(sv?.title).toBe("Synthetic Vision");
    expect(sv?.component).not.toBe(MODULES.find((m) => m.id === "map3d")?.component);
    const keys = PANEL_SETTING_KEYS.synthVision;
    expect(keys).toContain("synthVision.hidden");
    expect(keys.filter((k) => PANEL_SETTING_KEYS.map3d.includes(k))).toEqual([]);
  });

  it("layersInTools: Layers is the one tool, top left, and opens the Layers panel", () => {
    render(<MapControls map={null} baseMap={false} layersInTools layers={<div>On this map</div>} />);
    const tools = screen.getByRole("toolbar", { name: "Map tools" });
    const btn = within(tools).getByRole("button", { name: "Layers" });
    expect(within(tools).getAllByRole("button")).toHaveLength(1);
    expect(screen.queryByRole("toolbar", { name: "Map view" })).toBeNull();
    fireEvent.click(btn);
    expect(within(screen.getByRole("dialog", { name: "Layers" })).getByText("On this map")).toBeTruthy();
  });

  it("without it, no Tools column appears just for Layers", () => {
    render(<MapControls map={null} baseMap={false} layers={<div>On this map</div>} />);
    expect(screen.queryByRole("toolbar", { name: "Map tools" })).toBeNull();
  });
});
