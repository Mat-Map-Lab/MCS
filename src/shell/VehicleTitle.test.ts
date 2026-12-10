import { describe, expect, it } from "vitest";
import type { VehicleState } from "../core/types";
import { vehicle } from "../test/harness";
import { buildLabel, vehicleIdent, windowTitle } from "./VehicleTitle";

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

describe("buildLabel", () => {
  it("is the version and the commit, marked when built with local changes", () => {
    expect(buildLabel("0.3.0", "669ebe4d1c0ffee", false)).toBe("V0.3.0 (669ebe4)");
    expect(buildLabel("0.3.1-nightly.20261209", "669ebe4d1c0ffee", true)).toBe("V0.3.1-nightly.20261209 (669ebe4+)");
    expect(buildLabel("0.3.0", "", false)).toBe("V0.3.0"); // built without git
  });
});

describe("windowTitle", () => {
  it("puts the app's version, then the vehicle, after the app's name", () => {
    const app = `MCS - Mission Control System ${buildLabel(__MCS_VERSION__, __MCS_COMMIT__, __MCS_DIRTY__)}`;
    expect(windowTitle(null)).toBe(app);
    expect(windowTitle(vehicle({ firmwareVersion: { major: 4, minor: 5, patch: 7, release: "official", git: "0358a9c2" }, board: "CubeOrange 0035003B 34395106 35333839" }))).toBe(
      `${app} - ArduPlane V4.5.7 (0358a9c2) on CubeOrange 0035003B 34395106 35333839`,
    );
  });
});
