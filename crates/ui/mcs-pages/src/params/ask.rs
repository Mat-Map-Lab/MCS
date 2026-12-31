//! Questions and notices of the vehicle pages, asked from any thread. Drawn over
//! everything, once per frame.

use mcs_ui::tr;
use std::collections::VecDeque;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use egui::{self, RichText};

use super::{Params, Target};
use mcs_ui::theme;

type Answer = Box<dyn FnOnce(&Params, bool) + Send>;

struct Dialog {
    title: String,
    text: String,
    /// None: it only tells.
    answer: Option<Answer>,
    /// The value waiting for the answer, shown as if written.
    waits: Option<(Target, String)>,
    shown: Option<Instant>,
}

#[derive(Default)]
pub struct Dialogs {
    open: VecDeque<Dialog>,
}

impl Params {
    fn dialog(&self, title: &str, text: String, answer: Option<Answer>, waits: Option<(Target, String)>) {
        let d = Dialog {
            title: title.into(),
            text,
            answer,
            waits,
            shown: None,
        };
        self.0.dialogs.lock().unwrap_or_else(PoisonError::into_inner).open.push_back(d);
        self.0.shown.request_repaint();
    }

    /// Ask yes or no; `yes` runs on the UI thread, so it must not wait (`Params::away` does).
    pub fn ask(&self, title: &str, text: impl Into<String>, yes: impl FnOnce(&Params) + Send + 'static) {
        let answer = |p: &Self, y| {
            if y {
                yes(p);
            }
        };
        self.dialog(title, text.into(), Some(Box::new(answer)), None);
    }

    /// `ask` before one parameter is written, told of a no too.
    pub(super) fn ask_write(&self, title: &str, text: String, of: (Target, String), answer: impl FnOnce(&Params, bool) + Send + 'static) {
        self.dialog(title, text, Some(Box::new(answer)), Some(of));
    }

    /// Tell something that needs reading.
    pub fn tell(&self, title: &str, text: impl Into<String>) {
        self.dialog(title, text.into(), None, None);
    }

    /// Say what went wrong, in a toast.
    pub fn problem(&self, text: impl Into<String>) {
        mcs_ui::toast::bad(&self.0.shown.ctx(), text);
    }

    /// The window with them is gone: none is answered, and nothing is sent. A value that waited for an
    /// answer, and a newer change that waited for it, are not shown as written any longer.
    pub fn drop_dialogs(&self) {
        // Dropped after the lock: an answer may own anything.
        let open = std::mem::take(&mut self.0.dialogs.lock().unwrap_or_else(PoisonError::into_inner).open);
        let mut s = self.state();
        let now = Arc::make_mut(&mut s.view.now);
        for of in open.iter().filter_map(|d| d.waits.as_ref()) {
            now.remove(of);
        }
        drop(s);
    }

    /// The dialogs. Once per frame, after the panels.
    pub fn dialogs(&self, ctx: &egui::Context) {
        let t = theme::of(ctx);
        let answered = {
            let mut d = self.0.dialogs.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(q) = d.open.front_mut() else { return };
            let new = q.shown.is_none();
            let shown = *q.shown.get_or_insert_with(Instant::now);
            // Not by the second click of the double-click that asked.
            let ready = shown.elapsed() > Duration::from_millis(400);
            if !ready {
                ctx.request_repaint_after(Duration::from_millis(410));
            }
            let r = egui::Modal::new(egui::Id::unique("params dialog")).show(ctx, |ui| {
                ui.set_min_width(300.0);
                ui.set_max_width(520.0);
                ui.label(RichText::new(&q.title).font(theme::bold(t.font_size + 1.0)));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| ui.label(&q.text));
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let size = egui::vec2(72.0, 26.0);
                    if q.answer.is_none() {
                        let ok = ui.add(egui::Button::new(tr!("OK")).min_size(size));
                        if new {
                            ok.request_focus();
                        }
                        return ok.clicked().then_some(false);
                    }
                    let no = ui.add(egui::Button::new(tr!("No")).min_size(size));
                    let yes = ui.add_enabled(ready, theme::colored(tr!("Yes"), t.accent_dim, t.accent).min_size(size));
                    if new {
                        no.request_focus();
                    }
                    if yes.clicked() { Some(true) } else { no.clicked().then_some(false) }
                })
                .inner
            });
            let answer = r.inner.or(r.should_close().then_some(false));
            answer.and_then(|a| Some((d.open.pop_front()?.answer, a)))
        };
        // Outside the lock: the answer may ask again.
        if let Some((f, a)) = answered {
            ctx.request_repaint();
            if let Some(f) = f {
                f(self, a);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mcs_vehicle::hub::{Hub, LinkComponent, Snapshot};
    use mcs_vehicle::vehicle::VehicleState;

    use super::super::{Component, List};
    use super::*;
    use crate::messages::Inbox;

    /// The question of a window that failed: its value isn't shown as written, and the next change is
    /// asked about again rather than put behind it.
    #[test]
    fn a_dropped_question_leaves_nothing_behind() {
        let p = Params::new(Arc::new(Hub::new(|_| {})), Inbox::default(), &egui::Context::default());
        let mut v = VehicleState::new(1, 1);
        (v.connected, v.armed) = (true, true);
        let snapshot = Snapshot {
            version: 1,
            link: 0,
            vehicles: vec![v],
            components: Vec::new(),
            playback_ms: None,
        };
        p.look().view.list = Arc::new(List {
            of: Some(Component { sysid: 1, compid: 1 }),
            ..Default::default()
        });
        p.follow(&snapshot, Some(1), false);
        let asked = || p.0.dialogs.lock().unwrap().open.len();
        p.write("A", 2.0);
        p.write("A", 3.0);
        assert_eq!((asked(), p.view().now.len()), (1, 1), "asked once, the newer change waits");
        p.drop_dialogs();
        assert_eq!((asked(), p.view().now.len()), (0, 0));
        p.write("A", 4.0);
        assert_eq!(asked(), 1);
    }

    /// A list outlives the selection of another vehicle, and its edits go to its own: that one's
    /// arming counts, whether the list is its autopilot's or another component's.
    #[test]
    fn edits_for_an_armed_vehicle_ask_while_another_is_shown() {
        for component in [None, Some("1-ADSB".to_string())] {
            let p = Params::new(Arc::new(Hub::new(|_| {})), Inbox::default(), &egui::Context::default());
            let compid = if component.is_some() { 156 } else { 1 };
            let vehicle = |sysid, armed| {
                let mut v = VehicleState::new(sysid, 1);
                (v.connected, v.armed) = (true, armed);
                v
            };
            let snapshot = |armed| Snapshot {
                version: 1,
                link: 0,
                vehicles: vec![vehicle(1, armed), vehicle(2, false)],
                components: vec![LinkComponent {
                    sysid: 1,
                    compid,
                    name: "ADSB".into(),
                    autopilot: component.is_none(),
                }],
                playback_ms: None,
            };
            {
                let mut s = p.look();
                s.view.list = Arc::new(List {
                    of: Some(Component { sysid: 1, compid }),
                    component: component.clone(),
                    ..Default::default()
                });
                Arc::make_mut(&mut s.view.pending).insert("A".into(), 1.0);
            }
            p.follow(&snapshot(false), Some(2), false);
            assert!(!p.view().list_armed());
            p.follow(&snapshot(true), Some(2), false);
            p.ask_write_pending();
            assert!(p.view().writing.is_none(), "written unasked");
            let d = p.0.dialogs.lock().unwrap();
            let q = d.open.front().expect("nothing asked");
            assert!(d.open.len() == 1 && q.answer.is_some() && q.text.contains("ARMED"), "{}", q.text);
            drop(d);
            // Another vehicle's list loaded meanwhile: the armed one's re-read still asks.
            p.look().view.list = Arc::new(List {
                of: Some(Component { sysid: 2, compid: 1 }),
                ..Default::default()
            });
            let v = p.view();
            assert!(!v.list_armed() && v.armed_or(1) && !v.armed_or(2));
        }
    }
}
