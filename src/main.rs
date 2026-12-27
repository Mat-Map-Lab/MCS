//! The MCS program: its command line, then the window (lib.rs).
// No console window beside a released program; its output still goes to the one it was started from.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// The browser's, as in lib.rs.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use mcs::bench::Kind;
use mcs::camera::Camera;
use mcs::data_dir;
use mcs::dock::{Panel, Screen};
use mcs::heights::{FakeHeights, MapHeights};
use mcs::messages::Inbox;
use mcs::script::Script;
use mcs::tiles::{FakeTiles, MapTiles};
use mcs::{Options, Sources, parse_link, run};
use mcs_vehicle::hub::Hub;

const USAGE: &str = "mcs [plan or log file] [--connect udp:14550] [--lan] [--view lat,lon,zoom] [--map satellite|street|topo|sectional]
           [--screen flight|mission|review|vehicle|simulate|settings] [--page id] [--panel title,title] [--3d bearing,tilt] [--fake-tiles] [--log file] [--plan file] [--fake-mission waypoints] [--bench | --bench-3d] [--vsync] [--scale times] [--do steps] [--screenshot file.png [--texts file.txt]] [--thread]";

/// Write to the console that started a program built without one of its own.
fn use_callers_console() {
    #[cfg(all(windows, not(debug_assertions)))]
    // SAFETY: no pointers; it fails harmlessly when there is no such console.
    let _ = unsafe { windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS) };
}

/// A plan given by itself: `mcs flight.mission`, or a file opened with MCS.
fn plan_file(args: &[String]) -> Option<PathBuf> {
    let first = PathBuf::from(args.first().filter(|a| !a.starts_with("--"))?);
    let ext = first.extension()?.to_str()?.to_ascii_lowercase();
    (["mission", "waypoints", "plan"].contains(&ext.as_str()) && first.is_file()).then_some(first)
}

fn main() -> ExitCode {
    use_callers_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    if has("--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    mcs::debug::syslog::install();
    // A trial of the translations (mcs_ui::i18n): no setting yet. Before anything makes a text.
    if let Ok(code) = std::env::var("MCS_LANGUAGE") {
        mcs_ui::i18n::set(&code);
    }
    let bench = if has("--bench-3d") {
        Some(Kind::ThreeD)
    } else {
        has("--bench").then_some(Kind::TwoD)
    };
    let camera = value("--view").and_then(|v| {
        let n: Vec<f64> = v.split(',').map(str::parse).collect::<Result<_, _>>().ok()?;
        Some(Camera::at(*n.first()?, *n.get(1)?, *n.get(2)?))
    });
    // A benchmark moves the view itself, and nothing is remembered of it.
    let camera = camera.or_else(|| bench.map(|_| Camera::at(41.85943, -87.608687, 15.0)));
    let options = Options {
        camera,
        map_type: value("--map").map(|m| match m.as_str() {
            "street" => "osm".into(),
            "topo" => "usgs-topo".into(),
            "satellite" => "open-sat".into(),
            "sectional" => "faa-sectional".into(),
            id => id.into(),
        }),
        connect: value("--connect").and_then(|s| parse_link(s, has("--lan"))),
        lan: has("--lan"),
        screen: match value("--screen").map(String::as_str) {
            Some("flight") => Some(Screen::Flight),
            Some("mission") => Some(Screen::Mission),
            Some("review") => Some(Screen::Review),
            Some("vehicle") => Some(Screen::Vehicle),
            Some("simulate") => Some(Screen::Simulate),
            Some("settings") => Some(Screen::Settings),
            _ => None,
        },
        page: value("--page").cloned(),
        panels: value("--panel").map_or(Vec::new(), |v| v.split(',').filter_map(Panel::named).collect()),
        bench,
        three_d: value("--3d").and_then(|v| {
            let (b, t) = v.split_once(',')?;
            Some((b.parse().ok()?, t.parse().ok()?))
        }),
        log: value("--log").map(PathBuf::from).or_else(mcs::review::startup_file),
        plan: value("--plan").map(PathBuf::from).or_else(|| plan_file(&args)),
        fake_mission: value("--fake-mission").and_then(|n| n.parse().ok()),
        vsync: bench.is_none() || has("--vsync"),
        scale: value("--scale").and_then(|s| s.parse().ok()),
        script: value("--do").and_then(|s| {
            let script = Script::parse(s);
            if script.is_none() {
                log::error!("--do: a step is not understood, so none is done: {s}");
            }
            script
        }),
        screenshot: value("--screenshot").map(PathBuf::from),
        texts: value("--texts").map(PathBuf::from),
    };
    init_network();
    let fake = bench.is_some() || has("--fake-tiles");
    let sources = if fake {
        Sources {
            tiles: Arc::new(FakeTiles::new(Duration::from_millis(20))),
            heights: Arc::new(FakeHeights),
        }
    } else {
        let (tiles, terrain) = data_dir::stores().clone();
        let (t, h) = (tiles.clone(), terrain.clone());
        mcs::net_ui::follow(move |online| {
            t.set_online(online);
            h.set_online(online);
        });
        Sources {
            tiles: Arc::new(MapTiles::new(tiles, terrain.clone())),
            heights: MapHeights::new(terrain, mcs::data_dir::terrain_changes),
        }
    };
    let inbox = Inbox::default().heard_by(mcs::spoken::heard);
    let events = inbox.clone();
    let hub = Arc::new(Hub::new(move |e| events.take(e)));
    if !fake {
        data_dir::answer_vehicles(&hub);
    }
    let result = if has("--thread") {
        // As the current app would open it: not from the main thread.
        std::thread::spawn(move || run(options, hub, inbox, sources).map_err(|e| e.to_string()))
            .join()
            .unwrap_or_else(|_| Err("the window's thread panicked".into()))
    } else {
        run(options, hub, inbox, sources).map_err(|e| e.to_string())
    };
    if let Err(e) = result {
        log::error!("the window closed: {e}");
        eprintln!("{e}");
        log::logger().flush();
        return ExitCode::FAILURE;
    }
    log::logger().flush();
    ExitCode::SUCCESS
}

/// The current app's network choices (the same file) and the administrator's policy hold here
/// too, from before the first request.
fn init_network() {
    mcs_net::set_app_version(env!("CARGO_PKG_VERSION"));
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
    let file = std::env::var_os("MCS_NETWORK_FILE")
        .map(PathBuf::from)
        .or_else(|| Some(mcs_util::app_dir::app_dir()?.join("network.json")));
    mcs_net::config::init(file, mcs_net::policy::load(exe_dir.as_deref()));
}
