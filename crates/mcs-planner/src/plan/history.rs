//! What was done to the mission, in one line for all of it: the three lists, the surveys and
//! runways among the commands, the overlays and the ground stations. Undo takes back the last step,
//! whatever it changed; any step can be gone back to.

use super::*;

const STEPS: usize = 200;

/// What a file has beside its contents. Goes with them: else Save would write what an undo brought
/// back over the file opened since.
#[derive(Clone, Default)]
pub(super) struct Origin {
    pub name: String,
    pub notes: String,
    pub path: Option<PathBuf>,
    pub partial: bool,
    pub save_asks: Option<SaveAsks>,
    pub unsaved: bool,
}

/// One step: what it changed, as it is on the other side of it.
#[derive(Default)]
pub(super) struct Step {
    pub what: String,
    /// By [`KINDS`].
    pub lists: [Option<State>; 3],
    pub overlays: Option<Vec<MapOverlay>>,
    pub gcs: Option<GroundStations>,
    pub origin: Option<Origin>,
    /// Another vehicle type was picked (`FAMILY`).
    pub family: Option<u8>,
}

impl Step {
    pub fn list(k: MissionKind, was: State) -> Self {
        let mut was = Some(was);
        Self {
            lists: KINDS.map(|of| if of == k { was.take() } else { None }),
            ..Self::default()
        }
    }

    /// This one and one after it, as one.
    fn with(mut self, later: Self) -> Self {
        for (own, l) in self.lists.iter_mut().zip(later.lists) {
            *own = own.take().or(l);
        }
        self.overlays = self.overlays.or(later.overlays);
        self.gcs = self.gcs.or(later.gcs);
        self.origin = self.origin.or(later.origin);
        self.family = self.family.or(later.family);
        self
    }

    fn kinds(&self) -> impl Iterator<Item = MissionKind> {
        KINDS.into_iter().zip(&self.lists).filter(|(_, l)| l.is_some()).map(|(k, _)| k)
    }
}

/// What a change that may be cancelled found, beside the mission: put back with it.
pub(super) struct Before {
    live: u64,
    /// What could be done again.
    future: Vec<Step>,
    /// Unsaved, and each list's `dirty`. None: saved since, or changed without a step.
    marks: Option<(bool, [bool; 3])>,
    /// `Plan::edits` after its last change.
    edits: u64,
}

#[derive(Default)]
pub(super) struct History {
    past: Vec<Step>,
    /// Taken back, the last one first.
    future: Vec<Step>,
    /// The drag or typing in progress: its later changes join the first one's step.
    pub live: Option<u64>,
    pub before: Option<Before>,
    /// Counts the steps.
    pushed: usize,
    /// Steps are being made into one: none is dropped before they are.
    joining: bool,
}

impl History {
    pub fn push(&mut self, step: Step) {
        self.past.push(step);
        self.pushed += 1;
        self.future.clear();
        self.live = None;
        self.before = None;
        self.trim();
    }

    fn trim(&mut self) {
        if !self.joining {
            self.past.drain(..self.past.len().saturating_sub(STEPS));
        }
    }
}

impl Plan {
    pub fn can_undo(&self) -> bool {
        !self.history.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.history.future.is_empty()
    }

    /// What Undo and Redo would take back and do again.
    pub fn next_steps(&self) -> [Option<&str>; 2] {
        [&self.history.past, &self.history.future].map(|l| l.last().map(|s| s.what.as_str()))
    }

    /// Every step, oldest first, with those taken back; and how many are done.
    pub fn steps(&self) -> (Vec<&str>, usize) {
        let h = &self.history;
        (h.past.iter().chain(h.future.iter().rev()).map(|s| s.what.as_str()).collect(), h.past.len())
    }

    /// Say better what the last step was.
    pub fn name_step(&mut self, what: impl Into<String>) {
        if let Some(s) = self.history.past.last_mut() {
            s.what = what.into();
        }
    }

    pub fn undo(&mut self) {
        self.step(true);
        self.show_change(true);
    }

    pub fn redo(&mut self) {
        self.step(false);
        self.show_change(false);
    }

    /// What `live` changes from here on may be cancelled.
    pub fn begin_live(&mut self, live: u64) {
        self.end_live();
        self.history.before = Some(Before {
            live,
            future: Vec::new(),
            marks: Some((self.unsaved, KINDS.map(|k| self.doc(k).dirty))),
            edits: self.edits,
        });
    }

    /// What is changed now is in a file or on the vehicle: cancelling is a change to that.
    pub(super) fn keep_marks(&mut self) {
        if let Some(b) = &mut self.history.before {
            b.marks = None;
        }
    }

    /// Take back what this drag or slider has changed, as if it never was (what could be done again and
    /// whether it is saved: after `begin_live`). False: it changed nothing, or something else was changed since.
    pub fn cancel_live(&mut self, live: u64) -> bool {
        if self.history.live != Some(live) {
            return false;
        }
        let before = self.history.before.take().filter(|b| b.live == live);
        let edits = self.edits;
        self.undo();
        self.history.future.pop();
        if let Some(b) = before {
            self.history.future = b.future;
            if let Some((unsaved, dirty)) = b.marks.filter(|_| b.edits == edits) {
                self.unsaved = unsaved;
                KINDS.into_iter().zip(dirty).for_each(|(k, d)| self.doc_mut(k).dirty = d);
            }
        }
        true
    }

    /// Undo or redo until this many steps are done.
    pub fn go_to(&mut self, done: usize) {
        while self.history.past.len() > done {
            self.undo();
        }
        while self.history.past.len() < done && self.can_redo() {
            self.redo();
        }
    }

    /// The tab of what was just taken back or done again: nothing changes out of sight.
    fn show_change(&mut self, back: bool) {
        let done = if back { &self.history.future } else { &self.history.past };
        let kinds: Vec<MissionKind> = done.last().map(|s| s.kinds().collect()).unwrap_or_default();
        if let Some(k) = kinds.first()
            && !kinds.contains(&self.active())
        {
            self.show_list(*k);
        }
    }

    pub(super) fn step(&mut self, back: bool) {
        let from = if back { &mut self.history.past } else { &mut self.history.future };
        let Some(mut s) = from.pop() else { return };
        self.changed_file();
        for (k, state) in KINDS.into_iter().zip(&mut s.lists) {
            let Some(state) = state else { continue };
            let d = self.doc_mut(k);
            std::mem::swap(&mut d.state, state);
            // Only a lock, or whether something is shown: nothing new to write to the vehicle.
            let items = |s: &State| s.rows.iter().map(|r| r.item.clone()).collect::<Vec<_>>();
            let home = |s: &State| s.home.as_ref().map(|h| h.item.clone());
            let quiet = !d.dirty && items(&d.state) == items(state) && home(&d.state) == home(state);
            d.changed();
            d.dirty &= !quiet;
            if k == MissionKind::Mission {
                self.made_for = None;
            }
        }
        if let Some(o) = &mut s.overlays {
            // The one selected may be another by its number.
            let of = |all: &[MapOverlay], id| all.iter().find(|o| o.id == id).map(|o| o.shapes.len());
            let same = |k: &ShapeKey| of(&self.overlays, k.overlay) == of(o, k.overlay);
            self.picked_shape = self.picked_shape.filter(same);
            if let Some(Drawing::Shape(k)) = self.drawing()
                && !same(&k)
            {
                self.forget_drawing();
            }
            std::mem::swap(&mut self.overlays, o);
            self.overlays_changed += 1;
        }
        if let Some(g) = &mut s.gcs {
            std::mem::swap(&mut self.gcs, g);
        }
        if let Some(o) = &mut s.origin {
            std::mem::swap(&mut self.name, &mut o.name);
            std::mem::swap(&mut self.notes, &mut o.notes);
            std::mem::swap(&mut self.path, &mut o.path);
            std::mem::swap(&mut self.partial, &mut o.partial);
            std::mem::swap(&mut self.save_asks, &mut o.save_asks);
            std::mem::swap(&mut self.unsaved, &mut o.unsaved);
        }
        if let Some(f) = &mut s.family {
            let was = FAMILY.get();
            FAMILY.set(f);
            // Not while a connected vehicle says it.
            if self.family == was {
                self.family = *f;
            }
            *f = was;
        }
        let to = if back { &mut self.history.future } else { &mut self.history.past };
        to.push(s);
        self.history.live = None;
        self.settle();
    }

    /// Something was changed from `was`: a step of its own, or more of the drag or typing going on
    /// (which may change several lists).
    pub(super) fn record(&mut self, live: Option<u64>, was: Step) {
        let first = if live.is_some() && self.history.live == live {
            self.history.past.pop()
        } else {
            None
        };
        let joins = first.is_some();
        let mut before = self.history.before.take().filter(|b| live == Some(b.live));
        if let Some(b) = &mut before {
            b.marks = b.marks.filter(|_| b.edits == self.edits);
            if !joins {
                b.future = std::mem::take(&mut self.history.future);
            }
        }
        let mut step = match first {
            Some(s) => s.with(was),
            None => was,
        };
        step.what = self.describe(&step);
        if joins {
            self.history.past.push(step);
            self.history.future.clear();
        } else {
            self.history.push(step);
        }
        self.history.live = live;
        self.changed_file();
        self.history.before = before.map(|b| Before { edits: self.edits, ..b });
    }

    /// The steps `f` makes, however many, as one. Whether it made any.
    pub fn as_one(&mut self, f: impl FnOnce(&mut Self)) -> bool {
        let before = self.history.pushed;
        let outer = std::mem::replace(&mut self.history.joining, true);
        f(self);
        self.history.joining = outer;
        let n = self.history.pushed - before;
        let at = self.history.past.len().saturating_sub(n);
        let all = self.history.past.drain(at..).reduce(Step::with);
        if let Some(s) = all {
            let what = if n == 1 { s.what.clone() } else { self.describe(&s) };
            self.history.past.push(Step { what, ..s });
        }
        self.history.trim();
        n > 0
    }

    /// The same without a trace in the history, to see what it would come to; taken back again.
    pub(super) fn tried<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let kept = std::mem::take(&mut self.history);
        let (dirty, selected) = (self.mission.dirty, self.mission.selected.clone());
        let (unsaved, anchor, said) = (self.unsaved, self.mission.anchor, self.said.len());
        let out = f(self);
        while self.can_undo() {
            self.step(true);
        }
        self.history = kept;
        (self.mission.dirty, self.mission.selected, self.unsaved, self.mission.anchor) = (dirty, selected, unsaved, anchor);
        self.said.truncate(said);
        out
    }

    /// In words, by what it changed.
    fn describe(&self, was: &Step) -> String {
        let lists: Vec<(MissionKind, &State)> = KINDS.into_iter().zip(&was.lists).filter_map(|(k, l)| Some((k, l.as_ref()?))).collect();
        match lists.as_slice() {
            [] => {}
            [(k, state)] => return describe_list(*k, state, &self.doc(*k).state),
            all => {
                let gone = |k: MissionKind, s: &State| s.rows.len().saturating_sub(self.doc(k).rows().len());
                return match all.iter().map(|(k, s)| gone(*k, s)).sum::<usize>() {
                    0 => format!("Move items of {} lists", all.len()),
                    n => format!("Delete {n} items of {} lists", all.len()),
                };
            }
        }
        if let Some(o) = &was.overlays {
            let say = |o: &MapOverlay| format!("overlay {}", o.name);
            return named(o, &self.overlays, |o| (o.id, !o.visible, o.locked), say).unwrap_or_else(|| "Change the overlays".into());
        }
        let points = was.gcs.as_ref().and_then(|g| {
            let say = |p: &GcsPoint| format!("ground station {}", p.name);
            named(&g.points, &self.gcs.points, |p| (p.id, p.hidden, p.locked), say)
        });
        points.unwrap_or_else(|| "Change the ground station settings".into())
    }
}

/// What came, went or changed among named things. `of`: the id, and whether it is hidden and locked.
fn named<T: PartialEq>(was: &[T], now: &[T], of: fn(&T) -> (u32, bool, bool), name: impl Fn(&T) -> String) -> Option<String> {
    let old = |x: &T| was.iter().find(|y| of(y).0 == of(x).0);
    let one = |verb: &str, l: Vec<&T>| match l.as_slice() {
        [] => None,
        [x] => Some(format!("{verb} {}", name(x))),
        [x, ..] => Some(format!("{verb} {} and {} more", name(x), l.len() - 1)),
    };
    let toggled = now.iter().find(|x| old(x).is_some_and(|y| of(y).1 != of(x).1));
    toggled
        .map(|x| format!("{} {}", if of(x).1 { "Hide" } else { "Show" }, name(x)))
        .or_else(|| {
            let x = now.iter().find(|x| old(x).is_some_and(|y| of(y).2 != of(x).2))?;
            Some(format!("{} {}", if of(x).2 { "Lock" } else { "Unlock" }, name(x)))
        })
        .or_else(|| one("Add", now.iter().filter(|x| old(x).is_none()).collect()))
        .or_else(|| one("Delete", was.iter().filter(|x| !now.iter().any(|y| of(y).0 == of(x).0)).collect()))
        .or_else(|| one("Change", now.iter().filter(|x| !was.contains(x)).collect()))
}

fn describe_list(k: MissionKind, was: &State, now: &State) -> String {
    let (one, many) = match k {
        MissionKind::Mission => ("item", "items"),
        MissionKind::Fence => ("fence point", "fence points"),
        MissionKind::Rally => ("rally point", "rally points"),
    };
    let own = |r: &&Item| !is_made(r);
    let old: HashMap<Uid, (usize, &Item)> = was.rows.iter().enumerate().map(|(i, r)| (r.uid, (i, r))).collect();
    let new: HashMap<Uid, usize> = now.rows.iter().enumerate().map(|(i, r)| (r.uid, i)).collect();
    let added: Vec<Uid> = now.rows.iter().filter(own).map(|r| r.uid).filter(|u| !old.contains_key(u)).collect();
    let gone: Vec<Uid> = was.rows.iter().filter(own).map(|r| r.uid).filter(|u| !new.contains_key(u)).collect();
    let place = |u: &Uid| new.get(u).copied().or(old.get(u).map(|o| o.0)).map_or(0, |i| i + 1);
    let survey = |v: &Survey| format!("survey {}", v.name);
    let surveys = || named(&was.surveys, &now.surveys, |v| (v.id, v.hidden, v.locked), survey);
    if now.rows.is_empty() && was.rows.len() > 1 {
        return match k {
            MissionKind::Mission => "Clear the commands".into(),
            _ => format!("Clear the {many}"),
        };
    }
    // Its rows are plain ones now.
    let left = was.surveys.iter().find(|v| !now.surveys.iter().any(|x| x.id == v.id));
    let plain = |v: &Survey| {
        let mut rows = now.rows.iter().filter(|r| r.survey.is_none());
        rows.any(|r| old.get(&r.uid).is_some_and(|o| o.1.survey == Some(v.id)))
    };
    if let Some(v) = left.filter(|v| plain(v)) {
        return format!("Decompose {}", survey(v));
    }
    if was.surveys.len() != now.surveys.len()
        && added.is_empty()
        && gone.is_empty()
        && let Some(s) = surveys()
    {
        return s;
    }
    let lost = was.surveys.len().saturating_sub(now.surveys.len());
    match (added.as_slice(), gone.as_slice()) {
        ([], []) => {}
        ([x], []) => return format!("Add {one} {}", place(x)),
        ([], [x]) if lost == 0 => return format!("Delete {one} {}", place(x)),
        (add, []) => return format!("Add {} {many}", add.len()),
        ([], del) => return format!("Delete {} {many}", del.len() + lost),
        _ => return format!("Replace the {}", if k == MissionKind::Mission { "commands" } else { many }),
    }
    let at = |s: &State| s.home.as_ref().map(|h| h.item.clone());
    if at(was) != at(now) {
        return if at(now).is_some() { "Move home".into() } else { "Clear home".into() };
    }
    let held = |s: &State| s.home.as_ref().is_some_and(|h| h.locks.contains(&LockAttr::Pos));
    if held(was) != held(now) {
        return if held(now) { "Lock home".into() } else { "Unlock home".into() };
    }
    if let Some(r) = named(&was.runways, &now.runways, |r| (r.id, r.hidden, r.locked), |r| r.name.clone()) {
        return r;
    }
    if let Some(s) = surveys() {
        return s;
    }
    let order = |s: &State| s.rows.iter().filter(own).map(|r| r.uid).collect::<Vec<_>>();
    if order(was) != order(now) {
        return format!("Reorder the {many}");
    }
    let changed: Vec<(&Item, &Item)> = now
        .rows
        .iter()
        .filter(own)
        .filter_map(|r| old.get(&r.uid).filter(|w| w.1 != r).map(|w| (w.1, r)))
        .collect();
    let which = match changed.as_slice() {
        [] => return "Change the order of a survey".into(),
        [(_, r)] => format!("{one} {}", place(&r.uid)),
        all => format!("{} {many}", all.len()),
    };
    let all = |f: fn(&Item, &Item) -> bool| changed.iter().all(|(w, r)| f(w, r));
    if all(|w, r| w.item.command != r.item.command) {
        return format!("Change the type of {which}");
    }
    if all(|w, r| r.locks.len() > w.locks.len()) {
        return format!("Lock {which}");
    }
    if all(|w, r| r.locks.len() < w.locks.len() || (w.runway.is_some() && r.runway.is_none())) {
        return format!("Unlock {which}");
    }
    if all(|w, r| r.runway.is_some() && r.runway != w.runway) {
        return format!("Hold {which} on a runway");
    }
    if all(|w, r| w.at() != r.at()) {
        return format!("Move {which}");
    }
    if all(|w, r| w.item.z != r.item.z) {
        return format!("Change the altitude of {which}");
    }
    if all(|w, r| w.item.frame != r.item.frame) {
        return format!("Change the altitude frame of {which}");
    }
    format!("Change {which}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: MissionKind = MissionKind::Mission;
    const R: MissionKind = MissionKind::Rally;

    /// The lists, the ground stations and what was opened are one line, each step named.
    #[test]
    fn one_history_for_everything() {
        let mut p = Plan::default();
        let a = p.add_waypoint(41.0, -87.0, true);
        p.add_rally(41.1, -87.0);
        let s = p.add_station(41.2, -87.0);
        for lat in [41.01, 41.02] {
            p.update(M, a, Some(1), |it| it.x = lat);
        }
        for lat in [41.21, 41.22] {
            p.edit_gcs(Some(2), |g| g.points[0].lat = lat);
        }
        p.end_live();
        p.update(M, a, None, |it| it.z = 50.0);
        p.set_hidden(Element::Station(s), true);
        let names = [
            "Add item 1",
            "Add rally point 1",
            "Add ground station GCS 2",
            "Move item 1",
            "Change ground station GCS 2",
            "Change the altitude of item 1",
            "Hide ground station GCS 2",
        ];
        assert_eq!(p.steps(), (names.to_vec(), 7));

        p.go_to(2);
        assert_eq!((p.rows()[0].item.x, p.gcs().points.len(), p.steps().1), (41.0, 0, 2));
        assert_eq!(p.next_steps(), [Some("Add rally point 1"), Some("Add ground station GCS 2")]);
        p.undo();
        assert!(p.doc(R).rows().is_empty() && p.active() == R, "its tab is shown");
        p.go_to(7);
        assert_eq!((p.rows()[0].item.x, p.rows()[0].item.z, p.gcs().points[0].lat), (41.02, 50.0, 41.22));

        // Another edit after going back: what was taken back is gone.
        p.go_to(1);
        p.add_waypoint(41.3, -87.0, true);
        assert_eq!(p.steps(), (vec!["Add item 1", "Add item 2"], 2));
    }

    #[test]
    fn a_file_opened_and_a_selection_deleted_are_one_step_each() {
        let mut p = Plan::default();
        p.add_waypoint(41.0, -87.0, true);
        p.add_rally(41.1, -87.0);
        p.add_station(41.2, -87.0);
        p.saved(p.edits(), "mine.mission".into());
        for k in KINDS {
            let all: Vec<Uid> = p.doc(k).rows().iter().map(|r| r.uid).collect();
            p.select_many(k, all, true);
        }
        p.delete_selected();
        assert_eq!(p.steps().0.last(), Some(&"Delete 2 items of 2 lists"));
        assert!(p.is_unsaved());
        p.undo();
        assert_eq!((p.rows().len(), p.doc(R).rows().len()), (1, 1));
        p.saved(p.edits(), "mine.mission".into());
        p.open(PlanFile::default(), Some("harbor.mission".into()));
        p.partial = true;
        assert_eq!(p.steps().0.last(), Some(&"Open harbor.mission"));
        assert!(p.rows().is_empty() && p.gcs().points.is_empty() && !p.is_unsaved());
        p.undo();
        assert_eq!((p.rows().len(), p.doc(R).rows().len(), p.gcs().points.len()), (1, 1, 1));
        assert_eq!(p.path, Some("mine.mission".into()), "Save must not write it over the other file");
        assert!(!p.is_unsaved() && !p.partial);
        p.redo();
        assert!(p.partial, "goes with its file");
        p.saved(p.edits(), "copy.mission".into());
        assert!(!p.partial);
    }

    #[test]
    fn save_asks_when_the_file_may_not_be_meant() {
        let mut p = Plan::default();
        p.add_waypoint(41.0, -87.0, true);
        let (file, list) = (p.file(), p.to_mission(MissionKind::Mission));
        p.clear(MissionKind::Mission);
        assert_eq!(p.save_asks(), None, "it has no file");
        p.restore(file.clone(), None, true);
        assert_eq!(p.save_asks(), None, "nor from the last run");

        p.restore(file.clone(), Some("mine.mission".into()), false);
        p.add_waypoint(41.1, -87.0, true);
        assert_eq!(p.save_asks(), Some(SaveAsks::Restored));
        p.open(file.clone(), Some("harbor.mission".into()));
        assert_eq!(p.save_asks(), None, "just picked");
        p.undo();
        assert_eq!(p.save_asks(), Some(SaveAsks::Restored), "goes with its file");
        p.saved(p.edits(), "mine.mission".into());
        p.add_waypoint(41.2, -87.0, true);
        assert_eq!(p.save_asks(), None, "once");

        p.clear(MissionKind::Fence);
        assert_eq!(p.save_asks(), None, "it was empty");
        p.clear(MissionKind::Mission);
        assert_eq!(p.save_asks(), Some(SaveAsks::Replaced));
        p.open(file, Some("harbor.mission".into()));
        p.replace(MissionKind::Mission, list.clone());
        assert_eq!(p.save_asks(), None, "the vehicle has the same");
        p.replace(MissionKind::Mission, Mission { items: Vec::new(), ..list });
        assert_eq!(p.save_asks(), Some(SaveAsks::Replaced));
        p.start_new();
        assert_eq!(p.save_asks(), None);
    }

    /// Cancelled: not unsaved, and what was undone before can still be done again.
    #[test]
    fn a_cancelled_change_leaves_no_trace() {
        let mut p = Plan::default();
        let a = p.add_waypoint(41.0, -87.0, true);
        p.add_waypoint(41.1, -87.0, true);
        p.undo();
        p.saved(p.edits(), "mine.mission".into());
        let slide = |p: &mut Plan| [50.0, 60.0].into_iter().for_each(|z| p.update(M, a, Some(7), |it| it.z = z));
        let was = p.rows()[0].item.z;
        p.begin_live(7);
        slide(&mut p);
        assert!(p.is_unsaved() && p.doc(M).dirty && !p.can_redo());
        assert!(p.cancel_live(7));
        assert_eq!(
            (p.is_unsaved(), p.doc(M).dirty, p.steps(), p.rows()[0].item.z),
            (false, false, (vec!["Add item 1", "Add item 2"], 1), was)
        );
        // Saved with the change in it: without it, it isn't what the file has.
        p.begin_live(7);
        slide(&mut p);
        p.saved(p.edits(), "mine.mission".into());
        assert!(p.cancel_live(7) && p.is_unsaved() && p.doc(M).dirty);
        // Something else was changed since: that stays, and nothing can be done again.
        p.begin_live(7);
        slide(&mut p);
        p.update(M, a, None, |it| it.x = 41.5);
        assert!(!p.cancel_live(7) && !p.can_redo() && p.rows()[0].item.x == 41.5);
    }

    #[test]
    fn only_so_many_steps_are_kept() {
        let mut p = Plan::default();
        (0..250).for_each(|_| _ = p.add_waypoint(41.0, -87.0, true));
        assert_eq!(p.steps().1, STEPS);
        p.go_to(0);
        assert_eq!((p.rows().len(), p.can_undo()), (50, false));
    }

    /// More steps than are kept, made into one: undo takes back all of them, and the older ones stay.
    #[test]
    fn many_steps_as_one() {
        let mut p = Plan::default();
        p.add_waypoint(41.0, -87.0, true);
        assert!(p.as_one(|p| (0..STEPS + 50).for_each(|_| _ = p.add_waypoint(41.0, -87.0, true))));
        assert_eq!((p.rows().len(), p.steps().1), (STEPS + 51, 2));
        p.undo();
        assert_eq!((p.rows().len(), p.steps().1), (1, 1));
    }
}
