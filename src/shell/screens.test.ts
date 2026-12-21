// The built-in screens' names: DATA is now FLIGHT and PLAN is now MISSION. A saved screen list
// keeps each screen's name, so one still called by its old default takes the new one; a name the
// user chose stays.
import { beforeEach, describe, expect, it, vi } from "vitest";

/** The screens as loaded from a saved list (screens.ts reads it once, when it loads). */
async function loadWith(saved: unknown) {
  localStorage.setItem("mcs.screens.v1", JSON.stringify(saved));
  vi.resetModules();
  const { screensStore } = await import("./screens");
  return screensStore.get();
}

beforeEach(() => localStorage.clear());

describe("built-in screen names", () => {
  it("are FLIGHT and MISSION for a new install", async () => {
    vi.resetModules();
    const { screensStore } = await import("./screens");
    const labels = screensStore.get().map((s) => s.label);
    expect(labels.slice(0, 3)).toEqual(["FLIGHT", "MISSION", "SIMULATION"]);
  });

  it("a screen still called DATA or PLAN takes the new name; a name the user chose stays", async () => {
    const screens = await loadWith([
      { id: "data", label: "DATA", icon: "✈", kind: "workspace", builtIn: true },
      { id: "plan", label: "MY PLAN", icon: "⌖", kind: "workspace", builtIn: true },
    ]);
    expect(screens.find((s) => s.id === "data")?.label).toBe("FLIGHT");
    expect(screens.find((s) => s.id === "plan")?.label).toBe("MY PLAN");
  });
});
