import { act, render } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { vehicleStore } from "../../core/telemetry";
import { WindIndicator } from "./WindIndicator";

afterEach(() => vehicleStore.set(null));

const wind = (direction: number) => vehicleStore.set({ heading: 0, wind: { direction, speed: 8, speedZ: 0 } } as never);

it("turns its dial against the camera, and only where it is given a map that turns", () => {
  wind(270);
  let bearing = 90;
  const turns = new Set<() => void>();
  const map = { getBearing: () => bearing, on: (_: string, f: () => void) => turns.add(f), off: (_: string, f: () => void) => turns.delete(f) };
  const { container, unmount } = render(<WindIndicator turnWith={map as never} />);
  const dial = () => container.querySelector("svg > g")!.getAttribute("transform");
  expect(dial()).toBe("rotate(-90.0)");
  bearing = 200;
  act(() => turns.forEach((f) => f()));
  expect(dial()).toBe("rotate(-200.0)");
  // The arrow in it still points where the air goes, from north: east for a west wind.
  expect(container.querySelector<SVGElement>(".wind-arrow")!.style.transform).toBe("rotate(90deg)");
  unmount();
  expect(turns.size).toBe(0);
  expect(
    render(<WindIndicator />)
      .container.querySelector("svg > g")!
      .getAttribute("transform"),
  ).toBeNull();
});

it("shows nothing while the vehicle reports no wind", () => {
  expect(render(<WindIndicator />).container.innerHTML).toBe("");
});
