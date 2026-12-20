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

/** PID terms, in the order shown. `more`: hidden until "More PID terms" is ticked. */
export const PID_TERMS: { suffix: string; label: string; title: string; more?: boolean }[] = [
  { suffix: "P", label: "P", title: "Proportional gain" },
  { suffix: "I", label: "I", title: "Integral gain" },
  { suffix: "D", label: "D", title: "Derivative gain" },
  { suffix: "FF", label: "FF", title: "Feed-forward gain" },
  { suffix: "IMAX", label: "IMAX", title: "Integrator limit" },
  { suffix: "FLTT", label: "FLTT", title: "Target filter (Hz)" },
  { suffix: "FLTE", label: "FLTE", title: "Error filter (Hz)" },
  { suffix: "FLTD", label: "FLTD", title: "D-term filter (Hz)" },
  { suffix: "FILT", label: "FILT", title: "Filter (Hz)" },
  { suffix: "SMAX", label: "SMAX", title: "Slew rate limit" },
  { suffix: "D_FF", label: "D_FF", title: "Derivative feed-forward gain", more: true },
  { suffix: "PDMX", label: "PDMX", title: "PD sum maximum", more: true },
  { suffix: "NTF", label: "NTF", title: "Target notch filter index", more: true },
  { suffix: "NEF", label: "NEF", title: "Error notch filter index", more: true },
  { suffix: "ILMI", label: "ILMI", title: "I-term leak minimum", more: true },
];
export const MORE_TERMS = new Set(PID_TERMS.filter((t) => t.more).map((t) => t.label));

/** A PID grid: each row is a controller (its name prefixes, newest first). */
function pid(title: string | undefined, rows: [label: string, prefixes: string[]][], rollPitch?: [number, number]): Grid {
  return {
    title,
    columns: PID_TERMS.map(({ label, title }) => ({ label, title })),
    rows: rows.map(([label, prefixes]) => ({ label, cells: PID_TERMS.map((t) => prefixes.map((p) => p + t.suffix)) })),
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
      title: `${vtol}Rate controllers (roll, pitch, yaw)`,
      blurb:
        "The inner loops. ArduPilot's order: set up the motors and filters, get a stable hover, set the notch filters, tune roll and pitch by hand (raise D until it oscillates and back off, then P, with I equal to P), then AUTOTUNE, then input shaping. Change values on the ground.",
      doc,
      grids: [
        pid(
          undefined,
          [
            ["Roll", [`${a}RAT_RLL_`]],
            ["Pitch", [`${a}RAT_PIT_`]],
            ["Yaw", [`${a}RAT_YAW_`]],
          ],
          [0, 1],
        ),
      ],
    },
    {
      id: `${a}att`,
      title: `${vtol}Attitude and input shaping`,
      blurb: "Angle to rate gains, the acceleration and rate limits AUTOTUNE sets, and how stick inputs are smoothed (the feel).",
      doc,
      grids: [
        {
          columns: [
            { label: "Angle P", title: "Angle error to rate gain" },
            { label: "Max accel", title: "Acceleration limit" },
            { label: "Max rate", title: "Rate limit" },
          ],
          rows: [
            { label: "Roll", cells: [[`${a}ANG_RLL_P`], [`${a}ACC_R_MAX`, `${a}ACCEL_R_MAX`], [`${a}RATE_R_MAX`]] },
            { label: "Pitch", cells: [[`${a}ANG_PIT_P`], [`${a}ACC_P_MAX`, `${a}ACCEL_P_MAX`], [`${a}RATE_P_MAX`]] },
            { label: "Yaw", cells: [[`${a}ANG_YAW_P`], [`${a}ACC_Y_MAX`, `${a}ACCEL_Y_MAX`], [`${a}RATE_Y_MAX`]] },
          ],
          rollPitch: [0, 1],
        },
      ],
      fields: [
        ...f("Input time constant", `${a}INPUT_TC`),
        ...f("Angle limit time const", `${a}ANG_LIM_TC`),
        ...f("Rate feed-forward", `${a}RATE_FF_ENAB`),
        ...f("Lean angle max", `${a}ANGLE_MAX`),
        ...extra,
        ...f("Angle boost", `${a}ANGLE_BOOST`),
        ...f("Yaw target slew rate", `${a}RATE_WPY_MAX`),
        ...f("Yaw slew rate", `${a}SLEW_YAW`),
        ...f("Throttle mix min", `${a}THR_MIX_MIN`),
        ...f("Throttle mix max", `${a}THR_MIX_MAX`),
        ...f("Throttle mix manual", `${a}THR_MIX_MAN`),
        ...f("Throttle gain boost", `${a}THR_G_BOOST`),
        ...f("Landed roll gain ×", `${a}LAND_R_MULT`),
        ...f("Landed pitch gain ×", `${a}LAND_P_MULT`),
        ...f("Landed yaw gain ×", `${a}LAND_Y_MULT`),
        ...f("Hover roll trim", `${a}HOVR_ROL_TRM`),
        ...f("Piro compensation", `${a}PIRO_COMP`),
      ],
    },
  ];
}

/** Position control, waypoints and loiter of a multirotor: Copter / Sub, QuadPlane VTOL. */
function position(p: string, wp: string, wpOld: string, loit: string, vtol: string, doc: string): SectionDef[] {
  return [
    {
      id: `${p}pos`,
      title: `${vtol}Position controller`,
      blurb:
        "Position error to velocity, velocity to acceleration, and (vertical) acceleration to throttle. Usually needs little tuning once roll and pitch are tuned. Keep the vertical acceleration P : I at 1 : 2.",
      doc,
      grids: [
        pid(undefined, [
          ["Horizontal position", [`${p}NE_POS_`, `${p}POSXY_`]],
          ["Horizontal velocity", [`${p}NE_VEL_`, `${p}VELXY_`]],
          ["Vertical position", [`${p}D_POS_`, `${p}POSZ_`]],
          ["Vertical velocity", [`${p}D_VEL_`, `${p}VELZ_`]],
          ["Vertical accel", [`${p}D_ACC_`, `${p}ACCZ_`]],
        ]),
      ],
      fields: [
        ...f("Horizontal jerk", `${p}NE_JERK`, `${p}JERK_XY`),
        ...f("Vertical jerk", `${p}D_JERK`, `${p}JERK_Z`),
        ...f("Lean angle max", `${p}ANGLE_MAX`),
        ...f("Accel filter", `${p}ACC_XY_FILT`),
      ],
    },
    {
      id: `${wp}nav`,
      title: `${vtol}Waypoint navigation`,
      blurb: "Speeds, accelerations and corners in Auto, Guided and RTL.",
      doc,
      fields: [
        ...f("Horizontal speed", `${wp}SPD`, `${wpOld}SPEED`),
        ...f("Climb speed", `${wp}SPD_UP`, `${wpOld}SPEED_UP`),
        ...f("Descent speed", `${wp}SPD_DN`, `${wpOld}SPEED_DN`),
        ...f("Horizontal accel", `${wp}ACC`, `${wpOld}ACCEL`),
        ...f("Vertical accel", `${wp}ACC_Z`, `${wpOld}ACCEL_Z`),
        ...f("Corner accel", `${wp}ACC_CNR`, `${wpOld}ACCEL_C`),
        ...f("Jerk", `${wp}JERK`, `${wpOld}JERK`),
        ...f("Waypoint radius", `${wp}RADIUS_M`, `${wpOld}RADIUS`),
        ...f("Terrain margin", `${wp}TER_MARGIN`, `${wpOld}TER_MARGIN`),
      ],
    },
    {
      id: `${loit}loit`,
      title: `${vtol}Loiter`,
      blurb: "How Loiter answers the sticks: speed, acceleration, lean and braking.",
      doc,
      fields: [
        ...f("Speed", `${loit}SPEED_MS`, `${loit}SPEED`),
        ...f("Accel max", `${loit}ACC_MAX_M`, `${loit}ACC_MAX`),
        ...f("Lean angle max", `${loit}ANG_MAX`),
        ...f("Brake accel", `${loit}BRK_ACC_M`, `${loit}BRK_ACCEL`),
        ...f("Brake jerk", `${loit}BRK_JRK_M`, `${loit}BRK_JERK`),
        ...f("Brake delay", `${loit}BRK_DELAY`),
        ...bits("Options", `${loit}OPTIONS`),
      ],
    },
  ];
}

/** Thrust linearization and output range (setting-up-for-tuning.html): Copter `MOT_`, VTOL `Q_M_`. */
function motors(m: string, vtol: string, doc: string): SectionDef {
  return {
    id: `${m}mot`,
    title: `${vtol}Motors and thrust`,
    blurb:
      "Set before the first tuning flight: a thrust curve that isn't linearized can't be tuned well. Don't set the expo above 0.75 without thrust-stand data.",
    doc,
    fields: [
      ...f("Thrust expo", `${m}THST_EXPO`),
      ...f("Hover thrust", `${m}THST_HOVER`),
      ...f("Learn hover thrust", `${m}HOVER_LEARN`),
      ...f("Spin when armed", `${m}SPIN_ARM`),
      ...f("Spin min", `${m}SPIN_MIN`),
      ...f("Spin max", `${m}SPIN_MAX`),
      ...f("Battery voltage max", `${m}BAT_VOLT_MAX`),
      ...f("Battery voltage min", `${m}BAT_VOLT_MIN`),
    ],
  };
}

const PLANE = `${DOCS}/plane/docs`;
const COPTER = `${DOCS}/copter/docs`;
const ROVER = `${DOCS}/rover/docs`;

/** Fixed wing (and QuadPlane in forward flight). */
const planeSections: SectionDef[] = [
  {
    id: "fw-rate",
    title: "Roll, pitch and yaw rate",
    blurb:
      "Feed-forward does most of the work: set FF, then I equal to FF, then raise P until it overshoots and back it off, then D in small steps. AUTOTUNE is the recommended way. Changing SCALING_SPEED after a tune needs a new tune.",
    doc: `${PLANE}/new-roll-and-pitch-tuning.html`,
    grids: [
      pid(undefined, [
        ["Roll", ["RLL_RATE_", "RLL2SRV_"]],
        ["Pitch", ["PTCH_RATE_", "PTCH2SRV_"]],
        ["Yaw (Acro)", ["YAW_RATE_"]],
      ]),
    ],
    fields: [...f("Yaw rate controller", "YAW_RATE_ENABLE"), ...f("Gain scaling speed", "SCALING_SPEED")],
  },
  {
    id: "fw-att",
    title: "Attitude and limits",
    blurb: "How fast the plane reaches the bank and pitch it is asked for, its rate limits, and the bank and pitch limits navigation and TECS stay within.",
    doc: `${PLANE}/new-roll-and-pitch-tuning.html`,
    fields: [
      ...f("Roll time constant", "RLL2SRV_TCONST"),
      ...f("Roll rate max", "RLL2SRV_RMAX"),
      ...f("Pitch time constant", "PTCH2SRV_TCONST"),
      ...f("Pitch rate max up", "PTCH2SRV_RMAX_UP"),
      ...f("Pitch rate max down", "PTCH2SRV_RMAX_DN"),
      ...f("Roll compensation", "PTCH2SRV_RLL"),
      ...f("Bank limit", "ROLL_LIMIT_DEG", "LIM_ROLL_CD"),
      ...f("Pitch limit up", "PTCH_LIM_MAX_DEG", "LIM_PITCH_MAX"),
      ...f("Pitch limit down", "PTCH_LIM_MIN_DEG", "LIM_PITCH_MIN"),
      ...f("Pitch trim", "PTCH_TRIM_DEG", "TRIM_PITCH_CD"),
      ...f("Acro roll rate", "ACRO_ROLL_RATE"),
      ...f("Acro pitch rate", "ACRO_PITCH_RATE"),
      ...f("Acro yaw rate", "ACRO_YAW_RATE"),
    ],
  },
  {
    id: "fw-yaw",
    title: "Yaw damper and turn coordination",
    blurb: "Raise the damper in 0.05 steps until the tail wags, then halve it. Tune the sideslip integrator only after the damper.",
    doc: `${PLANE}/new-roll-and-pitch-tuning.html`,
    fields: [
      ...f("Yaw damper", "YAW2SRV_DAMP"),
      ...f("Yaw in turns", "YAW2SRV_RLL"),
      ...f("Sideslip integrator", "YAW2SRV_INT"),
      ...f("Sideslip gain", "YAW2SRV_SLIP"),
      ...f("Integrator limit", "YAW2SRV_IMAX"),
      ...f("Rudder mix", "KFF_RDDRMIX"),
    ],
  },
  {
    id: "fw-nav",
    title: "Navigation (L1)",
    blurb:
      "Tune roll and pitch first. A lower NAVL1_PERIOD turns more sharply; if the plane weaves after a turn, raise it by 1 or 2. Keep NAVL1_DAMPING above about 0.6. A starting WP_RADIUS is the plane's turn radius.",
    doc: `${PLANE}/navigation-tuning.html`,
    fields: [
      ...f("L1 period", "NAVL1_PERIOD"),
      ...f("L1 damping", "NAVL1_DAMPING"),
      ...f("Crosstrack integrator", "NAVL1_XTRACK_I"),
      ...f("Loiter bank limit", "NAVL1_LIM_BANK"),
      ...f("Waypoint radius", "WP_RADIUS"),
      ...f("Waypoint radius max", "WP_MAX_RADIUS"),
      ...f("Loiter radius", "WP_LOITER_RAD"),
    ],
  },
  {
    id: "fw-speed",
    title: "Airspeed and throttle",
    blurb:
      "The limits TECS works within: set them before tuning TECS. AIRSPEED_MAX at least 50 % above AIRSPEED_MIN; AIRSPEED_MIN lets it turn at the bank limit without stalling.",
    doc: `${PLANE}/tecs-total-energy-control-system-for-speed-height-tuning-guide.html`,
    fields: [
      ...f("Cruise airspeed", "AIRSPEED_CRUISE", "TRIM_ARSPD_CM"),
      ...f("Airspeed min", "AIRSPEED_MIN", "ARSPD_FBW_MIN"),
      ...f("Airspeed max", "AIRSPEED_MAX", "ARSPD_FBW_MAX"),
      ...f("Stall airspeed", "AIRSPEED_STALL"),
      ...f("Cruise throttle", "TRIM_THROTTLE"),
      ...f("Throttle min", "THR_MIN"),
      ...f("Throttle max", "THR_MAX"),
      ...f("Throttle slew rate", "THR_SLEWRATE"),
      ...f("Throttle to pitch", "KFF_THR2PTCH"),
    ],
  },
  {
    id: "tecs",
    title: "Speed and height (TECS)",
    blurb:
      "Tune the pitch loop first: TECS can't fix it. If height oscillates, raise TECS_TIME_CONST in steps of 1 (not above 10), then TECS_PTCH_DAMP in 0.1 steps. Set TECS_CLMB_MAX to about 80 % of the measured best climb.",
    doc: `${PLANE}/tecs-total-energy-control-system-for-speed-height-tuning-guide.html`,
    fields: [
      ...f("Time constant", "TECS_TIME_CONST"),
      ...f("Pitch damping", "TECS_PTCH_DAMP"),
      ...f("Throttle damping", "TECS_THR_DAMP"),
      ...f("Integrator gain", "TECS_INTEG_GAIN"),
      ...f("Speed weight", "TECS_SPDWEIGHT"),
      ...f("Throttle in turns", "TECS_RLL2THR"),
      ...f("Climb max", "TECS_CLMB_MAX"),
      ...f("Sink min", "TECS_SINK_MIN"),
      ...f("Sink max", "TECS_SINK_MAX"),
      ...f("Vertical accel", "TECS_VERT_ACC"),
      ...f("Pitch max", "TECS_PITCH_MAX"),
      ...f("Pitch min", "TECS_PITCH_MIN"),
      ...f("Pitch feed-forward", "TECS_PTCH_FF_K"),
      ...f("Feed-forward speed", "TECS_PTCH_FF_V0"),
      ...f("Height filter", "TECS_HGT_OMEGA"),
      ...f("Speed filter", "TECS_SPD_OMEGA"),
      ...f("Height demand filter", "TECS_HDEM_TCONST"),
      ...f("Throttle limit slew", "TECS_THR_ERATE"),
      ...f("Takeoff integrator", "TECS_TKOFF_IGAIN"),
      ...f("Synthetic airspeed", "TECS_SYNAIRSPEED"),
      ...bits("Options", "TECS_OPTIONS"),
    ],
  },
  {
    id: "tecs-land",
    title: "TECS landing",
    blurb: "TECS on the approach and flare of an automatic landing.",
    doc: `${PLANE}/tecs-total-energy-control-system-for-speed-height-tuning-guide.html`,
    prefixes: ["TECS_LAND_"],
    fields: [...f("Flare height", "TECS_FLARE_HGT"), ...f("Approach sink max", "TECS_APPR_SMAX")],
  },
  {
    id: "fw-steer",
    title: "Ground steering",
    blurb: "Steering on the ground (takeoff and landing rolls, taxiing) when ground steering is set up.",
    doc: `${PLANE}/new-roll-and-pitch-tuning.html`,
    grids: [pid(undefined, [["Steering", ["STEER2SRV_"]]])],
    fields: [
      ...f("Time constant", "STEER2SRV_TCONST"),
      ...f("Min speed", "STEER2SRV_MINSPD"),
      ...f("Derate speed", "STEER2SRV_DRTSPD"),
      ...f("Derate factor", "STEER2SRV_DRTFCT"),
      ...f("Min wheel angle", "STEER2SRV_DRTMIN"),
    ],
  },
];

const QPLANE = `${PLANE}/quadplane-vtol-tuning-process.html`;
const quadplaneSections: SectionDef[] = [
  motors("Q_M_", "VTOL ", QPLANE),
  ...attitude("Q_A_", "VTOL ", QPLANE, f("Lean angle max", "Q_ANGLE_MAX")),
  ...position("Q_P_", "Q_WP_", "Q_WP_", "Q_LOIT_", "VTOL ", QPLANE),
];

const COPTER_TUNE = `${COPTER}/tuning-process-instructions.html`;
const copterSections: SectionDef[] = [
  motors("MOT_", "", `${COPTER}/setting-up-for-tuning.html`),
  ...attitude("ATC_", "", `${COPTER}/ac_rollpitchtuning.html`, f("Lean angle max", "ANGLE_MAX")),
  ...position("PSC_", "WP_", "WPNAV_", "LOIT_", "", COPTER_TUNE),
  {
    id: "pilot",
    title: "Pilot feel",
    blurb: "How the sticks map to rates and climb speeds (input shaping), in the stabilized modes and Acro.",
    doc: COPTER_TUNE,
    fields: [
      ...f("Yaw rate", "PILOT_Y_RATE"),
      ...f("Yaw expo", "PILOT_Y_EXPO"),
      ...f("Yaw time constant", "PILOT_Y_RATE_TC"),
      ...f("Climb speed", "PILOT_SPD_UP", "PILOT_SPEED_UP"),
      ...f("Descent speed", "PILOT_SPD_DN", "PILOT_SPEED_DN"),
      ...f("Vertical accel", "PILOT_ACC_Z", "PILOT_ACCEL_Z"),
      ...f("Throttle filter", "PILOT_THR_FILT"),
      ...f("Acro roll/pitch rate", "ACRO_RP_RATE", "ACRO_RP_P"),
      ...f("Acro roll/pitch expo", "ACRO_RP_EXPO"),
      ...f("Acro r/p time const", "ACRO_RP_RATE_TC"),
      ...f("Acro yaw rate", "ACRO_Y_RATE", "ACRO_YAW_P"),
      ...f("Acro yaw expo", "ACRO_Y_EXPO"),
      ...f("Acro yaw time const", "ACRO_Y_RATE_TC"),
      ...f("Acro trainer", "ACRO_TRAINER"),
    ],
  },
];

const roverSections: SectionDef[] = [
  {
    id: "rover-rate",
    title: "Speed and steering rate",
    blurb:
      "Learn the cruise speed first. Speed: P (most important), then I (lower than P), D can stay 0, leave FF at 0. Steering rate: FF first (the most important), then P about 20 % of FF and I about P, both below FF; D normally 0.",
    doc: `${ROVER}/rover-tuning-process.html`,
    grids: [
      pid(undefined, [
        ["Speed (throttle)", ["ATC_SPEED_"]],
        ["Steering rate", ["ATC_STR_RAT_"]],
        ["Balance (pitch)", ["ATC_BAL_"]],
        ["Sail", ["ATC_SAIL_"]],
      ]),
    ],
  },
  {
    id: "rover-limits",
    title: "Speed, turn rate and acceleration",
    blurb: "Set ACRO_TURN_RATE to about the vehicle's top turn rate, and ATC_STR_RAT_MAX to the same. Set the acceleration limits to what the vehicle can do.",
    doc: `${ROVER}/rover-tuning-steering-rate.html`,
    fields: [
      ...f("Cruise speed", "CRUISE_SPEED"),
      ...f("Cruise throttle", "CRUISE_THROTTLE"),
      ...f("Acro turn rate", "ACRO_TURN_RATE"),
      ...f("Turn rate max", "ATC_STR_RAT_MAX"),
      ...f("Turn accel max", "ATC_STR_ACC_MAX"),
      ...f("Turn decel max", "ATC_STR_DEC_MAX"),
      ...f("Steering angle P", "ATC_STR_ANG_P"),
      ...f("Accel max", "ATC_ACCEL_MAX"),
      ...f("Decel max", "ATC_DECEL_MAX"),
      ...f("Turn lateral g max", "ATC_TURN_MAX_G"),
      ...f("Brake", "ATC_BRAKE"),
      ...f("Stop speed", "ATC_STOP_SPEED"),
      ...f("Throttle slew rate", "MOT_SLEWRATE"),
      ...f("Pilot steering", "PILOT_STEER_TYPE"),
    ],
  },
  {
    id: "rover-nav",
    title: "Navigation",
    blurb:
      "Tune speed and steering first. PSC_VEL_I 0, then 20 % of P; raise PSC_VEL_P until corners track without oscillating on the straights; PSC_VEL_D at most 10 % of P. Leave PSC_POS_P at 0.2, PSC_VEL_FF at 0 and PSC_VEL_IMAX at 1.",
    doc: `${ROVER}/rover-tuning-navigation.html`,
    grids: [
      pid(undefined, [
        ["Position", ["PSC_POS_"]],
        ["Velocity", ["PSC_VEL_"]],
      ]),
    ],
    fields: [
      ...f("Waypoint speed", "WP_SPEED"),
      ...f("Waypoint speed min", "WP_SPEED_MIN"),
      ...f("Waypoint radius", "WP_RADIUS"),
      ...f("Turn radius", "TURN_RADIUS"),
      ...f("Accel", "WP_ACCEL"),
      ...f("Jerk", "WP_JERK"),
      ...f("Overshoot", "WP_OVERSHOOT"),
      ...f("Pivot angle", "WP_PIVOT_ANGLE"),
      ...f("Pivot rate", "WP_PIVOT_RATE"),
      ...f("Pivot delay", "WP_PIVOT_DELAY"),
      ...f("RTL speed", "RTL_SPEED"),
      ...f("L1 period", "NAVL1_PERIOD"),
      ...f("L1 damping", "NAVL1_DAMPING"),
      ...f("Crosstrack integrator", "NAVL1_XTRACK_I"),
      ...f("Loiter type", "LOIT_TYPE"),
      ...f("Loiter radius", "LOIT_RADIUS"),
      ...f("Loiter speed gain", "LOIT_SPEED_GAIN"),
    ],
  },
  {
    id: "sail",
    title: "Sailboat",
    blurb: "Sail angles, heel and tacking.",
    doc: `${ROVER}/sailboat-home.html`,
    prefixes: ["SAIL_"],
  },
];

/** On every vehicle, last. */
const commonSections: SectionDef[] = [
  {
    id: "autotune",
    title: "Autotune",
    blurb: "What AUTOTUNE tunes and how hard. QuadPlane: QUICKTUNE is now recommended over QAUTOTUNE.",
    doc: `${DOCS}/copter/docs/autotune.html`,
    prefixes: ["AUTOTUNE_", "Q_AUTOTUNE_"],
  },
  {
    id: "filters",
    title: "Sensor filters",
    blurb: "Gyro and accelerometer low-pass filters: smaller props allow a higher gyro filter. The rate filters (FLTT, FLTD) start at half the gyro filter.",
    doc: `${COPTER}/setting-up-for-tuning.html`,
    fields: [...f("Gyro filter", "INS_GYRO_FILTER"), ...f("Accel filter", "INS_ACCEL_FILTER")],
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
    ...(k.plane ? planeSections : []),
    ...(k.quadplane ? quadplaneSections : []),
    ...(k.copter ? copterSections : []),
    ...(k.rover ? roverSections : []),
    ...commonSections,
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
