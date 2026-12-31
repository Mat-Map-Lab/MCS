//! SETTINGS > GCS Relay (src/system/GcsRelay.tsx): other ground stations (Mission Planner,
//! QGroundControl, MAVProxy…) on another PC connect to MCS instead of the vehicle. The relaying is
//! `mcs_relay`'s; each endpoint decides whether its ground stations may command the
//! vehicle, and whether MCS answers their parameter and mission reads itself.

pub mod config;
pub mod runner;

use mcs_ui::shown::Shown;
use mcs_ui::tr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{self, Button, Color32, Frame, Label, Margin, RichText, Stroke, Ui, vec2};
use mcs_relay::{Relay, RelayAccess, RelayClientStatus, RelayConfig, RelayEndpoint, RelayEndpointStatus, RelayStatus, RelayTransport};
use mcs_vehicle::link::{PortInfo, list_serial_ports};

use super::{Env, widgets};
use crate::store;
use config::Kind;
use mcs_pages::Commands;
use mcs_ui::confirm::{Confirm, How};
use mcs_ui::job::Job;
use mcs_ui::theme::{self, Theme};
use runner::{Keep, Runner, Saved};

/// How often the page asks who is connected.
const POLL: Duration = Duration::from_secs(1);
/// The page's column, as the app's.
const WIDTH: f32 = 820.0;
const TEXT_WIDTH: f32 = 640.0;
/// A row's label.
const LABEL: f32 = 52.0;

pub struct GcsRelay {
    relay: Arc<Relay>,
    runner: Runner,
    status: Option<RelayStatus>,
    asked: Option<Instant>,
    asking: Job<RelayStatus>,
    ports: Vec<PortInfo>,
    listing: Job<Vec<PortInfo>>,
    /// When the page was last drawn: opened again, it lists the ports again.
    shown: Option<Instant>,
    /// The endpoint whose allowed addresses were typed wrong, and what is no address.
    bad_ip: Option<(String, String)>,
    /// This MCS has a page for browsers.
    has_page: bool,
}

/// What was clicked on an endpoint's card.
enum Click {
    Change(RelayEndpoint),
    Remove,
    Kick(u64),
}

impl GcsRelay {
    pub fn start(c: &Commands, relay: Arc<Relay>, shown: &Shown) -> Self {
        let shown = shown.clone();
        Self {
            runner: Runner::start(c.hub.clone(), relay.clone(), Saved, move || shown.request_repaint()),
            has_page: relay.has_page(),
            relay,
            status: None,
            asked: None,
            asking: Job::default(),
            ports: Vec::new(),
            listing: Job::default(),
            shown: None,
            bad_ip: None,
        }
    }

    /// Every frame, whichever screen shows.
    pub fn poll(&mut self, _env: Env<'_>, _ctx: &egui::Context) {
        if let Some(Ok(s)) = self.asking.take() {
            self.status = Some(s);
        }
        if let Some(Ok(p)) = self.listing.take() {
            self.ports = p;
        }
    }

    /// Its saved settings changed.
    pub fn reload(&mut self) {
        if store::is_saved(runner::KEY) {
            self.set(Saved.load());
        }
    }

    /// The window closes.
    pub fn stop(&mut self) {
        self.runner.stop();
    }

    /// While the page shows: who is connected, and once each time it opens the serial ports.
    fn refresh(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if self.shown.is_none_or(|t| now - t > 2 * POLL) && !self.listing.busy() {
            self.listing.start(ctx, "relay ports", || Ok(list_serial_ports()));
        }
        self.shown = Some(now);
        if !self.asking.busy() && self.asked.is_none_or(|t| now - t >= POLL) {
            self.asked = Some(now);
            let relay = self.relay.clone();
            self.asking.start(ctx, "relay status", move || Ok(relay.status()));
        }
        ctx.request_repaint_after(POLL);
    }

    /// Changed: in force soon, and asked at once what runs then.
    fn set(&mut self, c: RelayConfig) {
        self.runner.set(c);
        self.asked = None;
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        self.refresh(ui.ctx());
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(20, 14)).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(WIDTH));
                self.page(ui);
            });
        });
    }

    fn page(&mut self, ui: &mut Ui) {
        let narrow = ui.available_width().min(TEXT_WIDTH);
        ui.scope(|ui| {
            ui.set_max_width(narrow);
            widgets::muted(
                ui,
                tr!("Another ground station (Mission Planner, QGroundControl, MAVProxy…) on another PC connects to MCS instead of the vehicle and sees everything the vehicle sends. Each endpoint decides whether the ground stations on it may command the vehicle. MCS keeps its own control either way."),
            );
        });
        // Read from disk on a thread: nothing to change until then.
        let Some(mut c) = self.runner.config() else { return };
        let t = theme::of(ui.ctx());
        ui.add_space(8.0);
        ui.scope(|ui| {
            ui.set_max_width(narrow);
            ui.separator();
            let on = check(ui, &mut c.enabled, |ui| {
                ui.strong(tr!("Share the vehicle link with other ground stations"));
                small_wrapped(
                    ui,
                    tr!("Off: no endpoint is open (they keep their settings). Telemetry logs being played back aren't shared."),
                );
            });
            if on {
                self.set(c.clone());
            }
        });
        if let Some(e) = self.runner.error() {
            ui.add_space(6.0);
            ui.add(Label::new(RichText::new(tr!("Could not change it: {error}", error = e)).color(t.danger_text)).wrap());
        }
        ui.add_space(12.0);

        let mut clicked = None;
        for (i, e) in c.endpoints.iter().enumerate() {
            let status = self.status.as_ref().and_then(|s| s.endpoints.iter().find(|s| s.id == e.id));
            let card = Card {
                e,
                on: c.enabled,
                status,
                ports: &self.ports,
                has_page: self.has_page,
                bad_ip: &mut self.bad_ip,
            };
            if let Some(click) = ui.push_id(&e.id, |ui| card.ui(ui, t)).inner {
                clicked = Some((i, click));
            }
            ui.add_space(6.0);
        }
        if c.endpoints.is_empty() {
            widgets::muted(ui, tr!("No endpoints yet: add one below."));
        }
        match clicked {
            Some((i, Click::Change(e))) => {
                if let Some(endpoint) = c.endpoints.get_mut(i) {
                    *endpoint = e;
                }
                self.set(c.clone());
            }
            Some((i, Click::Remove)) => {
                c.endpoints.remove(i);
                self.set(c.clone());
            }
            Some((i, Click::Kick(client))) => {
                if let Some(e) = c.endpoints.get(i) {
                    self.runner.kick(&e.id, client);
                }
                self.asked = None;
            }
            None => {}
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for kind in Kind::ALL {
                if ui.button(format!("+ {}", kind.label())).clicked() {
                    c.endpoints.push(config::new_endpoint(kind, &c.endpoints));
                    self.set(c.clone());
                }
            }
        });
    }
}

/// A checkbox with more than one line beside it; the text is clicked too. Whether it changed.
fn check(ui: &mut Ui, on: &mut bool, text: impl FnOnce(&mut Ui)) -> bool {
    ui.horizontal_top(|ui| {
        let mut changed = ui.checkbox(on, "").changed();
        let r = ui.vertical(text).response.interact(egui::Sense::click());
        if r.clicked() {
            *on = !*on;
            changed = true;
        }
        changed
    })
    .inner
}

fn small_wrapped(ui: &mut Ui, text: &str) {
    let color = theme::of(ui.ctx()).text_muted;
    ui.add(Label::new(RichText::new(text).color(color).small()).selectable(false).wrap());
}

fn label(ui: &mut Ui, text: &str) {
    let color = theme::of(ui.ctx()).text_muted;
    let (r, _) = ui.allocate_exact_size(vec2(LABEL, ui.spacing().interact_size.y), egui::Sense::hover());
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, text, font, color);
}

struct Card<'a> {
    e: &'a RelayEndpoint,
    /// The relay is on.
    on: bool,
    status: Option<&'a RelayEndpointStatus>,
    ports: &'a [PortInfo],
    /// There is a page to serve to browsers.
    has_page: bool,
    bad_ip: &'a mut Option<(String, String)>,
}

impl Card<'_> {
    fn state(&self, t: Theme) -> (String, Color32) {
        match self.status {
            _ if !self.on || !self.e.enabled => (tr!("relay endpoint state" => "Off").into(), t.text_muted),
            Some(s) if s.running => (tr!("Open").into(), t.accent),
            Some(RelayEndpointStatus { error: Some(e), .. }) => (tr!("Could not open: {error}", error = e), t.danger_text),
            _ => ("…".into(), t.text_muted),
        }
    }

    fn ui(mut self, ui: &mut Ui, t: Theme) -> Option<Click> {
        let frame = Frame::new()
            .fill(t.bg_panel)
            .stroke(Stroke::new(1.0, t.border))
            .corner_radius(4.0)
            .inner_margin(Margin::symmetric(12, 10));
        frame
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.0;
                if !self.e.enabled {
                    ui.multiply_opacity(0.75);
                }
                let mut next = self.e.clone();
                let removed = self.head(ui, t, &mut next);
                self.transport(ui, &mut next);
                ui.horizontal_top(|ui| {
                    ui.add_space(LABEL + 8.0);
                    small_wrapped(ui, &config::how_to_connect(&self.e.transport));
                });
                self.pairing(ui, t);
                self.access(ui, t, &mut next);
                check(ui, &mut next.answer_reads, |ui| {
                    ui.add(Label::new(tr!("Answer their parameter and mission reads from MCS")).selectable(false));
                    let text = if self.e.access == RelayAccess::Control {
                        tr!("They get the parameters, mission, fence and rally points MCS has read or written, without asking the vehicle again over the radio. What MCS hasn't read yet (read the parameters on VEHICLE first) is asked of the vehicle.")
                    } else {
                        tr!("They get the parameters, mission, fence and rally points MCS has read or written, without asking the vehicle again over the radio. What MCS hasn't read yet (read the parameters on VEHICLE first) can't be answered.")
                    };
                    small_wrapped(ui, text);
                });
                if config::is_server(&self.e.transport) {
                    self.allowed(ui, t, &mut next);
                }
                let kicked = self.clients(ui, t);
                if removed {
                    Some(Click::Remove)
                } else if let Some(id) = kicked {
                    Some(Click::Kick(id))
                } else {
                    (next != *self.e).then_some(Click::Change(next))
                }
            })
            .inner
    }

    fn head(&self, ui: &mut Ui, t: Theme, next: &mut RelayEndpoint) -> bool {
        let missing = config::missing(&self.e.transport);
        let (state, color) = self.state(t);
        let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let remove = Confirm {
                id: ui.scope_id().with("remove"),
                label: tr!("Remove"),
                question: tr!("Remove it?"),
                how: How::As("delete"),
                fill: t.bg_raised,
                border: t.border,
                size: vec2(88.0, 24.0),
            };
            let removed = remove.ui(ui, "");
            ui.label(RichText::new(state).color(color).size(12.0));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let title = RichText::new(config::describe(&self.e.transport)).font(theme::semibold(t.font_size));
                let hint = if missing {
                    tr!("Fill in where it connects first")
                } else {
                    tr!("Open this endpoint")
                };
                let b = egui::Checkbox::new(&mut next.enabled, title);
                ui.add_enabled(!missing || self.e.enabled, b).on_hover_text(hint).on_disabled_hover_text(hint);
            });
            removed
        })
        .inner
    }

    fn transport(&self, ui: &mut Ui, next: &mut RelayEndpoint) {
        ui.horizontal(|ui| match &mut next.transport {
            RelayTransport::UdpServer { port, local_only } | RelayTransport::TcpServer { port, local_only } | RelayTransport::Web { port, local_only } => {
                label(ui, tr!("Port"));
                port_field(ui, port);
                ui.checkbox(local_only, tr!("This PC only (127.0.0.1)"));
            }
            RelayTransport::UdpClient { host, port } => {
                label(ui, tr!("Address"));
                if let Some(h) = widgets::draft(ui, "host", host, 170.0, "192.168.1.20").1 {
                    *host = h.trim().into();
                }
                label(ui, tr!("Port"));
                port_field(ui, port);
            }
            RelayTransport::Serial { port, baud } => {
                label(ui, tr!("Port"));
                let present = self.ports.iter().any(|p| p.name == *port);
                let mut names = vec![(String::new(), tr!("Pick a port…").to_string())];
                if !port.is_empty() && !present {
                    names.push((port.clone(), tr!("{current} (not present)", current = port)));
                }
                names.extend(self.ports.iter().map(|p| {
                    let about = if p.description.is_empty() {
                        p.name.clone()
                    } else {
                        format!("{} ({})", p.name, p.description)
                    };
                    (p.name.clone(), about)
                }));
                let names: Vec<_> = names.iter().map(|(v, l)| (v.clone(), l.as_str())).collect();
                if let Some(p) = widgets::choose(ui, "serial", 260.0, port, &names) {
                    *port = p;
                }
                label(ui, tr!("Baud"));
                let rates = config::BAUD_RATES.map(|b| (b, b.to_string()));
                let rates: Vec<_> = rates.iter().map(|(b, l)| (*b, l.as_str())).collect();
                if let Some(b) = widgets::choose(ui, "baud", 90.0, baud, &rates) {
                    *baud = b;
                }
            }
        });
    }

    /// Of a web browser endpoint that is open.
    fn pairing(&self, ui: &mut Ui, t: Theme) {
        let Some(code) = self.status.and_then(|s| s.pairing_code.as_ref()).filter(|_| self.on && self.e.enabled) else {
            return;
        };
        ui.horizontal(|ui| {
            label(ui, tr!("pairing code" => "Code"));
            if self.has_page {
                ui.label(RichText::new(code).font(theme::bold(18.0)));
                small_wrapped(ui, tr!("A browser asks for it once, until this endpoint is opened again."));
            } else {
                let text = tr!("This MCS was built without its page for browsers: there is nothing to open. The released packages have it.");
                ui.add(Label::new(RichText::new(text).color(t.warn)).wrap());
            }
        });
        if let Some(of) = self.status.and_then(|s| s.fingerprint.as_ref()).filter(|_| self.has_page) {
            ui.horizontal(|ui| {
                label(ui, tr!("Fingerprint"));
                ui.add(Label::new(RichText::new(of).monospace()).wrap());
            });
        }
    }

    fn access(&self, ui: &mut Ui, t: Theme, next: &mut RelayEndpoint) {
        let control = self.e.access == RelayAccess::Control;
        ui.horizontal(|ui| {
            label(ui, tr!("Access"));
            let monitor = if control {
                Button::new(tr!("Monitor only"))
            } else {
                Button::new(tr!("Monitor only")).fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent))
            };
            if ui.add_sized([110.0, 24.0], monitor).clicked() {
                next.access = RelayAccess::Monitor;
            }
            if control {
                let b = Button::new(tr!("Full control")).fill(t.danger_dim).stroke(Stroke::new(1.0, t.danger));
                ui.add_sized([110.0, 24.0], b);
            } else {
                let give = Confirm {
                    id: ui.scope_id().with("control"),
                    label: tr!("Full control"),
                    question: tr!("Allow control?"),
                    how: How::As("relayControl"),
                    fill: t.bg_raised,
                    border: t.border,
                    size: vec2(110.0, 24.0),
                };
                if give.ui(ui, "") {
                    next.access = RelayAccess::Control;
                }
            }
            small_wrapped(
                ui,
                if control {
                    tr!("Everything they send goes to the vehicle: arming, modes, missions, parameters.")
                } else {
                    tr!("Nothing they send reaches the vehicle: their commands are refused at once.")
                },
            );
        });
    }

    fn allowed(&mut self, ui: &mut Ui, t: Theme, next: &mut RelayEndpoint) {
        ui.horizontal(|ui| {
            label(ui, tr!("allowed addresses" => "Allowed"));
            let now = self.e.allowed_ips.join(", ");
            let width = ui.available_width() - 8.0;
            let typed = widgets::draft(ui, "ips", &now, width, tr!("Any address (or e.g. 192.168.1.20, 192.168.1.21)")).1;
            match typed.as_deref().map(config::parse_allowed_ips) {
                Some(Ok(ips)) => {
                    next.allowed_ips = ips;
                    self.bad_ip.take_if(|b| b.0 == self.e.id);
                }
                Some(Err(bad)) => *self.bad_ip = Some((self.e.id.clone(), bad)),
                None => {}
            }
        });
        if let Some((_, bad)) = self.bad_ip.as_ref().filter(|b| b.0 == self.e.id) {
            ui.horizontal(|ui| {
                ui.add_space(LABEL + 8.0);
                ui.label(RichText::new(tr!("{bad} is not an IP address", bad)).color(t.danger_text).small());
            });
        }
    }

    /// Who is connected; the one to disconnect.
    fn clients(&self, ui: &mut Ui, t: Theme) -> Option<u64> {
        let clients = self.status.map_or(&[][..], |s| &s.clients);
        if clients.is_empty() {
            return None;
        }
        let can_kick = config::is_server(&self.e.transport);
        let mut kicked = None;
        ui.separator();
        egui::Grid::new("clients").num_columns(7).spacing([18.0, 4.0]).show(ui, |ui| {
            for h in [
                tr!("Ground station"),
                tr!("System id"),
                tr!("Last heard"),
                tr!("To vehicle"),
                tr!("Kept back"),
                tr!("Answered by MCS"),
            ] {
                ui.label(RichText::new(h).font(theme::semibold(12.0)).color(t.text_muted));
            }
            ui.end_row();
            for c in clients {
                client(ui, t, c);
                let hint = tr!("Disconnect it; its address can't connect again until the endpoint is turned off and on");
                if can_kick && ui.button(tr!("Disconnect")).on_hover_text(hint).clicked() {
                    kicked = Some(c.id);
                }
                ui.end_row();
            }
        });
        kicked
    }
}

fn client(ui: &mut Ui, t: Theme, c: &RelayClientStatus) {
    let cell = |ui: &mut Ui, s: String| ui.label(RichText::new(s).size(12.0));
    cell(ui, c.address.clone());
    ui.horizontal(|ui| {
        cell(ui, c.sysid.map_or("–".into(), |id| id.to_string()));
        if c.same_sysid_as_mcs {
            ui.label(RichText::new(format!("⚠ {}", tr!("same as MCS"))).size(12.0).color(t.warn)).on_hover_text(
                tr!("It uses MCS's own system id (SETTINGS > General > This GCS ID): the vehicle's answers to either ground station go to both. Give it another MAVLink system id in its settings."),
            );
        }
    });
    cell(ui, heard(c.heard_ms_ago));
    for n in [c.to_vehicle, c.blocked, c.answered] {
        cell(ui, n.to_string());
    }
}

fn heard(ms: Option<u64>) -> String {
    match ms {
        None => "–".into(),
        Some(0..2000) => tr!("last heard" => "now").into(),
        Some(ms) => tr!("{secs} s ago", secs = (ms + 500) / 1000),
    }
}

fn port_field(ui: &mut Ui, port: &mut u16) {
    let typed = widgets::draft(ui, "port", &port.to_string(), 60.0, "").1;
    if let Some(p) = typed.as_deref().and_then(config::parse_port) {
        *port = p;
    }
}
