//! VEHICLE > Tuning, the logic (src/vehicle/tuningLayout.ts): which tuning parameters this vehicle
//! has and how they are laid out. Built from the parameters there are, not the vehicle's type: each
//! release renames some (Copter 4.7: PSC_POSXY_P is PSC_NE_POS_P; Plane 4.5: LIM_ROLL_CD is
//! ROLL_LIMIT_DEG), so every setting lists its new and old names and those the vehicle has are
//! shown. Names checked against ArduPilot's published parameter dictionaries (Plane 4.1.7-4.7.1,
//! Copter 4.4.4-4.7.1, Rover 4.1.5 and 4.7.1, Sub).
//!
//! The sections' order and notes follow ArduPilot's tuning guides, linked from each.

use std::collections::{BTreeSet, HashMap, HashSet};

/// A term of a PID controller: a column.
pub struct Term {
    pub name: &'static str,
    pub about: &'static str,
    /// Shown only with "More PID terms".
    pub more: bool,
}

const fn term(name: &'static str, about: &'static str) -> Term {
    Term { name, about, more: false }
}

const fn more(name: &'static str, about: &'static str) -> Term {
    Term { name, about, more: true }
}

/// What the parameter's name ends with is the column's title.
const PID: &[Term] = &[
    term("P", "Proportional gain"),
    term("I", "Integral gain"),
    term("D", "Derivative gain"),
    term("FF", "Feed-forward gain"),
    term("IMAX", "Integrator limit"),
    term("FLTT", "Target filter (Hz)"),
    term("FLTE", "Error filter (Hz)"),
    term("FLTD", "D-term filter (Hz)"),
    term("FILT", "Filter (Hz)"),
    term("SMAX", "Slew rate limit"),
    more("D_FF", "Derivative feed-forward gain"),
    more("PDMX", "PD sum maximum"),
    more("NTF", "Target notch filter index"),
    more("NEF", "Error notch filter index"),
    more("ILMI", "I-term leak minimum"),
];
const ATTITUDE: &[Term] = &[
    term("Angle P", "Angle error to rate gain"),
    term("Max accel", "Acceleration limit"),
    term("Max rate", "Rate limit"),
];

/// A grid: a row per axis or loop, a column per term.
enum Rows {
    None,
    /// What the row's names start with, the newest first.
    Pid(&'static [(&'static str, &'static str)]),
    /// Each cell's names.
    Attitude(&'static [(&'static str, [&'static str; 3])]),
}

/// A section as written here. Names are separated by spaces; `~` stands for what they start with
/// on this kind of vehicle (`on`), `^` for what the waypoint ones started with before.
struct Def {
    id: &'static str,
    /// `~`: on a Copter or Sub, and on a QuadPlane.
    on: [&'static str; 2],
    title: &'static str,
    blurb: &'static str,
    /// After https://ardupilot.org/.
    doc: &'static str,
    rows: Rows,
    /// The first two rows are roll and pitch.
    linked: bool,
    fields: &'static [(&'static str, &'static str)],
    /// And every parameter that starts so.
    starts: &'static [&'static str],
}

impl Def {
    /// What `~` stands for.
    fn kind(&self, vtol: bool) -> &'static str {
        if vtol { self.on[1] } else { self.on[0] }
    }
}

const NONE: Def = Def {
    id: "",
    on: ["", ""],
    title: "",
    blurb: "",
    doc: "",
    rows: Rows::None,
    linked: false,
    fields: &[],
    starts: &[],
};

/// Fixed wing, and a QuadPlane in forward flight.
const PLANE: &[Def] = &[
    Def {
        id: "fw-rate",
        title: "Roll, pitch and yaw rate",
        blurb: "Feed-forward does most of the work: set FF, then I equal to FF, then raise P until it overshoots and back it off, then D in small steps. AUTOTUNE is the recommended way. Changing SCALING_SPEED after a tune needs a new tune.",
        doc: "plane/docs/new-roll-and-pitch-tuning.html",
        rows: Rows::Pid(&[("Roll", "RLL_RATE_ RLL2SRV_"), ("Pitch", "PTCH_RATE_ PTCH2SRV_"), ("Yaw (Acro)", "YAW_RATE_")]),
        fields: &[("Yaw rate controller", "YAW_RATE_ENABLE"), ("Gain scaling speed", "SCALING_SPEED")],
        ..NONE
    },
    Def {
        id: "fw-att",
        title: "Attitude and limits",
        blurb: "How fast the plane reaches the bank and pitch it is asked for, its rate limits, and the bank and pitch limits navigation and TECS stay within.",
        doc: "plane/docs/new-roll-and-pitch-tuning.html",
        fields: &[
            ("Roll time constant", "RLL2SRV_TCONST"),
            ("Roll rate max", "RLL2SRV_RMAX"),
            ("Pitch time constant", "PTCH2SRV_TCONST"),
            ("Pitch rate max up", "PTCH2SRV_RMAX_UP"),
            ("Pitch rate max down", "PTCH2SRV_RMAX_DN"),
            ("Roll compensation", "PTCH2SRV_RLL"),
            ("Bank limit", "ROLL_LIMIT_DEG LIM_ROLL_CD"),
            ("Pitch limit up", "PTCH_LIM_MAX_DEG LIM_PITCH_MAX"),
            ("Pitch limit down", "PTCH_LIM_MIN_DEG LIM_PITCH_MIN"),
            ("Pitch trim", "PTCH_TRIM_DEG TRIM_PITCH_CD"),
            ("Acro roll rate", "ACRO_ROLL_RATE"),
            ("Acro pitch rate", "ACRO_PITCH_RATE"),
            ("Acro yaw rate", "ACRO_YAW_RATE"),
        ],
        ..NONE
    },
    Def {
        id: "fw-yaw",
        title: "Yaw damper and turn coordination",
        blurb: "Raise the damper in 0.05 steps until the tail wags, then halve it. Tune the sideslip integrator only after the damper.",
        doc: "plane/docs/new-roll-and-pitch-tuning.html",
        fields: &[
            ("Yaw damper", "YAW2SRV_DAMP"),
            ("Yaw in turns", "YAW2SRV_RLL"),
            ("Sideslip integrator", "YAW2SRV_INT"),
            ("Sideslip gain", "YAW2SRV_SLIP"),
            ("Integrator limit", "YAW2SRV_IMAX"),
            ("Rudder mix", "KFF_RDDRMIX"),
        ],
        ..NONE
    },
    Def {
        id: "fw-nav",
        title: "Navigation (L1)",
        blurb: "Tune roll and pitch first. A lower NAVL1_PERIOD turns more sharply; if the plane weaves after a turn, raise it by 1 or 2. Keep NAVL1_DAMPING above about 0.6. A starting WP_RADIUS is the plane's turn radius.",
        doc: "plane/docs/navigation-tuning.html",
        fields: &[
            ("L1 period", "NAVL1_PERIOD"),
            ("L1 damping", "NAVL1_DAMPING"),
            ("Crosstrack integrator", "NAVL1_XTRACK_I"),
            ("Loiter bank limit", "NAVL1_LIM_BANK"),
            ("Waypoint radius", "WP_RADIUS"),
            ("Waypoint radius max", "WP_MAX_RADIUS"),
            ("Loiter radius", "WP_LOITER_RAD"),
        ],
        ..NONE
    },
    Def {
        id: "fw-speed",
        title: "Airspeed and throttle",
        blurb: "The limits TECS works within: set them before tuning TECS. AIRSPEED_MAX at least 50 % above AIRSPEED_MIN; AIRSPEED_MIN lets it turn at the bank limit without stalling.",
        doc: "plane/docs/tecs-total-energy-control-system-for-speed-height-tuning-guide.html",
        fields: &[
            ("Cruise airspeed", "AIRSPEED_CRUISE TRIM_ARSPD_CM"),
            ("Airspeed min", "AIRSPEED_MIN ARSPD_FBW_MIN"),
            ("Airspeed max", "AIRSPEED_MAX ARSPD_FBW_MAX"),
            ("Stall airspeed", "AIRSPEED_STALL"),
            ("Cruise throttle", "TRIM_THROTTLE"),
            ("Throttle min", "THR_MIN"),
            ("Throttle max", "THR_MAX"),
            ("Throttle slew rate", "THR_SLEWRATE"),
            ("Throttle to pitch", "KFF_THR2PTCH"),
        ],
        ..NONE
    },
    Def {
        id: "tecs",
        title: "Speed and height (TECS)",
        blurb: "Tune the pitch loop first: TECS can't fix it. If height oscillates, raise TECS_TIME_CONST in steps of 1 (not above 10), then TECS_PTCH_DAMP in 0.1 steps. Set TECS_CLMB_MAX to about 80 % of the measured best climb.",
        doc: "plane/docs/tecs-total-energy-control-system-for-speed-height-tuning-guide.html",
        fields: &[
            ("Time constant", "TECS_TIME_CONST"),
            ("Pitch damping", "TECS_PTCH_DAMP"),
            ("Throttle damping", "TECS_THR_DAMP"),
            ("Integrator gain", "TECS_INTEG_GAIN"),
            ("Speed weight", "TECS_SPDWEIGHT"),
            ("Throttle in turns", "TECS_RLL2THR"),
            ("Climb max", "TECS_CLMB_MAX"),
            ("Sink min", "TECS_SINK_MIN"),
            ("Sink max", "TECS_SINK_MAX"),
            ("Vertical accel", "TECS_VERT_ACC"),
            ("Pitch max", "TECS_PITCH_MAX"),
            ("Pitch min", "TECS_PITCH_MIN"),
            ("Pitch feed-forward", "TECS_PTCH_FF_K"),
            ("Feed-forward speed", "TECS_PTCH_FF_V0"),
            ("Height filter", "TECS_HGT_OMEGA"),
            ("Speed filter", "TECS_SPD_OMEGA"),
            ("Height demand filter", "TECS_HDEM_TCONST"),
            ("Throttle limit slew", "TECS_THR_ERATE"),
            ("Takeoff integrator", "TECS_TKOFF_IGAIN"),
            ("Synthetic airspeed", "TECS_SYNAIRSPEED"),
            ("Options", "TECS_OPTIONS"),
        ],
        ..NONE
    },
    Def {
        id: "tecs-land",
        title: "TECS landing",
        blurb: "TECS on the approach and flare of an automatic landing.",
        doc: "plane/docs/tecs-total-energy-control-system-for-speed-height-tuning-guide.html",
        fields: &[("Flare height", "TECS_FLARE_HGT"), ("Approach sink max", "TECS_APPR_SMAX")],
        starts: &["TECS_LAND_"],
        ..NONE
    },
    Def {
        id: "fw-steer",
        title: "Ground steering",
        blurb: "Steering on the ground (takeoff and landing rolls, taxiing) when ground steering is set up.",
        doc: "plane/docs/new-roll-and-pitch-tuning.html",
        rows: Rows::Pid(&[("Steering", "STEER2SRV_")]),
        fields: &[
            ("Time constant", "STEER2SRV_TCONST"),
            ("Min speed", "STEER2SRV_MINSPD"),
            ("Derate speed", "STEER2SRV_DRTSPD"),
            ("Derate factor", "STEER2SRV_DRTFCT"),
            ("Min wheel angle", "STEER2SRV_DRTMIN"),
        ],
        ..NONE
    },
];

/// Copter and Sub, and the VTOL side of a QuadPlane.
const MULTIROTOR: &[Def] = &[
    Def {
        id: "~mot",
        on: ["MOT_", "Q_M_"],
        title: "Motors and thrust",
        blurb: "Set before the first tuning flight: a thrust curve that isn't linearized can't be tuned well. Don't set the expo above 0.75 without thrust-stand data.",
        doc: "copter/docs/setting-up-for-tuning.html",
        fields: &[
            ("Thrust expo", "~THST_EXPO"),
            ("Hover thrust", "~THST_HOVER"),
            ("Learn hover thrust", "~HOVER_LEARN"),
            ("Spin when armed", "~SPIN_ARM"),
            ("Spin min", "~SPIN_MIN"),
            ("Spin max", "~SPIN_MAX"),
            ("Battery voltage max", "~BAT_VOLT_MAX"),
            ("Battery voltage min", "~BAT_VOLT_MIN"),
        ],
        ..NONE
    },
    Def {
        id: "~rate",
        on: ["ATC_", "Q_A_"],
        title: "Rate controllers (roll, pitch, yaw)",
        blurb: "The inner loops. ArduPilot's order: set up the motors and filters, get a stable hover, set the notch filters, tune roll and pitch by hand (raise D until it oscillates and back off, then P, with I equal to P), then AUTOTUNE, then input shaping. Change values on the ground.",
        doc: "copter/docs/ac_rollpitchtuning.html",
        rows: Rows::Pid(&[("Roll", "~RAT_RLL_"), ("Pitch", "~RAT_PIT_"), ("Yaw", "~RAT_YAW_")]),
        linked: true,
        ..NONE
    },
    Def {
        id: "~att",
        on: ["ATC_", "Q_A_"],
        title: "Attitude and input shaping",
        blurb: "Angle to rate gains, the acceleration and rate limits AUTOTUNE sets, and how stick inputs are smoothed (the feel).",
        doc: "copter/docs/ac_rollpitchtuning.html",
        rows: Rows::Attitude(&[
            ("Roll", ["~ANG_RLL_P", "~ACC_R_MAX ~ACCEL_R_MAX", "~RATE_R_MAX"]),
            ("Pitch", ["~ANG_PIT_P", "~ACC_P_MAX ~ACCEL_P_MAX", "~RATE_P_MAX"]),
            ("Yaw", ["~ANG_YAW_P", "~ACC_Y_MAX ~ACCEL_Y_MAX", "~RATE_Y_MAX"]),
        ]),
        linked: true,
        fields: &[
            ("Input time constant", "~INPUT_TC"),
            ("Angle limit time const", "~ANG_LIM_TC"),
            ("Rate feed-forward", "~RATE_FF_ENAB"),
            ("Lean angle max", "~ANGLE_MAX ANGLE_MAX Q_ANGLE_MAX"),
            ("Angle boost", "~ANGLE_BOOST"),
            ("Yaw target slew rate", "~RATE_WPY_MAX"),
            ("Yaw slew rate", "~SLEW_YAW"),
            ("Throttle mix min", "~THR_MIX_MIN"),
            ("Throttle mix max", "~THR_MIX_MAX"),
            ("Throttle mix manual", "~THR_MIX_MAN"),
            ("Throttle gain boost", "~THR_G_BOOST"),
            ("Landed roll gain ×", "~LAND_R_MULT"),
            ("Landed pitch gain ×", "~LAND_P_MULT"),
            ("Landed yaw gain ×", "~LAND_Y_MULT"),
            ("Hover roll trim", "~HOVR_ROL_TRM"),
            ("Piro compensation", "~PIRO_COMP"),
        ],
        ..NONE
    },
    Def {
        id: "~pos",
        on: ["PSC_", "Q_P_"],
        title: "Position controller",
        blurb: "Position error to velocity, velocity to acceleration, and (vertical) acceleration to throttle. Usually needs little tuning once roll and pitch are tuned. Keep the vertical acceleration P : I at 1 : 2.",
        doc: "copter/docs/tuning-process-instructions.html",
        rows: Rows::Pid(&[
            ("Horizontal position", "~NE_POS_ ~POSXY_"),
            ("Horizontal velocity", "~NE_VEL_ ~VELXY_"),
            ("Vertical position", "~D_POS_ ~POSZ_"),
            ("Vertical velocity", "~D_VEL_ ~VELZ_"),
            ("Vertical accel", "~D_ACC_ ~ACCZ_"),
        ]),
        fields: &[
            ("Horizontal jerk", "~NE_JERK ~JERK_XY"),
            ("Vertical jerk", "~D_JERK ~JERK_Z"),
            ("Lean angle max", "~ANGLE_MAX"),
            ("Accel filter", "~ACC_XY_FILT"),
        ],
        ..NONE
    },
    Def {
        id: "~nav",
        on: ["WP_", "Q_WP_"],
        title: "Waypoint navigation",
        blurb: "Speeds, accelerations and corners in Auto, Guided and RTL.",
        doc: "copter/docs/tuning-process-instructions.html",
        fields: &[
            ("Horizontal speed", "~SPD ^SPEED"),
            ("Climb speed", "~SPD_UP ^SPEED_UP"),
            ("Descent speed", "~SPD_DN ^SPEED_DN"),
            ("Horizontal accel", "~ACC ^ACCEL"),
            ("Vertical accel", "~ACC_Z ^ACCEL_Z"),
            ("Corner accel", "~ACC_CNR ^ACCEL_C"),
            ("Jerk", "~JERK ^JERK"),
            ("Waypoint radius", "~RADIUS_M ^RADIUS"),
            ("Terrain margin", "~TER_MARGIN ^TER_MARGIN"),
        ],
        ..NONE
    },
    Def {
        id: "~loit",
        on: ["LOIT_", "Q_LOIT_"],
        title: "Loiter",
        blurb: "How Loiter answers the sticks: speed, acceleration, lean and braking.",
        doc: "copter/docs/tuning-process-instructions.html",
        fields: &[
            ("Speed", "~SPEED_MS ~SPEED"),
            ("Accel max", "~ACC_MAX_M ~ACC_MAX"),
            ("Lean angle max", "~ANG_MAX"),
            ("Brake accel", "~BRK_ACC_M ~BRK_ACCEL"),
            ("Brake jerk", "~BRK_JRK_M ~BRK_JERK"),
            ("Brake delay", "~BRK_DELAY"),
            ("Options", "~OPTIONS"),
        ],
        ..NONE
    },
];

const PILOT: &[Def] = &[Def {
    id: "pilot",
    title: "Pilot feel",
    blurb: "How the sticks map to rates and climb speeds (input shaping), in the stabilized modes and Acro.",
    doc: "copter/docs/tuning-process-instructions.html",
    fields: &[
        ("Yaw rate", "PILOT_Y_RATE"),
        ("Yaw expo", "PILOT_Y_EXPO"),
        ("Yaw time constant", "PILOT_Y_RATE_TC"),
        ("Climb speed", "PILOT_SPD_UP PILOT_SPEED_UP"),
        ("Descent speed", "PILOT_SPD_DN PILOT_SPEED_DN"),
        ("Vertical accel", "PILOT_ACC_Z PILOT_ACCEL_Z"),
        ("Throttle filter", "PILOT_THR_FILT"),
        ("Acro roll/pitch rate", "ACRO_RP_RATE ACRO_RP_P"),
        ("Acro roll/pitch expo", "ACRO_RP_EXPO"),
        ("Acro r/p time const", "ACRO_RP_RATE_TC"),
        ("Acro yaw rate", "ACRO_Y_RATE ACRO_YAW_P"),
        ("Acro yaw expo", "ACRO_Y_EXPO"),
        ("Acro yaw time const", "ACRO_Y_RATE_TC"),
        ("Acro trainer", "ACRO_TRAINER"),
    ],
    ..NONE
}];

const ROVER: &[Def] = &[
    Def {
        id: "rover-rate",
        title: "Speed and steering rate",
        blurb: "Learn the cruise speed first. Speed: P (most important), then I (lower than P), D can stay 0, leave FF at 0. Steering rate: FF first (the most important), then P about 20 % of FF and I about P, both below FF; D normally 0.",
        doc: "rover/docs/rover-tuning-process.html",
        rows: Rows::Pid(&[
            ("Speed (throttle)", "ATC_SPEED_"),
            ("Steering rate", "ATC_STR_RAT_"),
            ("Balance (pitch)", "ATC_BAL_"),
            ("Sail", "ATC_SAIL_"),
        ]),
        ..NONE
    },
    Def {
        id: "rover-limits",
        title: "Speed, turn rate and acceleration",
        blurb: "Set ACRO_TURN_RATE to about the vehicle's top turn rate, and ATC_STR_RAT_MAX to the same. Set the acceleration limits to what the vehicle can do.",
        doc: "rover/docs/rover-tuning-steering-rate.html",
        fields: &[
            ("Cruise speed", "CRUISE_SPEED"),
            ("Cruise throttle", "CRUISE_THROTTLE"),
            ("Acro turn rate", "ACRO_TURN_RATE"),
            ("Turn rate max", "ATC_STR_RAT_MAX"),
            ("Turn accel max", "ATC_STR_ACC_MAX"),
            ("Turn decel max", "ATC_STR_DEC_MAX"),
            ("Steering angle P", "ATC_STR_ANG_P"),
            ("Accel max", "ATC_ACCEL_MAX"),
            ("Decel max", "ATC_DECEL_MAX"),
            ("Turn lateral g max", "ATC_TURN_MAX_G"),
            ("Brake", "ATC_BRAKE"),
            ("Stop speed", "ATC_STOP_SPEED"),
            ("Throttle slew rate", "MOT_SLEWRATE"),
            ("Pilot steering", "PILOT_STEER_TYPE"),
        ],
        ..NONE
    },
    Def {
        id: "rover-nav",
        title: "Navigation",
        blurb: "Tune speed and steering first. PSC_VEL_I 0, then 20 % of P; raise PSC_VEL_P until corners track without oscillating on the straights; PSC_VEL_D at most 10 % of P. Leave PSC_POS_P at 0.2, PSC_VEL_FF at 0 and PSC_VEL_IMAX at 1.",
        doc: "rover/docs/rover-tuning-navigation.html",
        rows: Rows::Pid(&[("Position", "PSC_POS_"), ("Velocity", "PSC_VEL_")]),
        fields: &[
            ("Waypoint speed", "WP_SPEED"),
            ("Waypoint speed min", "WP_SPEED_MIN"),
            ("Waypoint radius", "WP_RADIUS"),
            ("Turn radius", "TURN_RADIUS"),
            ("Accel", "WP_ACCEL"),
            ("Jerk", "WP_JERK"),
            ("Overshoot", "WP_OVERSHOOT"),
            ("Pivot angle", "WP_PIVOT_ANGLE"),
            ("Pivot rate", "WP_PIVOT_RATE"),
            ("Pivot delay", "WP_PIVOT_DELAY"),
            ("RTL speed", "RTL_SPEED"),
            ("L1 period", "NAVL1_PERIOD"),
            ("L1 damping", "NAVL1_DAMPING"),
            ("Crosstrack integrator", "NAVL1_XTRACK_I"),
            ("Loiter type", "LOIT_TYPE"),
            ("Loiter radius", "LOIT_RADIUS"),
            ("Loiter speed gain", "LOIT_SPEED_GAIN"),
        ],
        ..NONE
    },
    Def {
        id: "sail",
        title: "Sailboat",
        blurb: "Sail angles, heel and tacking.",
        doc: "rover/docs/sailboat-home.html",
        starts: &["SAIL_"],
        ..NONE
    },
];

/// On every vehicle, last.
const COMMON: &[Def] = &[
    Def {
        id: "autotune",
        title: "Autotune",
        blurb: "What AUTOTUNE tunes and how hard. QuadPlane: QUICKTUNE is now recommended over QAUTOTUNE.",
        doc: "copter/docs/autotune.html",
        starts: &["AUTOTUNE_", "Q_AUTOTUNE_"],
        ..NONE
    },
    Def {
        id: "filters",
        title: "Sensor filters",
        blurb: "Gyro and accelerometer low-pass filters: smaller props allow a higher gyro filter. The rate filters (FLTT, FLTD) start at half the gyro filter.",
        doc: "copter/docs/setting-up-for-tuning.html",
        fields: &[("Gyro filter", "INS_GYRO_FILTER"), ("Accel filter", "INS_ACCEL_FILTER")],
        ..NONE
    },
];

const QUADPLANE_GUIDE: &str = "plane/docs/quadplane-vtol-tuning-process.html";

pub struct Grid {
    pub columns: Vec<&'static Term>,
    /// A row's title, and per column its parameter (None: this loop lacks the term).
    pub rows: Vec<(&'static str, Vec<Option<String>>)>,
    /// The first two rows are roll and pitch.
    pub linked: bool,
}

/// A section as this vehicle has it: only the columns, rows and fields with a parameter.
pub struct Section {
    /// Saved: never change one.
    pub id: String,
    pub title: String,
    pub blurb: &'static str,
    pub doc: String,
    pub grid: Option<Grid>,
    /// Labels (empty: as documented) and parameters.
    pub fields: Vec<(&'static str, String)>,
}

/// The names of a `Def`, written out for this vehicle.
fn names(d: &Def, vtol: bool, text: &str) -> Vec<String> {
    let old = if vtol { "Q_WP_" } else { "WPNAV_" };
    let full = |n: &str| n.replace('~', d.kind(vtol)).replace('^', old);
    text.split(' ').filter(|n| !n.is_empty()).map(full).collect()
}

fn grid(d: &Def, vtol: bool, has: &HashSet<&str>) -> Option<Grid> {
    let first = |names: Vec<String>| names.into_iter().find(|n| has.contains(n.as_str()));
    let (terms, all): (_, Vec<(_, Vec<_>)>) = match d.rows {
        Rows::None => return None,
        Rows::Pid(rows) => {
            let cell = |starts: &str, t: &Term| first(names(d, vtol, starts).into_iter().map(|s| s + t.name).collect());
            let row = |r: &(&'static str, &str)| (r.0, PID.iter().map(|t| cell(r.1, t)).collect());
            (PID, rows.iter().map(row).collect())
        }
        Rows::Attitude(rows) => {
            let row = |r: &(&'static str, [&str; 3])| (r.0, r.1.iter().map(|n| first(names(d, vtol, n))).collect());
            (ATTITUDE, rows.iter().map(row).collect())
        }
    };
    let any = |r: &(&str, Vec<Option<String>>)| r.1.iter().any(Option::is_some);
    let linked = d.linked && all.iter().take(2).all(any);
    let rows: Vec<_> = all.into_iter().filter(any).collect();
    let used: Vec<bool> = (0..terms.len()).map(|c| rows.iter().any(|r| r.1.get(c).is_some_and(Option::is_some))).collect();
    let kept = |cells: Vec<Option<String>>| cells.into_iter().zip(&used).filter(|c| *c.1).map(|c| c.0).collect();
    let rows: Vec<_> = rows.into_iter().map(|(title, cells)| (title, kept(cells))).collect();
    let columns = terms.iter().zip(&used).filter(|c| *c.1).map(|c| c.0).collect();
    (!rows.is_empty()).then_some(Grid { columns, rows, linked })
}

fn section(d: &Def, vtol: bool, has: &HashSet<&str>) -> Option<Section> {
    let grid = grid(d, vtol, has);
    // What is in the grid, or listed already, isn't shown again.
    let mut shown: HashSet<String> = grid.iter().flat_map(|g| &g.rows).flat_map(|r| r.1.iter().flatten().cloned()).collect();
    let mut fields = Vec::new();
    for (label, all) in d.fields {
        for n in names(d, vtol, all) {
            if has.contains(n.as_str()) && shown.insert(n.clone()) {
                fields.push((*label, n));
            }
        }
    }
    for start in d.starts {
        let more: BTreeSet<&str> = has.iter().copied().filter(|n| n.starts_with(start)).collect();
        for n in more {
            if shown.insert(n.into()) {
                fields.push(("", n.into()));
            }
        }
    }
    (grid.is_some() || !fields.is_empty()).then(|| Section {
        id: d.id.replace('~', d.kind(vtol)),
        title: if vtol { format!("VTOL {}", d.title) } else { d.title.into() },
        blurb: d.blurb,
        doc: format!("https://ardupilot.org/{}", if vtol { QUADPLANE_GUIDE } else { d.doc }),
        grid,
        fields,
    })
}

/// The tuning sections of a list of parameters.
pub fn sections<'a>(list: impl Iterator<Item = &'a str>) -> Vec<Section> {
    let has: HashSet<&str> = list.collect();
    // Any one parameter that only this kind of vehicle has will do: a file may lack any single one.
    let kind = |starts: &[&str]| has.iter().any(|n| starts.iter().any(|s| n.starts_with(s)));
    let kinds = [
        (kind(&["TECS_", "RLL2SRV_", "PTCH2SRV_", "RLL_RATE_", "PTCH_RATE_"]), PLANE, false),
        (kind(&["Q_A_"]), MULTIROTOR, true),
        (kind(&["ATC_RAT_RLL_", "ATC_RAT_PIT_", "ATC_RAT_YAW_", "ATC_ANG_"]), MULTIROTOR, false),
        (kind(&["ATC_RAT_RLL_", "ATC_RAT_PIT_", "ATC_RAT_YAW_", "ATC_ANG_"]), PILOT, false),
        (kind(&["ATC_STR_", "ATC_SPEED_"]), ROVER, false),
        (true, COMMON, false),
    ];
    let defs = kinds.iter().filter(|k| k.0).flat_map(|k| k.1.iter().map(|d| (d, k.2)));
    defs.filter_map(|(d, vtol)| section(d, vtol, &has)).collect()
}

/// "Roll and pitch together": each roll parameter's pitch twin, and back.
pub fn twins(sections: &[Section]) -> HashMap<&str, &str> {
    let mut out = HashMap::new();
    for g in sections.iter().filter_map(|s| s.grid.as_ref()).filter(|g| g.linked) {
        let [roll, pitch, ..] = &g.rows[..] else { continue };
        for (r, p) in roll.1.iter().zip(&pitch.1) {
            if let (Some(r), Some(p)) = (r, p) {
                out.insert(r.as_str(), p.as_str());
                out.insert(p.as_str(), r.as_str());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(names: &str) -> Vec<Section> {
        sections(names.split(' '))
    }

    #[test]
    fn only_what_the_vehicle_has() {
        let all = of("RLL_RATE_P RLL_RATE_D_FF PTCH_RATE_P PTCH_RATE_FF LIM_ROLL_CD TECS_LAND_SPDWGT INS_GYRO_FILTER");
        let ids: Vec<&str> = all.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["fw-rate", "fw-att", "tecs-land", "filters"]);
        let g = all[0].grid.as_ref().unwrap();
        let columns: Vec<_> = g.columns.iter().map(|t| (t.name, t.more)).collect();
        assert_eq!(columns, [("P", false), ("FF", false), ("D_FF", true)]);
        assert_eq!(g.rows[0], ("Roll", vec![Some("RLL_RATE_P".into()), None, Some("RLL_RATE_D_FF".into())]));
        assert_eq!(all[1].fields, [("Bank limit", "LIM_ROLL_CD".to_string())]);
        assert_eq!(all[2].fields, [("", "TECS_LAND_SPDWGT".to_string())]);
    }

    #[test]
    fn a_quadplane_has_both_sides() {
        let all = of("TECS_TIME_CONST Q_A_RAT_RLL_P Q_A_RAT_PIT_P Q_M_THST_EXPO Q_WP_SPEED Q_ANGLE_MAX Q_P_POSXY_P");
        let ids: Vec<&str> = all.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["tecs", "Q_M_mot", "Q_A_rate", "Q_A_att", "Q_P_pos", "Q_WP_nav"]);
        assert_eq!(all[1].title, "VTOL Motors and thrust");
        assert!(all[1].doc.ends_with(QUADPLANE_GUIDE));
        let twins = twins(&all);
        assert_eq!((twins["Q_A_RAT_RLL_P"], twins["Q_A_RAT_PIT_P"]), ("Q_A_RAT_PIT_P", "Q_A_RAT_RLL_P"));
    }

    #[test]
    fn new_and_old_names_of_a_copter() {
        let new = of("ATC_RAT_RLL_P WP_SPD PSC_NE_POS_P PILOT_SPD_UP");
        let old = of("ATC_RAT_RLL_P WPNAV_SPEED PSC_POSXY_P PILOT_SPEED_UP");
        let ids = |s: &[Section]| s.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&new), ["ATC_rate", "PSC_pos", "WP_nav", "pilot"]);
        assert_eq!(ids(&new), ids(&old));
        assert_eq!(old[2].fields, [("Horizontal speed", "WPNAV_SPEED".to_string())]);
    }
}
