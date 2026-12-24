// Component test: SETTINGS > RTK / GPS Inject. NTRIP: a pasted address fills the fields, the
// caster's list picks a mountpoint (a network one turns on sending the position), Connect sends
// the source to Rust. A base GPS: the survey-in shows, its position is saved and used again,
// sending to the vehicle is turned off while connected.
import { act as reactAct, fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { Mountpoint, RtkConnect, RtkStatus } from "../core/types";
import { startApp } from "../test/harness";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

const OFF: RtkStatus = {
  state: "off",
  source: null,
  error: null,
  inject: true,
  bytes: 0,
  bytesPerS: 0,
  frames: 0,
  badFrames: 0,
  sent: 0,
  notSent: 0,
  tooLong: 0,
  sendError: null,
  lastFrameMsAgo: null,
  messages: [],
  constellations: [],
  surveyIn: null,
  base: null,
  waitingForPosition: false,
  acks: 0,
  naks: 0,
  canConfigure: false,
  surveyInStarting: false,
  surveyInError: null,
  surveyInStarts: 0,
  baseFix: null,
};

const mount = (name: string, needsPosition: boolean): Mountpoint => ({
  name,
  identifier: "Chicago",
  format: "RTCM 3.2",
  formatDetails: "1005(10),1074(1)",
  navSystem: "GPS+GLO",
  country: "USA",
  lat: 41.9,
  lon: -87.6,
  needsPosition,
});

describe("RTK / GPS Inject page", () => {
  it("NTRIP: paste, pick a mountpoint from the caster's list, connect", async () => {
    localStorage.clear();
    let status = OFF;
    const app = await startApp({
      reply: (cmd) => {
        if (cmd === "rtk_status") return status;
        if (cmd === "list_ports") return [];
        if (cmd === "ntrip_mountpoints") return [mount("NEAR1", false), mount("VRS3", true)];
        if (cmd === "rtk_connect") return (status = { ...OFF, state: "connected", source: "NTRIP caster.example:2102/VRS3" });
        if (cmd === "rtk_disconnect") return (status = OFF);
        return undefined;
      },
    });
    const { RtkInject } = await import("./RtkInject");
    render(<RtkInject />);
    await settle();

    fireEvent.click(screen.getByRole("button", { name: "NTRIP caster" }));
    const paste = screen.getByRole("textbox", { name: "Caster address to paste" });
    fireEvent.change(paste, { target: { value: "http://me:pw@caster.example:2102/OLD" } });
    fireEvent.keyDown(paste, { key: "Enter" });
    await settle();
    expect(screen.getByRole("textbox", { name: "Caster" })).toHaveValue("caster.example");
    expect(screen.getByRole("textbox", { name: "Caster port" })).toHaveValue("2102");
    expect(screen.getByRole("textbox", { name: "Username" })).toHaveValue("me");
    expect(screen.getByLabelText("Password")).toHaveValue("pw");
    expect(screen.getByRole("textbox", { name: "Mountpoint" })).toHaveValue("OLD");
    expect(paste).toHaveValue("");

    fireEvent.click(screen.getByRole("button", { name: "List mountpoints" }));
    await settle();
    expect(app.commands().find((c) => c.cmd === "ntrip_mountpoints")?.args.caster).toEqual({
      host: "caster.example",
      port: 2102,
      username: "me",
      password: "pw",
    });
    const vrs = screen.getByText("VRS3").closest("tr")!;
    fireEvent.click(within(vrs).getByRole("button", { name: "Use" }));
    await settle();
    expect(screen.getByRole("textbox", { name: "Mountpoint" })).toHaveValue("VRS3");
    expect(screen.getByRole("checkbox", { name: /Send the vehicle's position/ })).toBeChecked();

    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await settle();
    const sent = app.commands().find((c) => c.cmd === "rtk_connect")!;
    expect(sent.args.inject).toBe(true);
    expect((sent.args.config as RtkConnect).source).toEqual({
      kind: "ntrip",
      caster: { host: "caster.example", port: 2102, username: "me", password: "pw" },
      mountpoint: "VRS3",
      sendPosition: true,
    });
    expect(screen.getByText(/Connected to NTRIP caster.example/)).toBeInTheDocument();
    // The source can't change while connected; the same button disconnects.
    expect(screen.getByRole("button", { name: "Base GPS (serial)" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    await settle();
    expect(app.commands().some((c) => c.cmd === "rtk_disconnect")).toBe(true);
  });

  it("base GPS: survey-in, save its position, use it again; sending off while connected", async () => {
    localStorage.clear();
    const surveyed = { lat: 41.8586, lon: -87.6081, heightM: 150.25, accuracyM: 1.8 };
    let status: RtkStatus = {
      ...OFF,
      state: "connected",
      source: "base GPS on COM7 at 115200",
      canConfigure: true,
      frames: 12,
      sent: 12,
      constellations: ["gps", "glonass"],
      messages: [{ number: 1074, name: "GPS MSM4", count: 10, bytes: 1500, msAgo: 200 }],
      surveyIn: { durationS: 75, position: surveyed, observations: 75, valid: true, active: false },
      base: surveyed,
    };
    const app = await startApp({
      reply: (cmd, args) => {
        if (cmd === "rtk_status") return status;
        if (cmd === "list_ports") return [{ name: "COM7", description: "u-blox GNSS receiver" }];
        if (cmd === "rtk_set_inject") return (status = { ...status, inject: args.on as boolean });
        if (cmd === "rtk_survey_in" || cmd === "rtk_use_position") return status;
        return undefined;
      },
    });
    const { RtkInject } = await import("./RtkInject");
    render(<RtkInject />);
    await settle();

    expect(screen.getByText("Position is valid", { exact: false })).toBeInTheDocument();
    expect(screen.getByText("GPS MSM4")).toBeInTheDocument();
    expect(screen.getByText("12 sent to the vehicle", { exact: false })).toBeInTheDocument();

    // Rewriting the base takes a second click (LAYOUT > Confirmations, "rtkBase").
    fireEvent.click(screen.getByRole("button", { name: /Restart survey-in/ }));
    await settle();
    expect(app.commands().some((c) => c.cmd === "rtk_survey_in")).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: /Restart it\?/ }));
    await settle();
    expect(app.commands().find((c) => c.cmd === "rtk_survey_in")?.args.settings).toEqual({ accuracyM: 2, durationS: 60 });

    const name = screen.getByRole("textbox", { name: "Name for this position" });
    fireEvent.change(name, { target: { value: "North field" } });
    fireEvent.blur(name);
    fireEvent.click(screen.getByRole("button", { name: "Save position" }));
    await settle();
    const row = screen.getByText("North field").closest("tr")!;
    fireEvent.click(within(row).getByRole("button", { name: /Use/ }));
    await settle();
    fireEvent.click(within(row).getByRole("button", { name: /Use it\?/ }));
    await settle();
    expect(app.commands().find((c) => c.cmd === "rtk_use_position")?.args.position).toEqual(surveyed);

    fireEvent.click(screen.getByRole("checkbox", { name: "Send corrections to the vehicle" }));
    await settle();
    expect(app.commands().find((c) => c.cmd === "rtk_set_inject")?.args.on).toBe(false);
    expect(screen.getByText(/Not sent to the vehicle/)).toBeInTheDocument();
  });

  // Issue #250: a survey-in that has just started has no position yet; the page crashed on it.
  it("base GPS: a survey-in just started shows without a position", async () => {
    localStorage.clear();
    const status: RtkStatus = {
      ...OFF,
      state: "connected",
      source: "base GPS on COM76 at 115200",
      canConfigure: true,
      surveyIn: { durationS: 0, position: null, observations: 0, valid: false, active: true },
    };
    await startApp({
      reply: (cmd) => {
        if (cmd === "rtk_status") return status;
        if (cmd === "list_ports") return [{ name: "COM76", description: "u-blox GNSS receiver" }];
        return undefined;
      },
    });
    const { RtkInject } = await import("./RtkInject");
    render(<RtkInject />);
    await settle();

    expect(screen.getByText("Surveying in", { exact: false })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Save position" })).toBeNull();
  });

  // A restart waits for the base to stop its old survey-in; a base that keeps it is said so.
  it("base GPS: a restarting survey-in, and one that didn't start", async () => {
    localStorage.clear();
    let status: RtkStatus = {
      ...OFF,
      state: "connected",
      source: "base GPS on COM76 at 115200",
      canConfigure: true,
      surveyInStarting: true,
    };
    await startApp({
      reply: (cmd) => {
        if (cmd === "rtk_status") return status;
        if (cmd === "list_ports") return [{ name: "COM76", description: "u-blox GNSS receiver" }];
        return undefined;
      },
    });
    const { RtkInject } = await import("./RtkInject");
    const view = render(<RtkInject />);
    await settle();
    expect(screen.getByText("Starting the survey-in…")).toBeInTheDocument();
    expect(screen.getByText("Accuracy (m)")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Save position" })).toBeNull();
    view.unmount();

    status = { ...status, surveyInStarting: false, surveyInError: "the base kept its finished survey-in instead of starting a new one" };
    render(<RtkInject />);
    await settle();
    expect(screen.getByText(/The survey-in didn't start: the base kept its finished survey-in/)).toBeInTheDocument();
  });
});
