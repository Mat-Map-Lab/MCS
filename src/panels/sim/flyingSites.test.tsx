import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { startApp } from "../../test/harness";
import { FLYING_SITES, siteOf, siteStart } from "./flyingSites";

describe("Flying sites", () => {
  it("are told from the options, until any of their values changes", () => {
    for (const site of FLYING_SITES) {
      const start = siteStart(site);
      expect(siteOf(start)).toBe(site);
      expect(siteOf({ ...start, homeLat: start.homeLat + 0.0001 })).toBeNull();
      expect(siteOf({ ...start, homeAlt: null })).toBeNull();
      expect(siteOf({ ...start, homeAlt: site.alt + 1 })).toBeNull();
      expect(siteOf({ ...start, heading: site.heading + 1 })).toBeNull();
    }
  });

  it("a site sets the start every map and the simulator use; moving the flag makes it Custom", async () => {
    const app = await startApp({ reply: (cmd) => (cmd === "sitl_frames" ? [] : cmd === "terrain_elevations" ? [null] : undefined) });
    const { SimSetupPanel } = await import("./SimSetupPanel");
    const { getSetting } = await import("../../core/settings");
    const { SIM_OPTIONS_KEY } = await import("./simOptions");
    const { setSimStart } = await import("./simStart");
    render(<SimSetupPanel />);
    const list = await screen.findByRole("combobox", { name: /Flying site/ });
    expect(list).toHaveDisplayValue("Custom");

    fireEvent.change(list, { target: { value: "eli" } });
    const eli = FLYING_SITES[0];
    await waitFor(() => expect(list).toHaveDisplayValue("Eli Field"));
    expect(getSetting(SIM_OPTIONS_KEY, null)).toMatchObject(siteStart(eli));
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    await waitFor(() =>
      expect(app.commands().find((c) => c.cmd === "sitl_start")?.args.options).toMatchObject({
        homeLat: eli.lat,
        homeLon: eli.lon,
        homeAlt: eli.alt,
        heading: eli.heading,
      }),
    );

    setSimStart(eli.lat + 0.001, eli.lon);
    await waitFor(() => expect(list).toHaveDisplayValue("Custom"));
  });
});
