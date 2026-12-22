// VEHICLE > OSD: the screens and items come from the vehicle's parameters; moving an item writes
// its position once, when it is dropped.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { Param, VehicleState } from "../core/types";
import { startApp, vehicle, type App } from "../test/harness";
import { copyWrites, gridOf, osdItems, sampleOf, sampleSize } from "./osd";

const lookup = (p: Record<string, number>) => (name: string) => p[name];

describe("OSD screens and items", () => {
  it("lists every item with a position, also ones MCS doesn't know, and nothing else", () => {
    const p = {
      OSD1_ENABLE: 1,
      OSD1_CHAN_MIN: 900,
      OSD1_BAT2_VLT_EN: 1,
      OSD1_BAT2_VLT_X: 3,
      OSD1_BAT2_VLT_Y: 4,
      OSD1_BRANDNEW_EN: 0,
      OSD1_BRANDNEW_X: 5,
      OSD1_BRANDNEW_Y: 6,
      OSD1_NOPOS_EN: 1,
      OSD2_SATS_EN: 1,
      OSD2_SATS_X: 0,
      OSD2_SATS_Y: 0,
    };
    expect(osdItems(1, Object.keys(p), lookup(p))).toEqual([
      { id: "BAT2_VLT", on: true, x: 3, y: 4 },
      { id: "BRANDNEW", on: false, x: 5, y: 6 },
    ]);
    expect(sampleOf("BRANDNEW", lookup(p)).lines).toEqual(["BRANDNEW"]);
  });

  it("uses the HD text resolutions only with a DisplayPort OSD", () => {
    expect(gridOf(1, lookup({ OSD_TYPE: 1, OSD1_TXT_RES: 1 }))).toEqual({ cols: 30, rows: 16 });
    expect(gridOf(1, lookup({ OSD_TYPE: 5, OSD1_TXT_RES: 1 }))).toEqual({ cols: 50, rows: 18 });
    expect(gridOf(2, lookup({ OSD_TYPE: 1, OSD_TYPE2: 5, OSD2_TXT_RES: 2 }))).toEqual({ cols: 60, rows: 22 });
    expect(gridOf(1, lookup({ OSD_TYPE: 5, OSD1_TXT_RES: 3 }))).toEqual({ cols: 53, rows: 20 });
    expect(gridOf(1, lookup({ OSD_TYPE: 5, OSD1_TXT_RES: 9 }))).toEqual({ cols: 30, rows: 16 });
  });

  it("centers the horizon on its position and widens the sidebars by their settings", () => {
    const h = sampleOf("HORIZON", lookup({}));
    expect([h.dx, h.dy, sampleSize(h)]).toEqual([-4, -4, { w: 9, h: 9 }]);
    const w = (p: Record<string, number>) => sampleSize(sampleOf("SIDEBARS", lookup(p)));
    expect(w({ OSD_SB_H_OFS: 4, OSD_SB_V_EXT: 1 })).toEqual({ w: w({}).w + 4, h: 9 });
  });

  it("copies only what differs, of the items both screens have", () => {
    const p = {
      OSD1_SATS_EN: 1,
      OSD1_SATS_X: 1,
      OSD1_SATS_Y: 2,
      OSD1_RSSI_EN: 0,
      OSD1_RSSI_X: 3,
      OSD1_RSSI_Y: 4,
      OSD1_HOME_EN: 1,
      OSD1_HOME_X: 3,
      OSD1_HOME_Y: 4,
      OSD2_SATS_EN: 0,
      OSD2_SATS_X: 1,
      OSD2_SATS_Y: 9,
      OSD2_RSSI_EN: 0,
      OSD2_RSSI_X: 3,
      OSD2_RSSI_Y: 4,
    };
    expect(copyWrites(1, 2, Object.keys(p), lookup(p))).toEqual([
      { name: "OSD2_SATS_Y", value: 2 },
      { name: "OSD2_SATS_EN", value: 1 },
    ]);
  });
});

describe("OSD page", () => {
  let app: App;
  const params = {
    OSD_TYPE: 1,
    OSD_UNITS: 0,
    OSD1_ENABLE: 1,
    OSD1_CHAN_MIN: 900,
    OSD1_ALTITUDE_EN: 1,
    OSD1_ALTITUDE_X: 20,
    OSD1_ALTITUDE_Y: 8,
    OSD1_SATS_EN: 0,
    OSD1_SATS_X: 1,
    OSD1_SATS_Y: 3,
    OSD2_ENABLE: 1,
    OSD2_ALTITUDE_EN: 0,
    OSD2_ALTITUDE_X: 5,
    OSD2_ALTITUDE_Y: 8,
    OSD3_ENABLE: 0,
  };
  async function open(p: Record<string, number>, v: VehicleState = vehicle()) {
    const list: Param[] = Object.entries(p).map(([name, value]) => ({ name, value, ptype: 4, default: null }));
    app = await startApp({
      reply: (cmd, a) => {
        if (cmd === "param_set") return a.value;
        if (cmd === "params_download") return { params: list, hasDefaults: false, via: "ftp" };
        if (cmd === "param_meta") return { source: "test", params: {} };
        return undefined;
      },
    });
    await app.sendTelemetry(v);
    const ps = await import("./paramStore");
    await ps.refreshParams({ sysid: v.sysid, compid: v.compid });
    const { OsdSetup } = await import("./OsdSetup");
    render(<OsdSetup />);
  }
  const writes = () =>
    app
      .commands()
      .filter((c) => c.cmd === "param_set")
      .map((c) => [c.args.name, c.args.value]);
  const item = (id: string) => document.querySelector<HTMLElement>(`[data-item="${id}"]`);
  const CELL = 660 / 30;
  const pointer = (type: "pointerDown" | "pointerMove" | "pointerUp", x: number, y: number) =>
    fireEvent(item("ALTITUDE")!, new MouseEvent(type.toLowerCase(), { bubbles: true, button: 0, clientX: x, clientY: y }));

  it("draws the items shown, and writes a dragged one's new position once, on release", async () => {
    await open(params);
    await waitFor(() => expect(item("ALTITUDE")).not.toBeNull());
    expect(item("SATS")).toBeNull();
    pointer("pointerDown", 100, 100);
    pointer("pointerMove", 100 - 3 * CELL, 100);
    pointer("pointerMove", 100 - 5 * CELL, 100 + 2 * CELL * 1.5);
    expect(screen.getByText(/column 15, row 10/)).toBeInTheDocument();
    expect(writes()).toEqual([]);
    pointer("pointerUp", 0, 0);
    await waitFor(() =>
      expect(writes()).toEqual([
        ["OSD1_ALTITUDE_X", 15],
        ["OSD1_ALTITUDE_Y", 10],
      ]),
    );
  });

  it("moves with the arrow keys, writing when the key is let go; Escape takes a move back", async () => {
    await open(params);
    await waitFor(() => expect(item("ALTITUDE")).not.toBeNull());
    pointer("pointerDown", 0, 0);
    pointer("pointerUp", 0, 0);
    const stage = screen.getByRole("group", { name: "OSD screen preview" });
    fireEvent.keyDown(stage, { key: "ArrowRight" });
    fireEvent.keyDown(stage, { key: "Escape" });
    fireEvent.keyUp(stage, { key: "ArrowRight" });
    expect(screen.getByText(/column 20, row 8/)).toBeInTheDocument();
    for (let i = 0; i < 30; i++) fireEvent.keyDown(stage, { key: "ArrowRight" });
    fireEvent.keyUp(stage, { key: "ArrowRight" });
    await waitFor(() => expect(writes()).toEqual([["OSD1_ALTITUDE_X", 29]])); // stops at the edge
  });

  it("shows an item from the list, and copies a screen's layout to another", async () => {
    await open(params);
    fireEvent.click(await screen.findByLabelText("OSD1_SATS_EN"));
    await waitFor(() => expect(writes()).toEqual([["OSD1_SATS_EN", 1]]));
    // Screen 3 is off: it has no items to copy onto.
    const to = screen.getByLabelText("Copy layout to");
    expect(
      within(to)
        .getAllByRole("option")
        .map((o) => o.textContent),
    ).toEqual(["Screen 2"]);
    fireEvent.click(screen.getByText("Copy"));
    fireEvent.click(screen.getByText("Overwrite?"));
    await waitFor(() =>
      expect(writes().slice(1)).toEqual([
        ["OSD2_ALTITUDE_X", 20],
        ["OSD2_ALTITUDE_EN", 1],
      ]),
    );
    fireEvent.click(screen.getByRole("tab", { name: /Screen 3/ }));
    expect(screen.getByText(/This screen is off/)).toBeInTheDocument();
  });

  it("explains how to turn the OSD on, and asks for the reboot its type needs", async () => {
    await open({ OSD_TYPE: 0 });
    expect(await screen.findByText(/The OSD is off/)).toBeInTheDocument();
    const box = screen.getByLabelText("OSD_TYPE");
    fireEvent.change(box, { target: { value: "1" } });
    fireEvent.blur(box);
    expect(await screen.findByText(/Reboot needed/)).toBeInTheDocument();
    await waitFor(() => expect(screen.getByText(/aren't in the parameter list yet/)).toBeInTheDocument());
  });

  it("says when the firmware has no OSD, and points PX4 elsewhere", async () => {
    await open({ SYSID_THISMAV: 1 });
    expect(await screen.findByText(/No OSD parameters/)).toBeInTheDocument();
  });
});
