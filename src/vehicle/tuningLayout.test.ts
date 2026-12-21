// VEHICLE > Tuning, the logic: the sections come from the parameters present, whichever release
// named them, and the PID grids keep only the rows and terms the vehicle has.
import { describe, expect, it } from "vitest";
import { rollPitchPairs, tuningSections } from "./tuningLayout";

const pidNames = (prefix: string, terms = ["P", "I", "D", "FF", "IMAX", "FLTT", "FLTE", "FLTD", "SMAX", "PDMX"]) => terms.map((t) => prefix + t);
const ids = (names: string[]) => tuningSections(names).map((s) => s.id);
const section = (names: string[], id: string) => tuningSections(names).find((s) => s.id === id)!;
const fieldNames = (names: string[], id: string) => section(names, id).fields.map((f) => f.name);

// Parameter names as ArduPilot's dictionaries have them (Copter 4.5.7 / 4.7.1, Plane 4.4.0 / 4.7.1, Rover 4.7.1).
const copter47 = [
  ...["RLL", "PIT", "YAW"].flatMap((a) => pidNames(`ATC_RAT_${a}_`)),
  "ATC_ANG_RLL_P",
  "ATC_ANG_PIT_P",
  "ATC_ANG_YAW_P",
  "ATC_ACC_R_MAX",
  "ATC_ACC_P_MAX",
  "ATC_ACC_Y_MAX",
  "ATC_INPUT_TC",
  ...pidNames("PSC_NE_VEL_", ["P", "I", "D", "IMAX"]),
  "PSC_NE_POS_P",
  "PSC_D_POS_P",
  ...pidNames("PSC_D_ACC_", ["P", "I", "D", "IMAX"]),
  "WP_SPD",
  "WP_RADIUS_M",
  "LOIT_SPEED_MS",
  "MOT_THST_HOVER",
  "AUTOTUNE_AXES",
  "AUTOTUNE_AGGR",
  "INS_GYRO_FILTER",
];
const copter45 = [
  ...["RLL", "PIT", "YAW"].flatMap((a) => pidNames(`ATC_RAT_${a}_`, ["P", "I", "D"])),
  "PSC_POSXY_P",
  ...pidNames("PSC_VELXY_", ["P", "I", "D"]),
  "PSC_POSZ_P",
  ...pidNames("PSC_ACCZ_", ["P", "I"]),
  "WPNAV_SPEED",
  "WPNAV_RADIUS",
  "LOIT_SPEED",
];
const plane47 = [
  ...pidNames("RLL_RATE_"),
  ...pidNames("PTCH_RATE_"),
  "RLL2SRV_TCONST",
  "PTCH2SRV_TCONST",
  "ROLL_LIMIT_DEG",
  "NAVL1_PERIOD",
  "NAVL1_DAMPING",
  "WP_RADIUS",
  "TECS_TIME_CONST",
  "TECS_LAND_SINK",
  "TECS_LAND_ARSPD",
  "AIRSPEED_CRUISE",
];
const quadplane44 = ["Q_A_RAT_RLL_P", "Q_A_RAT_PIT_P", "Q_P_POSXY_P", "Q_WP_SPEED", "Q_WP_JERK", "Q_WP_TER_MARGIN", "Q_LOIT_SPEED"];

describe("tuning sections", () => {
  it("Copter: motors, rate, attitude, position, waypoints, loiter, autotune, filters, in ArduPilot's order", () => {
    expect(ids(copter47)).toEqual(["MOT_mot", "ATC_rate", "ATC_att", "PSC_pos", "WP_nav", "LOIT_loit", "autotune", "filters"]);
    const rate = section(copter47, "ATC_rate").grids[0];
    expect(rate.rows.map((r) => r.label)).toEqual(["Roll", "Pitch", "Yaw"]);
    expect(rate.columns.map((c) => c.label)).toEqual(["P", "I", "D", "FF", "IMAX", "FLTT", "FLTE", "FLTD", "SMAX", "PDMX"]);
    expect(rate.rows[0].cells[0]).toBe("ATC_RAT_RLL_P");
  });

  it("follows Copter 4.7's renames: the old names on 4.5, the new on 4.7, one row each", () => {
    const pos = (names: string[]) => section(names, "PSC_pos").grids[0].rows.map((r) => [r.label, r.cells[0]]);
    expect(pos(copter47)).toEqual([
      ["Horizontal position", "PSC_NE_POS_P"],
      ["Horizontal velocity", "PSC_NE_VEL_P"],
      ["Vertical position", "PSC_D_POS_P"],
      ["Vertical accel", "PSC_D_ACC_P"],
    ]);
    expect(pos(copter45)).toEqual([
      ["Horizontal position", "PSC_POSXY_P"],
      ["Horizontal velocity", "PSC_VELXY_P"],
      ["Vertical position", "PSC_POSZ_P"],
      ["Vertical accel", "PSC_ACCZ_P"],
    ]);
    expect(fieldNames(copter45, "WP_nav")).toEqual(["WPNAV_SPEED", "WPNAV_RADIUS"]);
    expect(fieldNames(copter47, "WP_nav")).toEqual(["WP_SPD", "WP_RADIUS_M"]);
    // A term no row has is no column: 4.5 here has no FF or filters.
    expect(section(copter45, "ATC_rate").grids[0].columns.map((c) => c.label)).toEqual(["P", "I", "D"]);
  });

  it("a partial .param file (offline) still shows what it has, without the usual marker parameter", () => {
    // No ATC_RAT_RLL_P / TECS_TIME_CONST / ATC_STR_RAT_P: any parameter only that kind has will do.
    expect(ids(pidNames("ATC_RAT_PIT_", ["P", "I"]))).toEqual(["ATC_rate"]);
    expect(section(pidNames("ATC_RAT_PIT_", ["P", "I"]), "ATC_rate").grids[0].rows.map((r) => r.label)).toEqual(["Pitch"]);
    expect(ids(["TECS_SPDWEIGHT", "TECS_PTCH_DAMP"])).toEqual(["tecs"]);
    expect(ids(["ATC_SPEED_P", "ATC_SPEED_I"])).toEqual(["rover-rate"]);
  });

  it("Plane: rate, attitude, L1 navigation, TECS and TECS landing; no multirotor sections", () => {
    expect(ids(plane47)).toEqual(["fw-rate", "fw-att", "fw-nav", "fw-speed", "tecs", "tecs-land"]);
    expect(fieldNames(plane47, "fw-nav")).toEqual(["NAVL1_PERIOD", "NAVL1_DAMPING", "WP_RADIUS"]);
    expect(fieldNames(plane47, "tecs-land")).toEqual(["TECS_LAND_ARSPD", "TECS_LAND_SINK"]); // every TECS_LAND_*
    expect(fieldNames(["PTCH2SRV_TCONST", "LIM_ROLL_CD"], "fw-att")).toEqual(["PTCH2SRV_TCONST", "LIM_ROLL_CD"]);
  });

  it("QuadPlane adds the VTOL sections; a name listed under its old and new names shows once", () => {
    const names = [...plane47, ...quadplane44];
    expect(ids(names)).toEqual(expect.arrayContaining(["fw-rate", "tecs", "Q_A_rate", "Q_P_pos", "Q_WP_nav", "Q_LOIT_loit"]));
    expect(fieldNames(names, "Q_WP_nav")).toEqual(["Q_WP_SPEED", "Q_WP_JERK", "Q_WP_TER_MARGIN"]);
  });

  it("Rover: speed and steering rate PIDs, limits, navigation", () => {
    const rover = [
      ...pidNames("ATC_STR_RAT_", ["FF", "P", "I", "D"]),
      ...pidNames("ATC_SPEED_", ["P", "I", "D"]),
      "ATC_STR_RAT_MAX",
      "ACRO_TURN_RATE",
      "PSC_VEL_P",
      "WP_SPEED",
    ];
    expect(ids(rover)).toEqual(["rover-rate", "rover-limits", "rover-nav"]);
    const g = section(rover, "rover-rate").grids[0];
    expect(g.rows.map((r) => r.label)).toEqual(["Speed (throttle)", "Steering rate"]);
    expect(g.columns.map((c) => c.label)).toEqual(["P", "I", "D", "FF"]);
    expect(g.rows[0].cells).toEqual(["ATC_SPEED_P", "ATC_SPEED_I", "ATC_SPEED_D", null]);
  });

  it("nothing to tune: no sections", () => {
    expect(tuningSections(["SYSID_THISMAV", "SERIAL0_BAUD"])).toEqual([]);
  });

  it("roll and pitch together pairs each roll term with the same pitch term, never yaw or fixed wing", () => {
    const pairs = rollPitchPairs(tuningSections(copter47));
    expect(pairs.get("ATC_RAT_RLL_P")).toBe("ATC_RAT_PIT_P");
    expect(pairs.get("ATC_RAT_PIT_FLTD")).toBe("ATC_RAT_RLL_FLTD");
    expect(pairs.get("ATC_ANG_RLL_P")).toBe("ATC_ANG_PIT_P");
    expect(pairs.get("ATC_ACC_P_MAX")).toBe("ATC_ACC_R_MAX");
    expect(pairs.has("ATC_RAT_YAW_P")).toBe(false);
    expect(rollPitchPairs(tuningSections(plane47)).size).toBe(0);
  });
});
