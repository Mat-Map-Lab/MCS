//! What follows from a plan's mission: its legs, loiter circles, jumps, curves and the check
//! against the ground. Worked out once per change, for the table, the map and the graph alike.

use std::collections::{BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;

use mcs_map::terrain_source::GroundSource;
use mcs_mission::MissionKind;
use mcs_mission::mission_commands::{COPTER, PLANE};
use mcs_mission::missionfile::GroundStations;

use super::Wake;
use super::expected_path::{Follower, Mission};
use super::fallbacks::fallback_params;
use super::geo::{self, LatLon, PathPoint};
use super::ground_check::{Ground, GroundCheck, GroundCheckResult, GroundMark, Length, Options, Request};
use super::jumps::{ExtraLine, JumpLine, ReturnLeg, extra_lines, mission_jumps};
use super::leg_path::LegPath;
use super::los::{self, Aircraft, Ask, Los};
use super::radii::{RadiusCircle, mission_radii};
use super::spline::{path_curves, spline_stops};
use super::terrain_legs::{
    ClimbLimits, LoiterPaths, TerrainOff, VehicleModel, Visit, clearance_of, climb_limits, flown_visits, has_terrain_waypoint, loiter_arc, loiter_paths,
    terrain_off_for,
};
use crate::plan::{Item, Plan};
use mcs_platform::settings::Key;

/// Closer to the ground than this (m) is marked; the same setting as the app's.
pub const CLEARANCE: Key<Option<f64>> = Key::new("plan.clearance", || None);
/// ArduPilot's DO_JUMPs count home as 0.
pub const FIRST_SEQ: u16 = 1;

/// The rally points a RETURN_TO_LAUNCH may go to.
#[derive(Clone, Copy, PartialEq)]
pub enum Rally {
    /// The plan's own.
    Plan,
    /// The vehicle's (its list in `Plan`), read or not yet.
    Vehicle { read: bool },
}

/// The shown vehicle's parameters.
pub trait VehicleParams {
    fn connected(&self) -> bool;
    /// Its full list was read.
    fn loaded(&self) -> bool;
    /// From the full list.
    fn listed(&self, name: &str) -> Option<f64>;
    /// From the full list, else as read by name.
    fn get(&self, name: &str) -> Option<f64>;
}

/// Lengths (m) as the user reads them, in whole numbers.
pub struct Lengths {
    pub distance: Length,
    pub altitude: Length,
}

pub struct Analysis {
    of: Option<u64>,
    checked_of: Option<u64>,
    /// The mission and the rally points it was worked out from.
    lists: [u64; 2],
    /// Goes up when anything but the ground check changed.
    pub revision: u64,
    /// The vehicle's parameters that matter here, as far as known.
    pub params: HashMap<String, f64>,
    /// How the vehicle planned for flies a leg.
    pub leg_path: LegPath,
    pub path: Vec<PathPoint>,
    /// The leg to each row.
    pub legs: Vec<Option<geo::Leg>>,
    pub circles: Vec<RadiusCircle>,
    pub loiters: LoiterPaths,
    pub jumps: Vec<JumpLine>,
    /// Every leg as flown, jumps and the return included.
    pub visits: Vec<Visit>,
    /// Curved legs, by the row they go to.
    pub curves: HashMap<usize, Vec<LatLon>>,
    /// Rows where a copter stops on its spline path (`SPLINE_STOP_NOTE`).
    pub spline_stops: BTreeSet<usize>,
    /// Loiters flown less than once round: the part flown, by row.
    pub arcs: HashMap<usize, Vec<LatLon>>,
    /// Jumps and the return, as drawn.
    pub extra: Vec<ExtraLine>,
    pub limits: Option<ClimbLimits>,
    /// The connected vehicle won't follow the ground on this mission's Terrain waypoints.
    pub terrain_off: Option<TerrainOff>,
    /// What the aircraft is expected to fly of it.
    pub expected: Follower,
    /// Where the ground stations see it from.
    pub los: Los,
    heights: Arc<dyn GroundSource>,
    ground: GroundCheck,
}

impl Analysis {
    pub fn new(heights: Arc<dyn GroundSource>, wake: &Wake) -> Self {
        let wake = wake.clone();
        Self {
            of: None,
            checked_of: None,
            lists: [u64::MAX; 2],
            revision: 0,
            params: HashMap::new(),
            leg_path: LegPath::default(),
            path: Vec::new(),
            legs: Vec::new(),
            circles: Vec::new(),
            loiters: LoiterPaths::new(),
            jumps: Vec::new(),
            visits: Vec::new(),
            curves: HashMap::new(),
            spline_stops: BTreeSet::new(),
            arcs: HashMap::new(),
            extra: Vec::new(),
            limits: None,
            terrain_off: None,
            expected: Follower::default(),
            los: Los::default(),
            ground: GroundCheck::new(heights.clone(), move || wake.now()),
            heights,
        }
    }

    /// It is of this plan as it is now.
    pub fn is_of(&self, plan: &Plan) -> bool {
        let [mission, _, rallies] = plan.revisions();
        self.lists == [mission, rallies]
    }

    pub fn param(&self, name: &str) -> Option<f64> {
        self.params.get(name).copied()
    }

    /// The check against the ground: may be of the plan just before this one, while it runs.
    pub fn ground(&self) -> Arc<GroundCheckResult> {
        self.ground.latest()
    }

    /// The finished check of this plan as it is now; None while it runs, or ground is still loading.
    pub fn ground_of(&self, plan: &Plan) -> Option<Arc<GroundCheckResult>> {
        if !self.is_of(plan) || self.ground.busy() {
            return None;
        }
        let rows = plan.rows();
        let r = self.ground.latest();
        (!r.loading && r.of.len() == rows.len() && r.of.iter().zip(rows).all(|(u, row)| *u == row.uid)).then_some(r)
    }

    /// Terrain heights, for others who need them.
    pub fn heights(&self) -> &Arc<Ground> {
        self.ground.ground()
    }

    pub fn marks(result: &GroundCheckResult, row: usize) -> &[GroundMark] {
        result.marks.get(&row).map_or(&[], Vec::as_slice)
    }

    /// `v`: the shown vehicle's parameters, when the plan is for it. `shown`: how the texts give
    /// lengths. Call every frame: it works
    /// only when something changed. The text to warn with, when terrain following is found off.
    pub fn update(&mut self, plan: &Plan, v: Option<&dyn VehicleParams>, rally: Rally, shown: &Lengths, wake: &Wake) -> Option<&'static str> {
        let family = plan.family;
        let get = |n: &str| v.and_then(|v| v.get(n));
        let params: HashMap<String, f64> = fallback_params(family).iter().filter_map(|n| Some((n.to_string(), get(n)?))).collect();
        let [mission, _, rallies] = plan.revisions();
        self.lists = [mission, rallies];
        let mut h = DefaultHasher::new();
        (
            mission,
            rallies,
            family,
            plan.leg_path(),
            v.is_some(),
            matches!(rally, Rally::Vehicle { read: true }),
        )
            .hash(&mut h);
        for n in fallback_params(family) {
            params.get(*n).map(|p| p.to_bits()).hash(&mut h);
        }
        let of = h.finish();
        let mut warn = None;
        if self.of != Some(of) {
            self.of = Some(of);
            self.revision += 1;
            self.params = params;
            warn = self.work_out(plan, v.is_some_and(VehicleParams::connected), rally);
        }
        let list = v.filter(|v| v.loaded());
        let param = |n: &str| list.and_then(|v| v.listed(n));
        self.expected
            .update(family, list.is_some(), &param, self.revision, self.ground.ground(), wake, || Mission {
                home: plan.home().cloned(),
                rows: plan.rows().to_vec(),
                jumps: self.jumps.clone(),
                loiters: self.loiters.clone(),
                rally: plan.doc(MissionKind::Rally).rows().to_vec(),
            });
        let caution = clearance_of(CLEARANCE.get());
        let datasets = self.heights.datasets();
        (caution.to_bits(), (shown.distance)(1000.0), (shown.altitude)(1000.0)).hash(&mut h);
        format!("{datasets:?}").hash(&mut h);
        let of = h.finish();
        if self.checked_of != Some(of) {
            self.checked_of = Some(of);
            if plan.rows().is_empty() {
                self.ground.cancel();
            } else {
                self.ground.request(Request {
                    home: plan.home().cloned(),
                    rows: plan.rows().to_vec(),
                    family,
                    leg_path: plan.leg_path(),
                    rally: (rally != Rally::Vehicle { read: false }).then(|| plan.doc(MissionKind::Rally).rows().to_vec()),
                    options: Options {
                        first_seq: FIRST_SEQ,
                        caution,
                        params: self.params.clone(),
                        terrain_off_plane: self.terrain_off.as_ref().is_some_and(|t| t.plane),
                        terrain: datasets,
                        distance: shown.distance.clone(),
                        altitude: shown.altitude.clone(),
                    },
                });
            }
        }
        warn
    }

    /// The plan's ground stations' line of sight to this mission (`of`: what it was worked out from)
    /// and the vehicle, while a map shows it. Call every frame, after `update`. `rest`: checked once
    /// it was left alone so long.
    pub fn check_los(&mut self, of: &Plan, gcs: &GroundStations, vehicle_home: Option<LatLon>, vehicle: Option<Aircraft>, rest: Duration, wake: &Wake) {
        let positive = |v: Option<f64>| v.filter(|v| *v > 0.0);
        let cruise = positive(self.param("AIRSPEED_CRUISE")).or_else(|| positive(self.param("TRIM_ARSPD_CM")).map(|cm| cm / 100.0));
        let home = vehicle_home.filter(|h| *h != (0.0, 0.0));
        let ask = Ask {
            gcs,
            home: home.or_else(|| geo::home_set(of.home()).map(|h| (h.x, h.y))),
            vehicle,
            cruise,
            revision: self.revision,
            rest,
        };
        self.los.update(ask, self.ground.ground(), &self.heights, wake, || los::Mission {
            home: of.home().cloned(),
            rows: of.rows().to_vec(),
            rally: of.doc(MissionKind::Rally).rows().to_vec(),
            family: of.family,
            leg_path: of.leg_path(),
            path: self.path.clone(),
            jumps: self.jumps.clone(),
            loiters: self.loiters.clone(),
            params: self.params.clone(),
        });
    }

    fn work_out(&mut self, plan: &Plan, connected: bool, rally: Rally) -> Option<&'static str> {
        let (home, rows, family) = (plan.home(), plan.rows(), plan.family);
        let params = &self.params;
        let param = |n: &str| params.get(n).copied();
        let rally_points: &[Item] = plan.doc(MissionKind::Rally).rows();
        self.leg_path = plan.leg_path();
        self.path = plan.path();
        self.legs = plan.legs();
        self.circles = mission_radii(rows, family, &param);
        self.loiters = loiter_paths(rows, family, self.leg_path, &self.circles);
        self.jumps = mission_jumps(home, rows, family, FIRST_SEQ);
        let vehicle = VehicleModel {
            family,
            param: &param,
            rally: rally_points,
        };
        self.visits = flown_visits(home, rows, &self.jumps, &self.loiters, self.leg_path, Some(&vehicle));
        self.arcs = self.loiters.iter().filter_map(|(k, l)| Some((*k, loiter_arc(l, &self.visits)?))).collect();
        self.curves = path_curves(&self.path, rows, family == COPTER);
        self.spline_stops = spline_stops(&self.path, rows, family == COPTER);
        let flown = self.visits.iter().filter_map(|v| {
            let curve = v.curve.as_ref()?;
            Some((v.jump?, curve.iter().map(|s| s.at).collect()))
        });
        let back = self.visits.iter().find(|v| v.rtl).map(|v| ReturnLeg {
            row: v.to,
            from: v.a.at,
            to: v.b.at,
            rally: v.rally,
        });
        let read = rally != Rally::Vehicle { read: false };
        self.extra = extra_lines(
            home,
            rows,
            family,
            &self.loiters,
            &self.jumps,
            &flown.collect(),
            back.as_ref(),
            read,
            self.leg_path,
        );
        self.limits = climb_limits(family, &param);
        let was = self.terrain_off.take().map(|t| t.text);
        if connected && matches!(family, PLANE | COPTER) && has_terrain_waypoint(rows) {
            self.terrain_off = terrain_off_for(family, &param);
        }
        self.terrain_off.as_ref().map(|t| t.text).filter(|t| was != Some(*t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flown_path::flown_path;
    use crate::plan::RELATIVE;
    use crate::terrain_legs::steep_leg;
    use mcs_map::srtm::Terrain;
    use mcs_mission::{MissionItem, mav_cmd};

    struct Flat;
    impl GroundSource for Flat {
        fn lookup(&self, _: f64, _: f64) -> Terrain {
            Terrain::Height(0.0)
        }
    }

    struct Has(&'static [(&'static str, f64)]);
    impl VehicleParams for Has {
        fn connected(&self) -> bool {
            true
        }
        fn loaded(&self) -> bool {
            true
        }
        fn listed(&self, name: &str) -> Option<f64> {
            self.get(name)
        }
        fn get(&self, name: &str) -> Option<f64> {
            self.0.iter().find(|p| p.0 == name).map(|p| p.1)
        }
    }

    /// The limits come from the vehicle's parameters, under the names of either firmware.
    #[test]
    fn a_planes_pitch_limits_mark_a_steep_leg() {
        let wake = Wake::default();
        let lengths = Lengths {
            distance: Arc::new(|m| format!("{m} m")),
            altitude: Arc::new(|m| format!("{m} m")),
        };
        let mut plan = Plan::default();
        plan.family = PLANE;
        let mut a = Analysis::new(Arc::new(Flat), &wake);
        let mut why = |v: Has, angle| {
            a.update(&plan, Some(&v), Rally::Plan, &lengths, &wake);
            steep_leg(Some(angle), a.limits.as_ref()).unwrap_or_default()
        };
        assert!(why(Has(&[("PTCH_LIM_MAX_DEG", 20.0)]), 25.0).contains("PTCH_LIM_MAX_DEG"));
        assert!(why(Has(&[("LIM_PITCH_MIN", -2500.0)]), -30.0).contains("LIM_PITCH_MIN"));
        assert!(why(Has(&[("TECS_PITCH_MAX", 10.0)]), 12.0).contains("TECS_PITCH_MAX"));
        assert_eq!(why(Has(&[("PTCH_LIM_MAX_DEG", 20.0)]), 15.0), "");
    }

    /// The table, the path drawn, the graph and the ground check are of the line the firmware flies,
    /// worked out again when another firmware is seen.
    #[test]
    fn a_long_leg_is_the_firmwares_line_everywhere() {
        let wake = Wake::default();
        let lengths = Lengths {
            distance: Arc::new(|m| format!("{m} m")),
            altitude: Arc::new(|m| format!("{m} m")),
        };
        let mut plan = Plan::default();
        plan.family = PLANE;
        plan.set_home(60.0, 0.0, Some(0.0), None);
        let to = MissionItem {
            command: mav_cmd::NAV_WAYPOINT,
            frame: RELATIVE,
            z: 100.0,
            ..MissionItem::home(60.0, 20.0, 0.0)
        };
        plan.insert_all(MissionKind::Mission, 0, vec![to]);
        let mut a = Analysis::new(Arc::new(Flat), &wake);
        let mut of = |plan: &Plan| {
            a.update(plan, None, Rally::Plan, &lengths, &wake);
            let checked = a.visits[0].samples();
            let leg = a.legs[0].unwrap();
            assert!((checked.last().unwrap().s - leg.dist).abs() < 1e-6);
            let farthest = checked.iter().map(|s| s.at.0).fold(0.0, f64::max);
            (leg.dist, leg.bearing, farthest)
        };
        let (dist, bearing, north) = of(&plan);
        assert!(
            (dist / (20.0 * mcs_geo::M_PER_DEG * 0.5) - 1.0).abs() < 1e-9 && (bearing - 90.0).abs() < 1e-9,
            "{dist} {bearing}"
        );
        assert!((north - 60.0).abs() < 1e-3, "along the parallel: {north}");
        plan.autopilot = Some(crate::leg_path::Autopilot::Px4);
        let (shorter, bearing, north) = of(&plan);
        assert!(shorter < dist - 1000.0 && bearing < 82.0 && north > 60.3, "{shorter} {bearing} {north}");
    }

    /// A plane's 20 m descent and its return, asked for under the names of either firmware: the
    /// altitude home, and how low the line is halfway down the descent.
    #[test]
    fn a_planes_return_and_small_descents_use_its_own_parameters() {
        let wake = Wake::default();
        let lengths = Lengths {
            distance: Arc::new(|m| format!("{m} m")),
            altitude: Arc::new(|m| format!("{m} m")),
        };
        let mut plan = Plan::default();
        plan.family = PLANE;
        plan.set_home(40.0, -87.0, Some(0.0), None);
        let at = |lon, z| MissionItem {
            command: mav_cmd::NAV_WAYPOINT,
            frame: RELATIVE,
            z,
            ..MissionItem::home(40.0, lon, 0.0)
        };
        let back = MissionItem {
            command: mav_cmd::NAV_RETURN_TO_LAUNCH,
            ..MissionItem::home(0.0, 0.0, 0.0)
        };
        plan.insert_all(MissionKind::Mission, 0, vec![at(-86.98, 120.0), at(-86.96, 100.0), back]);
        let mut a = Analysis::new(Arc::new(Flat), &wake);
        let mut flown = |v: Has| {
            a.update(&plan, Some(&v), Rally::Plan, &lengths, &wake);
            let home = a.visits.iter().find(|v| v.rtl).map(|v| (v.b.alt, v.b.hold)).unwrap();
            let line = flown_path(plan.home(), plan.rows(), &[], PLANE, &a, &|_| Some(0.0)).unwrap();
            let down = line.iter().find(|p| p.leg == Some(1)).unwrap();
            let middle = down
                .points
                .iter()
                .min_by(|a, b| (a.0.1 + 86.97).abs().total_cmp(&(b.0.1 + 86.97).abs()))
                .unwrap();
            (home, middle.1.round())
        };
        // Not read: 100 m home; 20 m is over the 15 m default, so it is sloped.
        assert_eq!(flown(Has(&[])), ((100.0, false), 110.0));
        assert_eq!(flown(Has(&[("RTL_ALTITUDE", 40.0), ("ALT_SLOPE_MIN", 30.0)])), ((40.0, false), 100.0));
        assert_eq!(flown(Has(&[("ALT_HOLD_RTL", 4000.0), ("GLIDE_SLOPE_MIN", 30.0)])), ((40.0, false), 100.0));
        assert!(flown(Has(&[("RTL_ALTITUDE", -1.0)])).0.1); // keeps its own
    }
}
