// SETTINGS > RTK / GPS Inject: corrections for the vehicle's GPS from a base GPS, an NTRIP caster,
// TCP or UDP (mcs_rtk; the Hub sends them as GPS_RTCM_DATA). What the user typed for each kind of
// source is kept here, so switching kinds loses nothing; the connection itself is for this
// session only (opening a COM port or a caster at start isn't MCS's to do unasked).
import { t } from "@lingui/core/macro";
import type { BasePosition, Caster, RtkConnect, RtkSource, SurveyInSettings } from "./types";

export const RTK_KEY = "rtk.settings.v1";
/** Base positions saved after a survey-in (Mission Planner's saved list with USE). */
export const RTK_POSITIONS_KEY = "rtk.positions.v1";

export type RtkKind = RtkSource["kind"];

export interface RtkSettings {
  kind: RtkKind;
  serial: { port: string; baud: number };
  ntrip: { caster: Caster; mountpoint: string; sendPosition: boolean };
  tcp: { host: string; port: number };
  udp: { port: number; localOnly: boolean };
  /** A u-blox base: set it up and start a survey-in when it opens. */
  ubloxSetup: boolean;
  surveyIn: SurveyInSettings;
  /** Send what arrives to the vehicle. */
  inject: boolean;
}

/** NTRIP's usual port (ardupilot.org, RTK GPS Correction: "usually 2101"). */
export const NTRIP_PORT = 2101;

export const RTK_DEFAULT: RtkSettings = {
  kind: "serial",
  serial: { port: "", baud: 115200 },
  ntrip: { caster: { host: "", port: NTRIP_PORT, username: "", password: "" }, mountpoint: "", sendPosition: false },
  tcp: { host: "", port: 2101 },
  udp: { port: 2102, localOnly: false },
  ubloxSetup: true,
  surveyIn: { accuracyM: 2, durationS: 60 },
  inject: true,
};

export const KIND_LABEL: Record<RtkKind, string> = {
  get serial() {
    return t`Base GPS (serial)`;
  },
  get ntrip() {
    return t`NTRIP caster`;
  },
  tcp: "TCP",
  udp: "UDP",
};

export const RTK_BAUD_RATES = [9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600];

/** Saved settings with every field present (an older or partial save gets the defaults). */
export function withDefaults(s: Partial<RtkSettings> | null | undefined): RtkSettings {
  const d = RTK_DEFAULT;
  return {
    kind: s?.kind && s.kind in KIND_LABEL ? s.kind : d.kind,
    serial: { ...d.serial, ...s?.serial },
    ntrip: { ...d.ntrip, ...s?.ntrip, caster: { ...d.ntrip.caster, ...s?.ntrip?.caster } },
    tcp: { ...d.tcp, ...s?.tcp },
    udp: { ...d.udp, ...s?.udp },
    ubloxSetup: s?.ubloxSetup ?? d.ubloxSetup,
    surveyIn: { ...d.surveyIn, ...s?.surveyIn },
    inject: s?.inject ?? d.inject,
  };
}

/** What Rust connects to for these settings. */
export function toConnect(s: RtkSettings): RtkConnect {
  const source: RtkSource =
    s.kind === "serial"
      ? { kind: "serial", ...s.serial }
      : s.kind === "ntrip"
        ? { kind: "ntrip", ...s.ntrip, caster: { ...s.ntrip.caster, host: s.ntrip.caster.host.trim() }, mountpoint: s.ntrip.mountpoint.trim() }
        : s.kind === "tcp"
          ? { kind: "tcp", host: s.tcp.host.trim(), port: s.tcp.port }
          : { kind: "udp", ...s.udp };
  return { source, ubloxSetup: s.kind === "serial" && s.ubloxSetup, surveyIn: s.surveyIn };
}

/** A caster address as Mission Planner and others write it, `http://user:pass@host:port/mount`
 *  (ardupilot.org's form; ntrip:// and no scheme too): its parts, or null if it isn't one. */
export function parseNtripUrl(text: string): { caster: Caster; mountpoint: string } | null {
  // https:// isn't taken: MCS talks to casters without TLS, and the password would go in the clear.
  const m = /^\s*(?:(?:http|ntrip):\/\/)?(?:([^:@/\s]*)(?::([^@/\s]*))?@)?(\[[^\]\s]+\]|[^:/@\s]+)(?::(\d{1,5}))?(?:\/([^/\s?#]*))?\s*$/i.exec(text);
  if (!m) return null;
  const port = m[4] ? Number(m[4]) : NTRIP_PORT;
  if (!port || port > 65535) return null;
  const decode = (v: string | undefined) => {
    try {
      return decodeURIComponent(v ?? "");
    } catch {
      return v ?? "";
    }
  };
  return {
    caster: { host: m[3].replace(/^\[|\]$/g, ""), port, username: decode(m[1]), password: decode(m[2]) },
    mountpoint: m[5] ?? "",
  };
}

/** A saved base position. */
export interface SavedBase extends BasePosition {
  id: string;
  name: string;
}
