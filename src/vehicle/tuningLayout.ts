// VEHICLE > Tuning, the logic: which tuning parameters this vehicle has and how they are laid out.
// The page is built from the parameters present, not the vehicle type: each release renames some
// (Copter 4.7: PSC_POSXY_P → PSC_NE_POS_P, WPNAV_SPEED → WP_SPD; Plane 4.5: LIM_ROLL_CD →
// ROLL_LIMIT_DEG; Plane 4.1: RLL2SRV_P → RLL_RATE_P, the archived roll-pitch-controller-tuning.html),
// so every setting lists its old and new names and the one the vehicle has is shown. Names checked
// against ArduPilot's published parameter dictionaries (Plane 4.1.7-4.7.1, Copter 4.4.4-4.7.1,
// Rover 4.1.5 and 4.7.1, Sub latest).
//
// Section order and notes follow ArduPilot's tuning guides, linked from each section:
//   Plane: plane/docs/new-roll-and-pitch-tuning.html, navigation-tuning.html,
//          tecs-total-energy-control-system-for-speed-height-tuning-guide.html,
//          quadplane-vtol-tuning-process.html
//   Copter: copter/docs/tuning-process-instructions.html, setting-up-for-tuning.html,
//           ac_rollpitchtuning.html ("roll and pitch at the same time … provided the aircraft is
//           symmetrical": the lock offered on the multirotor grids)
//   Rover: rover/docs/rover-tuning-process.html, rover-tuning-throttle-and-speed.html,
//          rover-tuning-steering-rate.html, rover-tuning-navigation.html
import { t } from "@lingui/core/macro";

export type Has = (name: string) => boolean;

/** One parameter shown as a labeled field. `label` omitted: the dictionary's name for it. */
export interface Field {
  name: string;
  label?: string;
  /** A bitmask: shown as check boxes. */
  bits?: boolean;
}

/** A grid of parameters: one row per axis or loop, one column per term. Each cell lists the
 *  names it may have (newest first); the first the vehicle has is shown. */
export interface Grid {
  title?: string;
  columns: { label: string; title: string }[];
  rows: { label: string; cells: string[][] }[];
  /** Rows that are roll and pitch (indexes), for "roll and pitch together". */
  rollPitch?: [number, number];
}

/** A grid as this vehicle has it: only its columns and rows with a parameter; a cell is the
 *  name shown, or null when that row lacks the term. */
export interface ShownGrid {
  title?: string;
  columns: { label: string; title: string }[];
  rows: { label: string; cells: (string | null)[] }[];
  rollPitch?: [number, number];
}

export interface Section {
  id: string;
  title: string;
  blurb: string;
  /** ArduPilot's guide for it. */
  doc: string;
  grids: ShownGrid[];
  fields: Field[];
}

interface SectionDef {
  id: string;
  title: string;
  blurb: string;
  doc: string;
  grids?: Grid[];
  fields?: Field[];
  /** Every parameter starting with one of these, besides the fields listed. */
  prefixes?: string[];
}

const DOCS = "https://ardupilot.org";

/** PID terms, in the order shown (titles are getters: `t` runs when shown). `more`: hidden until "More PID terms" is ticked. */
export const PID_TERMS: { suffix: string; label: string; title: string; more?: boolean }[] = [
  {
    suffix: "P",
    label: "P",
    get title() {
      return t`Proportional gain`;
    },
  },
  {
    suffix: "I",
    label: "I",
    get title() {
      return t`Integral gain`;
    },
  },
  {
    suffix: "D",
    label: "D",
    get title() {
      return t`Derivative gain`;
    },
  },
  {
    suffix: "FF",
    label: "FF",
    get title() {
      return t`Feed-forward gain`;
    },
  },
  {
    suffix: "IMAX",
    label: "IMAX",
    get title() {
      return t`Integrator limit`;
    },
  },
  {
    suffix: "FLTT",
    label: "FLTT",
    get title() {
      return t`Target filter (Hz)`;
    },
  },
  {
    suffix: "FLTE",
    label: "FLTE",
    get title() {
      return t`Error filter (Hz)`;
    },
  },
  {
    suffix: "FLTD",
    label: "FLTD",
    get title() {
      return t`D-term filter (Hz)`;
    },
  },
  {
    suffix: "FILT",
    label: "FILT",
    get title() {
      return t`Filter (Hz)`;
    },
  },
  {
    suffix: "SMAX",
    label: "SMAX",
    get title() {
      return t`Slew rate limit`;
    },
  },
  {
    suffix: "D_FF",
    label: "D_FF",
    get title() {
      return t`Derivative feed-forward gain`;
    },
    more: true,
  },
  {
    suffix: "PDMX",
    label: "PDMX",
    get title() {
      return t`PD sum maximum`;
    },
    more: true,
  },
  {
    suffix: "NTF",
    label: "NTF",
    get title() {
      return t`Target notch filter index`;
    },
    more: true,
  },
  {
    suffix: "NEF",
    label: "NEF",
    get title() {
      return t`Error notch filter index`;
    },
    more: true,
  },
  {
    suffix: "ILMI",
    label: "ILMI",
    get title() {
      return t`I-term leak minimum`;
    },
    more: true,
  },
];
export const MORE_TERMS = new Set(PID_TERMS.filter((term) => term.more).map((term) => term.label));

/** A PID grid: each row is a controller (its name prefixes, newest first). */
function pid(title: string | undefined, rows: [label: string, prefixes: string[]][], rollPitch?: [number, number]): Grid {
  return {
    title,
    columns: PID_TERMS.map(({ label, title }) => ({ label, title })),
    rows: rows.map(([label, prefixes]) => ({ label, cells: PID_TERMS.map((term) => prefixes.map((p) => p + term.suffix)) })),
    rollPitch,
  };
}

/** A field per name (old and new names of one setting side by side: only one is present). */
const f = (label: string, ...names: string[]): Field[] => names.map((name) => ({ name, label }));
const bits = (label: string, ...names: string[]): Field[] => names.map((name) => ({ name, label, bits: true }));

/** The attitude controller of a multirotor: Copter / Sub `ATC_`, QuadPlane VTOL `Q_A_`. */
function attitude(a: string, vtol: string, doc: string, extra: Field[] = []): SectionDef[] {
  return [
    {
      id: `${a}rate`,
      title: vtol ? t`VTOL Rate controllers (roll, pitch, yaw)` : t`Rate controllers (roll, pitch, yaw)`,
      blurb: t`The inner loops. ArduPilot's order: set up the motors and filters, get a stable hover, set the notch filters, tune roll and pitch by hand (raise D until it oscillates and back off, then P, with I equal to P), then AUTOTUNE, then input shaping. Change values on the ground.`,
      doc,
      grids: [
        pid(
          undefined,
          [
            [t({ message: "Roll", context: "tuning grid row: roll axis" }), [`${a}RAT_RLL_`]],
            [t({ message: "Pitch", context: "tuning grid row: pitch axis" }), [`${a}RAT_PIT_`]],
            [t({ message: "Yaw", context: "tuning grid row: yaw axis" }), [`${a}RAT_YAW_`]],
          ],
          [0, 1],
        ),
      ],
    },
    {
      id: `${a}att`,
      title: vtol ? t`VTOL Attitude and input shaping` : t`Attitude and input shaping`,
      blurb: t`Angle to rate gains, the acceleration and rate limits AUTOTUNE sets, and how stick inputs are smoothed (the feel).`,
      doc,
      grids: [
        {
          columns: [
            { label: t`Angle P`, title: t`Angle error to rate gain` },
            { label: t`Max accel`, title: t`Acceleration limit` },
            { label: t`Max rate`, title: t`Rate limit` },
          ],
          rows: [
            {
              label: t({ message: "Roll", context: "tuning grid row: roll axis" }),
              cells: [[`${a}ANG_RLL_P`], [`${a}ACC_R_MAX`, `${a}ACCEL_R_MAX`], [`${a}RATE_R_MAX`]],
            },
            {
              label: t({ message: "Pitch", context: "tuning grid row: pitch axis" }),
              cells: [[`${a}ANG_PIT_P`], [`${a}ACC_P_MAX`, `${a}ACCEL_P_MAX`], [`${a}RATE_P_MAX`]],
            },
            {
              label: t({ message: "Yaw", context: "tuning grid row: yaw axis" }),
              cells: [[`${a}ANG_YAW_P`], [`${a}ACC_Y_MAX`, `${a}ACCEL_Y_MAX`], [`${a}RATE_Y_MAX`]],
            },
          ],
          rollPitch: [0, 1],
        },
      ],
      fields: [
        ...f(t`Input time constant`, `${a}INPUT_TC`),
        ...f(t`Angle limit time const`, `${a}ANG_LIM_TC`),
        ...f(t`Rate feed-forward`, `${a}RATE_FF_ENAB`),
        ...f(t`Lean angle max`, `${a}ANGLE_MAX`),
        ...extra,
        ...f(t`Angle boost`, `${a}ANGLE_BOOST`),
        ...f(t`Yaw target slew rate`, `${a}RATE_WPY_MAX`),
        ...f(t`Yaw slew rate`, `${a}SLEW_YAW`),
        ...f(t`Throttle mix min`, `${a}THR_MIX_MIN`),
        ...f(t`Throttle mix max`, `${a}THR_MIX_MAX`),
        ...f(t`Throttle mix manual`, `${a}THR_MIX_MAN`),
        ...f(t`Throttle gain boost`, `${a}THR_G_BOOST`),
        ...f(t`Landed roll gain ×`, `${a}LAND_R_MULT`),
        ...f(t`Landed pitch gain ×`, `${a}LAND_P_MULT`),
        ...f(t`Landed yaw gain ×`, `${a}LAND_Y_MULT`),
        ...f(t`Hover roll trim`, `${a}HOVR_ROL_TRM`),
        ...f(t`Piro compensation`, `${a}PIRO_COMP`),
      ],
    },
  ];
}

/** Position control, waypoints and loiter of a multirotor: Copter / Sub, QuadPlane VTOL. */
function position(p: string, wp: string, wpOld: string, loit: string, vtol: string, doc: string): SectionDef[] {
  return [
    {
      id: `${p}pos`,
      title: vtol ? t`VTOL Position controller` : t`Position controller`,
      blurb: t`Position error to velocity, velocity to acceleration, and (vertical) acceleration to throttle. Usually needs little tuning once roll and pitch are tuned. Keep the vertical acceleration P : I at 1 : 2.`,
      doc,
      grids: [
        pid(undefined, [
          [t`Horizontal position`, [`${p}NE_POS_`, `${p}POSXY_`]],
          [t`Horizontal velocity`, [`${p}NE_VEL_`, `${p}VELXY_`]],
          [t`Vertical position`, [`${p}D_POS_`, `${p}POSZ_`]],
          [t`Vertical velocity`, [`${p}D_VEL_`, `${p}VELZ_`]],
          [t`Vertical accel`, [`${p}D_ACC_`, `${p}ACCZ_`]],
        ]),
      ],
      fields: [
        ...f(t`Horizontal jerk`, `${p}NE_JERK`, `${p}JERK_XY`),
        ...f(t`Vertical jerk`, `${p}D_JERK`, `${p}JERK_Z`),
        ...f(t`Lean angle max`, `${p}ANGLE_MAX`),
        ...f(t`Accel filter`, `${p}ACC_XY_FILT`),
      ],
    },
    {
      id: `${wp}nav`,
      title: vtol ? t`VTOL Waypoint navigation` : t`Waypoint navigation`,
      blurb: t`Speeds, accelerations and corners in Auto, Guided and RTL.`,
      doc,
      fields: [
        ...f(t`Horizontal speed`, `${wp}SPD`, `${wpOld}SPEED`),
        ...f(t`Climb speed`, `${wp}SPD_UP`, `${wpOld}SPEED_UP`),
        ...f(t`Descent speed`, `${wp}SPD_DN`, `${wpOld}SPEED_DN`),
        ...f(t`Horizontal accel`, `${wp}ACC`, `${wpOld}ACCEL`),
        ...f(t`Vertical accel`, `${wp}ACC_Z`, `${wpOld}ACCEL_Z`),
        ...f(t`Corner accel`, `${wp}ACC_CNR`, `${wpOld}ACCEL_C`),
        ...f(t({ message: "Jerk", context: "tuning field: jerk limit" }), `${wp}JERK`, `${wpOld}JERK`),
        ...f(t`Waypoint radius`, `${wp}RADIUS_M`, `${wpOld}RADIUS`),
        ...f(t`Terrain margin`, `${wp}TER_MARGIN`, `${wpOld}TER_MARGIN`),
      ],
    },
    {
      id: `${loit}loit`,
      title: vtol ? t`VTOL Loiter` : t({ message: "Loiter", context: "tuning section: loiter mode" }),
      blurb: t`How Loiter answers the sticks: speed, acceleration, lean and braking.`,
      doc,
      fields: [
        ...f(t({ message: "Speed", context: "tuning field: speed" }), `${loit}SPEED_MS`, `${loit}SPEED`),
        ...f(t`Accel max`, `${loit}ACC_MAX_M`, `${loit}ACC_MAX`),
        ...f(t`Lean angle max`, `${loit}ANG_MAX`),
        ...f(t`Brake accel`, `${loit}BRK_ACC_M`, `${loit}BRK_ACCEL`),
        ...f(t`Brake jerk`, `${loit}BRK_JRK_M`, `${loit}BRK_JERK`),
        ...f(t`Brake delay`, `${loit}BRK_DELAY`),
        ...bits(t({ message: "Options", context: "tuning field: option bits" }), `${loit}OPTIONS`),
      ],
    },
  ];
}

/** Thrust linearization and output range (setting-up-for-tuning.html): Copter `MOT_`, VTOL `Q_M_`. */
function motors(m: string, vtol: string, doc: string): SectionDef {
  return {
    id: `${m}mot`,
    title: vtol ? t`VTOL Motors and thrust` : t`Motors and thrust`,
    blurb: t`Set before the first tuning flight: a thrust curve that isn't linearized can't be tuned well. Don't set the expo above 0.75 without thrust-stand data.`,
    doc,
    fields: [
      ...f(t`Thrust expo`, `${m}THST_EXPO`),
      ...f(t`Hover thrust`, `${m}THST_HOVER`),
      ...f(t`Learn hover thrust`, `${m}HOVER_LEARN`),
      ...f(t`Spin when armed`, `${m}SPIN_ARM`),
      ...f(t`Spin min`, `${m}SPIN_MIN`),
      ...f(t`Spin max`, `${m}SPIN_MAX`),
      ...f(t`Battery voltage max`, `${m}BAT_VOLT_MAX`),
      ...f(t`Battery voltage min`, `${m}BAT_VOLT_MIN`),
    ],
  };
}

const PLANE = `${DOCS}/plane/docs`;
const COPTER = `${DOCS}/copter/docs`;
const ROVER = `${DOCS}/rover/docs`;

// The sections are functions, not tables: `t` runs when the page is built, in the language of the moment.

/** Fixed wing (and QuadPlane in forward flight). */
const planeSections = (): SectionDef[] => [
  {
    id: "fw-rate",
    title: t`Roll, pitch and yaw rate`,
    blurb: t`Feed-forward does most of the work: set FF, then I equal to FF, then raise P until it overshoots and back it off, then D in small steps. AUTOTUNE is the recommended way. Changing SCALING_SPEED after a tune needs a new tune.`,
    doc: `${PLANE}/new-roll-and-pitch-tuning.html`,
    grids: [
      pid(undefined, [
        [t({ message: "Roll", context: "tuning grid row: roll axis" }), ["RLL_RATE_", "RLL2SRV_"]],
        [t({ message: "Pitch", context: "tuning grid row: pitch axis" }), ["PTCH_RATE_", "PTCH2SRV_"]],
        [t`Yaw (Acro)`, ["YAW_RATE_"]],
      ]),
    ],
    fields: [...f(t`Yaw rate controller`, "YAW_RATE_ENABLE"), ...f(t`Gain scaling speed`, "SCALING_SPEED")],
  },
  {
    id: "fw-att",
    title: t`Attitude and limits`,
    blurb: t`How fast the plane reaches the bank and pitch it is asked for, its rate limits, and the bank and pitch limits navigation and TECS stay within.`,
    doc: `${PLANE}/new-roll-and-pitch-tuning.html`,
    fields: [
      ...f(t`Roll time constant`, "RLL2SRV_TCONST"),
      ...f(t`Roll rate max`, "RLL2SRV_RMAX"),
      ...f(t`Pitch time constant`, "PTCH2SRV_TCONST"),
      ...f(t`Pitch rate max up`, "PTCH2SRV_RMAX_UP"),
      ...f(t`Pitch rate max down`, "PTCH2SRV_RMAX_DN"),
      ...f(t`Roll compensation`, "PTCH2SRV_RLL"),
      ...f(t`Bank limit`, "ROLL_LIMIT_DEG", "LIM_ROLL_CD"),
      ...f(t`Pitch limit up`, "PTCH_LIM_MAX_DEG", "LIM_PITCH_MAX"),
      ...f(t`Pitch limit down`, "PTCH_LIM_MIN_DEG", "LIM_PITCH_MIN"),
      ...f(t`Pitch trim`, "PTCH_TRIM_DEG", "TRIM_PITCH_CD"),
      ...f(t`Acro roll rate`, "ACRO_ROLL_RATE"),
      ...f(t`Acro pitch rate`, "ACRO_PITCH_RATE"),
      ...f(t`Acro yaw rate`, "ACRO_YAW_RATE"),
    ],
  },
  {
    id: "fw-yaw",
    title: t`Yaw damper and turn coordination`,
    blurb: t`Raise the damper in 0.05 steps until the tail wags, then halve it. Tune the sideslip integrator only after the damper.`,
    doc: `${PLANE}/new-roll-and-pitch-tuning.html`,
    fields: [
      ...f(t`Yaw damper`, "YAW2SRV_DAMP"),
      ...f(t`Yaw in turns`, "YAW2SRV_RLL"),
      ...f(t`Sideslip integrator`, "YAW2SRV_INT"),
      ...f(t`Sideslip gain`, "YAW2SRV_SLIP"),
      ...f(t`Integrator limit`, "YAW2SRV_IMAX"),
      ...f(t`Rudder mix`, "KFF_RDDRMIX"),
    ],
  },
  {
    id: "fw-nav",
    title: t`Navigation (L1)`,
    blurb: t`Tune roll and pitch first. A lower NAVL1_PERIOD turns more sharply; if the plane weaves after a turn, raise it by 1 or 2. Keep NAVL1_DAMPING above about 0.6. A starting WP_RADIUS is the plane's turn radius.`,
    doc: `${PLANE}/navigation-tuning.html`,
    fields: [
      ...f(t`L1 period`, "NAVL1_PERIOD"),
      ...f(t`L1 damping`, "NAVL1_DAMPING"),
      ...f(t`Crosstrack integrator`, "NAVL1_XTRACK_I"),
      ...f(t`Loiter bank limit`, "NAVL1_LIM_BANK"),
      ...f(t`Waypoint radius`, "WP_RADIUS"),
      ...f(t`Waypoint radius max`, "WP_MAX_RADIUS"),
      ...f(t`Loiter radius`, "WP_LOITER_RAD"),
    ],
  },
  {
    id: "fw-speed",
    title: t`Airspeed and throttle`,
    blurb: t`The limits TECS works within: set them before tuning TECS. AIRSPEED_MAX at least 50 % above AIRSPEED_MIN; AIRSPEED_MIN lets it turn at the bank limit without stalling.`,
    doc: `${PLANE}/tecs-total-energy-control-system-for-speed-height-tuning-guide.html`,
    fields: [
      ...f(t`Cruise airspeed`, "AIRSPEED_CRUISE", "TRIM_ARSPD_CM"),
      ...f(t`Airspeed min`, "AIRSPEED_MIN", "ARSPD_FBW_MIN"),
      ...f(t`Airspeed max`, "AIRSPEED_MAX", "ARSPD_FBW_MAX"),
      ...f(t`Stall airspeed`, "AIRSPEED_STALL"),
      ...f(t`Cruise throttle`, "TRIM_THROTTLE"),
      ...f(t`Throttle min`, "THR_MIN"),
      ...f(t`Throttle max`, "THR_MAX"),
      ...f(t`Throttle slew rate`, "THR_SLEWRATE"),
      ...f(t`Throttle to pitch`, "KFF_THR2PTCH"),
    ],
  },
  {
    id: "tecs",
    title: t`Speed and height (TECS)`,
    blurb: t`Tune the pitch loop first: TECS can't fix it. If height oscillates, raise TECS_TIME_CONST in steps of 1 (not above 10), then TECS_PTCH_DAMP in 0.1 steps. Set TECS_CLMB_MAX to about 80 % of the measured best climb.`,
    doc: `${PLANE}/tecs-total-energy-control-system-for-speed-height-tuning-guide.html`,
    fields: [
      ...f(t`Time constant`, "TECS_TIME_CONST"),
      ...f(t`Pitch damping`, "TECS_PTCH_DAMP"),
      ...f(t`Throttle damping`, "TECS_THR_DAMP"),
      ...f(t`Integrator gain`, "TECS_INTEG_GAIN"),
      ...f(t`Speed weight`, "TECS_SPDWEIGHT"),
      ...f(t`Throttle in turns`, "TECS_RLL2THR"),
      ...f(t`Climb max`, "TECS_CLMB_MAX"),
      ...f(t`Sink min`, "TECS_SINK_MIN"),
      ...f(t`Sink max`, "TECS_SINK_MAX"),
      ...f(t`Vertical accel`, "TECS_VERT_ACC"),
      ...f(t`Pitch max`, "TECS_PITCH_MAX"),
      ...f(t`Pitch min`, "TECS_PITCH_MIN"),
      ...f(t`Pitch feed-forward`, "TECS_PTCH_FF_K"),
      ...f(t`Feed-forward speed`, "TECS_PTCH_FF_V0"),
      ...f(t`Height filter`, "TECS_HGT_OMEGA"),
      ...f(t`Speed filter`, "TECS_SPD_OMEGA"),
      ...f(t`Height demand filter`, "TECS_HDEM_TCONST"),
      ...f(t`Throttle limit slew`, "TECS_THR_ERATE"),
      ...f(t`Takeoff integrator`, "TECS_TKOFF_IGAIN"),
      ...f(t`Synthetic airspeed`, "TECS_SYNAIRSPEED"),
      ...bits(t({ message: "Options", context: "tuning field: option bits" }), "TECS_OPTIONS"),
    ],
  },
  {
    id: "tecs-land",
    title: t`TECS landing`,
    blurb: t`TECS on the approach and flare of an automatic landing.`,
    doc: `${PLANE}/tecs-total-energy-control-system-for-speed-height-tuning-guide.html`,
    prefixes: ["TECS_LAND_"],
    fields: [...f(t`Flare height`, "TECS_FLARE_HGT"), ...f(t`Approach sink max`, "TECS_APPR_SMAX")],
  },
  {
    id: "fw-steer",
    title: t`Ground steering`,
    blurb: t`Steering on the ground (takeoff and landing rolls, taxiing) when ground steering is set up.`,
    doc: `${PLANE}/new-roll-and-pitch-tuning.html`,
    grids: [pid(undefined, [[t({ message: "Steering", context: "tuning grid row: ground steering" }), ["STEER2SRV_"]]])],
    fields: [
      ...f(t`Time constant`, "STEER2SRV_TCONST"),
      ...f(t`Min speed`, "STEER2SRV_MINSPD"),
      ...f(t`Derate speed`, "STEER2SRV_DRTSPD"),
      ...f(t`Derate factor`, "STEER2SRV_DRTFCT"),
      ...f(t`Min wheel angle`, "STEER2SRV_DRTMIN"),
    ],
  },
];

const QPLANE = `${PLANE}/quadplane-vtol-tuning-process.html`;
const quadplaneSections = (): SectionDef[] => [
  motors("Q_M_", "VTOL ", QPLANE),
  ...attitude("Q_A_", "VTOL ", QPLANE, f(t`Lean angle max`, "Q_ANGLE_MAX")),
  ...position("Q_P_", "Q_WP_", "Q_WP_", "Q_LOIT_", "VTOL ", QPLANE),
];

const COPTER_TUNE = `${COPTER}/tuning-process-instructions.html`;
const copterSections = (): SectionDef[] => [
  motors("MOT_", "", `${COPTER}/setting-up-for-tuning.html`),
  ...attitude("ATC_", "", `${COPTER}/ac_rollpitchtuning.html`, f(t`Lean angle max`, "ANGLE_MAX")),
  ...position("PSC_", "WP_", "WPNAV_", "LOIT_", "", COPTER_TUNE),
  {
    id: "pilot",
    title: t`Pilot feel`,
    blurb: t`How the sticks map to rates and climb speeds (input shaping), in the stabilized modes and Acro.`,
    doc: COPTER_TUNE,
    fields: [
      ...f(t`Yaw rate`, "PILOT_Y_RATE"),
      ...f(t`Yaw expo`, "PILOT_Y_EXPO"),
      ...f(t`Yaw time constant`, "PILOT_Y_RATE_TC"),
      ...f(t`Climb speed`, "PILOT_SPD_UP", "PILOT_SPEED_UP"),
      ...f(t`Descent speed`, "PILOT_SPD_DN", "PILOT_SPEED_DN"),
      ...f(t`Vertical accel`, "PILOT_ACC_Z", "PILOT_ACCEL_Z"),
      ...f(t`Throttle filter`, "PILOT_THR_FILT"),
      ...f(t`Acro roll/pitch rate`, "ACRO_RP_RATE", "ACRO_RP_P"),
      ...f(t`Acro roll/pitch expo`, "ACRO_RP_EXPO"),
      ...f(t`Acro r/p time const`, "ACRO_RP_RATE_TC"),
      ...f(t`Acro yaw rate`, "ACRO_Y_RATE", "ACRO_YAW_P"),
      ...f(t`Acro yaw expo`, "ACRO_Y_EXPO"),
      ...f(t`Acro yaw time const`, "ACRO_Y_RATE_TC"),
      ...f(t`Acro trainer`, "ACRO_TRAINER"),
    ],
  },
];

const roverSections = (): SectionDef[] => [
  {
    id: "rover-rate",
    title: t`Speed and steering rate`,
    blurb: t`Learn the cruise speed first. Speed: P (most important), then I (lower than P), D can stay 0, leave FF at 0. Steering rate: FF first (the most important), then P about 20 % of FF and I about P, both below FF; D normally 0.`,
    doc: `${ROVER}/rover-tuning-process.html`,
    grids: [
      pid(undefined, [
        [t`Speed (throttle)`, ["ATC_SPEED_"]],
        [t`Steering rate`, ["ATC_STR_RAT_"]],
        [t`Balance (pitch)`, ["ATC_BAL_"]],
        [t({ message: "Sail", context: "tuning grid row: sailboat sail" }), ["ATC_SAIL_"]],
      ]),
    ],
  },
  {
    id: "rover-limits",
    title: t`Speed, turn rate and acceleration`,
    blurb: t`Set ACRO_TURN_RATE to about the vehicle's top turn rate, and ATC_STR_RAT_MAX to the same. Set the acceleration limits to what the vehicle can do.`,
    doc: `${ROVER}/rover-tuning-steering-rate.html`,
    fields: [
      ...f(t`Cruise speed`, "CRUISE_SPEED"),
      ...f(t`Cruise throttle`, "CRUISE_THROTTLE"),
      ...f(t`Acro turn rate`, "ACRO_TURN_RATE"),
      ...f(t`Turn rate max`, "ATC_STR_RAT_MAX"),
      ...f(t`Turn accel max`, "ATC_STR_ACC_MAX"),
      ...f(t`Turn decel max`, "ATC_STR_DEC_MAX"),
      ...f(t`Steering angle P`, "ATC_STR_ANG_P"),
      ...f(t`Accel max`, "ATC_ACCEL_MAX"),
      ...f(t`Decel max`, "ATC_DECEL_MAX"),
      ...f(t`Turn lateral g max`, "ATC_TURN_MAX_G"),
      ...f(t({ message: "Brake", context: "tuning field: rover braking" }), "ATC_BRAKE"),
      ...f(t`Stop speed`, "ATC_STOP_SPEED"),
      ...f(t`Throttle slew rate`, "MOT_SLEWRATE"),
      ...f(t`Pilot steering`, "PILOT_STEER_TYPE"),
    ],
  },
  {
    id: "rover-nav",
    title: t({ message: "Navigation", context: "tuning section" }),
    blurb: t`Tune speed and steering first. PSC_VEL_I 0, then 20 % of P; raise PSC_VEL_P until corners track without oscillating on the straights; PSC_VEL_D at most 10 % of P. Leave PSC_POS_P at 0.2, PSC_VEL_FF at 0 and PSC_VEL_IMAX at 1.`,
    doc: `${ROVER}/rover-tuning-navigation.html`,
    grids: [
      pid(undefined, [
        [t({ message: "Position", context: "tuning grid row: position controller" }), ["PSC_POS_"]],
        [t({ message: "Velocity", context: "tuning grid row: velocity controller" }), ["PSC_VEL_"]],
      ]),
    ],
    fields: [
      ...f(t`Waypoint speed`, "WP_SPEED"),
      ...f(t`Waypoint speed min`, "WP_SPEED_MIN"),
      ...f(t`Waypoint radius`, "WP_RADIUS"),
      ...f(t`Turn radius`, "TURN_RADIUS"),
      ...f(t({ message: "Accel", context: "tuning field: acceleration" }), "WP_ACCEL"),
      ...f(t({ message: "Jerk", context: "tuning field: jerk limit" }), "WP_JERK"),
      ...f(t`Overshoot`, "WP_OVERSHOOT"),
      ...f(t`Pivot angle`, "WP_PIVOT_ANGLE"),
      ...f(t`Pivot rate`, "WP_PIVOT_RATE"),
      ...f(t`Pivot delay`, "WP_PIVOT_DELAY"),
      ...f(t`RTL speed`, "RTL_SPEED"),
      ...f(t`L1 period`, "NAVL1_PERIOD"),
      ...f(t`L1 damping`, "NAVL1_DAMPING"),
      ...f(t`Crosstrack integrator`, "NAVL1_XTRACK_I"),
      ...f(t`Loiter type`, "LOIT_TYPE"),
      ...f(t`Loiter radius`, "LOIT_RADIUS"),
      ...f(t`Loiter speed gain`, "LOIT_SPEED_GAIN"),
    ],
  },
  {
    id: "sail",
    title: t({ message: "Sailboat", context: "tuning section" }),
    blurb: t`Sail angles, heel and tacking.`,
    doc: `${ROVER}/sailboat-home.html`,
    prefixes: ["SAIL_"],
  },
];

/** On every vehicle, last. */
const commonSections = (): SectionDef[] => [
  {
    id: "autotune",
    title: t({ message: "Autotune", context: "tuning section" }),
    blurb: t`What AUTOTUNE tunes and how hard. QuadPlane: QUICKTUNE is now recommended over QAUTOTUNE.`,
    doc: `${DOCS}/copter/docs/autotune.html`,
    prefixes: ["AUTOTUNE_", "Q_AUTOTUNE_"],
  },
  {
    id: "filters",
    title: t`Sensor filters`,
    blurb: t`Gyro and accelerometer low-pass filters: smaller props allow a higher gyro filter. The rate filters (FLTT, FLTD) start at half the gyro filter.`,
    doc: `${COPTER}/setting-up-for-tuning.html`,
    fields: [...f(t`Gyro filter`, "INS_GYRO_FILTER"), ...f(t`Accel filter`, "INS_ACCEL_FILTER")],
  },
];

/** Which kinds of vehicle the list is from, by parameters only that kind has. Any one of them
 *  will do: a partial .param file loaded offline may lack any single one. */
export function kinds(has: Has, names: readonly string[] = []) {
  const any = (...starts: string[]) => names.some((n) => starts.some((s) => n.startsWith(s)));
  return {
    plane: has("PTCH2SRV_TCONST") || has("TECS_TIME_CONST") || any("TECS_", "RLL2SRV_", "PTCH2SRV_", "RLL_RATE_", "PTCH_RATE_"),
    quadplane: has("Q_A_RAT_RLL_P") || any("Q_A_"),
    copter: has("ATC_RAT_RLL_P") || any("ATC_RAT_RLL_", "ATC_RAT_PIT_", "ATC_RAT_YAW_", "ATC_ANG_"),
    rover: has("ATC_STR_RAT_P") || has("ATC_STR_RAT_FF") || any("ATC_STR_", "ATC_SPEED_"),
  };
}

function resolveGrid(g: Grid, has: Has): ShownGrid | null {
  const rows = g.rows.map((r) => ({ label: r.label, cells: r.cells.map((names) => names.find(has) ?? null) }));
  const cols = g.columns.map((_, c) => rows.some((r) => r.cells[c] !== null));
  const kept = rows.map((r, i) => ({ r, i })).filter(({ r }) => r.cells.some((c) => c !== null));
  if (!kept.length) return null;
  const at = (i: number) => kept.findIndex((k) => k.i === i);
  const rp = g.rollPitch && at(g.rollPitch[0]) >= 0 && at(g.rollPitch[1]) >= 0 ? ([at(g.rollPitch[0]), at(g.rollPitch[1])] as [number, number]) : undefined;
  return {
    title: g.title,
    columns: g.columns.filter((_, c) => cols[c]),
    rows: kept.map(({ r }) => ({ label: r.label, cells: r.cells.filter((_, c) => cols[c]) })),
    rollPitch: rp,
  };
}

/**
 * The tuning sections for a parameter list: only the sections, grids, columns, rows and fields
 * whose parameters it has. `names`: every parameter in the list (for `prefixes`).
 */
export function tuningSections(names: readonly string[]): Section[] {
  const set = new Set(names);
  const has: Has = (n) => set.has(n);
  const k = kinds(has, names);
  const defs = [
    ...(k.plane ? planeSections() : []),
    ...(k.quadplane ? quadplaneSections() : []),
    ...(k.copter ? copterSections() : []),
    ...(k.rover ? roverSections() : []),
    ...commonSections(),
  ];
  const out: Section[] = [];
  for (const d of defs) {
    const grids = (d.grids ?? []).map((g) => resolveGrid(g, has)).filter((g): g is ShownGrid => g !== null);
    const inGrids = new Set(grids.flatMap((g) => g.rows.flatMap((r) => r.cells)));
    // A name listed twice (a setting whose old and new names are the same) is shown once.
    const listed = new Set<string>();
    const fields: Field[] = [];
    for (const x of d.fields ?? []) if (has(x.name) && !inGrids.has(x.name) && !listed.has(x.name)) (fields.push(x), listed.add(x.name));
    for (const p of d.prefixes ?? [])
      for (const n of [...names].filter((n) => n.startsWith(p)).sort()) if (!listed.has(n) && !inGrids.has(n)) (fields.push({ name: n }), listed.add(n));
    if (grids.length || fields.length) out.push({ id: d.id, title: d.title, blurb: d.blurb, doc: d.doc, grids, fields });
  }
  return out;
}

/** "Roll and pitch together": each roll parameter in a grid → its pitch twin, and back. */
export function rollPitchPairs(sections: readonly Section[]): Map<string, string> {
  const m = new Map<string, string>();
  for (const s of sections)
    for (const g of s.grids) {
      if (!g.rollPitch) continue;
      const [a, b] = g.rollPitch.map((i) => g.rows[i].cells);
      a.forEach((x, c) => {
        const y = b[c];
        if (x && y) (m.set(x, y), m.set(y, x));
      });
    }
  return m;
}
