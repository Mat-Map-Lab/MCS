// The RWY tab: the selected runway's editor, with each landing direction's own approach.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, it } from "vitest";
import { startApp } from "../../test/harness";

let rw: typeof import("../../mission/runways");
let Panel: typeof import("./RunwayPanel").RunwayPanel;

beforeEach(async () => {
  await startApp({ connected: false });
  rw = await import("../../mission/runways");
  Panel = (await import("./RunwayPanel")).RunwayPanel;
});

it("edits the selected runway, each direction on its own", () => {
  rw.runwayClick(40, -87);
  rw.runwayClick(40, -86.987);
  rw.runwayClick(40.1, -87);
  rw.runwayClick(40.11, -87);
  const [first, second] = rw.getRunways();
  render(<Panel />);
  const options = () => screen.getAllByRole("option").filter((o) => o.tagName === "BUTTON");
  // The one just drawn is selected.
  expect(options().map((o) => o.getAttribute("aria-selected"))).toEqual(["false", "true"]);
  act(() => options()[0].click());
  expect(options().map((o) => o.getAttribute("aria-selected"))).toEqual(["true", "false"]);

  const angle = screen.getByLabelText("RWY 09/27, direction 27: approach angle");
  fireEvent.focus(angle);
  fireEvent.change(angle, { target: { value: "4" } });
  fireEvent.blur(angle);
  const aim = screen.getByLabelText<HTMLSelectElement>("RWY 09/27, direction 27: aim point");
  expect([...aim.options].map((o) => o.text)).toEqual(["Runway start", "1/4 down", "1/3 down", "Midpoint", "Runway end"]);
  fireEvent.change(aim, { target: { value: "third" } });
  expect(rw.getRunway(first.id)!.far).toMatchObject({ angle: 4, aim: "third" });
  expect(rw.getRunway(first.id)!.angle).toBeUndefined();
  expect(rw.getRunway(second.id)).toEqual(second);
});
