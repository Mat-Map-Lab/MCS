//! Taking parts of a file into the mission: each added to what is there, in its place, or left out.
//! One undo step.

use mcs_mission::kml::Shape;

use super::*;

/// What becomes of a part of the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Take {
    Add,
    Replace,
    #[default]
    Leave,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Parts {
    /// By [`KINDS`]; the surveys go with the commands.
    pub lists: [Take; 3],
    /// Runways, ground stations and overlays.
    pub elements: Take,
}

/// What becomes of a kind of shape in a file (KML, GPX, GeoJSON, shapefile).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShapeAs {
    Inclusion,
    Exclusion,
    /// Polygons and lines: a survey of each.
    Survey,
    Overlay,
    Leave,
}

/// `from`'s ids after those taken, by what they were.
fn new_ids(from: impl Iterator<Item = u32>, taken: impl Iterator<Item = u32>) -> HashMap<u32, u32> {
    let mut used: BTreeSet<u32> = taken.collect();
    let mut out = HashMap::new();
    for id in from {
        let free = elements::free_id(used.iter().copied());
        used.insert(free);
        out.insert(id, free);
    }
    out
}

/// More surveys than this from one file are left out: each is flown.
pub const MAX_SURVEYS: usize = 50;

pub(super) fn name_beside(name: &str, taken: &[String]) -> String {
    let numbered = (2..).map(|n| format!("{name} ({n})"));
    std::iter::once(name.to_string())
        .chain(numbered)
        .find(|n| !taken.contains(n))
        .unwrap_or_default()
}

impl Plan {
    /// `name`: the file's, for the undo step.
    pub fn import(&mut self, file: PlanFile, parts: Parts, name: &str) {
        let shown = self.active();
        if !self.as_one(|p| p.take_parts(file, parts)) {
            return;
        }
        self.name_import(name);
        let taken: Vec<MissionKind> = KINDS.into_iter().zip(parts.lists).filter(|l| l.1 != Take::Leave).map(|l| l.0).collect();
        if let Some(k) = taken.first().filter(|_| !taken.contains(&shown)) {
            self.show_list(*k);
        }
        self.fit = Some(Vec::new());
    }

    fn name_import(&mut self, name: &str) {
        self.name_step(format!("Import {name}"));
    }

    fn take_parts(&mut self, mut file: PlanFile, parts: Parts) {
        let [commands, fence, rally] = parts.lists;
        // The runways first: rows are held on them.
        let mut runways: HashMap<u32, u32> = HashMap::new();
        if parts.elements != Take::Leave {
            let add = parts.elements == Take::Add;
            let mut mine = if add { self.runways().to_vec() } else { Vec::new() };
            runways = new_ids(file.runways.iter().map(|r| r.id), mine.iter().map(|r| r.id));
            for mut r in std::mem::take(&mut file.runways) {
                let names: Vec<String> = mine.iter().map(|r| r.name.clone()).collect();
                (r.id, r.name) = (runways.get(&r.id).copied().unwrap_or(r.id), name_beside(&r.name, &names));
                mine.push(r);
            }
            self.edit(MissionKind::Mission, None, |s| {
                if !add {
                    s.rows.iter_mut().for_each(|r| r.runway = None);
                }
                s.runways = mine;
            });
            let points = std::mem::take(&mut file.gcs.points);
            self.edit_gcs(None, |g| {
                if !add {
                    *g = file.gcs;
                } else if !points.is_empty() {
                    // What isn't known may be of these stations.
                    g.criterion_unknown |= file.gcs.criterion_unknown;
                }
                let ids = new_ids(points.iter().map(|p| p.id), g.points.iter().map(|p| p.id));
                g.points.extend(points.into_iter().map(|p| GcsPoint {
                    id: ids.get(&p.id).copied().unwrap_or(p.id),
                    ..p
                }));
            });
            let overlays = file.overlays;
            self.edit_overlays(None, |all| {
                if !add {
                    all.clear();
                }
                let ids = new_ids(overlays.iter().map(|o| o.id), all.iter().map(|o| o.id));
                all.extend(overlays.into_iter().map(|o| MapOverlay {
                    id: ids.get(&o.id).copied().unwrap_or(o.id),
                    ..o
                }));
            });
        }
        if commands != Take::Leave {
            for r in &mut file.mission {
                r.runway = r.runway.and_then(|id| runways.get(&id).copied());
            }
            self.take_commands(file.home, file.mission, file.surveys, commands == Take::Add);
        }
        for (k, take, rows) in [(MissionKind::Fence, fence, file.fence), (MissionKind::Rally, rally, file.rally)] {
            if take == Take::Leave {
                continue;
            }
            let rows = self.items_of(k, rows);
            self.edit(k, None, |s| {
                if take == Take::Replace {
                    s.rows.clear();
                }
                s.rows.extend(rows);
            });
        }
    }

    fn take_commands(&mut self, home: Option<PlanRow>, rows: Vec<PlanRow>, mut surveys: Vec<Survey>, add: bool) {
        let mut rows = self.items_of(MissionKind::Mission, rows);
        let before = if add { self.rows().len() } else { 0 };
        let family = self.family;
        let mut names: Vec<String> = Vec::new();
        let mut ids = HashMap::new();
        if add {
            ids = new_ids(surveys.iter().map(|v| v.id), self.surveys().iter().map(|v| v.id));
            names = self.surveys().iter().map(|v| v.name.clone()).collect();
        }
        for v in &mut surveys {
            (v.id, v.name) = (ids.get(&v.id).copied().unwrap_or(v.id), name_beside(&v.name, &names));
            names.push(v.name.clone());
        }
        for r in &mut rows {
            r.survey = r.survey.map(|id| ids.get(&id).copied().unwrap_or(id));
            // A jump's target counts the rows of its own file.
            if let Some(to) = get_field(&r.item, "jumpTo", family).filter(|t| *t >= 1.0) {
                set_field(&mut r.item, "jumpTo", to + before as f64, family);
            }
        }
        // The anchor is where a new survey's rows would go.
        self.unselect(MissionKind::Mission);
        self.edit(MissionKind::Mission, None, |s| {
            if add {
                s.home = s.home.take().or(home);
                s.rows.extend(rows);
                s.surveys.extend(surveys);
            } else {
                s.home = home.or(s.home.take());
                (s.rows, s.surveys) = (rows, surveys);
            }
        });
    }

    /// The shapes of a file. `how`: of its polygons, lines and points. What was made, and left out.
    pub fn import_shapes(&mut self, shapes: Vec<Shape>, how: [ShapeAs; 3], name: &str, file: &str) -> ShapesTaken {
        let of = |s: &Shape| match s {
            Shape::Polygon { .. } => how[0],
            Shape::Line { .. } => how[1],
            Shape::Point { .. } => how[2],
        };
        let points = shape_points(&shapes.iter().filter(|s| of(s) != ShapeAs::Leave).cloned().collect::<Vec<_>>());
        let mut made = ShapesTaken::default();
        self.as_one(|p| {
            let (mut rows, mut kept, mut surveys) = (Vec::new(), Vec::new(), p.surveys().to_vec());
            let mine = surveys.len();
            let (alt, frame) = (DEFAULT_ALT.get(), DEFAULT_FRAME.get());
            let named = |mut v: Survey, name: String| {
                if !name.is_empty() {
                    v.name = name;
                }
                v
            };
            for s in shapes {
                let inclusion = of(&s) == ShapeAs::Inclusion;
                match (of(&s), s) {
                    (ShapeAs::Leave, _) => made.left += 1,
                    (ShapeAs::Overlay, s) => kept.push(s),
                    (ShapeAs::Survey, _) if surveys.len() - mine >= MAX_SURVEYS => made.left += 1,
                    (ShapeAs::Survey, Shape::Polygon { name, outer, holes, .. }) => {
                        made.survey_holes += holes.len();
                        surveys.push(named(survey_rows::new_survey(&surveys, outer, alt, frame), name));
                    }
                    (ShapeAs::Survey, Shape::Line { name, points, .. }) => {
                        let had = points.len();
                        let v = survey_rows::new_line_survey(&surveys, points, alt, frame);
                        let has = v.line.as_ref().map_or(had, |l| l.points.len());
                        if has < had {
                            made.simplified = (made.simplified.0 + had, made.simplified.1 + has);
                        }
                        surveys.push(named(v, name));
                    }
                    (_, Shape::Polygon { outer, holes, .. }) => {
                        rows.extend(p.new_polygon_rows(&outer, inclusion));
                        made.zones += 1;
                        // A hole in an inclusion zone is somewhere the vehicle must not go. One in an
                        // exclusion zone can't be said with a fence.
                        for h in holes.iter().filter(|_| inclusion) {
                            rows.extend(p.new_polygon_rows(h, false));
                            made.holes += 1;
                        }
                    }
                    _ => made.left += 1,
                }
            }
            if !rows.is_empty() {
                p.append(MissionKind::Fence, rows);
            }
            made.surveys = surveys.len() - mine;
            if made.surveys > 0 {
                p.edit_surveys(None, |all| *all = surveys);
            }
            if !kept.is_empty() {
                made.overlay = kept.len();
                p.add_overlay(name.into(), file.into(), kept);
            }
        });
        if made.zones + made.surveys + made.overlay > 0 {
            self.name_import(name);
            self.fit = Some(points).filter(|p| !p.is_empty());
        }
        if made.zones > 0 {
            self.show_list(MissionKind::Fence);
        } else if made.surveys > 0 {
            self.show_list(MissionKind::Mission);
        }
        made
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct ShapesTaken {
    pub zones: usize,
    pub holes: usize,
    pub surveys: usize,
    /// Holes in those surveys' areas: they are flown over, as a survey has none.
    pub survey_holes: usize,
    /// Points of the lines too long to survey as they are, and how many of them were kept.
    pub simplified: (usize, usize),
    /// Shapes in the overlay made.
    pub overlay: usize,
    pub left: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_mission::DO_JUMP;

    const M: MissionKind = MissionKind::Mission;

    #[test]
    fn shapes_become_surveys_in_one_step() {
        let area = |name: &str, west: f64| Shape::Polygon {
            name: name.into(),
            outer: vec![[41.0, west], [41.0, west + 0.01], [41.01, west + 0.01], [41.01, west]],
            holes: vec![vec![[41.002, west + 0.002], [41.002, west + 0.004], [41.004, west + 0.004]]],
            outer_alts: Vec::new(),
            hole_alts: Vec::new(),
            altitude_mode: Default::default(),
        };
        let road = Shape::Line {
            name: "Road".into(),
            points: vec![[41.0, -87.2], [41.01, -87.2]],
            alts: Vec::new(),
            altitude_mode: Default::default(),
        };
        let mut p = Plan::default();
        p.add_waypoint(41.0, -87.3, true);
        let how = [ShapeAs::Survey, ShapeAs::Survey, ShapeAs::Leave];
        let made = p.import_shapes(vec![area("North", -87.0), area("", -87.1), road], how, "farm", "farm.geojson");
        assert_eq!((made.surveys, made.survey_holes, made.left), (3, 2, 0));
        let names: Vec<&str> = p.surveys().iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["North", "Survey 1", "Road"]);
        // Flown in the file's order, after what was there.
        let mut order: Vec<_> = p.rows().iter().map(|r| r.survey).collect();
        order.dedup();
        assert_eq!(order, [None, Some(1), Some(2), Some(3)]);
        p.undo();
        assert!(p.surveys().is_empty() && p.rows().len() == 1);
        let many = (0..MAX_SURVEYS + 5).map(|i| area("", -87.0 + i as f64 * 0.02)).collect();
        let made = p.import_shapes(many, how, "farm", "farm.geojson");
        assert_eq!((made.surveys, made.left), (MAX_SURVEYS, 5));
    }

    /// Two waypoints, one held on a runway, a survey, and a jump to the first.
    fn full(lat: f64) -> Plan {
        let mut p = Plan::default();
        p.set_home(lat, -87.0, Some(180.0), None);
        p.add_waypoint(lat + 0.01, -87.0, true);
        let b = p.add_waypoint(lat, -87.04, true);
        p.runway_click((lat, -87.0));
        p.runway_click((lat, -86.99));
        p.hold_on_approach(&[b].into(), Some(1));
        let mut jump = blank(DO_JUMP, 3, 0.0, 0.0, 0.0);
        jump.param1 = 1.0;
        p.add(M, jump, true);
        let c = |a, b| [lat + a, -87.0 + b];
        let area = vec![c(0.1, 0.0), c(0.1, -0.002), c(0.102, -0.002), c(0.102, 0.0)];
        let v = survey_rows::new_survey(p.surveys(), area, 100.0, RELATIVE);
        p.edit_surveys(None, |all| all.push(v));
        p.add_rally(lat, -87.0);
        p.add_station(lat, -87.1);
        p
    }

    #[test]
    fn another_mission_is_added_with_ids_of_its_own() {
        let (mut p, other) = (full(41.0), full(42.0));
        let (was, n) = (p.file(), p.rows().len());
        let steps = p.steps().1;
        let parts = Parts {
            lists: [Take::Add; 3],
            elements: Take::Add,
        };
        p.import(other.file(), parts, "north.mission");
        assert_eq!((p.steps().1, p.steps().0.last()), (steps + 1, Some(&"Import north.mission")));
        assert_eq!((p.rows().len(), p.surveys().len(), p.runways().len()), (2 * n, 2, 2));
        assert_eq!((p.gcs().points.len(), p.doc(MissionKind::Rally).rows().len()), (2, 2));
        assert_eq!(p.home().unwrap().x, 41.0, "its own home");
        // The later half is the other's: its survey, its runway, its jump.
        let half = &p.rows()[n..];
        assert_eq!((half[1].runway, half[2].item.param1), (Some(2), (n + 1) as f64));
        assert!(half[3..].iter().all(|r| r.survey == Some(2) && r.item.x > 41.5 || r.item.x == 0.0));
        assert_ne!(p.surveys()[0].name, p.surveys()[1].name);
        p.undo();
        assert_eq!(p.file(), was);
        // Stations whose line of sight isn't fully known keep it so here.
        assert!(!p.gcs().criterion_unknown);
        let mut unsure = other.file();
        unsure.gcs.criterion_unknown = true;
        p.import(unsure, parts, "north.mission");
        assert!(p.gcs().criterion_unknown);
    }

    #[test]
    fn what_is_left_out_stays_as_it_was() {
        let (mut p, other) = (full(41.0), full(42.0));
        let parts = Parts {
            lists: [Take::Replace, Take::Leave, Take::Leave],
            elements: Take::Leave,
        };
        p.import(other.file(), parts, "north.mission");
        assert_eq!((p.home().unwrap().x, p.surveys().len(), p.runways()[0].lat), (42.0, 1, 41.0));
        assert!(p.rows().iter().all(|r| r.runway.is_none()), "not held on a runway of another file");
        assert_eq!(p.doc(MissionKind::Rally).rows()[0].item.x, 41.0);
        assert!(p.is_unsaved());
    }
}
