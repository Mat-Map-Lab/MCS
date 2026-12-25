//! Snapping, as in drawing programs: an element's edges or middle line up with the HUD's middle
//! and edges, the other elements' edges and middles, and their mirror image about the middle, so
//! the two tapes sit alike. Only within a few pixels: anywhere between stays free.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Center,
    Edge,
    Element,
    /// With the other element's own edge or middle, on the other side.
    Mirror(f32),
    Grid,
}

/// A line to snap to, on one axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub at: f32,
    pub kind: Kind,
}

/// What there is to snap to on a HUD `span` long. `others`: where the other elements start and how
/// long they are; `grid`: into how many parts it is divided.
pub fn lines(span: f32, others: &[(f32, f32)], grid: u32) -> Vec<Line> {
    let line = |at, kind| Line { at, kind };
    let mut all = vec![line(span / 2.0, Kind::Center), line(0.0, Kind::Edge), line(span, Kind::Edge)];
    for (from, size) in others {
        for at in [*from, from + size / 2.0, from + size] {
            all.push(line(at, Kind::Element));
            all.push(line(span - at, Kind::Mirror(at)));
        }
    }
    all.extend((1..grid).map(|i| line(span * i as f32 / grid as f32, Kind::Grid)));
    all
}

/// How far to move a box from `from`, `size` long, and what it lines up with then. The grid gives
/// way to anything else in reach.
pub fn snap(from: f32, size: f32, lines: &[Line], reach: f32) -> (f32, Vec<Line>) {
    let own = [from, from + size / 2.0, from + size];
    let near = lines.iter().flat_map(|l| own.iter().map(move |a| (l.at - a, l.kind)));
    let score = |(by, kind): &(f32, Kind)| by.abs() + if *kind == Kind::Grid { reach } else { 0.0 };
    let best = near.filter(|n| n.0.abs() <= reach).min_by(|a, b| score(a).total_cmp(&score(b)));
    let Some((by, _)) = best else { return (0.0, Vec::new()) };
    let mut met: Vec<Line> = Vec::new();
    for l in lines.iter().filter(|l| own.iter().any(|a| (a + by - l.at).abs() < 0.5)) {
        let same = |m: &Line| std::mem::discriminant(&m.kind) == std::mem::discriminant(&l.kind) && (m.at - l.at).abs() < 0.5;
        if !met.iter().any(same) {
            met.push(*l);
        }
    }
    (by, met)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_snaps_to_what_is_near() {
        let all = lines(500.0, &[(20.0, 60.0)], 0);
        // Its middle to the HUD's.
        let (by, met) = snap(222.0, 50.0, &all, 6.0);
        assert_eq!(by, 3.0);
        assert_eq!(met, [Line { at: 250.0, kind: Kind::Center }]);
        // As the other one, on the other side.
        let (by, met) = snap(417.0, 60.0, &all, 6.0);
        assert_eq!(by, 3.0);
        assert!(
            met.contains(&Line {
                at: 480.0,
                kind: Kind::Mirror(20.0)
            }),
            "{met:?}"
        );
        assert_eq!(snap(300.0, 50.0, &all, 6.0), (0.0, vec![]));
    }

    #[test]
    fn the_grid_gives_way() {
        // A grid line 1 px off, an element 4 px off.
        let all = [
            Line { at: 101.0, kind: Kind::Grid },
            Line {
                at: 104.0,
                kind: Kind::Element,
            },
        ];
        assert_eq!(snap(100.0, 40.0, &all, 6.0).0, 4.0);
        assert_eq!(snap(100.0, 40.0, &all[..1], 6.0).0, 1.0);
        assert_eq!(lines(400.0, &[], 4).iter().filter(|l| l.kind == Kind::Grid).count(), 3);
    }
}
