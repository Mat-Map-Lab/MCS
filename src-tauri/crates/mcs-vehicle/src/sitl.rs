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
//!
//! The installer can carry the stable simulators (`$INSTDIR\sitl\`: ArduPlane / ArduCopter /
//! ArduRover `.exe`, the cygwin DLLs, `params\…`; fetched at build time by
//! `scripts/fetch-sitl.mjs`). A missing stable binary or parameter file is copied from there
//! instead of downloaded, so SITL works on a PC without internet.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};


const BASE_URL: &str = "https://firmware.ardupilot.org/Tools/MissionPlanner/sitl/";
const PARAMS_URL: &str = "https://raw.githubusercontent.com/ArduPilot/ardupilot/master/Tools/autotest/";
/// The Cygwin DLLs the 64-bit SITL builds load (stable, beta and latest import cygwin1,
/// cyggcc_s-seh-1 and cygstdc++-6; cygstdc++-6 needs cygiconv-2 and cygintl-8). The server's
/// folders also hold 32-bit DLLs (cygatomic-1, cyggcc_s-1, cyggomp-1, cygquadmath-0, cygssp-0)
/// that these programs never load: not fetched.
const DLLS: &[&str] = &[
    "cyggcc_s-seh-1.dll",
    "cygiconv-2.dll",
    "cygintl-8.dll",
    "cygstdc++-6.dll",
    "cygwin1.dll",
];

/// The TCP port SITL's first serial port listens on (`--serial0 tcp:0`).
pub const SITL_TCP_PORT: u16 = 5760;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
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
    /// A SITL program of the user's own (Windows build, `.exe` or `.elf`) to run instead of the
    /// downloaded one; the vehicle still picks the model and default parameters.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub custom_binary: Option<String>,
    /// Extra command-line arguments, appended after MCS's own (as Mission Planner's "Extra
    /// command line"); split on spaces, "double quotes" keep spaces together.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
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
            bundled: None,
            child: Mutex::new(None),
            agent,
            #[cfg(windows)]
            job: job::KillOnClose::new(),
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
    /// `elevation(lat, lon)` gives the terrain height in metres when `home_alt` is not set
    /// (the app passes SRTM, `mcs_map::srtm::Srtm::elevation`).
    pub fn start(&self, opts: &SitlOptions, elevation: &dyn Fn(f64, f64) -> Option<f64>, on: &dyn Fn(SitlEvent)) -> Result<(), String> {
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
                    self.download(&url, &exe, &|frac| {
                        status(format!("Downloading {} simulator", p.binary), Some(frac))
                    })?;
                }
                exe
            }
        };

        // --- default parameters (best effort: SITL runs without them, just less tuned)
        let mut param_paths = Vec::new();
        for rel in p.params {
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
        let run_dir = self.root.join("run").join(format!("{:?}", opts.vehicle).to_lowercase());
        fs::create_dir_all(&run_dir).map_err(|e| e.to_string())?;
        let alt = opts
            .home_alt
            .or_else(|| elevation(opts.home_lat, opts.home_lon))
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
        args.extend(split_args(&opts.extra_args));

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
        let quote = |s: &str| if s.is_empty() || s.contains(char::is_whitespace) { format!("\"{s}\"") } else { s.to_string() };
        let command = std::iter::once(quote(&exe.display().to_string()))
            .chain(args.iter().map(|a| quote(a)))
            .collect::<Vec<_>>()
            .join(" ");
        on(SitlEvent::Started { pid: child.id(), command });
        *self.child.lock().unwrap() = Some(child);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A stable simulator shipped with the installer is copied in (with its DLLs and default
    /// parameters) instead of downloaded. The "binary" here is a dummy, so starting it fails
    /// after the copy, without touching the network.
    #[test]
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
            channel: SitlChannel::Stable,
            home_lat: 41.86,
            home_lon: -87.61,
            home_alt: Some(180.0),
            heading: 0.0,
            speedup: 1,
            wipe: false,
            update: false,
            custom_binary: None,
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
    fn extra_arguments_split_like_a_command_line() {
        assert_eq!(split_args(""), Vec::<String>::new());
        assert_eq!(split_args("  --serial1 udpclient:127.0.0.1:14560  "), ["--serial1", "udpclient:127.0.0.1:14560"]);
        assert_eq!(
            split_args(r#"--defaults "C:\My Params\a.parm",b.parm -s2"#),
            [r"--defaults", r"C:\My Params\a.parm,b.parm", "-s2"]
        );
        assert_eq!(split_args(r#"--name """#), ["--name", ""]); // an empty quoted argument is kept
    }

    /// A custom `.elf` is copied to `custom\<name>.exe` and run with the extra arguments last;
    /// the stable runtime DLLs are still prepared (from the bundle here, so no network).
    #[test]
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
            channel: SitlChannel::Stable,
            home_lat: 41.86,
            home_lon: -87.61,
            home_alt: Some(180.0),
            heading: 0.0,
            speedup: 1,
            wipe: false,
            update: false,
            custom_binary: Some(elf.display().to_string()),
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
        let missing = SitlOptions { custom_binary: Some(base.join("nope.exe").display().to_string()), ..opts };
        let err = sitl.start(&missing, &|_, _| None, &|_| {}).unwrap_err();
        assert!(err.contains("not found"), "{err}");
        let _ = fs::remove_dir_all(&base);
    }
}
