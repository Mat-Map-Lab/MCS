//! SETTINGS > Online services (src/system/OnlineServices.tsx): the network state, every outside
//! service MCS knows with its group's setting, its mirror and what was sent, the proxy and the
//! administrator's policy.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::BTreeMap;
use std::time::Duration;

use eframe::egui::{self, Align, Button, ComboBox, Frame, Layout, Margin, RichText, Stroke, TextEdit, Ui};
use mcs_net::{GroupRow, GroupSetting, NetOverview, ProxySource, Service, ServiceGroup, ServiceRow};

use super::param_docs::ParamDocs;
use super::tile_servers::TileServers;
use super::{Cx, Lent};
use crate::net_ui::{self, Polled, tag};
use crate::setup_screen::{Body, Level, note, section, status};
use crate::theme;

#[derive(Default)]
pub struct Online {
    overview: Polled<NetOverview>,
    /// `net_ui::changes` it was read after.
    as_of: u64,
    /// Mirrors being typed.
    mirrors: BTreeMap<Service, String>,
    /// A setting waiting for its terms to be accepted.
    notice: Option<(ServiceGroup, GroupSetting)>,
    docs: ParamDocs,
    servers: TileServers,
}

fn setting_name(s: GroupSetting) -> &'static str {
    match s {
        GroupSetting::On => tr!("a service's downloads" => "On"),
        GroupSetting::Ask => tr!("Ask first"),
        GroupSetting::Off => tr!("a service's downloads" => "Off"),
    }
}

fn is_commercial(g: ServiceGroup) -> bool {
    matches!(g, ServiceGroup::Google | ServiceGroup::Bing)
}

fn proxy_from(s: ProxySource) -> &'static str {
    match s {
        ProxySource::None => tr!("none (direct)"),
        ProxySource::Policy => tr!("your organization's policy"),
        ProxySource::Environment => tr!("the HTTPS_PROXY / HTTP_PROXY variables"),
        ProxySource::System => tr!("Windows (Settings > Network & internet > Proxy)"),
    }
}

const LOCKED: Msg = msg!("Set by your organization's policy");

impl Body<Lent> for Online {
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        note(
            ui,
            tr!(
                "What MCS may reach outside this PC: map tiles, weather radar, terrain, ArduPilot's parameter docs, simulators and firmware. Offline, maps and terrain come from what is already on this PC."
            ),
        );
        ui.add_space(8.0);
        net_ui::state_choice(ui);
        if std::mem::replace(&mut self.as_of, net_ui::changes()) != net_ui::changes() {
            self.overview.stale();
        }
        let overview = self.overview.get(ui.ctx(), Duration::from_secs(5), mcs_net::overview);
        ui.add_space(8.0);
        if let Some(s) = net_ui::status() {
            if s.no_connection {
                status(ui, Level::Warn, tr!("No connection: requests are failing (the network seems down)."));
            }
            if s.metered {
                note(ui, tr!("Metered connection: large downloads (simulators, firmware, radar loops) ask first."));
            }
            if !s.policy.is_empty() {
                note(ui, &tr!("Policy: {policy}", policy = s.policy.join(", ")));
            }
        }
        if let Some(o) = &overview {
            let proxy = o
                .proxy
                .as_ref()
                .map(|p| tr!("Proxy: {proxy} from {from}", proxy = p, from = proxy_from(o.proxy_source)));
            note(ui, proxy.as_deref().unwrap_or(tr!("Proxy: none")));
            if !o.mirror_hosts.is_empty() {
                note(ui, &tr!("Mirror hosts allowed: {mirrorHosts}", mirrorHosts = o.mirror_hosts.join(", ")));
            }
        }
        ui.add_space(20.0);
        section(ui, tr!("Services"), |ui| {
            note(
                ui,
                tr!(
                    "Ask first asks the first time a service is needed (allow it, or just until MCS closes). A mirror is your own copy of a service: its requests go there instead, with the same paths, Online and in Mirrors only. Counts are since MCS started."
                ),
            );
            ui.add_space(6.0);
            let Some(o) = &overview else {
                ui.weak(tr!("Loading…"));
                return;
            };
            for g in &o.groups {
                self.group(ui, g);
                ui.add_space(8.0);
            }
        });
        self.docs.ui(ui, cx, overview.as_ref());
    }
}

fn set(ui: &Ui, group: ServiceGroup, s: GroupSetting) {
    net_ui::change(ui.ctx(), move || mcs_net::config::set_group(group, s).map(drop));
}

impl Online {
    fn group(&mut self, ui: &mut Ui, g: &GroupRow) {
        let t = theme::of(ui.ctx());
        let card = Frame::new().fill(t.bg_panel).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0);
        card.inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.push_id(g.label, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(g.label).font(theme::bold(t.font_size)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.setting(ui, g));
                });
                if is_commercial(g.group) {
                    note(
                        ui,
                        tr!("Not offered to other programs: their cached tiles (from Mission Planner or MPDataFetcher) always show, and they are in the map menus only when the cache has them or downloading is on. Turning it on asks you to accept their terms."),
                    );
                }
                if let Some((_, to)) = self.notice.filter(|n| n.0 == g.group) {
                    self.terms(ui, g.group, to);
                }
                for s in &g.services {
                    ui.push_id(s.label, |ui| self.service(ui, s));
                }
                if g.group == ServiceGroup::UserServers {
                    ui.add_space(4.0);
                    self.servers.ui(ui);
                }
            });
        });
    }

    fn setting(&mut self, ui: &mut Ui, g: &GroupRow) {
        let t = theme::of(ui.ctx());
        let (now, locked) = (g.setting.value, g.setting.locked);
        if locked {
            ui.label("🔒").on_hover_text(LOCKED.tr());
        }
        ui.add_enabled_ui(!locked, |ui| {
            let mut text = RichText::new(setting_name(now));
            if now == GroupSetting::Off {
                text = text.color(t.danger_text);
            }
            let list = ComboBox::from_id_salt("setting").width(100.0).selected_text(text).show_ui(ui, |ui| {
                let all = [GroupSetting::On, GroupSetting::Ask, GroupSetting::Off];
                all.into_iter().find(|s| ui.selectable_label(*s == now, setting_name(*s)).clicked())
            });
            list.response.on_hover_text(if locked {
                LOCKED.tr().into()
            } else {
                tr!("Downloads from {service}", service = g.label)
            });
            if let Some(s) = list.inner.flatten().filter(|s| *s != now) {
                if is_commercial(g.group) && now == GroupSetting::Off {
                    self.notice = Some((g.group, s));
                } else {
                    self.notice = None;
                    set(ui, g.group, s);
                }
            }
        });
    }

    fn terms(&mut self, ui: &mut Ui, group: ServiceGroup, to: GroupSetting) {
        let t = theme::of(ui.ctx());
        let card = Frame::new().stroke(Stroke::new(1.0, t.warn)).corner_radius(4.0).inner_margin(8.0);
        card.show(ui, |ui| {
            ui.label(tr!(
                "Google and Microsoft offer their map imagery to other programs only through their own paid, keyed APIs. MCS would download from the tile servers their own maps use, as Mission Planner does; their terms of service do not allow that."
            ));
            ui.label(RichText::new(tr!("You are responsible for complying with Google's and Microsoft's terms.")).strong());
            ui.label(tr!("These downloads may also stop working at any time."));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(tr!("I understand, turn on")).clicked() {
                    self.notice = None;
                    set(ui, group, to);
                }
                if ui.button(tr!("Cancel")).clicked() {
                    self.notice = None;
                }
            });
        });
    }

    fn service(&mut self, ui: &mut Ui, s: &ServiceRow) {
        let t = theme::of(ui.ctx());
        let small = |s: &str| RichText::new(s.to_string()).size(11.0).color(t.text_muted);
        ui.add_space(4.0);
        let can_mirror = !s.hosts.is_empty();
        let open = can_mirror && (s.mirror.is_some() || self.mirrors.contains_key(&s.service));
        ui.horizontal(|ui| {
            ui.label(s.label);
            if s.reveals_location {
                tag(
                    ui,
                    tr!("tag: the service learns the location" => "location"),
                    tr!("Its requests show the provider where the map or vehicle is"),
                );
            }
            if s.large_download {
                tag(ui, tr!("tag: large downloads" => "large"), tr!("Asks first on a metered connection"));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if can_mirror && !open {
                    let hint = tr!("Send this service's requests to your own copy of it");
                    if ui.add(Button::new(tr!("Mirror…")).small()).on_hover_text(hint).clicked() {
                        self.mirrors.insert(s.service, String::new());
                    }
                }
                let mut counts = tr!("requests to a service" => "{n} sent", n = s.stats.requests);
                if s.stats.failed > 0 {
                    counts += &format!(" · {}", tr!("requests to a service" => "{n} failed", n = s.stats.failed));
                }
                if s.stats.refused > 0 {
                    counts += &format!(" · {}", tr!("requests to a service" => "{n} held back", n = s.stats.refused));
                }
                ui.label(small(&counts)).on_hover_text(tr!("Sent · failed · held back by MCS"));
            });
        });
        if can_mirror {
            ui.label(small(&s.hosts.join(", ")));
        }
        if open {
            self.mirror(ui, s);
        }
    }

    /// Its base address, or its own when empty.
    fn mirror(&mut self, ui: &mut Ui, s: &ServiceRow) {
        let saved = s.mirror.as_ref().map_or("", |m| &m.value);
        if s.mirror.as_ref().is_some_and(|m| m.locked) {
            ui.label(format!("🔒 {saved}")).on_hover_text(LOCKED.tr());
            return;
        }
        ui.horizontal(|ui| {
            let mut text = self.mirrors.get(&s.service).cloned().unwrap_or_else(|| saved.to_string());
            let edit = ui.add(
                TextEdit::singleline(&mut text)
                    .hint_text(tr!("Mirror (optional): https://…"))
                    .desired_width(360.0),
            );
            let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let save = ui.add_enabled(text.trim() != saved, Button::new(tr!("Save"))).clicked();
            if (save || entered) && text.trim() != saved {
                let (service, base) = (s.service, Some(text.trim().to_string()).filter(|b| !b.is_empty()));
                net_ui::change(ui.ctx(), move || mcs_net::config::set_mirror(service, base));
            }
            // Typed text stays until it is saved.
            if text.trim() == saved && !saved.is_empty() {
                self.mirrors.remove(&s.service);
            } else {
                self.mirrors.insert(s.service, text);
            }
        });
    }
}
