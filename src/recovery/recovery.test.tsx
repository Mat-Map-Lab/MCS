// The recovery page: what it shows, its reloads, and that it stays apart from what may have crashed.
import { readFileSync } from "node:fs";
import path from "node:path";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, vehicle } from "../test/harness";

beforeEach(() => localStorage.clear());
afterEach(cleanup);

async function open(crash: { reason: "outOfMemory" | null; inARow: number } | null = { reason: "outOfMemory", inARow: 4 }) {
  const app = await startApp();
  const { RecoveryPage } = await import("./RecoveryPage");
  const openMcs = vi.fn();
  render(<RecoveryPage crash={crash} openMcs={openMcs} />);
  return { app, openMcs };
}

describe("recovery page", () => {
  it("says why it opened, and reloads MCS on one click", async () => {
    const { openMcs } = await open();
    expect(screen.getByText(/Crashed 4 times in a row\./).textContent).toContain("Last reason: out of memory.");
    fireEvent.click(screen.getByRole("button", { name: "Reload MCS" }));
    expect(openMcs).toHaveBeenCalledOnce();
  });

  it("shows the vehicle's flight data, and says when it is old", async () => {
    const { app } = await open();
    expect(screen.getByText("No vehicle.")).toBeInTheDocument();
    await act(() => app.sendTelemetry(vehicle({ armed: true, altRel: 123, roll: 20, pitch: 5 })));
    expect(await screen.findByText("ARMED")).toBeInTheDocument();
    expect(screen.getByText("Auto")).toBeInTheDocument();
    expect(screen.queryByText("No vehicle.")).toBeNull();
    expect(screen.getByText("Altitude above home").nextElementSibling?.textContent).toMatch(/^123(\.0+)? m$/);
    // Right wing down: the horizon turns the other way; nose up: it moves down.
    expect(screen.getByTestId("horizon").getAttribute("transform")).toBe("rotate(-20) translate(0 13)");
    expect(screen.queryByRole("alert")).toBeNull();

    await act(() => app.sendTelemetry(vehicle({ connected: false, msSinceHeartbeat: 12_000 })));
    expect((await screen.findByRole("alert")).textContent).toContain("No data from the vehicle for 12 s");
  });

  it("sends RTL on the second click, and nothing by itself", async () => {
    const { app } = await open();
    await act(() => app.sendTelemetry(vehicle({ armed: true })));
    const button = await screen.findByRole("button", { name: /RTL/ });
    fireEvent.click(button);
    expect(app.commands()).toEqual([]);
    fireEvent.click(button);
    expect(app.commands()).toEqual([{ cmd: "rtl", args: { sysid: 1 } }]);
    expect(await screen.findByText("Sent: RTL")).toBeInTheDocument();
  });

  it("disarms without force on the second click, and never arms", async () => {
    const { app } = await open();
    await act(() => app.sendTelemetry(vehicle({ armed: true })));
    const button = await screen.findByRole("button", { name: /Disarm/ });
    const warning = screen.getByText("Confirm disarm? You cannot re-arm from this page.");
    expect(warning).toHaveAttribute("aria-hidden", "true");
    fireEvent.click(button);
    expect(warning).toHaveAttribute("aria-hidden", "false");
    expect(app.commands()).toEqual([]);
    fireEvent.click(button);
    const sent = [{ cmd: "arm", args: { sysid: 1, arm: false, force: false } }];
    expect(app.commands()).toEqual(sent);

    await act(() => app.sendTelemetry(vehicle({ armed: false })));
    expect(await screen.findByText("DISARMED")).toBeInTheDocument();
    const off = screen.getByRole("button", { name: /Disarm/ });
    expect(off).toBeDisabled();
    fireEvent.click(off);
    fireEvent.click(off);
    expect(app.commands()).toEqual(sent);
    expect(screen.queryByRole("button", { name: /^Arm/ })).toBeNull();
  });

  it("names the vehicle RTL goes to when there are several, and asks again for another", async () => {
    const { app } = await open();
    await act(() => app.sendTelemetry([vehicle(), vehicle({ sysid: 2 })]));
    fireEvent.click(await screen.findByRole("button", { name: /RTL vehicle 1/ }));
    fireEvent.change(await screen.findByRole("combobox"), { target: { value: "2" } });
    const second = await screen.findByRole("button", { name: /RTL vehicle 2/ });
    fireEvent.click(second);
    expect(app.commands()).toEqual([]);
    fireEvent.click(second);
    expect(app.commands()).toEqual([{ cmd: "rtl", args: { sysid: 2 } }]);
  });

  it("plots the vehicle around home, north up", async () => {
    const { app } = await open();
    const home = { lat: 41.86, lon: -87.61, alt: 180 };
    // 0.004° north: 445 m, in a 500 m ring.
    await act(() => app.sendTelemetry(vehicle({ home, lat: 41.864, lon: -87.61, heading: 90 })));
    expect((await screen.findByTestId("vehicle")).getAttribute("transform")).toBe("translate(0.00,-75.70) rotate(90)");
    expect(screen.getByText("500 m")).toBeInTheDocument();
  });

  it("rounds the ring up to 1, 2 or 5", async () => {
    const { ringFor } = await import("./PositionPlot");
    expect([0, NaN, 100, 101, 445, 900, 3_000_000].map(ringFor)).toEqual([100, 100, 100, 200, 500, 1000, 5_000_000]);
  });

  it("forgets the built-in layouts and 3D maps on the second click, and nothing else", async () => {
    const { MAP_KEYS } = await import("../panels/map/mapModes");
    const gone = ["layout.flightData.v2", "layout.plan.v3", MAP_KEYS.threeD, `${MAP_KEYS.threeD}@map~1`];
    const kept = ["layout.myScreen.v2", "units.v2", MAP_KEYS.mode];
    for (const k of [...gone, ...kept]) localStorage.setItem(`mcs.${k}`, "{}");
    const { openMcs } = await open();
    const button = screen.getByRole("button", { name: /Reload with default layouts/ });
    fireEvent.click(button);
    expect(openMcs).not.toHaveBeenCalled();
    fireEvent.click(button);
    expect(openMcs).toHaveBeenCalledOnce();
    for (const k of gone) expect(localStorage.getItem(`mcs.${k}`), k).toBeNull();
    for (const k of kept) expect(localStorage.getItem(`mcs.${k}`), k).toBe("{}");
  });

  it("knows the built-in screens' workspaces", async () => {
    const { defaultScreens, workspaceIdOf } = await import("../shell/screens");
    const { BUILT_IN_WORKSPACES } = await import("./defaultLayouts");
    const builtIn = defaultScreens().filter((s) => s.kind === "workspace");
    expect([...BUILT_IN_WORKSPACES].sort()).toEqual(builtIn.map((s) => workspaceIdOf(s.id)).sort());
  });

  it("loads no panel, map or dock code", () => {
    const seen = new Set<string>();
    const visit = (file: string) => {
      if (seen.has(file)) return;
      seen.add(file);
      const code = readFileSync(file, "utf8");
      for (const [, from] of code.matchAll(/^(?:import|export)\s(?!type\b)[^;]*?from "([^"]+)"/gm)) {
        if (!from.startsWith(".")) {
          expect(from, file).not.toMatch(/dockview|maplibre/);
          continue;
        }
        const base = path.resolve(path.dirname(file), from);
        const found = [base, `${base}.ts`, `${base}.tsx`].find((f) => /\.tsx?$/.test(f) && readable(f));
        if (found) visit(found);
      }
    };
    const readable = (f: string) => {
      try {
        readFileSync(f);
        return true;
      } catch {
        return false;
      }
    };
    visit(path.resolve("src/recovery/main.tsx"));
    // It reads the saved screens as it loads: they may be what is broken.
    expect(seen).not.toContain(path.resolve("src/shell/screens.ts"));
    const folders = new Set([...seen].map((f) => path.relative(path.resolve("src"), f).split(path.sep)[0]));
    expect([...folders].sort()).toEqual(["core", "recovery", "shell"]);
  });
});
