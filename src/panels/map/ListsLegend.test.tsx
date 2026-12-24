// The maps' legend: how the plan compares with the vehicle, and its home, live.
import { cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { startApp, vehicle } from "../../test/harness";
import type { ListsLegendState } from "./listGroups";

afterEach(cleanup);

it("says how the vehicle's home compares, and follows it", async () => {
  const app = await startApp();
  const ps = await import("../../mission/planStore");
  const { ListsLegend } = await import("./ListsLegend");
  const state: ListsLegendState = { vehicle: true, plan: true, both: false, note: "Plan matches vehicle" };
  const { container, rerender } = render(<ListsLegend state={state} />);
  const notes = () => [...container.querySelectorAll(".legend-note")].map((n) => n.textContent);
  const at = (lat: number, alt: number) => app.sendTelemetry(vehicle({ home: { lat, lon: -87, alt } }));
  expect(notes()).toEqual(["Plan matches vehicle"]); // no mission: home doesn't matter

  await app.sendTelemetry(vehicle());
  ps.setHome(41, -87, 200);
  ps.addItem(ps.newWaypoint(41.01, -87), true, "mission");
  await waitFor(() => expect(notes()).toEqual(["Plan matches vehicle", "No vehicle home yet"]));
  rerender(<ListsLegend state={state} heightsFromPlan />);
  expect(notes()[1]).toBe("No vehicle home yet: heights from the plan's home");
  rerender(<ListsLegend state={state} />);
  await at(41, 202);
  await waitFor(() => expect(notes()[1]).toBe("Home matches"));
  expect(container.querySelector(".legend-note.warn")).toBeNull();
  await at(41.002, 215); // armed somewhere else
  await waitFor(() => expect(notes()[1]).toBe("Vehicle home 222 m away, 15 m higher"));
  expect(container.querySelector(".legend-note.warn")).not.toBeNull();
  ps.setHome(41.002, -87, 220);
  await waitFor(() => expect(notes()[1]).toBe("Home matches"));

  rerender(<ListsLegend state={{ ...state, note: null }} />); // nothing compared
  expect(notes()).toEqual([]);
});
