//! The map benchmark: scripted views over made-up tiles, with short and very long tracks and
//! moving vehicles. Prints a table and closes the window.

use std::time::{Duration, Instant};

use eframe::egui::{Color32, Context};
use mcs_mission::{Mission, MissionItem};
use mcs_vehicle::vehicle::VehicleClass;

use crate::camera::{Camera, world};
use crate::map_view::MapView;
use crate::map_world::{MapWorld, VehicleUpdate};
use crate::motion::{Attitude, Fix};
use crate::terrain::Orbit;

const VEHICLES: u8 = 20;
const TRACKS_2D: &[usize] = &[0, 100_000, 1_000_000];
const TRACKS_3D: &[usize] = &[0, 100_000];
const WARM_UP: Duration = Duration::from_millis(1500);
const MEASURE: Duration = Duration::from_secs(4);
const CENTER: (f64, f64) = (41.85943, -87.608687);

#[derive(Clone, Copy, Debug)]
enum Scene {
    Still,
    Pan,
    Zoom,
    /// Zoomed out, turning.
    Globe,
    /// Around a point, looking over the mountains.
    Orbit,
    /// Low over the ground at 300 m/s: new terrain all the time.
    Fly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    TwoD,
    ThreeD,
}

impl Kind {
    fn steps(self) -> (&'static [Scene], &'static [usize]) {
        match self {
            Self::TwoD => (&[Scene::Still, Scene::Pan, Scene::Zoom, Scene::Globe], TRACKS_2D),
            Self::ThreeD => (&[Scene::Orbit, Scene::Fly], TRACKS_3D),
        }
    }
}

pub struct Bench {
    kind: Kind,
    step: usize,
    started: Option<Instant>,
    last_frame: Option<Instant>,
    last_fix: Option<Instant>,
    frames: Vec<f32>,
    cpu: Vec<f32>,
    rows: Vec<String>,
    began: Instant,
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    sorted.get(((sorted.len() as f32 - 1.0) * p).round() as usize).copied().unwrap_or(f32::NAN)
}

impl Bench {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            step: 0,
            started: None,
            last_frame: None,
            last_fix: None,
            frames: Vec::new(),
            cpu: Vec::new(),
            rows: Vec::new(),
            began: Instant::now(),
        }
    }

    /// Before each frame's map: move the view and vehicles. `cpu_ms` is the last frame's.
    /// False when done.
    pub fn frame(&mut self, shared: &mut MapWorld, map: &mut MapView, ctx: &Context, cpu_ms: Option<f32>) -> bool {
        let now = Instant::now();
        let (scenes, tracks) = self.kind.steps();
        if self.step >= scenes.len() * tracks.len() {
            return false;
        }
        let (Some(&scene), Some(&track)) = (scenes.get(self.step % scenes.len()), tracks.get(self.step / scenes.len())) else {
            return false;
        };
        map.set_three_d(self.kind == Kind::ThreeD, shared, ctx);
        let started = *self.started.get_or_insert_with(|| {
            shared.clear_lines();
            if track > 0 {
                shared.new_line(Color32::from_rgb(255, 0, 255), 2.5, &spiral(track));
            }
            now
        });
        let t = (now - started).as_secs_f64();
        let still = Camera::at(CENTER.0, CENTER.1, 14.3);
        let orbit = |x: f64, bearing: f64, tilt: f64, dist: f64| Orbit {
            pivot: [still.x + x, still.y],
            alt: map.three_d.as_ref().map_or(0.0, |t| t.orbit.alt),
            bearing,
            tilt,
            dist,
        };
        let view = match scene {
            Scene::Orbit => Some(orbit(0.0, t * 40.0, 15.0, 3000.0)),
            Scene::Fly => Some(orbit(300.0 * t / 30_000_000.0, 70.0, 12.0, 1500.0)),
            _ => None,
        };
        if let (Some(t), Some(o)) = (&mut map.three_d, view) {
            t.orbit = o;
        }
        map.globe = Some(matches!(scene, Scene::Globe));
        map.camera = match scene {
            Scene::Globe => Camera::at(CENTER.0, (t * 20.0).rem_euclid(360.0) - 180.0, 3.0),
            Scene::Pan => {
                // 800 px/s, as the MapLibre benchmark's drags.
                let mut c = still;
                c.pan_px(-800.0 * t, 0.0);
                c
            }
            Scene::Zoom => Camera::at(CENTER.0, CENTER.1, 13.0 + 3.0 * (t * 0.8).sin()),
            _ => still,
        };
        // Positions at 10 Hz, drawn smoothed every frame.
        if self.last_fix.is_none_or(|at| now - at > Duration::from_millis(100)) {
            self.last_fix = Some(now);
            let s = (now - self.began).as_secs_f64();
            for id in 1..=VEHICLES {
                let radius = 0.002 + 0.0008 * f64::from(id);
                let speed = 0.05;
                let (sin, cos) = (s * speed + f64::from(id)).sin_cos();
                let (lat, lon) = (CENTER.0 + radius * cos, CENTER.1 + radius * sin / CENTER.0.to_radians().cos());
                shared.update_vehicle(&VehicleUpdate {
                    sysid: id,
                    fix: Fix {
                        lat,
                        lon,
                        alt: 2500.0,
                        velocity: [
                            -radius * speed * sin * mcs_geo::EQUATOR_M_PER_DEG,
                            radius * speed * cos * mcs_geo::EQUATOR_M_PER_DEG,
                            0.0,
                        ],
                    },
                    attitude: Attitude {
                        angles: [20.0, 0.0, (s * speed + f64::from(id)).to_degrees() + 90.0],
                        rates: [0.0; 3],
                    },
                    at: now,
                    connected: true,
                    class: VehicleClass::Copter,
                    home: None,
                    nav: None,
                });
                shared.append_track(id, &[(world(lat, lon), 2500.0, f64::NAN)]);
            }
        }

        if now - started > WARM_UP {
            if let Some(last) = self.last_frame {
                self.frames.push((now - last).as_secs_f32() * 1000.0);
                self.cpu.extend(cpu_ms);
            }
            self.last_frame = Some(now);
        }
        if now - started > WARM_UP + MEASURE {
            self.finish_step(scene, track, map.tiles_drawn());
        }
        true
    }

    fn finish_step(&mut self, scene: Scene, track: usize, tiles: usize) {
        self.frames.sort_by(f32::total_cmp);
        self.cpu.sort_by(f32::total_cmp);
        let mean = self.frames.iter().sum::<f32>() / self.frames.len().max(1) as f32;
        self.rows.push(format!(
            "| {scene:?} | {track} | {tiles} | {:.0} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} |",
            1000.0 / mean,
            percentile(&self.frames, 0.5),
            percentile(&self.frames, 0.99),
            self.frames.last().copied().unwrap_or(f32::NAN),
            percentile(&self.cpu, 0.5),
            percentile(&self.cpu, 0.99),
        ));
        self.frames.clear();
        self.cpu.clear();
        (self.started, self.last_frame) = (None, None);
        self.step += 1;
    }

    pub fn print(&self, size_px: [f64; 2], adapter: &str, vsync: bool) {
        println!(
            "Map {:.0} x {:.0} px, {VEHICLES} vehicles at 10 Hz, {adapter}, vsync {}",
            size_px[0],
            size_px[1],
            if vsync { "on" } else { "off" }
        );
        println!("| Scene | Track points | Tiles drawn | FPS | Frame p50 ms | p99 | Worst | CPU p50 ms | CPU p99 |");
        println!("|---|---|---|---|---|---|---|---|---|");
        for r in &self.rows {
            println!("{r}");
        }
    }
}

/// A survey-like mission of `n` waypoints, all in the still view.
pub fn mission(n: usize) -> Mission {
    let side = (n as f64).sqrt().ceil().max(1.0) as usize;
    let at = |i: usize| {
        let (row, k) = (i / side, i % side);
        let k = if row % 2 == 0 { k } else { side - 1 - k };
        let (y, x) = (row as f64 / side as f64 - 0.5, k as f64 / side as f64 - 0.5);
        MissionItem {
            frame: crate::plan::RELATIVE,
            ..MissionItem::home(CENTER.0 + 0.03 * y, CENTER.1 + 0.07 * x, 100.0)
        }
    };
    Mission {
        home: Some(MissionItem::home(CENTER.0, CENTER.1, 180.0)),
        items: (0..n).map(at).collect(),
    }
}

/// A flight of `n` points, 5 m or so apart, all in view at the benchmark's zoom or near it.
fn spiral(n: usize) -> Vec<([f64; 2], f32)> {
    (0..n)
        .map(|i| {
            let k = i as f64 / n as f64;
            let a = k * std::f64::consts::TAU * (n as f64 / 2000.0);
            let r = 0.03 * k;
            (
                world(CENTER.0 + r * a.cos(), CENTER.1 + r * a.sin() / CENTER.0.to_radians().cos()),
                2000.0 + 1500.0 * k as f32,
            )
        })
        .collect()
}
