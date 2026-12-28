//! VEHICLE > Tuning, the logic (src/vehicle/tuningLayout.ts): which tuning parameters this vehicle
//! has and how they are laid out. Built from the parameters there are, not the vehicle's type: each
//! release renames some (Copter 4.7: PSC_POSXY_P is PSC_NE_POS_P; Plane 4.5: LIM_ROLL_CD is
//! ROLL_LIMIT_DEG), so every setting lists its new and old names and those the vehicle has are
//! shown. Names checked against ArduPilot's published parameter dictionaries (Plane 4.1.7-4.7.1,
//! Copter 4.4.4-4.7.1, Rover 4.1.5 and 4.7.1, Sub).
//!
//! The sections' order and notes follow ArduPilot's tuning guides, linked from each.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::{BTreeSet, HashMap, HashSet};

/// A term of a PID controller: a column.
pub struct Term {
    pub name: &'static str,
    /// The column's title, where it isn't the name.
    title: Option<Msg>,
    pub about: Msg,
    /// Shown only with "More PID terms".
    pub more: bool,
}

impl Term {
    /// Over its column.
    pub fn title(&self) -> &'static str {
        self.title.map_or(self.name, Msg::tr)
    }
}

const fn term(name: &'static str, about: Msg) -> Term {
    Term {
        name,
        title: None,
        about,
        more: false,
    }
}

const fn more(name: &'static str, about: Msg) -> Term {
    Term {
        name,
        title: None,
        about,
        more: true,
    }
}

const fn titled(title: Msg, about: Msg) -> Term {
    Term {
        name: "",
        title: Some(title),
        about,
        more: false,
    }
}

/// What the parameter's name ends with is the column's title.
const PID: &[Term] = &[
    term("P", msg!("Proportional gain")),
    term("I", msg!("Integral gain")),
    term("D", msg!("Derivative gain")),
    term("FF", msg!("Feed-forward gain")),
    term("IMAX", msg!("Integrator limit")),
    term("FLTT", msg!("Target filter (Hz)")),
    term("FLTE", msg!("Error filter (Hz)")),
    term("FLTD", msg!("D-term filter (Hz)")),
    term("FILT", msg!("Filter (Hz)")),
    term("SMAX", msg!("Slew rate limit")),
    more("D_FF", msg!("Derivative feed-forward gain")),
    more("PDMX", msg!("PD sum maximum")),
    more("NTF", msg!("Target notch filter index")),
    more("NEF", msg!("Error notch filter index")),
    more("ILMI", msg!("I-term leak minimum")),
];
const ATTITUDE: &[Term] = &[
    titled(msg!("Angle P"), msg!("Angle error to rate gain")),
    titled(msg!("Max accel"), msg!("Acceleration limit")),
    titled(msg!("Max rate"), msg!("Rate limit")),
];

/// A grid: a row per axis or loop, a column per term.
enum Rows {
    None,
    /// What the row's names start with, the newest first.
    Pid(&'static [(Msg, &'static str)]),
    /// Each cell's names.
    Attitude(&'static [(Msg, [&'static str; 3])]),
}

/// A section as written here. Names are separated by spaces; `~` stands for what they start with
/// on this kind of vehicle (`on`), `^` for what the waypoint ones started with before.
struct Def {
    id: &'static str,
    /// `~`: on a Copter or Sub, and on a QuadPlane.
    on: [&'static str; 2],
    title: Msg,
    blurb: Msg,
    /// After https://ardupilot.org/.
    doc: &'static str,
    rows: Rows,
    /// The first two rows are roll and pitch.
    linked: bool,
    fields: &'static [(Msg, &'static str)],
    /// And every parameter that starts so.
    starts: &'static [&'static str],
}

impl Def {
    /// What `~` stands for.
    fn kind(&self, vtol: bool) -> &'static str {
        if vtol { self.on[1] } else { self.on[0] }
    }
}

const EMPTY: Msg = Msg::as_is("");

const NONE: Def = Def {
    id: "",
    on: ["", ""],
    title: EMPTY,
    blurb: EMPTY,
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
        title: msg!("Roll, pitch and yaw rate"),
        blurb: msg!(
            "Feed-forward does most of the work: set FF, then I equal to FF, then raise P until it overshoots and back it off, then D in small steps. AUTOTUNE is the recommended way. Changing SCALING_SPEED after a tune needs a new tune."
        ),
        doc: "plane/docs/new-roll-and-pitch-tuning.html",
        rows: Rows::Pid(&[
            (msg!("tuning grid row: roll axis" => "Roll"), "RLL_RATE_ RLL2SRV_"),
            (msg!("tuning grid row: pitch axis" => "Pitch"), "PTCH_RATE_ PTCH2SRV_"),
            (msg!("Yaw (Acro)"), "YAW_RATE_"),
        ]),
        fields: &[(msg!("Yaw rate controller"), "YAW_RATE_ENABLE"), (msg!("Gain scaling speed"), "SCALING_SPEED")],
        ..NONE
    },
    Def {
        id: "fw-att",
        title: msg!("Attitude and limits"),
        blurb: msg!(
            "How fast the plane reaches the bank and pitch it is asked for, its rate limits, and the bank and pitch limits navigation and TECS stay within."
        ),
        doc: "plane/docs/new-roll-and-pitch-tuning.html",
        fields: &[
            (msg!("Roll time constant"), "RLL2SRV_TCONST"),
            (msg!("Roll rate max"), "RLL2SRV_RMAX"),
            (msg!("Pitch time constant"), "PTCH2SRV_TCONST"),
            (msg!("Pitch rate max up"), "PTCH2SRV_RMAX_UP"),
            (msg!("Pitch rate max down"), "PTCH2SRV_RMAX_DN"),
            (msg!("Roll compensation"), "PTCH2SRV_RLL"),
            (msg!("Bank limit"), "ROLL_LIMIT_DEG LIM_ROLL_CD"),
            (msg!("Pitch limit up"), "PTCH_LIM_MAX_DEG LIM_PITCH_MAX"),
            (msg!("Pitch limit down"), "PTCH_LIM_MIN_DEG LIM_PITCH_MIN"),
            (msg!("Pitch trim"), "PTCH_TRIM_DEG TRIM_PITCH_CD"),
            (msg!("Acro roll rate"), "ACRO_ROLL_RATE"),
            (msg!("Acro pitch rate"), "ACRO_PITCH_RATE"),
            (msg!("Acro yaw rate"), "ACRO_YAW_RATE"),
        ],
        ..NONE
    },
    Def {
        id: "fw-yaw",
        title: msg!("Yaw damper and turn coordination"),
        blurb: msg!("Raise the damper in 0.05 steps until the tail wags, then halve it. Tune the sideslip integrator only after the damper."),
        doc: "plane/docs/new-roll-and-pitch-tuning.html",
        fields: &[
            (msg!("Yaw damper"), "YAW2SRV_DAMP"),
            (msg!("Yaw in turns"), "YAW2SRV_RLL"),
            (msg!("Sideslip integrator"), "YAW2SRV_INT"),
            (msg!("Sideslip gain"), "YAW2SRV_SLIP"),
            (msg!("Integrator limit"), "YAW2SRV_IMAX"),
            (msg!("Rudder mix"), "KFF_RDDRMIX"),
        ],
        ..NONE
    },
    Def {
        id: "fw-nav",
        title: msg!("Navigation (L1)"),
        blurb: msg!(
            "Tune roll and pitch first. A lower NAVL1_PERIOD turns more sharply; if the plane weaves after a turn, raise it by 1 or 2. Keep NAVL1_DAMPING above about 0.6. A starting WP_RADIUS is the plane's turn radius."
        ),
        doc: "plane/docs/navigation-tuning.html",
        fields: &[
            (msg!("L1 period"), "NAVL1_PERIOD"),
            (msg!("L1 damping"), "NAVL1_DAMPING"),
            (msg!("Crosstrack integrator"), "NAVL1_XTRACK_I"),
            (msg!("Loiter bank limit"), "NAVL1_LIM_BANK"),
            (msg!("Waypoint radius"), "WP_RADIUS"),
            (msg!("Waypoint radius max"), "WP_MAX_RADIUS"),
            (msg!("Loiter radius"), "WP_LOITER_RAD"),
        ],
        ..NONE
    },
    Def {
        id: "fw-speed",
        title: msg!("Airspeed and throttle"),
        blurb: msg!(
            "The limits TECS works within: set them before tuning TECS. AIRSPEED_MAX at least 50 % above AIRSPEED_MIN; AIRSPEED_MIN lets it turn at the bank limit without stalling."
        ),
        doc: "plane/docs/tecs-total-energy-control-system-for-speed-height-tuning-guide.html",
        fields: &[
            (msg!("Cruise airspeed"), "AIRSPEED_CRUISE TRIM_ARSPD_CM"),
            (msg!("Airspeed min"), "AIRSPEED_MIN ARSPD_FBW_MIN"),
            (msg!("Airspeed max"), "AIRSPEED_MAX ARSPD_FBW_MAX"),
            (msg!("Stall airspeed"), "AIRSPEED_STALL"),
            (msg!("Cruise throttle"), "TRIM_THROTTLE"),
            (msg!("Throttle min"), "THR_MIN"),
            (msg!("Throttle max"), "THR_MAX"),
            (msg!("Throttle slew rate"), "THR_SLEWRATE"),
            (msg!("Throttle to pitch"), "KFF_THR2PTCH"),
        ],
        ..NONE
    },
    Def {
        id: "tecs",
        title: msg!("Speed and height (TECS)"),
        blurb: msg!(
            "Tune the pitch loop first: TECS can't fix it. If height oscillates, raise TECS_TIME_CONST in steps of 1 (not above 10), then TECS_PTCH_DAMP in 0.1 steps. Set TECS_CLMB_MAX to about 80 % of the measured best climb."
        ),
        doc: "plane/docs/tecs-total-energy-control-system-for-speed-height-tuning-guide.html",
        fields: &[
            (msg!("Time constant"), "TECS_TIME_CONST"),
            (msg!("Pitch damping"), "TECS_PTCH_DAMP"),
            (msg!("Throttle damping"), "TECS_THR_DAMP"),
            (msg!("Integrator gain"), "TECS_INTEG_GAIN"),
            (msg!("Speed weight"), "TECS_SPDWEIGHT"),
            (msg!("Throttle in turns"), "TECS_RLL2THR"),
            (msg!("Climb max"), "TECS_CLMB_MAX"),
            (msg!("Sink min"), "TECS_SINK_MIN"),
            (msg!("Sink max"), "TECS_SINK_MAX"),
            (msg!("Vertical accel"), "TECS_VERT_ACC"),
            (msg!("Pitch max"), "TECS_PITCH_MAX"),
            (msg!("Pitch min"), "TECS_PITCH_MIN"),
            (msg!("Pitch feed-forward"), "TECS_PTCH_FF_K"),
            (msg!("Feed-forward speed"), "TECS_PTCH_FF_V0"),
            (msg!("Height filter"), "TECS_HGT_OMEGA"),
            (msg!("Speed filter"), "TECS_SPD_OMEGA"),
            (msg!("Height demand filter"), "TECS_HDEM_TCONST"),
            (msg!("Throttle limit slew"), "TECS_THR_ERATE"),
            (msg!("Takeoff integrator"), "TECS_TKOFF_IGAIN"),
            (msg!("Synthetic airspeed"), "TECS_SYNAIRSPEED"),
            (msg!("tuning field: option bits" => "Options"), "TECS_OPTIONS"),
        ],
        ..NONE
    },
    Def {
        id: "tecs-land",
        title: msg!("TECS landing"),
        blurb: msg!("TECS on the approach and flare of an automatic landing."),
        doc: "plane/docs/tecs-total-energy-control-system-for-speed-height-tuning-guide.html",
        fields: &[(msg!("Flare height"), "TECS_FLARE_HGT"), (msg!("Approach sink max"), "TECS_APPR_SMAX")],
        starts: &["TECS_LAND_"],
        ..NONE
    },
    Def {
        id: "fw-steer",
        title: msg!("Ground steering"),
        blurb: msg!("Steering on the ground (takeoff and landing rolls, taxiing) when ground steering is set up."),
        doc: "plane/docs/new-roll-and-pitch-tuning.html",
        rows: Rows::Pid(&[(msg!("tuning grid row: ground steering" => "Steering"), "STEER2SRV_")]),
        fields: &[
            (msg!("Time constant"), "STEER2SRV_TCONST"),
            (msg!("Min speed"), "STEER2SRV_MINSPD"),
            (msg!("Derate speed"), "STEER2SRV_DRTSPD"),
            (msg!("Derate factor"), "STEER2SRV_DRTFCT"),
            (msg!("Min wheel angle"), "STEER2SRV_DRTMIN"),
        ],
        ..NONE
    },
];

/// Copter and Sub, and the VTOL side of a QuadPlane.
const MULTIROTOR: &[Def] = &[
    Def {
        id: "~mot",
        on: ["MOT_", "Q_M_"],
        title: msg!("Motors and thrust"),
        blurb: msg!(
            "Set before the first tuning flight: a thrust curve that isn't linearized can't be tuned well. Don't set the expo above 0.75 without thrust-stand data."
        ),
        doc: "copter/docs/setting-up-for-tuning.html",
        fields: &[
            (msg!("Thrust expo"), "~THST_EXPO"),
            (msg!("Hover thrust"), "~THST_HOVER"),
            (msg!("Learn hover thrust"), "~HOVER_LEARN"),
            (msg!("Spin when armed"), "~SPIN_ARM"),
            (msg!("Spin min"), "~SPIN_MIN"),
            (msg!("Spin max"), "~SPIN_MAX"),
            (msg!("Battery voltage max"), "~BAT_VOLT_MAX"),
            (msg!("Battery voltage min"), "~BAT_VOLT_MIN"),
        ],
        ..NONE
    },
    Def {
        id: "~rate",
        on: ["ATC_", "Q_A_"],
        title: msg!("Rate controllers (roll, pitch, yaw)"),
        blurb: msg!(
            "The inner loops. ArduPilot's order: set up the motors and filters, get a stable hover, set the notch filters, tune roll and pitch by hand (raise D until it oscillates and back off, then P, with I equal to P), then AUTOTUNE, then input shaping. Change values on the ground."
        ),
        doc: "copter/docs/ac_rollpitchtuning.html",
        rows: Rows::Pid(&[
            (msg!("tuning grid row: roll axis" => "Roll"), "~RAT_RLL_"),
            (msg!("tuning grid row: pitch axis" => "Pitch"), "~RAT_PIT_"),
            (msg!("tuning grid row: yaw axis" => "Yaw"), "~RAT_YAW_"),
        ]),
        linked: true,
        ..NONE
    },
    Def {
        id: "~att",
        on: ["ATC_", "Q_A_"],
        title: msg!("Attitude and input shaping"),
        blurb: msg!("Angle to rate gains, the acceleration and rate limits AUTOTUNE sets, and how stick inputs are smoothed (the feel)."),
        doc: "copter/docs/ac_rollpitchtuning.html",
        rows: Rows::Attitude(&[
            (
                msg!("tuning grid row: roll axis" => "Roll"),
                ["~ANG_RLL_P", "~ACC_R_MAX ~ACCEL_R_MAX", "~RATE_R_MAX"],
            ),
            (
                msg!("tuning grid row: pitch axis" => "Pitch"),
                ["~ANG_PIT_P", "~ACC_P_MAX ~ACCEL_P_MAX", "~RATE_P_MAX"],
            ),
            (
                msg!("tuning grid row: yaw axis" => "Yaw"),
                ["~ANG_YAW_P", "~ACC_Y_MAX ~ACCEL_Y_MAX", "~RATE_Y_MAX"],
            ),
        ]),
        linked: true,
        fields: &[
            (msg!("Input time constant"), "~INPUT_TC"),
            (msg!("Angle limit time const"), "~ANG_LIM_TC"),
            (msg!("Rate feed-forward"), "~RATE_FF_ENAB"),
            (msg!("Lean angle max"), "~ANGLE_MAX ANGLE_MAX Q_ANGLE_MAX"),
            (msg!("Angle boost"), "~ANGLE_BOOST"),
            (msg!("Yaw target slew rate"), "~RATE_WPY_MAX"),
            (msg!("Yaw slew rate"), "~SLEW_YAW"),
            (msg!("Throttle mix min"), "~THR_MIX_MIN"),
            (msg!("Throttle mix max"), "~THR_MIX_MAX"),
            (msg!("Throttle mix manual"), "~THR_MIX_MAN"),
            (msg!("Throttle gain boost"), "~THR_G_BOOST"),
            (msg!("Landed roll gain ×"), "~LAND_R_MULT"),
            (msg!("Landed pitch gain ×"), "~LAND_P_MULT"),
            (msg!("Landed yaw gain ×"), "~LAND_Y_MULT"),
            (msg!("Hover roll trim"), "~HOVR_ROL_TRM"),
            (msg!("Piro compensation"), "~PIRO_COMP"),
        ],
        ..NONE
    },
    Def {
        id: "~pos",
        on: ["PSC_", "Q_P_"],
        title: msg!("Position controller"),
        blurb: msg!(
            "Position error to velocity, velocity to acceleration, and (vertical) acceleration to throttle. Usually needs little tuning once roll and pitch are tuned. Keep the vertical acceleration P : I at 1 : 2."
        ),
        doc: "copter/docs/tuning-process-instructions.html",
        rows: Rows::Pid(&[
            (msg!("Horizontal position"), "~NE_POS_ ~POSXY_"),
            (msg!("Horizontal velocity"), "~NE_VEL_ ~VELXY_"),
            (msg!("Vertical position"), "~D_POS_ ~POSZ_"),
            (msg!("Vertical velocity"), "~D_VEL_ ~VELZ_"),
            (msg!("Vertical accel"), "~D_ACC_ ~ACCZ_"),
        ]),
        fields: &[
            (msg!("Horizontal jerk"), "~NE_JERK ~JERK_XY"),
            (msg!("Vertical jerk"), "~D_JERK ~JERK_Z"),
            (msg!("Lean angle max"), "~ANGLE_MAX"),
            (msg!("Accel filter"), "~ACC_XY_FILT"),
        ],
        ..NONE
    },
    Def {
        id: "~nav",
        on: ["WP_", "Q_WP_"],
        title: msg!("Waypoint navigation"),
        blurb: msg!("Speeds, accelerations and corners in Auto, Guided and RTL."),
        doc: "copter/docs/tuning-process-instructions.html",
        fields: &[
            (msg!("Horizontal speed"), "~SPD ^SPEED"),
            (msg!("Climb speed"), "~SPD_UP ^SPEED_UP"),
            (msg!("Descent speed"), "~SPD_DN ^SPEED_DN"),
            (msg!("Horizontal accel"), "~ACC ^ACCEL"),
            (msg!("Vertical accel"), "~ACC_Z ^ACCEL_Z"),
            (msg!("Corner accel"), "~ACC_CNR ^ACCEL_C"),
            (msg!("tuning field: jerk limit" => "Jerk"), "~JERK ^JERK"),
            (msg!("Waypoint radius"), "~RADIUS_M ^RADIUS"),
            (msg!("Terrain margin"), "~TER_MARGIN ^TER_MARGIN"),
        ],
        ..NONE
    },
    Def {
        id: "~loit",
        on: ["LOIT_", "Q_LOIT_"],
        title: msg!("tuning section: loiter mode" => "Loiter"),
        blurb: msg!("How Loiter answers the sticks: speed, acceleration, lean and braking."),
        doc: "copter/docs/tuning-process-instructions.html",
        fields: &[
            (msg!("tuning field: speed" => "Speed"), "~SPEED_MS ~SPEED"),
            (msg!("Accel max"), "~ACC_MAX_M ~ACC_MAX"),
            (msg!("Lean angle max"), "~ANG_MAX"),
            (msg!("Brake accel"), "~BRK_ACC_M ~BRK_ACCEL"),
            (msg!("Brake jerk"), "~BRK_JRK_M ~BRK_JERK"),
            (msg!("Brake delay"), "~BRK_DELAY"),
            (msg!("tuning field: option bits" => "Options"), "~OPTIONS"),
        ],
        ..NONE
    },
];

const PILOT: &[Def] = &[Def {
    id: "pilot",
    title: msg!("Pilot feel"),
    blurb: msg!("How the sticks map to rates and climb speeds (input shaping), in the stabilized modes and Acro."),
    doc: "copter/docs/tuning-process-instructions.html",
    fields: &[
        (msg!("Yaw rate"), "PILOT_Y_RATE"),
        (msg!("Yaw expo"), "PILOT_Y_EXPO"),
        (msg!("Yaw time constant"), "PILOT_Y_RATE_TC"),
        (msg!("Climb speed"), "PILOT_SPD_UP PILOT_SPEED_UP"),
        (msg!("Descent speed"), "PILOT_SPD_DN PILOT_SPEED_DN"),
        (msg!("Vertical accel"), "PILOT_ACC_Z PILOT_ACCEL_Z"),
        (msg!("Throttle filter"), "PILOT_THR_FILT"),
        (msg!("Acro roll/pitch rate"), "ACRO_RP_RATE ACRO_RP_P"),
        (msg!("Acro roll/pitch expo"), "ACRO_RP_EXPO"),
        (msg!("Acro r/p time const"), "ACRO_RP_RATE_TC"),
        (msg!("Acro yaw rate"), "ACRO_Y_RATE ACRO_YAW_P"),
        (msg!("Acro yaw expo"), "ACRO_Y_EXPO"),
        (msg!("Acro yaw time const"), "ACRO_Y_RATE_TC"),
        (msg!("Acro trainer"), "ACRO_TRAINER"),
    ],
    ..NONE
}];

const ROVER: &[Def] = &[
    Def {
        id: "rover-rate",
        title: msg!("Speed and steering rate"),
        blurb: msg!(
            "Learn the cruise speed first. Speed: P (most important), then I (lower than P), D can stay 0, leave FF at 0. Steering rate: FF first (the most important), then P about 20 % of FF and I about P, both below FF; D normally 0."
        ),
        doc: "rover/docs/rover-tuning-process.html",
        rows: Rows::Pid(&[
            (msg!("Speed (throttle)"), "ATC_SPEED_"),
            (msg!("Steering rate"), "ATC_STR_RAT_"),
            (msg!("Balance (pitch)"), "ATC_BAL_"),
            (msg!("tuning grid row: sailboat sail" => "Sail"), "ATC_SAIL_"),
        ]),
        ..NONE
    },
    Def {
        id: "rover-limits",
        title: msg!("Speed, turn rate and acceleration"),
        blurb: msg!(
            "Set ACRO_TURN_RATE to about the vehicle's top turn rate, and ATC_STR_RAT_MAX to the same. Set the acceleration limits to what the vehicle can do."
        ),
        doc: "rover/docs/rover-tuning-steering-rate.html",
        fields: &[
            (msg!("Cruise speed"), "CRUISE_SPEED"),
            (msg!("Cruise throttle"), "CRUISE_THROTTLE"),
            (msg!("Acro turn rate"), "ACRO_TURN_RATE"),
            (msg!("Turn rate max"), "ATC_STR_RAT_MAX"),
            (msg!("Turn accel max"), "ATC_STR_ACC_MAX"),
            (msg!("Turn decel max"), "ATC_STR_DEC_MAX"),
            (msg!("Steering angle P"), "ATC_STR_ANG_P"),
            (msg!("Accel max"), "ATC_ACCEL_MAX"),
            (msg!("Decel max"), "ATC_DECEL_MAX"),
            (msg!("Turn lateral g max"), "ATC_TURN_MAX_G"),
            (msg!("tuning field: rover braking" => "Brake"), "ATC_BRAKE"),
            (msg!("Stop speed"), "ATC_STOP_SPEED"),
            (msg!("Throttle slew rate"), "MOT_SLEWRATE"),
            (msg!("Pilot steering"), "PILOT_STEER_TYPE"),
        ],
        ..NONE
    },
    Def {
        id: "rover-nav",
        title: msg!("tuning section" => "Navigation"),
        blurb: msg!(
            "Tune speed and steering first. PSC_VEL_I 0, then 20 % of P; raise PSC_VEL_P until corners track without oscillating on the straights; PSC_VEL_D at most 10 % of P. Leave PSC_POS_P at 0.2, PSC_VEL_FF at 0 and PSC_VEL_IMAX at 1."
        ),
        doc: "rover/docs/rover-tuning-navigation.html",
        rows: Rows::Pid(&[
            (msg!("tuning grid row: position controller" => "Position"), "PSC_POS_"),
            (msg!("tuning grid row: velocity controller" => "Velocity"), "PSC_VEL_"),
        ]),
        fields: &[
            (msg!("Waypoint speed"), "WP_SPEED"),
            (msg!("Waypoint speed min"), "WP_SPEED_MIN"),
            (msg!("Waypoint radius"), "WP_RADIUS"),
            (msg!("Turn radius"), "TURN_RADIUS"),
            (msg!("tuning field: acceleration" => "Accel"), "WP_ACCEL"),
            (msg!("tuning field: jerk limit" => "Jerk"), "WP_JERK"),
            (msg!("Overshoot"), "WP_OVERSHOOT"),
            (msg!("Pivot angle"), "WP_PIVOT_ANGLE"),
            (msg!("Pivot rate"), "WP_PIVOT_RATE"),
            (msg!("Pivot delay"), "WP_PIVOT_DELAY"),
            (msg!("RTL speed"), "RTL_SPEED"),
            (msg!("L1 period"), "NAVL1_PERIOD"),
            (msg!("L1 damping"), "NAVL1_DAMPING"),
            (msg!("Crosstrack integrator"), "NAVL1_XTRACK_I"),
            (msg!("Loiter type"), "LOIT_TYPE"),
            (msg!("Loiter radius"), "LOIT_RADIUS"),
            (msg!("Loiter speed gain"), "LOIT_SPEED_GAIN"),
        ],
        ..NONE
    },
    Def {
        id: "sail",
        title: msg!("tuning section" => "Sailboat"),
        blurb: msg!("Sail angles, heel and tacking."),
        doc: "rover/docs/sailboat-home.html",
        starts: &["SAIL_"],
        ..NONE
    },
];

/// On every vehicle, last.
const COMMON: &[Def] = &[
    Def {
        id: "autotune",
        title: msg!("tuning section" => "Autotune"),
        blurb: msg!("What AUTOTUNE tunes and how hard. QuadPlane: QUICKTUNE is now recommended over QAUTOTUNE."),
        doc: "copter/docs/autotune.html",
        starts: &["AUTOTUNE_", "Q_AUTOTUNE_"],
        ..NONE
    },
    Def {
        id: "filters",
        title: msg!("Sensor filters"),
        blurb: msg!(
            "Gyro and accelerometer low-pass filters: smaller props allow a higher gyro filter. The rate filters (FLTT, FLTD) start at half the gyro filter."
        ),
        doc: "copter/docs/setting-up-for-tuning.html",
        fields: &[(msg!("Gyro filter"), "INS_GYRO_FILTER"), (msg!("Accel filter"), "INS_ACCEL_FILTER")],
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
            let row = |r: &(Msg, &str)| (r.0.tr(), PID.iter().map(|t| cell(r.1, t)).collect());
            (PID, rows.iter().map(row).collect())
        }
        Rows::Attitude(rows) => {
            let row = |r: &(Msg, [&str; 3])| (r.0.tr(), r.1.iter().map(|n| first(names(d, vtol, n))).collect());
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
                fields.push((label.tr(), n));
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
        title: if vtol {
            tr!("VTOL {title}", title = d.title.tr())
        } else {
            d.title.tr().into()
        },
        blurb: d.blurb.tr(),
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
