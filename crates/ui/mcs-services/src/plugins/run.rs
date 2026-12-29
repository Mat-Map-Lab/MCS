//! Running a plugin once (src-tauri/src/plugins.rs): a fresh run folder with what its manifest
//! asks for (the mission as `mission.waypoints`, terrain by MCS's own downloader, `job.json`), its
//! program under the supervisor, its lines kept for the page.

use mcs_ui::tr;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mcs_geo::EQUATOR_M_PER_DEG as M_PER_DEG;
use mcs_map::srtm::{self, Srtm, Terrain};
use mcs_plugin::manifest::{self, PluginInput, PluginManifest, PluginUi};
use mcs_plugin::registry::PluginInfo;
use mcs_plugin::run::{Ended, RunSpec, Stream};
use mcs_plugin::service::MAX_MESSAGE;
use mcs_plugin::view::{self, View};
use mcs_util::sync::lock;
use mcs_vehicle::mission::{Mission, MissionItem};
use mcs_vehicle::wpfile;
use serde_json::json;

use super::host::Host;

/// How long to wait for missing terrain squares to download.
const TERRAIN_WAIT: Duration = Duration::from_secs(180);
/// Lines of a run kept.
pub const LOG_LINES: usize = 500;
/// Lines of a run written to the system log.
const SYSTEM_LOG_LINES: usize = 200;

/// Who wrote a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Out,
    Err,
    /// MCS, about the run.
    Mcs,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub by: By,
    pub text: String,
    /// Local time it arrived.
    pub at: String,
}

/// What a run made for the user.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// For its panel.
    View(Arc<View>),
    /// A page for the browser, in the run folder.
    Page,
}

/// The last run of a plugin.
#[derive(Debug, Clone, Default)]
pub struct Run {
    pub running: bool,
    /// The latest line, or why it failed.
    pub status: String,
    pub failed: bool,
    pub log: Arc<VecDeque<Line>>,
    pub result: Option<Outcome>,
    pub cancel: Arc<AtomicBool>,
}

fn change(host: &Host, id: &str, f: impl FnOnce(&mut Run)) {
    f(lock(&host.runs).entry(id.into()).or_default());
    host.changed();
}

fn say(host: &Host, id: &str, by: By, text: &str) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let t = mcs_util::local_time::from_unix_local(now);
    let line = Line {
        by,
        text: text.into(),
        at: format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second),
    };
    change(host, id, |r| {
        r.status = line.text.clone();
        let log = Arc::make_mut(&mut r.log);
        if log.len() >= LOG_LINES {
            log.pop_front();
        }
        log.push_back(line);
    });
}

/// Run plugin `id` on PLAN's mission, on a thread of its own; one run of it at a time.
pub fn start(host: &Arc<Host>, id: &str) -> Result<(), String> {
    let info = host.registry.find(id)?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut runs = lock(&host.runs);
        let r = runs.entry(id.into()).or_default();
        if r.running {
            return Ok(());
        }
        *r = Run {
            running: true,
            status: tr!("plugin run status" => "Starting").into(),
            cancel: cancel.clone(),
            ..Run::default()
        };
    }
    host.changed();
    let (h, name) = (host.clone(), id.to_string());
    let spawned = std::thread::Builder::new().name("plugin-run".into()).spawn(move || {
        // Whatever goes wrong in here, the run is over afterwards.
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&h, &name, &info, &cancel)));
        finish(&h, &name, done.unwrap_or_else(|_| Err("MCS had a problem running it".into())));
    });
    if let Err(e) = spawned {
        finish(host, id, Err(e.to_string()));
    }
    Ok(())
}

fn finish(host: &Host, id: &str, done: Result<Done, String>) {
    if let Err(e) = &done {
        log::warn!("plugin {id}: {e}");
        say(host, id, By::Mcs, e);
    }
    change(host, id, |r| {
        r.running = false;
        r.failed = done.is_err();
        (r.status, r.result) = match done {
            Ok(d) => (tr!("Done in {seconds} s", seconds = format!("{:.1}", d.seconds)), d.result),
            Err(e) => (e, None),
        };
    });
}

pub fn cancel(host: &Host, id: &str) {
    if let Some(r) = lock(&host.runs).get(id) {
        r.cancel.store(true, Ordering::SeqCst);
    }
}

fn path(p: &Path) -> String {
    p.display().to_string()
}

fn write(p: &Path, text: &str) -> Result<(), String> {
    std::fs::write(p, text).map_err(|e| format!("{}: {e}", p.display()))
}

struct Done {
    seconds: f64,
    result: Option<Outcome>,
}

/// What it wrote for the user, if its manifest says it does.
fn result(m: &PluginManifest, dir: &Path) -> Result<Option<Outcome>, String> {
    use std::io::Read;
    let Some(name) = &m.result else { return Ok(None) };
    let path = dir.join(name);
    if !path.is_file() {
        return Err(format!("{} finished but wrote no {name} in its run folder", m.name));
    }
    if m.ui != Some(PluginUi::Panel {}) {
        return Ok(Some(Outcome::Page));
    }
    let wrong = |e: String| format!("{}'s result can't be shown: {name}: {e}", m.name);
    let mut text = String::new();
    let file = std::fs::File::open(&path).map_err(|e| wrong(e.to_string()))?;
    file.take(MAX_MESSAGE as u64 + 1).read_to_string(&mut text).map_err(|e| wrong(e.to_string()))?;
    if text.len() > MAX_MESSAGE {
        return Err(wrong("over 1 MiB".into()));
    }
    view::read_result(&text).map(|v| Some(Outcome::View(Arc::new(v)))).map_err(wrong)
}

fn run(host: &Host, id: &str, info: &PluginInfo, cancel: &AtomicBool) -> Result<Done, String> {
    let started = Instant::now();
    let m = info.manifest.as_ref().ok_or("no manifest")?;
    let exe = PathBuf::from(info.exe.as_ref().ok_or("its program is missing")?);
    let mcs = |line: &str| say(host, id, By::Mcs, line);
    mcs(tr!("plugin run status" => "Preparing"));

    // Fresh: nothing left from the last run can be mistaken for this one's.
    let dir = host.runs_dir.join(id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("could not clear {}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let job_path = dir.join("job.json");
    let mut builtin = BTreeMap::from([("run", path(&dir)), ("plugin", info.dir.clone()), ("job", path(&job_path))]);
    let mut job = serde_json::Map::new();
    job.insert("protocol".into(), json!(manifest::PROTOCOL));
    job.insert("plugin".into(), json!(id));
    job.insert("run".into(), json!(dir));
    let gets = |i: PluginInput| m.inputs.contains(&i);
    let mission = gets(PluginInput::Mission).then(|| host.planned.get());
    let points = mission.as_ref().map(nav_points).unwrap_or_default();
    if let Some(mission) = &mission {
        if points.len() < 2 {
            return Err("This plugin needs a mission with a home position and at least one waypoint (MISSION).".into());
        }
        let wp = dir.join("mission.waypoints");
        write(&wp, &wpfile::write(mission))?;
        builtin.insert("mission", path(&wp));
        job.insert("mission".into(), json!(wp));
        if let Some(h) = &mission.home {
            job.insert("home".into(), json!({ "lat": h.x, "lon": h.y, "altM": h.z }));
        }
    }
    if gets(PluginInput::Terrain) {
        // Plugins read `.hgt` files: always SRTM, whichever terrain the user chose.
        let srtm = Srtm::at_default_dir();
        let ocean = !points.is_empty() && fetch_terrain(&srtm, &points, m.terrain_margin_m, cancel, &mcs)?;
        builtin.insert("terrainDir", path(&srtm.dir()));
        job.insert("terrainDir".into(), json!(srtm.dir()));
        job.insert("terrainHasOcean".into(), json!(ocean));
    }
    job.insert("params".into(), json!(info.values));
    write(&job_path, &format!("{:#}", serde_json::Value::Object(job)))?;

    let args = m.expand_args(&builtin, &info.values);
    log::info!("plugin {id}: {} {}", exe.display(), args.join(" "));
    mcs(&tr!("Starting {name}", name = m.name));
    let spec = RunSpec {
        exe,
        args,
        cwd: dir.clone(),
        timeout: Duration::from_secs(m.timeout_s.into()),
        env: vec![
            // Python buffers output into a pipe: lines would only arrive at the end.
            ("PYTHONUNBUFFERED".into(), "1".into()),
            ("MCS_PLUGIN_RUN".into(), path(&dir)),
            ("MCS_PLUGIN_JOB".into(), path(&job_path)),
        ],
    };
    let mut logged = 0;
    let mut errors = VecDeque::new();
    let ended = host.supervisor.run(&spec, cancel, |stream, line| {
        logged += 1;
        let error = stream == Stream::Stderr;
        say(host, id, if error { By::Err } else { By::Out }, line);
        if logged <= SYSTEM_LOG_LINES {
            log::log!(if error { log::Level::Warn } else { log::Level::Info }, "plugin {id}: {line}");
        }
        if error {
            errors.push_back(line.to_string());
            if errors.len() > 10 {
                errors.pop_front();
            }
        }
    })?;
    let (name, seconds) = (&m.name, started.elapsed().as_secs_f64());
    match ended {
        Ended::Exited(Some(0)) => {
            let result = result(m, &dir)?;
            mcs(&tr!("Done in {seconds} s", seconds = format!("{:.1}", seconds)));
            Ok(Done { seconds, result })
        }
        Ended::Exited(code) => {
            let why = manifest::explain_exit(&spec.exe, code).unwrap_or_else(|| {
                if errors.is_empty() {
                    format!("it stopped with exit code {}", code.map_or("none".into(), |c| c.to_string()))
                } else {
                    Vec::from(errors).join("\n")
                }
            });
            Err(format!("{name} failed: {why}"))
        }
        Ended::TimedOut => Err(format!("{name} took over {} s and was stopped", m.timeout_s)),
        Ended::Canceled => Err("Canceled".into()),
    }
}

/// Home and every navigation point with a position (lat, lon in degrees).
fn nav_points(mission: &Mission) -> Vec<(f64, f64)> {
    const GLOBAL_FRAMES: [u8; 6] = [0, 3, 5, 6, 10, 11];
    // MAV_CMD_NAV_* (16-95) in a global frame, not 0,0 ("here" on TAKEOFF).
    let positional = |i: &&MissionItem| (16..=95).contains(&i.command) && GLOBAL_FRAMES.contains(&i.frame) && (i.x != 0.0 || i.y != 0.0);
    let all = mission.home.iter().chain(&mission.items);
    all.filter(positional).map(|i| (i.x, i.y)).collect()
}

/// The 1° terrain squares around `points` (with `margin_m`), downloaded first when missing and the
/// maps are online. Whether any of them is ocean (no tile exists).
fn fetch_terrain(srtm: &Srtm, points: &[(f64, f64)], margin_m: f64, cancel: &AtomicBool, say: &dyn Fn(&str)) -> Result<bool, String> {
    let (mut s, mut n, mut w, mut e) = (90.0_f64, -90.0_f64, 180.0_f64, -180.0_f64);
    for &(lat, lon) in points {
        (s, n, w, e) = (s.min(lat), n.max(lat), w.min(lon), e.max(lon));
    }
    let pad_lat = margin_m / M_PER_DEG;
    let pad_lon = margin_m / (M_PER_DEG * f64::midpoint(s, n).to_radians().cos().max(0.05));
    let (s, n, w, e) = ((s - pad_lat).max(-90.0), (n + pad_lat).min(89.999), w - pad_lon, e + pad_lon);
    let mut ocean = false;
    let mut offline = Vec::new();
    for la in s.floor() as i32..=n.floor() as i32 {
        for lo in w.floor() as i32..=e.floor() as i32 {
            let name = srtm::tile_name(la, lo);
            let waited = Instant::now();
            let mut said = false;
            loop {
                if cancel.load(Ordering::SeqCst) {
                    return Err("Canceled".into());
                }
                match srtm.lookup(f64::from(la) + 0.5, f64::from(lo) + 0.5, true) {
                    Terrain::Downloading if waited.elapsed() < TERRAIN_WAIT => {
                        if !said {
                            say(&tr!("Downloading terrain {name}", name));
                            said = true;
                        }
                        std::thread::sleep(Duration::from_millis(500));
                        continue;
                    }
                    Terrain::Downloading => return Err(format!("Terrain {name} is still downloading; try again shortly.")),
                    Terrain::Ocean => ocean = true,
                    Terrain::Offline => offline.push(name),
                    // Missing at the center can be a void in a tile that is there: plugins fill those.
                    Terrain::Height(_) | Terrain::Missing => {}
                }
                break;
            }
        }
    }
    if offline.is_empty() {
        return Ok(ocean);
    }
    Err(format!(
        "Terrain {} is not on this PC and it can't be downloaded now (MCS is offline, or ArduPilot terrain is off in SETTINGS > Online services): go \
         online, or copy the tiles into {}.",
        offline.join(", "),
        srtm.dir().display()
    ))
}
