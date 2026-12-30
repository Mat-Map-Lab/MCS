//! The plan's runways: each a line from the threshold landed over to the far end, with its
//! approaches, the centerline extended out from both (src/mission/runways.ts, planStore.ts). A
//! mission waypoint can be held on an approach: a lock the solver keeps with the others, so it
//! slides along the centerline when dragged and goes with the runway when that is moved, turned or
//! reversed. Kept in the .mission file, never sent to the vehicle.

use mcs_mission::missionfile::RunwayAim;

use super::*;
use crate::constraints::{GlidePath, Line};
use crate::runway::{self, End, Held};

/// Closer to the glide path than this (m), a waypoint is on it.
const GLIDE_OFF_M: f64 = 0.05;

/// Made by MCS from a survey's or a loiter's settings.
pub fn is_made(r: &Item) -> bool {
    r.survey.is_some() || r.entry_point
}

/// Whether a mission row can be held on a runway's approach.
pub fn can_hold(r: &Item) -> bool {
    !is_made(r) && has_position(&r.item)
}

/// LAND, VTOL_LAND: held on a runway, it goes to the aim point there.
fn is_land(command: u16) -> bool {
    matches!(command, 21 | 85)
}

/// The runway end whose approach held row `i` is on: the nearer one; for a landing, whose aim point
/// may be anywhere on the runway, the one it is flown to from the waypoint before it.
fn held_end(r: &Runway, rows: &[Item], (i, row): (usize, &Item)) -> End {
    let before = || rows.iter().take(i).rfind(|x| has_position(&x.item) && !is_land(x.item.command));
    let from = Some(row).filter(|x| !is_land(x.item.command)).or_else(before).unwrap_or(row);
    runway::end_at(r, from.at())
}

/// What an approach's height at its aim point is measured from: the ground there, unless set.
pub fn height_frame(a: &RunwayApproach) -> u8 {
    a.height_frame.unwrap_or(TERRAIN)
}

/// The height above sea level altitudes in `frame` start from at an approach's aim point.
fn frame_zero(a: &RunwayApproach, home: Option<&MissionItem>, frame: u8) -> Option<f64> {
    match frame {
        ABSOLUTE => Some(0.0),
        RELATIVE => home_set(home).map(|h| h.z),
        TERRAIN => a.ground,
        _ => None,
    }
}

/// The glide path to `end` in a row's altitude frame. None without an angle, or where the two can't
/// be compared: home or the ground at the aim point not known, an altitude above the terrain.
fn glide_for(r: &Runway, end: End, home: Option<&MissionItem>, frame: u8) -> Option<GlidePath> {
    let a = runway::approach(r, end);
    let tan = a.angle.filter(|_| frame != TERRAIN)?.to_radians().tan();
    let (at, height) = (runway::aim_along(r, end), a.height.unwrap_or(0.0));
    let alt = if height_frame(&a) == frame {
        height
    } else {
        frame_zero(&a, home, height_frame(&a))? + height - frame_zero(&a, home, frame)?
    };
    Some(GlidePath { alt, tan, at })
}

/// Where a held row is to be on the glide path of its end.
#[derive(Clone, Copy, Debug)]
pub struct OnGlide {
    pub end: End,
    pub alt: f64,
    /// How far (m) before the aim point; negative: past it, where the path is level.
    pub before: f64,
}

/// None: its altitude is free.
fn glide_at(r: &Runway, home: Option<&MissionItem>, rows: &[Item], i: usize) -> Option<OnGlide> {
    let row = rows.get(i)?;
    let end = held_end(r, rows, (i, row));
    let g = glide_for(r, end, home, row.item.frame)?;
    let dir = if end == 0 { 1.0 } else { -1.0 };
    let before = dir * (g.at - runway::along(r, row.at()));
    Some(OnGlide {
        end,
        alt: g.alt + g.tan * before.max(0.0),
        before,
    })
}

/// The line row `i` is held on, for the solver.
pub(super) fn line_of(s: &State, i: usize) -> Option<Line> {
    let row = s.rows.get(i)?;
    let r = s.runways.iter().find(|r| Some(r.id) == row.runway)?;
    let home = s.home.as_ref().map(|h| &h.item);
    // Nearer one end or the other; a landing is on its own end's path wherever it is.
    let split = match held_end(r, &s.rows, (i, row)) {
        _ if !is_land(row.item.command) => runway::length(r) / 2.0,
        0 => f64::INFINITY,
        _ => f64::NEG_INFINITY,
    };
    Some(Line {
        lat: r.lat,
        lon: r.lon,
        bearing: runway::heading(r),
        split,
        glide: [0, 1].map(|end| glide_for(r, end, home, row.item.frame)),
    })
}

/// A row that has no position, or is made by MCS, isn't held on an approach.
pub(super) fn drop_ties(rows: &mut [Item]) {
    for r in rows.iter_mut().filter(|r| r.runway.is_some()) {
        if !can_hold(r) {
            r.runway = None;
        }
    }
}

/// Where held row `i` goes when it is put on runway `r`: a landing to its aim point, any other to
/// the nearest point of the approach (from where it is).
fn held_target(r: &Runway, rows: &[Item], (i, row): (usize, &Item)) -> LatLon {
    if is_land(row.item.command) {
        runway::aim_point(r, held_end(r, rows, (i, row)))
    } else {
        row.at()
    }
}

/// Send these rows there, each as near as the locks allow. None: they allow it nowhere. Else the
/// state after it, and whether anything moved.
fn send(s: &State, to: &[(Uid, LatLon)], path: LegPath) -> Option<(Vec<Item>, bool)> {
    let v = solvable(s, path);
    let places = to
        .iter()
        .filter_map(|(uid, at)| Some((v.keys.iter().position(|k| *k == Some(*uid))?, at.0, at.1)))
        .collect();
    let done = constraints::solve(&v.points, v.home_alt, &SolveEdit::Move(places));
    let mut rows = s.rows.clone();
    if done.ok {
        move_rows(&mut rows, &v, &done);
    }
    done.ok.then_some((rows, !done.moved.is_empty()))
}

/// Put the waypoints held on a glide path back on it, where something else moved it off them:
/// home's altitude, their altitude frame.
pub(super) fn settle_glide(s: &mut State, path: LegPath) {
    if !s.runways.iter().any(|r| (0..2).any(|e| runway::approach(r, e).angle.is_some())) {
        return;
    }
    let home = s.home.as_ref().map(|h| &h.item);
    let off = |(i, row): &(usize, &Item)| {
        let r = s.runways.iter().find(|r| Some(r.id) == row.runway).filter(|_| can_hold(row));
        r.and_then(|r| glide_at(r, home, &s.rows, *i))
            .is_some_and(|g| (row.item.z - g.alt).abs() > GLIDE_OFF_M)
    };
    let to: Vec<(Uid, LatLon)> = s.rows.iter().enumerate().filter(off).map(|(_, r)| (r.uid, r.at())).collect();
    if !to.is_empty()
        && let Some((rows, _)) = send(s, &to, path)
    {
        s.rows = rows;
    }
}

/// Held rows of `uids`, moved by hand with others, go back on their approaches; where the locks
/// don't let them, they stay as they were in `before`.
pub(super) fn settle_moved(s: &mut State, before: &[Item], uids: &BTreeSet<Uid>, path: LegPath) {
    let held = |r: &&Item| r.runway.is_some() && uids.contains(&r.uid);
    let to: Vec<(Uid, LatLon)> = s.rows.iter().filter(held).map(|r| (r.uid, r.at())).collect();
    if to.is_empty() {
        return;
    }
    match send(s, &to, path) {
        Some((rows, _)) => s.rows = rows,
        None => {
            for r in s.rows.iter_mut().filter(|r| r.runway.is_some()) {
                if let Some(was) = before.iter().find(|b| b.uid == r.uid) {
                    r.item.clone_from(&was.item);
                }
            }
        }
    }
}

/// A row with a runway made a landing goes to its aim point. Whether the locks let it.
pub(super) fn settle_landings(s: &mut State, before: &State, path: LegPath) -> bool {
    let was_land = |uid| {
        before
            .rows
            .iter()
            .find(|r| r.uid == uid)
            .is_none_or(|r| r.runway.is_none() || is_land(r.item.command))
    };
    let turned = |r: &&Item| r.runway.is_some() && is_land(r.item.command) && can_hold(r) && !was_land(r.uid);
    let uids: Vec<Uid> = s.rows.iter().filter(turned).map(|r| r.uid).collect();
    let to: Vec<(Uid, LatLon)> = uids
        .into_iter()
        .filter_map(|uid| {
            let held = s.rows.iter().enumerate().find(|(_, r)| r.uid == uid)?;
            let r = s.runways.iter().find(|r| Some(r.id) == held.1.runway)?;
            Some((uid, held_target(r, &s.rows, held)))
        })
        .collect();
    if to.is_empty() {
        return true;
    }
    let sent = send(s, &to, path);
    let ok = sent.is_some();
    if let Some((rows, _)) = sent {
        s.rows = rows;
    }
    ok
}

/// An aim point whose ground's height isn't known yet: the runway, its end, and where.
pub type GroundAsked = (u32, End, LatLon);

impl Plan {
    pub fn runway_of(&self, id: u32) -> Option<&Runway> {
        self.runways().iter().find(|r| r.id == id)
    }

    /// Change what isn't about where it is: nothing held on it moves.
    pub(super) fn edit_runway_look(&mut self, id: u32, f: impl FnOnce(&mut Runway)) {
        self.edit_look(|s| {
            if let Some(r) = s.runways.iter_mut().find(|r| r.id == id) {
                f(r);
            }
        });
    }

    /// Where the glide path has mission row `i`.
    pub fn glide_at(&self, r: &Runway, i: usize) -> Option<OnGlide> {
        glide_at(r, self.home(), self.rows(), i)
    }

    /// The glide path to a runway's `end`, above sea level. None: no angle set, or its height isn't known.
    pub fn glide_path(&self, r: &Runway, end: End) -> Option<GlidePath> {
        glide_for(r, end, self.home(), ABSOLUTE)
    }

    /// The waypoints held on a runway's approaches.
    pub fn held_on(&self, r: &Runway) -> Vec<Held> {
        let rows = self.rows();
        let on = |(_, row): &(usize, &Item)| row.runway == Some(r.id) && can_hold(row);
        rows.iter()
            .enumerate()
            .filter(on)
            .map(|(i, row)| Held {
                at: row.at(),
                n: i + 1,
                end: held_end(r, rows, (i, row)),
            })
            .collect()
    }

    /// Why an edit of mission row `key`, or of the leg to it, was refused: names the runway whose
    /// approach holds either end, since no padlock shows that lock.
    pub(super) fn refused_at(&self, key: Option<Uid>) -> String {
        let path: Vec<&Item> = self.rows().iter().filter(|r| has_position(&r.item)).collect();
        let at = path.iter().position(|r| Some(r.uid) == key);
        let runway = |i: usize| path.get(i).and_then(|r| r.runway);
        let held = at.and_then(|i| runway(i).or_else(|| runway(i.checked_sub(1)?)));
        match held.and_then(|id| self.runway_of(id)) {
            None => REFUSED.into(),
            Some(r) => format!(
                "That conflicts with {}'s approach or a locked value: take a waypoint off the approach or unlock a value first.",
                r.name
            ),
        }
    }

    /// Set the runways and rows as an edit of them leaves both. Neither is sent to the vehicle: the
    /// mission is marked changed only if a waypoint moved.
    fn put_runways(&mut self, runways: Vec<Runway>, rows: Vec<Item>, moved: bool, live: Option<u64>) {
        let dirty = self.mission.dirty;
        self.edit(MissionKind::Mission, live, |s| (s.runways, s.rows) = (runways, rows));
        if !moved {
            self.mission.dirty = dirty;
        }
    }

    /// The same as part of the undo step before.
    fn amend_runways(&mut self, runways: Vec<Runway>, rows: Vec<Item>, moved: bool) {
        (self.mission.state.runways, self.mission.state.rows) = (runways, rows);
        let dirty = self.mission.dirty;
        self.mission.changed();
        self.mission.dirty = dirty || moved;
        self.changed_file();
        self.revision += 1;
    }

    /// The runways with `next` added or changed, and the rows that go with it: those held on its
    /// approach, each as far from the end it is nearer to as it was. None: the locks don't allow it.
    fn with_runway(&self, next: &Runway) -> Option<(Vec<Runway>, Vec<Item>, bool)> {
        let mut s = self.mission.state.clone();
        let Some(old) = s.runways.iter_mut().find(|r| r.id == next.id) else {
            s.runways.push(next.clone());
            return Some((s.runways, s.rows, false));
        };
        let old = std::mem::replace(old, next.clone());
        let named = Runway {
            name: next.name.clone(),
            ..old.clone()
        };
        if named == *next {
            return Some((s.runways, s.rows, false));
        }
        let longer = runway::length(next) - runway::length(&old);
        let target = |(i, row): (usize, &Item)| {
            let (at, end) = (row.at(), held_end(&old, &s.rows, (i, row)));
            // A landing at the aim point goes with it; one moved off it by hand goes as the others do.
            if is_land(row.item.command) && geo::distance_m(runway::aim_point(&old, end), at) < 1.0 {
                return runway::aim_point(next, end);
            }
            let past = if runway::end_at(&old, at) == 1 { longer } else { 0.0 };
            runway::on_centerline(next, runway::along(&old, at) + past)
        };
        let held = s.rows.iter().enumerate().filter(|(_, row)| row.runway == Some(next.id) && can_hold(row));
        let to: Vec<(Uid, LatLon)> = held.map(|(i, row)| (row.uid, target((i, row)))).collect();
        if to.is_empty() {
            return Some((s.runways, s.rows, false));
        }
        let (rows, moved) = send(&s, &to, self.leg_path())?;
        Some((s.runways, rows, moved))
    }

    /// Add or change a runway, by its id. False, and said why, when the locks don't allow it or it
    /// has no length. `quiet`: a drag, which stops there without a word.
    pub fn put_runway(&mut self, mut next: Runway, live: Option<u64>, quiet: bool) -> bool {
        let long = runway::length(&next);
        if long.is_nan() || long < 1.0 {
            return false;
        }
        // An aim point moved: the ground there is looked up again.
        if let Some(old) = self.runway_of(next.id).cloned() {
            for end in 0..2 {
                let (was, now) = (runway::aim_point(&old, end), runway::aim_point(&next, end));
                let ground = runway::approach(&next, end).ground;
                if ground.is_some() && ground == runway::approach(&old, end).ground && (was.0 - now.0).hypot(was.1 - now.1) > 1e-9 {
                    runway::approach_mut(&mut next, end).ground = None;
                }
            }
        }
        next.far = next.far.filter(|f| *f != RunwayApproach::default());
        match self.with_runway(&next) {
            Some((runways, rows, moved)) => self.put_runways(runways, rows, moved, live),
            None => {
                if !quiet {
                    self.warn(REFUSED);
                }
                return false;
            }
        }
        true
    }

    /// A click with the runway tool: the threshold first, then the far end, which makes the runway.
    pub fn runway_click(&mut self, at: LatLon) {
        let at = (at.0, wrap_lon(at.1));
        let Some(from) = self.runway_drawing() else {
            return self.draw(Drawing::Runway(at));
        };
        let mut r = Runway {
            id: self.runways().iter().map(|r| r.id).max().unwrap_or(0) + 1,
            name: String::new(),
            lat: from.0,
            lon: from.1,
            end_lat: at.0,
            end_lon: at.1,
            approach: RunwayApproach::default(),
            far: None,
            hidden: false,
            locked: false,
        };
        r.name = runway::default_name(&r, self.runways());
        let id = r.id;
        // On the threshold itself: still waiting for the far end.
        if self.put_runway(r, None, false) {
            self.finish_drawing();
            self.element = Some(Element::Runway(id));
        }
    }

    fn change_runway(&mut self, id: u32, live: Option<u64>, quiet: bool, f: impl FnOnce(&mut Runway)) -> bool {
        let Some(mut r) = self.runway_of(id).cloned() else { return false };
        let named = runway::has_default_name(&r);
        let was = runway::ends(&r);
        f(&mut r);
        // While it has the name it got by itself, that follows its headings. Same numbers: the same
        // name, its "(2)" too.
        if named && runway::ends(&r) != was && !runway::has_default_name(&r) {
            r.name = runway::default_name(&r, self.runways());
        }
        self.put_runway(r, live, quiet)
    }

    pub fn rename_runway(&mut self, id: u32, name: &str) {
        self.change_runway(id, None, false, |r| r.name = name.into());
    }

    /// Move one end. A drag (`live`) is one undo step, and where the locks stop it the end stays put.
    pub fn move_runway_end(&mut self, id: u32, end: End, at: LatLon, live: Option<u64>) -> bool {
        let at = (at.0, wrap_lon(at.1));
        self.change_runway(id, live, live.is_some(), |r| {
            if end == 0 {
                (r.lat, r.lon) = at;
            } else {
                (r.end_lat, r.end_lon) = at;
            }
        })
    }

    /// Turn it about its threshold to this landing heading (degrees true).
    pub fn set_runway_heading(&mut self, id: u32, deg: f64, live: Option<u64>) -> bool {
        self.change_runway(id, live, false, |r| {
            (r.end_lat, r.end_lon) = geo::destination((r.lat, r.lon), deg, runway::length(r))
        })
    }

    /// Move the far end to make it this long (m).
    pub fn set_runway_length(&mut self, id: u32, m: f64, live: Option<u64>) -> bool {
        m >= 1.0 && self.change_runway(id, live, false, |r| (r.end_lat, r.end_lon) = runway::on_centerline(r, m))
    }

    /// Set the angle of the approach to an end (degrees above horizontal; None: the held waypoints'
    /// altitudes are free). They go on the glide path through its height at the aim point, once
    /// that is known.
    pub fn set_runway_angle(&mut self, id: u32, end: End, deg: Option<f64>, live: Option<u64>) -> bool {
        if deg.is_some_and(|d| !(d > 0.0 && d < 89.0)) {
            return false;
        }
        self.ask_ground_again(id, end);
        let ok = self.change_runway(id, live, false, |r| runway::approach_mut(r, end).angle = deg);
        if ok {
            self.glide_note(id);
        }
        ok
    }

    /// Set where on the runway the approach angle leads to; its height there stays the number it is.
    pub fn set_runway_aim(&mut self, id: u32, end: End, aim: RunwayAim) -> bool {
        self.change_runway(id, None, false, |r| {
            runway::approach_mut(r, end).aim = Some(aim).filter(|a| *a != RunwayAim::Start)
        })
    }

    /// Set how high the approach angle is at the aim point (m, in its height frame).
    pub fn set_runway_height(&mut self, id: u32, end: End, m: f64, live: Option<u64>) -> bool {
        self.change_runway(id, live, false, |r| runway::approach_mut(r, end).height = Some(m))
    }

    /// Measure that height from sea level, home or the ground. The height itself stays where it is,
    /// so its number changes; where the two can't be compared, the number stays.
    pub fn set_runway_height_frame(&mut self, id: u32, end: End, frame: u8) -> bool {
        let Some(a) = self.runway_of(id).map(|r| runway::approach(r, end)) else {
            return false;
        };
        self.ask_ground_again(id, end);
        let (from, to) = (frame_zero(&a, self.home(), height_frame(&a)), frame_zero(&a, self.home(), frame));
        let was = a.height.unwrap_or(0.0);
        let height = from.zip(to).map_or(was, |(from, to)| ((was + from - to) * 1000.0).round() / 1000.0);
        let ok = self.change_runway(id, None, false, |r| {
            let a = runway::approach_mut(r, end);
            (a.height_frame, a.height) = (Some(frame), Some(height));
        });
        if ok {
            self.glide_note(id);
        }
        ok
    }

    /// Land the other way: the ends swap, each keeping its own approach's settings, and the
    /// waypoints held on one approach go to the other.
    pub fn reverse_runway(&mut self, id: u32) {
        self.change_runway(id, None, false, |r| *r = runway::reversed(r));
    }

    /// Take a runway away; the waypoints held on its approach stay where they are, free.
    pub fn remove_runway(&mut self, id: u32) {
        let (mut runways, mut rows) = (self.runways().to_vec(), self.rows().to_vec());
        runways.retain(|r| r.id != id);
        for r in rows.iter_mut().filter(|r| r.runway == Some(id)) {
            r.runway = None;
        }
        self.put_runways(runways, rows, false, None);
    }

    /// Hold these mission rows on a runway's approach, or on none: each goes to the nearest point of
    /// it that its other locks allow, a landing to the aim point. False, and said why, when they
    /// allow none.
    pub fn hold_on_approach(&mut self, uids: &BTreeSet<Uid>, id: Option<u32>) -> bool {
        let runway = id.and_then(|id| self.runway_of(id)).cloned();
        if id.is_some() && runway.is_none() {
            return false;
        }
        let mut s = self.mission.state.clone();
        let mut changed: BTreeSet<Uid> = BTreeSet::new();
        for row in s.rows.iter_mut().filter(|r| uids.contains(&r.uid) && can_hold(r) && r.runway != id) {
            row.runway = id;
            changed.insert(row.uid);
        }
        if changed.is_empty() {
            return true;
        }
        let mut moved = false;
        if let Some(r) = &runway {
            let held = s.rows.iter().enumerate().filter(|(_, row)| changed.contains(&row.uid));
            let to: Vec<(Uid, LatLon)> = held.map(|(i, row)| (row.uid, held_target(r, &s.rows, (i, row)))).collect();
            match send(&s, &to, self.leg_path()) {
                Some((rows, m)) => (s.rows, moved) = (rows, m),
                None => {
                    self.warn(REFUSED);
                    return false;
                }
            }
        }
        self.put_runways(s.runways, s.rows, moved, None);
        if let Some(id) = id {
            self.glide_note(id);
        }
        true
    }

    /// Say why some waypoints held on a runway don't follow the approach angle to their end, if any don't.
    fn glide_note(&mut self, id: u32) {
        let Some(r) = self.runway_of(id) else { return };
        let rows = self.rows();
        let held: Vec<(u8, RunwayApproach)> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.runway == Some(id) && can_hold(row))
            .map(|(i, row)| (row.item.frame, runway::approach(r, held_end(r, rows, (i, row)))))
            .filter(|(_, a)| a.angle.is_some())
            .collect();
        let relative = |f: u8| f == RELATIVE;
        let needs_home = |(f, a): &(u8, RunwayApproach)| *f != TERRAIN && relative(*f) != relative(height_frame(a));
        if home_set(self.home()).is_none() && held.iter().any(needs_home) {
            let text = format!(
                "Set home first: {}'s approach angle can't be compared with these waypoints' altitudes without it.",
                r.name
            );
            self.warn(text);
        } else if held.iter().any(|h| h.0 == TERRAIN) {
            let text = format!(
                "Altitudes above terrain don't follow {}'s approach angle: choose Rel or Abs for those waypoints.",
                r.name
            );
            self.warn(text);
        }
    }

    // ------------------------------------------------------------ the ground at the aim points

    fn ask_ground_again(&mut self, id: u32, end: End) {
        if let Some(at) = self.runway_of(id).map(|r| runway::aim_point(r, end)) {
            self.no_ground.retain(|p| *p != at);
        }
    }

    /// The aim points whose ground is to be looked up: those of approaches with an angle.
    pub fn ground_asked(&self) -> Vec<GroundAsked> {
        let asked = |r: &Runway, end: End| {
            let (a, at) = (runway::approach(r, end), runway::aim_point(r, end));
            (a.angle.is_some() && a.ground.is_none() && !self.no_ground.contains(&at)).then_some((r.id, end, at))
        };
        self.runways().iter().flat_map(|r| [asked(r, 0), asked(r, 1)]).flatten().collect()
    }

    /// The ground's height there (None: not known), as part of the undo step that needed it.
    pub fn ground_runway(&mut self, (id, end, at): GroundAsked, ground: Option<f64>) {
        // Changed meanwhile: whatever it is now was looked up, or typed, on its own.
        let Some(mut r) = self.runway_of(id).filter(|r| runway::aim_point(r, end) == at).cloned() else {
            return;
        };
        let a = runway::approach(&r, end);
        if a.ground.is_some() || a.angle.is_none() {
            return;
        }
        let Some(ground) = ground else {
            self.no_ground.push(at);
            if height_frame(&a) == TERRAIN {
                self.warn(format!(
                    "{}'s approach angle starts from the ground at its aim point, and the height there isn't known: choose Abs or Rel for its \
                     elevation in the runway's settings, and type it.",
                    r.name
                ));
            }
            return;
        };
        runway::approach_mut(&mut r, end).ground = Some(ground);
        if let Some((runways, rows, moved)) = self.with_runway(&r) {
            return self.amend_runways(runways, rows, moved);
        }
        let a = runway::approach_mut(&mut r, end);
        (a.angle, a.ground) = (None, None);
        if let Some((runways, rows, moved)) = self.with_runway(&r) {
            self.amend_runways(runways, rows, moved);
        }
        self.warn(format!(
            "{}'s approach angle conflicts with a locked value, so it was taken off: unlock the value, then set the angle again.",
            r.name
        ));
    }
}

#[cfg(test)]
mod tests;
