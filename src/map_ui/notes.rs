//! What a map must say of its pictures (src/panels/map/baseMap.tsx, cachedOnly.ts): the chart's
//! edition, a loop's age with its player, and what comes only from the cache now. On the map, not
//! in its Layers panel: an expired chart or old radar is a caution the pilot must see.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Button, Color32, CornerRadius, Frame, Margin, Rect, RichText, Slider, Stroke, Ui, vec2};
use mcs_map::frame_loop::{LoopSource, civil_from_days};
use mcs_map::terrain_source::{TerrainDataset, TerrainUse};
use mcs_map::tiles::{CUSTOM_PREFIX, ChartStatus, TilePolicy};
use mcs_net::{GroupSetting, NetOverview, NetStatus, NetworkState, ServiceGroup};

use super::loops::{Advice, Feed, Loops, advice, zulu};
use super::overlays::{self, Overlay, What};
use super::sources::{self, MapType};
use crate::net_ui::{self, Polled};
use crate::tiles::TileSource;
use crate::{data_dir, theme};

/// What the notes are made from, one for all maps; asked for only while a map needs it.
#[derive(Default)]
pub struct Facts {
    chart: Polled<Option<ChartStatus>>,
    /// `net_ui::back_online` when the chart was asked about; and when to ask once more.
    online: u64,
    again: Option<Instant>,
    network: Polled<NetOverview>,
    of: Option<u64>,
}

impl Facts {
    fn chart(&mut self, ctx: &egui::Context, source: &Arc<dyn TileSource>) -> Option<ChartStatus> {
        let online = net_ui::back_online();
        if std::mem::replace(&mut self.online, online) != online {
            // The maps load the chart again: they get a moment for it.
            self.again = Some(Instant::now() + Duration::from_secs(3));
        }
        if self.again.is_some_and(|t| t <= Instant::now()) {
            self.again = None;
            self.chart.stale();
        }
        let source = source.clone();
        self.chart.get(ctx, Duration::from_secs(10), move || source.chart_status())?
    }

    /// It changes only with the settings.
    fn network(&mut self, ctx: &egui::Context) -> Option<NetOverview> {
        if self.of.replace(net_ui::changes()) != Some(net_ui::changes()) {
            self.network.stale();
        }
        self.network.get(ctx, Duration::from_secs(3600), mcs_net::overview)
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn online() -> bool {
    net_ui::status().is_none_or(|s| s.state != NetworkState::Off)
}

/// The notes under a map's tools, one under the other.
pub fn ui(ui: &mut Ui, source: &Arc<dyn TileSource>, facts: &mut Facts, loops: &mut Loops, map: Option<&MapType>, over: Option<&Overlay>) {
    let chart = map.is_some_and(|t| t.id == sources::SECTIONAL) || over.is_some_and(|o| o.id == overlays::SECTIONAL);
    if chart && let Some(s) = facts.chart(ui.ctx(), source) {
        line(ui, &chart_advice(&s));
    }
    if let Some(o) = over
        && let What::Loop(_) = &o.what
        && let Some(feed) = loops.get(o)
    {
        line(ui, &advice(o, feed, now_ms(), online()));
        player(ui, o, feed);
        ui.ctx().request_repaint_after(Duration::from_secs(15));
    }
}

fn back(ui: &Ui) -> Frame {
    let t = theme::of(ui.ctx());
    let frame = Frame::new().fill(t.bg_panel.gamma_multiply(0.92)).stroke(Stroke::new(1.0, t.border));
    frame.corner_radius(CornerRadius::same(3))
}

fn line(ui: &mut Ui, a: &Advice) {
    // One caution color in all themes: it lies on the map.
    const CAUTION: Color32 = Color32::from_rgb(0xff, 0xb0, 0x20);
    let mut frame = back(ui).inner_margin(Margin::symmetric(7, 2));
    let mut text = RichText::new(&a.text).size(11.0).color(theme::of(ui.ctx()).text_muted);
    if a.caution {
        frame = frame.fill(Color32::from_rgb(56, 42, 10)).stroke(Stroke::new(1.0, CAUTION));
        text = text.color(CAUTION).font(theme::semibold(11.0));
    }
    let r = frame.show(ui, |ui| ui.add(egui::Label::new(text).extend().selectable(false)));
    r.response.on_hover_text(&a.detail);
}

/// Play / pause and the frame's slider. Of fixed sizes: the time shown never moves the rest.
fn player(ui: &mut Ui, o: &Overlay, feed: &mut Feed) {
    let n = feed.frames.len();
    let i = feed.shown();
    let hint = match feed.frames.get(i).zip(feed.frames.last()) {
        None => tr!("No frames yet").to_string(),
        Some((t, last)) => {
            let (name, time) = (&o.label, zulu(*t));
            match (last - t + 30) / 60 {
                0 => tr!("{name} as of {time} (the latest frame)", name, time),
                m => tr!(
                    "{name} as of {time}, {n} minute before the latest frame" | "{name} as of {time}, {n} minutes before the latest frame" % m,
                    name,
                    time
                ),
            }
        }
    };
    back(ui).inner_margin(Margin::symmetric(6, 2)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (icon, about) = if feed.playing {
                ("⏸", tr!("Pause the loop").to_string())
            } else {
                (
                    "▶",
                    tr!("Play the last {n} frame of {name}" | "Play the last {n} frames of {name}" % n, name = o.label),
                )
            };
            let button = Button::new(icon).min_size(vec2(28.0, 20.0));
            if ui.add_enabled(n > 1, button).on_hover_text(about).clicked() {
                feed.play(!feed.playing);
                ui.ctx().request_repaint();
            }
            ui.spacing_mut().slider_width = 120.0;
            let mut at = i;
            let slider = Slider::new(&mut at, 0..=n.saturating_sub(1).max(1)).show_value(false);
            if ui.add_enabled(n > 1, slider).on_hover_text(&hint).changed() {
                feed.pick(at);
            }
            let time = feed.frames.get(i).map_or("--:--Z".into(), |t| zulu(*t));
            let size = vec2(46.0, 18.0);
            ui.add_sized(size, egui::Label::new(RichText::new(time).size(12.0)).selectable(false))
                .on_hover_text(&hint);
        });
    });
}

fn day(days: i64, year: bool) -> String {
    const MONTHS: [Msg; 12] = [
        msg!("month, short" => "Jan"),
        msg!("month, short" => "Feb"),
        msg!("month, short" => "Mar"),
        msg!("month, short" => "Apr"),
        msg!("month, short" => "May"),
        msg!("month, short" => "Jun"),
        msg!("month, short" => "Jul"),
        msg!("month, short" => "Aug"),
        msg!("month, short" => "Sep"),
        msg!("month, short" => "Oct"),
        msg!("month, short" => "Nov"),
        msg!("month, short" => "Dec"),
    ];
    let (y, m, d) = civil_from_days(days);
    let month = MONTHS.get((m - 1).clamp(0, 11) as usize).map_or("", |m| m.tr());
    if year { format!("{d} {month} {y}") } else { format!("{d} {month}") }
}

/// The edition shown (the older of the one its tiles were fetched under and the one the FAA's
/// service has) and until when it is valid.
fn chart_advice(s: &ChartStatus) -> Advice {
    let edition_of = |d: i64| s.current_edition_day + (d - s.current_edition_day).div_euclid(s.cycle_days) * s.cycle_days;
    let shown = s.oldest_tile_day.map(edition_of).into_iter().chain(s.service_edition_day).min();
    let Some(shown) = shown else {
        return Advice {
            text: tr!("VFR chart: zoom in to see it").into(),
            detail: tr!("No chart tiles shown yet: zoom in to level 8 or closer over the US").into(),
            caution: false,
        };
    };
    let expires = shown + s.cycle_days;
    let detail = tr!(
        "Edition {edition}, valid to {validTo}. Current edition: {current}.",
        edition = day(shown, true),
        validTo = day(expires - 1, true),
        current = day(s.current_edition_day, true)
    );
    let text = match s.today - expires {
        ..0 => {
            return Advice {
                text: tr!(
                    "VFR chart {edition}, valid to {validToShort}",
                    edition = day(shown, true),
                    validToShort = day(expires - 1, false)
                ),
                detail,
                caution: false,
            };
        }
        0 => tr!("⚠ Caution: VFR chart expired today").into(),
        n => tr!("⚠ Caution: VFR chart is {n} day out of date" | "⚠ Caution: VFR chart is {n} days out of date" % n),
    };
    Advice {
        text,
        detail: format!("{detail} {}", tr!("Go online to load the current edition.")),
        caution: true,
    }
}

/// Bottom right, clear of the pictures' `credit`: whose data on this map can't be downloaded now.
pub fn cached_only(ui: &Ui, facts: &mut Facts, map: Option<&MapType>, over: Option<&Overlay>, right_bottom: egui::Pos2, credit: Option<Rect>) {
    let Some(status) = net_ui::status() else { return };
    let network = facts.network(ui.ctx());
    let rows = not_downloaded(&groups(map, over), &status, network.as_ref(), data_dir::stores().0.tile_policy());
    if rows.is_empty() {
        return;
    }
    let names: Vec<&str> = rows.iter().map(|r| &*r.0).collect();
    let t = theme::of(ui.ctx());
    let text = tr!("{names}: cached only", names = names.join(", "));
    let g = ui.painter().layout(text, egui::FontId::proportional(11.0), t.text_muted, 260.0);
    let mut r = Rect::from_min_max(right_bottom - g.size() - vec2(14.0, 4.0), right_bottom);
    if let Some(credit) = credit
        && r.left() < credit.right() + 4.0
        && r.bottom() > credit.top() - 3.0
    {
        r = r.translate(vec2(0.0, credit.top() - 3.0 - r.bottom()));
    }
    let edge = Stroke::new(1.0, t.border);
    ui.painter().rect(r, 3.0, t.bg_panel.gamma_multiply(0.92), edge, egui::StrokeKind::Inside);
    ui.painter().galley(r.min + vec2(7.0, 2.0), g, t.text_muted);
    let why: Vec<String> = rows.iter().map(|(name, why)| format!("{name}: {why}")).collect();
    let hint = format!("{}\n{}", tr!("Only what is already in the cache is shown for:"), why.join("\n"));
    ui.interact(r, ui.scope_id().with("cached only"), egui::Sense::hover()).on_hover_text(hint);
}

/// The groups the pictures download from, each once, and what to call one not known yet.
fn groups(map: Option<&MapType>, over: Option<&Overlay>) -> Vec<(ServiceGroup, String)> {
    let mut out: Vec<(ServiceGroup, String)> = Vec::new();
    let mut add = |g: ServiceGroup, name: &str| {
        if !out.iter().any(|(o, n)| *o == g && n == name) {
            out.push((g, name.into()));
        }
    };
    let of_layer = |l: &str| match mcs_map::tiles::layer(l) {
        Some(l) => Some(l.service.info().group),
        None => l.starts_with(CUSTOM_PREFIX).then_some(ServiceGroup::UserServers),
    };
    if let Some(t) = map {
        t.layers.iter().filter_map(|l| of_layer(&l.name)).for_each(|g| add(g, &t.source));
    }
    let Some(o) = over else { return out };
    match &o.what {
        What::Tiles(l) => of_layer(&l.name).into_iter().for_each(|g| add(g, &o.label)),
        What::Loop(l) => {
            let g = match l.source {
                LoopSource::Iem => ServiceGroup::Iem,
                LoopSource::Noaa => ServiceGroup::Noaa,
                LoopSource::Custom { .. } => ServiceGroup::UserServers,
            };
            add(g, &o.label);
        }
        What::Terrain => {
            let (first, second) = data_dir::terrain_settings().order(TerrainUse::Maps);
            for d in std::iter::once(first).chain(second) {
                match d {
                    TerrainDataset::Srtm => add(ServiceGroup::ArduPilotTerrain, "SRTM (ArduPilot)"),
                    TerrainDataset::TerrainTiles => add(ServiceGroup::AwsTerrain, "Terrain Tiles (AWS)"),
                }
            }
        }
    }
    out
}

fn not_downloaded(of: &[(ServiceGroup, String)], s: &NetStatus, o: Option<&NetOverview>, policy: TilePolicy) -> Vec<(String, &'static str)> {
    let off = |locked| {
        if locked {
            tr!("downloads are off by your organization's policy")
        } else {
            tr!("downloads are off (SETTINGS > Online services)")
        }
    };
    let mut out: Vec<(String, &str)> = Vec::new();
    for (g, name) in of {
        let row = o.and_then(|o| o.groups.iter().find(|r| r.group == *g));
        let mine = *g == ServiceGroup::UserServers;
        let why = match row {
            _ if s.state == NetworkState::Off => tr!("MCS is offline (the network button at the top)"),
            Some(r) if r.setting.value == GroupSetting::Off => off(r.setting.locked),
            // The user's servers are the user's own: still asked.
            Some(r) if s.state == NetworkState::MirrorsOnly && !mine && r.services.iter().all(|s| s.mirror.is_none()) => {
                tr!("Mirrors only, and it has no mirror (SETTINGS > Online services)")
            }
            _ if s.no_connection => tr!("no connection: the network seems down"),
            None if matches!(g, ServiceGroup::Google | ServiceGroup::Bing) && !policy.commercial_downloads => off(policy.locked_off),
            _ => continue,
        };
        let name = row.filter(|_| !mine).map_or(name.clone(), |r| r.label.into());
        if !out.iter().any(|(n, _)| *n == name) {
            out.push((name, why));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_which_chart_it_is() {
        let mut s = ChartStatus {
            oldest_tile_day: None,
            service_edition_day: None,
            current_edition_day: 20_000,
            cycle_days: 56,
            today: 20_010,
        };
        assert!(chart_advice(&s).text.contains("zoom in"));
        s.service_edition_day = Some(20_000);
        s.oldest_tile_day = Some(20_003);
        assert_eq!(chart_advice(&s).text, "VFR chart 4 Oct 2024, valid to 28 Nov");
        // One tile of the edition before: that is what is on screen.
        s.oldest_tile_day = Some(19_999);
        let a = chart_advice(&s);
        assert!(a.caution && a.text.contains("10 days out of date"), "{a:?}");
        s.today = 20_000;
        assert!(chart_advice(&s).text.ends_with("expired today"));
    }

    #[test]
    fn names_what_is_only_cached() {
        let all = overlays::offered(&[]);
        let types = sources::offered(&[], true, &[]);
        let g = groups(Some(&types[0]), Some(&all[1]));
        assert_eq!(
            g.iter().map(|g| g.0).collect::<Vec<_>>(),
            [ServiceGroup::Eox, ServiceGroup::Usgs, ServiceGroup::Iem]
        );
        let status = |state| NetStatus {
            state,
            no_connection: false,
            ..mcs_net::status()
        };
        let policy = TilePolicy {
            commercial_downloads: false,
            locked_off: false,
        };
        let names = |state, g: &[_]| not_downloaded(g, &status(state), None, policy).into_iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(names(NetworkState::Off, &g), ["Open (Sentinel-2, USGS)", "IEM Radar"]);
        assert!(names(NetworkState::Online, &g).is_empty());
        let google = groups(types.iter().find(|t| t.id == "google-hybrid"), None);
        assert_eq!(names(NetworkState::Online, &google), ["Google"]);
    }
}
