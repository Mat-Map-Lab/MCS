//! Shapes drawn into an overlay on the map, and changing those from a file: their corners, fewer of them, a
//! fence made from one. One shape of the selected overlay can be selected too.

use mcs_geo::simplify::{douglas_peucker_indices, douglas_peucker_ring_indices};
use mcs_mission::kml::{AltitudeMode, Shape};

use super::import::{ShapeAs, ShapesTaken};
use super::*;

/// A shape of an overlay, by its place in it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct ShapeKey {
    pub overlay: u32,
    pub shape: usize,
}

/// A corner of one. `ring`: 0 for a polygon's outside (a line, a point), then its holes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Corner {
    pub of: ShapeKey,
    pub ring: usize,
    pub i: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShapeKind {
    Polygon,
    Line,
    Point,
}

pub fn kind_of(s: &Shape) -> ShapeKind {
    match s {
        Shape::Polygon { .. } => ShapeKind::Polygon,
        Shape::Line { .. } => ShapeKind::Line,
        Shape::Point { .. } => ShapeKind::Point,
    }
}

impl ShapeKind {
    /// Fewest corners that make one.
    pub fn least(self) -> usize {
        match self {
            Self::Polygon => 3,
            Self::Line => 2,
            Self::Point => 1,
        }
    }
}

/// Its corners: a polygon's outside, then its holes.
pub fn rings(s: &Shape) -> Vec<Vec<[f64; 2]>> {
    match s {
        Shape::Polygon { outer, holes, .. } => std::iter::once(outer).chain(holes).cloned().collect(),
        Shape::Line { points, .. } => vec![points.clone()],
        Shape::Point { lat, lon, .. } => vec![vec![[*lat, *lon]]],
    }
}

/// How many corners it has, its holes' too.
pub fn corners(s: &Shape) -> usize {
    match s {
        Shape::Polygon { outer, holes, .. } => outer.len() + holes.iter().map(Vec::len).sum::<usize>(),
        Shape::Line { points, .. } => points.len(),
        Shape::Point { .. } => 1,
    }
}

pub fn name_of(s: &Shape) -> &str {
    match s {
        Shape::Polygon { name, .. } | Shape::Line { name, .. } | Shape::Point { name, .. } => name,
    }
}

/// Its altitudes mean something: it isn't on the ground.
pub fn is_raised(s: &Shape) -> bool {
    let (Shape::Polygon { altitude_mode, .. } | Shape::Line { altitude_mode, .. } | Shape::Point { altitude_mode, .. }) = s;
    *altitude_mode != AltitudeMode::ClampToGround
}

/// Change a ring, given its corners and an altitude for each. False: there is no such ring (a point has
/// none).
fn change_ring(s: &mut Shape, ring: usize, change: impl FnOnce(&mut Vec<([f64; 2], f64)>)) -> bool {
    let (points, alts) = match (s, ring) {
        (Shape::Polygon { outer, outer_alts, .. }, 0) => (outer, outer_alts),
        (Shape::Polygon { holes, hole_alts, .. }, r) => {
            // None are kept where they say nothing.
            if !hole_alts.is_empty() {
                hole_alts.resize(holes.len(), Vec::new());
            }
            let Some(hole) = holes.get_mut(r - 1) else { return false };
            match hole_alts.get_mut(r - 1) {
                Some(a) => (hole, a),
                None => (hole, &mut Vec::new()),
            }
        }
        (Shape::Line { points, alts, .. }, 0) => (points, alts),
        _ => return false,
    };
    let had = !alts.is_empty();
    let given = alts.iter().copied().chain(std::iter::repeat(0.0));
    let mut both: Vec<_> = points.iter().copied().zip(given).collect();
    change(&mut both);
    (*points, *alts) = both.into_iter().unzip();
    if !had {
        alts.clear();
    }
    true
}

/// The shape without the corners it can do without: none that is left out is farther than `m` meters from
/// it. A polygon keeps 3.
pub fn simplified(s: &Shape, m: f64) -> Shape {
    let mut out = s.clone();
    let (raised, closed) = (is_raised(s), kind_of(s) == ShapeKind::Polygon);
    for ring in 0..rings(s).len() {
        change_ring(&mut out, ring, |all| {
            // An altitude that says nothing doesn't keep a corner.
            let line: Vec<_> = all.iter().map(|(p, z)| ((p[0], p[1]), if raised { *z } else { 0.0 })).collect();
            let left = if closed {
                douglas_peucker_ring_indices(&line, m)
            } else {
                douglas_peucker_indices(&line, m)
            };
            // Each with the altitude it has.
            *all = left.into_iter().filter_map(|i| all.get(i).copied()).collect();
        });
    }
    out
}

/// How far a place is from a shape's lines, in degrees of latitude; good near it.
fn away(s: &Shape, at: LatLon) -> f64 {
    let across = at.0.to_radians().cos();
    let flat = |p: &[f64; 2]| [p[0] - at.0, (mcs_geo::unwrap_lon(at.1, p[1]) - at.1) * across];
    let to_edge = |a: [f64; 2], b: [f64; 2]| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let len2 = d[0] * d[0] + d[1] * d[1];
        let t = if len2 > 0.0 {
            (-(a[0] * d[0] + a[1] * d[1]) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a[0] + t * d[0]).hypot(a[1] + t * d[1])
    };
    let closed = kind_of(s) == ShapeKind::Polygon;
    let mut best = f64::INFINITY;
    for ring in rings(s) {
        let p: Vec<_> = ring.iter().map(flat).collect();
        let open = p.iter().zip(p.iter().skip(1)).map(|(a, b)| to_edge(*a, *b));
        let ends = p.last().zip(p.first()).map(|(a, b)| if closed { to_edge(*a, *b) } else { to_edge(*b, *b) });
        best = open.chain(ends).fold(best, f64::min);
    }
    best
}

impl Plan {
    /// The shape selected, of the overlay selected.
    pub fn shape(&self) -> Option<ShapeKey> {
        let Some(Element::Overlay(overlay)) = self.element else { return None };
        self.picked_shape.filter(|k| k.overlay == overlay && self.shape_of(*k).is_some())
    }

    pub fn shape_of(&self, k: ShapeKey) -> Option<&Shape> {
        self.overlay(k.overlay)?.shapes.get(k.shape)
    }

    /// Select it, and its overlay.
    pub fn select_shape(&mut self, k: ShapeKey) {
        self.select_element(Some(Element::Overlay(k.overlay)));
        self.picked_shape = Some(k);
    }

    /// Select the overlay and its shape nearest to where it was clicked.
    pub fn select_shape_near(&mut self, overlay: u32, at: LatLon) {
        let Some(o) = self.overlay(overlay) else { return };
        let near = o.shapes.iter().enumerate().map(|(i, s)| (i, away(s, at)));
        let shape = near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0);
        self.select_element(Some(Element::Overlay(overlay)));
        self.picked_shape = shape.map(|shape| ShapeKey { overlay, shape });
    }

    pub fn edit_shape(&mut self, k: ShapeKey, live: Option<u64>, f: impl FnOnce(&mut Shape)) -> bool {
        self.edit_overlay(k.overlay, live, |o| {
            if let Some(s) = o.shapes.get_mut(k.shape) {
                f(s);
            }
        })
    }

    pub fn remove_shape(&mut self, k: ShapeKey) {
        if self.shape_of(k).is_none() {
            return;
        }
        self.picked_shape = None;
        self.shape_goes(k);
        self.edit_overlay(k.overlay, None, |o| {
            if k.shape < o.shapes.len() {
                o.shapes.remove(k.shape);
            }
        });
    }

    /// Start a shape: in the overlay selected, else in a new one. A point is whole at once.
    pub fn start_shape(&mut self, kind: ShapeKind, at: LatLon) -> ShapeKey {
        let (name, p) = (String::new(), [at.0, mcs_geo::wrap_lon(at.1)]);
        let altitude_mode = AltitudeMode::ClampToGround;
        let shape = match kind {
            ShapeKind::Polygon => Shape::Polygon {
                name,
                outer: vec![p],
                holes: Vec::new(),
                outer_alts: Vec::new(),
                hole_alts: Vec::new(),
                altitude_mode,
            },
            ShapeKind::Line => Shape::Line {
                name,
                points: vec![p],
                alts: Vec::new(),
                altitude_mode,
            },
            ShapeKind::Point => Shape::Point {
                name,
                lat: p[0],
                lon: p[1],
                alt: 0.0,
                altitude_mode,
            },
        };
        // Not into one that isn't seen, or is locked.
        let selected = match self.element {
            Some(Element::Overlay(id)) => self.overlay(id).filter(|o| o.visible && !o.locked).map(|o| (id, o.shapes.len())),
            _ => None,
        };
        let key = if let Some((overlay, n)) = selected {
            self.edit_overlay(overlay, None, |o| o.shapes.push(shape));
            ShapeKey { overlay, shape: n }
        } else {
            let taken: Vec<String> = self.overlays().iter().map(|o| o.name.clone()).collect();
            let name = import::name_beside("Overlay", &taken);
            let overlay = self.add_overlay(name, String::new(), vec![shape]);
            ShapeKey { overlay, shape: 0 }
        };
        self.select_shape(key);
        if kind != ShapeKind::Point {
            self.draw(Drawing::Shape(key));
        }
        key
    }

    /// Add a corner after `after`, or (None) at the end of the outside. It is as high as the one before.
    pub fn add_shape_corner(&mut self, k: ShapeKey, after: Option<Corner>, at: LatLon, live: Option<u64>) {
        self.edit_shape(k, live, |s| {
            change_ring(s, after.map_or(0, |c| c.ring), |all| {
                let i = after.map_or(all.len(), |c| (c.i + 1).min(all.len()));
                let z = all.get(i.wrapping_sub(1)).map_or(0.0, |p| p.1);
                all.insert(i, ([at.0, mcs_geo::wrap_lon(at.1)], z));
            });
        });
    }

    pub fn move_shape_corner(&mut self, c: Corner, at: LatLon, live: Option<u64>) {
        let to = [at.0, mcs_geo::wrap_lon(at.1)];
        self.edit_shape(c.of, live, |s| {
            if let Shape::Point { lat, lon, .. } = s {
                [*lat, *lon] = to;
                return;
            }
            change_ring(s, c.ring, |all| {
                if let Some(p) = all.get_mut(c.i) {
                    p.0 = to;
                }
            });
        });
    }

    /// A corner that a shape can do without. False: it is one of the last (a hole then goes whole).
    pub fn remove_shape_corner(&mut self, c: Corner) -> bool {
        let Some(s) = self.shape_of(c.of) else { return false };
        let n = rings(s).get(c.ring).map_or(0, Vec::len);
        if c.i >= n || (n <= kind_of(s).least() && c.ring == 0) {
            return false;
        }
        let whole = n <= 3 && c.ring > 0;
        self.edit_shape(c.of, None, |s| match s {
            Shape::Polygon { holes, hole_alts, .. } if whole => {
                holes.remove(c.ring - 1);
                if c.ring <= hole_alts.len() {
                    hole_alts.remove(c.ring - 1);
                }
            }
            _ => {
                change_ring(s, c.ring, |all| _ = all.remove(c.i));
            }
        })
    }

    /// A fence zone from a polygon; it is copied. Its holes as for a file's.
    pub fn fence_from_shape(&mut self, k: ShapeKey, inclusion: bool) -> ShapesTaken {
        let Some(s) = self.shape_of(k).filter(|s| kind_of(s) == ShapeKind::Polygon).cloned() else {
            return ShapesTaken::default();
        };
        let how = if inclusion { ShapeAs::Inclusion } else { ShapeAs::Exclusion };
        let made = self.import_shapes(vec![s], [how, ShapeAs::Leave, ShapeAs::Leave], "", "");
        self.name_step("Fence from an overlay");
        // It is where the shape is, which is looked at already; and a corner dragged now is the fence's.
        (self.fit, self.picked_shape) = (None, None);
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(points: &[[f64; 2]], alts: &[f64], altitude_mode: AltitudeMode) -> Shape {
        Shape::Line {
            name: "L".into(),
            points: points.to_vec(),
            alts: alts.to_vec(),
            altitude_mode,
        }
    }

    #[test]
    fn shapes_are_drawn_into_the_overlay_selected() {
        let mut p = Plan::default();
        let a = p.start_shape(ShapeKind::Polygon, (41.0, -87.0));
        for at in [(41.0, -86.9), (41.1, -86.9)] {
            p.add_shape_corner(a, None, at, None);
        }
        assert_eq!(p.drawing(), Some(Drawing::Shape(a)));
        p.finish_drawing();
        let b = p.start_shape(ShapeKind::Point, (41.05, 273.0));
        assert_eq!((b, p.drawing(), p.shape()), (ShapeKey { overlay: 1, shape: 1 }, None, Some(b)));
        assert_eq!(rings(p.shape_of(b).unwrap()), [[[41.05, -87.0]]]);
        // With nothing selected, or one that is hidden: a new one.
        p.select_element(None);
        assert_eq!(p.start_shape(ShapeKind::Point, (41.0, -87.0)).overlay, 2);
        assert_eq!(p.overlay(2).unwrap().name, "Overlay (2)");
        p.set_hidden(Element::Overlay(2), true);
        assert_eq!(p.start_shape(ShapeKind::Point, (41.0, -87.0)).overlay, 3);
        // It clicks on lines of the one with the polygon.
        p.select_shape_near(1, (41.0, -86.95));
        assert_eq!(p.shape(), Some(a));
        p.select_shape_near(1, (41.051, -87.0));
        assert_eq!(p.shape(), Some(b));
        p.remove_shape(b);
        assert!(p.shape().is_none() && p.overlay(1).unwrap().shapes.len() == 1);
    }

    #[test]
    fn a_shape_with_too_few_corners_isnt_kept() {
        let mut p = Plan::default();
        p.start_shape(ShapeKind::Line, (41.0, -87.0));
        assert!(p.escape());
        assert!(p.overlays().is_empty() && p.tool().is_none());
        // Nor by a click elsewhere, nor by another tool; what was there stays.
        p.add_overlay(
            "Farm".into(),
            "farm.kml".into(),
            vec![line(&[[1.0, 1.0], [2.0, 2.0]], &[], AltitudeMode::ClampToGround)],
        );
        let k = p.start_shape(ShapeKind::Polygon, (41.0, -87.0));
        p.add_shape_corner(k, None, (41.0, -87.1), None);
        p.pressed_on(None);
        assert_eq!(p.overlay(1).unwrap().shapes.len(), 1);
        p.start_shape(ShapeKind::Line, (41.0, -87.0));
        p.pick_up(Tool::Waypoint, 1);
        assert_eq!((p.overlay(1).unwrap().shapes.len(), p.tool()), (1, Some(Tool::Waypoint)));
        // Its first corner undone: nothing is being drawn.
        p.start_shape(ShapeKind::Line, (41.0, -87.0));
        p.undo();
        assert_eq!((p.drawing(), p.overlay(1).unwrap().shapes.len()), (None, 1));
    }

    /// The next click never goes to another shape.
    #[test]
    fn a_shape_deleted_or_undone_while_drawing_changes_no_other() {
        let two = |x: f64| line(&[[x, x], [x, x + 1.0]], &[], AltitudeMode::ClampToGround);
        let mut p = Plan::default();
        let overlay = p.add_overlay("O".into(), "o.kml".into(), vec![two(1.0), two(2.0), two(3.0)]);
        let of = |shape| ShapeKey { overlay, shape };
        p.draw(Drawing::Shape(of(1)));
        p.remove_shape(of(0));
        assert_eq!(p.drawing(), Some(Drawing::Shape(of(0))), "the same one, moved up");
        p.undo();
        assert_eq!((p.drawing(), p.tool()), (None, None), "it is another by its number");
        p.draw(Drawing::Shape(of(1)));
        p.remove_shape(of(1));
        assert_eq!((p.drawing(), p.tool()), (None, None));
        assert_eq!(p.overlay(overlay).unwrap().shapes, [two(1.0), two(3.0)]);
    }

    #[test]
    fn a_file_opened_while_drawing_is_left_alone() {
        let one = Shape::Point {
            name: String::new(),
            lat: 1.0,
            lon: 1.0,
            alt: 0.0,
            altitude_mode: AltitudeMode::ClampToGround,
        };
        let mut file = Plan::default();
        file.add_overlay("O".into(), String::new(), vec![line(&[[1.0, 1.0]], &[], AltitudeMode::ClampToGround), one]);
        let file = file.file();
        let mut p = Plan::default();
        p.start_shape(ShapeKind::Line, (41.0, -87.0));
        let before = p.overlays_revision();
        p.open(file.clone(), None);
        assert_eq!((p.overlays(), p.drawing(), p.shape()), (&file.overlays[..], None, None));
        assert!(p.overlays_revision() > before);
    }

    #[test]
    fn corners_keep_their_altitudes() {
        let mut p = Plan::default();
        let raised = line(&[[1.0, 1.0], [2.0, 2.0], [3.0, 3.0]], &[10.0, 20.0, 30.0], AltitudeMode::Absolute);
        let hole = vec![[0.2, 0.2], [0.2, 0.4], [0.4, 0.4], [0.4, 0.2]];
        let area = Shape::Polygon {
            name: String::new(),
            outer: vec![[0.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
            holes: vec![hole.clone(), hole],
            outer_alts: Vec::new(),
            hole_alts: vec![vec![1.0; 4], vec![2.0; 4]],
            altitude_mode: AltitudeMode::Absolute,
        };
        let overlay = p.add_overlay("O".into(), "o.kml".into(), vec![raised, area]);
        let of = ShapeKey { overlay, shape: 0 };
        let c = |ring, i| Corner { of, ring, i };
        p.add_shape_corner(of, Some(c(0, 0)), (1.5, 1.6), None);
        p.move_shape_corner(c(0, 3), (3.5, 3.0), None);
        assert!(p.remove_shape_corner(c(0, 2)));
        let want = line(&[[1.0, 1.0], [1.5, 1.6], [3.5, 3.0]], &[10.0, 10.0, 30.0], AltitudeMode::Absolute);
        assert_eq!(p.shape_of(of), Some(&want));
        assert!(p.remove_shape_corner(c(0, 0)) && !p.remove_shape_corner(c(0, 0)), "a line has 2");
        // A hole with 3 left goes, with its altitudes.
        let of = ShapeKey { overlay, shape: 1 };
        let c = Corner { of, ring: 1, i: 0 };
        assert!(p.remove_shape_corner(c) && p.remove_shape_corner(c));
        let Some(Shape::Polygon { holes, hole_alts, .. }) = p.shape_of(of) else {
            panic!()
        };
        assert_eq!((holes.len(), hole_alts), (1, &vec![vec![2.0; 4]]));
        assert!(!p.remove_shape_corner(Corner { of, ring: 0, i: 0 }));
        assert!(!p.remove_shape_corner(Corner { of, ring: 9, i: 0 }));
    }

    #[test]
    fn a_shape_is_simplified_and_taken_back() {
        // 0.00001° is about 1 m.
        let points = [[0.0, 0.0], [0.00001, 0.001], [0.0, 0.002], [0.01, 0.002]];
        let flat = line(&points, &[0.0, 500.0, 0.0, 0.0], AltitudeMode::ClampToGround);
        assert_eq!(corners(&simplified(&flat, 2.0)), 3, "heights that say nothing don't count");
        let few = line(&points, &[1.0, 500.0, 3.0, 4.0], AltitudeMode::ClampToGround);
        let want = line(&[points[0], points[2], points[3]], &[1.0, 3.0, 4.0], AltitudeMode::ClampToGround);
        assert_eq!((simplified(&few, 2.0), simplified(&few, 0.001)), (want, few), "but stay");
        // Two corners in one place: the one that stays has its own.
        let twice = line(&[[1.0, 1.0], [2.0, 2.0], [2.0, 2.0]], &[10.0, 20.0, 30.0], AltitudeMode::ClampToGround);
        let want = line(&[[1.0, 1.0], [2.0, 2.0]], &[10.0, 30.0], AltitudeMode::ClampToGround);
        assert_eq!(simplified(&twice, 2.0), want);
        let up = line(&points, &[0.0, 500.0, 0.0, 0.0], AltitudeMode::Absolute);
        assert_eq!(simplified(&up, 2.0), up);
        let mut p = Plan::default();
        let overlay = p.add_overlay("O".into(), "o.kml".into(), vec![flat.clone()]);
        let (k, steps) = (ShapeKey { overlay, shape: 0 }, p.steps().1);
        for m in [2.0, 5000.0] {
            p.edit_shape(k, Some(7), |s| *s = simplified(&flat, m));
        }
        assert_eq!((corners(p.shape_of(k).unwrap()), p.steps().1), (2, steps + 1));
        assert!(p.cancel_live(7) && !p.cancel_live(7));
        assert_eq!((p.shape_of(k), p.steps().1, p.can_redo()), (Some(&flat), steps, false));
    }

    #[test]
    fn a_fence_from_a_shape_is_one_step() {
        let mut p = Plan::default();
        let k = p.start_shape(ShapeKind::Polygon, (41.0, -87.0));
        assert_eq!(p.fence_from_shape(ShapeKey { shape: 9, ..k }, true).zones, 0);
        for at in [(41.0, -86.9), (41.1, -86.9)] {
            p.add_shape_corner(k, None, at, None);
        }
        assert_eq!(p.fence_from_shape(k, false).zones, 1);
        assert!(p.shape().is_none() && p.fit.is_none());
        let rows = p.doc(MissionKind::Fence).rows();
        assert!(rows.len() == 3 && rows.iter().all(|r| r.item.command == cmd::POLY_OUT));
        p.undo();
        assert!(p.doc(MissionKind::Fence).rows().is_empty() && p.shape_of(k).is_some());
    }
}
