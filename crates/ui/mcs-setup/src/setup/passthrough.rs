//! VEHICLE > Passthrough (src/vehicle/Passthrough.tsx): a program on this PC (RFD900 tools,
//! u-center) reaches a device wired to one of the autopilot's serial ports, through the autopilot's
//! USB cable. Pick the port, its baud rate and a timeout; Start writes the SERIAL_PASS… parameters
//! and lets the COM port go; Finish connects again and puts the parameters back. For CAN devices it
//! leads to VEHICLE > DroneCAN. The work: passthrough_host.rs.
//! https://ardupilot.org/plane/docs/common-serial-passthrough.html

use mcs_ui::tr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{self, ComboBox, Context, RichText, Ui, vec2};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::serial_passthrough::PassthroughOptions;

use super::kit::{Look, ask_as, banner as colored, button, live};
use super::passthrough_host::{Host, Phase, Ports, Record, View, ports};
use crate::vehicle::kit::{self, Runner, Writes};
use mcs_pages::params::{self, number};
use mcs_pages::setup_screen::Cx;
use mcs_ui::job::Job;
use mcs_ui::theme;

/// SERIAL_PASSTIMO offered, s; 0: until the autopilot restarts. ArduPilot's -1 isn't offered.
const TIMEOUTS: [u8; 4] = [30, 60, 120, 0];
/// SERIALn_PROTOCOL of a board's second USB port as ArduPilot sets it up (SLCAN).
const SLCAN: f64 = 22.0;
/// SERIALn_BAUD while its docs aren't loaded: value, baud rate.
const BAUDS: [(f64, &str); 8] = [
    (9.0, "9600"),
    (19.0, "19200"),
    (38.0, "38400"),
    (57.0, "57600"),
    (115.0, "115200"),
    (230.0, "230400"),
    (460.0, "460800"),
    (921.0, "921600"),
];
/// The system is asked for its ports again this often while the page is open (a board plugged in).
const LOOK_AGAIN: Duration = Duration::from_secs(3);

/// ArduPilot before 4.7.4: after passthrough, the port the PC used (SERIAL_PASS1) still sends but
/// reads nothing until the autopilot restarts (ArduPilot issue 34935; fixed in 4.7.4-beta1,
/// "Serial passthrough restores UART state").
fn deaf_afterwards(version: (u8, u8, u8)) -> bool {
    version < (4, 7, 4)
}

#[derive(Default)]
pub struct Passthrough {
    host: Arc<Host>,
    reboot: Runner,
    choice: Choice,
    usb: Usb,
    /// Start, or the first checks of Finish: what it is called when it fails.
    asked: Job<()>,
    what: &'static str,
    /// The vehicle looked at for what an earlier passthrough left: its link and system id.
    looked: Option<(u64, u8)>,
    /// The restart the last passthrough needs was noted (once; the banner clears it).
    noted: bool,
}

struct Choice {
    port: Option<u32>,
    /// None: the port's own.
    baud: Option<f64>,
    timeout: u8,
    second: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            port: None,
            baud: None,
            timeout: 60,
            second: false,
        }
    }
}

/// The COM ports a passthrough can use.
#[derive(Default)]
struct Usb {
    job: Job<Ports>,
    known: Option<Ports>,
    /// When, and on which link.
    at: Option<(Instant, u64)>,
}

impl Usb {
    fn poll(&mut self, ctx: &Context, hub: &Arc<Hub>, link: u64) {
        if let Some(Ok(p)) = self.job.take() {
            self.known = Some(p);
        }
        if self.at.is_some_and(|(_, l)| l != link) {
            (self.at, self.known) = (None, None);
        }
        if !self.job.busy() && self.at.is_none_or(|(at, _)| at.elapsed() >= LOOK_AGAIN) {
            self.at = Some((Instant::now(), link));
            let hub = hub.clone();
            self.job.start(ctx, "passthrough-ports", move || Ok(ports(&hub)));
        }
    }
}

impl Passthrough {
    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, _ctx: &Context, cx: &Cx<'_>) {
        if let Some(Err(e)) = self.asked.take() {
            cx.params.problem(format!("{}: {e}", self.what));
        }
        let Some(s) = cx.snapshot else { return };
        // What an earlier passthrough left is told once per connection.
        let left = s.vehicles.iter().find(|v| v.connected && self.host.left_on(v.sysid));
        let now = left.map(|v| (s.link, v.sysid));
        if now.is_some() && now != self.looked {
            self.looked = now;
            if let Some((_, sysid)) = now {
                self.host.tell(&cx.commands.hub, sysid, &cx.commands.inbox);
            }
        }
    }

    fn run(&mut self, ui: &Ui, cx: &Cx<'_>, what: &'static str, work: impl FnOnce(&Host, &Hub) -> Result<(), String> + Send + 'static) {
        if self.asked.busy() {
            return;
        }
        // What was just left behind here isn't news.
        self.looked = cx.vehicle.map(|v| (cx.p.link, v.sysid));
        let (host, hub) = (self.host.clone(), cx.commands.hub.clone());
        self.what = what;
        self.asked.start(ui.ctx(), "passthrough", move || work(&host, &hub));
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let view = self.host.view(&cx.commands.hub);
        // PX4 has none; what an ArduPilot vehicle still has changed is shown all the same.
        if view.phase == Phase::Idle && kit::px4_note(ui, cx, tr!("Serial passthrough")) {
            return;
        }
        match view.reboot {
            Some(sysid) if !self.noted => cx.params.note_reboot(sysid, tr!("The port's own baud rate")),
            _ => {}
        }
        self.noted = view.reboot.is_some();
        // Seconds count down, and the ports are looked for again.
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        let note = tr!("The parameters are changed on Start and put back on Finish.");
        kit::bar(ui, cx, tr!("serial ports"), Writes::Else(note), |_| {});
        kit::scroll(ui, |ui| {
            self.reboot.banner(ui, cx);
            match &view.record {
                Some(r) if !matches!(view.phase, Phase::Idle | Phase::Starting) => self.running(ui, cx, &view, r),
                _ => self.start(ui, cx, view.phase == Phase::Starting),
            }
            can(ui, cx);
        });
    }

    fn start(&mut self, ui: &mut Ui, cx: &Cx<'_>, starting: bool) {
        let p = cx.p;
        self.usb.poll(ui.ctx(), &cx.commands.hub, p.link);
        let value = |n: &str| p.param(n).map(|x| x.value);
        let named = |n: &str| {
            let v = value(n)?;
            let known = p.meta(n).and_then(|m| m.values.iter().find(|x| x.0 == v));
            Some(known.map_or_else(|| number(v, true), |x| x.1.clone()))
        };
        // SERIAL0 is the USB port itself.
        let nth = |x: &params::Param| -> Option<u32> { x.name.strip_prefix("SERIAL")?.strip_suffix("_PROTOCOL")?.parse().ok() };
        let mut all: Vec<u32> = p.list.params.iter().filter_map(nth).filter(|n| *n > 0).collect();
        all.retain(|n| value(&format!("SERIAL{n}_PROTOCOL")).is_some());
        all.sort_unstable();
        // ArduPilot sets the second USB port up as SLCAN, on the board's last such port.
        let usb = self.usb.known.clone();
        let second_com = usb.as_ref().and_then(|u| u.second.clone());
        let slcan = |n: &&u32| value(&format!("SERIAL{n}_PROTOCOL")) == Some(SLCAN);
        let second_port = second_com.as_ref().and_then(|_| all.iter().rev().find(slcan)).copied();
        let c = &mut self.choice;
        let second = second_port.filter(|_| c.second);
        let offered: Vec<u32> = all.into_iter().filter(|n| Some(*n) != second).collect();
        let chosen = c.port.filter(|n| offered.contains(n));
        let baud_name = format!("SERIAL{}_BAUD", chosen.unwrap_or(1));
        let rate = c.baud.or_else(|| chosen.and_then(|_| value(&baud_name)));
        let documented = p.meta(&baud_name).map(|m| m.values.iter().filter(|v| v.0 > 0.0));
        let mut rates: Vec<(f64, String)> = documented.map_or_else(Vec::new, |d| d.cloned().collect());
        if rates.is_empty() {
            rates = BAUDS.map(|(v, l)| (v, l.to_string())).into();
        }

        let v = live(cx);
        let main = usb.as_ref().map(|u| &u.main);
        let why = if v.is_none() {
            Some(tr!("Connect the vehicle first"))
        } else if p.armed() {
            Some(tr!("Disarm first"))
        } else {
            match main {
                None => Some(tr!("Looking for the autopilot's USB port…")),
                Some(Err(e)) => Some(e.as_str()),
                Some(Ok(_)) if !p.editable() => Some(tr!("Refresh Params first: the ports are listed from the vehicle's parameters")),
                Some(Ok(_)) if chosen.is_none() => Some(tr!("Pick the port the device is on")),
                Some(Ok(_)) if rate.is_none() => Some(tr!("Pick the device's baud rate")),
                Some(Ok(_)) => None,
            }
        };
        let main_com = main.and_then(|m| m.as_ref().ok()).cloned().unwrap_or_default();
        let com = second.and(second_com.clone()).unwrap_or(main_com);

        let title = tr!("Serial device: telemetry radio, GPS…");
        let mut go = false;
        kit::section(ui, title, |ui| {
            let t = theme::of(ui.ctx());
            kit::help(
                ui,
                tr!(
                    "A program on this PC (RFD900 tools, u-center) talks to a device on one of the autopilot's serial ports, through the autopilot's USB cable. MCS sets the parameters, lets the COM port go and tells you when to open it in the program. Finish connects MCS again and puts the parameters back."
                ),
            );
            ui.spacing_mut().interact_size.y = 26.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                ui.colored_label(t.text_muted, tr!("The device is on"));
                let of = |n: u32| {
                    let parts = [
                        Some(format!("SERIAL{n}")),
                        named(&format!("SERIAL{n}_PROTOCOL")),
                        named(&format!("SERIAL{n}_BAUD")),
                    ];
                    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
                };
                ui.add_enabled_ui(!offered.is_empty() && !starting, |ui| {
                    let shown = chosen.map_or(tr!("Pick a port").to_string(), of);
                    let list = ComboBox::from_id_salt("passthrough port").width(260.0).truncate().selected_text(shown);
                    list.show_ui(ui, |ui| {
                        for n in &offered {
                            if ui.selectable_label(chosen == Some(*n), of(*n)).clicked() {
                                (c.port, c.baud) = (Some(*n), None);
                            }
                        }
                    });
                });
                super::kit::wrap(ui, 230.0);
                ui.add_space(8.0);
                let hint = tr!("The device's own rate. Set the same one in the program: the autopilot passes it on to the device.");
                ui.colored_label(t.text_muted, tr!("Baud rate")).on_hover_text(hint);
                ui.add_enabled_ui(chosen.is_some() && !starting, |ui| {
                    let name = |v: f64| rates.iter().find(|r| r.0 == v).map_or_else(|| number(v, true), |r| r.1.clone());
                    let shown = rate.map_or(String::new(), name);
                    let list = ComboBox::from_id_salt("passthrough baud").width(110.0).selected_text(shown).height(400.0);
                    let r = list.show_ui(ui, |ui| {
                        for (v, label) in &rates {
                            if ui.selectable_label(rate == Some(*v), label).clicked() {
                                c.baud = Some(*v);
                            }
                        }
                    });
                    r.response.on_hover_text(hint);
                });
                super::kit::wrap(ui, 330.0);
                ui.add_space(8.0);
                let hint = tr!("The autopilot ends passthrough by itself when the program has sent nothing for this long (SERIAL_PASSTIMO)");
                ui.colored_label(t.text_muted, tr!("Ends after")).on_hover_text(hint);
                let name = |s: u8| match s {
                    0 => tr!("the autopilot restarts").to_string(),
                    s => tr!("{s} s without data from the program", s),
                };
                ui.add_enabled_ui(!starting, |ui| {
                    let list = ComboBox::from_id_salt("passthrough timeout").width(250.0).selected_text(name(c.timeout));
                    let r = list.show_ui(ui, |ui| {
                        for s in TIMEOUTS {
                            ui.selectable_value(&mut c.timeout, s, name(s));
                        }
                    });
                    r.response.on_hover_text(hint);
                });
            });
            ui.add_space(4.0);
            if let (Some(n), Some(com)) = (second_port, &second_com) {
                let text = tr!("Use the board's second USB port ({secondCom}): MCS stays connected", secondCom = com);
                let r = ui.add_enabled(!starting, egui::Checkbox::new(&mut c.second, text));
                r.on_hover_text(tr!("Set up by ArduPilot as SERIAL{secondPort}", secondPort = n));
                ui.add_space(4.0);
            }
            let version = v.filter(|v| v.firmware != Firmware::Px4 && second.is_none());
            let version = version.and_then(|v| v.firmware_version.as_ref()).filter(|f| deaf_afterwards(f.triple()));
            if let Some(f) = version {
                kit::banner(ui, |ui| {
                    let mut text = tr!(
                        "ArduPilot {version} (before 4.7.4) stops reading its USB port after passthrough until it restarts. Be ready to unplug USB and the battery afterwards; Finish then puts the settings back.",
                        version = f.number()
                    );
                    if second_port.is_some() {
                        text += " ";
                        text += tr!("Or tick the board's second USB port: MCS stays connected on this one.");
                    }
                    ui.label(text);
                });
            }
            ui.horizontal_wrapped(|ui| {
                let hint = if second.is_some() {
                    tr!("Passthrough on {com}", com)
                } else {
                    tr!("MCS disconnects and leaves {com} to the other program", com)
                };
                let busy = starting || self.asked.busy();
                let label = if starting { tr!("Starting…") } else { tr!("Start passthrough") };
                let id = (v.map(|v| v.sysid), p.link, chosen, second);
                let off = why.or(busy.then_some(""));
                go = ask_as(ui, "serialPassthrough", id, label, tr!("Hand the port over?"), Look::Primary, off, &hint);
                if let Some(why) = why {
                    ui.weak(why);
                }
            });
        });
        // Whole numbers from the vehicle's own list: they fit.
        let whole = |n: u32| u8::try_from(n).ok();
        if go && let (Some(v), Some(port), Some(rate)) = (v, chosen.and_then(whole), rate) {
            let options = PassthroughOptions {
                sysid: v.sysid,
                port,
                baud: rate as u32,
                timeout_s: self.choice.timeout,
                second_usb: second.and_then(whole),
            };
            self.run(ui, cx, tr!("Passthrough"), move |host, hub| host.start(hub, &options));
        }
    }

    fn running(&mut self, ui: &mut Ui, cx: &Cx<'_>, view: &View, r: &Record) {
        let t = theme::of(ui.ctx());
        let heard = live(cx).is_some_and(|v| v.sysid == r.sysid);
        let (ready, leftover) = (view.phase == Phase::Ready, view.phase == Phase::Leftover);
        let on = ready && !view.timed_out;
        let com = &r.com;
        let (mut finish, mut forget) = (false, false);
        kit::section(ui, &tr!("Passthrough to SERIAL{port}", port = r.port), |ui| {
            let color = match (leftover, on) {
                (true, _) => t.warn,
                (_, true) => t.accent,
                _ => t.border,
            };
            let head = match view.phase {
                Phase::Ready if view.timed_out => {
                    tr!(
                        "Passthrough has ended by itself ({timeoutS} s without data). Finish puts the settings back.",
                        timeoutS = r.timeout_s
                    )
                }
                Phase::Ready => tr!("Ready: open {com} in your program", com),
                Phase::Waiting if view.wait_s > 0 => {
                    tr!("Waiting for the autopilot to end passthrough: {n} s" | "Waiting for the autopilot to end passthrough: {n} s" % view.wait_s)
                }
                Phase::Waiting | Phase::Reconnecting => tr!("Connecting to the vehicle again…").into(),
                Phase::Restoring => tr!("Putting the settings back…").into(),
                _ => tr!("An earlier passthrough's settings are still on the vehicle").into(),
            };
            colored(ui, color, |ui| {
                let text = RichText::new(head);
                ui.label(if on { text.color(t.accent).font(theme::bold(t.font_size)) } else { text })
            });
            ui.add_space(6.0);
            if on {
                for line in advice(view, r) {
                    bullet(ui, &line);
                }
                ui.add_space(6.0);
            }
            if leftover {
                let text = if heard {
                    tr!("Vehicle {sysid} is connected: put them back now.", sysid = r.sysid)
                } else if r.second_usb {
                    tr!("Connect vehicle {sysid}, then put them back.", sysid = r.sysid)
                } else {
                    tr!(
                        "MCS waits until passthrough has surely ended, connects to vehicle {sysid} on {com} and puts them back. Or connect it yourself first.",
                        sysid = r.sysid,
                        com
                    )
                };
                kit::help(ui, &text);
            }
            if let Some(e) = &view.error {
                ui.add(egui::Label::new(RichText::new(e).color(t.danger_text)).wrap());
                ui.add_space(4.0);
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 26.0;
                let busy = self.asked.busy();
                let working = !ready && !leftover;
                let off = (working || busy || (leftover && r.second_usb && !heard)).then_some("");
                let label = if leftover { tr!("Put the settings back") } else { tr!("Finish") };
                finish = button(ui, label, Look::Primary, off, "");
                if leftover {
                    let hint = tr!("MCS forgets the old values listed below and changes nothing on the vehicle");
                    let off = busy.then_some(hint);
                    let label = tr!("Leave them as they are");
                    forget = ask_as(ui, "passthroughKeep", r.sysid, label, tr!("Forget the old values?"), Look::Plain, off, hint);
                }
            });
            ui.add_space(4.0);
            kit::heading(ui, tr!("Changed for the passthrough"));
            for c in &r.changes {
                bullet(ui, &format!("{}: {} → {}", c.name, number(c.was, true), number(c.set, true)));
            }
        });
        if finish {
            self.run(ui, cx, tr!("Finish passthrough"), |host, hub| host.finish(hub));
        } else if forget {
            self.run(ui, cx, tr!("Passthrough"), |host, _| host.forget());
        }
    }
}

/// What to know while the port is the other program's.
fn advice(view: &View, r: &Record) -> Vec<String> {
    let mut all = Vec::new();
    let (timeout, com) = (r.timeout_s, &r.com);
    let left = u32::from(timeout).saturating_sub(view.ready_s);
    all.push(match (timeout, left) {
        (0, _) => tr!("Passthrough lasts until the autopilot restarts: unplug its USB and battery before you press Finish.").into(),
        (_, 0) => tr!("The autopilot ends passthrough {timeoutS} s after the last data from the program. If the program gets no answer, it has ended: press Finish and start again.", timeoutS = timeout),
        _ => tr!("Not used yet? The autopilot ends passthrough {timeoutS} s after the last data from the program ({left} s from now at the earliest).", timeoutS = timeout, left),
    });
    all.push(tr!("Use the device's own baud rate in the program: the autopilot passes it on.").into());
    if !r.second_usb {
        all.push(tr!("Don't connect MCS to {com} meanwhile: its messages would go to the device.", com));
    }
    all.push(tr!("Done? Close the port in the program, then press Finish.").into());
    all
}

fn bullet(ui: &mut Ui, text: &str) {
    marked(ui, "•", text);
}

fn marked(ui: &mut Ui, mark: &str, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let width = 14.0;
        let galley = ui
            .painter()
            .layout_no_wrap(mark.into(), egui::TextStyle::Body.resolve(ui.style()), ui.visuals().text_color());
        let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y), egui::Sense::hover());
        ui.painter().galley(rect.min, galley, ui.visuals().text_color());
        let width = ui.available_width().min(900.0);
        ui.allocate_ui_with_layout(vec2(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.add(egui::Label::new(text).wrap());
        });
    });
}

fn can(ui: &mut Ui, cx: &mut Cx<'_>) {
    let mut open = false;
    let beside = |ui: &mut Ui| open = ui.button(tr!("Open DroneCAN")).clicked();
    kit::section_with(ui, tr!("CAN device: Here3, Here4…"), beside, |ui| {
        kit::help(ui, tr!("A GPS on the CAN bus is reached on the DroneCAN page. MCS stays connected."));
        let steps = [
            tr!("On the DroneCAN page pick MAVLink CAN1 (or CAN2) and Connect."),
            tr!("Right-click the GPS in the node list. Here3+ / Here4: \"GPS: u-center tunnel\". RTCM corrections for a Here3: \"GPS: inject RTCM\"."),
            tr!("In u-center add a network connection (TCP client) to 127.0.0.1:5792. RTCM corrections go to 127.0.0.1:5791."),
        ];
        for (n, text) in (1..).zip(steps) {
            marked(ui, &format!("{n}."), text);
        }
    });
    if open {
        cx.open = Some("dronecan");
    }
}

#[cfg(test)]
mod tests {
    use super::super::Page;
    use super::super::bench::Bench;
    use super::*;

    const LIST: &str = "SERIAL0_PROTOCOL 2\nSERIAL1_PROTOCOL 5\nSERIAL1_BAUD 230\nSERIAL2_PROTOCOL 2\nSERIAL2_BAUD 921\nSERIAL7_PROTOCOL 22\nSERIAL7_BAUD 115";

    fn record(second_usb: bool) -> String {
        format!(
            r#"{{"version":1,"sysid":1,"port":2,"com":"COM7","timeoutS":60,"secondUsb":{second_usb},"link":null,
            "changes":[{{"name":"SERIAL2_BAUD","was":230.0,"set":921.0,"ptype":6}}]}}"#
        )
    }

    /// The page as after a restart of MCS, with what the last run left.
    fn leftover(name: &str, second_usb: bool) -> (Bench, std::path::PathBuf) {
        let file = std::env::temp_dir().join(format!("mcs-passthrough-page-{name}-{}.json", std::process::id()));
        std::fs::write(&file, record(second_usb)).unwrap();
        let mut b = Bench::new(false, LIST);
        b.setup.passthrough.host = Arc::new(Host::at(Some(file.clone())));
        b.open(Page::Passthrough);
        (b, file)
    }

    #[test]
    fn which_versions_go_deaf() {
        let all = [(4, 6, 3), (4, 7, 3), (3, 9, 9), (4, 7, 4), (4, 8, 0), (5, 0, 0)];
        assert_eq!(all.map(deaf_afterwards), [true, true, true, false, false, false]);
    }

    #[test]
    fn lists_the_ports_and_asks_before_it_starts() {
        let mut b = Bench::new(false, LIST);
        b.open(Page::Passthrough);
        b.until(|b| b.shows("Pick the port the device is on"));
        b.click("Pick a port");
        assert!(b.shows("SERIAL1 · 5 · 230") && b.shows("SERIAL7 · 22 · 115") && !b.shows("SERIAL0"));
        b.click("SERIAL2 · 2 · 921");
        assert!(b.shows("921600"), "the port's own rate");
        b.click("Start passthrough");
        b.wait(100);
        assert!(b.shows("Hand the port over?") && b.world(|w| w.sets.is_empty()));
    }

    #[test]
    fn not_while_armed() {
        let mut b = Bench::new(false, LIST);
        b.world(|w| w.armed = true);
        b.until(|b| b.vehicle().is_some_and(|v| v.armed));
        b.open(Page::Passthrough);
        assert!(b.shows("Disarm first"));
        b.click("Start passthrough");
        assert!(!b.shows("Hand the port over?"));
    }

    #[test]
    fn puts_back_what_an_earlier_one_left() {
        let (mut b, file) = leftover("back", false);
        assert!(b.shows("An earlier passthrough's settings are still on the vehicle"));
        assert!(b.shows("SERIAL2_BAUD: 230 → 921") && b.shows("Vehicle 1 is connected: put them back now."));
        // The vehicle must answer a read: the fake has no SERIAL_PASS2 to read otherwise.
        b.world(|w| w.params.push(("SERIAL_PASS2".into(), -1.0, false)));
        b.click("Put the settings back");
        b.until(|b| b.shows("Start passthrough"));
        assert_eq!(b.world(|w| w.param("SERIAL2_BAUD")), Some(230.0));
        b.until(|b| b.shows("The port's own baud rate takes effect after the autopilot restarts."));
        assert!(!file.exists());
    }

    #[test]
    fn or_keeps_it() {
        let (mut b, file) = leftover("keep", true);
        b.click("Leave them as they are");
        b.wait(100);
        assert!(file.exists());
        b.click("Forget the old values?");
        b.until(|b| b.shows("Start passthrough"));
        assert!(!file.exists() && b.world(|w| w.sets.is_empty()));
    }

    #[test]
    fn says_what_to_do_meanwhile() {
        let mut r: Record = serde_json::from_str(&record(false)).unwrap();
        let mut v = View::default();
        assert!(advice(&v, &r)[0].contains("(60 s from now at the earliest)") && advice(&v, &r)[2].contains("COM7"));
        v.ready_s = 61;
        assert!(advice(&v, &r)[0].contains("press Finish and start again"));
        (r.timeout_s, r.second_usb) = (0, true);
        assert!(advice(&v, &r)[0].contains("until the autopilot restarts") && advice(&v, &r).len() == 3);
    }
}
