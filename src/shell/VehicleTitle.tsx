// The window title: MCS's version and commit, then the shown vehicle's firmware and board, as
// Mission Planner puts them in its title: "MCS - Mission Control System V0.3.0 (669ebe4) -
// ArduPlane V4.5.7 (0358a9c2) on CubeOrange 0035003B 34395106 35333839". The vehicle's version
// comes from AUTOPILOT_VERSION (else the banner), the board line from ArduPilot's banner, which the
// hub asks for on connect. The main window follows `document.title` (lib.rs, create_main_window).
import { useEffect } from "react";
import { t } from "@lingui/core/macro";
import { versionLabel } from "../vehicle/paramStore";
import { useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import type { Firmware, VehicleState } from "../core/types";

/** "V0.3.0 (669ebe4)"; a "+" after the commit: built with changes not committed yet. */
export function buildLabel(version: string, commit: string, dirty: boolean): string {
  return `V${version}${commit && ` (${commit.slice(0, 7)}${dirty ? "+" : ""})`}`;
}

const APP_TITLE = `MCS - Mission Control System ${buildLabel(__MCS_VERSION__, __MCS_COMMIT__, __MCS_DIRTY__)}`;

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
  const board = v.board;
  const shown = firmware || t`Firmware`;
  return board ? t`${shown} on ${board}` : firmware;
}

/** "ArduPlane 4.7.1 · ID 1": the connected vehicle in a few words. */
export function vehicleShort(v: VehicleState | null): string {
  if (!v?.connected) return t`No vehicle connected`;
  const name = [FIRMWARE_NAME[v.firmware] || t`Vehicle`, versionLabel(v.firmwareVersion)].filter(Boolean).join(" ");
  const sysid = v.sysid;
  return t`${name} · ID ${sysid}`;
}

/** The window title for the shown vehicle (just the app and its version without one). */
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
