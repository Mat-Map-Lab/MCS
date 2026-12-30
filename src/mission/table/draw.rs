//! Drawing the table, and the mouse on it. The rows are one area of the screen, not widgets: what
//! is under the pointer comes from [`Geometry`], so a mission of thousands of rows costs what the
//! rows in view cost.

use eframe::egui::{Align2, Painter, Response};
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

use super::*;
use crate::map_edit::select_leg;
use crate::toast;

/// The leg boxes' and connectors' colors.
const PICKED: Color32 = Color32::from_rgb(0x8c, 0xc6, 0x3f);
const BUTTON: f32 = 22.0;
const SURVEY_BUTTONS: [(Msg, f32, Msg); 1] = [(
    msg!("button: turn a survey into plain rows" => "Decompose"),
    78.0,
    msg!("Turn this survey into plain waypoints and commands, edited one by one like any other row. The survey itself is removed (Undo brings it back)"),
)];
const ACTION_HINTS: [Msg; 3] = [msg!("Move up"), msg!("Move down"), msg!("button: delete this row" => "Delete")];

/// What is under the pointer.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Cell(usize, Col),
    Lock(usize, Col, LockAttr),
    /// Up, down, delete.
    Action(usize, usize),
    /// Edit, decompose.
    Survey(usize, usize),
}

impl Spot {
    fn line(self) -> usize {
        match self {
            Self::Cell(l, _) | Self::Lock(l, ..) | Self::Action(l, _) | Self::Survey(l, _) => l,
        }
    }

    /// The same in another line.
    fn in_line(self, line: usize) -> Self {
        match self {
            Self::Cell(_, c) => Self::Cell(line, c),
            Self::Lock(_, c, a) => Self::Lock(line, c, a),
            Self::Action(_, i) => Self::Action(line, i),
            Self::Survey(_, i) => Self::Survey(line, i),
        }
    }
}

/// A padlock, 9 points wide.
/// `implied`: its body an outline, for a value a runway sets.
fn padlock(p: &Painter, c: Pos2, closed: bool, implied: bool, color: Color32) {
    let line = Stroke::new(1.3, color);
    let body = Rect::from_center_size(c + vec2(0.0, 2.0), vec2(9.0, 6.5));
    if implied {
        p.rect_stroke(body, 1.0, Stroke::new(1.2, color), StrokeKind::Inside);
    } else {
        p.rect_filled(body, 1.0, color);
    }
    let top = c.y - 4.5;
    let right = if closed { c.y - 1.0 } else { c.y - 3.0 };
    p.line(
        vec![
            pos2(c.x - 2.6, c.y - 1.0),
            pos2(c.x - 2.6, top + 1.0),
            pos2(c.x - 1.2, top),
            pos2(c.x + 1.2, top),
            pos2(c.x + 2.6, top + 1.0),
            pos2(c.x + 2.6, right),
        ],
        line,
    );
}

fn arrow_down(p: &Painter, c: Pos2, color: Color32) {
    p.add(egui::Shape::convex_polygon(
        vec![c + vec2(-3.5, -1.8), c + vec2(3.5, -1.8), c + vec2(0.0, 2.6)],
        color,
        Stroke::NONE,
    ));
}

/// Text in a cell, cut off at its edge.
fn write(p: &Painter, r: Rect, align: Align2, text: impl ToString, font: FontId, color: Color32) {
    p.with_clip_rect(p.clip_rect().intersect(r))
        .text(align.pos_in_rect(&r.shrink2(vec2(6.0, 0.0))), align, text, font, color);
}

/// The buttons at the end of a survey's name.
fn survey_buttons(name: Rect) -> [Rect; 1] {
    let right = name.right() - 4.0;
    [Rect::from_min_max(
        pos2(right - SURVEY_BUTTONS[0].1, name.top() + 3.0),
        pos2(right, name.bottom() - 3.0),
    )]
}

fn action(cell: Rect, i: usize) -> Rect {
    Rect::from_min_size(cell.min + vec2(4.0 + i as f32 * (BUTTON + 1.0), 3.0), vec2(BUTTON, ROW - 6.0))
}

impl Geometry {
    /// A survey's name covers the parameters' and the position's columns.
    fn survey_name(&self, line: usize) -> Rect {
        let from = self.cell(line, Col::Command).unwrap_or(Rect::NOTHING);
        let to = self.cols.iter().find(|c| matches!(c.0, Col::Alt | Col::Actions)).map_or(self.width, |c| c.1);
        from.with_max_x(self.origin.x + to)
    }

    /// The waypoints' half.
    fn half(&self) -> std::ops::RangeInclusive<f32> {
        let to = self.cols.iter().find(|c| c.0 == Col::Gap).map_or(self.width, |c| c.1);
        self.origin.x..=self.origin.x + to
    }
}

impl Cx<'_> {
    fn spot(&self, plan: &Plan, g: &Geometry, p: Pos2) -> Option<Spot> {
        let (line, col) = g.at(p)?;
        let of = self.facts.lines.get(line)?;
        let cell = g.cell(line, col)?;
        let survey = match of {
            Line::Items(r) => plan.doc(self.kind).rows().get(r.start)?.survey.is_some(),
            Line::Home => false,
        };
        if col.is_leg() && !matches!(of, Line::Items(r) if self.leg(main_row(plan.doc(self.kind).rows(), r)).is_some()) {
            return None;
        }
        if col == Col::Actions && *of != Line::Home {
            return Some(
                (0..3)
                    .find(|i| action(cell, *i).contains(p))
                    .map_or(Spot::Cell(line, col), |i| Spot::Action(line, i)),
            );
        }
        if survey && g.survey_name(line).contains(p) {
            let i = survey_buttons(g.survey_name(line)).iter().position(|b| b.contains(p));
            return Some(i.map_or(Spot::Cell(line, Col::Command), |i| Spot::Survey(line, i)));
        }
        if p.x < cell.left() + LOCK
            && let Some(attr) = col.lock().filter(|_| self.lock(plan, of, col).is_some())
        {
            return Some(Spot::Lock(line, col, attr));
        }
        Some(Spot::Cell(line, col))
    }

    fn spot_hint(&self, plan: &Plan, s: Spot) -> String {
        match s {
            Spot::Cell(l, col) => self.facts.lines.get(l).map(|x| self.hint(plan, x, col)).unwrap_or_default(),
            Spot::Lock(l, col, attr) => {
                if let Some(why) = self.facts.lines.get(l).and_then(|x| self.implied(plan, x, col)) {
                    return why;
                }
                let on = self.facts.lines.get(l).and_then(|x| self.lock(plan, x, col)) == Some(true);
                match (attr, on) {
                    (LockAttr::Pos, true) => tr!("Locked: the position"),
                    (LockAttr::Pos, false) => tr!("Lock the position"),
                    (LockAttr::Alt, true) => tr!("Locked: the altitude"),
                    (LockAttr::Alt, false) => tr!("Lock the altitude"),
                    (LockAttr::Dist, true) => tr!("Locked: the distance from the previous waypoint"),
                    (LockAttr::Dist, false) => tr!("Lock the distance from the previous waypoint"),
                    (LockAttr::Bearing, true) => tr!("Locked: the bearing from the previous waypoint"),
                    (LockAttr::Bearing, false) => tr!("Lock the bearing from the previous waypoint"),
                    (LockAttr::Aoc, true) => tr!("Locked: the climb angle from the previous waypoint"),
                    (LockAttr::Aoc, false) => tr!("Lock the climb angle from the previous waypoint"),
                }
                .into()
            }
            Spot::Action(_, i) => ACTION_HINTS.get(i).map_or("", |h| h.tr()).into(),
            Spot::Survey(_, i) => SURVEY_BUTTONS.get(i).map_or("", |b| b.2.tr()).into(),
        }
    }
}

impl Table {
    pub(super) fn rows(&mut self, ui: &mut Ui, plan: &mut Plan, cx: &Cx<'_>, g: &Geometry) {
        let body = g.clip.with_min_y(g.clip.top() + HEAD);
        if !body.is_positive() {
            return;
        }
        let response = ui.interact(body, ui.scope_id().with("rows"), Sense::click_and_drag());
        let at = response.hover_pos().filter(|_| self.drag.is_none());
        let spot = at.and_then(|p| cx.spot(plan, g, p));
        let hovered = spot.filter(|s| !matches!(s, Spot::Cell(_, c) | Spot::Lock(_, c, _) if c.is_leg() || *c == Col::Gap));
        self.light(ui, plan, cx, spot, hovered);

        let painter = ui.painter_at(body);
        for line in g.seen() {
            self.row(ui, &painter, plan, cx, g, line, hovered.map(Spot::line) == Some(line), spot);
        }
        if let Some((_, x, w)) = g.cols.iter().find(|c| c.0 == Col::Gap) {
            // Solid, in the header's color: the legs read as a table of their own.
            let gap = Rect::from_x_y_ranges(g.origin.x + x..=g.origin.x + x + w, body.y_range());
            painter.rect_filled(gap, 0.0, theme::of(ui.ctx()).bg_bar);
        }
        if cx.is_mission() {
            connectors(&painter, plan, cx, g);
        }
        self.drop_line(&painter, ui, g);
        // From here on the plan may change: what is pointed at stays the same row, wherever that
        // is then.
        let key = spot.and_then(|s| cx.key_of(plan, cx.facts.lines.get(s.line())?));
        let still = |cx: &Cx<'_>, plan: &Plan| Some(spot?.in_line(cx.line_of(plan, key?)?));
        if self.edit.is_some() {
            let id = self.field_id(ui);
            self.field(ui, plan, cx, g, id);
        }
        let cx = &self.cx(ui, plan, cx.kind, cx.a);
        self.mouse(ui, plan, cx, g, &response, still(cx, plan));
        let cx = &self.cx(ui, plan, cx.kind, cx.a);
        let spot = still(cx, plan);

        if let Some(s) = spot.filter(|_| self.picking.is_none()) {
            let icon = match s {
                Spot::Cell(l, Col::Idx) if cx.facts.lines.get(l).is_some_and(|x| *x != Line::Home) => CursorIcon::Grab,
                Spot::Cell(_, Col::Command) | Spot::Cell(..) => CursorIcon::Default,
                _ => CursorIcon::PointingHand,
            };
            ui.ctx().set_cursor_icon(icon);
            let hint = cx.spot_hint(plan, s);
            if !hint.is_empty() && !response.is_pointer_button_down_on() {
                response.on_hover_ui_at_pointer(|ui| {
                    ui.set_max_width(420.0);
                    ui.label(hint);
                });
            }
        }
    }

    /// The legs of the row pointed at, or the leg itself: gray here and on the maps.
    fn light(&mut self, ui: &Ui, plan: &mut Plan, cx: &Cx<'_>, spot: Option<Spot>, hovered: Option<Spot>) {
        let mut lit = BTreeSet::new();
        if cx.is_mission() {
            match (spot, hovered) {
                (_, Some(s)) => match cx.facts.lines.get(s.line()) {
                    None => {}
                    Some(Line::Home) => legs_at(&cx.facts.legs, None, &mut lit),
                    Some(Line::Items(r)) => {
                        legs_at(&cx.facts.legs, Some(r.start), &mut lit);
                        legs_at(&cx.facts.legs, Some(r.end - 1), &mut lit);
                        // Those inside a survey are its own.
                        if plan.rows().get(r.start).is_some_and(|i| i.survey.is_some()) {
                            lit.retain(|l| *l <= r.start || *l >= r.end);
                        }
                    }
                },
                (Some(Spot::Cell(l, c) | Spot::Lock(l, c, _)), _) if c.is_leg() => {
                    if let Some(Line::Items(r)) = cx.facts.lines.get(l) {
                        lit.insert(main_row(plan.rows(), r));
                    }
                }
                _ => {}
            }
        }
        if !lit.is_empty() || self.lit {
            self.lit = !lit.is_empty();
            if plan.lit_legs.1 != lit {
                plan.lit_legs.1 = lit;
                ui.ctx().request_repaint();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&self, ui: &Ui, p: &Painter, plan: &Plan, cx: &Cx<'_>, g: &Geometry, line: usize, hovered: bool, spot: Option<Spot>) {
        let t = theme::of(ui.ctx());
        let Some(of) = cx.facts.lines.get(line) else { return };
        let items = match of {
            Line::Home => None,
            Line::Items(r) => {
                let rows = plan.doc(cx.kind).rows();
                rows.get(main_row(rows, r))
            }
        };
        let key = cx.key_of(plan, of);
        let selected = items.is_some_and(|r| plan.doc(cx.kind).selected().contains(&r.uid));
        let survey = items.and_then(|r| r.survey);
        let dragged = items.is_some_and(|r| self.drag.as_ref().is_some_and(|d| d.moved && d.uids.contains(&r.uid)));
        let row = Rect::from_x_y_ranges(g.half(), g.top(line)..=g.top(line) + ROW);
        if *of == Line::Home {
            p.rect_filled(row, 0.0, t.bg_panel.lerp_to_gamma(t.bg_bar, 0.5));
        }
        if selected {
            p.rect_filled(row, 0.0, PICKED.gamma_multiply(0.16));
        }
        if hovered {
            p.rect_filled(row, 0.0, t.hover().gamma_multiply(if selected { 0.4 } else { 1.0 }));
        }
        p.hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, t.row_line));
        let font = FontId::proportional(FONT);
        let base = if *of == Line::Home || dragged { t.text_muted } else { t.text };

        let name = survey.map(|_| g.survey_name(line));
        for (col, ..) in &g.cols {
            let Some(cell) = g.cell(line, *col) else { continue };
            if !cell.intersects(p.clip_rect()) || *col == Col::Gap {
                continue;
            }
            if name.is_some_and(|n| n.contains(cell.center())) {
                continue;
            }
            if !col.is_leg() {
                p.vline(cell.right() - 0.5, cell.y_range(), Stroke::new(1.0, t.row_line));
            }
            if *col == Col::Actions {
                if items.is_some() {
                    for (i, text) in ["↑", "↓", "✕"].into_iter().enumerate() {
                        let b = action(cell, i);
                        let on = spot == Some(Spot::Action(line, i));
                        p.rect(
                            b,
                            3.0,
                            if on { t.button_hover() } else { t.bg_raised },
                            Stroke::new(1.0, t.border),
                            StrokeKind::Inside,
                        );
                        p.text(b.center(), Align2::CENTER_CENTER, text, font.clone(), t.text);
                    }
                }
                continue;
            }
            let body = cx.body(plan, of, *col);
            if matches!(body, Body::Blank) {
                continue;
            }
            let leg = col.is_leg();
            let own = match of {
                Line::Items(r) => main_row(plan.doc(cx.kind).rows(), r),
                Line::Home => usize::MAX,
            };
            let inner = if leg { cell.shrink2(vec2(3.0, 2.0)) } else { cell };
            if leg {
                let (fill, edge) = match (plan.lit_legs.0.contains(&own), plan.lit_legs.1.contains(&own)) {
                    (true, _) => (PICKED.gamma_multiply(0.22), PICKED),
                    (_, true) => (t.hover(), t.text_muted),
                    _ => (Color32::TRANSPARENT, t.row_line),
                };
                p.rect(inner, 3.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
            }
            match cx.level(plan, of, *col) {
                Some(Level::Warn) => _ = p.rect(inner, 2.0, t.warn.gamma_multiply(0.16), Stroke::new(1.0, t.warn), StrokeKind::Inside),
                Some(Level::Danger) => _ = p.rect(inner, 2.0, t.danger.gamma_multiply(0.25), Stroke::new(1.0, t.danger), StrokeKind::Inside),
                None => {}
            }
            if key.is_some_and(|k| self.in_multi(k, *col)) && !matches!(body, Body::Na) {
                p.vline(cell.left() + 1.0, cell.y_range(), Stroke::new(2.0, t.accent));
                p.vline(cell.right() - 1.0, cell.y_range(), Stroke::new(2.0, t.accent));
            }
            let pointed = spot == Some(Spot::Cell(line, *col));
            let refused = self.bad.is_some_and(|b| Some(b.0) == key && b.1 == *col && ui.input(|i| i.time) < b.2);
            if refused {
                let fill = t.bg_input.lerp_to_gamma(t.danger, 0.18);
                p.rect(cell.shrink(2.0), 3.0, fill, Stroke::new(1.0, t.danger), StrokeKind::Inside);
            } else if pointed && matches!(body, Body::Number(_) | Body::Position(_) | Body::Pick(..)) {
                p.rect_stroke(cell.shrink(2.0), 3.0, Stroke::new(1.0, t.border), StrokeKind::Inside);
            }
            match body {
                Body::Blank => {}
                Body::Check(on) => {
                    let b = Rect::from_center_size(cell.center(), vec2(13.0, 13.0));
                    let edge = if pointed { t.text } else { t.text_muted };
                    p.rect(b, 3.0, t.bg_input, Stroke::new(1.0, edge), StrokeKind::Inside);
                    if on {
                        let tick = [vec2(-3.5, 0.0), vec2(-1.0, 2.8), vec2(3.6, -3.0)].map(|v| b.center() + v);
                        p.line(tick.to_vec(), Stroke::new(1.8, t.accent));
                    }
                }
                Body::Na => {
                    let align = if matches!(col, Col::Frame | Col::Runway) {
                        Align2::LEFT_CENTER
                    } else {
                        Align2::RIGHT_CENTER
                    };
                    write(p, cell, align, "–", font.clone(), t.text_muted.gamma_multiply(0.6));
                }
                Body::Text(text) => {
                    let align = match col {
                        Col::Command | Col::Frame => Align2::LEFT_CENTER,
                        Col::Leg => Align2::CENTER_CENTER,
                        _ => Align2::RIGHT_CENTER,
                    };
                    let faint = leg || cx.is_mission() && *col == Col::Polygon;
                    write(p, cell, align, text, font.clone(), if faint { t.text_muted } else { base });
                    let more = *col == Col::Idx && survey.is_none() && items.is_some_and(|r| !cx.hidden(r).is_empty());
                    if more {
                        // Values no column shows.
                        p.circle_filled(pos2(cell.left() + 6.0, cell.center().y), 2.5, t.warn);
                    }
                }
                Body::Number(n) => {
                    let color = if n.faint || leg { t.text_muted } else { base };
                    write(p, cell, Align2::RIGHT_CENTER, n.shown, font.clone(), color);
                }
                Body::Position(text) => write(p, cell, Align2::RIGHT_CENTER, text, font.clone(), base),
                Body::Pick(text, marked) => {
                    let r = cell.with_max_x(cell.right() - 14.0);
                    write(p, r, Align2::LEFT_CENTER, text, font.clone(), if marked { t.warn } else { base });
                    arrow_down(p, pos2(cell.right() - 9.0, cell.center().y), t.text_muted);
                }
            }
            let implied = cx.implied(plan, of, *col).is_some();
            if let Some(on) = cx
                .lock(plan, of, *col)
                .map(|on| on || implied)
                .filter(|on| *on || hovered || spot.is_some_and(|s| leg && s.line() == line))
            {
                let color = if on { t.warn } else { t.text_muted.gamma_multiply(0.7) };
                let near = if leg { 4.0 } else { 1.0 };
                padlock(p, pos2(cell.left() + near + 8.0, cell.center().y), on, implied, color);
            }
        }
        if let (Some(id), Some(r), Line::Items(all)) = (survey, name, of) {
            self.survey(p, &t, plan, id, all.clone(), r, spot.filter(|s| s.line() == line));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn survey(&self, p: &Painter, t: &theme::Theme, plan: &Plan, id: u32, all: Range<usize>, r: Rect, spot: Option<Spot>) {
        const CAMERA: u16 = 206;
        let v = plan.survey_of(id);
        let Some(rows) = plan.rows().get(all) else { return };
        let points = rows.iter().filter(|r| has_position(&r.item)).count();
        let cameras = rows.iter().filter(|r| r.item.command == CAMERA).count();
        let buttons = survey_buttons(r);
        let mut x = r.left() + 6.0;
        let room = p.with_clip_rect(p.clip_rect().intersect(r.with_max_x(buttons[0].left() - 4.0)));
        let tag = room.layout_no_wrap(
            tr!("tag on a survey's row in the mission table" => "SURVEY").into(),
            theme::bold(9.0),
            Color32::BLACK,
        );
        let back = Rect::from_min_size(pos2(x, r.center().y - 7.0), vec2(tag.size().x + 8.0, 14.0));
        room.rect_filled(back, 3.0, t.survey);
        room.galley(back.center() - tag.size() / 2.0, tag, Color32::BLACK);
        x = back.right() + 6.0;
        let name = v.map_or(tr!("Survey"), |v| v.name.as_str());
        x = room
            .text(pos2(x, r.center().y), Align2::LEFT_CENTER, name, theme::semibold(FONT), t.text)
            .right()
            + 6.0;
        let mut text = tr!("{n} waypoint" | "{n} waypoints" % points);
        if let Some(v) = v {
            text = format!("{}, {text}", pattern_name(v.settings.pattern));
        }
        if cameras > 0 {
            text = format!("{text} + {}", tr!("{n} camera command" | "{n} camera commands" % cameras));
        }
        room.text(pos2(x, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(FONT), t.text_muted);
        for (i, (b, (name, ..))) in buttons.into_iter().zip(SURVEY_BUTTONS).enumerate().filter(|_| v.is_some()) {
            let on = matches!(spot, Some(Spot::Survey(_, at)) if at == i);
            p.rect(
                b,
                3.0,
                if on { t.button_hover() } else { t.bg_raised },
                Stroke::new(1.0, t.border),
                StrokeKind::Inside,
            );
            p.text(b.center(), Align2::CENTER_CENTER, name.tr(), FontId::proportional(FONT), t.text);
        }
    }

    // ------------------------------------------------------------ the mouse

    fn mouse(&mut self, ui: &mut Ui, plan: &mut Plan, cx: &Cx<'_>, g: &Geometry, response: &Response, spot: Option<Spot>) {
        self.dragging(ui, plan, cx, g, response);
        if response.secondary_clicked() {
            self.menu = None;
            if let Some(spot) = spot
                && let Some(of) = cx.facts.lines.get(spot.line())
                && let Some(key) = cx.key_of(plan, of)
            {
                if let Key::Row(uid) = key {
                    if !plan.doc(cx.kind).selected().contains(&uid) {
                        self.multi = None;
                        plan.click(cx.kind, uid, false, false);
                    }
                    self.menu = Some(Menu::Row);
                }
                if let Spot::Cell(_, col) | Spot::Lock(_, col, _) = spot
                    && col.is_position()
                    && !matches!(cx.body(plan, of, col), Body::Na | Body::Blank)
                {
                    self.menu = Some(Menu::Position(key, position_of(plan, cx.kind, key)));
                }
            }
        }
        match self.menu {
            Some(Menu::Position(key, at)) => {
                response.context_menu(|ui| {
                    if key != Key::Home {
                        selection::items(ui, plan, cx.kind, false);
                        ui.separator();
                    }
                    self.position_menu(ui, plan, cx, key, at);
                });
            }
            Some(Menu::Row) => {
                response.context_menu(|ui| {
                    ui.set_min_width(180.0);
                    selection::items(ui, plan, cx.kind, false);
                });
            }
            _ => {}
        }
        let Some(spot) = spot.filter(|_| response.clicked()) else { return };
        let m = ui.input(|i| i.modifiers);
        let (add, range) = (m.ctrl || m.command, m.shift);
        let Some(key) = cx.facts.lines.get(spot.line()).and_then(|of| cx.key_of(plan, of)) else {
            return;
        };
        // What was typed counts, for the rows it was typed for. It may move the row clicked.
        self.finish(ui, plan, cx, false);
        ui.ctx().request_repaint();
        let cx = &self.cx(ui, plan, cx.kind, cx.a);
        let Some(line) = cx.line_of(plan, key) else { return };
        let Some(of) = cx.facts.lines.get(line).cloned() else { return };
        let spot = spot.in_line(line);
        let (Key::Row(uid), Line::Items(items)) = (key, &of) else {
            if let Spot::Cell(_, col) = spot {
                self.start(ui, plan, cx, key, col, None);
            }
            return;
        };
        match spot {
            Spot::Lock(_, col, attr) => {
                if let Some(why) = cx.implied(plan, &of, col) {
                    return toast::warn(ui.ctx(), why);
                }
                let on = cx.lock(plan, &of, col) == Some(true);
                let sel = plan.selected();
                let uids = if sel.contains(&uid) { sel.clone() } else { BTreeSet::from([uid]) };
                plan.set_lock(&uids, attr, !on);
            }
            Spot::Action(_, i) => match i {
                0 | 1 => plan.move_row(cx.kind, uid, i == 1),
                _ => plan.delete(cx.kind, &BTreeSet::from([uid])),
            },
            Spot::Survey(..) => {
                let Some(id) = plan.doc(cx.kind).rows().get(items.start).and_then(|r| r.survey) else {
                    return;
                };
                plan.decompose_survey(id);
            }
            Spot::Cell(_, col) if col.is_leg() => {
                select_leg(plan, main_row(plan.rows(), items), add || range);
                self.multi = None;
                if !(add || range) {
                    self.start(ui, plan, cx, key, col, None);
                }
            }
            Spot::Cell(_, col) => {
                let body = cx.body(plan, &of, col);
                let editable = matches!(body, Body::Number(_) | Body::Position(_) | Body::Pick(..));
                if add || range {
                    plan.click(cx.kind, uid, add, range);
                    let sel = if cx.is_mission() {
                        chosen(plan)
                    } else {
                        plan.doc(cx.kind).selected().clone()
                    };
                    self.multi = (editable && col.is_shared() && sel.len() > 1).then_some((col, sel));
                    return;
                }
                // A click into one of the cells edited together keeps them.
                // The runway is chosen for all selected ones.
                let all = col == Col::Runway && editable && plan.selected().contains(&uid);
                if !(editable && self.in_multi(key, col) || all) {
                    self.multi = None;
                    plan.click(cx.kind, uid, false, false);
                }
                // A survey's row: its settings are in the Elements panel.
                if let Some(id) = plan.doc(cx.kind).rows().get(items.start).and_then(|r| r.survey) {
                    plan.select_element(Some(Element::Survey(id)));
                }
                match body {
                    Body::Check(on) => plan.set_tangent_entry(&BTreeSet::from([uid]), !on),
                    Body::Number(_) | Body::Position(_) => self.start(ui, plan, cx, key, col, None),
                    Body::Pick(..) => {
                        self.picking = g.cell(spot.line(), col).map(|rect| Picking::new(ui, Target::Cell(key, col), rect));
                    }
                    _ => {}
                }
            }
        }
    }

    /// Rows are moved by their number.
    fn dragging(&mut self, ui: &mut Ui, plan: &mut Plan, cx: &Cx<'_>, g: &Geometry, response: &Response) {
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
            && let Some(Spot::Cell(l, Col::Idx)) = cx.spot(plan, g, from)
            && let Some(Key::Row(uid)) = cx.facts.lines.get(l).and_then(|of| cx.key_of(plan, of))
        {
            self.finish(ui, plan, cx, false);
            // A selected row takes the whole selection along; another one goes alone.
            if !plan.doc(cx.kind).selected().contains(&uid) {
                plan.click(cx.kind, uid, false, false);
            }
            let uids = plan.doc(cx.kind).selected().clone();
            self.drag = Some(RowDrag { from, uid, uids, moved: true });
        }
        if self.drag.is_none() {
            return;
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let Some(p) = response.interact_pointer_pos().filter(|_| response.dragged()) else {
            let d = self.drag.take();
            let up = ui.input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos()));
            if let Some((d, p)) = d.zip(up).filter(|_| response.drag_stopped()) {
                let to = match cx.facts.lines.get(self.drop_at(g, p, cx.is_mission())) {
                    Some(Line::Items(r)) => r.start,
                    _ => plan.doc(cx.kind).rows().len(),
                };
                if plan.doc(cx.kind).row_of(d.uid).is_some() && d.from.distance(p) >= 4.0 {
                    plan.move_rows(cx.kind, &d.uids, to);
                }
            }
            return;
        };
        // Near an edge the table scrolls along.
        let by = if p.y < g.clip.top() + HEAD + 14.0 {
            8.0
        } else if p.y > g.clip.bottom() - 20.0 {
            -8.0
        } else {
            0.0
        };
        if by != 0.0 {
            ui.scroll_with_delta(vec2(0.0, by));
            ui.ctx().request_repaint();
        }
    }

    /// The line rows dropped here go before.
    fn drop_at(&self, g: &Geometry, p: Pos2, mission: bool) -> usize {
        let line = ((p.y - g.top(0)) / ROW).round().max(0.0) as usize;
        line.clamp(usize::from(mission), g.lines)
    }

    fn drop_line(&self, painter: &Painter, ui: &Ui, g: &Geometry) {
        if self.drag.is_none() {
            return;
        }
        let Some(p) = ui.input(|i| i.pointer.interact_pos()) else { return };
        let mission = g.cols.iter().any(|c| c.0 == Col::Gap);
        let y = g.top(self.drop_at(g, p, mission));
        painter.hline(g.half(), y, Stroke::new(2.0, theme::of(ui.ctx()).accent));
    }

    fn position_menu(&mut self, ui: &mut Ui, plan: &mut Plan, cx: &Cx<'_>, key: Key, (lat, lon): geo::LatLon) {
        ui.set_min_width(230.0);
        ui.weak(if key == Key::Home {
            tr!("ground station at the home position" => "Home")
        } else {
            tr!("a waypoint's position" => "Position")
        });
        for f in Format::ALL {
            let text = coords::format(lat, lon, 7, f);
            if ui
                .button(tr!("copy a position" => "Copy {format}: {text}", format = f.short(), text))
                .on_hover_text(f.name())
                .clicked()
            {
                ui.ctx().copy_text(text);
                ui.close();
            }
        }
        ui.separator();
        for f in Format::ALL {
            if ui.button(tr!("Enter as {format}…", format = f.short())).on_hover_text(f.name()).clicked() {
                let col = if cx.facts.cols.contains(&Col::Pos) { Col::Pos } else { Col::Lat };
                self.start(ui, plan, cx, key, col, Some(f));
                ui.close();
            }
        }
    }

    // ------------------------------------------------------------ the header

    pub(super) fn head(&mut self, ui: &mut Ui, plan: &mut Plan, cx: &Cx<'_>, g: &Geometry) {
        let t = theme::of(ui.ctx());
        let all = g.head();
        let r = all.intersect(g.clip);
        if !r.is_positive() {
            return;
        }
        let p = ui.painter_at(g.clip);
        p.rect_filled(r.with_max_x(g.clip.right()), 0.0, t.bg_bar);
        p.hline(r.left()..=g.clip.right(), r.bottom() - 0.5, Stroke::new(1.0, t.border));
        let response = ui.interact(r, ui.scope_id().with("head"), Sense::click());
        let col_rect = |(_, x, w): &(Col, f32, f32)| Rect::from_min_size(pos2(all.left() + x, all.top()), vec2(*w, HEAD));
        let at = response.hover_pos();
        let mut over = None;
        for c in &g.cols {
            let (col, cell) = (c.0, col_rect(c));
            if !cell.intersects(r) {
                continue;
            }
            if col != Col::Gap {
                p.vline(cell.right() - 0.5, cell.y_range(), Stroke::new(1.0, t.chip));
            }
            let lock = cx.facts.locks.iter().find(|l| Some(l.0) == col.lock() && l.2 > 0);
            let left = matches!(col, Col::Command | Col::Frame | Col::Runway);
            let mut text = cell;
            if lock.is_some() {
                text.min.x += LOCK - 4.0;
            }
            let align = if left { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
            let framed = col == Col::Frame && cx.facts.frame.0;
            let (first, second) = head_lines(&cx.label(col));
            let (upper, lower) = text.shrink2(vec2(0.0, 3.0)).split_top_bottom_at_fraction(0.5);
            if second.is_empty() {
                // On the line next to the values; Frame has its menu there.
                write(&p, if framed { upper } else { lower }, align, first, theme::semibold(FONT), t.text_muted);
            } else {
                write(&p, upper, align, first, theme::semibold(FONT), t.text_muted);
                write(&p, lower, align, second, theme::semibold(FONT), t.text_muted);
            }
            let pointed = at.filter(|a| cell.contains(*a));
            if let Some((_, n, of)) = lock {
                let place = Rect::from_min_size(cell.min, vec2(LOCK, HEAD));
                let on_it = pointed.is_some_and(|a| place.contains(a));
                let color = match n {
                    0 if !on_it => t.text_muted.gamma_multiply(0.5),
                    0 => t.text,
                    n if n == of => t.warn,
                    _ => t.warn.gamma_multiply(0.55),
                };
                // Lat and Lon lock together: one padlock.
                if col != Col::Lon {
                    padlock(&p, place.center() + vec2(1.0, 0.0), *n > 0, false, color);
                }
                if on_it && col != Col::Lon {
                    over = Some((col, 1));
                }
            }
            if framed {
                let name = cx.facts.frame.1.map_or(tr!("altitude frames that differ" => "Mixed").into(), frame_name);
                let b = Rect::from_min_max(pos2(cell.left() + 3.0, cell.center().y), cell.max - vec2(3.0, 2.0));
                let on_it = pointed.is_some_and(|a| b.contains(a));
                p.rect(
                    b,
                    3.0,
                    if on_it { t.button_hover() } else { t.bg_raised },
                    Stroke::new(1.0, t.border),
                    StrokeKind::Inside,
                );
                write(&p, b, Align2::LEFT_CENTER, name, FontId::proportional(FONT), t.text);
                arrow_down(&p, pos2(b.right() - 8.0, b.center().y), t.text_muted);
                if on_it {
                    over = Some((col, 2));
                    if response.clicked() {
                        self.picking = Some(Picking::new(ui, Target::AllFrames, b));
                    }
                }
            }
            if over.is_none() && pointed.is_some() {
                over = Some((col, 0));
            }
        }
        if let Some((col, 1)) = over.filter(|_| response.clicked()) {
            self.lock_column(plan, cx, col);
        }
        if response.secondary_clicked() {
            self.menu = over.filter(|o| o.0 != Col::Gap).map(|o| Menu::Column(o.0));
        }
        if let Some(Menu::Column(col)) = self.menu {
            response.context_menu(|ui| self.column_menu(ui, plan, cx, col));
        }
        if let Some((col, part)) = over {
            let hint = match part {
                1 => self.lock_hint(cx, col),
                2 if cx.is_mission() => tr!("Change the altitude frame of every mission item").into(),
                2 => tr!("Change the altitude frame of every rally point").into(),
                _ => cx.head_hint(col),
            };
            response.on_hover_ui_at_pointer(|ui| {
                ui.set_max_width(420.0);
                ui.label(hint);
            });
        }
        self.resizers(ui, g, r);
    }

    /// The columns' right edges are dragged to a width; a double click fits what is in them.
    fn resizers(&mut self, ui: &Ui, g: &Geometry, head: Rect) {
        for (col, x, w) in &g.cols {
            let Some(key) = col.key() else { continue };
            let edge = g.origin.x + x + w;
            let r = Rect::from_x_y_ranges(edge - 5.0..=edge + 3.0, head.y_range()).intersect(head);
            if !r.is_positive() {
                continue;
            }
            let response = ui.interact(r, ui.scope_id().with(("resize", key)), Sense::click_and_drag());
            if response.hovered() || response.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeColumn);
                ui.painter_at(head)
                    .vline(edge - 1.0, head.y_range(), Stroke::new(2.0, theme::of(ui.ctx()).accent));
            }
            if response.double_clicked() {
                self.set_width(key, None);
            } else if let Some(p) = response.interact_pointer_pos().filter(|_| response.dragged()) {
                let (_, from, was) = *self.resize.get_or_insert((key, p.x, *w));
                self.set_width(key, Some((was + p.x - from).clamp(28.0, 600.0)));
            }
            if response.drag_stopped() {
                self.resize = None;
            }
        }
    }

    fn set_width(&self, key: &str, w: Option<f32>) {
        let widths = WIDTHS.at(&self.copy);
        let mut all = widths.get();
        match w {
            Some(w) => _ = all.insert(key.into(), w),
            None => _ = all.remove(key),
        }
        widths.set(&all);
    }

    /// Locks the rest of the rows, or unlocks all when all are locked.
    fn lock_column(&mut self, plan: &mut Plan, cx: &Cx<'_>, col: Col) {
        let Some(l) = cx.facts.locks.iter().find(|l| Some(l.0) == col.lock()) else {
            return;
        };
        let can = |i: &usize| plan.can_lock(*i, l.0, &cx.facts.legs) && super::set_by(plan, *i, l.0, &cx.facts.legs).is_none();
        let uids: BTreeSet<Uid> = (0..plan.rows().len()).filter(can).map(|i| plan.uid(i)).collect();
        plan.set_lock(&uids, l.0, l.1 < l.2);
    }

    fn lock_hint(&self, cx: &Cx<'_>, col: Col) -> String {
        let Some((l, n, of)) = cx.facts.locks.iter().find(|l| Some(l.0) == col.lock()) else {
            return String::new();
        };
        match *n {
            0 => match l {
                LockAttr::Pos => tr!("Lock the position on every row"),
                LockAttr::Alt => tr!("Lock the altitude on every row"),
                LockAttr::Dist => tr!("Lock the distance from the previous waypoint on every row"),
                LockAttr::Bearing => tr!("Lock the bearing from the previous waypoint on every row"),
                LockAttr::Aoc => tr!("Lock the climb angle from the previous waypoint on every row"),
            }
            .into(),
            n if n == *of => match l {
                LockAttr::Pos => tr!("Unlock the position on every row"),
                LockAttr::Alt => tr!("Unlock the altitude on every row"),
                LockAttr::Dist => tr!("Unlock the distance from the previous waypoint on every row"),
                LockAttr::Bearing => tr!("Unlock the bearing from the previous waypoint on every row"),
                LockAttr::Aoc => tr!("Unlock the climb angle from the previous waypoint on every row"),
            }
            .into(),
            n => match l {
                LockAttr::Pos => tr!("{n} of {of} rows are locked. Click: lock the position on the rest", n, of),
                LockAttr::Alt => tr!("{n} of {of} rows are locked. Click: lock the altitude on the rest", n, of),
                LockAttr::Dist => tr!(
                    "{n} of {of} rows are locked. Click: lock the distance from the previous waypoint on the rest",
                    n,
                    of
                ),
                LockAttr::Bearing => tr!(
                    "{n} of {of} rows are locked. Click: lock the bearing from the previous waypoint on the rest",
                    n,
                    of
                ),
                LockAttr::Aoc => tr!(
                    "{n} of {of} rows are locked. Click: lock the climb angle from the previous waypoint on the rest",
                    n,
                    of
                ),
            },
        }
    }

    fn column_menu(&mut self, ui: &mut Ui, plan: &mut Plan, cx: &Cx<'_>, col: Col) {
        ui.set_min_width(210.0);
        ui.weak(cx.label(col));
        if let Some((_, n, of)) = cx.facts.locks.iter().find(|l| Some(l.0) == col.lock() && l.2 > 0) {
            let text = if n == of {
                tr!("lock a column's cells" => "Unlock all")
            } else {
                tr!("lock a column's cells" => "Lock all")
            };
            if ui.button(text).on_hover_text(self.lock_hint(cx, col)).clicked() {
                self.lock_column(plan, cx, col);
                ui.close();
            }
            ui.separator();
        }
        let widths = WIDTHS.at(&self.copy);
        let own = col.key().filter(|k| widths.get().contains_key(*k));
        if ui.add_enabled(own.is_some(), egui::Button::new(tr!("Fit this column"))).clicked() {
            self.set_width(own.unwrap_or_default(), None);
            ui.close();
        }
        if ui.add_enabled(!widths.get().is_empty(), egui::Button::new(tr!("Fit all columns"))).clicked() {
            widths.set(&BTreeMap::new());
            ui.close();
        }
    }

    // ------------------------------------------------------------ the drop-downs

    /// What a drop-down offers: a value, its name and what it does.
    fn options(&self, plan: &Plan, cx: &Cx<'_>, target: Target) -> (Option<f64>, Vec<(f64, String, String)>) {
        let frames = || {
            FRAMES
                .iter()
                .map(|f| (f64::from(f.0), format!("{} – {}", f.1.tr(), f.2.tr()), String::new()))
                .collect()
        };
        let Target::Cell(Key::Row(uid), col) = target else {
            return (cx.facts.frame.1.map(f64::from), frames());
        };
        let doc = plan.doc(cx.kind);
        let Some(it) = doc.row_of(uid).and_then(|i| doc.rows().get(i)) else {
            return (None, Vec::new());
        };
        match col {
            Col::Frame => {
                let now = it.survey.and_then(|id| plan.survey_of(id)).map_or(it.item.frame, |v| v.settings.frame);
                (Some(f64::from(now)), frames())
            }
            Col::Runway => {
                let all = plan.runways().iter().map(|r| (f64::from(r.id), r.name.clone(), String::new()));
                let none = (-1.0, "–".into(), String::new());
                (Some(it.runway.map_or(-1.0, f64::from)), std::iter::once(none).chain(all).collect())
            }
            Col::Command => {
                let fits = |c: &&catalog::CommandDef| c.kind == cx.kind && c.vehicles & cx.family != 0;
                let all = COMMANDS.iter().filter(fits);
                (
                    Some(f64::from(it.item.command)),
                    all.map(|c| (f64::from(c.id), c.name.into(), c.description.into())).collect(),
                )
            }
            Col::Field(f) => {
                let choices: &[Choice] = plan::mapping(it.item.command, f, cx.family).map_or(&[], |m| m.choices);
                let all = choices.iter().map(|c| (c.value, c.label.into(), String::new()));
                (plan::get_field(&it.item, f, cx.family), all.collect())
            }
            _ => (None, Vec::new()),
        }
    }

    pub(super) fn pick_ui(&mut self, ui: &mut Ui, plan: &mut Plan, cx: &Cx<'_>) {
        let Some(pick) = &mut self.picking else { return };
        // The click that opened it isn't one beside it.
        if pick.since == ui.ctx().cumulative_pass_nr() {
            return ui.ctx().request_repaint();
        }
        let (target, rect) = (pick.target, pick.rect);
        let (now, all) = self.options(plan, cx, target);
        let Some(pick) = &mut self.picking else { return };
        let (mut chosen, mut open) = (None, true);
        let find = all.len() > 12;
        egui::Popup::new(ui.scope_id().with("pick"), ui.ctx().clone(), rect, ui.layer_id())
            .kind(egui::PopupKind::Menu)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .open_bool(&mut open)
            .show(|ui| {
                ui.set_min_width(rect.width().max(130.0));
                let mut list: Vec<&(f64, String, String)> = all.iter().collect();
                if find {
                    let field = ui.add(egui::TextEdit::singleline(&mut pick.typed).hint_text(tr!("Find")).desired_width(230.0));
                    if pick.at.is_none() {
                        field.request_focus();
                        pick.at = Some(0);
                    }
                    let words = pick.typed.to_lowercase();
                    list.retain(|o| {
                        words
                            .split_whitespace()
                            .all(|w| o.1.to_lowercase().replace('_', " ").contains(w) || o.1.to_lowercase().contains(w))
                    });
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !pick.typed.is_empty() {
                        chosen = list.first().map(|o| o.0);
                    }
                }
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    ui.set_min_width(ui.available_width().min(260.0));
                    for (v, name, hint) in list {
                        let on = now == Some(*v);
                        let mut r = ui.selectable_label(on, name);
                        if !hint.is_empty() {
                            r = r.on_hover_text(hint);
                        }
                        if on && !std::mem::replace(&mut pick.scrolled, true) {
                            r.scroll_to_me(Some(egui::Align::Center));
                        }
                        if r.clicked() {
                            chosen = Some(*v);
                        }
                    }
                });
            });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
        if let Some(v) = chosen {
            self.step += 1;
            match target {
                Target::AllFrames => plan.set_all_frames(cx.kind, v as u8),
                Target::Cell(key, col) => {
                    self.commit(plan, cx, key, col, v, None);
                }
            }
            plan.end_live();
            ui.ctx().request_repaint();
        }
        if chosen.is_some() || !open {
            self.picking = None;
        }
    }
}

/// From a lit leg's two waypoints to its box: green for the selected ones, over the gray ones
/// pointed at. Rows between the two (DO_ commands) carry the upper line down.
fn connectors(p: &Painter, plan: &Plan, cx: &Cx<'_>, g: &Geometry) {
    let Some((_, x, w)) = g.cols.iter().find(|c| c.0 == Col::Gap) else { return };
    let (left, right) = (g.origin.x + x, g.origin.x + x + w + 3.0);
    let middle = (left + right) / 2.0;
    let t = theme::of(p.ctx());
    let one = |set: &BTreeSet<Uid>| set.first().copied().filter(|_| set.len() == 1);
    let anchor = one(&chosen(plan)).filter(|_| plan.only_leg.is_none()).and_then(|u| plan.row_of(u));
    for (lit, color, anchor) in [(&plan.lit_legs.1, t.text_muted, None), (&plan.lit_legs.0, PICKED, anchor)] {
        for to in lit {
            let (Some(leg), Some(&line)) = (cx.leg(*to), cx.facts.line_of.get(*to)) else {
                continue;
            };
            let from = leg.from.map_or(Some(0), |r| cx.facts.line_of.get(r).copied());
            let Some(from) = from.filter(|f| *f < line) else { continue };
            let stroke = Stroke::new(1.5, color);
            let (box_y, a, b) = (g.top(line), g.top(from) + ROW / 2.0, g.top(line) + ROW / 2.0);
            // Lit from one waypoint: only that one's line, unless it is the lower end of a leg
            // round other rows, whose line alone is a stub.
            let far = line - from > 1;
            let (upper, lower) = match anchor {
                Some(r) if r == *to && !far => (false, true),
                Some(r) if r != *to => (true, false),
                _ => (true, true),
            };
            if lower {
                p.line_segment([pos2(left, b), pos2(right, box_y)], stroke);
            }
            if upper && !far {
                p.line_segment([pos2(left, a), pos2(right, box_y)], stroke);
            } else if upper {
                p.line(
                    vec![pos2(left, a), pos2(middle, a + ROW / 2.0), pos2(middle, box_y - ROW / 2.0), pos2(right, box_y)],
                    stroke,
                );
            }
        }
    }
}
