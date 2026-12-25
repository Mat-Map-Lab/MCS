//! Between the window and the engine: the functions and buttons as the editors see them, and what
//! became of the last presses. Any panel gets it with [`of`]. Changes and presses go to the engine
//! in order, on a thread: they save a file, and wait for the vehicle.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Id};
use mcs_logic::model::{ControlType, LogicControl, LogicRule};
use mcs_logic::runner::{ActionOutcome, Logic, LogicState, SwitchState};
use mcs_vehicle::mission::Mission;

use crate::messages::Inbox;

/// How long an answer stays on a button.
const SHOWN: Duration = Duration::from_secs(4);

#[derive(Default)]
struct Data {
    /// Read from the file: nothing is edited (and saved over it) before.
    loaded: bool,
    rules: Arc<Vec<LogicRule>>,
    controls: Arc<Vec<LogicControl>>,
    state: Arc<LogicState>,
    results: HashMap<String, Outcome>,
    screen: Option<String>,
    missions: Vec<(u8, Mission, bool, bool)>,
}

/// What a press came to.
#[derive(Clone)]
pub struct Outcome {
    pub short: String,
    pub ok: bool,
    /// Every action's answer.
    pub all: String,
    /// `None`: still sending.
    until: Option<Instant>,
}

impl Outcome {
    pub fn is_busy(&self) -> bool {
        self.until.is_none()
    }

    fn new(answers: &[ActionOutcome]) -> Self {
        let all: Vec<_> = answers.iter().map(|o| format!("{}: {}", o.what, o.detail)).collect();
        let bad = answers.iter().find(|o| !o.ok);
        let short = match (bad, answers) {
            (Some(b), _) => format!("✗ {}", b.detail),
            (None, [one]) => format!("✓ {}", one.detail),
            _ => "✓ done".into(),
        };
        Self {
            short,
            ok: bad.is_none(),
            all: all.join("\n"),
            until: Some(Instant::now() + SHOWN),
        }
    }
}

enum Edit {
    Rules(Arc<Vec<LogicRule>>),
    Controls(Arc<Vec<LogicControl>>),
    Use(LogicControl),
    Done(Sender<()>),
}

#[derive(Default)]
pub(super) struct Shared(Mutex<Data>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Data> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn state(&self, s: LogicState) {
        self.lock().state = Arc::new(s);
    }

    pub fn go_to(&self, screen: String) {
        self.lock().screen = Some(screen);
    }

    /// Read from (else written to) a vehicle; `plan`: it is PLAN's.
    pub fn mission(&self, sysid: u8, m: Mission, read: bool, plan: bool) {
        self.lock().missions.push((sysid, m, read, plan));
    }
}

#[derive(Clone)]
pub struct Link {
    shared: Arc<Shared>,
    edits: Arc<Mutex<Sender<Edit>>>,
}

fn id() -> Id {
    Id::unique("logic functions")
}

/// The functions running in this window's program.
pub fn of(ctx: &egui::Context) -> Option<Link> {
    ctx.data(|d| d.get_temp(id()))
}

/// What logic functions show on the HUD now, in order: the text, its color and whether it is large.
pub fn hud_texts(ctx: &egui::Context) -> Vec<(String, Color32, bool)> {
    let Some(link) = of(ctx) else { return Vec::new() };
    let color = |name: &str| match name {
        "white" => Color32::WHITE,
        "yellow" => Color32::from_rgb(0xff, 0xd0, 0x40),
        "red" => Color32::from_rgb(0xff, 0x48, 0x48),
        "cyan" => Color32::from_rgb(0x40, 0xe0, 0xff),
        _ => Color32::from_rgb(0x30, 0xff, 0x60),
    };
    let state = link.state();
    state.hud.iter().map(|h| (h.text.clone(), color(&h.color), h.large)).collect()
}

impl Link {
    pub(super) fn start(logic: Arc<Logic>, shared: Arc<Shared>, inbox: Inbox, ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        let (to, wake) = (shared.clone(), ctx.clone());
        let spawned = std::thread::Builder::new().name("logic edits".into()).spawn(move || {
            let now = logic.snapshot();
            {
                let mut d = to.lock();
                (d.rules, d.controls) = (Arc::new(now.rules), Arc::new(now.controls));
                d.state = Arc::new(now.state);
                d.loaded = true;
            }
            wake.request_repaint();
            work(&rx, &logic, &to, &inbox, &wake);
        });
        if let Err(e) = spawned {
            log::error!("logic functions can't be edited: {e}");
        }
        let link = Self {
            shared,
            edits: Arc::new(Mutex::new(tx)),
        };
        ctx.data_mut(|d| d.insert_temp(id(), link.clone()));
        link
    }

    fn send(&self, e: Edit) {
        let _ = self.edits.lock().unwrap_or_else(PoisonError::into_inner).send(e);
    }

    pub fn is_loaded(&self) -> bool {
        self.shared.lock().loaded
    }

    pub fn state(&self) -> Arc<LogicState> {
        self.shared.lock().state.clone()
    }

    pub fn rules(&self) -> Arc<Vec<LogicRule>> {
        self.shared.lock().rules.clone()
    }

    pub fn controls(&self) -> Arc<Vec<LogicControl>> {
        self.shared.lock().controls.clone()
    }

    pub fn set_rules(&self, rules: Vec<LogicRule>) {
        let rules = Arc::new(rules);
        self.shared.lock().rules = rules.clone();
        self.send(Edit::Rules(rules));
    }

    pub fn set_controls(&self, controls: Vec<LogicControl>) {
        let controls = Arc::new(controls);
        self.shared.lock().controls = controls.clone();
        self.send(Edit::Controls(controls));
    }

    pub fn is_on(&self, control: &str) -> bool {
        self.shared.lock().state.switches.get(control).copied().unwrap_or(false)
    }

    pub fn is_pressed(&self, control: &str) -> bool {
        self.shared.lock().state.pressed.iter().any(|p| p == control)
    }

    /// The user pressed a button or turned a switch, and confirmed it where it asks.
    pub fn operate(&self, c: &LogicControl) {
        let vehicle = c.actions.iter().chain(&c.off_actions).any(|a| mcs_logic::catalog::action(a.kind).vehicle);
        {
            let mut d = self.shared.lock();
            if d.results.get(&c.id).is_some_and(Outcome::is_busy) {
                return;
            }
            if vehicle {
                let sending = Outcome {
                    short: "… sending".into(),
                    ok: true,
                    all: "Waiting for the vehicle's answer".into(),
                    until: None,
                };
                d.results.insert(c.id.clone(), sending);
            }
            // At once; the engine says so a moment later.
            if c.kind == ControlType::Switch {
                let on = d.state.switches.get(&c.id).copied().unwrap_or(false);
                Arc::make_mut(&mut d.state).switches.insert(c.id.clone(), !on);
            }
        }
        self.send(Edit::Use(c.clone()));
    }

    /// The answer to the last press, while it shows.
    pub fn outcome(&self, control: &str, ctx: &egui::Context) -> Option<Outcome> {
        let mut d = self.shared.lock();
        let o = d.results.get(control)?;
        let Some(left) = o.until.map(|u| u.saturating_duration_since(Instant::now())) else {
            return Some(o.clone());
        };
        if left.is_zero() {
            d.results.remove(control);
            return None;
        }
        ctx.request_repaint_after(left);
        Some(o.clone())
    }

    pub(super) fn take_screen(&self) -> Option<String> {
        self.shared.lock().screen.take()
    }

    pub(super) fn take_missions(&self) -> Vec<(u8, Mission, bool, bool)> {
        std::mem::take(&mut self.shared.lock().missions)
    }

    /// Until everything is saved, briefly: the program ends.
    pub(super) fn flush(&self) {
        let (tx, rx) = channel();
        self.send(Edit::Done(tx));
        let _ = rx.recv_timeout(Duration::from_secs(2));
    }
}

/// Typing in a name sends a change for every letter: of those waiting, only the last is saved.
fn work(rx: &Receiver<Edit>, logic: &Arc<Logic>, shared: &Arc<Shared>, inbox: &Inbox, ctx: &egui::Context) {
    while let Ok(first) = rx.recv() {
        let (mut rules, mut controls) = (None, None);
        let save = |rules: &mut Option<Arc<Vec<_>>>, controls: &mut Option<Arc<Vec<_>>>| {
            let controls = controls.take().map(|c| logic.set_controls(c.to_vec()));
            let rules = rules.take().map(|r| logic.set_rules(r.to_vec()));
            for (what, result) in [("buttons and switches", controls), ("functions", rules)] {
                if let Some(Err(e)) = result {
                    inbox.say(3, format!("Logic functions: could not save the {what}: {e}"));
                }
            }
        };
        for e in std::iter::once(first).chain(rx.try_iter()) {
            match e {
                Edit::Rules(r) => rules = Some(r),
                Edit::Controls(c) => controls = Some(c),
                Edit::Use(c) => {
                    save(&mut rules, &mut controls);
                    operate(c, logic.clone(), shared.clone(), ctx.clone());
                }
                Edit::Done(tx) => {
                    save(&mut rules, &mut controls);
                    let _ = tx.send(());
                }
            }
        }
        save(&mut rules, &mut controls);
    }
}

/// On a thread of its own: it waits for the vehicle's answers.
fn operate(c: LogicControl, logic: Arc<Logic>, shared: Arc<Shared>, ctx: egui::Context) {
    let failed = shared.clone();
    let control = c.id.clone();
    let spawned = std::thread::Builder::new().name("logic button".into()).spawn(move || {
        let answers = match c.kind {
            ControlType::Button => logic.press(&c.id),
            ControlType::Switch => logic.set_switch(&c.id, SwitchState::Toggle),
        };
        let mut d = shared.lock();
        if answers.is_empty() {
            d.results.remove(&c.id);
        } else {
            d.results.insert(c.id, Outcome::new(&answers));
        }
        drop(d);
        ctx.request_repaint();
    });
    if let Err(e) = spawned {
        log::error!("a button's thread could not start: {e}");
        failed.lock().results.remove(&control);
    }
}

/// Those texts over a HUD that fills `rect`, at the "Logic function text" element's usual place.
pub fn hud_overlay(ui: &egui::Ui, rect: egui::Rect) {
    let k = (rect.width() / 560.0).min(rect.height() / 420.0).clamp(0.6, 2.2);
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let mut y = rect.top() + rect.height() * 0.64 - 48.0 * k;
    for (text, color, large) in hud_texts(ui.ctx()) {
        let size = if large { 34.0 } else { 20.0 } * k;
        let at = egui::pos2(rect.center().x, y + size * 0.625);
        let write = |by: f32, color| {
            let font = crate::theme::bold(size);
            p.text(at + egui::Vec2::splat(by), egui::Align2::CENTER_CENTER, &text, font, color);
        };
        // Readable over sky and ground.
        write(1.5 * k, Color32::from_black_alpha(200));
        write(0.0, color);
        y += size * 1.25;
    }
}
