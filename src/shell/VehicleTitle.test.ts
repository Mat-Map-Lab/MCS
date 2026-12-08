import { describe, expect, it } from "vitest";
import type { VehicleState } from "../core/types";
import { vehicle } from "../test/harness";
import { vehicleIdent, windowTitle } from "./VehicleTitle";

const v = (o: Partial<VehicleState>) => vehicle(o);

describe("vehicleIdent", () => {
  it("reads like Mission Planner's title: firmware, version, git, board", () => {
    const version = { major: 4, minor: 5, patch: 7, release: "official" as const, git: "0358a9c2" };
    expect(vehicleIdent(v({ firmwareVersion: version, board: "CubeOrange 0035003B 34395106 35333839" }))).toBe(
      "ArduPlane V4.5.7 (0358a9c2) on CubeOrange 0035003B 34395106 35333839",
    );
    expect(vehicleIdent(v({ firmwareVersion: { ...version, git: null } }))).toBe("ArduPlane V4.5.7");
    expect(vehicleIdent(v({ firmware: "Px4", firmwareVersion: { ...version, major: 1, minor: 14, patch: 0, git: null } }))).toBe("PX4 v1.14.0");
  });

  it("shows what is known before the version arrives, nothing without a vehicle", () => {
    expect(vehicleIdent(v({}))).toBe("ArduPlane");
    expect(vehicleIdent(v({ firmware: "Unknown" }))).toBeNull();
    expect(vehicleIdent(null)).toBeNull();
  });
});

describe("windowTitle", () => {
  it("puts the vehicle after the app's name", () => {
    expect(windowTitle(null)).toBe("MCS - Mission Control System");
    expect(windowTitle(vehicle({ firmwareVersion: { major: 4, minor: 5, patch: 7, release: "official", git: "0358a9c2" }, board: "CubeOrange 0035003B 34395106 35333839" }))).toBe(
      "MCS - Mission Control System - ArduPlane V4.5.7 (0358a9c2) on CubeOrange 0035003B 34395106 35333839",
    );
  });
});
