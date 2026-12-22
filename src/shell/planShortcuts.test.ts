// Planning shortcuts (Delete, Ctrl+Z…) never act behind a window open over the app (Jump to, KML
// import…), wherever the focus is: one of its buttons, or the page body after a click on it.
import { afterEach, describe, expect, it, vi } from "vitest";

afterEach(() => {
  document.body.innerHTML = "";
});

async function planWithSelectedWaypoint() {
  vi.resetModules();
  const plan = await import("../mission/planStore");
  const { handlePlanKey } = await import("./planShortcuts");
  plan.addItem(plan.newWaypoint(1, 2), true, "mission");
  const uid = plan.activePlanStore.get().items.at(-1)!.uid;
  plan.select(uid, "mission");
  const count = () => plan.activePlanStore.get().items.length;
  const press = (target: HTMLElement) => {
    const e = new KeyboardEvent("keydown", { key: "Delete", bubbles: true });
    Object.defineProperty(e, "target", { value: target });
    handlePlanKey(e, true);
  };
  return { count, press };
}

describe("plan shortcuts", () => {
  it("Delete removes the selected waypoint", async () => {
    const { count, press } = await planWithSelectedWaypoint();
    const before = count();
    press(document.body);
    expect(count()).toBe(before - 1);
  });

  it("Delete removes a selection left in a list other than the one shown", async () => {
    vi.resetModules();
    const plan = await import("../mission/planStore");
    const { handlePlanKey } = await import("./planShortcuts");
    plan.addItem(plan.newWaypoint(1, 2), true, "mission");
    plan.addItem(plan.newRallyPoint(1, 3), true, "rally");
    const uid = plan.planStore.get().items.at(-1)!.uid;
    const r = plan.rallyStore.get().items.at(-1)!.uid;
    plan.select(uid, "mission");
    plan.setPlanMode("rally");
    plan.toggleSelect(r, "rally");
    plan.toggleSelect(r, "rally"); // Ctrl+clicked off again: Rally shown, nothing selected in it
    const before = plan.planStore.get().items.length;
    handlePlanKey(new KeyboardEvent("keydown", { key: "Delete" }), true);
    expect(plan.planStore.get().items.length).toBe(before - 1);
  });

  it("do nothing while a window is open over the app", async () => {
    const { count, press } = await planWithSelectedWaypoint();
    const before = count();
    document.body.innerHTML = `<div class="modal-backdrop"><div class="modal"><button>Cancel</button></div></div>`;
    press(document.querySelector("button")!);
    press(document.body);
    expect(count()).toBe(before);
  });
});
