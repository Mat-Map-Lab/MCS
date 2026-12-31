//! What MCS may reach outside this PC, as the user sees it (src/shell/NetworkIndicator.tsx,
//! src/core/network.ts): the state in the top bar, its choice, and the question asked before a
//! download. `mcs-net` owns all of it, with the administrator's policy over the user's choice;
//! vehicle links never depend on it.

use mcs_ui::shown::Shown;
use mcs_ui::tr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use eframe::egui::{self, Button, Color32, Context, FontId, PopupCloseBehavior, RichText, Sense, Stroke, Ui, vec2};
use mcs_net::{AskAnswer, NetAsk, NetStatus, NetworkState};

use crate::connection::away;
use crate::platform::{Next, Worker};
use crate::setup_screen::{choice, note};
use crate::{theme, toast};

type Follow = Box<dyn Fn(bool) + Send + Sync>;

/// What follows the state (the tile and terrain stores), and the last status.
static FOLLOW: OnceLock<Follow> = OnceLock::new();
static STATUS: Mutex<Option<NetStatus>> = Mutex::new(None);
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// Goes up with every change made: what was read before is old.
pub fn changes() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

static BACK: AtomicU64 = AtomicU64::new(0);

/// Goes up when outside services can be reached again: what was missing may be had now.
pub fn back_online() -> u64 {
    BACK.load(Ordering::Relaxed)
}

/// `f(online)`: called when the state changes, off the UI thread.
pub fn follow(f: impl Fn(bool) + Send + Sync + 'static) {
    f(mcs_net::config::state() != NetworkState::Off);
    let _ = FOLLOW.set(Box::new(f));
}

/// The status changes on its own too (no connection, metered): looked at every second.
pub fn start(shown: &Shown) {
    let wake = shown.clone();
    mcs_net::set_ask_hook(move |_| wake.request_repaint());
    let shown = shown.clone();
    let look = move || {
        refresh(&shown.ctx());
        Next::At(Instant::now() + Duration::from_secs(1))
    };
    Worker::start("net-status", look).detach();
}

fn refresh(ctx: &Context) {
    let now = mcs_net::status();
    let mut last = STATUS.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_ref() != Some(&now) {
        let reached = |s: &NetStatus| s.state != NetworkState::Off && !s.no_connection;
        if last.as_ref().is_some_and(|l| !reached(l)) && reached(&now) {
            BACK.fetch_add(1, Ordering::Relaxed);
        }
        *last = Some(now);
        ctx.request_repaint();
    }
}

pub fn status() -> Option<NetStatus> {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn state_name(s: NetworkState) -> &'static str {
    match s {
        NetworkState::Online => tr!("network state" => "Online"),
        NetworkState::MirrorsOnly => tr!("network state" => "Mirrors only"),
        NetworkState::Off => tr!("network state" => "Offline"),
    }
}

fn state_hint(s: NetworkState) -> &'static str {
    match s {
        NetworkState::Online => tr!("The outside services, each by its setting below"),
        NetworkState::MirrorsOnly => tr!("Only the mirrors and tile servers you or your organization set"),
        NetworkState::Off => tr!("Nothing leaves this PC: maps and terrain from what is already on it"),
    }
}

/// Do a change off the UI thread (it writes a file), one after another; say why it didn't work.
pub fn change(ctx: &Context, work: impl FnOnce() -> Result<(), String> + Send + 'static) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let done = ctx.clone();
    drop(away(ctx, move || {
        let turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        // In force even when it couldn't be saved.
        if let Err(e) = work() {
            toast::warn(&done, e);
        }
        if let Some(f) = FOLLOW.get() {
            f(mcs_net::config::state() != NetworkState::Off);
        }
        refresh(&done);
        CHANGES.fetch_add(1, Ordering::Relaxed);
        drop(turn);
    }));
}

/// Online / Mirrors only / Offline: in the top bar's menu and on Online services. True when one
/// was chosen.
pub fn state_choice(ui: &mut Ui) -> bool {
    let Some(s) = status() else {
        note(ui, tr!("Network status not known yet."));
        return false;
    };
    let mut chosen = false;
    ui.add_enabled_ui(!s.locked, |ui| {
        for state in [NetworkState::Online, NetworkState::MirrorsOnly, NetworkState::Off] {
            if choice(ui, s.state == state, state_name(state), state_hint(state)) {
                chosen = true;
                change(ui.ctx(), move || mcs_net::set_state(state).map(drop));
            }
        }
    });
    if s.locked {
        note(ui, &format!("🔒 {}", tr!("Set by your organization's policy.")));
    }
    note(ui, tr!("Vehicle links (serial, UDP, TCP, the GCS relay) are never affected."));
    chosen
}

/// The status in the top bar; a click opens the choice. True: go to Online services.
pub fn indicator(ui: &mut Ui, size: egui::Vec2) -> bool {
    let Some(s) = status() else {
        ui.allocate_space(size);
        return false;
    };
    let t = theme::of(ui.ctx());
    let down = s.no_connection && s.state != NetworkState::Off;
    let label = if down { tr!("No connection") } else { state_name(s.state) };
    let color = match s.state {
        _ if down => t.danger,
        NetworkState::Online => t.accent,
        NetworkState::MirrorsOnly => t.warn,
        NetworkState::Off => t.text_muted,
    };
    let mut hint = vec![if down {
        tr!("Requests are failing: the network seems down.").to_string()
    } else {
        tr!("Network: {label}.", label)
    }];
    hint.push(if s.locked {
        tr!("Set by your organization's policy.").into()
    } else {
        tr!("Click to change.").into()
    });
    if s.metered {
        hint.push(tr!("The connection is metered: large downloads ask first.").into());
    }
    hint.push(tr!("Vehicle links are never affected.").into());
    let mut open = false;
    let stay = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let (r, _) = MenuButton::from_button(Button::new("").min_size(size)).config(stay).ui(ui, |ui| {
        ui.set_width(320.0);
        ui.label(
            RichText::new(tr!("the network menu's heading" => "NETWORK"))
                .font(theme::bold(11.0))
                .color(t.text_muted),
        );
        if ui.with_layout(egui::Layout::top_down(egui::Align::Min), state_choice).inner {
            ui.close();
        }
        ui.separator();
        if ui.button(tr!("Online services…")).clicked() {
            open = true;
            ui.close();
        }
    });
    let p = ui.painter();
    p.circle_filled(r.rect.left_center() + vec2(12.0, 0.0), 4.0, color);
    let left = egui::Align2::LEFT_CENTER;
    p.text(r.rect.left_center() + vec2(22.0, 0.0), left, label, FontId::proportional(12.0), t.text);
    let mark = if s.locked {
        "🔒"
    } else if s.metered {
        tr!("metered")
    } else {
        ""
    };
    let right = egui::Align2::RIGHT_CENTER;
    p.text(r.rect.right_center() - vec2(6.0, 0.0), right, mark, FontId::proportional(10.0), t.text_muted);
    r.on_hover_text(hint.join(" "));
    open
}

/// The first question waiting: a group set to Ask first, or a large download on a metered
/// connection.
pub fn ask(ctx: &Context) {
    let Some(ask) = mcs_net::pending_asks().into_iter().next() else { return };
    let NetAsk { group, label, metered } = ask;
    let shown = egui::Modal::new(egui::Id::unique("net-ask")).show(ctx, |ui| {
        ui.set_width(420.0);
        let (question, why) = if metered {
            (
                tr!("The connection is metered. Download from {label} on it?", label),
                tr!("Large downloads (simulators, firmware, radar loops) ask first on a metered connection."),
            )
        } else {
            (
                tr!("MCS wants to download from {label}.", label),
                tr!("Its setting is Ask first (SETTINGS > Online services)."),
            )
        };
        ui.label(RichText::new(question).font(theme::bold(15.0)));
        note(ui, why);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let mut answer = None;
            if !metered && ui.button(tr!("Allow")).on_hover_text(tr!("Turn it On: not asked again")).clicked() {
                answer = Some(AskAnswer::Allow);
            }
            let once = if metered { tr!("Download") } else { tr!("Just this once") };
            if ui.button(once).on_hover_text(tr!("Allowed until MCS closes")).clicked() {
                answer = Some(AskAnswer::JustThisOnce);
            }
            if ui.button(tr!("Not now")).on_hover_text(tr!("Not asked again until MCS closes")).clicked() {
                answer = Some(AskAnswer::NotNow);
            }
            answer
        })
        .inner
    });
    if let Some(a) = shown.inner {
        change(ctx, move || mcs_net::answer(group, metered, a));
    }
}

/// A small label on a service: what is special about it.
pub fn tag(ui: &mut Ui, text: &str, hint: &str) {
    let t = theme::of(ui.ctx());
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(10.0), t.text_muted);
    let (rect, r) = ui.allocate_exact_size(g.size() + vec2(10.0, 4.0), Sense::hover());
    ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    ui.painter().galley(rect.min + vec2(5.0, 2.0), g, Color32::WHITE);
    r.on_hover_text(hint);
}

/// Something read off the UI thread every few seconds while it is shown.
pub struct Polled<T> {
    value: Arc<Mutex<Option<T>>>,
    asked: Option<std::time::Instant>,
}

impl<T> Default for Polled<T> {
    fn default() -> Self {
        Self {
            value: Arc::default(),
            asked: None,
        }
    }
}

impl<T: Clone + Send + 'static> Polled<T> {
    pub fn get(&mut self, ctx: &Context, every: Duration, read: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        if self.asked.is_none_or(|a| a.elapsed() >= every) {
            self.asked = Some(std::time::Instant::now());
            let slot = self.value.clone();
            drop(away(ctx, move || {
                let v = read();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
            }));
            ctx.request_repaint_after(every);
        }
        self.value.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// What was read last.
    pub fn last(&self) -> Option<T> {
        self.value.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Read again now.
    pub fn stale(&mut self) {
        self.asked = None;
    }
}
