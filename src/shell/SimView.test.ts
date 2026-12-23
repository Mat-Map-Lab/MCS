// SIMULATE's default layout: a simulated flight started, flown and watched on one screen.
import { createDockview } from "dockview-react";
import { expect, it } from "vitest";
import { mapModeOf } from "../panels/map/mapModes";
import { moduleOf } from "../panels/instances";
import { SIM_WORKSPACE } from "./SimView";

it("has the HUD over the flying tabs, the Flight Map, and the Simulator over its log", () => {
  const el = document.createElement("div");
  document.body.appendChild(el);
  const api = createDockview(el, { createComponent: () => ({ element: document.createElement("div"), init() {} }) });
  api.layout(1600, 900);
  SIM_WORKSPACE.defaultLayout(api);

  const groups = api.groups.map((g) => ({ tabs: g.panels.map((p) => moduleOf(p.id)), front: moduleOf(g.activePanel!.id) }));
  expect(groups).toHaveLength(5);
  expect(groups).toEqual(
    expect.arrayContaining([
      { tabs: ["hud"], front: "hud" },
      { tabs: ["actions", "waypoints", "joystick", "messages"], front: "actions" },
      { tabs: ["omniMap"], front: "omniMap" },
      { tabs: ["simSetup"], front: "simSetup" },
      { tabs: ["simLog"], front: "simLog" },
    ]),
  );
  const map = api.panels.find((p) => moduleOf(p.id) === "omniMap")!;
  expect(mapModeOf(map.id)).toBe("flight");

  const size = (id: string) => api.getPanel(id)!.group.api;
  expect(size("hud").width).toBe(432); // 27 %
  expect(size("actions").width).toBe(432);
  expect(size("simSetup").width).toBe(360);
  expect(map.group.api.width).toBeGreaterThan(780);
  expect(map.group.api.height).toBeGreaterThan(890);
  expect(size("simLog").height).toBe(220); // the Simulator, with its many options, has the rest
  for (const id of ["hud", "actions"]) expect(Math.abs(size(id).height - 450)).toBeLessThan(5);
  api.dispose();
  el.remove();
});
