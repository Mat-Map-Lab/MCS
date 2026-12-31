//! The recovery page (#311, before it #293): what opens when MCS's window failed four times in a row.
//! Only what is needed to bring the vehicle home, laid out like FLIGHT: a HUD, RTL and Disarm, the
//! default Quick, the vehicle around home, and the messages.
//!
//! It draws with nothing but egui, and uses no map, panel layout or graphics code of MCS's: that is
//! what most likely failed (a test looks at what is named here). The services go on by themselves;
//! they aren't shown or asked anything.

mod hud;
mod plot;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, Context, Label, Layout, Margin, Rect, RichText, Ui, UiBuilder, vec2};
use mcs_hud::readouts;
use mcs_ui::button_color::Look;
use mcs_ui::confirm::{DISARMED_ONLY, Risky};
use mcs_ui::theme;
use mcs_ui::tries::{Tries, in_its_place};
use mcs_ui::{confirm_styles, toast, tr, units};
use mcs_vehicle::hub::{Hub, LinkStatus};
use mcs_vehicle::vehicle::VehicleState;

use crate::closing::{Closing, Loses};
use crate::lasting::Lasting;
use crate::messages::{Inbox, Shows};
use crate::on_screen::OnScreen;
use crate::reopen::{self, End, Lent, Why};
use crate::trial::Trial;
use crate::{Commands, Options, Sources, settings};

/// How often it looks at the vehicle.
const EVERY: Duration = Duration::from_millis(100);
const TOP: f32 = 56.0;
const COMMANDS: f32 = 56.0;
const TITLE: f32 = 26.0;

/// Its panels: one that fails leaves the others, and the buttons, working.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Box {
    Hud,
    Quick,
    Position,
    Messages,
}

impl Box {
    fn title(self) -> &'static str {
        match self {
            Self::Hud => tr!("HUD"),
            Self::Quick => tr!("Quick"),
            Self::Position => tr!("Position"),
            Self::Messages => tr!("Messages"),
        }
    }
}

pub(crate) struct Recovery<'a> {
    lasting: &'a mut Lasting,
    trial: &'a mut Trial,
    end: &'a End,
    why: Why,
    on_screen: OnScreen,
    opened: Instant,
    closing: Closing,
    failed: Tries<Box>,
    plot: plot::Plot,
    shows: Shows,
}

/// What it shows in one frame.
struct Now<'a> {
    link: &'a LinkStatus,
    v: Option<&'a VehicleState>,
    several: bool,
}

impl<'a> Recovery<'a> {
    pub fn new(cc: &eframe::CreationContext<'_>, o: &Options, hub: &Arc<Hub>, inbox: &Inbox, sources: &Sources, lent: Lent<'a>, why: Why) -> Self {
        let Lent { lasting, trial, end, .. } = lent;
        let picture = trial.screenshot.is_some();
        let lasting = lasting.get_or_insert_with(|| Lasting::start(o, picture, hub, inbox, sources, &cc.egui_ctx));
        lasting.open_in(&cc.egui_ctx);
        // Its notes say what the last window said of its own failure.
        toast::clear(&cc.egui_ctx);
        theme::set_fonts(&cc.egui_ctx);
        cc.egui_ctx.add_plugin(mcs_ui::bidi::Plugin::default());
        Self {
            on_screen: trial.follow(&cc.egui_ctx),
            lasting,
            trial,
            end,
            why,
            opened: Instant::now(),
            closing: Closing::new(picture),
            failed: Tries::default(),
            plot: plot::Plot::default(),
            shows: Shows::default(),
        }
    }

    fn panel(&mut self, ui: &mut Ui, which: Box, rect: Rect, now: &Now<'_>) {
        let t = theme::of(ui.ctx());
        let (title, body) = rect.split_top_bottom_at_y(rect.top() + TITLE);
        ui.painter().rect_filled(title, 0.0, t.bg_bar);
        ui.painter().rect_filled(body, 0.0, t.bg_panel);
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(title.shrink2(vec2(8.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.label(which.title());
            },
        );
        let frame = ui.ctx().cumulative_frame_nr();
        let mut again = false;
        ui.scope_builder(UiBuilder::new().id_salt(which.title()).max_rect(body), |ui| {
            if !self.failed.may_run(&which, Instant::now(), frame) {
                again = in_its_place(ui, which.title(), self.failed.is_off(&which));
                return;
            }
            // The last values received, not the vehicle's now.
            if now.v.is_some_and(|v| !v.connected) && which != Box::Messages {
                ui.multiply_opacity(0.5);
            }
            let drawn = catch_unwind(AssertUnwindSafe(|| match which {
                Box::Hud => hud::ui(ui, now.v),
                Box::Quick => {
                    egui::Frame::new().inner_margin(6.0).show(ui, |ui| readouts::usual(ui, now.v));
                }
                Box::Position => self.plot.ui(ui, now.v),
                Box::Messages => {
                    egui::Frame::new()
                        .inner_margin(6.0)
                        .show(ui, |ui| self.lasting.messages.ui(ui, &mut self.shows));
                }
            }));
            if drawn.is_err() {
                self.failed.failed(which, Instant::now(), frame);
            }
        });
        if again {
            self.failed.forget(&which);
        }
    }

    /// The link, which vehicle, and the ways back.
    fn top(&mut self, ui: &mut Ui, rect: Rect, now: &Now<'_>, vehicles: &[VehicleState]) {
        let t = theme::of(ui.ctx());
        ui.painter().rect_filled(rect, 0.0, t.bg_bar);
        ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, egui::Stroke::new(2.0, t.warn));
        let bar = UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 10.0)));
        ui.scope_builder(bar.layout(Layout::right_to_left(Align::Center)), |ui| {
            let high = 34.0;
            let open = theme::colored(tr!("Open MCS again"), t.accent_dim, t.accent).min_size(vec2(0.0, high));
            if ui.add(open).clicked() {
                self.end.open_mcs(false);
            }
            // Works with the layout locked too: the lock guards against slips, and this may be the only way back.
            let label = tr!("Open with default layouts");
            let hint = tr!(
                "Puts the built-in screens' panels back in their default places and every map in 2D, and turns Synthetic Vision off. Screens you made and all other settings are kept."
            );
            let question = tr!("Click again: resets the layouts");
            let wide = [label, question].map(|s| ui.painter().layout_no_wrap(s.into(), theme::bold(t.font_size), t.text).size().x);
            let size = vec2(wide[0].max(wide[1]) + 24.0, high);
            if Risky::new("recoveryDefaultLayouts", "", label).question(question).size(size).ui(ui, hint) {
                self.end.open_mcs(true);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(RichText::new(tr!("MCS recovery page")).font(theme::bold(17.0)));
                ui.add_space(8.0);
                let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(dot.center(), 4.0, if now.link.connected { t.accent } else { t.led_off });
                let link = if now.link.connected {
                    now.link.description.as_str()
                } else if now.link.reconnecting {
                    tr!("Link lost, reconnecting…")
                } else {
                    tr!("Not connected")
                };
                ui.add(Label::new(link).truncate());
                if now.several {
                    let name = |v: &VehicleState| format!("{} {:?}", v.sysid, v.firmware);
                    egui::ComboBox::from_id_salt("vehicle")
                        .selected_text(now.v.map(name).unwrap_or_default())
                        .show_ui(ui, |ui| {
                            for v in vehicles {
                                ui.selectable_value(&mut self.lasting.selected, Some(v.sysid), name(v));
                            }
                        });
                }
            });
        });
    }

    /// Why it is here, and what to know about the values.
    fn notes(&self, ui: &mut Ui, now: &Now<'_>) {
        let t = theme::of(ui.ctx());
        note(ui, t.bg_panel, |ui| {
            ui.label(tr!(
                "The MCS window kept failing, so this simple page opened instead. The vehicle link, logic functions and the joystick go on in the background. If you just clicked something, check whether it was done: it is not done again."
            ));
            let mut more = Vec::new();
            if self.why.times > 0 {
                more.push(tr!("Failed {n} time in a row." | "Failed {n} times in a row." % self.why.times));
                more.push(tr!("Last reason: {why}.", why = reopen::in_short(&self.why.last)));
            }
            if let Some(log) = crate::debug::syslog::file() {
                more.push(tr!("Details are in the log: {file}", file = log.display()));
            }
            ui.label(RichText::new(more.join(" ")).color(t.text_muted));
        });
        let alert = |ui: &mut Ui, text: &str| {
            note(ui, t.danger_dim, |ui| {
                ui.label(RichText::new(text).font(theme::bold(15.0)));
            });
        };
        if now.link.playback {
            alert(ui, tr!("Playing a log: not a live vehicle"));
        }
        match now.v {
            None => alert(ui, tr!("No vehicle")),
            Some(v) if !v.connected => {
                let seconds = v.ms_since_heartbeat / 1000;
                alert(
                    ui,
                    &tr!("No data from the vehicle for {seconds} s. These are the last values received.", seconds),
                );
            }
            Some(_) => {}
        }
    }

    fn body(&mut self, ui: &mut Ui, area: Rect, now: &Now<'_>) {
        let (side, main) = area.split_left_right_at_x(area.left() + (0.45 * area.width()).min(520.0));
        let side = side.with_max_x(side.right() - 1.0);
        let rest = (side.height() - COMMANDS).max(0.0);
        let (hud, below) = side.split_top_bottom_at_y(side.top() + rest * 0.535);
        let (commands, quick) = below.split_top_bottom_at_y(below.top() + COMMANDS);
        let (position, messages) = main.split_top_bottom_at_y(main.bottom() - main.height() * 0.3);
        self.panel(ui, Box::Hud, hud, now);
        command_buttons(ui, commands, now, &self.lasting.commands);
        self.panel(ui, Box::Quick, quick, now);
        self.panel(ui, Box::Position, position, now);
        self.panel(ui, Box::Messages, messages, now);
    }
}

/// RTL and Disarm, never Arm, nor a forced Disarm: the autopilot can refuse it in flight. They ask
/// as set for the Actions tab's buttons (SETTINGS > Confirmations).
fn command_buttons(ui: &mut Ui, rect: Rect, now: &Now<'_>, commands: &Commands) {
    let t = theme::of(ui.ctx());
    ui.painter().rect_filled(rect, 0.0, t.bg_panel);
    let Some(v) = now.v else { return };
    let (sysid, live) = (v.sysid, !now.link.playback);
    let who = (now.link.link, sysid);
    let (left, right) = rect.shrink(6.0).split_left_right_at_fraction(0.5);
    let (left, right) = (left.with_max_x(left.right() - 3.0), right.with_min_x(right.left() + 3.0));

    let (label, question) = if now.several {
        (tr!("RTL vehicle {sysid}", sysid), tr!("Confirm RTL vehicle {sysid}?", sysid))
    } else {
        ("RTL".into(), String::new())
    };
    let rtl = Risky::new("rtl", who, &label).question(&question).armed(v.armed);
    if button(ui, left, live, |ui, size| {
        rtl.look(Look::plain(t)).font(theme::semibold(16.0)).size(size).ui(ui, "")
    }) {
        let anyway = confirm_styles::of("rtl").allow_armed;
        commands.run("RTL", move |hub| {
            // As it is now, not when it was clicked.
            if !anyway && hub.is_armed(sysid) {
                return Err(DISARMED_ONLY.into());
            }
            hub.rtl(sysid)
        });
    }

    let (label, question) = if now.several {
        (
            tr!("Disarm vehicle {sysid}", sysid),
            tr!("Disarm vehicle {sysid}? You can't arm again from this page.", sysid),
        )
    } else {
        (
            tr!("button: disarm the vehicle" => "Disarm").into(),
            tr!("Disarm? You can't arm again from this page.").into(),
        )
    };
    let disarm = Risky::new("disarm", who, &label).question(&question).armed(v.armed);
    let hint = tr!("You can't arm again from this page.");
    // Grayed out once disarmed: it never turns into Arm, as the Actions tab's does.
    if button(ui, right, live && v.armed, |ui, size| {
        disarm.look(Look::danger(t)).font(theme::semibold(16.0)).size(size).ui(ui, hint)
    }) {
        commands.run("Disarm", move |hub| hub.arm(sysid, false, false));
    }
}

fn button(ui: &mut Ui, rect: Rect, on: bool, add: impl FnOnce(&mut Ui, egui::Vec2) -> bool) -> bool {
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)), |ui| {
        if !on {
            ui.disable();
        }
        add(ui, rect.size())
    })
    .inner
}

fn note(ui: &mut Ui, fill: Color32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(fill).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

impl eframe::App for Recovery<'_> {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if self.end.closes(ctx) {
            return;
        }
        // The mission is in its file already: the last MCS window kept it.
        self.closing.watch(ctx, || Loses::now(&self.lasting.commands.hub, false));
    }

    fn raw_input_hook(&mut self, ctx: &Context, input: &mut egui::RawInput) {
        self.trial.feed(ctx, input, &self.on_screen);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.trial.was_read();
        let ctx = ui.ctx().clone();
        // A theme that can't be used leaves egui's own look.
        let _ = catch_unwind(AssertUnwindSafe(|| {
            theme::apply_saved(&ctx);
            units::apply(&ctx);
        }));
        ctx.request_repaint_after(EVERY);

        let hub = &self.lasting.commands.hub;
        let (link, vehicles) = (hub.link_status(), hub.snapshot().vehicles);
        // Another one only if the one selected is gone.
        if !vehicles.iter().any(|v| Some(v.sysid) == self.lasting.selected) && !vehicles.is_empty() {
            self.lasting.selected = vehicles.first().map(|v| v.sysid);
        }
        let v = vehicles.iter().find(|v| Some(v.sysid) == self.lasting.selected);
        // The joystick lets go of the one it flew when another is chosen here.
        if catch_unwind(AssertUnwindSafe(|| self.lasting.services.select(hub, v))).is_err() {
            log::error!("the services weren't told which vehicle is selected");
        }
        confirm_styles::share(&ctx, vehicles.iter().any(|v| v.armed));
        self.lasting.messages.poll();
        self.plot.follow(v);
        let now = Now {
            link: &link,
            v,
            several: vehicles.len() > 1,
        };

        ui.spacing_mut().item_spacing.y = 0.0;
        let all = ui.available_rect_before_wrap();
        let top = all.with_max_y(all.top() + TOP);
        self.top(ui, top, &now, &vehicles);
        ui.advance_cursor_after_rect(top);
        self.notes(ui, &now);
        let rest = ui.available_rect_before_wrap();
        self.body(ui, rest, &now);

        toast::ui(&ctx);
        // The window has a title bar of its own: no X of MCS's in it.
        self.closing.ui(&ctx, Rect::NOTHING);
        self.trial.go_on(&ctx, self.opened, &self.on_screen);
        reopen::break_on_purpose(ui, self.opened, reopen::Page::Recovery);
    }

    fn on_exit(&mut self) {
        if self.end.is_the_last() && reopen::STOPS_IN_WINDOW {
            self.lasting.stop();
        }
        settings::flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clicked with a hub that has no link: what it sends is what then fails, once.
    fn clicked(v: &VehicleState, several: bool, playback: bool, clicks: &[&str]) -> Vec<String> {
        let commands = Commands {
            hub: Arc::new(Hub::new(|_| {})),
            inbox: Inbox::default(),
            transfer: crate::transfer::Transfer::default(),
        };
        let link = LinkStatus {
            playback,
            ..commands.hub.link_status()
        };
        let now = Now {
            link: &link,
            v: Some(v),
            several,
        };
        let mut panel = |ui: &mut Ui| {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(700.0, COMMANDS));
            command_buttons(ui, rect, &now, &commands);
        };
        let mut hand = mcs_ui::draw::testing::Hand::new(700.0, 100.0);
        hand.frame(Vec::new(), &mut panel);
        for c in clicks {
            assert!(!hand.shows("Arm"));
            hand.click(c, egui::PointerButton::Primary, &mut panel);
        }
        let mut messages = crate::messages::Messages::new(commands.inbox.clone(), &Context::default());
        std::thread::sleep(Duration::from_millis(150));
        messages.poll();
        messages.texts().iter().map(ToString::to_string).collect()
    }

    #[test]
    fn its_buttons_ask_first_and_send_once() {
        let mut v = VehicleState::new(3, 1);
        v.armed = true;
        assert!(clicked(&v, false, false, &["RTL"]).is_empty(), "the first click only asks");
        assert!(clicked(&v, false, false, &["Disarm"]).is_empty());

        let ask = "Disarm? You can't arm again from this page.";
        let sent = clicked(&v, false, false, &["Disarm", ask]);
        assert!(sent.len() == 1 && sent[0].contains("Disarm failed"), "{sent:?}");
        let sent = clicked(&v, true, false, &["RTL vehicle 3", "Confirm RTL vehicle 3?"]);
        assert!(sent.len() == 1 && sent[0].contains("RTL failed"), "{sent:?}");

        assert!(clicked(&v, false, true, &["RTL", "RTL"]).is_empty(), "a log takes no commands");
        v.armed = false;
        assert!(clicked(&v, false, false, &["Disarm", "Disarm"]).is_empty(), "and it never arms");
    }

    /// What failed four times is most likely in the maps, the layouts or the graphics code: this page
    /// names only these parts of MCS.
    #[test]
    fn it_uses_no_map_layout_or_graphics_code() {
        const OURS: [&str; 8] = ["closing", "debug", "lasting", "messages", "on_screen", "reopen", "settings", "trial"];
        const CRATES: [&str; 4] = ["mcs_geo", "mcs_hud", "mcs_ui", "mcs_vehicle"];
        for (name, all) in [
            ("mod", include_str!("mod.rs")),
            ("hud", include_str!("hud.rs")),
            ("plot", include_str!("plot.rs")),
        ] {
            let code: String = all
                .split("#[cfg(test)]")
                .next()
                .unwrap()
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .map(|l| format!("{l}\n"))
                .collect();
            let words = |s: &str| s.split(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("").to_string();
            for part in code.split("crate::").skip(1) {
                let used = if let Some(list) = part.strip_prefix('{') {
                    list.split('}').next().unwrap().split(',').map(|w| words(w.trim())).collect()
                } else {
                    vec![words(part)]
                };
                for w in used.iter().filter(|w| !["Commands", "Options", "Sources"].contains(&w.as_str())) {
                    assert!(OURS.contains(&w.as_str()), "{name}.rs uses crate::{w}");
                }
            }
            for (i, _) in code.match_indices("mcs_") {
                let w = words(&code[i..]);
                assert!(CRATES.contains(&w.as_str()), "{name}.rs uses {w}");
            }
            assert!(!code.contains("wgpu"), "{name}.rs");
        }
    }
}
