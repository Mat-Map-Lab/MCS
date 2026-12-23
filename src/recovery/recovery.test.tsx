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
    expect(screen.getByText("Altitude above home").nextElementSibling?.textContent).toMatch(/^123(\.0+)? m$/);
    // Right wing down: the horizon turns the other way; nose up: it moves down.
    expect(screen.getByTestId("horizon").getAttribute("transform")).toBe("rotate(-20) translate(0 10)");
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
    const folders = new Set([...seen].map((f) => path.relative(path.resolve("src"), f).split(path.sep)[0]));
    expect([...folders].sort()).toEqual(["core", "recovery", "shell"]);
  });
});
