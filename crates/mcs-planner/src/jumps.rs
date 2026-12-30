//! The mission's dashed orange lines, on the 2D maps and in 3D alike, labeled: each DO_JUMP's line
//! back to its target and the leg back after a RETURN_TO_LAUNCH. (A loiter's exit tangent is no such
//! line: it is always flown, so the path's own leg starts there.) As the app's src/mission/jumps.ts and
//! extraLines.ts.

use std::collections::HashMap;

use mcs_mission::MissionItem;
use mcs_mission::mission_commands::COPTER;

use super::geo::{LatLon, home_set, path};
use super::leg_path::LegPath;
use super::spline::{continuous, jump_curve};
use super::terrain_legs::LoiterPaths;
use crate::plan::{Item, get_field, has_position};

/// From the waypoint the vehicle has just reached when the jump runs (else home) to where it jumps
/// to: the target, or the first row with a position after it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JumpLine {
    /// The DO_JUMP's row.
    pub index: usize,
    pub from: LatLon,
    pub to: LatLon,
    /// Rows the line runs from (None: home) and to.
    pub from_row: Option<usize>,
    pub to_row: usize,
    /// Row of the target itself: the walk runs on from it (a RETURN_TO_LAUNCH there returns;
    /// `to_row` is only where the line is drawn to).
    pub target_index: usize,
    /// Repeat count; negative: forever.
    pub repeat: f64,
}

/// `first_seq`: the "Jump to #" of the first row (1 on ArduPilot, where home is 0; 0 on PX4).
pub fn mission_jumps(home: Option<&MissionItem>, rows: &[Item], family: u8, first_seq: u16) -> Vec<JumpLine> {
    let at = |it: &MissionItem| (it.x, it.y);
    let line = |(index, row): (usize, &Item)| {
        let target = get_field(&row.item, "jumpTo", family)? - f64::from(first_seq);
        if target.fract() != 0.0 || !(0.0..rows.len() as f64).contains(&target) {
            return None; // not an item in this mission
        }
        let target_index = target as usize;
        let placed = |(_, r): &(usize, &Item)| has_position(&r.item);
        let from = rows.iter().enumerate().take(index).rfind(placed);
        let (to_row, to) = rows.iter().enumerate().skip(target_index).find(placed)?;
        Some(JumpLine {
            index,
            from: at(from.map_or_else(|| home_set(home), |(_, r)| Some(&r.item))?),
            to: at(&to.item),
            from_row: from.map(|(i, _)| i),
            to_row,
            target_index,
            repeat: get_field(&row.item, "repeat", family).unwrap_or(0.0),
        })
    };
    rows.iter().enumerate().filter_map(line).collect()
}

/// A leg's points: along its spline curve, if it has one, else as `path` goes; longitudes
/// continuous across the antimeridian.
pub fn leg_points(a: LatLon, b: LatLon, curve: Option<&[LatLon]>, path: LegPath) -> Vec<LatLon> {
    curve.map_or_else(|| path.points(a, b), continuous)
}

/// The leg back after a RETURN_TO_LAUNCH, as flown (`terrain_legs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReturnLeg {
    /// The RETURN_TO_LAUNCH's row.
    pub row: usize,
    pub from: LatLon,
    pub to: LatLon,
    /// It goes to this rally point (counted from 0), not home.
    pub rally: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExtraLine {
    /// The row it belongs to.
    pub index: usize,
    pub points: Vec<LatLon>,
    /// At the middle, with an arrowhead near the end.
    pub label: LineLabel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineLabel {
    pub text: String,
    /// The hover text.
    pub title: String,
}

pub const RALLY_UNREAD_NOTE: &str = "The vehicle's rally points aren't read yet: it may return to one of them instead of home.";

fn jump_label(j: &JumpLine) -> LineLabel {
    let (row, target) = (j.index + 1, j.target_index + 1);
    let n = j.repeat;
    let (times, how_often) = match n {
        n if n < 0.0 => ("∞".into(), "forever".into()),
        n => (format!("×{n}"), format!("{n} {}", if n == 1.0 { "time" } else { "times" })),
    };
    LineLabel {
        text: format!("{row} ↪ {target} {times}"),
        title: format!("DO_JUMP (item {row}): back to item {target}, {how_often}"),
    }
}

fn return_label(r: &ReturnLeg, rally_read: bool) -> LineLabel {
    let row = r.row + 1;
    let (to, place) = r
        .rally
        .map_or(("H".into(), "home".into()), |n| (format!("R{}", n + 1), format!("rally point {}", n + 1)));
    let mut title = format!("RETURN_TO_LAUNCH (item {row}): back to {place}.");
    if r.rally.is_none() && !rally_read {
        title = format!("{title} {RALLY_UNREAD_NOTE}");
    }
    LineLabel {
        text: format!("{row} ↪ {to}"),
        title,
    }
}

/// `flown`: the curves of jump legs as the walk of the mission flies them, by the DO_JUMP's row
/// (from where the vehicle is when it jumps); others are worked out from the list. `rally_read`:
/// the rally points the return may go to are known.
#[allow(clippy::too_many_arguments)]
pub fn extra_lines(
    home: Option<&MissionItem>,
    rows: &[Item],
    family: u8,
    loiters: &LoiterPaths,
    jumps: &[JumpLine],
    flown: &HashMap<usize, Vec<LatLon>>,
    back: Option<&ReturnLeg>,
    rally_read: bool,
    leg_path: LegPath,
) -> Vec<ExtraLine> {
    let path = if jumps.is_empty() { Vec::new() } else { path(home, rows) };
    let jump = |j: &JumpLine| {
        let curve = flown
            .get(&j.index)
            .cloned()
            .or_else(|| jump_curve(&path, rows, j.from_row, j.to_row, family == COPTER));
        // Right after a loiter it jumps from where that is left, not its center.
        let exit = j.from_row.and_then(|r| loiters.get(&r)?.exit);
        ExtraLine {
            index: j.index,
            points: leg_points(exit.unwrap_or(j.from), j.to, curve.as_deref(), leg_path),
            label: jump_label(j),
        }
    };
    let mut out: Vec<ExtraLine> = jumps.iter().map(jump).collect();
    out.extend(back.map(|r| ExtraLine {
        index: r.row,
        points: leg_points(r.from, r.to, None, leg_path),
        label: return_label(r, rally_read),
    }));
    out
}

#[cfg(test)]
mod tests {
    use mcs_mission::DO_JUMP;
    use mcs_mission::mission_commands::PLANE;

    use super::super::geo::distance_m;
    use super::super::radii::mission_radii;
    use super::super::terrain_legs::loiter_paths;
    use super::*;

    fn row(command: u16, lat: f64, param1: f64, param2: f64) -> Item {
        let item = MissionItem {
            command,
            frame: 3,
            param1,
            param2,
            ..MissionItem::home(lat, if lat == 0.0 { 0.0 } else { -87.0 }, 100.0)
        };
        Item {
            uid: 0,
            item,
            locks: vec![],
            survey: None,
            runway: None,
            tangent_entry: false,
            entry_point: false,
            poly: None,
        }
    }

    #[test]
    fn a_jump_starts_where_the_loiter_before_it_is_left() {
        let (mut loiter, mut jump) = (row(18, 40.02, 0.5, 0.0), row(DO_JUMP, 0.0, 1.0, 1.0));
        (loiter.item.param3, loiter.item.param4) = (100.0, 1.0);
        jump.item.y = 0.0;
        let rows = [row(16, 40.0, 0.0, 0.0), loiter, jump];
        let loiters = loiter_paths(&rows, PLANE, LegPath::ArduPlane, &mission_radii(&rows, PLANE, &|_| None));
        let jumps = mission_jumps(None, &rows, PLANE, 1);
        let lines = extra_lines(None, &rows, PLANE, &loiters, &jumps, &HashMap::new(), None, true, LegPath::ArduPlane);
        let from = lines[0].points[0];
        assert!((distance_m((40.02, -87.0), from) - 100.0).abs() < 0.1);
        assert!(from.1 > -87.0, "clockwise, southward: on the east side");
    }

    #[test]
    fn jumps_and_the_return() {
        // Row 2 is a command: a jump to it goes to the waypoint after it.
        let rows = [
            row(16, 40.01, 0.0, 0.0),
            row(178, 0.0, 0.0, 0.0),
            row(82, 40.02, 0.0, 0.0),
            row(16, 40.03, 0.0, 0.0),
            row(DO_JUMP, 0.0, 2.0, 1.0),
            row(DO_JUMP, 0.0, 1.0, -1.0),
            row(DO_JUMP, 0.0, 9.0, 3.0),
            row(20, 0.0, 0.0, 0.0),
        ];
        let jumps = mission_jumps(None, &rows, COPTER, 1);
        assert_eq!(
            jumps.iter().map(|j| (j.index, j.from_row, j.to_row, j.target_index)).collect::<Vec<_>>(),
            [(4, Some(3), 2, 1), (5, Some(3), 0, 0)]
        );
        let back = ReturnLeg {
            row: 7,
            from: (40.03, -87.0),
            to: (40.0, -87.0),
            rally: None,
        };
        let lines = extra_lines(
            None,
            &rows,
            COPTER,
            &LoiterPaths::new(),
            &jumps,
            &HashMap::new(),
            Some(&back),
            false,
            LegPath::GreatCircle,
        );
        let labels: Vec<_> = lines.iter().map(|l| (l.label.text.as_str(), l.label.title.as_str())).collect();
        assert_eq!(labels[0], ("5 ↪ 2 ×1", "DO_JUMP (item 5): back to item 2, 1 time"));
        assert_eq!(labels[1], ("6 ↪ 1 ∞", "DO_JUMP (item 6): back to item 1, forever"));
        assert_eq!(labels[2].0, "8 ↪ H");
        assert_eq!(labels[2].1, format!("RETURN_TO_LAUNCH (item 8): back to home. {RALLY_UNREAD_NOTE}"));
        assert_eq!(lines[0].points.len(), 65, "a curve to the spline waypoint");
        let rally = return_label(&ReturnLeg { rally: Some(1), ..back }, false);
        assert_eq!(
            (rally.text.as_str(), rally.title.as_str()),
            ("8 ↪ R2", "RETURN_TO_LAUNCH (item 8): back to rally point 2.")
        );
    }

    #[test]
    fn a_first_jump_runs_from_home() {
        let rows = [row(DO_JUMP, 0.0, 2.0, 3.0), row(16, 40.01, 0.0, 0.0)];
        assert!(mission_jumps(None, &rows, COPTER, 1).is_empty());
        let j = mission_jumps(Some(&MissionItem::home(40.0, -87.0, 0.0)), &rows, COPTER, 1);
        assert!(j.len() == 1 && j[0].from == (40.0, -87.0) && j[0].from_row.is_none());
    }
}
