//! What is made again when, and that odd plans neither panic nor draw nonsense. They need a GPU
//! (any, a software one too) and pass without one.

use std::sync::OnceLock;
use std::task::{Context, Poll, Waker};

use eframe::egui::{self, Pos2, pos2, vec2};
use eframe::egui_wgpu::{RenderState, RendererOptions, WgpuConfiguration, WgpuSetup, wgpu};
use mcs_mission::{Mission, MissionItem};

use super::*;
use crate::camera::Camera;
use crate::gpu::TileAtlas;
use crate::heights::FakeHeights;
use crate::mission::analysis::Rally;
use crate::plan::cmd;

fn wait<T>(f: impl Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    loop {
        match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

/// One device for all tests: started by several at once, Vulkan's loader crashes now and then.
fn device() -> Option<RenderState> {
    static ONE: OnceLock<Option<RenderState>> = OnceLock::new();
    let start = || {
        let config = WgpuConfiguration {
            wgpu_setup: WgpuSetup::without_display_handle(),
            ..Default::default()
        };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        wait(RenderState::create(&config, &instance, None, RendererOptions::default())).ok()
    };
    ONE.get_or_init(start).clone()
}

pub fn gpu() -> Option<(RenderState, MapGpu)> {
    let rs = device()?;
    let gpu = MapGpu::new(&rs, &TileAtlas::new(&rs, 16));
    Some((rs, gpu))
}

pub fn item(command: u16, lat: f64, lon: f64, param1: f64) -> MissionItem {
    MissionItem {
        command,
        frame: 3,
        param1,
        ..MissionItem::home(lat, lon, 100.0)
    }
}

pub fn list(plan: &mut Plan, k: MissionKind, items: Vec<MissionItem>) {
    let home = Some(MissionItem::home(40.0, -87.0, 200.0));
    plan.replace(k, Mission { home, items });
}

struct Bench {
    gpu: MapGpu,
    ctx: egui::Context,
    a: Analysis,
    layer: PlanLayer,
}

impl Bench {
    fn new() -> Option<Self> {
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        Some(Self {
            gpu: gpu()?.1,
            a: Analysis::new(Arc::new(FakeHeights), &crate::mission::waker(&ctx)),
            ctx,
            layer: PlanLayer::default(),
        })
    }

    fn frame(&mut self, plan: &Plan, camera: Camera, heights: Option<&Heights>) -> [Option<u64>; PARTS] {
        self.a
            .update(plan, None, Rally::Plan, &crate::mission::lengths(&self.ctx), &crate::mission::waker(&self.ctx));
        self.layer.sync(&self.gpu, plan, &self.a, false, [camera.zoom, camera.most_zoom()], heights);
        let project = |w: [f64; 2], _: f64| -> Option<Pos2> {
            let [x, y] = camera.to_px(w);
            Some(pos2(400.0 + x as f32, 300.0 + y as f32))
        };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        let mut out = self.ctx.run_ui(input, |ui| {
            self.layer.under(ui.painter(), &project, heights.is_none());
            self.layer.over(ui.painter(), &project);
        });
        out.textures_delta.clear();
        self.layer.parts.each_ref().map(|p| p.of)
    }
}

/// Which parts differ.
fn made(a: &[Option<u64>; PARTS], b: &[Option<u64>; PARTS]) -> Vec<usize> {
    (0..PARTS).filter(|i| a[*i] != b[*i]).collect()
}

#[test]
fn only_what_changed_is_made_again() {
    let Some(mut b) = Bench::new() else { return };
    let mut plan = Plan::default();
    let wps = (0..40).map(|i| item(16, 40.0 + f64::from(i) * 1e-3, -87.0, 0.0)).collect();
    list(&mut plan, MissionKind::Mission, wps);
    plan.add_circle(40.01, -87.0, true);
    let mut c = Camera::at(40.01, -87.0, 14.0);
    b.frame(&plan, c, None);
    let first = b.frame(&plan, c, None);
    assert_eq!(b.layer.tracks().count(), 3, "the path on its outline, and the fence");
    c.pan_px(100.0, 50.0);
    c.zoom += 0.1;
    assert_eq!(made(&first, &b.frame(&plan, c, None)), [0; 0], "panned, and zoomed a little");
    plan.lit_legs.0.insert(3);
    let lit = b.frame(&plan, c, None);
    assert_eq!(made(&first, &lit), [P::Lit as usize]);
    plan.add_rally(40.0, -87.01);
    let rally = made(&lit, &b.frame(&plan, c, None));
    assert!(rally.contains(&(P::Pins as usize)) && !rally.contains(&(P::Survey as usize)), "{rally:?}");
    b.layer.emphasis = [Emphasis::Quiet; 3];
    b.frame(&plan, c, None);
    let points: usize = b.layer.parts[P::Path as usize].tracks.iter().map(|t| t.line.len()).sum();
    assert!(points > 150, "in dashes: {points}");
}

#[test]
fn odd_plans() {
    let Some(mut b) = Bench::new() else { return };
    let heights = Heights::default();
    let odd = [f64::NAN, f64::INFINITY, 0.0, 90.0, -90.0, 180.0, -180.0, 1e9, 40.0];
    let mut plan = Plan::default();
    for command in [16, 18, 20, 82, 177, 31] {
        let all = odd.iter().flat_map(|a| odd.iter().map(|b| item(command, *a, *b, *a)));
        list(&mut plan, MissionKind::Mission, all.collect());
        for z in [2.0, 13.0, 22.0] {
            b.frame(&plan, Camera::at(40.0, 180.0, z), None);
        }
        b.frame(&plan, Camera::at(90.0, 0.0, 15.0), Some(&heights));
    }
    for command in [cmd::POLY_IN, cmd::POLY_OUT, cmd::CIRCLE_IN, cmd::RETURN] {
        let all = odd.iter().flat_map(|a| odd.iter().map(|b| item(command, *a, *b, *a)));
        list(&mut plan, MissionKind::Fence, all.collect());
        b.frame(&plan, Camera::at(40.0, 180.0, 10.0), None);
        b.frame(&plan, Camera::at(40.0, 180.0, 10.0), Some(&heights));
    }
    let bad = vec![[f64::NAN, 1.0], [40.0, 400.0]];
    plan.add_overlay(
        String::new(),
        String::new(),
        vec![Shape::Polygon {
            name: String::new(),
            outer: bad.clone(),
            holes: vec![vec![], bad],
            outer_alts: vec![],
            hole_alts: vec![],
            altitude_mode: AltitudeMode::RelativeToGround,
        }],
    );
    plan.edit_overlays(None, |all| all[0].color = "red".into());
    b.frame(&plan, Camera::at(40.0, 180.0, f64::NAN), Some(&heights));
    b.frame(&Plan::default(), Camera::at(0.0, 0.0, 2.0), None);
    assert_eq!(b.layer.tracks().count(), 0);
}

#[test]
fn a_shape_is_drawn_as_it_gets_its_corners() {
    let Some(mut b) = Bench::new() else { return };
    let mut plan = Plan::default();
    let view = Camera::at(40.0, -87.0, 12.0);
    let k = plan.start_shape(crate::plan::ShapeKind::Line, (40.0, -87.0));
    b.frame(&plan, view, None);
    assert_eq!(b.layer.tracks().count(), 0, "one point is no line");
    plan.add_shape_corner(k, None, (40.0, -86.99), None);
    b.frame(&plan, view, None);
    assert_eq!(b.layer.tracks().count(), 1);
    plan.undo();
    b.frame(&plan, view, None);
    assert_eq!(b.layer.tracks().count(), 0);
}

#[test]
fn a_jump_has_its_label_and_hover_text() {
    let Some(mut b) = Bench::new() else { return };
    let mut plan = Plan::default();
    let mut jump = item(177, 0.0, 0.0, 1.0);
    jump.param2 = 3.0;
    let items = vec![item(16, 40.0, -87.0, 0.0), item(16, 40.0, -86.99, 0.0), jump];
    list(&mut plan, MissionKind::Mission, items);
    b.frame(&plan, Camera::at(40.0, -86.995, 15.0), None);
    let text = b.layer.label_at(pos2(400.0, 300.0), None);
    assert_eq!(text, Some("DO_JUMP (item 3): back to item 1, 3 times"));
    // Too short on the screen for a label.
    b.frame(&plan, Camera::at(40.0, -86.995, 6.0), None);
    assert_eq!(b.layer.label_at(pos2(400.0, 300.0), None), None);
}

#[test]
fn legs_over_the_ground() {
    let floor = Floor {
        heights: None,
        seen: RefCell::default(),
    };
    let line = [(40.0, -87.0), (40.01, -87.0)];
    let up = rising(&line, 100.0, 200.0);
    assert!((up[0].1, up[1].1) == (100.0, 200.0));
    // Not known: evenly between the ends, with points to follow the ground later.
    let leg = over_ground(&line, 100.0, 50.0, 200.0, &floor);
    assert!(leg.len() > 20 && leg[0].1 == 100.0 && leg[leg.len() - 1].1 == 200.0);
}

/// Asked for by the map, worked out aside, drawn over the path, gone with its switch.
#[test]
fn the_expected_path_follows_its_switch() {
    const PARAMS: [(&str, f64); 4] = [
        ("AIRSPEED_CRUISE", 20.0),
        ("TECS_CLMB_MAX", 5.0),
        ("TECS_SINK_MAX", 5.0),
        ("ROLL_LIMIT_DEG", 45.0),
    ];
    let Some(mut b) = Bench::new() else { return };
    let mut plan = Plan::default();
    plan.family = mcs_mission::mission_commands::PLANE;
    let mut tight = item(17, 40.01, -87.0, 0.0);
    tight.param3 = 15.0;
    list(&mut plan, MissionKind::Mission, vec![item(16, 40.005, -87.0, 0.0), tight]);
    let c = Camera::at(40.01, -87.0, 14.0);
    b.frame(&plan, c, None);
    let without = b.layer.tracks().count();

    b.layer.show.expected = true;
    let update = |b: &mut Bench, loaded: bool| {
        let heights = b.a.heights().clone();
        let mission = || crate::mission::expected_path::Mission {
            home: plan.home().cloned(),
            rows: plan.rows().to_vec(),
            jumps: Vec::new(),
            loiters: b.a.loiters.clone(),
            rally: Vec::new(),
        };
        let param = |n: &str| PARAMS.iter().find(|p| loaded && p.0 == n).map(|p| p.1);
        let (family, revision) = (plan.family, b.a.revision);
        b.a.expected
            .update(family, loaded, &param, revision, &heights, &crate::mission::waker(&b.ctx), mission);
        b.layer.sync(&b.gpu, &plan, &b.a, false, [c.zoom; 2], None)
    };
    assert!(update(&mut b, true), "one more frame: nothing asked for it yet");
    let start = Instant::now();
    while b.layer.expected_of.is_none() && start.elapsed() < Duration::from_secs(20) {
        assert!(!update(&mut b, true), "its thread wakes the window");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(b.layer.tracks().count(), without + 2);
    let [label] = &b.layer.tight[..] else { panic!("one is too tight") };
    assert_eq!(label.text, "Too tight: min ~41 m");
    assert!(
        label
            .title
            .starts_with("Item 2: a 15 m circle is tighter than this aircraft turns: about 41 m at 20 m/s and its 45° bank limit")
    );
    update(&mut b, false);
    assert_eq!(b.layer.tracks().count(), without, "no parameters, no path");
    update(&mut b, true);
    assert_eq!(b.layer.tracks().count(), without + 2);
    b.layer.show.expected = false;
    update(&mut b, true);
    assert_eq!(b.layer.tracks().count(), without);
}

#[test]
fn long_legs_are_compared() {
    let Some(mut b) = Bench::new() else { return };
    let mut plan = Plan::default();
    plan.family = mcs_mission::mission_commands::PLANE;
    // From home a short one, then about 85 km due east.
    list(
        &mut plan,
        MissionKind::Mission,
        vec![item(16, 40.001, -87.0, 0.0), item(16, 40.001, -86.0, 0.0)],
    );
    let c = Camera::at(40.0, -86.5, 9.0);
    b.frame(&plan, c, None);
    let without = b.layer.tracks().count();
    b.layer.show.leg_lines = true;
    b.frame(&plan, c, None);
    assert_eq!(b.layer.tracks().count(), without + 8);
    let [gap] = &b.layer.gaps[..] else { panic!("one leg is long") };
    assert_eq!(gap.text, "119 m");
    assert!(gap.title.starts_with("Leg to item 2, ") && gap.title.contains("Plane 119 m"), "{}", gap.title);
    // Drawn where it flies: along the parallel, not north of it as the great circle is. A PX4
    // vehicle's line isn't known: the great circle, and ArduPilot's numbers aren't given as its.
    // How far north of the parallel its northernmost point is, on the map (world 0..1, y down).
    let north = |b: &Bench| world(40.001, 0.0)[1] - b.layer.path.iter().map(|p| p.0[1]).filter(|y| y.is_finite()).fold(1.0, f64::min);
    assert!(north(&b).abs() < 1e-9, "{}", north(&b));
    plan.autopilot = Some(Autopilot::Px4);
    plan.revision += 1;
    b.frame(&plan, c, None);
    assert!(north(&b) > 1e-6 && b.layer.gaps.is_empty(), "{}", north(&b));
    b.layer.show.leg_lines = false;
    b.frame(&plan, c, None);
    assert!(b.layer.gaps.is_empty() && b.layer.tracks().count() == without);
}

/// Where a copter's line starts from isn't known without a home: no number for it.
#[test]
fn without_a_home_a_copters_leg_has_no_number() {
    let Some(mut b) = Bench::new() else { return };
    let mut plan = Plan::default();
    plan.family = mcs_mission::mission_commands::COPTER;
    let items = vec![item(16, 50.0, 0.0, 0.0), item(16, 55.0, 10.0, 0.0)];
    plan.replace(MissionKind::Mission, Mission { home: None, items });
    b.layer.show.leg_lines = true;
    let c = Camera::at(52.0, 5.0, 6.0);
    b.frame(&plan, c, None);
    assert!(plan.home().is_none() && b.layer.gaps.is_empty());
    plan.set_home(50.0, 0.0, Some(0.0), None);
    b.frame(&plan, c, None);
    assert_eq!(b.layer.gaps.len(), 1);
}

/// A radius is as many meters beside the pole as elsewhere.
#[test]
fn circles_near_the_pole_have_their_size() {
    for lat in [0.0_f64, 60.0, 84.0, 88.0, 89.9] {
        let across = shapes::at((lat, 10.0 + 0.001), 0.0).0[0] - shapes::at((lat, 10.0), 0.0).0[0];
        let m = 0.001_f64.to_radians() * lat.to_radians().cos() * crate::mission::geo::EARTH_M;
        assert!((across / per_meter(lat) / m - 1.0).abs() < 1e-6, "{lat}");
    }
}

/// A PX4 leg near the pole goes on past the map's edge, where its great circle is. A selected leg's
/// band lies on it at the zoom it is seen at, not as coarse as for one far out.
#[test]
fn a_leg_over_the_arctic_is_whole() {
    let Some(mut b) = Bench::new() else { return };
    let mut plan = Plan::default();
    plan.autopilot = Some(Autopilot::Px4);
    list(
        &mut plan,
        MissionKind::Mission,
        vec![item(16, 83.672, -64.802, 0.0), item(16, 83.354, 80.433, 0.0)],
    );
    plan.lit_legs.0.insert(1);
    // How far the leg gets from its band, in pixels where the map is drawn largest.
    let off = |b: &Bench, c: Camera| {
        let band: Vec<[f64; 2]> = b.layer.parts[P::Lit as usize].tracks[0].line.world_points().collect();
        let to = |p: [f64; 2]| {
            let from = band.array_windows().map(|[a, b]| {
                let turn = |q: [f64; 2]| [(q[0] - p[0] + 0.5).rem_euclid(1.0) - 0.5, q[1] - p[1]];
                let (a, b) = (turn(*a), turn(*b));
                let d = [b[0] - a[0], b[1] - a[1]];
                let t = (-(a[0] * d[0] + a[1] * d[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0.0, 1.0);
                (a[0] + d[0] * t).hypot(a[1] + d[1] * t)
            });
            from.fold(1.0, f64::min)
        };
        let path = &b.layer.path[b.layer.legs[&1].clone()];
        path.iter().map(|p| to(p.0)).fold(0.0, f64::max) * 256.0 * c.most_zoom().exp2()
    };
    b.frame(&plan, Camera::at(84.0, 0.0, 1.0), None);
    let near = Camera::at(84.0, 0.0, 9.0);
    assert!(off(&b, near) > 10.0, "{}", off(&b, near));
    b.frame(&plan, near, None);
    assert!(off(&b, near) < 1.0, "{}", off(&b, near));
    // A globe seen from near the pole: as small a zoom as there is, but the leg is drawn large.
    let mut c = Camera::at(85.0, 0.0, 0.0);
    c.set_globe(true);
    c.zoom -= 3.5;
    b.frame(&plan, c, None);
    assert!(off(&b, c) < 1.0, "{}", off(&b, c));
    let north = b.layer.path.iter().map(|p| p.0[1]).filter(|y| y.is_finite()).fold(1.0, f64::min);
    let (lat, _) = crate::camera::lat_lon([0.0, north]);
    assert!((88.0..88.1).contains(&lat), "{lat}");
}

/// Waypoints beyond the map's tiles are where they are, and can be moved there.
#[test]
fn waypoints_near_the_pole_can_be_dragged() {
    let mut plan = Plan::default();
    list(&mut plan, MissionKind::Mission, vec![item(16, 84.9, 10.0, 0.0), item(16, 88.0, 10.0, 0.0)]);
    plan.select_all(MissionKind::Mission);
    plan.shift_selected(1.0, 5.0, 1);
    let at: Vec<_> = plan.rows().iter().map(|r| r.at()).collect();
    assert!((at[0].0 - 85.9).abs() < 1e-9 && (at[1].0 - 89.0).abs() < 1e-9 && at[1].1 == 15.0, "{at:?}");
}

/// A copter's leg more than half way round the world, the same latitude all along: its band is as
/// long as the leg.
#[test]
fn a_leg_the_long_way_round_is_lit_whole() {
    let Some(mut b) = Bench::new() else { return };
    let mut plan = Plan::default();
    plan.family = mcs_mission::mission_commands::COPTER;
    list(&mut plan, MissionKind::Mission, vec![item(16, 83.5, -65.0, 0.0), item(16, 83.5, 80.0, 0.0)]);
    plan.set_home(82.0, -115.0, Some(19.0), None);
    plan.lit_legs.0.insert(1);
    b.frame(&plan, Camera::at(80.0, 0.0, 2.0), None);
    let mut pen = Pen::default();
    let leg = b.layer.path.get(b.layer.legs[&1].clone()).unwrap();
    pen.piece(simpler(leg, 1e-3));
    let points: Vec<_> = pen.points.iter().filter(|p| finite(p)).collect();
    let round: f64 = points.windows(2).map(|w| shapes::east(w[0].0[0], w[1].0[0])).sum();
    assert!((round * 360.0 + 215.0).abs() < 0.01, "{}", round * 360.0);
    assert_eq!(pen.points.iter().filter(|p| !finite(p)).count(), 1, "in one piece");
}

/// Its colors take the place of the mission's line, only while they are of the mission as it is.
#[test]
fn antenna_los_colors_the_path() {
    let Some(mut b) = Bench::new() else { return };
    let mut plan = Plan::default();
    plan.set_home(40.0, -87.0, Some(900.0), None);
    list(
        &mut plan,
        MissionKind::Mission,
        vec![item(16, 40.01, -87.0, 100.0), item(16, 40.02, -87.0, 100.0)],
    );
    let c = Camera::at(40.01, -87.0, 14.0);
    b.frame(&plan, c, None);
    b.layer.show.los = true;
    let gcs = plan.gcs().clone();
    let update = |b: &mut Bench, plan: &Plan| {
        let wake = crate::mission::waker(&b.ctx);
        b.a.check_los(plan, &gcs, None, None, Duration::ZERO, &wake);
        b.layer.sync(&b.gpu, plan, &b.a, false, [c.zoom; 2], None);
    };
    let start = Instant::now();
    while b.layer.los_of.is_none() && start.elapsed() < Duration::from_secs(20) {
        update(&mut b, &plan);
        std::thread::sleep(Duration::from_millis(5));
    }
    let f = b.layer.los_of.clone().expect("checked");
    let kinds = super::super::los::KINDS.iter().filter(|k| f.lines.iter().any(|l| l.0 == **k)).count();
    let path = |b: &Bench| b.layer.parts[P::Path as usize].tracks.len() + b.layer.blocked().count();
    assert_eq!(path(&b), 1 + kinds);
    // Changed: the mission's own line until it is checked again.
    plan.set_home(40.0, -87.001, Some(900.0), None);
    b.a.update(
        &plan,
        None,
        crate::mission::analysis::Rally::Plan,
        &crate::mission::lengths(&b.ctx),
        &crate::mission::waker(&b.ctx),
    );
    update(&mut b, &plan);
    assert!(b.layer.los_of.is_none());
    assert_eq!(path(&b), 2);
}

/// A line over the edge of a world map goes on from the other one: not found on the way back between them.
#[test]
fn a_line_over_the_edge_is_near_only_where_it_is_drawn() {
    let camera = Camera::at(0.0, 0.0, 2.0);
    let project = |w: [f64; 2], _: f64| -> Option<Pos2> {
        let [x, y] = camera.to_px(w);
        Some(pos2(x as f32, y as f32))
    };
    let line = [170.0, -170.0].map(|lon| (world(0.0, lon), 0.0));
    let far = |x: f32| super::distance(&line, pos2(x, 0.0), &project, Some(1024.0));
    assert!(far(0.0) > 480.0, "{}", far(0.0));
    for x in [500.0, 520.0, -500.0, -520.0] {
        assert!(far(x) < 0.01, "{x}: {}", far(x));
    }
}
