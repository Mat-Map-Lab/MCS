//! ArduPilot SITL (software-in-the-loop simulator) management: download, start, stop.
//!
//! Uses the same Windows SITL builds as Mission Planner (`GCSViews/SITL.cs`): cygwin binaries
//! from firmware.ardupilot.org plus their runtime DLLs, started with
//! `-M<model> -O<lat>,<lon>,<alt>,<hdg> -s<speedup> --serial0 tcp:0 --defaults <params>`.
//! SITL then listens on TCP 5760 for the ground station.
//!
//! Files live in `%LOCALAPPDATA%\MCS\sitl\`:
//!   `<channel>\`       binaries + DLLs per release channel
//!   `params\`          default parameter files from the ArduPilot repo
//!   `run\<vehicle or model>\` working dir per vehicle / physics model (EEPROM, logs,
//!                      `sitl.log` with console output)
//!
//! RealFlight (8, 9, Evolution) works as in Mission Planner: `--model flightaxis:<IP>` in the
//! extra arguments makes SITL fly RealFlight's physics through its "RealFlight Link" (TCP 18083).
//! SITL reaches it through MCS's relay (`flightaxis_relay.rs`), which turns RealFlight's world so
//! the aircraft starts facing the heading given here, as with SITL's own physics.
//!
//! The installer can carry the stable simulators (`$INSTDIR\sitl\`: ArduPlane / ArduCopter /
//! ArduRover `.exe`, the cygwin DLLs, `params\…`; fetched at build time by
//! `scripts/fetch-sitl.mjs`). A missing stable binary or parameter file is copied from there
//! instead of downloaded, so SITL works on a PC without internet.

#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod flightaxis_relay;

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};

const BASE_URL: &str = "https://firmware.ardupilot.org/Tools/MissionPlanner/sitl/";
const PARAMS_URL: &str = "https://raw.githubusercontent.com/ArduPilot/ardupilot/master/Tools/autotest/";
/// The Cygwin DLLs the 64-bit SITL builds load (stable, beta and latest import cygwin1,
/// cyggcc_s-seh-1 and cygstdc++-6; cygstdc++-6 needs cygiconv-2 and cygintl-8). The server's
/// folders also hold 32-bit DLLs (cygatomic-1, cyggcc_s-1, cyggomp-1, cygquadmath-0, cygssp-0)
/// that these programs never load: not fetched.
const DLLS: &[&str] = &["cyggcc_s-seh-1.dll", "cygiconv-2.dll", "cygintl-8.dll", "cygstdc++-6.dll", "cygwin1.dll"];

/// The TCP port SITL's first serial port listens on (`--serial0 tcp:0`).
pub const SITL_TCP_PORT: u16 = 5760;

/// Whether SITL can listen on TCP `port` and on the ports it opens after it, else why not and which
/// port would do. Asked before it starts: with another simulator there, SITL gives up only after
/// MCS may have connected to that one.
///
/// SERIAL1 and SERIAL2 listen 2 and 3 after SERIAL0, unless `extra_args` sends them elsewhere
/// (https://ardupilot.org/dev/docs/sitl-serial-mapping.html); a taken one ends SITL too.
#[cfg(not(target_arch = "wasm32"))]
pub fn check_ports(port: u16, extra_args: &str) -> Result<(), String> {
    let extra = split_args(extra_args);
    let set = |names: [&str; 2]| extra.iter().any(|a| names.iter().any(|n| a.split('=').next() == Some(n)));
    let mut offsets = vec![0];
    if !set(["--serial1", "--uartC"]) {
        offsets.push(2);
    }
    if !set(["--serial2", "--uartD"]) {
        offsets.push(3);
    }
    let first_bad = |base: u16| offsets.iter().filter_map(|o| base.checked_add(*o)).find_map(|p| Some((p, bind_port(p).err()?)));
    let Some((bad, e)) = first_bad(port) else { return Ok(()) };
    let why = match e.kind() {
        io::ErrorKind::AddrInUse => "is already used by another program".to_string(),
        _ => format!("can't be used ({e})"),
    };
    let what = if bad == port {
        format!("TCP port {port} {why}.")
    } else {
        format!("with TCP port {port}, the simulator also needs port {bad}, which {why}.")
    };
    let free = (SITL_TCP_PORT..SITL_TCP_PORT + 500).step_by(10).find(|&p| first_bad(p).is_none());
    let then = free.map_or("Set another TCP port".into(), |p| format!("Set TCP port to {p}, which is free,"));
    Err(format!("{what} {then} in the Simulator panel."))
}

/// Binds without listening, so no firewall asks.
#[cfg(not(target_arch = "wasm32"))]
fn bind_port(port: u16) -> io::Result<()> {
    use socket2::{Domain, Socket, Type};
    use std::net::Ipv4Addr;
    // Both: on Windows a program listening on one of them doesn't keep the other from being bound.
    for ip in [Ipv4Addr::UNSPECIFIED, Ipv4Addr::LOCALHOST] {
        let s = Socket::new(Domain::IPV4, Type::STREAM, None)?;
        // Elsewhere a port just closed counts as taken without it; on Windows it would allow one
        // in use.
        #[cfg(not(windows))]
        s.set_reuse_address(true)?;
        s.bind(&std::net::SocketAddr::from((ip, port)).into())?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SitlVehicle {
    Plane,
    QuadPlane,
    Copter,
    Heli,
    Rover,
    Boat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SitlChannel {
    /// Latest development build (master).
    Latest,
    Beta,
    Stable,
}

struct Preset {
    binary: &'static str,
    /// The physics model used when the user picks none.
    default_frame: SitlFrame,
    stable_dir: &'static str,
}

fn preset(v: SitlVehicle) -> Preset {
    match v {
        SitlVehicle::Plane => Preset {
            binary: "ArduPlane",
            default_frame: SitlFrame::Plane,
            stable_dir: "PlaneStable",
        },
        SitlVehicle::QuadPlane => Preset {
            binary: "ArduPlane",
            default_frame: SitlFrame::QuadPlane,
            stable_dir: "PlaneStable",
        },
        SitlVehicle::Copter => Preset {
            binary: "ArduCopter",
            default_frame: SitlFrame::Quad,
            stable_dir: "CopterStable",
        },
        SitlVehicle::Heli => Preset {
            binary: "ArduHeli",
            default_frame: SitlFrame::Heli,
            stable_dir: "CopterStable",
        },
        SitlVehicle::Rover => Preset {
            binary: "ArduRover",
            default_frame: SitlFrame::Rover,
            stable_dir: "RoverStable",
        },
        SitlVehicle::Boat => Preset {
            binary: "ArduRover",
            default_frame: SitlFrame::Motorboat,
            stable_dir: "RoverStable",
        },
    }
}

struct FrameInfo {
    frame: SitlFrame,
    vehicle: SitlVehicle,
    label: &'static str,
    /// SITL's `-M` model.
    model: &'static str,
    /// Default parameter files (paths under Tools/autotest/), from ArduPilot's vehicleinfo.json.
    /// `scripts/fetch-sitl.mjs` bundles every file named here.
    params: &'static [&'static str],
}

const P: &str = "models/plane.parm";
const QP: &str = "default_params/quadplane.parm";
const C: &str = "default_params/copter.parm";
const H: &str = "default_params/copter-heli.parm";
const R: &str = "default_params/rover.parm";

/// Defines `SitlFrame` and its `FRAMES` row together, so every frame has one.
macro_rules! frames {
    ($($frame:ident = $name:literal, $vehicle:ident, $label:literal, $model:literal, [$($p:expr),*];)*) => {
        /// SITL's built-in physics models ("frames", as `sim_vehicle.py -f`): the serialized name
        /// is ArduPilot's frame name. Each belongs to one vehicle; `FRAMES` gives its `-M` model
        /// and default parameters. Frames for external simulators, CAN / PPP peripherals or Lua
        /// frame scripts are left out (they need more than a Windows SITL program).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum SitlFrame {
            $(#[serde(rename = $name)] $frame,)*
        }

        const FRAMES: &[FrameInfo] = &[$(FrameInfo {
            frame: SitlFrame::$frame,
            vehicle: SitlVehicle::$vehicle,
            label: $label,
            model: $model,
            params: &[$($p),*],
        }),*];

        fn frame_info(frame: SitlFrame) -> &'static FrameInfo {
            match frame {
                $(SitlFrame::$frame => {
                    const INFO: FrameInfo = FrameInfo {
                        frame: SitlFrame::$frame,
                        vehicle: SitlVehicle::$vehicle,
                        label: $label,
                        model: $model,
                        params: &[$($p),*],
                    };
                    &INFO
                })*
            }
        }
    };
}

frames! {
    Plane = "plane", Plane, "Standard", "plane", [P];
    PlaneElevon = "plane-elevon", Plane, "Elevons (flying wing)", "plane-elevon", [P, "default_params/plane-elevons.parm"];
    PlaneVtail = "plane-vtail", Plane, "V-tail", "plane-vtail", [P, "default_params/plane-vtail.parm"];
    PlaneDspoilers = "plane-dspoilers", Plane, "Differential spoilers", "plane-dspoilers", [P, "default_params/plane-dspoilers.parm"];
    PlaneJet = "plane-jet", Plane, "Jet", "plane-jet", [P, "default_params/plane-jet.parm"];
    Plane3d = "plane-3d", Plane, "3D aerobatic", "plane-3d", [P, "models/plane-3d.parm"];
    PlaneIce = "plane-ice", Plane, "Gas engine (ICE)", "plane-ice", [P, "default_params/plane-ice.parm"];
    PlaneSoaring = "plane-soaring", Plane, "Soaring", "plane-soaring", [P, "default_params/plane-soaring.parm"];
    Glider = "glider", Plane, "Glider", "glider", ["default_params/glider.parm"];
    QuadPlane = "quadplane", QuadPlane, "Standard", "quadplane", [QP];
    QuadPlaneTilt = "quadplane-tilt", QuadPlane, "Tilt-rotor", "quadplane-tilt", [QP, "default_params/quadplane-tilt.parm"];
    QuadPlaneTri = "quadplane-tri", QuadPlane, "Tricopter", "quadplane-tri", [QP, "default_params/quadplane-tri.parm"];
    QuadPlaneTiltTri = "quadplane-tilttri", QuadPlane, "Tilt tricopter", "quadplane-tilttri", [QP, "default_params/quadplane-tilttri.parm"];
    QuadPlaneTiltTriVec = "quadplane-tilttrivec", QuadPlane, "Tilt tricopter, vectored yaw", "quadplane-tilttrivec", [QP, "default_params/quadplane-tilttrivec.parm"];
    QuadPlaneTiltHVec = "quadplane-tilthvec", QuadPlane, "Tilt, vectored yaw (H)", "quadplane-tilthvec", [P, "default_params/quadplane-tilthvec.parm"];
    QuadPlaneCl84 = "quadplane-cl84", QuadPlane, "CL-84 tilt-wing", "quadplane-cl84", [QP, "default_params/quadplane-cl84.parm"];
    QuadPlaneIce = "quadplane-ice", QuadPlane, "Gas engine (ICE)", "quadplane-ice", [QP, "default_params/plane-ice.parm", "default_params/quadplane-ice.parm"];
    QuadPlaneCopterTailsitter = "quadplane-copter_tailsitter", QuadPlane, "Copter tailsitter", "quadplane-copter_tailsitter", [QP, "default_params/quadplane-copter_tailsitter.parm"];
    PlaneTailsitter = "plane-tailsitter", QuadPlane, "Tailsitter", "plane-tailsitter", ["default_params/plane-tailsitter.parm"];
    Firefly = "firefly", QuadPlane, "Firefly tilt-rotor", "firefly", [QP, "default_params/firefly.parm"];
    Quad = "quad", Copter, "Quad +", "+", [C];
    X = "X", Copter, "Quad X", "X", [C, "default_params/copter-X.parm"];
    Bfx = "bfx", Copter, "Quad BetaFlight X", "bfx", [C, "default_params/copter-bfx.parm"];
    Djix = "djix", Copter, "Quad DJI X", "djix", [C, "default_params/copter-djix.parm"];
    Cwx = "cwx", Copter, "Quad clockwise X", "cwx", [C, "default_params/copter-cwx.parm"];
    Tri = "tri", Copter, "Tricopter", "tri", [C, "default_params/copter-tri.parm"];
    Y6 = "y6", Copter, "Y6", "y6", [C, "default_params/copter-y6.parm"];
    Hexa = "hexa", Copter, "Hexa +", "hexa", [C, "default_params/copter-hexa.parm"];
    HexaX = "hexax", Copter, "Hexa X", "hexax", [C, "default_params/copter-hexa.parm", "default_params/copter-X.parm"];
    HexaCwx = "hexa-cwx", Copter, "Hexa clockwise X", "hexa-cwx", [C, "default_params/copter-hexa.parm", "default_params/copter-hexa-cwx.parm"];
    HexaDji = "hexa-dji", Copter, "Hexa DJI", "hexa-dji", [C, "default_params/copter-hexa.parm", "default_params/copter-hexa-dji.parm"];
    Octa = "octa", Copter, "Octa", "octa", [C, "default_params/copter-octa.parm"];
    OctaCwx = "octa-cwx", Copter, "Octa clockwise X", "octa-cwx", [C, "default_params/copter-octa.parm", "default_params/copter-octa-cwx.parm"];
    OctaDji = "octa-dji", Copter, "Octa DJI", "octa-dji", [C, "default_params/copter-octa.parm", "default_params/copter-octa-dji.parm"];
    OctaQuad = "octa-quad", Copter, "Octa-quad (X8)", "octa-quad", [C, "default_params/copter-octaquad.parm"];
    OctaQuadCwx = "octa-quad-cwx", Copter, "Octa-quad clockwise X", "octa-quad-cwx", [C, "default_params/copter-octaquad.parm", "default_params/copter-octaquad-cwx.parm"];
    Deca = "deca", Copter, "Deca", "deca", [C, "default_params/copter-deca.parm"];
    DecaCwx = "deca-cwx", Copter, "Deca clockwise X", "deca-cwx", [C, "default_params/copter-deca.parm", "default_params/copter-deca-cwx.parm"];
    DodecaHexa = "dodeca-hexa", Copter, "Dodeca-hexa", "dodeca-hexa", [C, "default_params/copter-dodecahexa.parm"];
    SingleCopter = "singlecopter", Copter, "Single copter", "singlecopter", ["default_params/copter-single.parm"];
    CoaxCopter = "coaxcopter", Copter, "Coax copter", "coaxcopter", ["default_params/copter-single.parm", "default_params/copter-coax.parm"];
    Heli = "heli", Heli, "Single rotor", "heli", [H];
    HeliDual = "heli-dual", Heli, "Dual rotor (tandem)", "heli-dual", [H, "default_params/copter-heli-dual.parm"];
    HeliGas = "heli-gas", Heli, "Gas engine", "heli-gas", [H, "default_params/copter-heli-gas.parm"];
    HeliDdvpTail = "heli-ddvptail", Heli, "Direct-drive variable-pitch tail", "heli-ddvptail", [H, "default_params/copter-heli-ddvptail.parm"];
    HeliDdfpTail = "heli-ddfptail", Heli, "Direct-drive fixed-pitch tail", "heli-ddfptail", [H, "default_params/copter-heli-ddfptail.parm"];
    HeliBlade360 = "heli-blade360", Heli, "Blade 360", "heli-blade360", [H];
    Rover = "rover", Rover, "Standard (Ackermann)", "rover", [R];
    RoverSkid = "rover-skid", Rover, "Skid steering", "rover-skid", [R, "default_params/rover-skid.parm"];
    RoverOmni3Mecanum = "rover-omni3mecanum", Rover, "Omni, 3 mecanum wheels", "rover-omni3mecanum", [R, "default_params/rover-omni3mecanum.parm"];
    RoverVectored = "rover-vectored", Rover, "Vectored thrust", "rover-vectored", [R, "default_params/rover-vectored.parm"];
    BalanceBot = "balancebot", Rover, "Balance bot", "balancebot", [R, "default_params/rover-skid.parm", "default_params/balancebot.parm"];
    Motorboat = "motorboat", Boat, "Motorboat", "motorboat", [R, "default_params/motorboat.parm"];
    MotorboatSkid = "motorboat-skid", Boat, "Motorboat, skid steering", "motorboat-skid", [R, "default_params/motorboat.parm", "default_params/rover-skid.parm"];
    Sailboat = "sailboat", Boat, "Sailboat", "sailboat", [R, "default_params/sailboat.parm"];
    SailboatMotor = "sailboat-motor", Boat, "Sailboat with motor", "sailboat-motor", [R, "default_params/sailboat-motor.parm"];
}

/// A physics model the SIMULATE screen offers for a vehicle.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SitlFrameInfo {
    pub frame: SitlFrame,
    pub vehicle: SitlVehicle,
    pub label: String,
    /// The vehicle's default (used when none is picked).
    pub default: bool,
}

/// Every physics model, grouped by vehicle in display order.
pub fn frames() -> Vec<SitlFrameInfo> {
    FRAMES
        .iter()
        .map(|f| SitlFrameInfo {
            frame: f.frame,
            vehicle: f.vehicle,
            label: f.label.into(),
            default: preset(f.vehicle).default_frame == f.frame,
        })
        .collect()
}

/// RealFlight's FlightAxis ("RealFlight Link") web service port (ArduPilot `SIM_FlightAxis.h`).
pub const FLIGHTAXIS_PORT: u16 = 18083;

/// The `-M` / `--model` the user gave in the extra arguments (the last one wins, as in SITL).
fn model_arg(args: &[String]) -> Option<&str> {
    let mut model = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "-M" || a == "--model" {
            model = it.next().map(String::as_str);
        } else if let Some(m) = a.strip_prefix("--model=") {
            model = Some(m);
        } else if let Some(m) = a.strip_prefix("-M").filter(|m| !m.is_empty()) {
            model = Some(m);
        }
    }
    model
}

/// SITL's `--defaults` value: the frame's files, then the user's own. SITL loads them in turn and
/// a later file's value wins; it reads both `NAME value` and `NAME,value` lines (checked with
/// ArduPlane 4.7 SITL: plane.parm, then files setting FLTMODE1 to 11 then 12, gave 12). It splits
/// the list at commas, so a path with one can't be passed.
fn defaults_arg(frame_params: &[PathBuf], user: Option<&Path>) -> Result<Option<String>, String> {
    let mut paths: Vec<String> = frame_params.iter().map(|p| p.display().to_string()).collect();
    if let Some(user) = user {
        if !user.is_file() {
            return Err(format!("parameter file not found: {}", user.display()));
        }
        let path = user.display().to_string();
        if path.contains(',') {
            return Err(format!(
                "the simulator can't load a parameter file whose path has a comma: {path}. Rename it or its folder, or move it."
            ));
        }
        paths.push(path);
    }
    Ok((!paths.is_empty()).then(|| paths.join(",")))
}

/// `args` with their (last) `-M` / `--model` set to `model`, written as `--model <model>`.
fn with_model(args: &[String], model: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(args.len() + 2);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "-M" || a == "--model" {
            it.next();
        } else if !(a.starts_with("--model=") || (a.starts_with("-M") && a.len() > 2)) {
            out.push(a.clone());
        }
    }
    out.extend(["--model".to_string(), model.to_string()]);
    out
}

/// The RealFlight PC's address when `model` is SITL's RealFlight link (`flightaxis[:IP]`).
fn flightaxis_host(model: &str) -> Option<&str> {
    let rest = model.strip_prefix("flightaxis")?;
    match rest.strip_prefix(':') {
        Some(ip) => Some(ip),
        None if rest.is_empty() => Some("127.0.0.1"),
        None => None,
    }
}

/// Is RealFlight's link listening at `host:port`? SITL itself waits silently when it isn't, so
/// say what to change in RealFlight instead.
fn check_flightaxis(host: &str, port: u16) -> Result<(), String> {
    let ip: std::net::IpAddr = host
        .parse()
        .map_err(|_| format!("RealFlight's address \"{host}\" must be an IP address such as 192.168.1.20 (ArduPilot can't use a computer name)."))?;
    let addr = std::net::SocketAddr::new(ip, port);
    std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map(drop).map_err(|e| {
        format!(
            "RealFlight isn't answering at {addr} ({e}). Is RealFlight running? RealFlight 8 needs \
             version 8.00.055 or newer, which has the link always on (Launcher > Technical Support, \
             or Steam > Properties > Betas > flightaxislinkbeta). RealFlight 9 / 9.5: turn on \
             \"RealFlight Link\" in Settings > Physics; Evolution: Esc > Settings > Physics > Quality. \
             Set \"Pause Sim When in Background\" and \"Pause Sim When in Menu\" to No. On another \
             PC, also allow TCP {port} through its firewall."
        )
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SitlOptions {
    pub vehicle: SitlVehicle,
    /// The physics model (one of `vehicle`'s frames); `None` = the vehicle's default.
    #[serde(default)]
    pub frame: Option<SitlFrame>,
    pub channel: SitlChannel,
    pub home_lat: f64,
    pub home_lon: f64,
    /// Ground altitude AMSL; `None` = look it up in the SRTM cache (0 if missing).
    pub home_alt: Option<f64>,
    /// Degrees true the vehicle starts facing. With RealFlight, the way RealFlight's aircraft faces at
    /// its start: the relay turns RealFlight's world to it (`flightaxis_relay.rs`).
    pub heading: f64,
    pub speedup: u32,
    /// Reset parameters/EEPROM to defaults.
    pub wipe: bool,
    /// Re-download the binary even if one is cached.
    pub update: bool,
    /// A SITL program of the user's own (Windows build, `.exe` or `.elf`) to run instead of the
    /// downloaded one; the vehicle still picks the model and default parameters.
    #[serde(default)]
    pub custom_binary: Option<String>,
    /// A parameter file of the user's own (`NAME value`, or Mission Planner's `NAME,value`),
    /// loaded after the frame's defaults so its values win: e.g. the one that comes with an
    /// ArduPilot RealFlight model. Values saved on the simulated vehicle win over both (`wipe`
    /// clears them).
    #[serde(default)]
    pub params_file: Option<String>,
    /// Extra command-line arguments, appended after MCS's own (as Mission Planner's "Extra
    /// command line"); split on spaces, "double quotes" keep spaces together.
    #[serde(default)]
    pub extra_args: String,
}

/// Split a command line the simple way: on whitespace, with "double quotes" grouping (and
/// removed). Backslashes are kept as typed, so Windows paths work.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

/// Progress reports while preparing / running.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum SitlEvent {
    Status { message: String, progress: Option<f32> },
    Started { pid: u32, command: String },
    Exited { message: String },
}

pub struct Sitl {
    root: PathBuf,
    /// Simulators shipped with the installer (stable channel), copied in when missing.
    bundled: Option<PathBuf>,
    child: Mutex<Option<Child>>,
    /// Between SITL and RealFlight while SITL flies RealFlight's physics.
    relay: Mutex<Option<flightaxis_relay::Relay>>,
    #[cfg(windows)]
    job: Option<mcs_util::job::KillOnClose>,
}

impl Sitl {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            bundled: None,
            child: Mutex::new(None),
            relay: Mutex::new(None),
            #[cfg(windows)]
            job: mcs_util::job::KillOnClose::new(),
        }
    }

    /// Use the simulators shipped in `dir` (the installer's `sitl` folder) before downloading.
    pub fn with_bundled(mut self, dir: PathBuf) -> Self {
        self.bundled = Some(dir).filter(|d| d.is_dir());
        self
    }

    /// The bundled copy of `file` (path relative to the bundle, `/`-separated), if there is one.
    fn bundled_file(&self, file: &str) -> Option<PathBuf> {
        let p = self.bundled.as_ref()?.join(file.replace('/', "\\"));
        p.is_file().then_some(p)
    }

    /// `%LOCALAPPDATA%\MCS\sitl`.
    pub fn default_root() -> PathBuf {
        mcs_util::app_dir::app_dir().unwrap_or_else(|| std::env::temp_dir().join("MCS")).join("sitl")
    }

    pub fn is_running(&self) -> bool {
        let mut guard = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        match guard.as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(None)),
            None => false,
        }
    }

    /// If the simulator has exited, take it and return a description.
    pub fn poll_exit(&self) -> Option<String> {
        let mut guard = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        let status = guard.as_mut()?.try_wait().ok()??;
        *guard = None;
        self.relay.lock().unwrap_or_else(|e| e.into_inner()).take();
        Some(format!("simulator exited ({status})"))
    }

    pub fn stop(&self) {
        if let Some(mut c) = self.child.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.relay.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// Download what's needed and launch the simulator (replacing any running one).
    /// `elevation(lat, lon)` gives the terrain height in meters when `home_alt` is not set
    /// (the app passes SRTM, `mcs_map::srtm::Srtm::elevation`).
    pub fn start(&self, opts: &SitlOptions, elevation: &dyn Fn(f64, f64) -> Option<f64>, on: &dyn Fn(SitlEvent)) -> Result<(), String> {
        self.stop();
        let p = preset(opts.vehicle);
        let frame = frame_info(opts.frame.unwrap_or(p.default_frame));
        if frame.vehicle != opts.vehicle {
            return Err(format!("the \"{}\" physics model is not a {:?} model", frame.label, opts.vehicle));
        }
        let status = |m: String, progress: Option<f32>| on(SitlEvent::Status { message: m, progress });

        // A model in the extra arguments replaces the frame's; RealFlight is checked first, as
        // SITL just waits without a word when it can't reach it.
        let extra = split_args(&opts.extra_args);
        let user_model = model_arg(&extra);
        let realflight = user_model.and_then(flightaxis_host);
        if let Some(host) = realflight {
            status(format!("Checking RealFlight Link at {host}:{FLIGHTAXIS_PORT}"), None);
            check_flightaxis(host, FLIGHTAXIS_PORT)?;
        }

        // --- binaries
        let (channel_dir, url_dir) = match opts.channel {
            SitlChannel::Latest => ("latest", String::new()),
            SitlChannel::Beta => ("beta", "Beta/".to_string()),
            SitlChannel::Stable => (p.stable_dir, format!("{}/", p.stable_dir)),
        };
        let bin_dir = self.root.join(channel_dir);
        fs::create_dir_all(&bin_dir).map_err(|e| format!("create {}: {e}", bin_dir.display()))?;
        // Stable files shipped with the installer are copied in rather than downloaded.
        let use_bundle = opts.channel == SitlChannel::Stable && !opts.update;

        // Runtime DLLs (cygwin): needed by every Windows SITL build, a custom one too (it finds
        // them through PATH unless it has its own next to it).
        for (i, dll) in DLLS.iter().enumerate() {
            let path = bin_dir.join(dll);
            if opts.update || !path.exists() {
                match self.bundled_file(dll).filter(|_| use_bundle) {
                    Some(src) => copy_file(&src, &path)?,
                    None => {
                        status(format!("Downloading runtime files ({}/{})", i + 1, DLLS.len()), None);
                        self.download(&format!("{BASE_URL}{url_dir}{dll}"), &path, &|_| {})?;
                    }
                }
            }
        }

        let custom = opts.custom_binary.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let exe = match custom {
            Some(custom) => self.prepare_custom(Path::new(custom))?,
            None => {
                let exe_name = format!("{}.exe", p.binary);
                let exe = bin_dir.join(&exe_name);
                if use_bundle && !exe.exists() {
                    if let Some(src) = self.bundled_file(&exe_name) {
                        status(format!("Installing the bundled {} simulator", p.binary), None);
                        copy_file(&src, &exe)?;
                    }
                }
                if opts.update || !exe.exists() {
                    let url = format!("{BASE_URL}{url_dir}{}.elf", p.binary);
                    self.download(&url, &exe, &|frac| status(format!("Downloading {} simulator", p.binary), Some(frac)))?;
                }
                exe
            }
        };

        // --- default parameters (best effort: SITL runs without them, just less tuned)
        let mut param_paths = Vec::new();
        for rel in frame.params {
            let path = self.root.join("params").join(rel.replace('/', "\\"));
            if !opts.update && !path.exists() {
                if let Some(src) = self.bundled_file(&format!("params/{rel}")) {
                    if let Some(dir) = path.parent() {
                        let _ = fs::create_dir_all(dir);
                    }
                    if let Err(e) = copy_file(&src, &path) {
                        log::warn!("bundled params {rel}: {e}");
                    }
                }
            }
            if opts.update || !path.exists() {
                status(format!("Downloading default parameters ({rel})"), None);
                if let Some(dir) = path.parent() {
                    let _ = fs::create_dir_all(dir);
                }
                if let Err(e) = self.download(&format!("{PARAMS_URL}{rel}"), &path, &|_| {}) {
                    log::warn!("default params {rel}: {e}");
                }
            }
            if path.exists() {
                param_paths.push(path);
            }
        }

        // --- launch
        let run_dir = self.run_dir(opts);
        fs::create_dir_all(&run_dir).map_err(|e| e.to_string())?;
        let alt = opts.home_alt.or_else(|| elevation(opts.home_lat, opts.home_lon)).unwrap_or(0.0);
        // RealFlight flies in real time: a speed-up would only scale SITL's clock against it.
        let speedup = if realflight.is_some() { 1 } else { opts.speedup.max(1) };
        if realflight.is_some() && opts.speedup > 1 {
            status("RealFlight runs in real time: speed-up set to 1×".into(), None);
        }
        let mut args: Vec<String> = Vec::new();
        if user_model.is_none() {
            args.push(format!("-M{}", frame.model));
        }
        args.extend([
            format!("-O{:.7},{:.7},{:.1},{:.0}", opts.home_lat, opts.home_lon, alt, opts.heading),
            format!("-s{speedup}"),
            "--serial0".into(),
            "tcp:0".into(),
        ]);
        let user_params = opts.params_file.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if let Some(file) = user_params {
            status(format!("Loading parameters from {file}"), None);
        }
        if let Some(defaults) = defaults_arg(&param_paths, user_params.map(Path::new))? {
            args.push("--defaults".into());
            args.push(defaults);
        }
        if opts.wipe {
            args.push("--wipe".into());
        }
        match realflight {
            // SITL flies RealFlight's physics through the relay, which turns RealFlight's world to
            // start at `heading` (flightaxis_relay.rs); RealFlight's address was checked above.
            Some(host) => {
                let ip: std::net::IpAddr = host.parse().map_err(|_| format!("RealFlight's address \"{host}\" must be an IP address"))?;
                let relay = flightaxis_relay::Relay::start(std::net::SocketAddr::new(ip, FLIGHTAXIS_PORT), opts.heading)?;
                args.extend(with_model(&extra, &format!("flightaxis:{}", relay.addr().ip())));
                *self.relay.lock().unwrap_or_else(|e| e.into_inner()) = Some(relay);
            }
            None => args.extend(extra.iter().cloned()),
        }

        let log_path = run_dir.join("sitl.log");
        let log = File::create(&log_path).map_err(|e| format!("{}: {e}", log_path.display()))?;
        let path_env = format!("{};{}", bin_dir.display(), std::env::var("PATH").unwrap_or_default());
        let mut cmd = Command::new(&exe);
        cmd.args(&args)
            .current_dir(&run_dir)
            .env("HOME", &run_dir)
            .env("PATH", path_env)
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(|e| e.to_string())?)
            .stderr(log);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        status("Starting simulator".into(), None);
        let child = cmd.spawn().map_err(|e| format!("could not start {}: {e}", exe.display()))?;
        #[cfg(windows)]
        if let Some(job) = &self.job {
            if !job.assign(&child) {
                log::warn!("could not tie the simulator to MCS's lifetime (job object)");
            }
        }
        let quote = |s: &str| {
            if s.is_empty() || s.contains(char::is_whitespace) {
                format!("\"{s}\"")
            } else {
                s.to_string()
            }
        };
        let command = std::iter::once(quote(&exe.display().to_string()))
            .chain(args.iter().map(|a| quote(a)))
            .collect::<Vec<_>>()
            .join(" ");
        on(SitlEvent::Started { pid: child.id(), command });
        *self.child.lock().unwrap_or_else(PoisonError::into_inner) = Some(child);
        Ok(())
    }

    /// The user's own SITL program, ready to run. An `.exe` runs where it is (so DLLs next to it
    /// are found first); anything else (ArduPilot's builds are named `.elf`) is copied to
    /// `custom\<name>.exe` first, as Windows only starts programs named `.exe`.
    fn prepare_custom(&self, path: &Path) -> Result<PathBuf, String> {
        if !path.is_file() {
            return Err(format!("custom simulator not found: {}", path.display()));
        }
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            return Ok(path.to_path_buf());
        }
        let dir = self.root.join("custom");
        fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "custom".into());
        let exe = dir.join(format!("{stem}.exe"));
        copy_file(path, &exe)?;
        Ok(exe)
    }

    /// The working folder (EEPROM, logs): `run\<vehicle>` for the vehicle's default physics model
    /// (as before models could be picked), `run\<model>` for another, so each model keeps its own
    /// parameters. No other model is named like a vehicle (test).
    fn run_dir(&self, opts: &SitlOptions) -> PathBuf {
        let name = match opts.frame.filter(|&f| f != preset(opts.vehicle).default_frame) {
            Some(f) => frame_info(f).model.to_string(),
            None => format!("{:?}", opts.vehicle).to_lowercase(),
        };
        self.root.join("run").join(name)
    }

    /// Last lines of the running/last simulator's console output (for error messages).
    pub fn log_tail(&self, opts: &SitlOptions, lines: usize) -> String {
        let path = self.run_dir(opts).join("sitl.log");
        let text = fs::read_to_string(path).unwrap_or_default();
        let all: Vec<&str> = text.lines().collect();
        all.get(all.len().saturating_sub(lines)..).unwrap_or_default().join("\n")
    }

    fn download(&self, url: &str, dest: &Path, progress: &dyn Fn(f32)) -> Result<(), String> {
        let mcs_net::Download {
            len: total, body: mut reader, ..
        } = mcs_net::get(mcs_net::Service::Sitl, url).stream().map_err(|e| format!("download {url}: {e}"))?;
        let tmp = dest.with_extension("part");
        let mut out = File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut done: u64 = 0;
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    let _ = fs::remove_file(&tmp);
                    return Err(format!("download {url}: {e}"));
                }
            };
            out.write_all(buf.get(..n).ok_or("a read longer than its buffer")?).map_err(|e| e.to_string())?;
            done += n as u64;
            if let Some(t) = total {
                progress(done as f32 / t as f32);
            }
        }
        drop(out);
        fs::rename(&tmp, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        Ok(())
    }
}

/// Copy via a temporary name, so an interrupted copy never leaves a half file that looks done.
fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    let tmp = to.with_extension("part");
    fs::copy(from, &tmp).map_err(|e| format!("copy {} to {}: {e}", from.display(), tmp.display()))?;
    fs::rename(&tmp, to).map_err(|e| format!("{}: {e}", to.display()))
}

impl Drop for Sitl {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stable simulator shipped with the installer is copied in (with its DLLs and default
    /// parameters) instead of downloaded. The "binary" here is a dummy, so starting it fails
    /// after the copy, without touching the network.
    #[test]
    #[cfg(windows)] // the bundled simulators are Windows (Cygwin) builds
    fn bundled_stable_simulator_is_copied_not_downloaded() {
        let base = std::env::temp_dir().join(format!("mcs-sitl-bundle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (bundle, root) = (base.join("bundle"), base.join("root"));
        fs::create_dir_all(bundle.join("params").join("models")).unwrap();
        fs::write(bundle.join("ArduPlane.exe"), b"not a real program").unwrap();
        for d in DLLS {
            fs::write(bundle.join(d), d.as_bytes()).unwrap();
        }
        fs::write(bundle.join("params").join("models").join("plane.parm"), b"ARSPD_USE 1\n").unwrap();

        let sitl = Sitl::new(root.clone()).with_bundled(bundle);
        let opts = SitlOptions {
            vehicle: SitlVehicle::Plane,
            frame: None,
            channel: SitlChannel::Stable,
            home_lat: 41.86,
            home_lon: -87.61,
            home_alt: Some(180.0),
            heading: 0.0,
            speedup: 1,
            wipe: false,
            update: false,
            custom_binary: None,
            params_file: None,
            extra_args: String::new(),
        };
        let messages = Mutex::new(Vec::new());
        let result = sitl.start(&opts, &|_, _| None, &|e| {
            if let SitlEvent::Status { message, .. } = e {
                messages.lock().unwrap().push(message);
            }
        });
        assert!(result.is_err(), "the dummy binary can't actually run");
        let messages = messages.into_inner().unwrap();
        assert!(messages.iter().any(|m| m.contains("bundled ArduPlane")), "{messages:?}");
        assert!(!messages.iter().any(|m| m.contains("Downloading")), "{messages:?}");
        let bin = root.join("PlaneStable");
        assert_eq!(fs::read(bin.join("ArduPlane.exe")).unwrap(), b"not a real program");
        for d in DLLS {
            assert!(bin.join(d).is_file(), "{d} copied");
        }
        assert!(root.join("params").join("models").join("plane.parm").is_file());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn ports_in_use_are_refused() {
        let base = (21000..22000).step_by(10).find(|&p| check_ports(p, "").is_ok()).unwrap();
        let hold = |port: u16| std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        let own = hold(base);
        let refused = check_ports(base, "").unwrap_err();
        assert!(refused.starts_with(&format!("TCP port {base} is already used")), "{refused}");
        drop(own);
        // SERIAL1's and SERIAL2's, unless they are sent elsewhere.
        for (offset, elsewhere) in [(2, "--serial1 udpclient:127.0.0.1:14560"), (3, "--serial2=none")] {
            let _other = hold(base + offset);
            let refused = check_ports(base, "").unwrap_err();
            assert!(
                refused.contains(&format!("also needs port {}, which is already used", base + offset)),
                "{refused}"
            );
            assert_eq!(check_ports(base, elsewhere), Ok(()));
        }
        assert_eq!(check_ports(base, ""), Ok(()));
    }

    #[test]
    fn extra_arguments_split_like_a_command_line() {
        assert_eq!(split_args(""), Vec::<String>::new());
        assert_eq!(
            split_args("  --serial1 udpclient:127.0.0.1:14560  "),
            ["--serial1", "udpclient:127.0.0.1:14560"]
        );
        assert_eq!(
            split_args(r#"--defaults "C:\My Params\a.parm",b.parm -s2"#),
            [r"--defaults", r"C:\My Params\a.parm,b.parm", "-s2"]
        );
        assert_eq!(split_args(r#"--name """#), ["--name", ""]); // an empty quoted argument is kept
    }

    /// A custom `.elf` is copied to `custom\<name>.exe` and run with the extra arguments last;
    /// the stable runtime DLLs are still prepared (from the bundle here, so no network).
    #[test]
    #[cfg(windows)] // as above
    fn custom_binary_and_extra_arguments() {
        let base = std::env::temp_dir().join(format!("mcs-sitl-custom-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (bundle, root) = (base.join("bundle"), base.join("root"));
        fs::create_dir_all(bundle.join("params").join("models")).unwrap();
        for d in DLLS {
            fs::write(bundle.join(d), d.as_bytes()).unwrap();
        }
        fs::write(bundle.join("params").join("models").join("plane.parm"), b"ARSPD_USE 1\n").unwrap();
        let elf = base.join("MyPlane.elf");
        fs::write(&elf, b"my own build").unwrap();

        let sitl = Sitl::new(root.clone()).with_bundled(bundle);
        let opts = SitlOptions {
            vehicle: SitlVehicle::Plane,
            frame: None,
            channel: SitlChannel::Stable,
            home_lat: 41.86,
            home_lon: -87.61,
            home_alt: Some(180.0),
            heading: 0.0,
            speedup: 1,
            wipe: false,
            update: false,
            custom_binary: Some(elf.display().to_string()),
            params_file: None,
            extra_args: "--serial1 udpclient:127.0.0.1:14560".into(),
        };
        let messages = Mutex::new(Vec::new());
        let result = sitl.start(&opts, &|_, _| None, &|e| {
            if let SitlEvent::Status { message, .. } = e {
                messages.lock().unwrap().push(message);
            }
        });
        let err = result.expect_err("the dummy program can't actually run");
        assert!(err.contains("MyPlane.exe"), "{err}");
        let messages = messages.into_inner().unwrap();
        assert!(!messages.iter().any(|m| m.contains("Downloading")), "{messages:?}");
        assert_eq!(fs::read(root.join("custom").join("MyPlane.exe")).unwrap(), b"my own build");
        assert!(!root.join("PlaneStable").join("ArduPlane.exe").exists(), "stable binary not needed");
        for d in DLLS {
            assert!(root.join("PlaneStable").join(d).is_file(), "{d} prepared");
        }

        // A missing custom program is a clear error, not a download.
        let missing = SitlOptions {
            custom_binary: Some(base.join("nope.exe").display().to_string()),
            ..opts
        };
        let err = sitl.start(&missing, &|_, _| None, &|_| {}).unwrap_err();
        assert!(err.contains("not found"), "{err}");
        let _ = fs::remove_dir_all(&base);
    }

    /// The frame table: one row per frame, the serialized name is ArduPilot's frame name (its
    /// `-M` model, except "quad", which SITL calls "+"), each vehicle's default is its own and
    /// listed first, parameter files are under Tools/autotest, and no other model shares a
    /// working folder name with a vehicle.
    #[test]
    fn frame_table_is_consistent() {
        let vehicles = [
            SitlVehicle::Plane,
            SitlVehicle::QuadPlane,
            SitlVehicle::Copter,
            SitlVehicle::Heli,
            SitlVehicle::Rover,
            SitlVehicle::Boat,
        ];
        for (i, f) in FRAMES.iter().enumerate() {
            assert!(!FRAMES[..i].iter().any(|g| g.frame == f.frame), "{:?} listed twice", f.frame);
            let name = serde_json::to_value(f.frame).unwrap();
            let expected = if f.frame == SitlFrame::Quad { "quad" } else { f.model };
            assert_eq!(name, expected, "{:?}", f.frame);
            assert!(
                f.params.iter().all(|p| p.starts_with("models/") || p.starts_with("default_params/")),
                "{:?}",
                f.frame
            );
        }
        for v in vehicles {
            let default = preset(v).default_frame;
            let first = FRAMES.iter().find(|f| f.vehicle == v).unwrap();
            assert_eq!(first.frame, default, "{v:?}: its default is listed first");
            assert_eq!(frames().iter().filter(|f| f.vehicle == v && f.default).count(), 1);
        }
        let vehicle_dirs: Vec<String> = vehicles.iter().map(|v| format!("{v:?}").to_lowercase()).collect();
        for f in FRAMES.iter().filter(|f| preset(f.vehicle).default_frame != f.frame) {
            assert!(!vehicle_dirs.iter().any(|d| d.eq_ignore_ascii_case(f.model)), "{}", f.model);
        }
    }

    /// The user's parameter file goes last in `--defaults`, so its values win; a missing one, or
    /// one SITL would split at a comma, is a clear error.
    #[test]
    fn the_users_parameter_file_comes_after_the_frames() {
        let base = std::env::temp_dir().join(format!("mcs-sitl-params-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("a,b")).unwrap();
        let mine = base.join("Extra 300.param");
        fs::write(&mine, b"FLTMODE1,12\n").unwrap();
        let frame = [PathBuf::from(r"C:\sitl\plane.parm"), PathBuf::from(r"C:\sitl\plane-jet.parm")];
        assert_eq!(defaults_arg(&[], None).unwrap(), None);
        assert_eq!(defaults_arg(&frame, None).unwrap().unwrap(), r"C:\sitl\plane.parm,C:\sitl\plane-jet.parm");
        assert_eq!(
            defaults_arg(&frame, Some(&mine)).unwrap().unwrap(),
            format!(r"C:\sitl\plane.parm,C:\sitl\plane-jet.parm,{}", mine.display())
        );
        assert_eq!(defaults_arg(&[], Some(&mine)).unwrap().unwrap(), mine.display().to_string());
        let err = defaults_arg(&frame, Some(&base.join("nope.parm"))).unwrap_err();
        assert!(err.contains("not found"), "{err}");
        let comma = base.join("a,b").join("x.parm");
        fs::write(&comma, b"FLTMODE1 12\n").unwrap();
        let err = defaults_arg(&frame, Some(&comma)).unwrap_err();
        assert!(err.contains("comma"), "{err}");
        let _ = fs::remove_dir_all(&base);
    }

    /// SITL's model replaced by the relay's, the other arguments kept in order.
    #[test]
    fn the_model_argument_is_replaced() {
        let args = |s: &str| split_args(s);
        assert_eq!(
            with_model(&args("--uartC tcp:2 --model flightaxis:192.168.1.20"), "flightaxis:127.0.0.2"),
            args("--uartC tcp:2 --model flightaxis:127.0.0.2")
        );
        assert_eq!(
            with_model(&args("-Mplane --model=flightaxis -S"), "flightaxis:127.0.0.2"),
            args("-S --model flightaxis:127.0.0.2")
        );
        assert_eq!(with_model(&args("-M flightaxis"), "x"), args("--model x"));
    }

    #[test]
    fn model_in_extra_arguments() {
        let args = |s: &str| split_args(s);
        assert_eq!(model_arg(&args("--serial1 udp:1")), None);
        assert_eq!(model_arg(&args("--model flightaxis:192.168.1.20")), Some("flightaxis:192.168.1.20"));
        assert_eq!(model_arg(&args("--model=flightaxis")), Some("flightaxis"));
        assert_eq!(model_arg(&args("-M plane-jet")), Some("plane-jet"));
        assert_eq!(model_arg(&args("-Mplane-3d -s2")), Some("plane-3d"));
        assert_eq!(
            model_arg(&args("-M plane --model flightaxis:10.0.0.2")),
            Some("flightaxis:10.0.0.2"),
            "last wins"
        );

        assert_eq!(flightaxis_host("flightaxis"), Some("127.0.0.1"));
        assert_eq!(flightaxis_host("flightaxis:192.168.1.20"), Some("192.168.1.20"));
        assert_eq!(flightaxis_host("plane-jet"), None);
        assert_eq!(flightaxis_host("flightaxisx"), None);
    }

    /// The RealFlight check passes when something listens, and otherwise says what to turn on.
    #[test]
    fn realflight_link_check() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        check_flightaxis("127.0.0.1", port).unwrap();
        drop(listener);
        let err = check_flightaxis("127.0.0.1", port).unwrap_err();
        assert!(err.contains("RealFlight Link") && err.contains("Evolution"), "{err}");
        let err = check_flightaxis("rf-pc", port).unwrap_err();
        assert!(err.contains("IP address"), "{err}");
    }

    /// A frame from another vehicle is refused before anything is downloaded; a non-default frame
    /// gets its own working folder.
    #[test]
    fn frame_belongs_to_the_vehicle() {
        let sitl = Sitl::new(std::env::temp_dir().join(format!("mcs-sitl-frame-{}", std::process::id())));
        let opts = SitlOptions {
            vehicle: SitlVehicle::Plane,
            frame: Some(SitlFrame::Hexa),
            channel: SitlChannel::Stable,
            home_lat: 41.86,
            home_lon: -87.61,
            home_alt: Some(180.0),
            heading: 0.0,
            speedup: 1,
            wipe: false,
            update: false,
            custom_binary: None,
            params_file: None,
            extra_args: String::new(),
        };
        let err = sitl.start(&opts, &|_, _| None, &|_| {}).unwrap_err();
        assert!(err.contains("Hexa"), "{err}");

        let jet = SitlOptions {
            frame: Some(SitlFrame::PlaneJet),
            ..opts.clone()
        };
        assert!(sitl.run_dir(&jet).ends_with(Path::new("run").join("plane-jet")));
        let plane = SitlOptions {
            frame: Some(SitlFrame::Plane),
            ..opts.clone()
        };
        assert_eq!(sitl.run_dir(&plane), sitl.run_dir(&SitlOptions { frame: None, ..opts }));
    }
}
