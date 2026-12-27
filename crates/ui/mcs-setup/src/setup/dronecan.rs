//! VEHICLE > DroneCAN (src/vehicle/DroneCan.tsx): connect MCS to a CAN bus (SLCAN serial adapter
//! or the autopilot's USB switched to SLCAN, MAVLink CAN1 / CAN2 through the autopilot, multicast
//! for SITL) and see its nodes: name, mode, health, uptime, versions. Per node: parameters,
//! restart, firmware update (file, or the published stable / beta), GPS passthroughs. Also the
//! message inspector, bus statistics, the nodes' debug log and, for MAVLink CAN, the forwarding
//! filter. The session itself: dronecan_host.rs.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{self, Color32, Context, DragValue, Popup, PopupCloseBehavior, RichText, Stroke, TextEdit, Ui};
use egui_extras::Column;
use mcs_dronecan::passthrough::CanPassthroughKind;
use mcs_dronecan::session::{CanHealth, CanMode, CanNode, CanUpdatePhase, CanUpdateState};
use mcs_dronecan::update::CanFirmwareOffer;
use mcs_vehicle::link::{PortInfo, list_serial_ports};

use super::dronecan_host::{Host, Image, Kind, Options, Request, View, away};
use super::dronecan_inspect::{Inspector, due};
use super::dronecan_lists::{DebugLog, Filter, Stats};
use super::dronecan_look::{self as look, button, head, head_right};
use super::dronecan_params::{Now, Params};
use super::dronecan_text::{self as text, node_label};
use super::kit::{Cx, Look, ask_as, toolbar};
use mcs_ui::job::Job;
use mcs_ui::theme;
use mcs_ui::toast;

const BAUDS: [u32; 7] = [115_200, 230_400, 460_800, 921_600, 1_000_000, 1_500_000, 2_000_000];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Nodes,
    Params,
    Inspector,
    Stats,
    Log,
    Filter,
}

impl Tab {
    const ALL: [(Self, Msg, Msg); 6] = [
        (Self::Nodes, msg!("Nodes"), msg!("Every node on the bus")),
        (Self::Params, msg!("Parameters"), msg!("A node's parameters")),
        (Self::Inspector, msg!("Inspector"), msg!("Every message on the bus, decoded; graph a field")),
        (Self::Stats, msg!("Stats"), msg!("Bus counters the nodes report")),
        (Self::Log, msg!("Debug log"), msg!("Messages the nodes log (debug.LogMessage)")),
        (
            Self::Filter,
            msg!("message filter tab" => "Filter"),
            msg!("MAVLink CAN: which messages the autopilot forwards"),
        ),
    ];
}

/// A firmware update chosen and waiting for its Update button.
struct Pick {
    epoch: u64,
    node: u8,
    label: String,
    image: Image,
}

enum Done {
    Connected(String),
    /// Said by what the page shows.
    Quiet,
    Picked(Pick),
    Offer {
        epoch: u64,
        node: u8,
        beta: bool,
        offer: Option<CanFirmwareOffer>,
    },
    UpdateStarted,
    Restarting(u8),
    Passthrough(u16),
}

/// What was asked of a node.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    Select(u8),
    Params(u8),
    Restart(u8),
    File(u8),
    Online(u8, bool),
    Passthrough(CanPassthroughKind, u8),
}

#[derive(Default)]
pub struct DroneCan {
    // Kept by the app as dronecan.options.v1, .port, .tab, .checkUpdates.
    pub options: Options,
    pub port: String,
    pub tab: Tab,
    pub check_updates: bool,
    iface: String,
    host: Arc<Host>,
    view: View,
    looked: Option<Instant>,
    /// When the page was last drawn.
    shown: Option<Instant>,
    ports: Vec<PortInfo>,
    listing: Job<Vec<PortInfo>>,
    listed: Option<Instant>,
    job: Job<Done>,
    /// What the job does, for its error.
    doing: String,
    checking: Job<()>,
    /// The nodes update checks were last made for.
    checked: Option<(u64, String)>,
    selected: Option<u8>,
    pick: Option<Pick>,
    params: Params,
    inspector: Inspector,
    stats: Stats,
    log: DebugLog,
    filter: Filter,
}

impl Drop for DroneCan {
    /// MCS closes: leave the bus (the autopilot is told to stop forwarding).
    fn drop(&mut self) {
        self.host.stop();
    }
}

impl DroneCan {
    fn nodes(&self) -> &[CanNode] {
        self.view.session.as_ref().map(|s| &s.nodes[..]).unwrap_or_default()
    }

    fn updating(&self) -> bool {
        self.view.session.as_ref().and_then(|s| s.update.as_ref()).is_some_and(text::update_running)
    }

    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, ctx: &Context, cx: &Cx) {
        let shown = self.shown.is_some_and(|s| s.elapsed() < Duration::from_secs(1));
        // A session that ended by itself (the link closed) is let go whichever page shows.
        if due(&mut self.looked, Duration::from_millis(if shown { 250 } else { 1000 })) {
            self.look();
        }
        if let Some(r) = self.job.take() {
            self.done(ctx, r);
            self.look();
        }
        if let Some(Ok(ports)) = self.listing.take() {
            self.ports = ports;
        }
        if let Some(Err(e)) = self.checking.take() {
            toast::warn(ctx, tr!("Checking for DroneCAN firmware updates: {error}", error = e));
        }
        self.look_for_updates(ctx);
        if self.pick.as_ref().is_some_and(|p| p.epoch != self.view.epoch) {
            // Chosen for a node of another bus.
            self.pick = None;
        }
        self.filter.poll(ctx, self.view.epoch);
        let now = Now {
            host: &self.host,
            view: &self.view,
            nodes: self.view.session.as_ref().map(|s| &s.nodes[..]).unwrap_or_default(),
            armed: any_armed(cx),
        };
        self.params.poll(ctx, &now, shown && self.tab == Tab::Params);
        if shown {
            let session = self.host.session().ok();
            match self.tab {
                Tab::Inspector => self.inspector.poll(session.as_deref()),
                Tab::Stats => self.stats.poll(session.as_deref()),
                _ => {}
            }
        }
    }

    fn look(&mut self) {
        let epoch = self.view.epoch;
        self.view = self.host.view();
        if self.view.epoch != epoch {
            (self.selected, self.inspector, self.stats, self.log) = Default::default();
        }
    }

    /// On connect and whenever a node tells its name.
    fn look_for_updates(&mut self, ctx: &Context) {
        if !self.check_updates || !self.view.connected() || self.checking.busy() {
            return;
        }
        let nodes = self.nodes();
        if nodes.iter().all(|n| n.name.is_none()) {
            return;
        }
        let name = |n: &CanNode| format!("{}:{:?}:{:?}", n.id, n.name, n.hw_version);
        let names = nodes.iter().map(name).collect::<Vec<_>>().join(",");
        let of = Some((self.view.epoch, names));
        if self.checked != of {
            self.checked = of;
            let host = self.host.clone();
            self.checking.start(ctx, "dronecan check", move || host.check_updates(true));
        }
    }

    fn done(&mut self, ctx: &Context, r: Result<Done, String>) {
        match r {
            Err(e) => toast::bad(ctx, format!("{}: {e}", self.doing)),
            Ok(Done::Connected(what)) => {
                self.tab = Tab::Nodes;
                toast::info(ctx, tr!("DroneCAN connected: {description}", description = what));
            }
            Ok(Done::Quiet) => {}
            Ok(Done::Picked(p)) => self.pick = Some(p),
            Ok(Done::Offer { node, beta, offer: None, .. }) => {
                let why = if beta {
                    tr!("No published beta firmware for node {node}", node)
                } else {
                    tr!("No published firmware for node {node}", node)
                };
                toast::warn(ctx, why);
            }
            Ok(Done::Offer {
                epoch,
                node,
                beta,
                offer: Some(o),
            }) => {
                let release = format!("{} {}", o.source, o.version);
                let label = if beta { tr!("{release} (beta)", release) } else { release };
                self.pick = Some(Pick {
                    epoch,
                    node,
                    label,
                    image: Image::Url(o.url),
                });
            }
            Ok(Done::UpdateStarted) => self.pick = None,
            Ok(Done::Restarting(node)) => toast::info(ctx, tr!("Node {node} restarting", node)),
            Ok(Done::Passthrough(port)) => {
                toast::info(
                    ctx,
                    tr!("Passthrough on 127.0.0.1:{tcpPort}: point u-center (TCP client) there", tcpPort = port),
                );
            }
        }
    }

    fn run(&mut self, ctx: &Context, what: impl Into<String>, work: impl FnOnce(&Arc<Host>) -> Result<Done, String> + Send + 'static) {
        if self.job.busy() {
            return;
        }
        self.doing = what.into();
        let host = self.host.clone();
        self.job.start(ctx, "dronecan", move || work(&host));
    }

    fn connect(&mut self, ctx: &Context, cx: &Cx) {
        let hub = cx.commands.hub.clone();
        let request = Request {
            options: self.options.clone(),
            port: self.port.clone(),
            iface: self.iface.clone(),
            sysid: cx.snapshot.and_then(|s| s.vehicles.first()).map(|v| v.sysid),
        };
        self.run(ctx, tr!("Connect DroneCAN"), move |host| host.connect(&hub, &request).map(Done::Connected));
    }

    fn act(&mut self, ctx: &Context, act: Act) {
        let epoch = self.view.epoch;
        match act {
            Act::Select(node) => self.selected = Some(node),
            Act::Params(node) => {
                self.params.show(Some(node), &self.host);
                self.tab = Tab::Params;
            }
            Act::Restart(node) => self.run(ctx, tr!("Restart node {node}", node), move |host| {
                host.session_of(epoch)?.restart(node)?;
                Ok(Done::Restarting(node))
            }),
            Act::File(node) => self.run(ctx, tr!("Firmware file"), move |_| {
                let dialog = mcs_platform::FileDialog::new().add_filter(mcs_ui::bidi::unmarked(tr!("Firmware")), &["bin", "apj"]);
                let Some(path) = dialog.pick_file() else {
                    return Ok(Done::Quiet);
                };
                let label = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
                Ok(Done::Picked(Pick {
                    epoch,
                    node,
                    label,
                    image: Image::File(path),
                }))
            }),
            Act::Online(node, beta) => {
                let what = if beta { tr!("Find beta firmware") } else { tr!("Find firmware") };
                self.run(ctx, what, move |host| {
                    let offer = host.find_update(epoch, node, beta)?;
                    Ok(Done::Offer { epoch, node, beta, offer })
                });
            }
            Act::Passthrough(kind, node) => self.run(ctx, tr!("GPS passthrough"), move |host| {
                let (port, node) = match kind {
                    CanPassthroughKind::Rtcm => (5791, None),
                    CanPassthroughKind::GpsTunnel => (5792, Some(node)),
                };
                host.start_passthrough(epoch, kind, node, port, 230_400)?;
                Ok(Done::Passthrough(port))
            }),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx) {
        if self.shown.replace(Instant::now()).is_none_or(|s| s.elapsed() > Duration::from_secs(1)) {
            self.look();
        }
        ui.ctx().request_repaint_after(Duration::from_millis(250));
        ui.spacing_mut().item_spacing.y = 0.0;
        toolbar(ui, |ui| self.connect_bar(ui, cx));
        self.status(ui);
        self.pick_bar(ui);
        self.tabs(ui);
        let connected = self.view.connected();
        let nodes = self.nodes().to_vec();
        match self.tab {
            Tab::Nodes => self.nodes_tab(ui, &nodes),
            Tab::Params => {
                let now = Now {
                    host: &self.host,
                    view: &self.view,
                    nodes: &nodes,
                    armed: any_armed(cx),
                };
                self.params.ui(ui, &now);
            }
            Tab::Inspector => self.inspector.ui(ui, connected, &nodes),
            Tab::Stats => self.stats.ui(ui, connected, &nodes),
            Tab::Log => {
                let log = self.view.session.as_ref().map(|s| &s.log[..]).unwrap_or_default();
                self.log.ui(ui, log, &nodes);
            }
            Tab::Filter if self.view.mavlink() => {
                self.filter.ui(ui, &self.host, connected, self.view.filter.as_deref());
            }
            Tab::Filter => look::nothing(ui, tr!("The filter is for MAVLink CAN connections.")),
        }
    }

    fn list_ports(&mut self, ctx: &Context) {
        if !self.listing.busy() && due(&mut self.listed, Duration::from_secs(2)) {
            self.listing.start(ctx, tr!("serial ports"), || Ok(list_serial_ports()));
        }
    }

    fn connect_bar(&mut self, ui: &mut Ui, cx: &Cx) {
        let ctx = ui.ctx().clone();
        let connected = self.view.connected();
        let busy = self.job.busy() || self.view.reconnecting;
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.add_enabled_ui(!connected && !busy, |ui| self.connect_options(ui));
        ui.separator();

        let o = &self.options;
        let slcan = o.kind == Kind::Slcan;
        let has_vehicle = cx.snapshot.is_some_and(|s| !s.vehicles.is_empty());
        let why = if slcan && self.port.is_empty() {
            Some(tr!("Pick the serial port"))
        } else if (o.kind.mavlink() || o.through_autopilot()) && !has_vehicle {
            Some(tr!("Connect the autopilot first (top bar)"))
        } else {
            None
        };
        let on = !busy && why.is_none();
        if connected {
            if look::sized(ui, tr!("Disconnect"), tr!("Disconnect"), Look::Danger, !busy, tr!("Leave the CAN bus")) {
                let hub = cx.commands.hub.clone();
                self.run(&ctx, tr!("Disconnect DroneCAN"), move |host| {
                    host.disconnect(&hub);
                    Ok(Done::Quiet)
                });
                self.pick = None;
            }
        } else if o.through_autopilot() {
            let hint = tr!("Switch the autopilot's USB port to SLCAN and connect (MAVLink on it stops until Disconnect)");
            let id = ("canSlcan", self.port.clone(), o.slcan_bus);
            if ask_as(
                ui,
                "canSlcan",
                id,
                tr!("Connect"),
                tr!("Switch to SLCAN?"),
                Look::Primary,
                (!on).then(|| why.unwrap_or(hint)),
                hint,
            ) {
                self.connect(&ctx, cx);
            }
        } else if look::sized(
            ui,
            tr!("Connect"),
            tr!("Disconnect"),
            Look::Primary,
            on,
            why.unwrap_or(tr!("Connect to the CAN bus")),
        ) {
            self.connect(&ctx, cx);
        }

        let check = tr!("Check for updates");
        look::push_right(ui, look::text_width(ui, check) + ui.spacing().icon_width + ui.spacing().icon_spacing);
        let hint = tr!("Look for newer published firmware for each node (ArduPilot's firmware list, downloaded once a day)");
        if look::check(ui, &mut self.check_updates, check, hint) {
            self.checked = None;
            if !self.check_updates {
                let host = self.host.clone();
                self.checking.start(&ctx, "dronecan check", move || host.check_updates(false));
            }
        }
    }

    /// Fixed while connected.
    fn connect_options(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let list = |id: &str, shown: String, width: f32| egui::ComboBox::from_id_salt(id).selected_text(shown).width(width);
        let hint = tr!("How MCS reaches the CAN bus");
        let kinds = list("dronecan kind", self.options.kind.label().into(), 170.0).show_ui(ui, |ui| {
            for k in Kind::ALL {
                ui.selectable_value(&mut self.options.kind, k, k.label());
            }
        });
        kinds.response.on_hover_text(hint).on_disabled_hover_text(hint);
        match self.options.kind {
            Kind::Slcan => {
                if self.listed.is_none() {
                    self.list_ports(&ctx);
                }
                let there = self.ports.iter().any(|p| p.name == self.port);
                let port = match &self.port {
                    p if p.is_empty() => tr!("Port…").into(),
                    p if there => p.clone(),
                    p => tr!("{current} (not present)", current = p),
                };
                let ports = list("dronecan port", port, 150.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.port, String::new(), tr!("Port…"));
                    for p in &self.ports {
                        let more = if p.description.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", p.description)
                        };
                        ui.selectable_value(&mut self.port, p.name.clone(), format!("{}{more}", p.name));
                    }
                });
                if ports.inner.is_some() {
                    self.list_ports(&ctx);
                }
                let hint = tr!("The serial port of the CAN adapter, or of the autopilot");
                ports.response.on_hover_text(hint).on_disabled_hover_text(hint);
                let ways = [tr!("CAN adapter"), tr!("Autopilot USB, CAN1"), tr!("Autopilot USB, CAN2")];
                let bus = &mut self.options.slcan_bus;
                let chosen = match *bus {
                    0 => ways[0],
                    1 => ways[1],
                    _ => ways[2],
                };
                let way = list("dronecan way", chosen.into(), 160.0).show_ui(ui, |ui| {
                    for (i, w) in ways.into_iter().enumerate() {
                        ui.selectable_value(bus, i as u8, w);
                    }
                });
                let hint = tr!(
                    "A CAN adapter, or the autopilot's own USB port switched to SLCAN on one of its CAN buses (MAVLink stops on that port until DroneCAN disconnects)"
                );
                way.response.on_hover_text(hint).on_disabled_hover_text(hint);
                if !self.options.through_autopilot() {
                    let baud = &mut self.options.baud;
                    let bauds = list("dronecan baud", baud.to_string(), 90.0).show_ui(ui, |ui| {
                        for b in BAUDS {
                            ui.selectable_value(baud, b, b.to_string());
                        }
                    });
                    let hint = tr!("The adapter's serial speed (USB adapters ignore it)");
                    bauds.response.on_hover_text(hint).on_disabled_hover_text(hint);
                }
            }
            Kind::Mcast1 | Kind::Mcast2 => {
                let hint = tr!("The IPv4 address of the network interface to join the multicast group on (empty: the default one)");
                let field = TextEdit::singleline(&mut self.iface).hint_text(tr!("Interface IP (default)"));
                ui.add(field.desired_width(142.0)).on_hover_text(hint).on_disabled_hover_text(hint);
            }
            Kind::MavCan1 | Kind::MavCan2 => {}
        }
        let hint = tr!("MCS's own node id on the bus (1-127): pick one no device uses");
        ui.label(tr!("Node id")).on_hover_text(hint);
        ui.add(DragValue::new(&mut self.options.local_node).range(1..=127).speed(0.0))
            .on_hover_text(hint)
            .on_disabled_hover_text(hint);
        let hint = tr!(
            "Give node ids to devices that ask for one (dynamic node id allocation). Leave off when the autopilot already does it (it does on its own CAN buses)"
        );
        look::check(ui, &mut self.options.dna, tr!("DNA server"), hint);
        let hint = tr!("Record every CAN frame to a .can file in the logs folder (SLCAN text lines)");
        look::check(ui, &mut self.options.log, tr!("record to a log file" => "Log"), hint);
    }

    fn status(&mut self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        look::status(ui, Color32::TRANSPARENT, |ui| {
            let Some(s) = &self.view.session else {
                ui.weak(if self.view.reconnecting {
                    tr!("Waiting for the autopilot to return to MAVLink…")
                } else {
                    tr!("Not connected: pick how MCS reaches the CAN bus and Connect.")
                });
                return;
            };
            let (dot, color) = if s.connected { ("●", look::OK) } else { ("○", look::BAD) };
            ui.colored_label(look::tone(t, color), dot);
            ui.label(&s.description);
            let mut more = format!("· {}", tr!("MCS is node {localNode}", localNode = s.local_node));
            if s.dna {
                more += &format!(" · {}", tr!("allocating node ids"));
            }
            more += &format!(" · {} · rx {} · tx {}", tr!("{n} node" | "{n} nodes" % s.nodes.len()), s.rx_frames, s.tx_frames);
            if s.rx_errors > 0 {
                more += &format!(" · {}", tr!("{rxErrors} bad", rxErrors = s.rx_errors));
            }
            ui.weak(more);
            if let Some(file) = &s.log_file {
                let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
                ui.weak(format!("· {}", tr!("logging to {logName}", logName = name))).on_hover_text(file);
            }
            if let Some(e) = &s.error {
                ui.colored_label(look::tone(t, look::BAD), format!("· {e}"));
            }
            if let Some(u) = &s.update {
                self.update_progress(ui, u);
            }
            self.passthrough(ui);
        });
    }

    fn update_progress(&self, ui: &mut Ui, u: &CanUpdateState) {
        let t = theme::of(ui.ctx());
        ui.colored_label(
            match u.phase {
                CanUpdatePhase::Failed => look::tone(t, look::BAD),
                CanUpdatePhase::Done => look::tone(t, look::OK),
                _ => t.text,
            },
            text::update(u),
        );
        if u.phase == CanUpdatePhase::Sending {
            look::progress(ui, u.sent as f32 / u.total.max(1) as f32);
        }
        let hint = tr!("Stop the update (the node keeps its old firmware, or waits in its bootloader)");
        if text::update_running(u) && ui.button(tr!("Cancel")).on_hover_text(hint).clicked() {
            self.host.cancel_update();
        }
    }

    fn passthrough(&self, ui: &mut Ui) {
        let Some(p) = &self.view.passthrough else {
            return;
        };
        let t = theme::of(ui.ctx());
        let what = match p.kind {
            CanPassthroughKind::Rtcm => tr!("RTCM injection on 127.0.0.1:{ptPort}", ptPort = p.port),
            CanPassthroughKind::GpsTunnel => tr!(
                "GPS tunnel to node {ptNode} on 127.0.0.1:{ptPort}",
                ptNode = p.node.unwrap_or(0),
                ptPort = p.port
            ),
        };
        let client = if p.client { tr!("client connected") } else { tr!("waiting for a client") };
        let error = p.error.as_ref().map(|e| format!(" · {e}")).unwrap_or_default();
        let color = if p.error.is_some() { look::tone(t, look::BAD) } else { t.text };
        let bytes = tr!("{toBus} B in, {fromBus} B out", toBus = p.to_bus, fromBus = p.from_bus);
        ui.colored_label(color, format!("{what} · {client} · {bytes}{error}"));
        if ui.button(tr!("Stop")).on_hover_text(tr!("Stop the passthrough")).clicked() {
            let host = self.host.clone();
            away("dronecan passthrough", move || host.stop_passthrough());
        }
    }

    fn pick_bar(&mut self, ui: &mut Ui) {
        let Some(p) = &self.pick else {
            return;
        };
        let t = theme::of(ui.ctx());
        let on = self.view.connected() && !self.job.busy() && !self.updating();
        let name = node_label(self.nodes(), p.node);
        let (mut start, mut forget) = (false, false);
        look::status(ui, t.warn.gamma_multiply(0.1), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(tr!("Update node {pickNode} ({pickName}) with", pickNode = p.node, pickName = name));
            ui.label(look::strong(&p.label));
            ui.label("?");
            let hint = tr!("Send the firmware to the node: it is out of action until it restarts");
            let id = ("canUpdate", p.epoch, p.node, p.label.clone());
            start = ask_as(ui, "canUpdate", id, tr!("Update"), tr!("Update it?"), Look::Danger, (!on).then_some(hint), hint);
            forget = ui.button(tr!("Cancel")).clicked();
        });
        if start {
            let (epoch, node, label, image) = (p.epoch, p.node, p.label.clone(), p.image.clone());
            self.run(&ui.ctx().clone(), tr!("Firmware update"), move |host| {
                host.start_update(epoch, node, image, label)?;
                Ok(Done::UpdateStarted)
            });
        } else if forget {
            self.pick = None;
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        let logged = self.view.session.as_ref().map_or(0, |s| s.log.len());
        ui.add_space(4.0);
        let r = ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            for (tab, name, hint) in Tab::ALL {
                let (name, hint) = (name.tr(), hint.tr());
                if tab == Tab::Filter && !self.view.mavlink() {
                    continue;
                }
                let on = self.tab == tab;
                let name = if tab == Tab::Log && logged > 0 {
                    format!("{name} ({logged})")
                } else {
                    name.into()
                };
                let b = egui::Button::new(RichText::new(name).color(if on { t.accent } else { t.text_muted }))
                    .fill(if on { t.bg_panel } else { Color32::TRANSPARENT })
                    .stroke(Stroke::new(1.0, if on { t.border } else { Color32::TRANSPARENT }))
                    .corner_radius(egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 });
                if ui.add(b).on_hover_text(hint).clicked() {
                    self.tab = tab;
                }
            }
        });
        let y = r.response.rect.bottom();
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, t.border));
    }

    fn nodes_tab(&mut self, ui: &mut Ui, nodes: &[CanNode]) {
        let mut acts = Vec::new();
        let connected = self.view.connected();
        let sel = nodes.iter().find(|n| Some(n.id) == self.selected);
        let (busy, updating) = (self.job.busy(), self.updating());
        toolbar(ui, |ui| {
            let id = sel.map_or(0, |n| n.id);
            let on = connected && sel.is_some() && !busy;
            if button(ui, tr!("Parameters"), Look::Plain, on, tr!("Read and edit the selected node's parameters")) {
                acts.push(Act::Params(id));
            }
            let hint = tr!("Restart the selected node");
            let confirm = ("canRestart", self.view.epoch, id);
            if ask_as(
                ui,
                "canRestart",
                confirm,
                tr!("Restart"),
                tr!("Restart it?"),
                Look::Danger,
                (!on).then_some(hint),
                hint,
            ) {
                acts.push(Act::Restart(id));
            }
            ui.separator();
            let on = on && !updating;
            if button(
                ui,
                tr!("Update from file…"),
                Look::Plain,
                on,
                tr!("Update the selected node from a .bin or .apj file"),
            ) {
                acts.push(Act::File(id));
            }
            let on = on && sel.is_some_and(|n| n.name.is_some());
            if button(
                ui,
                tr!("Update"),
                Look::Plain,
                on,
                tr!("Update the selected node with its latest published firmware"),
            ) {
                acts.push(Act::Online(id, false));
            }
            if button(
                ui,
                tr!("Update beta"),
                Look::Plain,
                on,
                tr!("Update the selected node with its latest published beta"),
            ) {
                acts.push(Act::Online(id, true));
            }
            let more = tr!("Right-click a node for more");
            look::push_right(ui, look::text_width(ui, more));
            ui.weak(more);
        });
        if nodes.is_empty() {
            look::nothing(
                ui,
                if connected {
                    tr!("No nodes heard yet.")
                } else {
                    tr!("Connect to see the nodes on the bus.")
                },
            );
        } else {
            self.table(ui, nodes, busy || updating, &mut acts);
        }
        for a in acts {
            self.act(&ui.ctx().clone(), a);
        }
    }

    fn table(&self, ui: &mut Ui, nodes: &[CanNode], busy: bool, acts: &mut Vec<Act>) {
        let t = theme::of(ui.ctx());
        let heads = vec![
            head_right(tr!("node id" => "ID"), Column::exact(28.0)),
            head(tr!("Name"), Column::auto().at_least(150.0)),
            head(tr!("DroneCAN node mode" => "Mode"), Column::auto().at_least(74.0)),
            head(tr!("DroneCAN node health" => "Health"), Column::exact(56.0)),
            head_right(tr!("Uptime"), Column::exact(64.0)),
            head(tr!("hardware version" => "HW"), Column::exact(32.0)),
            head(tr!("software version" => "SW"), Column::auto().at_least(90.0)),
            head(tr!("software CRC" => "SW CRC"), Column::exact(120.0)),
            head_right(tr!("Vendor"), Column::exact(48.0)),
            head(tr!("Unique id"), Column::exact(180.0).clip(true)),
            head(tr!("Update"), Column::auto().at_least(60.0)),
        ];
        look::table(ui, "dronecan nodes", heads, nodes.len(), true, |mut row| {
            let Some(n) = nodes.get(row.index()) else { return };
            let color = if n.online { t.text } else { t.text_muted };
            let plain = |s: String| RichText::new(s).color(color);
            row.set_selected(self.selected == Some(n.id));
            look::cell_right(&mut row, plain(n.id.to_string()));
            look::cell(
                &mut row,
                n.name.as_ref().map_or(RichText::new(tr!("asking…")).color(t.text_muted), |s| plain(s.clone())),
            );
            let mode = text::mode(if n.online { n.mode } else { CanMode::Offline });
            let sub = if n.sub_mode > 0 { format!(" ({})", n.sub_mode) } else { String::new() };
            look::cell(&mut row, plain(format!("{mode}{sub}")));
            let health = look::tone(
                t,
                match n.health {
                    CanHealth::Ok => look::OK,
                    CanHealth::Warning => look::WARN,
                    CanHealth::Error | CanHealth::Critical => look::BAD,
                },
            );
            look::cell(&mut row, plain(text::health(n.health).into()).color(if n.online { health } else { color }));
            look::cell_right(&mut row, plain(text::uptime(n.uptime_sec)));
            let or_empty = |s: &Option<String>| plain(s.clone().unwrap_or_default());
            look::cell(&mut row, or_empty(&n.hw_version));
            look::cell(&mut row, or_empty(&n.sw_version));
            look::cell(&mut row, or_empty(&n.sw_crc).monospace());
            look::cell_right(&mut row, plain(if n.vendor_code == 0 { String::new() } else { n.vendor_code.to_string() }));
            let id = n.unique_id.clone().unwrap_or_default();
            row.col(|ui| {
                let r = ui.add(egui::Label::new(plain(id.clone()).monospace()).selectable(false).truncate());
                r.on_hover_text(id);
            });
            look::cell(&mut row, or_empty(&n.update_available).color(look::tone(t, look::OK)));
            let mut r = row.response();
            if !n.online {
                r = r.on_hover_text(tr!("Not heard for more than 3 s"));
            }
            if r.double_clicked() {
                acts.push(Act::Params(n.id));
            } else if r.clicked() || r.secondary_clicked() {
                acts.push(Act::Select(n.id));
            }
            Popup::context_menu(&r)
                .id(egui::Id::unique("dronecan node menu").with(n.id))
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    if let Some(a) = self.menu(ui, nodes, n, busy) {
                        acts.push(a);
                        ui.close();
                    }
                });
        });
    }

    fn menu(&self, ui: &mut Ui, nodes: &[CanNode], n: &CanNode, busy: bool) -> Option<Act> {
        let mut chosen = None;
        let mut item = |ui: &mut Ui, name: &str, on: bool, hint: &str, act: Act| {
            let r = ui.add_enabled(on, egui::Button::new(name));
            let r = if hint.is_empty() {
                r
            } else {
                r.on_hover_text(hint).on_disabled_hover_text(hint)
            };
            if r.clicked() {
                chosen = Some(act);
            }
        };
        ui.set_min_width(200.0);
        ui.weak(node_label(nodes, n.id));
        item(ui, tr!("Parameters"), true, "", Act::Params(n.id));
        ui.separator();
        item(ui, tr!("Update from file…"), !busy, "", Act::File(n.id));
        let named = !busy && n.name.is_some();
        item(ui, tr!("Update (latest published)"), named, "", Act::Online(n.id, false));
        item(ui, tr!("Update beta"), named, "", Act::Online(n.id, true));
        ui.separator();
        let free = self.view.passthrough.is_none();
        let hint = tr!("RTCM corrections sent to TCP 127.0.0.1:5791 go to the GPS on the bus (Here3)");
        let act = Act::Passthrough(CanPassthroughKind::Rtcm, n.id);
        item(ui, tr!("GPS: inject RTCM (TCP 5791)"), free, hint, act);
        let hint = tr!("u-center talks to this node's GPS through TCP 127.0.0.1:5792 (Here3+ / Here4, tunnel.Targetted)");
        let act = Act::Passthrough(CanPassthroughKind::GpsTunnel, n.id);
        item(ui, tr!("GPS: u-center tunnel (TCP 5792)"), free, hint, act);
        ui.separator();
        let id = ("canRestart menu", self.view.epoch, n.id);
        if ask_as(
            ui,
            "canRestart",
            id,
            tr!("Restart"),
            tr!("Restart it? Click again"),
            Look::Danger,
            None,
            tr!("Restart this node"),
        ) {
            chosen = Some(Act::Restart(n.id));
        }
        chosen
    }
}

fn any_armed(cx: &Cx) -> bool {
    cx.snapshot.is_some_and(|s| s.vehicles.iter().any(|v| v.armed))
}

#[cfg(test)]
pub(super) mod tests {
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2};
    use mcs_dronecan::fake::FakeNode;
    use mcs_dronecan::session::CanParamValue;
    use mcs_vehicle::hub::Hub;

    use super::super::dronecan_host::tests::{plug, until};
    use super::super::kit::NoParams;
    use super::*;
    use mcs_pages::Commands;
    use mcs_pages::messages::{Inbox, Messages};

    /// One frame of `add` at `time`: the texts drawn, and where.
    pub fn draw(ctx: &Context, time: f64, events: Vec<Event>, mut add: impl FnMut(&mut Ui)) -> Vec<(String, Rect)> {
        fn texts(s: &Shape, to: &mut Vec<(String, Rect)>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| texts(s, to)),
                Shape::Text(t) => to.push((t.galley.text().into(), t.galley.rect.translate(t.pos.to_vec2()))),
                _ => {}
            }
        }
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1500.0, 800.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| add(ui));
        out.textures_delta.clear();
        let mut found = Vec::new();
        out.shapes.iter().for_each(|s| texts(&s.shape, &mut found));
        found
    }

    /// The page on a fake bus, clicked as a user would.
    struct Bench {
        ctx: Context,
        page: DroneCan,
        node: FakeNode,
        commands: Commands,
        messages: Messages,
        time: f64,
    }

    impl Bench {
        fn new() -> Self {
            let ctx = Context::default();
            theme::set_fonts(&ctx);
            theme::apply(&ctx, theme::DEFAULT);
            let page = DroneCan::default();
            let node = plug(&page.host);
            let inbox = Inbox::default();
            let commands = Commands {
                hub: Arc::new(Hub::new(|_| {})),
                inbox: inbox.clone(),
                transfer: Default::default(),
            };
            let messages = Messages::new(inbox, &ctx);
            let mut b = Self {
                ctx,
                page,
                node,
                commands,
                messages,
                time: 0.0,
            };
            b.page.look();
            b.frame(vec![]);
            b
        }

        /// The texts drawn, and where.
        fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Rect)> {
            self.time += 0.5;
            let cx = Cx {
                vehicle: None,
                snapshot: None,
                commands: &self.commands,
                messages: &self.messages,
                params: &NoParams,
            };
            self.page.poll(&self.ctx, &cx);
            let page = &mut self.page;
            draw(&self.ctx, self.time, events, |ui| page.ui(ui, &cx))
        }

        fn sees(&mut self, text: &str) -> Option<Pos2> {
            let all = self.frame(vec![]);
            all.iter().find(|(t, _)| t == text).map(|(_, r)| r.center())
        }

        fn click(&mut self, text: &str) {
            let pos = self.sees(text).unwrap_or_else(|| panic!("no {text:?}"));
            self.click_at(pos, PointerButton::Primary);
        }

        fn click_at(&mut self, pos: Pos2, button: PointerButton) {
            self.frame(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let modifiers = Modifiers::NONE;
                self.frame(vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }]);
            }
        }

        fn wait(&mut self, what: &str, mut ok: impl FnMut(&mut Self) -> bool) {
            until(what, || {
                self.page.looked = None;
                self.frame(vec![]);
                ok(self)
            });
        }

        fn restarts(&self) -> usize {
            self.node.log.lock().unwrap().restarts
        }
    }

    #[test]
    fn restarts_a_node_only_after_confirming() {
        let mut b = Bench::new();
        b.click("Restart");
        assert!(b.sees("Restart it?").is_none(), "no node selected");
        b.click("org.ardupilot.fake");
        assert_eq!(b.page.selected, Some(10));
        b.click("Restart");
        assert!(!b.page.job.busy() && b.restarts() == 0);
        b.click("Restart it?");
        b.wait("restarted", |b| b.restarts() == 1 && !b.page.job.busy());
        assert!(toast::texts(&b.ctx).contains(&"Node 10 restarting".into()));
    }

    #[test]
    fn the_menu_restarts_only_after_confirming_too() {
        let mut b = Bench::new();
        let at = b.sees("org.ardupilot.fake").unwrap();
        b.click_at(at, PointerButton::Secondary);
        assert!(b.sees("Update (latest published)").is_some());
        // The menu's, not the toolbar's: the last one drawn.
        let all = b.frame(vec![]);
        let last = all.iter().rfind(|(t, _)| t == "Restart").unwrap().1.center();
        b.click_at(last, PointerButton::Primary);
        assert!(!b.page.job.busy() && b.restarts() == 0);
        b.click("Restart it? Click again");
        b.wait("restarted", |b| b.restarts() == 1);
        assert!(b.sees("Update (latest published)").is_none(), "the menu closed");
    }

    #[test]
    fn updates_only_what_was_chosen_and_confirmed() {
        let mut b = Bench::new();
        let file = std::env::temp_dir().join(format!("mcs-dronecan-page-{}.bin", std::process::id()));
        std::fs::write(&file, [7u8; 1000]).unwrap();
        let pick = |b: &Bench| Pick {
            epoch: b.page.view.epoch,
            node: 10,
            label: "fw.bin".into(),
            image: Image::File(file.clone()),
        };
        b.page.pick = Some(pick(&b));
        assert!(b.sees("Update node 10 (10 · org.ardupilot.fake) with").is_some());
        // Another connection: the node of that number may be another device.
        b.page.host.stop();
        b.node = plug(&b.page.host);
        b.page.look();
        b.frame(vec![]);
        assert!(b.page.pick.is_none());

        b.page.pick = Some(pick(&b));
        // The nodes tab has an Update of its own, further down.
        b.click("Update");
        assert!(b.page.pick.is_some() && !b.page.job.busy());
        b.click("Update it?");
        b.wait("updated", |b| b.node.log.lock().unwrap().firmware.is_some());
        b.wait("the question goes", |b| b.page.pick.is_none());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_typed_value_is_written_and_a_reset_asks() {
        let mut b = Bench::new();
        b.page.act(&b.ctx.clone(), Act::Params(10));
        b.wait("read", |b| b.sees("GPS_TYPE").is_some());
        let row = b.sees("GPS_TYPE").unwrap();
        b.click_at(egui::pos2(380.0, row.y), PointerButton::Primary);
        b.frame(vec![Event::Text("7".into())]);
        b.click("⇪ Write (1)");
        let value = |b: &Bench| {
            let all = b.node.params.lock().unwrap();
            all.iter().find(|p| p.name == "GPS_TYPE").unwrap().value.clone()
        };
        b.wait("written", |b| value(b) == CanParamValue::Integer(7) && b.node.log.lock().unwrap().saved == 1);
        b.wait("said", |b| b.sees("⇪ Write").is_some());
        b.click("Reset to defaults");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(b.node.log.lock().unwrap().erased, 0);
        b.click("Erase them?");
        b.wait("erased", |b| b.node.log.lock().unwrap().erased == 1);
    }

    #[test]
    fn every_tab_draws() {
        let mut b = Bench::new();
        for (tab, name, _) in Tab::ALL {
            if tab == Tab::Log {
                // With how many messages came by now.
                let find = |b: &mut Bench| b.frame(vec![]).into_iter().find(|(t, _)| t.starts_with("Debug log ("));
                b.wait("a message logged", |b| find(b).is_some());
                let at = find(&mut b).unwrap().1.center();
                b.click_at(at, PointerButton::Primary);
            } else {
                b.click(name.tr());
            }
            assert_eq!(b.page.tab, tab);
            b.wait("drawn", |b| match tab {
                Tab::Inspector => b.sees("uavcan.protocol.NodeStatus").is_some(),
                Tab::Log => b.sees("hello").is_some(),
                Tab::Filter => b.sees("Forward ticked only").is_some(),
                _ => true,
            });
        }
        // Gone by itself: what it was stays, with why.
        b.page.host.stop();
        b.page.look();
        assert!(b.sees("Not connected: pick how MCS reaches the CAN bus and Connect.").is_some());
        assert!(b.page.tab == Tab::Filter && b.sees("The filter is for MAVLink CAN connections.").is_some());
    }
}
