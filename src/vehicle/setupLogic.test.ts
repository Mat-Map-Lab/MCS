// The VEHICLE setup pages' logic: accelerometer positions and IMU status, compass device ids and slots,
// the hardware id list, radio calibration plans, battery calibration sums, and the page list's status.
import { describe, expect, it } from "vitest";
import { heldStill, imuStatus, inPosition } from "./accelCal";
import { ampPerVoltName, corrected, guessCells, monitors } from "./battery";
import { compassSlots, decodeDeviceId, describeCompass, fitnessLevel, sectionsFilled, unusedCompasses } from "./compass";
import { describeDevice, hardwareRows, hardwareText } from "./sensorIds";
import { capture, emptyCapture, modeParams, modeSlot, planCalibration, rcChannels, rcMap, remapWrites, stickPos, throttleFailsafe } from "./radioCal";
import { MANUAL_MODE, NO_PROGRESS, type ThrottleLive, advanceThrottle, pwmEnd, pwmKind, throttleStep, uncalibratedOutput } from "./escCal";
import { pageStatus } from "./setupStatus";

const getter = (p: Record<string, number>) => (n: string) => p[n];

describe("accelerometer", () => {
  it("knows each position from roll and pitch", () => {
    expect(inPosition("level", 3, -5)).toBe(true);
    expect(inPosition("level", 40, 0)).toBe(false);
    expect(inPosition("left", -85, 4)).toBe(true);
    expect(inPosition("left", 85, 4)).toBe(false);
    expect(inPosition("right", 92, -3)).toBe(true);
    expect(inPosition("noseDown", 120, -80)).toBe(true); // roll means nothing near vertical
    expect(inPosition("noseUp", -30, 75)).toBe(true);
    expect(inPosition("noseUp", 0, 40)).toBe(false);
    expect(inPosition("back", -178, 2)).toBe(true);
    expect(inPosition("back", 175, 1)).toBe(true);
    expect(inPosition("back", 90, 0)).toBe(false);
  });

  it("is held still only after enough steady samples", () => {
    const s = (t: number, roll: number) => ({ t, roll, pitch: 0 });
    expect(heldStill([s(0, 0), s(1000, 1), s(2000, 0.5)], 2000)).toBe(true);
    expect(heldStill([s(1500, 0), s(2000, 0)], 2000)).toBe(false); // not long enough
    expect(heldStill([s(0, 0), s(1000, 8), s(2000, 0)], 2000)).toBe(false); // moved
  });

  it("tells calibrated IMUs from untouched ones", () => {
    const p = {
      INS_ACC_ID: 1,
      INS_ACCOFFS_X: 0.01,
      INS_ACCOFFS_Y: 0,
      INS_ACCOFFS_Z: 0,
      INS_ACCSCAL_X: 1,
      INS_ACCSCAL_Y: 1,
      INS_ACCSCAL_Z: 1,
      INS_ACC2_ID: 2,
      INS_ACC2OFFS_X: 0,
      INS_ACC2OFFS_Y: 0,
      INS_ACC2OFFS_Z: 0,
      INS_ACC2SCAL_X: 1,
      INS_ACC2SCAL_Y: 1,
      INS_ACC2SCAL_Z: 1,
      INS_ACC3_ID: 0,
      INS_ACC3OFFS_X: 0,
      INS_ACC3OFFS_Y: 0,
      INS_ACC3OFFS_Z: 0,
    };
    expect(imuStatus(getter(p)).map((i) => [i.n, i.calibrated])).toEqual([
      [1, true],
      [2, false],
    ]);
    expect(pageStatus("accel", getter(p))).toEqual({ level: "warn", text: "Not calibrated: IMU 2" });
  });
});

describe("compass", () => {
  it("decodes ArduPilot device ids", () => {
    // IST8310 on I2C bus 1, address 0x0E.
    const id = 1 | (1 << 3) | (0x0e << 8) | (0x0a << 16);
    expect(decodeDeviceId(id)).toEqual({ busType: 1, bus: 1, address: 0x0e, devType: 0x0a });
    expect(describeCompass(id)).toBe("IST8310 on I2C bus 1, address 0x0E");
    expect(describeCompass(97539)).toBe("DroneCAN node 125, sensor 1"); // SITL's first compass
    expect(describeCompass(2 | (0x99 << 16))).toBe("type 0x99 on SPI bus 0");
    expect(describeCompass(0)).toBe("none");
  });

  it("lists the slots by priority and finds unused and missing compasses", () => {
    const p = {
      COMPASS_DEV_ID: 111,
      COMPASS_DEV_ID2: 222,
      COMPASS_DEV_ID3: 333,
      COMPASS_DEV_ID4: 444,
      COMPASS_PRIO1_ID: 222,
      COMPASS_PRIO2_ID: 111,
      COMPASS_PRIO3_ID: 555,
      COMPASS_USE: 1,
      COMPASS_USE2: 1,
      COMPASS_USE3: 0,
      COMPASS_OFS_X: 10,
      COMPASS_OFS_Y: 0,
      COMPASS_OFS_Z: 0,
      COMPASS_OFS2_X: 0,
      COMPASS_OFS2_Y: 0,
      COMPASS_OFS2_Z: 0,
    };
    const slots = compassSlots(getter(p));
    expect(slots.map((s) => [s.n, s.devId, s.detected])).toEqual([
      [1, 222, true],
      [2, 111, true],
      [3, 555, false],
    ]);
    expect(slots[1].names).toEqual({
      use: "COMPASS_USE2",
      external: "COMPASS_EXTERN2",
      orient: "COMPASS_ORIENT2",
      ofs: ["COMPASS_OFS2_X", "COMPASS_OFS2_Y", "COMPASS_OFS2_Z"],
    });
    expect(unusedCompasses(getter(p), slots)).toEqual([333, 444]);
    expect(pageStatus("compass", getter(p))).toEqual({ level: "warn", text: "Not calibrated" }); // slot 2 offsets all 0
    expect(pageStatus("compass", getter({ ...p, COMPASS_OFS2_X: 900 }))).toEqual({ level: "warn", text: "Large offsets" });
    expect(pageStatus("compass", getter({ ...p, COMPASS_OFS2_X: 90 }))).toEqual({ level: "ok", text: "Calibrated" });
  });

  it("judges fitness against the autopilot's limit and counts sections", () => {
    expect(fitnessLevel(5, 16)).toBe("good");
    expect(fitnessLevel(12, 16)).toBe("ok");
    expect(fitnessLevel(20, 16)).toBe("bad");
    expect(fitnessLevel(5, undefined)).toBe("good");
    expect(sectionsFilled([0xff, 0x01, 0, 0, 0, 0, 0, 0, 0, 0x80])).toBe(10);
  });
});

describe("radio calibration", () => {
  const params: Record<string, number> = {};
  for (let n = 1; n <= 8; n++) Object.assign(params, { [`RC${n}_MIN`]: 1100, [`RC${n}_MAX`]: 1900, [`RC${n}_TRIM`]: 1500 });
  const get = getter(params);

  it("records each channel's range and plans what to write", () => {
    const channels = rcChannels((n) => n in params);
    expect(channels).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
    let c = emptyCapture();
    const frames = [
      [1500, 1500, 1000, 1500, 1000, 1500, 0, 1500],
      [2000, 1000, 2000, 1010, 2000, 1500, 0, 1510],
      [1000, 2000, 1500, 2000, 1500, 1500, 0, 1500],
    ];
    for (const f of frames) c = capture(c, f);
    expect(capture(c, frames[0])).toBe(c); // nothing new
    const now = [1502, 1498, 1001, 1500, 1000, 1500, 0, 1500];
    const plan = planCalibration(c, now, channels, rcMap(get), 975);
    expect(plan[0]).toEqual({ ch: 1, min: 1000, max: 2000, trim: 1502, moved: true, warnings: [] });
    expect(plan[2]).toMatchObject({ ch: 3, min: 1000, trim: 1001, moved: true });
    expect(plan[2].warnings).toEqual([]); // 1000 is above the failsafe 975 + 10
    expect(plan[3]).toMatchObject({ ch: 4, min: 1010, max: 2000, moved: true });
    expect(plan[5]).toMatchObject({ ch: 6, moved: false, warnings: [] }); // a switch never moved: left alone
    expect(plan[6]).toMatchObject({ ch: 7, moved: false }); // no signal
    expect(plan[7]).toMatchObject({ ch: 8, moved: false });
  });

  it("warns about sticks that didn't move, narrow travel, uncentered trims and the throttle failsafe", () => {
    let c = emptyCapture();
    c = capture(c, [1400, 1500, 980, 1500]);
    c = capture(c, [1600, 1505, 1900, 1500]);
    const plan = planCalibration(c, [1590, 1500, 1500, 1500], [1, 2, 3, 4], rcMap(get), 975);
    const all = plan.flatMap((r) => r.warnings);
    expect(all).toContain("Roll: only 200 µs of travel (transmitter end points or rates below 100 %?)");
    expect(all).toContain("Pitch (channel 2) didn't move");
    expect(all).toContain("Yaw (channel 4) didn't move");
    expect(all).toContain("Throttle trim 1500 isn't at the bottom (was the throttle down?)");
    expect(all.some((w) => w.startsWith("Throttle low 980 µs is not above the throttle failsafe 975"))).toBe(true);
    expect(all.some((w) => w.startsWith("Roll: trim 1590 is far from the center"))).toBe(true);
  });

  it("follows RCMAP, the mode switch bands and the failsafe settings", () => {
    expect(rcMap(getter({ RCMAP_ROLL: 2, RCMAP_PITCH: 1, RCMAP_THROTTLE: 3, RCMAP_YAW: 0 }))).toEqual({ roll: 2, pitch: 1, throttle: 3, yaw: 4 });
    expect([900, 1165, 1295, 1425, 1555, 1685, 1815, 0].map(modeSlot)).toEqual([1, 1, 2, 3, 4, 5, 6, null]);
    expect(modeParams((n) => n === "FLTMODE_CH")?.mode(3)).toBe("FLTMODE3");
    expect(modeParams((n) => n === "MODE_CH")?.mode(6)).toBe("MODE6");
    expect(modeParams(() => false)).toBeNull();
    expect(throttleFailsafe(getter({ FS_THR_ENABLE: 1, FS_THR_VALUE: 975 }))).toBe(975);
    expect(throttleFailsafe(getter({ FS_THR_ENABLE: 0, FS_THR_VALUE: 975 }))).toBeNull();
    expect(throttleFailsafe(getter({ THR_FAILSAFE: 1, THR_FS_VALUE: 950 }))).toBe(950);
    expect(stickPos(2000, 1000, 2000, false)).toBe(1);
    expect(stickPos(2000, 1000, 2000, true)).toBe(-1);
    expect(stickPos(1500, 1000, 2000, false)).toBe(0);
    expect(stickPos(0, 1000, 2000, false)).toBe(0);
  });

  it("remaps a stick channel by swapping two axes", () => {
    const map = { roll: 1, pitch: 2, throttle: 3, yaw: 4 };
    expect(remapWrites(map, 1, "pitch")).toEqual([
      ["RCMAP_PITCH", 1],
      ["RCMAP_ROLL", 2],
    ]);
    expect(remapWrites(map, 3, "yaw")).toEqual([
      ["RCMAP_YAW", 3],
      ["RCMAP_THROTTLE", 4],
    ]);
    expect(remapWrites(map, 2, "pitch")).toEqual([]);
    expect(remapWrites(map, 7, "roll")).toEqual([["RCMAP_ROLL", 7]]); // not a stick channel yet
  });

  it("says when the sticks still have ArduPilot's defaults", () => {
    expect(pageStatus("radio", get)).toEqual({ level: "warn", text: "Not calibrated (defaults)" });
    expect(pageStatus("radio", getter({ ...params, RC2_MIN: 1012 }))).toEqual({ level: "ok", text: "Calibrated" });
  });
});

describe("battery", () => {
  it("scales a factor by a measurement, unless the reading is too small", () => {
    expect(corrected(10.1, 12.0, 12.6, 1)).toBeCloseTo(10.605);
    expect(corrected(17, 10, 12, 0.5)).toBeCloseTo(20.4);
    expect(corrected(17, 0.2, 1, 0.5)).toBeNull();
    expect(corrected(17, 10, 0, 0.5)).toBeNull();
    expect(corrected(17, Number.NaN, 1200, 50)).toBeNull();
  });

  it("guesses the cell count from the voltage", () => {
    expect(guessCells(16.8)).toBe(4);
    expect(guessCells(12.6)).toBe(3);
    expect(guessCells(14.8)).toBe(4);
    expect(guessCells(25.2)).toBe(6);
    expect(guessCells(3.7)).toBe(1);
    expect(guessCells(0)).toBeNull();
  });

  it("finds every monitor and the amps-per-volt name of its firmware", () => {
    const p = { BATT_MONITOR: 4, BATT2_MONITOR: 0, BATTA_MONITOR: 3, BATT_AMP_PERVLT: 17 };
    expect(monitors(getter(p))).toEqual([
      { index: 0, prefix: "BATT", type: 4 },
      { index: 1, prefix: "BATT2", type: 0 },
      { index: 9, prefix: "BATTA", type: 3 },
    ]);
    expect(ampPerVoltName("BATT", (n) => n in p)).toBe("BATT_AMP_PERVLT");
    expect(ampPerVoltName("BATT", (n) => n === "BATT_AMP_PERVOLT")).toBe("BATT_AMP_PERVOLT");
    expect(pageStatus("battery", getter(p))).toEqual({ level: "ok", text: "Monitor on" });
    expect(pageStatus("battery", getter({ BATT_MONITOR: 0 }))).toEqual({ level: "off", text: "Monitor off" });
  });
});

describe("hardware ids", () => {
  // IST8310 on I2C bus 1 at 0x0E; ICM42688 on SPI bus 1; MS5611 on I2C bus 0 at 0x77; MS4525 on I2C bus 1 at 0x28.
  const ist8310 = 1 | (1 << 3) | (0x0e << 8) | (0x0a << 16);
  const icm42688 = 2 | (1 << 3) | (0x34 << 16);
  const ms5611 = 1 | (0x77 << 8) | (0x0b << 16);
  const ms4525 = 1 | (1 << 3) | (0x28 << 8) | (0x02 << 16);

  it("names each kind of sensor from its own table", () => {
    expect(describeDevice("accel", icm42688)).toBe("ICM42688 on SPI bus 1");
    expect(describeDevice("baro", ms5611)).toBe("MS5611 on I2C bus 0, address 0x77");
    expect(describeDevice("airspeed", ms4525)).toBe("MS4525 on I2C bus 1, address 0x28");
    expect(describeDevice("baro", 3 | (2 << 3) | (42 << 8) | (0x0d << 16))).toBe("DroneCAN node 42");
    expect(describeDevice("gyro", 4 | (0x2a << 16))).toBe("SITL (simulated)");
  });

  it("lists every sensor with its protocol, bus, address and compass priority", () => {
    const p = {
      COMPASS_DEV_ID: ist8310,
      COMPASS_DEV_ID2: 97539,
      COMPASS_DEV_ID3: 0,
      COMPASS_PRIO1_ID: 97539,
      COMPASS_PRIO2_ID: ist8310,
      COMPASS_PRIO3_ID: 1 | (0x0d << 8) | (0x0d << 16),
      INS_ACC_ID: icm42688,
      INS_ACC2_ID: 0,
      INS_GYR_ID: icm42688,
      BARO1_DEVID: ms5611,
      BARO2_DEVID: 0,
      ARSPD_DEVID: ms4525,
    };
    const rows = hardwareRows(getter(p));
    expect(rows.map((r) => [r.sensor, r.chip, r.protocol, r.bus, r.address, r.note])).toEqual([
      ["Compass 1", "IST8310", "I2C", 1, 0x0e, "Priority 2"],
      ["Compass 2", "sensor 1", "DroneCAN", 0, 125, "Priority 1"],
      ["Compass 3", "QMC5883L", "I2C", 0, 0x0d, "Priority 3: not found at the last boot"],
      ["Accelerometer 1", "ICM42688", "SPI", 1, null, ""],
      ["Gyro 1", "ICM42688", "SPI", 1, null, ""],
      ["Barometer 1", "MS5611", "I2C", 0, 0x77, ""],
      ["Airspeed 1", "MS4525", "I2C", 1, 0x28, ""],
    ]);
    expect(rows[2].param).toBe("COMPASS_PRIO3_ID");
    expect(hardwareText(rows).split("\n")[1]).toBe(`Compass 1\tCOMPASS_DEV_ID\t${ist8310}\t0x0A0E09\tI2C\t1\t0x0E\tIST8310\tPriority 2`);
    expect(hardwareRows(getter({}))).toEqual([]);
  });
});

describe("ESC calibration", () => {
  it("knows which output types are calibrated (Rover numbers them its own way)", () => {
    expect([0, 1, 2, 3, 4, 7, 8, 9].map((n) => pwmKind(n, "ArduCopter"))).toEqual(["pwm", "pwm", "pwm", "brushed", "digital", "digital", "fixed", "fixed"]);
    expect([2, 3, 4, 5, 8].map((n) => pwmKind(n, "ArduRover"))).toEqual(["pwm", "brushed", "brushed", "digital", "digital"]);
  });
  it("finds outputs sent over CAN or as DShot", () => {
    const get = getter({ CAN_D1_UC_ESC_BM: 4, SERVO_BLH_MASK: 1, SERVO_BLH_OTYPE: 5 });
    expect([1, 2, 3].map((n) => uncalibratedOutput(n, get))).toEqual(["dshot", null, "can"]);
  });
  it("places a stick or output at an end of its range", () => {
    expect([1100, 1130, 1500, 1870, 1900, 0, undefined].map((us) => pwmEnd(us, 1100, 1900))).toEqual(["low", "low", "mid", "high", "high", null, null]);
    expect(pwmEnd(1500, undefined, 1900)).toBeNull();
  });
  it("walks the by-hand throttle calibration in the documented order", () => {
    const live: ThrottleLive = { modeNum: 10, outputsActive: false, armed: false, stick: "low", outputs: ["low"] };
    let p = NO_PROGRESS;
    expect(throttleStep(live, p)).toBe("prep");
    p = { ...p, propsOff: true };
    expect(throttleStep(live, p)).toBe("manual");
    live.modeNum = MANUAL_MODE;
    expect(throttleStep(live, p)).toBe("safety");
    live.outputsActive = true;
    expect(throttleStep(live, p)).toBe("arm");
    live.armed = true;
    expect(throttleStep(live, p)).toBe("stickHigh");
    live.stick = "high";
    // The output doesn't follow yet (THR_MAX, the output's Max): not full throttle.
    expect(throttleStep(live, p)).toBe("stickHigh");
    live.outputs = ["high"];
    expect(throttleStep(live, p)).toBe("battery");
    p = { ...p, battery: true };
    expect(throttleStep(live, p)).toBe("stickLow");
    expect(advanceThrottle(live, p).progress).toBe(p); // nothing new yet
    live.stick = "low";
    live.outputs = ["low"];
    p = advanceThrottle(live, p).progress;
    expect(throttleStep(live, p)).toBe("check");
    live.armed = false;
    p = advanceThrottle(live, p).progress;
    expect(throttleStep(live, p)).toBe("done");
  });
  it("a vehicle with no safety switch skips that step", () => {
    const live: ThrottleLive = { modeNum: MANUAL_MODE, outputsActive: null, armed: false, stick: "low", outputs: [] };
    expect(throttleStep(live, { ...NO_PROGRESS, propsOff: true })).toBe("arm");
  });
  it("disarming before the stick reaches zero aborts", () => {
    const live: ThrottleLive = { modeNum: MANUAL_MODE, outputsActive: true, armed: false, stick: "high", outputs: ["high"] };
    const r = advanceThrottle(live, { ...NO_PROGRESS, propsOff: true, battery: true });
    expect(r.aborted).toBe(true);
    expect(r.progress.battery).toBe(false);
  });
  it("the page list warns only while a calibration is left on", () => {
    expect(pageStatus("esc", getter({ ESC_CALIBRATION: 0, Q_ESC_CAL: 0 }))).toBeNull();
    expect(pageStatus("esc", getter({ ESC_CALIBRATION: 9 }))).toBeNull();
    expect(pageStatus("esc", getter({ ESC_CALIBRATION: 3 }))).toEqual({ level: "warn", text: "Calibrates at next start" });
    expect(pageStatus("esc", getter({ Q_ESC_CAL: 1 }))).toEqual({ level: "warn", text: "Calibration left on" });
  });
});
