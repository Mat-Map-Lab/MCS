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
//!   `run\<vehicle>\`   per-vehicle working dir (EEPROM, logs, `sitl.log` with console output)

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::srtm::Srtm;

const BASE_URL: &str = "https://firmware.ardupilot.org/Tools/MissionPlanner/sitl/";
const PARAMS_URL: &str = "https://raw.githubusercontent.com/ArduPilot/ardupilot/master/Tools/autotest/";
const DLLS: &[&str] = &[
    "cygatomic-1.dll",
    "cyggcc_s-1.dll",
    "cyggcc_s-seh-1.dll",
    "cyggomp-1.dll",
    "cygiconv-2.dll",
    "cygintl-8.dll",
    "cygquadmath-0.dll",
    "cygssp-0.dll",
    "cygstdc++-6.dll",
    "cygwin1.dll",
];

/// The TCP port SITL's first serial port listens on (`--serial0 tcp:0`).
pub const SITL_TCP_PORT: u16 = 5760;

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
    model: &'static str,
    /// Default parameter files (paths under Tools/autotest/), from ArduPilot's vehicleinfo.json.
    params: &'static [&'static str],
    stable_dir: &'static str,
}

fn preset(v: SitlVehicle) -> Preset {
    match v {
        SitlVehicle::Plane => Preset {
            binary: "ArduPlane",
            model: "plane",
            params: &["models/plane.parm"],
            stable_dir: "PlaneStable",
        },
        SitlVehicle::QuadPlane => Preset {
            binary: "ArduPlane",
            model: "quadplane",
            params: &["default_params/quadplane.parm"],
            stable_dir: "PlaneStable",
        },
        SitlVehicle::Copter => Preset {
            binary: "ArduCopter",
            model: "+",
            params: &["default_params/copter.parm"],
            stable_dir: "CopterStable",
        },
        SitlVehicle::Heli => Preset {
            binary: "ArduHeli",
            model: "heli",
            params: &["default_params/copter-heli.parm"],
            stable_dir: "CopterStable",
        },
        SitlVehicle::Rover => Preset {
            binary: "ArduRover",
            model: "rover",
            params: &["default_params/rover.parm"],
            stable_dir: "RoverStable",
        },
        SitlVehicle::Boat => Preset {
            binary: "ArduRover",
            model: "motorboat",
            params: &["default_params/rover.parm", "default_params/motorboat.parm"],
            stable_dir: "RoverStable",
        },
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SitlOptions {
    pub vehicle: SitlVehicle,
    pub channel: SitlChannel,
    pub home_lat: f64,
    pub home_lon: f64,
    /// Ground altitude AMSL; `None` = look it up in the SRTM cache (0 if missing).
    pub home_alt: Option<f64>,
    pub heading: f64,
    pub speedup: u32,
    /// Reset parameters/EEPROM to defaults.
    pub wipe: bool,
    /// Re-download the binary even if one is cached.
    pub update: bool,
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
    child: Mutex<Option<Child>>,
    agent: ureq::Agent,
    #[cfg(windows)]
    job: Option<job::KillOnClose>,
}

impl Sitl {
    pub fn new(root: PathBuf) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build()
            .into();
        Self {
            root,
            child: Mutex::new(None),
            agent,
            #[cfg(windows)]
            job: job::KillOnClose::new(),
        }
    }

    /// `%LOCALAPPDATA%\MCS\sitl`.
    pub fn default_root() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("MCS")
            .join("sitl")
    }

    pub fn is_running(&self) -> bool {
        let mut guard = self.child.lock().unwrap();
        match guard.as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(None)),
            None => false,
        }
    }

    /// If the simulator has exited, take it and return a description.
    pub fn poll_exit(&self) -> Option<String> {
        let mut guard = self.child.lock().unwrap();
        let status = guard.as_mut()?.try_wait().ok()??;
        *guard = None;
        Some(format!("simulator exited ({status})"))
    }

    pub fn stop(&self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    /// Download what's needed and launch the simulator (replacing any running one).
    pub fn start(&self, opts: &SitlOptions, srtm: &Srtm, on: &dyn Fn(SitlEvent)) -> Result<(), String> {
        self.stop();
        let p = preset(opts.vehicle);
        let status = |m: String, progress: Option<f32>| on(SitlEvent::Status { message: m, progress });

        // --- binaries
        let (channel_dir, url_dir) = match opts.channel {
            SitlChannel::Latest => ("latest", String::new()),
            SitlChannel::Beta => ("beta", "Beta/".to_string()),
            SitlChannel::Stable => (p.stable_dir, format!("{}/", p.stable_dir)),
        };
        let bin_dir = self.root.join(channel_dir);
        fs::create_dir_all(&bin_dir).map_err(|e| format!("create {}: {e}", bin_dir.display()))?;
        let exe = bin_dir.join(format!("{}.exe", p.binary));
        if opts.update || !exe.exists() {
            let url = format!("{BASE_URL}{url_dir}{}.elf", p.binary);
            self.download(&url, &exe, &|frac| {
                status(format!("Downloading {} simulator", p.binary), Some(frac))
            })?;
        }
        for (i, dll) in DLLS.iter().enumerate() {
            let path = bin_dir.join(dll);
            if opts.update || !path.exists() {
                status(format!("Downloading runtime files ({}/{})", i + 1, DLLS.len()), None);
                self.download(&format!("{BASE_URL}{url_dir}{dll}"), &path, &|_| {})?;
            }
        }

        // --- default parameters (best effort: SITL runs without them, just less tuned)
        let mut param_paths = Vec::new();
        for rel in p.params {
            let path = self.root.join("params").join(rel.replace('/', "\\"));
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
        let run_dir = self.root.join("run").join(format!("{:?}", opts.vehicle).to_lowercase());
        fs::create_dir_all(&run_dir).map_err(|e| e.to_string())?;
        let alt = opts
            .home_alt
            .or_else(|| srtm.elevation(opts.home_lat, opts.home_lon))
            .unwrap_or(0.0);
        let mut args: Vec<String> = vec![
            format!("-M{}", p.model),
            format!("-O{:.7},{:.7},{:.1},{:.0}", opts.home_lat, opts.home_lon, alt, opts.heading),
            format!("-s{}", opts.speedup.max(1)),
            "--serial0".into(),
            "tcp:0".into(),
        ];
        if !param_paths.is_empty() {
            args.push("--defaults".into());
            args.push(
                param_paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(","),
            );
        }
        if opts.wipe {
            args.push("--wipe".into());
        }

        let log_path = run_dir.join("sitl.log");
        let log = File::create(&log_path).map_err(|e| format!("{}: {e}", log_path.display()))?;
        let path_env = format!(
            "{};{}",
            bin_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        );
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
        let command = format!("{} {}", exe.display(), args.join(" "));
        on(SitlEvent::Started { pid: child.id(), command });
        *self.child.lock().unwrap() = Some(child);
        Ok(())
    }

    /// Last lines of the running/last simulator's console output (for error messages).
    pub fn log_tail(&self, vehicle: SitlVehicle, lines: usize) -> String {
        let path = self.root.join("run").join(format!("{vehicle:?}").to_lowercase()).join("sitl.log");
        let text = fs::read_to_string(path).unwrap_or_default();
        let all: Vec<&str> = text.lines().collect();
        all[all.len().saturating_sub(lines)..].join("\n")
    }

    fn download(&self, url: &str, dest: &Path, progress: &dyn Fn(f32)) -> Result<(), String> {
        let mut resp = self
            .agent
            .get(url)
            .call()
            .map_err(|e| format!("download {url}: {e}"))?;
        let total = resp.body().content_length();
        let mut reader = resp.body_mut().as_reader();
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
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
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

impl Drop for Sitl {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Windows job object with "kill on close": processes assigned to it are terminated by the OS
/// as soon as MCS exits for any reason (normal exit, crash, or being force-killed), so a
/// simulator can never be left running in the background.
#[cfg(windows)]
mod job {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };

    pub struct KillOnClose(HANDLE);
    // The handle is only used through thread-safe Win32 calls.
    unsafe impl Send for KillOnClose {}
    unsafe impl Sync for KillOnClose {}

    impl KillOnClose {
        pub fn new() -> Option<Self> {
            // SAFETY: plain Win32 calls with valid pointers; the handle is owned by Self.
            unsafe {
                let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if h.is_null() {
                    return None;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    h,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const core::ffi::c_void,
                    std::mem::size_of_val(&info) as u32,
                );
                if ok == 0 {
                    CloseHandle(h);
                    return None;
                }
                Some(Self(h))
            }
        }

        pub fn assign(&self, child: &std::process::Child) -> bool {
            // SAFETY: both handles are valid for the duration of the call.
            unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) != 0 }
        }
    }

    impl Drop for KillOnClose {
        fn drop(&mut self) {
            // SAFETY: we own the handle.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
