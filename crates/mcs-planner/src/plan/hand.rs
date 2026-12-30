//! The tool in hand, and what is being drawn with it: one for all maps, and none when MCS starts. It
//! is put down by a click anywhere but on its map. It never changes the tab of the Mission panel,
//! nor the tab the tool.

use super::*;

/// What a click or drag on a map does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Tool {
    Home,
    Waypoint,
    Rally,
    Survey,
    SurveyCircle,
    SurveyLine,
    Gcs,
    Runway,
    PolyIn,
    PolyOut,
    CircleIn,
    CircleOut,
    Return,
    /// Draw into an overlay.
    ShapePolygon,
    ShapeLine,
    ShapePoint,
    /// Select what is inside.
    Box,
    Lasso,
    /// Place this survey's center.
    Center(u32),
    /// Place this ground station.
    Place(u32),
}

/// What clicks add to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drawing {
    /// A fence polygon.
    Fence(u32),
    Survey(u32),
    /// A polygon or line of an overlay.
    Shape(ShapeKey),
    /// Its threshold: the far end is next.
    Runway(LatLon),
}

#[derive(Default)]
pub(super) struct Hand {
    tool: Option<Tool>,
    drawing: Option<Drawing>,
    /// Picked up elsewhere than in a map's tools, for one thing: put down once that is done.
    once: bool,
    /// The map it is used on. None: the first one clicked.
    map: Option<u64>,
    /// The button that starts it is pressed.
    kept: bool,
}

impl Plan {
    pub fn tool(&self) -> Option<Tool> {
        self.hand.tool
    }

    pub fn drawing(&self) -> Option<Drawing> {
        self.hand.drawing
    }

    pub fn fence_drawing(&self) -> Option<u32> {
        match self.hand.drawing {
            Some(Drawing::Fence(id)) => Some(id),
            _ => None,
        }
    }

    pub fn survey_drawing(&self) -> Option<u32> {
        match self.hand.drawing {
            Some(Drawing::Survey(id)) => Some(id),
            _ => None,
        }
    }

    pub fn runway_drawing(&self) -> Option<LatLon> {
        match self.hand.drawing {
            Some(Drawing::Runway(at)) => Some(at),
            _ => None,
        }
    }

    /// From a map's own tools: it stays until put down.
    pub fn pick_up(&mut self, tool: Tool, map: u64) {
        self.let_go();
        self.hand = Hand {
            tool: Some(tool),
            map: Some(map),
            ..Hand::default()
        };
    }

    /// From a panel or a menu, to add or place one thing.
    pub fn pick_up_once(&mut self, tool: Tool) {
        self.let_go();
        self.hand = Hand {
            tool: Some(tool),
            once: true,
            ..Hand::default()
        };
    }

    /// Clicks add to this from now on, with the tool for it.
    pub fn draw(&mut self, what: Drawing) {
        let tool = match what {
            Drawing::Fence(id) => {
                let out = |r: &Item| r.poly == Some(id) && !is_inclusion(r.item.command);
                if self.fence.rows().iter().any(out) { Tool::PolyOut } else { Tool::PolyIn }
            }
            Drawing::Survey(id) => {
                let line = self.survey_of(id).is_some_and(|v| v.line.is_some());
                if line { Tool::SurveyLine } else { Tool::Survey }
            }
            Drawing::Shape(k) => match self.shape_of(k) {
                Some(s) if drawn::kind_of(s) == drawn::ShapeKind::Line => Tool::ShapeLine,
                _ => Tool::ShapePolygon,
            },
            Drawing::Runway(_) => Tool::Runway,
        };
        // Its own corners so far are kept.
        if self.hand.drawing == Some(what) {
            self.hand.drawing = None;
        }
        self.let_go();
        if self.hand.tool != Some(tool) {
            self.pick_up_once(tool);
        }
        self.hand.drawing = Some(what);
    }

    /// What was being drawn is let go: a shape with too few corners isn't one.
    fn let_go(&mut self) {
        let Some(Drawing::Shape(k)) = self.hand.drawing.take() else { return };
        let few = self.shape_of(k).is_some_and(|s| drawn::corners(s) < drawn::kind_of(s).least());
        if !few {
            return;
        }
        // With the overlay made for it.
        if self.overlay(k.overlay).is_some_and(|o| o.shapes.len() == 1 && o.file.is_empty()) {
            self.remove_element(Element::Overlay(k.overlay));
        } else {
            self.remove_shape(k);
        }
    }

    /// The shape drawn is deleted, or can't be told from others any more: nothing is drawn, and nothing is
    /// done to a shape.
    pub(super) fn forget_drawing(&mut self) {
        self.hand.drawing = None;
        if self.hand.once {
            self.forget_hand();
        }
    }

    /// A shape is deleted: those after it in its overlay move up.
    pub(super) fn shape_goes(&mut self, gone: ShapeKey) {
        let Some(Drawing::Shape(k)) = &mut self.hand.drawing else { return };
        if *k == gone {
            self.forget_drawing();
        } else if k.overlay == gone.overlay && k.shape > gone.shape {
            k.shape -= 1;
        }
    }

    pub fn put_down(&mut self) {
        self.let_go();
        self.forget_hand();
    }

    /// Put down without a look at what was drawn: another plan is there now.
    pub(super) fn forget_hand(&mut self) {
        self.hand = Hand {
            kept: self.hand.kept,
            ..Hand::default()
        };
    }

    /// The area is as large as it is; a runway with one end is dropped.
    pub fn finish_drawing(&mut self) {
        let drew = self.hand.drawing.is_some();
        self.let_go();
        if drew && self.hand.once {
            self.put_down();
        }
    }

    /// It is locked: clicks no longer add to it, nor place it.
    pub(super) fn let_go_of(&mut self, e: Element) {
        let drawn = match self.hand.drawing {
            Some(Drawing::Survey(id)) => e == Element::Survey(id),
            Some(Drawing::Shape(k)) => e == Element::Overlay(k.overlay),
            _ => false,
        };
        if drawn {
            self.finish_drawing();
        }
        let placed = match self.hand.tool {
            Some(Tool::Center(id)) => e == Element::Survey(id),
            Some(Tool::Place(id)) => e == Element::Station(id),
            _ => false,
        };
        if placed {
            self.put_down();
        }
    }

    /// One thing was added or placed.
    pub fn used_tool(&mut self) {
        if self.hand.once && self.hand.drawing.is_none() {
            self.put_down();
        }
    }

    /// Ends what is being drawn; with nothing being drawn, puts the tool down. Whether it did either.
    pub fn escape(&mut self) -> bool {
        if self.hand.drawing.is_some() {
            self.finish_drawing();
            return true;
        }
        let had = self.hand.tool.is_some();
        self.put_down();
        had
    }

    /// A button that starts the tool is pressed: that click doesn't put it down.
    pub fn keep_tool(&mut self) {
        self.hand.kept = true;
    }

    /// The mouse button went down: on this map, or (None) elsewhere.
    pub fn pressed_on(&mut self, map: Option<u64>) {
        let kept = std::mem::take(&mut self.hand.kept);
        if self.hand.tool.is_none() || kept {
            return;
        }
        match map {
            Some(m) if self.hand.map.is_none_or(|own| own == m) => self.hand.map = Some(m),
            _ => self.put_down(),
        }
    }

    /// Whether the tool is for this map: where it was picked up, or not yet used on any.
    pub fn tool_on(&self, map: u64) -> bool {
        self.hand.tool.is_some() && self.hand.map.is_none_or(|own| own == map)
    }

    /// What it draws or places is gone (undone, deleted).
    pub(super) fn settle_hand(&mut self) {
        let gone = match self.hand.drawing {
            Some(Drawing::Fence(id)) => self.fence.rows().iter().all(|r| r.poly != Some(id)),
            Some(Drawing::Survey(id)) => self.survey_of(id).is_none(),
            Some(Drawing::Shape(k)) => self.shape_of(k).is_none(),
            _ => false,
        };
        if gone {
            self.finish_drawing();
        }
        let gone = match self.hand.tool {
            Some(Tool::Center(id)) => self.survey_of(id).is_none(),
            Some(Tool::Place(id)) => self.station(id).is_none(),
            _ => false,
        };
        if gone {
            self.put_down();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_lasts_while_its_map_is_worked_on() {
        let mut p = Plan::default();
        assert_eq!(p.tool(), None, "none at start");
        p.pick_up(Tool::Waypoint, 1);
        p.pressed_on(Some(1));
        p.used_tool();
        assert!(p.tool_on(1) && !p.tool_on(2));
        p.pressed_on(Some(2));
        assert_eq!(p.tool(), None, "another map");
        p.pick_up(Tool::Waypoint, 1);
        p.pressed_on(None);
        assert_eq!(p.tool(), None, "a panel");

        // From a panel: for the first map clicked, and for one thing.
        p.pick_up_once(Tool::Gcs);
        p.keep_tool();
        p.pressed_on(None);
        assert!(p.tool_on(1) && p.tool_on(2));
        p.pressed_on(Some(2));
        assert!(!p.tool_on(1));
        p.used_tool();
        assert_eq!(p.tool(), None);
    }

    #[test]
    fn esc_ends_the_drawing_then_puts_the_tool_down() {
        let mut p = Plan::default();
        p.pick_up(Tool::PolyOut, 1);
        let poly = p.new_polygon();
        p.add_vertex(41.0, -87.0, poly, false, None, None);
        p.draw(Drawing::Fence(poly));
        assert!(p.escape());
        assert_eq!((p.drawing(), p.tool()), (None, Some(Tool::PolyOut)));
        assert!(p.escape() && !p.escape());
        // Its corner undone: nothing is being drawn.
        p.draw(Drawing::Fence(poly));
        p.undo();
        assert_eq!((p.drawing(), p.tool()), (None, None));
        // Clicked off: a runway with one end is dropped.
        p.pick_up(Tool::Runway, 1);
        p.runway_click((41.0, -87.0));
        p.pressed_on(None);
        assert!(p.runway_drawing().is_none() && p.runways().is_empty());
    }
}
