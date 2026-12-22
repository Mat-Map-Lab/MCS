// The PID loops a vehicle can stream for VEHICLE > Tuning's live graph and DATA > Data Graph: each
// GCS_PID_MASK bit, the PID_TUNING axis it arrives as, and the tuning section whose gains it shows.
//
// Bits: ArduPilot's parameter dictionaries (GCS_PID_MASK, Plane 4.1.7-4.7.1, Copter 4.4.4-4.7.1,
// Rover 4.1.5 / 4.7.1, Sub). Axis per bit and when it is sent: each vehicle's send_pid_tuning()
// (ArduCopter/GCS_MAVLink_Copter.cpp, ArduPlane/GCS_MAVLink_Plane.cpp, Rover/GCS_MAVLink_Rover.cpp,
// ArduSub/GCS_MAVLink_Sub.cpp): Rover sends its throttle (speed) loop as axis 4 (ACCZ); Plane
// sends nothing in MANUAL, its quadplane rate PIDs as axes 1-3 in VTOL modes, AccZ only in VTOL
// modes and Landing only while landing. Axis numbers: MAVLink's PID_TUNING_AXIS.
//
// Units of desired / achieved, only where established (else shown as sent, no unit), measured on
// 4.7.3 SITL against the vehicle's own body rates (ATTITUDE) and speed: Copter rate loops rad/s
// (achieved / body rate = π/180), Plane fixed-wing rate loops deg/s (ratio 1), Rover steering deg/s
// (ratio 1) and speed / velocity m/s (desired = WP_SPEED); Rover pitch is sent through degrees()
// (Rover/GCS_MAVLink_Rover.cpp). Not given one: Sub (its desired is scaled by 0.01, its achieved
// is the gyro in deg/s), AccZ, wheels, heel, Plane steering and landing, and a QuadPlane's rate
// loops (deg/s in fixed-wing modes; the quadplane's own PIDs in VTOL modes).
import { i18n } from "@lingui/core";
import { t } from "@lingui/core/macro";
import type { Firmware, ParamMeta } from "../core/types";

export const PID_MASK = "GCS_PID_MASK";

type Get = (name: string) => number | undefined;
const DEG_S = { label: "°/s", scale: 1 };
const RAD_S = { label: "°/s", scale: 180 / Math.PI };
const M_S = { label: "m/s", scale: 1 };
const on = (name: string) => (get: Get) => (get(name) ?? 0) >= 1;

export interface PidLoop {
  /** Unique per firmware ("roll"). */
  id: string;
  label: string;
  /** Its GCS_PID_MASK bit (0-based). */
  bit: number;
  /** The PID_TUNING axis it arrives as: its values are the sources pid<axis>desired …. */
  axis: number;
  /** The tuning section (tuningLayout.ts) whose gains it shows; the VTOL one on a QuadPlane in VTOL modes. */
  section?: string;
  vtolSection?: string;
  /** When the vehicle sends it (shown while nothing arrives). */
  when?: string;
  /** Desired / achieved: shown × `scale` in `label` (the P / I / D / FF terms are outputs, never converted). */
  unit?: { label: string; scale: number };
  /** Only offered on a vehicle that has the loop: the parameters it needs (they exist on every
   *  Rover, so their values tell: SAIL_ENABLE, WRC_ENABLE on, FRAME_CLASS 3 = BalanceBot). */
  needs?: (get: Get) => boolean;
}

/** Made when first listed in each language (`t` runs then), and kept: the same loop objects
 *  every call while the language stays. */
function perLocale<T>(make: () => T): () => T {
  let locale: string | null = null;
  let made: T;
  return () => {
    if (locale !== i18n.locale) {
      made = make();
      locale = i18n.locale;
    }
    return made;
  };
}

const sub = perLocale((): PidLoop[] => [
  { id: "roll", label: t`Roll rate`, bit: 0, axis: 1, section: "ATC_rate" },
  { id: "pitch", label: t`Pitch rate`, bit: 1, axis: 2, section: "ATC_rate" },
  { id: "yaw", label: t`Yaw rate`, bit: 2, axis: 3, section: "ATC_rate" },
  { id: "accz", label: t`Vertical acceleration`, bit: 3, axis: 4, section: "PSC_pos" },
]);
const copter = perLocale((): PidLoop[] => sub().map((l) => (l.id === "accz" ? l : { ...l, unit: RAD_S })));

const plane = perLocale((): PidLoop[] => {
  const notManual = t`Sent in every mode but MANUAL.`;
  return [
    { id: "roll", label: t`Roll rate`, bit: 0, axis: 1, section: "fw-rate", vtolSection: "Q_A_rate", when: notManual, unit: DEG_S },
    { id: "pitch", label: t`Pitch rate`, bit: 1, axis: 2, section: "fw-rate", vtolSection: "Q_A_rate", when: notManual, unit: DEG_S },
    // new-roll-and-pitch-tuning.html: the yaw rate controller (YAW_RATE_ENABLE) is ACRO's.
    {
      id: "yaw",
      label: t`Yaw rate`,
      bit: 2,
      axis: 3,
      section: "fw-rate",
      vtolSection: "Q_A_rate",
      when: t`The yaw rate controller runs only with YAW_RATE_ENABLE on, in ACRO.`,
      unit: DEG_S,
    },
    { id: "steer", label: t`Ground steering`, bit: 3, axis: 5, section: "fw-steer", when: notManual },
    {
      id: "landing",
      label: t({ message: "Landing", context: "PID loop: Plane landing" }),
      bit: 4,
      axis: 6,
      section: "tecs-land",
      when: t`Sent only during the landing stage of an automatic landing.`,
    },
    {
      id: "accz",
      label: t`VTOL vertical acceleration`,
      bit: 5,
      axis: 4,
      section: "Q_P_pos",
      when: t`Sent only in VTOL modes.`,
      needs: (get) => get("Q_A_RAT_RLL_P") !== undefined,
    },
  ];
});

const rover = perLocale((): PidLoop[] => [
  { id: "steer", label: t`Steering rate`, bit: 0, axis: 5, section: "rover-rate", unit: DEG_S },
  { id: "speed", label: t`Throttle (speed)`, bit: 1, axis: 4, section: "rover-rate", unit: M_S },
  {
    id: "pitch",
    label: t`Pitch (balance bot)`,
    bit: 2,
    axis: 2,
    section: "rover-rate",
    unit: { label: "°", scale: 1 },
    needs: (get) => get("FRAME_CLASS") === 3,
  },
  { id: "wheelL", label: t`Left wheel rate`, bit: 3, axis: 7, needs: on("WRC_ENABLE") },
  { id: "wheelR", label: t`Right wheel rate`, bit: 4, axis: 8, needs: on("WRC_ENABLE") },
  { id: "heel", label: t`Sail heel`, bit: 5, axis: 9, section: "sail", needs: on("SAIL_ENABLE") },
  {
    id: "velN",
    label: t`Velocity north`,
    bit: 6,
    axis: 10,
    section: "rover-nav",
    when: t`Its controller runs in the autonomous modes (Auto, Guided, RTL, SmartRTL).`,
    unit: M_S,
  },
  {
    id: "velE",
    label: t`Velocity east`,
    bit: 7,
    axis: 11,
    section: "rover-nav",
    when: t`Its controller runs in the autonomous modes (Auto, Guided, RTL, SmartRTL).`,
    unit: M_S,
  },
]);

/**
 * The loops this vehicle can stream: its firmware's, limited to the bits its GCS_PID_MASK docs
 * list (a release without Plane's AccZ or Rover's velocity loops) and the loops its parameters
 * have (a balance bot's pitch, a sailboat's heel). None without GCS_PID_MASK. `get`: a parameter's value.
 */
export function pidLoops(firmware: Firmware | null, get: Get, meta?: ParamMeta): PidLoop[] {
  if (get(PID_MASK) === undefined) return [];
  const quadplane = get("Q_A_RAT_RLL_P") !== undefined;
  const all =
    firmware === "ArduPlane"
      ? // A QuadPlane's rate loops are its fixed-wing or its quadplane PIDs, by mode: no one unit.
        plane().map((l) => {
          if (!(quadplane && l.vtolSection)) return l;
          const when = l.when ?? "";
          return { ...l, unit: undefined, when: t`${when} In VTOL modes these are the quadplane's rate PIDs (Q_A_RAT_*), shown as sent.` };
        })
      : firmware === "ArduRover"
        ? rover()
        : firmware === "ArduCopter"
          ? copter()
          : firmware === "ArduSub"
            ? sub()
            : [];
  const documented = meta?.bitmask.length ? new Set(meta.bitmask.map(([bit]) => bit)) : null;
  return all.filter((l) => (!documented || documented.has(l.bit)) && (!l.needs || l.needs(get)));
}

/** Its values, as source ids (sources.rs "PID tuning"). */
export const pidIds = (l: PidLoop) => ({
  response: [`pid${l.axis}desired`, `pid${l.axis}achieved`],
  terms: [`pid${l.axis}P`, `pid${l.axis}I`, `pid${l.axis}D`, `pid${l.axis}FF`],
});

/** The loop a PID_TUNING source belongs to ("pid5desired" → the loop sent as axis 5). */
export function loopOfSource(loops: readonly PidLoop[], id: string): PidLoop | undefined {
  const m = /^pid(\d+)/.exec(id);
  return m ? loops.find((l) => l.axis === Number(m[1])) : undefined;
}
