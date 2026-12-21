// The built-in screens' names: DATA is now FLIGHT, PLAN is now MISSION and SIMULATION is now
// SIMULATE. A saved screen list keeps each screen's name, so one still called by its old default
// takes the new one; a name the user chose stays. SIMULATE comes after REVIEW now.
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
  it("are FLIGHT, MISSION, REVIEW and SIMULATE for a new install", async () => {
    vi.resetModules();
    const { screensStore } = await import("./screens");
    const labels = screensStore.get().map((s) => s.label);
    expect(labels.slice(0, 4)).toEqual(["FLIGHT", "MISSION", "REVIEW", "SIMULATE"]);
  });

  it("a screen still called SIMULATION takes the new name, and moves after REVIEW where it was just before it", async () => {
    const ws = (id: string, label: string) => ({ id, label, icon: "◫", kind: "workspace", builtIn: true });
    const workspaces = (list: { kind: string; label: string }[]) => list.filter((s) => s.kind === "workspace").map((s) => s.label);
    let screens = await loadWith([ws("data", "FLIGHT"), ws("plan", "MISSION"), ws("sim", "SIMULATION"), ws("logReview", "REVIEW")]);
    expect(workspaces(screens)).toEqual(["FLIGHT", "MISSION", "REVIEW", "SIMULATE"]);
    // Moved by the user (first): left there, and a name of its own stays.
    screens = await loadWith([ws("sim", "SITL"), ws("data", "FLIGHT"), ws("plan", "MISSION"), ws("logReview", "REVIEW")]);
    expect(workspaces(screens)).toEqual(["SITL", "FLIGHT", "MISSION", "REVIEW"]);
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
