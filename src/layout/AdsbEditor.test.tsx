// LAYOUT > ADS-B traffic: counts the aircraft the "adsb" event brings, and saves the on / off
// button and the type boxes as they change.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { AdsbAircraft } from "../core/types";
import { startApp, vehicle } from "../test/harness";

const aircraft = (icao: number, over: Partial<AdsbAircraft> = {}): AdsbAircraft => ({
  icao, callsign: `T${icao}`, squawk: null, lat: 41.88, lon: -87.61, altitude: 1000, altitudeKind: "geometric",
  heading: 90, speed: 50, vspeed: 0, category: "light", simulated: true, age: 0, reporter: 1, ...over,
});

describe("LAYOUT > ADS-B traffic", () => {
  it("shows what is heard and saves the choices", async () => {
    const app = await startApp();
    const { AdsbEditor } = await import("./AdsbEditor");
    const { getAdsb } = await import("../panels/map/adsb");
    const { trafficStore } = app.telemetry;
    await app.sendTelemetry(vehicle());
    await act(() => app.emit("adsb", [aircraft(1), aircraft(2, { category: "rotorcraft" })]));
    expect(trafficStore.get()).toHaveLength(2);

    render(<AdsbEditor />);
    expect(screen.getByText("2 aircraft heard now, 2 shown with these choices.")).toBeInTheDocument();
    expect(screen.getAllByText("(1 now)", { exact: false })).toHaveLength(2); // light, helicopter

    fireEvent.click(screen.getByLabelText(/Helicopters/));
    expect(getAdsb().groups).toEqual({ rotorcraft: false });
    expect(screen.getByText("2 aircraft heard now, 1 shown with these choices.")).toBeInTheDocument();

    const toggle = screen.getByRole("button", { pressed: true });
    fireEvent.click(toggle);
    expect(getAdsb().show).toBe(false);
    expect(screen.getByRole("button", { pressed: false })).toBe(toggle);
    expect(JSON.parse(localStorage.getItem("mcs.adsb.display.v1")!)).toMatchObject({ show: false, groups: { rotorcraft: false } });

    // The link closed: Rust sends an empty list once.
    await act(() => app.emit("adsb", []));
    expect(screen.getByText("No aircraft heard now.")).toBeInTheDocument();
  });
});
