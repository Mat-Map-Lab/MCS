//! The connection controls (src/shell/ConnectionControls.tsx): which link, and connecting. Opening
//! and closing a link can wait for a network or a driver, so both happen off the UI thread.

use mcs_ui::tr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Id, vec2};
use mcs_vehicle::hub::{Hub, LinkStatus};
use mcs_vehicle::link::{LinkConfig, PortInfo, list_serial_ports};
use serde::{Deserialize, Serialize};

use crate::confirm::{Confirm, How};
use crate::params::PULL_ON_CONNECT;
use crate::platform::Ask;
use crate::theme;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Udp,
    UdpClient,
    Tcp,
    Serial(String),
}

/// The link last chosen; kept with the layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chosen {
    pub kind: Kind,
    pub host: String,
    /// UDP's; TCP has its own.
    pub port: u16,
    #[serde(default = "tcp_port")]
    pub tcp: u16,
    pub baud: u32,
}

fn tcp_port() -> u16 {
    5760
}

impl Default for Chosen {
    fn default() -> Self {
        Self {
            kind: Kind::Udp,
            host: "127.0.0.1".into(),
            port: 14550,
            tcp: tcp_port(),
            baud: 57600,
        }
    }
}

/// The buttons of this `ui` in type small enough for `label` on one `wide`.
fn fit(ui: &mut egui::Ui, label: &str, wide: f32) {
    let usual = theme::bold(egui::TextStyle::Button.resolve(ui.style()).size);
    let room = wide - 2.0 * ui.spacing().button_padding.x - 2.0;
    let font = crate::draw::no_wider(ui, label, usual, room);
    ui.style_mut().text_styles.insert(egui::TextStyle::Button, font);
}

/// The columns of the grid in the top bar: the vehicle's, and what is between it and the next.
pub const LEFT: f32 = 140.0;
pub const SPACE: f32 = 6.0;
const PULL_SIZE: f32 = 11.0;

/// How wide [`pull`] is in the language shown.
pub fn pull_width(ui: &egui::Ui) -> f32 {
    let font = egui::FontId::proportional(PULL_SIZE);
    let text = ui.painter().layout_no_wrap(tr!("Pull params").into(), font, egui::Color32::PLACEHOLDER);
    let s = ui.spacing();
    (s.icon_width + s.icon_spacing + text.size().x).ceil()
}

/// Whether connecting reads the parameters.
pub fn pull(ui: &mut egui::Ui, t: theme::Theme) {
    let mut pull = PULL_ON_CONNECT.get();
    let hint = tr!(
        "Read every parameter from the vehicle when MCS connects (waits until it disarms if it is armed). Unticked, parameters are only read when you press Refresh Params on VEHICLE."
    );
    let label = egui::RichText::new(tr!("Pull params")).size(PULL_SIZE).color(t.text_muted);
    if ui.checkbox(&mut pull, label).on_hover_text(hint).clicked() {
        PULL_ON_CONNECT.set(&pull);
    }
}

const BAUDS: [u32; 11] = [9600, 19200, 38400, 57600, 111_100, 115_200, 230_400, 460_800, 500_000, 921_600, 1_500_000];

impl Chosen {
    /// `lan`: UDP also from other computers, such as a vehicle on Wi-Fi (Windows asks about the firewall).
    fn config(&self, lan: bool) -> LinkConfig {
        let (host, port) = (self.host.trim().to_string(), self.port);
        match &self.kind {
            Kind::Udp => LinkConfig::UdpIn { port, local_only: !lan },
            Kind::UdpClient => LinkConfig::UdpOut { host, port },
            Kind::Tcp => LinkConfig::TcpOut { host, port: self.tcp },
            Kind::Serial(name) => LinkConfig::Serial {
                port: name.clone(),
                baud: self.baud,
            },
        }
    }

    /// The app's name for it (its `conn.port`).
    pub fn name(&self) -> &str {
        match &self.kind {
            Kind::Udp => "UDP",
            Kind::UdpClient => "UDPCl",
            Kind::Tcp => "TCP",
            Kind::Serial(name) => name,
        }
    }
}

pub struct Connection {
    lan: bool,
    job: Option<Receiver<Result<(), String>>>,
    ports: Vec<PortInfo>,
    listing: Option<Receiver<Vec<PortInfo>>>,
    listed: Option<Instant>,
}

/// Run `work` off the UI thread and wake the UI for its result.
pub fn away<T: Send + 'static>(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    away_asking(Ask::Nothing, ctx, |_| work())
}

/// The same with the file the user picks first.
pub fn away_asking<T: Send + 'static>(ask: Ask, ctx: &egui::Context, work: impl FnOnce(Option<PathBuf>) -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    let spawned = ask.then("link", move |path| {
        let _ = tx.send(work(path));
        ctx.request_repaint();
    });
    if let Err(e) = spawned {
        log::error!("link thread could not start: {e}");
    }
    rx
}

/// Whether there is a link to end: a vehicle's, or a log being played back. A log only open on REVIEW
/// is none: MCS can connect as if it weren't there.
fn linked(hub: &Hub, status: &LinkStatus) -> bool {
    status.connected && (!status.playback || hub.playback().is_some_and(|p| p.started()))
}

impl Connection {
    pub fn new(lan: bool) -> Self {
        Self {
            lan,
            job: None,
            ports: Vec::new(),
            listing: None,
            listed: None,
        }
    }

    pub fn connect(&mut self, hub: &Arc<Hub>, config: LinkConfig, ctx: &egui::Context) {
        let hub = hub.clone();
        self.job = Some(away(ctx, move || hub.connect(config).map_err(|e| tr!("Connect failed: {error}", error = e))));
    }

    /// Why the link didn't open, once.
    pub fn poll(&mut self) -> Option<String> {
        match self.listing.as_ref().map(Receiver::try_recv) {
            Some(Ok(p)) => (self.ports, self.listing) = (p, None),
            Some(Err(TryRecvError::Disconnected)) => self.listing = None,
            _ => {}
        }
        match self.job.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => None,
            r => {
                self.job = None;
                match r {
                    Ok(r) => r.err(),
                    Err(_) => Some(tr!("Connect failed: the link thread stopped").into()),
                }
            }
        }
    }

    fn disconnect(&mut self, hub: &Arc<Hub>, ctx: &egui::Context) {
        let hub = hub.clone();
        self.job = Some(away(ctx, move || {
            hub.disconnect();
            Ok(())
        }));
    }

    fn list_ports(&mut self, ctx: &egui::Context) {
        if self.listing.is_none() && self.listed.is_none_or(|l| l.elapsed() > Duration::from_secs(2)) {
            self.listed = Some(Instant::now());
            self.listing = Some(away(ctx, list_serial_ports));
        }
    }

    /// CONNECT, or what ends the link.
    pub fn button(&mut self, ui: &mut egui::Ui, hub: &Arc<Hub>, link: &Chosen) {
        let t = theme::of(ui.ctx());
        let status = hub.link_status();
        let (on, waiting) = (linked(hub, &status), status.reconnecting);
        let size = vec2(92.0, 52.0);
        ui.spacing_mut().button_padding.x = 2.0;
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            let busy = self.job.is_some();
            if waiting {
                let label = if busy { "…" } else { tr!("RECONNECTING") };
                fit(ui, label, size.x);
                let b = theme::colored(label, t.connect_bg, t.warn);
                let hint = tr!(
                    "{description} dropped: MCS connects again when its port is back. Click to stop waiting.",
                    description = status.description
                );
                if ui.add_sized(size, b).on_hover_text(hint).clicked() {
                    let hub = hub.clone();
                    self.job = Some(away(ui.ctx(), move || {
                        hub.stop_reconnecting();
                        Ok(())
                    }));
                }
            } else if on && status.playback {
                // A log's vehicle isn't real: ending it never asks.
                fit(ui, tr!("DISCONNECT"), size.x);
                if ui.add_sized(size, theme::colored(tr!("DISCONNECT"), t.disconnect_bg, t.accent_dim)).clicked() {
                    self.disconnect(hub, ui.ctx());
                }
            } else if on {
                let b = Confirm {
                    id: Id::unique("disconnect"),
                    label: tr!("DISCONNECT"),
                    question: tr!("DISCONNECT?"),
                    how: How::As("disconnect"),
                    fill: t.disconnect_bg,
                    border: t.accent_dim,
                    size,
                };
                if b.ui(ui, "") {
                    self.disconnect(hub, ui.ctx());
                }
            } else {
                let label = if busy { tr!("Connecting…") } else { tr!("CONNECT") };
                fit(ui, label, size.x);
                if ui.add_sized(size, theme::colored(label, t.connect_bg, t.danger)).clicked() {
                    self.connect(hub, link.config(self.lan), ui.ctx());
                }
            }
        });
    }

    /// What the plain top bar has ([`crate::guard`]): connecting by the link chosen, and ending it.
    /// Nothing here is shared with [`Self::button`]'s drawing, which may be what broke.
    pub fn plain(&mut self, ui: &mut egui::Ui, hub: &Arc<Hub>, link: &Chosen) {
        let status = hub.link_status();
        let asking = Id::unique("plain disconnect");
        let busy = self.job.is_some();
        let mut button = |text: &str| ui.add_enabled(!busy, egui::Button::new(text).min_size(vec2(130.0, 26.0))).clicked();
        if status.reconnecting {
            if button(tr!("STOP RECONNECTING")) {
                let hub = hub.clone();
                self.job = Some(away(ui.ctx(), move || {
                    hub.stop_reconnecting();
                    Ok(())
                }));
            }
        } else if linked(hub, &status) {
            // Always asks: click again within 3 s.
            let asked = ui.data(|d| d.get_temp::<Instant>(asking)).filter(|a| a.elapsed() < Duration::from_secs(3));
            let mut button = |text: &str| ui.add_enabled(!busy, egui::Button::new(text).min_size(vec2(130.0, 26.0))).clicked();
            if button(if asked.is_some() { tr!("DISCONNECT?") } else { tr!("DISCONNECT") }) {
                if asked.is_some() {
                    ui.data_mut(|d| d.remove::<Instant>(asking));
                    self.disconnect(hub, ui.ctx());
                } else {
                    ui.data_mut(|d| d.insert_temp(asking, Instant::now()));
                }
            }
            if asked.is_some() {
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
        } else if button(&tr!("CONNECT ({link})", link = link.name())) {
            self.connect(hub, link.config(self.lan), ui.ctx());
        }
    }

    /// Which link, in one row: [`LEFT`], [`SPACE`] and `right` wide. Locked while there is one.
    pub fn fields(&mut self, ui: &mut egui::Ui, hub: &Hub, link: &mut Chosen, right: f32) {
        let status = hub.link_status();
        let free = !linked(hub, &status) && !status.reconnecting && self.job.is_none();
        ui.add_enabled_ui(free, |ui| ui.horizontal(|ui| self.row(ui, link, right)));
    }

    fn row(&mut self, ui: &mut egui::Ui, link: &mut Chosen, right: f32) {
        // An address goes between the kind and the port.
        let hosted = matches!(link.kind, Kind::UdpClient | Kind::Tcp);
        let (kind, port_width) = if hosted { (72.0, 56.0) } else { (LEFT, right) };
        let high = ui.spacing().interact_size.y;
        let list = egui::ComboBox::from_id_salt("link")
            .selected_text(link.name())
            .width(kind)
            .truncate()
            .show_ui(ui, |ui| {
                for kind in [Kind::Udp, Kind::UdpClient, Kind::Tcp] {
                    let name = Chosen {
                        kind: kind.clone(),
                        ..link.clone()
                    };
                    ui.selectable_value(&mut link.kind, kind, name.name());
                }
                if let Kind::Serial(name) = &link.kind
                    && self.listed.is_some()
                    && self.listing.is_none()
                    && !self.ports.iter().any(|p| p.name == *name)
                {
                    let _ = ui.selectable_label(true, tr!("{port} (not found)", port = name));
                }
                for p in &self.ports {
                    ui.selectable_value(&mut link.kind, Kind::Serial(p.name.clone()), format!("{} {}", p.name, p.description));
                }
            });
        if list.inner.is_some() {
            self.list_ports(ui.ctx());
        }
        if matches!(link.kind, Kind::Serial(_)) {
            egui::ComboBox::from_id_salt("baud")
                .selected_text(link.baud.to_string())
                .width(right)
                .show_ui(ui, |ui| {
                    for b in BAUDS {
                        ui.selectable_value(&mut link.baud, b, b.to_string());
                    }
                });
        } else {
            if hosted {
                let host = LEFT + right - kind - port_width - SPACE;
                ui.add_sized([host, high], egui::TextEdit::singleline(&mut link.host).align(egui::Align2::LEFT_CENTER))
                    .on_hover_text(tr!("Host"));
            }
            let (port, hint) = match link.kind {
                Kind::Tcp => (&mut link.tcp, tr!("Port")),
                Kind::Udp => (&mut link.port, tr!("Listen port")),
                _ => (&mut link.port, tr!("Port")),
            };
            ui.add_sized([port_width, high], egui::DragValue::new(port).range(1..=65535).speed(0.0))
                .on_hover_text(hint);
        }
    }
}
