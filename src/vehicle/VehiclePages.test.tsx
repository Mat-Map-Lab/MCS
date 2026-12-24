// Component tests: VEHICLE > Accelerometer, Compass, Radio Calibration and Battery Monitor send
// the right calibration commands, follow the calibration the vehicle reports, and write the
// parameters a calibration produces.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { type ReactElement, createElement } from "react";
import { describe, expect, it } from "vitest";
import type { MagCal, Param, ParamMeta, VehicleState } from "../core/types";
import { startApp, vehicle, type App } from "../test/harness";

let app: App;

/** `setReply`: what param_set answers (default: the value sent, as a vehicle that took it). */
let setReply: (value: number) => number = (value) => value;
/** What setup_command answers (default: "accepted"). */
let setupReply: () => string = () => "accepted";

async function start(params: Record<string, number>, v: VehicleState, meta: Record<string, ParamMeta> = {}) {
  const list: Param[] = Object.entries(params).map(([name, value]) => ({ name, value, ptype: Number.isInteger(value) ? 4 : 9, default: null }));
  setReply = (value) => value;
  setupReply = () => "accepted";
  app = await startApp({
    reply: (cmd, a) => {
      if (cmd === "param_set") return setReply(a.value as number);
      if (cmd === "params_download") return { params: list, hasDefaults: false, via: "ftp" };
      if (cmd === "param_meta") return { source: "test", docsMatch: "exact", params: meta };
      if (cmd === "param_set") return a.value;
      if (cmd === "setup_command") return setupReply();
      return undefined;
    },
  });
  await app.sendTelemetry(v);
  const ps = await import("./paramStore");
  await ps.refreshParams({ sysid: v.sysid, compid: v.compid });
  await ps.loadMeta(v.firmware);
  return ps;
}

const sent = () =>
  app
    .commands()
    .filter((c) => c.cmd === "setup_command")
    .map((c) => c.args.command);
const writes = () =>
  app
    .commands()
    .filter((c) => c.cmd === "param_set")
    .map((c) => [c.args.name, c.args.value]);
const wait = (ms: number) => act(() => new Promise((r) => setTimeout(r, ms)));
const copter = (over: Partial<VehicleState> = {}) => vehicle({ firmware: "ArduCopter", vehicleClass: "copter", mavType: 2, ...over });

describe("Accelerometer page", () => {
  const params = { INS_ACC_ID: 1, INS_ACCOFFS_X: 0, INS_ACCOFFS_Y: 0, INS_ACCOFFS_Z: 0, AHRS_TRIM_X: 0, AHRS_TRIM_Y: 0 };

  it("runs the six-position calibration the autopilot asks for", async () => {
    await start(params, copter());
    const { AccelCalibration } = await import("./AccelCalibration");
    render(<AccelCalibration />);
    await waitFor(() => expect(screen.getByText("IMU 1: not calibrated")).toBeInTheDocument());
    fireEvent.click(screen.getByText("Calibrate Accel"));
    await waitFor(() => expect(sent()).toEqual([{ kind: "accelFull" }]));

    await app.sendTelemetry(copter({ accelCal: { kind: "place", position: "left" }, roll: 0 }));
    await waitFor(() => expect(screen.getByText("2 / 6: Left side")).toBeInTheDocument());
    expect(screen.getByText("Not in this position yet")).toBeInTheDocument();
    await app.sendTelemetry(copter({ accelCal: { kind: "place", position: "left" }, roll: -88 }));
    await waitFor(() => expect(screen.getByText(/In position/)).toBeInTheDocument());
    fireEvent.click(screen.getByText("Done: vehicle is left side"));
    await waitFor(() => expect(sent()).toContainEqual({ kind: "accelPosition", position: "left" }));

    await app.sendTelemetry(copter({ accelCal: { kind: "success" } }));
    await waitFor(() => expect(screen.getByText("✓ Accelerometer calibration successful.")).toBeInTheDocument());
    expect(screen.getByText("Calibrate again")).toBeInTheDocument();
  });

  it("offers the reboot a successful calibration needs, once", async () => {
    await start(params, copter());
    const { AccelCalibration } = await import("./AccelCalibration");
    const page = render(<AccelCalibration />);
    await app.sendTelemetry(copter({ accelCal: { kind: "sampling", position: "back" } }));
    await waitFor(() => expect(screen.getByText(/can't be stopped/)).toBeInTheDocument());
    expect(screen.queryByText(/Reboot needed/)).not.toBeInTheDocument();
    await app.sendTelemetry(copter({ accelCal: { kind: "success" } }));
    await waitFor(() => expect(screen.getByText(/Reboot needed/)).toBeInTheDocument());
    expect(screen.getByText("Accelerometer calibration", { exact: false, selector: ".setup-banner span" })).toBeInTheDocument();
    fireEvent.click(screen.getByText("⟳ Reboot autopilot"));
    fireEvent.click(screen.getByText("Reboot now?"));
    await waitFor(() => expect(sent()).toContainEqual({ kind: "reboot" }));
    await waitFor(() => expect(screen.queryByText(/Reboot needed/)).not.toBeInTheDocument());

    // The state still says success: opening the page again doesn't ask again.
    page.unmount();
    render(<AccelCalibration />);
    await waitFor(() => expect(screen.getByText("Calibrate again")).toBeInTheDocument());
    expect(screen.queryByText(/Reboot needed/)).not.toBeInTheDocument();
  });

  it("won't calibrate while armed", async () => {
    await start(params, copter({ armed: true }));
    const { AccelCalibration } = await import("./AccelCalibration");
    render(<AccelCalibration />);
    await waitFor(() => expect(screen.getByText("Calibrate Accel")).toBeDisabled());
    expect(screen.getByText("Calibrate Level")).toBeDisabled();
  });
});

describe("Compass page", () => {
  const params = {
    COMPASS_ENABLE: 1,
    COMPASS_DEV_ID: 97539,
    COMPASS_DEV_ID2: 131874,
    COMPASS_PRIO1_ID: 97539,
    COMPASS_PRIO2_ID: 131874,
    COMPASS_PRIO3_ID: 0,
    COMPASS_USE: 1,
    COMPASS_USE2: 1,
    COMPASS_EXTERNAL: 1,
    COMPASS_EXTERN2: 0,
    COMPASS_ORIENT: 0,
    COMPASS_ORIENT2: 0,
    COMPASS_OFS_X: 5,
    COMPASS_OFS_Y: -20,
    COMPASS_OFS_Z: 30,
    COMPASS_OFS2_X: 0,
    COMPASS_OFS2_Y: 0,
    COMPASS_OFS2_Z: 0,
    COMPASS_CAL_FIT: 16,
  };
  const cal = (compass: number, over: Partial<MagCal> = {}): MagCal => ({
    compass,
    status: "runningStepOne",
    attempt: 1,
    percent: 40,
    sections: Array(10).fill(0),
    direction: [0, 0, 0],
    report: null,
    ...over,
  });

  it("lists the compasses, swaps priorities, calibrates and asks for a reboot", async () => {
    await start(params, copter({ magField: [500e-7, 950e-7] }));
    const { CompassCalibration } = await import("./CompassCalibration");
    render(<CompassCalibration />);
    await waitFor(() => expect(screen.getByText("DroneCAN node 125, sensor 1")).toBeInTheDocument());
    expect(screen.getByText("500 mG")).toBeInTheDocument();
    expect(screen.getByText("950 mG")).toHaveClass("warn-text"); // unusual field
    expect(screen.getByText("not calibrated")).toBeInTheDocument(); // compass 2's offsets are 0

    fireEvent.click(screen.getByLabelText("Move compass 2 up"));
    await waitFor(() =>
      expect(writes()).toEqual([
        ["COMPASS_PRIO2_ID", 97539],
        ["COMPASS_PRIO1_ID", 131874],
      ]),
    );
    await waitFor(() => expect(screen.getByText(/Reboot needed/)).toBeInTheDocument());

    fireEvent.click(screen.getByLabelText("Save automatically when done", { exact: false }));
    fireEvent.click(screen.getByText("Start"));
    await waitFor(() => expect(sent()).toEqual([{ kind: "compassStart", autosave: false, retry: true, delay: 0 }]));
    await app.sendTelemetry(copter({ magCal: [cal(0), cal(1, { percent: 70 })] }));
    await waitFor(() => expect(screen.getByLabelText("Compass 2 progress")).toHaveAttribute("aria-valuenow", "70"));
    expect(screen.getByText("Accept")).toBeDisabled();

    const report = {
      fitness: 4.2,
      offsets: [10, 20, 30] as [number, number, number],
      diagonals: [1, 1, 1] as [number, number, number],
      offDiagonals: [0, 0, 0] as [number, number, number],
      scaleFactor: 0,
      autosaved: false,
      orientationConfidence: 0,
      oldOrientation: 0,
      newOrientation: 0,
    };
    await app.sendTelemetry(copter({ magCal: [cal(0, { status: "success", percent: 100, report }), cal(1, { status: "success", percent: 100, report })] }));
    await waitFor(() => expect(screen.getByText("Accept")).not.toBeDisabled());
    expect(screen.getAllByText("Fitness 4.2")).toHaveLength(2);
    fireEvent.click(screen.getByText("Accept"));
    await waitFor(() => expect(sent()).toContainEqual({ kind: "compassAccept" }));
    await waitFor(() => expect(screen.getByText(/Compass calibration take/)).toBeInTheDocument());
  });
});

describe("Radio Calibration page", () => {
  const params: Record<string, number> = { RCMAP_ROLL: 1, RCMAP_PITCH: 2, RCMAP_THROTTLE: 3, RCMAP_YAW: 4, FLTMODE_CH: 5, FS_THR_ENABLE: 1, FS_THR_VALUE: 975 };
  for (let n = 1; n <= 6; n++)
    Object.assign(params, { [`RC${n}_MIN`]: 1100, [`RC${n}_MAX`]: 1900, [`RC${n}_TRIM`]: 1500, [`RC${n}_REVERSED`]: 0, [`RC${n}_OPTION`]: 0 });
  for (let n = 1; n <= 6; n++) params[`FLTMODE${n}`] = 0;
  const rc = (...ch: number[]) => copter({ rcChannels: ch });

  it("records each stick's range, then the centers, and writes only the channels that moved", async () => {
    await start(params, rc(1500, 1500, 1000, 1500, 1300, 1500));
    const { RadioCalibration } = await import("./RadioCalibration");
    render(<RadioCalibration />);
    await waitFor(() => expect(sent()).toContainEqual({ kind: "rcFast", fast: true }));
    await waitFor(() => expect(screen.getByText("Calibrate Radio")).not.toBeDisabled());
    expect(screen.getByText("Mode switch")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Calibrate Radio"));
    for (const frame of [
      [1000, 2000, 1000, 1000, 1300, 1500],
      [2000, 1000, 2000, 2000, 1300, 1500],
      [1990, 1010, 1990, 1990, 1300, 1500],
    ]) {
      await app.sendTelemetry(rc(...frame));
      await wait(80);
    }
    fireEvent.click(screen.getByText("Next: center the sticks"));
    await app.sendTelemetry(rc(1502, 1497, 1000, 1500, 1300, 1500));
    await wait(80);
    // The throttle low is above the failsafe (975 + 10): no warning; channels 5 and 6 didn't move.
    expect(screen.queryByText(/failsafe/)).not.toBeInTheDocument();
    expect(screen.getAllByText("not moved: unchanged")).toHaveLength(2);
    fireEvent.click(screen.getByText("Save calibration"));
    await waitFor(() => expect(screen.getByText("Calibrated 4 channels (1, 2, 3, 4).")).toBeInTheDocument());
    expect(writes()).toEqual([
      ["RC1_MIN", 1000],
      ["RC1_MAX", 2000],
      ["RC1_TRIM", 1502],
      ["RC2_MIN", 1000],
      ["RC2_MAX", 2000],
      ["RC2_TRIM", 1497],
      ["RC3_MIN", 1000],
      ["RC3_MAX", 2000],
      ["RC3_TRIM", 1000],
      ["RC4_MIN", 1000],
      ["RC4_MAX", 2000], // RC4_TRIM is already 1500
    ]);
  });

  it("shows each stick's axis in the Option column and remaps it by swapping", async () => {
    await start(params, rc(1500, 1500, 1000, 1500, 1300, 1500));
    const { RadioCalibration } = await import("./RadioCalibration");
    render(<RadioCalibration />);
    await waitFor(() => expect(screen.getByLabelText("Channel 1 stick")).toHaveValue("roll"));
    expect(screen.getByLabelText("Channel 4 stick")).toHaveValue("yaw");
    expect(screen.queryByText("Use")).not.toBeInTheDocument();
    expect(screen.getByLabelText("RC6_OPTION")).toBeInTheDocument(); // not a stick: its option
    fireEvent.change(screen.getByLabelText("Channel 1 stick"), { target: { value: "pitch" } });
    await waitFor(() =>
      expect(writes()).toEqual([
        ["RCMAP_PITCH", 1],
        ["RCMAP_ROLL", 2],
      ]),
    );
    await waitFor(() => expect(screen.getByLabelText("Channel 2 stick")).toHaveValue("roll"));
    expect(screen.getByLabelText("Channel 1 stick")).toHaveValue("pitch");
    await waitFor(() => expect(screen.getByText(/Reboot needed/)).toBeInTheDocument());
  });

  it("puts a Spektrum satellite into bind mode with the protocol picked, only while disarmed", async () => {
    await start(params, rc(1500, 1500, 1000, 1500, 1300, 1500));
    const { RadioCalibration } = await import("./RadioCalibration");
    render(<RadioCalibration />);
    await waitFor(() => expect(screen.getByText("Bind DSMX").closest("button")).not.toBeDisabled());
    expect(screen.getByText("Bind DSM2")).toBeInTheDocument();
    expect(screen.getByText("Bind DSM8")).toBeInTheDocument();
    const dsm8 = screen.getByText("Bind DSM8").closest("button")!;
    fireEvent.click(dsm8);
    expect(sent()).not.toContainEqual(expect.objectContaining({ kind: "spektrumBind" })); // asks first
    fireEvent.click(dsm8);
    await waitFor(() => expect(sent()).toContainEqual({ kind: "spektrumBind", protocol: "dsmx8" }));

    await app.sendTelemetry(copter({ armed: true, rcChannels: [1500, 1500, 1000, 1500, 1300, 1500] }));
    await waitFor(() => expect(screen.getByText("Bind DSMX").closest("button")).toBeDisabled());
  });

  it("says when the autopilot has only started bind mode, not confirmed it", async () => {
    await start(params, rc(1500, 1500, 1000, 1500, 1300, 1500));
    setupReply = () => "in progress";
    const { RadioCalibration } = await import("./RadioCalibration");
    render(<RadioCalibration />);
    const dsmx = await waitFor(() => screen.getByText("Bind DSMX").closest("button")!);
    fireEvent.click(dsmx);
    fireEvent.click(dsmx);
    await waitFor(() => expect(screen.getByText(/hasn't confirmed it/)).toBeInTheDocument());
    expect(screen.queryByText(/the receiver is in bind mode/)).not.toBeInTheDocument();
  });

  it("asks again when another vehicle is selected between the two clicks", async () => {
    await start(params, rc(1500, 1500, 1000, 1500, 1300, 1500));
    await app.sendTelemetry([
      copter({ rcChannels: [1500, 1500, 1000, 1500, 1300, 1500] }),
      copter({ sysid: 2, rcChannels: [1500, 1500, 1000, 1500, 1300, 1500] }),
    ]);
    const { RadioCalibration } = await import("./RadioCalibration");
    const { selectedSysidStore } = await import("../core/telemetry");
    render(<RadioCalibration />);
    await waitFor(() => expect(screen.getByText("Bind DSMX").closest("button")).not.toBeDisabled());
    fireEvent.click(screen.getByText("Bind DSMX").closest("button")!);
    act(() => selectedSysidStore.set(2));
    fireEvent.click(screen.getByText("Bind DSMX").closest("button")!); // a first click for vehicle 2
    await wait(50);
    expect(sent()).not.toContainEqual(expect.objectContaining({ kind: "spektrumBind" }));
  });

  it("shows the mode switch position", async () => {
    await start(params, rc(1500, 1500, 1000, 1500, 1555, 1500));
    const { RadioCalibration } = await import("./RadioCalibration");
    render(<RadioCalibration />);
    await waitFor(() => expect(document.querySelector(".radio-modes li.active .radio-mode-n")?.textContent).toBe("4"));
  });

  it("lists each flight mode and channel option with its number beside its name", async () => {
    const doc = (vs: [number, string][]): ParamMeta => ({
      displayName: "",
      description: "",
      units: "",
      range: null,
      increment: null,
      values: vs,
      bitmask: [],
      readOnly: false,
      rebootRequired: false,
      user: "Standard",
    });
    const modes = doc([
      [0, "Stabilize"],
      [5, "Loiter"],
      [6, "RTL"],
    ]);
    const meta: Record<string, ParamMeta> = { RC6_OPTION: doc([[0, "Do Nothing"]]) };
    for (let n = 1; n <= 6; n++) meta[`FLTMODE${n}`] = modes;
    await start(params, rc(1500, 1500, 1000, 1500, 1300, 1500), meta);
    const { RadioCalibration } = await import("./RadioCalibration");
    render(<RadioCalibration />);
    const mode1 = await waitFor(() => screen.getByLabelText("FLTMODE1"));
    expect(within(mode1).getByRole("option", { name: "Loiter - 5" })).toBeInTheDocument();
    expect(within(screen.getByLabelText("RC6_OPTION")).getByRole("option", { name: "Do Nothing - 0" })).toBeInTheDocument();
  });
});

describe("Battery Monitor page", () => {
  const params = {
    BATT_MONITOR: 4,
    BATT_VOLT_PIN: 2,
    BATT_CURR_PIN: 3,
    BATT_VOLT_MULT: 10,
    BATT_AMP_PERVLT: 17,
    BATT_AMP_OFFSET: 0,
    BATT_CAPACITY: 5000,
    BATT_LOW_VOLT: 14,
    BATT_CRT_VOLT: 13.2,
    BATT2_MONITOR: 0,
  };
  const meta = {
    BATT_MONITOR: {
      displayName: "Monitor",
      description: "",
      units: "",
      range: null,
      increment: null,
      values: [
        [0, "Disabled"],
        [4, "Analog Voltage and Current"],
      ],
      bitmask: [],
      readOnly: false,
      rebootRequired: true,
      user: "Standard",
    },
  } as Record<string, ParamMeta>;
  const batt = (voltage: number, current: number) =>
    copter({ batteries: [{ id: 0, voltage, cells: [], current, consumed: 1000 * 3.6, remaining: 60, temperature: null }] });

  it("shows the reading per cell and calibrates the voltage and current from a meter", async () => {
    await start(params, batt(16, 10), meta);
    const { BatteryMonitor } = await import("./BatteryMonitor");
    render(<BatteryMonitor />);
    await waitFor(() => expect(screen.getByText("16.00 V")).toBeInTheDocument());
    expect(screen.getByText("4.00 V / cell")).toBeInTheDocument(); // 4S guessed
    expect(screen.getByText("1000 mAh used")).toBeInTheDocument();
    expect(screen.getAllByText("3.50 V/cell")).toHaveLength(1); // low voltage 14 V on 4S

    fireEvent.change(screen.getByLabelText("Measured voltage"), { target: { value: "16.4" } });
    fireEvent.click(await screen.findByText("Set VOLT_MULT = 10.25"));
    fireEvent.change(screen.getByLabelText("Measured current"), { target: { value: "12" } });
    fireEvent.click(await screen.findByText("Set AMP_PERVLT = 20.4"));
    await waitFor(() =>
      expect(writes()).toEqual([
        ["BATT_VOLT_MULT", 10.25],
        ["BATT_AMP_PERVLT", 20.4],
      ]),
    );
  });

  it("calibrates the current from the mAh a charger put back", async () => {
    await start(params, batt(16, 10), meta);
    const { BatteryMonitor } = await import("./BatteryMonitor");
    render(<BatteryMonitor />);
    fireEvent.change(await screen.findByLabelText("Charger put back"), { target: { value: "1100" } });
    fireEvent.click(await screen.findByText("Set AMP_PERVLT = 18.7")); // 17 × 1100 / 1000
    await waitFor(() => expect(writes()).toEqual([["BATT_AMP_PERVLT", 18.7]]));
  });

  it("asks for a reboot after changing the monitor type, and sets up another monitor", async () => {
    await start(params, batt(16, 10), meta);
    const { BatteryMonitor } = await import("./BatteryMonitor");
    render(<BatteryMonitor />);
    const card = (await screen.findByText("Battery 1")).closest("section") as HTMLElement;
    fireEvent.change(within(card).getByLabelText("BATT_MONITOR"), { target: { value: "0" } });
    await waitFor(() => expect(writes()).toEqual([["BATT_MONITOR", 0]]));
    await waitFor(() => expect(screen.getByText(/Reboot needed/)).toBeInTheDocument());
    expect(screen.getByText("BATT_MONITOR", { exact: false, selector: ".setup-banner span" })).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Set up another battery monitor"), { target: { value: "1" } });
    await waitFor(() => expect(screen.getByText("Battery 2")).toBeInTheDocument());

    fireEvent.click(screen.getByText("⟳ Reboot autopilot"));
    fireEvent.click(screen.getByText("Reboot now?"));
    await waitFor(() => expect(sent()).toContainEqual({ kind: "reboot" }));
    await waitFor(() => expect(screen.queryByText(/Reboot needed/)).not.toBeInTheDocument());
  });
});

describe("Failsafes page", () => {
  const params = {
    FS_THR_ENABLE: 1,
    FS_THR_VALUE: 975,
    RC_FS_TIMEOUT: 1,
    FS_GCS_ENABLE: 0,
    FS_GCS_TIMEOUT: 5,
    FS_EKF_ACTION: 1,
    FS_EKF_THRESH: 0.8,
    FENCE_ENABLE: 1,
    FENCE_TYPE: 3,
    FENCE_ACTION: 1,
    RCMAP_THROTTLE: 3,
    BATT_MONITOR: 4,
    BATT_VOLT_MULT: 10,
    BATT_CAPACITY: 5000,
    BATT_LOW_VOLT: 14.1,
    BATT_CRT_VOLT: 13.2,
    BATT_LOW_MAH: 0,
    BATT_CRT_MAH: 0,
    BATT_FS_LOW_ACT: 2,
    BATT_FS_CRT_ACT: 1,
    BATT_FS_VOLTSRC: 0,
    BATT_ARM_VOLT: 0,
    BATT2_MONITOR: 0,
  };
  const values = (vs: [number, string][]): ParamMeta => ({
    displayName: "",
    description: "",
    units: "",
    range: null,
    increment: null,
    values: vs,
    bitmask: [],
    readOnly: false,
    rebootRequired: false,
    user: "Standard",
  });
  const meta = {
    FS_THR_ENABLE: values([
      [0, "Disabled"],
      [1, "Enabled always RTL"],
      [3, "Enabled always Land"],
    ]),
    FS_GCS_ENABLE: values([
      [0, "Disabled"],
      [1, "Enabled always RTL"],
    ]),
    FS_EKF_ACTION: values([
      [1, "Land"],
      [2, "AltHold"],
    ]),
    FENCE_ACTION: values([
      [0, "Report Only"],
      [1, "RTL or Land"],
    ]),
    FENCE_TYPE: {
      ...values([]),
      bitmask: [
        [0, "Max altitude"],
        [1, "Circle"],
        [2, "Polygon"],
      ],
    },
    BATT_FS_LOW_ACT: values([
      [0, "Warn only"],
      [2, "RTL"],
    ]),
    BATT_FS_CRT_ACT: values([
      [0, "Warn only"],
      [1, "Land"],
    ]),
  } as Record<string, ParamMeta>;
  const live = (over: Partial<VehicleState> = {}) =>
    copter({
      rcChannels: [1500, 1500, 1100, 1500],
      batteries: [{ id: 0, voltage: 16, cells: [], current: 5, consumed: null, remaining: 60, temperature: null }],
      ...over,
    });
  const lane = (key: string) => document.querySelector(`.fs-lane[data-lane="${key}"]`) as HTMLElement;

  it("draws each failsafe as trigger → action, the ones off as gaps, and writes their settings", async () => {
    await start(params, live(), meta);
    const { Failsafes } = await import("./Failsafes");
    render(<Failsafes />);
    await waitFor(() => expect(within(lane("radio")).getByText("Enabled always RTL")).toBeInTheDocument());
    expect(within(lane("radio")).getByText("after 1 s")).toBeInTheDocument();
    expect(within(lane("radio")).getByText("Throttle (ch 3) 1100 µs")).toBeInTheDocument();
    expect(within(lane("gcs")).getByText("Nothing happens")).toBeInTheDocument();
    expect(within(lane("ekf")).getByText("Land")).toBeInTheDocument();
    expect(within(lane("BATT")).getByText("RTL")).toBeInTheDocument();
    expect(within(lane("fence")).getByText("RTL or Land")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("FS_GCS_ENABLE"), { target: { value: "1" } });
    await waitFor(() => expect(within(lane("gcs")).getByText("after 5 s")).toBeInTheDocument());
    fireEvent.click(within(screen.getByRole("group", { name: "FENCE_TYPE" })).getByLabelText("Polygon"));
    await waitFor(() =>
      expect(writes()).toEqual([
        ["FS_GCS_ENABLE", 1],
        ["FENCE_TYPE", 7],
      ]),
    );

    await app.sendTelemetry(live({ rcChannels: [1500, 1500, 900, 1500] })); // receiver's failsafe throttle
    await waitFor(() => expect(lane("radio")).toHaveClass("tripped"));
  });

  it("rehearses a lost link: the stage the vehicle would be in at each second", async () => {
    await start({ ...params, FS_GCS_ENABLE: 1 }, live(), meta);
    const { Failsafes } = await import("./Failsafes");
    render(<Failsafes />);
    const slider = await screen.findByLabelText("Seconds since the link was lost");
    fireEvent.change(slider, { target: { value: "2" } });
    await waitFor(() => expect(within(lane("radio")).getByText("Enabled always RTL")).toHaveClass("now"));
    expect(within(lane("gcs")).queryByText("still flying as before…")).toBeInTheDocument();
    expect(lane("ekf")).toHaveClass("asleep");
    fireEvent.change(slider, { target: { value: "6" } });
    await waitFor(() => expect(within(lane("gcs")).getByText("Enabled always RTL")).toHaveClass("now"));
    fireEvent.click(screen.getByText("Live"));
    await waitFor(() => expect(screen.getByText("Throttle (ch 3) 1100 µs")).toBeInTheDocument());
  });

  it("two quick check box clicks keep each other's bits", async () => {
    await start(params, live(), meta);
    const { Failsafes } = await import("./Failsafes");
    render(<Failsafes />);
    const bits = within(await screen.findByRole("group", { name: "FENCE_TYPE" }));
    fireEvent.click(bits.getByLabelText("Polygon")); // 3 → 7
    fireEvent.click(bits.getByLabelText("Max altitude")); // while that is in flight: 7 → 6
    await waitFor(() =>
      expect(writes()).toEqual([
        ["FENCE_TYPE", 7],
        ["FENCE_TYPE", 6],
      ]),
    );
  });

  // Issue #246: bit 0 refuses every mode change after a breach until back inside the fence.
  describe("FENCE_OPTIONS bit 0 warning", () => {
    const optionBits = {
      FENCE_OPTIONS: {
        ...values([]),
        bitmask: [
          [0, "Disable mode change following fence action until fence breach is cleared"],
          [1, "Allow union of inclusion areas"],
        ],
      },
    } as Record<string, ParamMeta>;
    const plane = (over: Partial<VehicleState> = {}) => vehicle({ firmware: "ArduPlane", ...over });
    const warning = () => screen.queryByText(/You will not have control of the aircraft after a fence breach/);
    const pages: Record<string, () => Promise<ReactElement>> = {
      Failsafes: async () => createElement((await import("./Failsafes")).Failsafes),
      "Full Parameter Tree": async () => createElement((await import("./FullParamTree")).FullParamTree),
      "Param Groups": async () => {
        (await import("./paramGroups")).addToGroup(0, "FENCE_OPTIONS");
        return createElement((await import("./ParamGroupsPanel")).ParamGroupsPanel);
      },
    };
    /** Open the page and, in the two lists, select the parameter (its details show below them). */
    const open = async (page: string) => {
      Element.prototype.scrollTo ??= () => {}; // jsdom has none
      const shown = render(await pages[page]());
      if (page !== "Failsafes") {
        await waitFor(() => expect(document.querySelector(".col-name")).toBeInTheDocument());
        fireEvent.mouseDown(screen.getByText("FENCE_OPTIONS", { selector: ".col-name" }));
      } else await screen.findByLabelText("FENCE_OPTIONS");
      return shown;
    };

    it.each(Object.keys(pages))("%s: written out and marked red while bit 0 is set, naming the value to use instead", async (page) => {
      await start({ ...params, FENCE_OPTIONS: 1 }, plane());
      const first = await open(page);
      expect(warning()).toHaveTextContent("with this set to 1");
      expect(warning()).toHaveTextContent("Setting it to 0 is strongly recommended");
      expect(document.querySelector(".param-danger")).toBeInTheDocument();
      first.unmount();

      await start({ ...params, FENCE_OPTIONS: 3 }, plane());
      const second = await open(page);
      expect(warning()).toHaveTextContent("Setting it to 2 is strongly recommended"); // the other option is kept
      second.unmount();

      await start({ ...params, FENCE_OPTIONS: 2 }, plane());
      await open(page);
      expect(warning()).not.toBeInTheDocument();
      expect(document.querySelector(".param-danger")).not.toBeInTheDocument();
    });

    it("not on Rover, which ignores the bit", async () => {
      await start({ ...params, FENCE_OPTIONS: 1 }, vehicle({ firmware: "ArduRover", vehicleClass: "rover" }));
      await open("Failsafes");
      expect(warning()).not.toBeInTheDocument();
    });

    it("goes once the vehicle has taken the bit's check box off", async () => {
      await start({ ...params, FENCE_OPTIONS: 1 }, plane(), optionBits);
      await open("Failsafes");
      expect(warning()).toBeInTheDocument();
      fireEvent.click(within(screen.getByRole("group", { name: "FENCE_OPTIONS" })).getByLabelText(/Disable mode change/));
      await waitFor(() => expect(writes()).toEqual([["FENCE_OPTIONS", 0]]));
      await waitFor(() => expect(warning()).not.toBeInTheDocument());
    });

    it("stays on a safe edit not yet written", async () => {
      const ps = await start({ ...params, FENCE_OPTIONS: 1 }, plane());
      await open("Full Parameter Tree");
      act(() => ps.setPending("FENCE_OPTIONS", 0));
      await waitFor(() => expect(screen.getByText("Undo")).toBeInTheDocument());
      expect(warning()).toBeInTheDocument();
    });
  });

  it("a write is not sent when another parameter list was loaded while asking", async () => {
    const ps = await start(params, live({ armed: true }), meta);
    const { writeSetupParam } = await import("./setupParams");
    const confirm = async () => {
      ps.paramStore.set({ ...ps.paramStore.get(), generation: ps.paramStore.get().generation + 1 }); // e.g. Refresh Params meanwhile
      return true;
    };
    await expect(writeSetupParam("FS_THR_ENABLE", 3, confirm)).rejects.toThrow(/Another vehicle or parameter list/);
    expect(writes()).toEqual([]);
  });

  it("a staged Full Parameter Tree edit is kept when the vehicle refuses the new value", async () => {
    const ps = await start(params, live(), meta);
    ps.setPending("FS_THR_ENABLE", 3);
    setReply = () => 1; // the vehicle keeps its old value
    const { writeSetupParam } = await import("./setupParams");
    await expect(writeSetupParam("FS_THR_ENABLE", 0, async () => true)).rejects.toThrow(/kept FS_THR_ENABLE/);
    expect(ps.paramStore.get().pending.get("FS_THR_ENABLE")).toBe(3);
    setReply = (value) => value;
    await writeSetupParam("FS_THR_ENABLE", 0, async () => true);
    expect(ps.paramStore.get().pending.has("FS_THR_ENABLE")).toBe(false); // replaced once taken
  });

  it("the battery failsafe is one editor: the same settings on Failsafes and Battery Monitor, a change on one shows on the other", async () => {
    await start(params, live(), meta);
    const labelsOn = () => [...document.querySelectorAll('.batt-fs[data-monitor="BATT"] .setup-field-label')].map((e) => e.textContent);
    const { Failsafes } = await import("./Failsafes");
    const { BatteryMonitor } = await import("./BatteryMonitor");
    let page = render(<Failsafes />);
    await waitFor(() => expect(labelsOn().length).toBeGreaterThan(0));
    const onFailsafes = labelsOn();
    const box = document.querySelector('.batt-fs[data-monitor="BATT"] input[aria-label="BATT_LOW_VOLT"]') as HTMLInputElement;
    fireEvent.change(box, { target: { value: "14.4" } });
    fireEvent.blur(box);
    await waitFor(() => expect(writes()).toEqual([["BATT_LOW_VOLT", 14.4]]));
    page.unmount();

    page = render(<BatteryMonitor />);
    await waitFor(() => expect(labelsOn()).toEqual(onFailsafes));
    await waitFor(() => expect((document.querySelector('.batt-fs input[aria-label="BATT_LOW_VOLT"]') as HTMLInputElement).value).toBe("14.4"));
    page.unmount();
  });
});

describe("ESC Calibration page", () => {
  const page = async (params: Record<string, number>, v: VehicleState) => {
    await start(params, v);
    const { EscCalibration } = await import("./EscCalibration");
    return render(<EscCalibration />);
  };
  const button = (name: string) => screen.getByText(name).closest("button")!;

  it("Copter: sets the calibration on a confirmed click, never reboots into it, and cancels it", async () => {
    await page({ ESC_CALIBRATION: 0, MOT_PWM_TYPE: 0 }, copter());
    await waitFor(() => expect(button("Calibrate at next start")).toBeEnabled());
    fireEvent.click(screen.getByText("Calibrate at next start"));
    expect(writes()).toEqual([]);
    fireEvent.click(screen.getByText("Props off? Set it?"));
    await waitFor(() => expect(screen.getByText(/ESC_CALIBRATION = 3/)).toBeInTheDocument());
    expect(writes()).toEqual([["ESC_CALIBRATION", 3]]);
    expect(sent()).toEqual([]);

    // Every reboot button of MCS goes through this.
    const { rebootAutopilot } = await import("./setupParams");
    await expect(rebootAutopilot(1)).rejects.toThrow(/ESC calibration is set/);
    expect(sent()).toEqual([]);

    fireEvent.click(screen.getByText("Cancel calibration"));
    await waitFor(() => expect(screen.queryByText(/ESC_CALIBRATION = 3/)).not.toBeInTheDocument());
    expect(writes()).toEqual([
      ["ESC_CALIBRATION", 3],
      ["ESC_CALIBRATION", 0],
    ]);
    await rebootAutopilot(1);
    expect(sent()).toEqual([{ kind: "reboot" }]);
  });

  it("can't start while armed, nor with DShot", async () => {
    const p = await page({ ESC_CALIBRATION: 0, MOT_PWM_TYPE: 0 }, copter({ armed: true }));
    await waitFor(() => expect(screen.getByText(/Disarm first/)).toBeInTheDocument());
    expect(button("Calibrate at next start")).toBeDisabled();
    p.unmount();
    await page({ ESC_CALIBRATION: 0, MOT_PWM_TYPE: 6 }, copter());
    await waitFor(() => expect(screen.getByText(/These motors use DShot/)).toBeInTheDocument());
    expect(button("Calibrate at next start")).toBeDisabled();
  });

  it("QuadPlane: both methods, a calibration left on stands out and is turned off, also while armed", async () => {
    const plane = (over: Partial<VehicleState> = {}) => vehicle({ firmware: "ArduPlane", ...over });
    await page({ Q_ESC_CAL: 0, Q_M_PWM_TYPE: 0, SERVO3_FUNCTION: 70, SERVO3_MIN: 1000, SERVO3_TRIM: 1000, SERVO3_MAX: 2000, SERVO5_FUNCTION: 33 }, plane());
    await waitFor(() => expect(button("Full throttle")).toBeEnabled());
    fireEvent.click(screen.getByText("Full throttle"));
    fireEvent.click(within(button("Full throttle")).getByText("Props off?"));
    await waitFor(() => expect(screen.getByText(/Q_ESC_CAL = 2/)).toBeInTheDocument());
    expect(screen.getByText("Armed in QSTABILIZE, every VTOL motor runs at full throttle.")).toBeInTheDocument();
    await app.sendTelemetry(plane({ armed: true }));
    await waitFor(() => expect(button("Throttle stick")).toBeDisabled());
    expect(button("Turn calibration off")).toBeEnabled();

    // The forward throttle's output, edited with Servo Output's own table; not the VTOL motors.
    expect(screen.getByLabelText("Min of output 3")).toBeInTheDocument();
    expect(screen.queryByLabelText("Min of output 5")).not.toBeInTheDocument();
  });

  it("Plane's throttle: the steps tick themselves off from the vehicle's state", async () => {
    const plane = (over: Partial<VehicleState> = {}) =>
      vehicle({
        firmware: "ArduPlane",
        modeNum: 10,
        armed: false,
        outputsActive: false,
        rcChannels: [1500, 1500, 1100],
        servoOutputs: [1500, 1500, 1100],
        ...over,
      });
    const params = { SERVO3_FUNCTION: 70, SERVO3_MIN: 1100, SERVO3_TRIM: 1100, SERVO3_MAX: 1900, RC3_MIN: 1100, RC3_MAX: 1900 };
    await page(params, plane());
    const now = () => document.querySelector(".esc-step.now")?.textContent ?? "";
    await waitFor(() => expect(now()).toMatch(/Propeller off/));
    fireEvent.click(screen.getByText("Done: propeller off, battery out"));
    await waitFor(() => expect(now()).toMatch(/Switch to MANUAL/));
    await app.sendTelemetry(plane({ modeNum: 0 }));
    await waitFor(() => expect(now()).toMatch(/safety switch off/));
    await app.sendTelemetry(plane({ modeNum: 0, outputsActive: true }));
    await waitFor(() => expect(now()).toMatch(/^.?\d\. Arm/));
    await app.sendTelemetry(plane({ modeNum: 0, outputsActive: true, armed: true }));
    await waitFor(() => expect(now()).toMatch(/throttle stick to maximum/));
    // The stick at full, the output short of its Max (e.g. THR_MAX): not yet.
    await app.sendTelemetry(plane({ modeNum: 0, outputsActive: true, armed: true, rcChannels: [1500, 1500, 1900], servoOutputs: [1500, 1500, 1700] }));
    await waitFor(() => expect(screen.getByText(/output 3 isn't near its Max/)).toBeInTheDocument());
    await app.sendTelemetry(plane({ modeNum: 0, outputsActive: true, armed: true, rcChannels: [1500, 1500, 1900], servoOutputs: [1500, 1500, 1900] }));
    await waitFor(() => expect(now()).toMatch(/Connect the battery/));
    fireEvent.click(screen.getByText("Beeps heard"));
    await waitFor(() => expect(now()).toMatch(/quickly to zero/));
    await app.sendTelemetry(plane({ modeNum: 0, outputsActive: true, armed: true }));
    await waitFor(() => expect(now()).toMatch(/check that the motor follows/));
    await app.sendTelemetry(plane({ modeNum: 0, outputsActive: true }));
    await waitFor(() => expect(screen.getByText("Calibration finished.")).toBeInTheDocument());
    expect(writes()).toEqual([]); // nothing set on the vehicle
  });

  it("helicopters have none, PX4 is sent elsewhere", async () => {
    const p = await page({ ESC_CALIBRATION: 0, H_RSC_MODE: 2 }, copter());
    await waitFor(() => expect(screen.getByText(/no ESC calibration for helicopters/)).toBeInTheDocument());
    p.unmount();
    await page({ PWM_MAIN_MIN: 1000 }, copter({ firmware: "Px4" }));
    await waitFor(() => expect(screen.getByText(/is for ArduPilot vehicles/)).toBeInTheDocument());
  });
});

describe("where the parameter and file pages are", () => {
  const navLabels = () => [...document.querySelectorAll(".layout-nav-label")].map((e) => e.textContent);

  it("VEHICLE has the parameter, CAN and file pages after the hardware pages; SETTINGS has none of them", async () => {
    // jsdom has no scrolling; the parameter grid scrolls to the selected row.
    Element.prototype.scrollTo ??= () => {};
    app = await startApp();
    const { VehicleView } = await import("../shell/VehicleView");
    const setup = render(<VehicleView />);
    expect(navLabels()).toEqual([
      "Preflight check",
      "Accelerometer",
      "Compass",
      "Radio Calibration",
      "ESC Calibration",
      "Servo Output",
      "Failsafes",
      "Battery Monitor",
      "OSD",
      "Tuning",
      "Motor Test",
      "Full Parameter Tree",
      "Param Groups",
      "Hardware ID",
      "DroneCAN / UAVCAN",
      "Passthrough",
      "MAVFTP",
      "Install Firmware",
    ]);
    fireEvent.click(screen.getByText("MAVFTP"));
    await waitFor(() => expect(screen.getByText("Connect a vehicle to see its files.")).toBeInTheDocument());
    fireEvent.click(screen.getByText("Full Parameter Tree"));
    await waitFor(() => expect(screen.getByText("⟳ Refresh Params")).toBeInTheDocument());
    setup.unmount();

    const { SystemView } = await import("../shell/SystemView");
    render(<SystemView />);
    expect(navLabels()).toEqual([
      "Buttons & Switches",
      "Logic Functions",
      "Actions tab",
      "Confirmations",
      "AHRS / HUD",
      "ADS-B traffic",
      "GCS Relay",
      "RTK / GPS Inject",
      "Video streams",
      "Online services",
      "General",
      "Profiles",
      "Plugins",
    ]);
    // The web demo's marks (src/demo/notInDemo.test.tsx) never show in the desktop app.
    expect(document.querySelector(".not-in-demo")).toBeNull();
  });

  it("the Full Parameter Tree keeps its search, and starts no second write, after leaving VEHICLE", async () => {
    Element.prototype.scrollTo ??= () => {};
    app = await startApp();
    const { paramStore } = await import("./paramStore");
    const { VehicleView } = await import("../shell/VehicleView");
    let setup = render(<VehicleView />);
    fireEvent.click(screen.getByText("Full Parameter Tree"));
    await waitFor(() => expect(screen.getByText("⟳ Refresh Params")).toBeInTheDocument());
    fireEvent.change(screen.getByPlaceholderText("Search name or description…"), { target: { value: "ARSPD" } });
    // A write is running (it goes on while VEHICLE isn't shown), with edits still to write.
    await app.sendTelemetry(vehicle());
    paramStore.set({
      ...paramStore.get(),
      sysid: 1,
      compid: 1,
      link: 1,
      component: null,
      pending: new Map([["ARSPD_USE", 1]]),
      writing: { done: 1, total: 3 },
    });
    setup.unmount();
    setup = render(<VehicleView />);
    await waitFor(() => expect(screen.getByText("⟳ Refresh Params")).toBeInTheDocument());
    expect(screen.getByPlaceholderText<HTMLInputElement>("Search name or description…").value).toBe("ARSPD");
    expect(screen.getByText(/⇪ Write Params \(1\)/).closest("button")?.disabled).toBe(true);
    paramStore.set({ ...paramStore.get(), writing: null });
    await waitFor(() => expect(screen.getByText(/⇪ Write Params \(1\)/).closest("button")?.disabled).toBe(false)); // once it ends
    setup.unmount();
  });
});

describe("Hardware ID page", () => {
  it("lists the sensors the parameters name, decoded", async () => {
    const icm42688 = 2 | (1 << 3) | (0x34 << 16);
    await start({ COMPASS_DEV_ID: 97539, INS_ACC_ID: icm42688, INS_GYR_ID: icm42688, BARO1_DEVID: 1 | (0x77 << 8) | (0x0b << 16) }, copter());
    const { HardwareId } = await import("./HardwareId");
    render(<HardwareId />);
    const acc = (await screen.findByText("Accelerometer 1")).closest("tr")!;
    expect(within(acc).getByText("ICM42688")).toBeInTheDocument();
    expect(within(acc).getByText("SPI")).toBeInTheDocument();
    const compass = screen.getByText("Compass 1").closest("tr")!;
    expect(within(compass).getByText("node 125")).toBeInTheDocument();
    expect(within(screen.getByText("Barometer 1").closest("tr")!).getByText("0x77")).toBeInTheDocument();
    expect(screen.getByText(/Read-only, from the parameters/)).toBeInTheDocument();
    expect(writes()).toEqual([]);
  });
});

describe("Tuning page", () => {
  const params = {
    ATC_RAT_RLL_P: 0.135,
    ATC_RAT_RLL_I: 0.135,
    ATC_RAT_RLL_D: 0.0036,
    ATC_RAT_RLL_PDMX: 0.5,
    ATC_RAT_PIT_P: 0.135,
    ATC_RAT_PIT_I: 0.135,
    ATC_RAT_PIT_D: 0.0036,
    ATC_RAT_PIT_PDMX: 0.5,
    ATC_RAT_YAW_P: 0.18,
    ATC_RAT_YAW_I: 0.018,
    ATC_INPUT_TC: 0.15,
    PSC_NE_POS_P: 0.95,
    WP_SPD: 10.5,
  };
  const box = (name: string) => screen.getByLabelText(name) as HTMLInputElement;
  const type = (name: string, v: string) => {
    fireEvent.change(box(name), { target: { value: v } });
    fireEvent.blur(box(name));
  };

  it("shows the PID grid, the attitude and navigation settings, and writes a gain straight away", async () => {
    await start(params, copter());
    const { Tuning } = await import("./Tuning");
    render(<Tuning />);
    const roll = (await screen.findByText("Roll", { selector: "th" })).closest("tr")!;
    expect(within(roll).getByLabelText("ATC_RAT_RLL_P")).toHaveValue("0.135");
    expect(screen.getByText("Input time constant")).toBeInTheDocument();
    expect(screen.getByText("Horizontal speed")).toBeInTheDocument();
    // The rarer terms are hidden until asked for.
    expect(screen.queryByLabelText("ATC_RAT_RLL_PDMX")).toBeNull();
    fireEvent.click(screen.getByLabelText("More PID terms"));
    expect(screen.getByLabelText("ATC_RAT_RLL_PDMX")).toBeInTheDocument();

    type("ATC_RAT_RLL_P", "0.15");
    await waitFor(() => expect(writes()).toEqual([["ATC_RAT_RLL_P", 0.15]]));
    await wait(300);
    expect(writes()).toEqual([["ATC_RAT_RLL_P", 0.15]]); // pitch untouched unless linked
  });

  it("roll and pitch together: a roll gain also writes the same pitch gain, never yaw", async () => {
    await start(params, copter());
    const { Tuning } = await import("./Tuning");
    render(<Tuning />);
    fireEvent.click(await screen.findByLabelText("Roll and pitch together"));
    type("ATC_RAT_RLL_D", "0.005");
    await waitFor(() =>
      expect(writes()).toEqual(
        expect.arrayContaining([
          ["ATC_RAT_RLL_D", 0.005],
          ["ATC_RAT_PIT_D", 0.005],
        ]),
      ),
    );
    type("ATC_RAT_YAW_P", "0.2");
    await waitFor(() => expect(writes()).toContainEqual(["ATC_RAT_YAW_P", 0.2]));
    expect(writes()).toHaveLength(3);
    fireEvent.click(screen.getByLabelText("Roll and pitch together")); // the setting outlives the test
  });

  it("putting the vehicle's value back while a write is in flight is still written: the newest edit wins", async () => {
    await start(params, copter());
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    setReply = ((v: number) => gate.then(() => v)) as never;
    const { Tuning } = await import("./Tuning");
    render(<Tuning />);
    await screen.findByLabelText("ATC_RAT_RLL_P");
    type("ATC_RAT_RLL_P", "0.2");
    await waitFor(() => expect(writes()).toEqual([["ATC_RAT_RLL_P", 0.2]]));
    type("ATC_RAT_RLL_P", "0.135"); // the vehicle's value, typed back before 0.2 is confirmed
    release();
    await waitFor(() =>
      expect(writes()).toEqual([
        ["ATC_RAT_RLL_P", 0.2],
        ["ATC_RAT_RLL_P", 0.135],
      ]),
    );
  });

  it("says when the list has no tuning parameters", async () => {
    await start({ SYSID_THISMAV: 1 }, copter());
    const { Tuning } = await import("./Tuning");
    render(<Tuning />);
    expect(await screen.findByText("No tuning parameters in this vehicle's list.")).toBeInTheDocument();
  });

  const streamed = () => within(screen.getAllByRole("group", { name: "PID loops streamed" })[0]);

  it("streams a loop from the live graph only when ticked, and Restore puts GCS_PID_MASK back", async () => {
    await start({ ...params, GCS_PID_MASK: 0 }, copter());
    const { Tuning } = await import("./Tuning");
    render(<Tuning />);
    expect(await screen.findByLabelText("Loop graphed")).toHaveValue("roll");
    expect(screen.getByText("Tick Roll rate under Stream to have the vehicle send it.")).toBeInTheDocument();
    await wait(200);
    expect(writes()).toEqual([]); // opening the page changes nothing on the vehicle

    fireEvent.click(streamed().getByLabelText("Roll rate"));
    await waitFor(() => expect(writes()).toEqual([["GCS_PID_MASK", 1]]));
    fireEvent.click(streamed().getByLabelText("Vertical acceleration"));
    await waitFor(() => expect(writes()).toContainEqual(["GCS_PID_MASK", 9]));
    fireEvent.click(await screen.findByText("Restore (0)"));
    await waitFor(() =>
      expect(writes()).toEqual([
        ["GCS_PID_MASK", 1],
        ["GCS_PID_MASK", 9],
        ["GCS_PID_MASK", 0],
      ]),
    );
    await waitFor(() => expect(screen.queryByText(/^Restore/)).toBeNull());
  });

  it("Restore belongs to the connection: the same sysid on a new link is maybe another vehicle", async () => {
    const ps = await start({ ...params, GCS_PID_MASK: 0 }, copter());
    const { linkStore } = await import("../core/telemetry");
    const { Tuning } = await import("./Tuning");
    render(<Tuning />);
    fireEvent.click(await streamed().findByLabelText("Roll rate"));
    expect(await screen.findByText("Restore (0)")).toBeInTheDocument();
    // Another connection, its list read (vehicle B, sysid 1 too, its mask 1).
    act(() => {
      linkStore.set({ ...linkStore.get(), link: 2 });
      ps.paramStore.set({ ...ps.paramStore.get(), link: 2 });
    });
    await waitFor(() => expect(screen.queryByText(/^Restore/)).toBeNull());
    fireEvent.click(streamed().getByLabelText("Yaw rate"));
    expect(await screen.findByText("Restore (1)")).toBeInTheDocument(); // B's own value
  });

  it("a tick while Restore is being written keeps Restore (the mask isn't back to the old value)", async () => {
    await start({ ...params, GCS_PID_MASK: 0 }, copter());
    const { Tuning } = await import("./Tuning");
    render(<Tuning />);
    fireEvent.click(await streamed().findByLabelText("Roll rate"));
    await waitFor(() => expect(writes()).toEqual([["GCS_PID_MASK", 1]]));
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    setReply = ((v: number) => gate.then(() => v)) as never;
    fireEvent.click(await screen.findByText("Restore (0)"));
    await waitFor(() => expect(writes()).toContainEqual(["GCS_PID_MASK", 0]));
    fireEvent.click(streamed().getByLabelText("Yaw rate")); // while 0 is in flight
    release();
    await waitFor(() =>
      expect(writes()).toEqual([
        ["GCS_PID_MASK", 1],
        ["GCS_PID_MASK", 0],
        ["GCS_PID_MASK", 4],
      ]),
    );
    await wait(400);
    expect(screen.getByText("Restore (0)")).toBeInTheDocument();
  });

  it("folds sections: Collapse all leaves their titles; graphing a loop or jumping to a section opens it", async () => {
    await start({ ...params, GCS_PID_MASK: 0 }, copter());
    const { Tuning } = await import("./Tuning");
    render(<Tuning />);
    await screen.findByLabelText("ATC_RAT_RLL_P");
    expect(screen.getByText("● on the graph")).toBeInTheDocument(); // the rate section: roll is graphed
    fireEvent.click(screen.getByText("Collapse all"));
    expect(screen.queryByLabelText("ATC_RAT_RLL_P")).toBeNull();
    expect(screen.queryByLabelText("PSC_NE_POS_P")).toBeNull();
    expect(screen.getByRole("button", { name: /Position controller/, expanded: false })).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Loop graphed"), { target: { value: "accz" } });
    expect(await screen.findByLabelText("PSC_NE_POS_P")).toBeInTheDocument();
    expect(screen.queryByLabelText("ATC_RAT_RLL_P")).toBeNull();
    fireEvent.click(within(screen.getByRole("navigation", { name: "Tuning sections" })).getByText("Waypoint navigation"));
    expect(await screen.findByLabelText("WP_SPD")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Waypoint navigation/, expanded: true }));
    expect(screen.queryByLabelText("WP_SPD")).toBeNull();

    // The graph folds too: nothing asked of the vehicle while it is hidden.
    fireEvent.click(screen.getByRole("button", { name: /Live response/ }));
    expect(screen.queryByLabelText("Loop graphed")).toBeNull();
  });

  it("GCS_PID_MASK is one editor: DATA > Data Graph offers the same loops, and a tick on one shows on the other", async () => {
    await start({ ...params, GCS_PID_MASK: 0 }, copter());
    const settings = await import("../core/settings");
    settings.setSetting("tuning.series.v1", [{ id: "pid1desired", color: 0 }]);
    const { Tuning } = await import("./Tuning");
    const { TuningPanel } = await import("../panels/tuning/TuningPanel");
    render(<Tuning />);
    render(<TuningPanel />);
    await screen.findByLabelText("Loop graphed");
    const groups = await screen.findAllByRole("group", { name: "PID loops streamed" });
    expect(groups).toHaveLength(2);
    const labels = (g: HTMLElement) =>
      within(g)
        .getAllByRole("checkbox")
        .map((c) => c.closest("label")!.textContent);
    expect(labels(groups[1])).toEqual(labels(groups[0]));
    expect(labels(groups[0])).toEqual(["Roll rate", "Pitch rate", "Yaw rate", "Vertical acceleration"]);
    fireEvent.click(within(groups[1]).getByLabelText("Yaw rate"));
    await waitFor(() => expect(writes()).toEqual([["GCS_PID_MASK", 4]]));
    await waitFor(() => expect(within(groups[0]).getByLabelText("Yaw rate")).toBeChecked());
    expect(within(groups[0]).getByText("Restore (0)")).toBeInTheDocument();
  });

  it("PID Tuning panel: one section at a time, picked from the page's, written as on the page", async () => {
    await start({ ...params, GCS_PID_MASK: 0 }, copter());
    const { PidTuningPanel } = await import("./TuningPanels");
    render(<PidTuningPanel />);
    const pick = (await screen.findByLabelText("Tuning section")) as HTMLSelectElement;
    expect([...pick.options].map((o) => o.textContent)).toEqual([
      "Rate controllers (roll, pitch, yaw) ●", // the graphed loop's section (Roll rate)
      "Attitude and input shaping",
      "Position controller",
      "Waypoint navigation",
    ]);
    // Only the section picked; always open (no fold button).
    expect(screen.getByLabelText("ATC_RAT_RLL_P")).toHaveValue("0.135");
    expect(screen.queryByText("Input time constant")).toBeNull();
    expect(screen.queryByRole("button", { expanded: true })).toBeNull();
    fireEvent.change(pick, { target: { value: pick.options[1].value } });
    expect(await screen.findByText("Input time constant")).toBeInTheDocument();
    expect(screen.queryByLabelText("ATC_RAT_RLL_P")).toBeNull();
    type("ATC_INPUT_TC", "0.2");
    await waitFor(() => expect(writes()).toEqual([["ATC_INPUT_TC", 0.2]]));
    // The page's display options, shared with it.
    fireEvent.change(pick, { target: { value: pick.options[0].value } });
    expect(await screen.findByLabelText("More PID terms")).not.toBeChecked();
    expect(screen.getByLabelText("Roll and pitch together")).toBeInTheDocument();
  });

  it("PID Graph panel mirrors the page's graph: one loop setting, the same streaming editor", async () => {
    await start({ ...params, GCS_PID_MASK: 0 }, copter());
    const { Tuning } = await import("./Tuning");
    const { PidGraphPanel } = await import("./TuningPanels");
    render(<Tuning />);
    render(<PidGraphPanel />);
    await waitFor(() => expect(screen.getAllByLabelText("Loop graphed")).toHaveLength(2));
    const [page, panel] = screen.getAllByLabelText("Loop graphed") as HTMLSelectElement[];
    expect([...panel.options].map((o) => o.textContent)).toEqual([...page.options].map((o) => o.textContent));
    const yaw = [...panel.options].find((o) => o.textContent === "Yaw rate")!.value;
    fireEvent.change(panel, { target: { value: yaw } });
    await waitFor(() => expect(page.value).toBe(yaw));
    expect(screen.getByText(/Live response: Yaw rate/)).toBeInTheDocument();
    const groups = screen.getAllByRole("group", { name: "PID loops streamed" });
    fireEvent.click(within(groups[1]).getByLabelText("Yaw rate"));
    await waitFor(() => expect(writes()).toEqual([["GCS_PID_MASK", 4]]));
    await waitFor(() => expect(within(groups[0]).getByLabelText("Yaw rate")).toBeChecked());
    fireEvent.change(panel, { target: { value: page.options[0].value } }); // the setting outlives the test
  });
});
