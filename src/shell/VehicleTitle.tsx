// The shown vehicle's firmware and board in the window title, after the app's name, as Mission
// Planner puts them in its title: "MCS - Mission Control System - ArduPlane V4.5.7 (0358a9c2) on
// CubeOrange 0035003B 34395106 35333839". The version comes from AUTOPILOT_VERSION (else the
// banner), the board line from ArduPilot's banner, which the hub asks for on connect. The main
// window follows `document.title` (lib.rs, create_main_window).
import { useEffect } from "react";
import { versionLabel } from "../vehicle/paramStore";
import { useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import type { Firmware, VehicleState } from "../core/types";

export const APP_TITLE = "MCS - Mission Control System";

const FIRMWARE_NAME: Record<Firmware, string> = {
  ArduPlane: "ArduPlane",
  ArduCopter: "ArduCopter",
  ArduRover: "ArduRover",
  ArduSub: "ArduSub",
  Px4: "PX4",
  Unknown: "",
};

/** "ArduPlane V4.5.7 (0358a9c2) on CubeOrange 0035003B 34395106 35333839"; null when nothing is known. */
export function vehicleIdent(v: VehicleState | null): string | null {
  if (!v) return null;
  const name = FIRMWARE_NAME[v.firmware];
  const version = versionLabel(v.firmwareVersion);
  const git = v.firmwareVersion?.git;
  const firmware = [name, version && `${v.firmware === "Px4" ? "v" : "V"}${version}`, git && `(${git})`].filter(Boolean).join(" ");
  if (!firmware && !v.board) return null;
  return v.board ? `${firmware || "Firmware"} on ${v.board}` : firmware;
}

/** The window title for the shown vehicle (just the app's name without one). */
export function windowTitle(v: VehicleState | null): string {
  const ident = vehicleIdent(v);
  return ident ? `${APP_TITLE} - ${ident}` : APP_TITLE;
}

/** Keeps the main window's title on the shown vehicle. Renders nothing. */
export function VehicleTitle() {
  const title = windowTitle(useThrottledStore(vehicleStore, 1000));
  useEffect(() => {
    document.title = title;
  }, [title]);
  return null;
}
