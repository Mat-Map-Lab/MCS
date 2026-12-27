//! VEHICLE > OSD, the logic (src/vehicle/osd.ts): ArduPilot's on-screen display, the overlay on the
//! FPV video. Which screens and items the vehicle has comes from its parameters (OSDn_<ITEM>_EN /
//! _X / _Y), so an item MCS doesn't know works too; what an item looks like in the preview is only
//! a rough sample. The rules are from ArduPilot's documentation: "wiki" below is
//! https://ardupilot.org/plane/docs/common-osd-overview.html, "MSP wiki"
//! https://ardupilot.org/plane/docs/common-msp-osd-overview-4.2.html, and "parameters"
//! https://ardupilot.org/plane/docs/parameters.html. They don't say how wide an item is.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::BTreeMap;

pub use crate::vehicle::status::Get;

/// The layout screens (wiki, "Screens and screen switching"). OSD5 / OSD6 are the parameter menus:
/// https://ardupilot.org/plane/docs/common-paramosd.html.
pub const SCREENS: std::ops::RangeInclusive<u8> = 1..=4;

/// OSD_TYPE / OSD_TYPE2 (parameters): MSP, where the goggles draw the items themselves.
const MSP: f64 = 3.0;
/// OSD_TYPE / OSD_TYPE2 (parameters): MSP DisplayPort, the only one with HD text resolutions.
const MSP_DISPLAYPORT: f64 = 5.0;
/// SERIALn_PROTOCOL (parameters) of an OSD fed by MSP telemetry: MSP, and DJI FPV.
const PORT_MSP: f64 = 32.0;
const PORT_DJI: f64 = 33.0;

/// Columns and rows of characters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub cols: i32,
    pub rows: i32,
}

/// OSDn_TXT_RES, by value (parameters).
const RESOLUTIONS: [Grid; 4] = [
    Grid { cols: 30, rows: 16 },
    Grid { cols: 50, rows: 18 },
    Grid { cols: 60, rows: 22 },
    Grid { cols: 53, rows: 20 },
];
/// Rows an analog NTSC picture shows of the 16; PAL shows all (wiki, "Panel items").
pub const NTSC_ROWS: i32 = 13;

fn is_type(get: Get<'_>, kind: f64) -> bool {
    ["OSD_TYPE", "OSD_TYPE2"].iter().any(|n| get(n) == Some(kind))
}

/// The characters a screen has: OSDn_TXT_RES, which counts only with an MSP DisplayPort OSD.
pub fn grid_of(screen: u8, get: Get<'_>) -> Grid {
    let set = get(&format!("OSD{screen}_TXT_RES")).filter(|_| is_type(get, MSP_DISPLAYPORT));
    let set = set.filter(|v| *v >= 0.0 && v.fract() == 0.0);
    set.and_then(|v| RESOLUTIONS.get(v as usize)).copied().unwrap_or(RESOLUTIONS[0])
}

impl Grid {
    /// Not drawn at all: its position isn't on the screen.
    pub fn is_off(self, i: &Item) -> bool {
        i.x < 0 || i.y < 0 || i.x >= self.cols || i.y >= self.rows
    }

    pub fn clamp(self, x: i32, y: i32) -> (i32, i32) {
        (x.clamp(0, self.cols - 1), y.clamp(0, self.rows - 1))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// ArduPilot's name of it: "ALTITUDE".
    pub id: String,
    pub on: bool,
    pub x: i32,
    pub y: i32,
}

/// `field`: EN, X or Y.
pub fn param(screen: u8, id: &str, field: &str) -> String {
    format!("OSD{screen}_{id}_{field}")
}

/// The items of one screen the vehicle has, in its list's order (none while the screen is off:
/// ArduPilot lists them only once OSDn_ENABLE is 1).
pub fn items<'a>(screen: u8, names: impl IntoIterator<Item = &'a str>, get: Get<'_>) -> Vec<Item> {
    let prefix = format!("OSD{screen}_");
    let item = |name: &'a str| {
        let id = name.strip_prefix(&prefix)?.strip_suffix("_EN").filter(|id| !id.is_empty())?;
        let at = |field| get(&param(screen, id, field)).map(|v| v.round() as i32);
        Some(Item {
            id: id.into(),
            on: get(name)? != 0.0,
            x: at("X")?,
            y: at("Y")?,
        })
    };
    names.into_iter().filter_map(item).collect()
}

/// Roughly what an item draws: its lines, and where its position is in them (most items start at
/// their position). That the horizon and the compass are centered on it isn't documented.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub lines: Vec<String>,
    pub dx: i32,
    pub dy: i32,
}

/// One line starting at the item's position. What each shows is from the wiki's "List of OSD Panels"
/// and the parameters; how it is written, and so how wide it is, is MCS's own guess.
fn sample_text(id: &str) -> Option<&'static str> {
    Some(match id {
        "ALTITUDE" => " 120m",
        "BAT_VOLT" => "▮16.2V",
        "RSSI" => "▂99",
        "CURRENT" => "12.5A",
        "BATUSED" => " 850mAh",
        "SATS" => "SAT14",
        "FLTMODE" => "FBWA",
        "MESSAGE" => "MESSAGES FROM THE AUTOPILOT",
        "GSPEED" => "G↑ 65k",
        "HOME" => "⌂↑ 350m",
        "HEADING" => "270°",
        "THROTTLE" => " 45%",
        "WIND" => "W↑ 12k",
        "ASPEED" | "ASPD1" => "A  68k",
        "ASPD2" => "A  67k",
        "VSPEED" => "↑2.5",
        "ESCTEMP" => " 45°",
        "ESCRPM" => "8.2kr",
        "ESCAMPS" => "12.0A",
        "GPSLAT" => "φ  41.8594300",
        "GPSLONG" => "λ -87.6086870",
        "ROLL" => "R 12°",
        "PITCH" => "P  3°",
        "TEMP" => " 25°",
        "HDOP" => "HD0.80",
        "WAYPOINT" => "WP 3↑ 420m",
        "XTRACK" => "X  2m",
        "DIST" => "D 12.4km",
        "FLTIME" => "T  8:42",
        "CLIMBEFF" => "↑E1.2m",
        "EFF" => "E 95mAh",
        "BTEMP" => " 26°",
        "ATEMP" => " 24°",
        "BAT2_VLT" => "▮16.1V",
        "BAT2USED" => " 420mAh",
        "CLK" => "◷14:30",
        "CRSSHAIR" => "-+-",
        "HOMEDIST" => "350m",
        "HOMEDIR" => "↑",
        "POWER" => "200W",
        "CELLVOLT" => "4.05V",
        "BATTBAR" => "[■■■■□□]",
        "ARMING" => "DISARMED",
        "PLUSCODE" => "86HJV99R+QG",
        "CALLSIGN" => "CALLSIGN",
        "CURRENT2" => " 3.2A",
        "VTX_PWR" => " 600mW",
        "TER_HGT" => "  95mT",
        "AVGCELLV" => "▮4.05V",
        "RESTVOLT" => "▮16.4V",
        "FENCE" => "F",
        "RNGF" => "R 12.4m",
        "ACRVOLT" => "▮4.10V",
        "RPM" => "1800rpm",
        "LINK_Q" | "RC_LQ" => "LQ99",
        "RC_PWR" => "100mW",
        "RSSIDBM" => "▂ -60dBm",
        "RC_SNR" => "SNR 10dB",
        "RC_ANT" => "ANT1",
        _ => return None,
    })
}

/// Rows of the sidebars without OSD_SB_V_EXT, and the columns between them without OSD_SB_H_OFS: a
/// guess, no document gives them. What the two parameters add is documented (parameters).
const SIDEBAR_ROWS: usize = 7;
const SIDEBAR_GAP: usize = 16;

pub fn sample(id: &str, get: Get<'_>) -> Sample {
    let of = |lines: &[&str], dx, dy| Sample {
        lines: lines.iter().map(|l| (*l).to_owned()).collect(),
        dx,
        dy,
    };
    match id {
        "HORIZON" => of(&["", "", "", "", "────+────", "", "", "", ""], -4, -4),
        "COMPASS" => of(&["W · N · E"], -4, 0),
        "STATS" => of(&["  MAX", "G  92k", " 24.1A", "  180m", "⌂ 1.2km", "D 14.0km"], 0, 0),
        "SIDEBARS" => {
            // A wrong value read from the vehicle must not ask for a huge preview.
            let more = |name: &str| get(name).unwrap_or(0.0).clamp(0.0, 60.0) as usize;
            // Longer "equally both above and below".
            let rows = SIDEBAR_ROWS + 2 * more("OSD_SB_V_EXT");
            let at = SIDEBAR_GAP + more("OSD_SB_H_OFS");
            let line = |i| match i == rows / 2 {
                true => format!("{:at$}◂120m", " 68k▸"),
                false => format!("{:at$}├", "    ┤"),
            };
            Sample {
                lines: (0..rows).map(line).collect(),
                dx: 0,
                dy: 0,
            }
        }
        _ => of(&[sample_text(id).unwrap_or(id)], 0, 0),
    }
}

impl Sample {
    /// Characters across and down.
    pub fn size(&self) -> (i32, i32) {
        let w = self.lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        (w.max(1) as i32, self.lines.len() as i32)
    }
}

/// Items documented "(MSP OSD only)" (parameters, OSDn_POWER_EN…; "MSPOSD only" in the wiki).
const MSP_ONLY: [&str; 7] = ["CRSSHAIR", "HOMEDIST", "HOMEDIR", "POWER", "CELLVOLT", "BATTBAR", "ARMING"];

/// Items an OSD drawing from plain MSP telemetry shows (MSP wiki, "OSD Panels Available with MSP
/// telemetry OSDs"), and STATS, which changes what the others show there.
const MSP_TELEMETRY: [&str; 29] = [
    "ALTITUDE", "ARMING", "ASPEED", "BAT_VOLT", "BATTBAR", "BATUSED", "CELLVOLT", "CLK", "CRSSHAIR", "CURRENT", "ESCTEMP", "FLTMODE", "GPSLAT", "GPSLONG",
    "GSPEED", "HEADING", "HOMEDIR", "HOMEDIST", "HORIZON", "MESSAGE", "PITCH", "POWER", "ROLL", "RSSI", "SATS", "SIDEBARS", "STATS", "VSPEED", "WIND",
];

fn has_port(get: Get<'_>, protocol: f64) -> bool {
    (0..=9).any(|n| get(&format!("SERIAL{n}_PROTOCOL")) == Some(protocol))
}

/// One of the vehicle's OSDs can draw this item. MSP telemetry also runs beside another OSD type,
/// for a serial port set to it (wiki, "Second OSD").
pub fn drawable(id: &str, get: Get<'_>) -> bool {
    !MSP_ONLY.contains(&id) || is_type(get, MSP) || has_port(get, PORT_MSP) || has_port(get, PORT_DJI)
}

/// What to know about an item where the only OSD is one drawing from plain MSP telemetry. DJI's own
/// protocol can show every item, each at its position (MSP wiki).
pub fn telemetry_note(id: &str, get: Get<'_>) -> Option<&'static str> {
    let others = ["OSD_TYPE", "OSD_TYPE2"].iter().any(|n| get(n).is_some_and(|v| v != 0.0 && v != MSP));
    if others || !has_port(get, PORT_MSP) || has_port(get, PORT_DJI) {
        return None;
    }
    match id {
        "ASPEED" => Some(tr!("MSP OSD: airspeed is shown at GSPEED's position, in its place")),
        "WIND" => Some(tr!("MSP OSD: wind is shown within MESSAGE")),
        _ => (!MSP_TELEMETRY.contains(&id)).then_some(tr!("Not shown by an OSD on a port set to MSP (32)")),
    }
}

/// Two OSDs of one type: the vehicle's pre-arm check refuses that (wiki, "Second OSD").
pub fn same_type_twice(get: Get<'_>) -> bool {
    get("OSD_TYPE").is_some_and(|v| v != 0.0 && get("OSD_TYPE2") == Some(v))
}

/// Items meant to have others drawn over them.
const BACKDROPS: [&str; 3] = ["HORIZON", "SIDEBARS", "CRSSHAIR"];

/// The shown items that use a character another one uses too, with the ids of those. As exact as
/// the samples are: an item's real width varies with its value.
pub fn overlaps(items: &[Item], get: Get<'_>) -> BTreeMap<String, Vec<String>> {
    let mut cells: BTreeMap<(i32, i32), Vec<&str>> = BTreeMap::new();
    for i in items {
        if !i.on || BACKDROPS.contains(&i.id.as_str()) || !drawable(&i.id, get) {
            continue;
        }
        let s = sample(&i.id, get);
        for (row, line) in (i.y + s.dy..).zip(&s.lines) {
            for (column, _) in (i.x + s.dx..).zip(line.chars()).filter(|(_, c)| *c != ' ') {
                cells.entry((row, column)).or_default().push(&i.id);
            }
        }
    }
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for ids in cells.values() {
        for a in ids {
            for b in ids.iter().filter(|b| *b != a) {
                let others = found.entry((*a).into()).or_default();
                if !others.iter().any(|o| o == b) {
                    others.push((*b).into());
                }
            }
        }
    }
    found
}

/// The writes that make the item `to.id` look like `to`: only what differs.
fn item_writes(screen: u8, now: &Item, to: &Item) -> Vec<(String, f64)> {
    // Positions first: an item turned on appears where it belongs.
    let all = [
        ("X", now.x != to.x, to.x),
        ("Y", now.y != to.y, to.y),
        ("EN", now.on != to.on, i32::from(to.on)),
    ];
    let differs = all.into_iter().filter(|a| a.1);
    differs.map(|(field, _, v)| (param(screen, &now.id, field), f64::from(v))).collect()
}

/// The writes that make `to` look like `from`: each item both screens have, only what differs.
pub fn copy_writes(from: u8, to: u8, names: &[&str], get: Get<'_>) -> Vec<(String, f64)> {
    let old = items(to, names.iter().copied(), get);
    let new = items(from, names.iter().copied(), get);
    let one = |i: &Item| old.iter().find(|o| o.id == i.id).map(|o| item_writes(to, o, i));
    new.iter().filter_map(one).flatten().collect()
}

/// The writes that put a screen's items (shown or not, position) back to their defaults, as the
/// vehicle reported them; one whose default isn't known stays as it is.
pub fn reset_writes(screen: u8, names: &[&str], get: Get<'_>, default: Get<'_>) -> Vec<(String, f64)> {
    let all = items(screen, names.iter().copied(), get);
    let one = |i: &Item| {
        let of = |field| default(&param(screen, &i.id, field));
        let to = Item {
            id: i.id.clone(),
            on: of("EN").map_or(i.on, |v| v != 0.0),
            x: of("X").map_or(i.x, |v| v.round() as i32),
            y: of("Y").map_or(i.y, |v| v.round() as i32),
        };
        item_writes(screen, i, &to)
    };
    all.iter().flat_map(one).collect()
}

/// The settings every screen shares, by section: the parameter and its label (parameters).
pub const SHARED: [(Msg, &[(&str, Msg)]); 3] = [
    (
        msg!("OSD settings section" => "Display"),
        &[
            ("OSD_UNITS", msg!("Units")),
            ("OSD_FONT", msg!("OSD font number" => "Font")),
            ("OSD_H_OFFSET", msg!("Horizontal offset")),
            ("OSD_V_OFFSET", msg!("Vertical offset")),
            ("OSD_MSG_TIME", msg!("Message time")),
            ("OSD_CELL_COUNT", msg!("Battery cells")),
            ("OSD_SB_H_OFS", msg!("Sidebar spacing")),
            ("OSD_SB_V_EXT", msg!("Sidebar height")),
            ("OSD_OPTIONS", msg!("OSD option bits" => "Options")),
        ],
    ),
    (
        msg!("Switching screens"),
        &[
            ("OSD_CHAN", msg!("Switch channel")),
            ("OSD_SW_METHOD", msg!("Switch method")),
            ("OSD_ARM_SCR", msg!("Screen on arming")),
            ("OSD_DSARM_SCR", msg!("Screen on disarming")),
            ("OSD_FS_SCR", msg!("Screen on failsafe")),
        ],
    ),
    (
        msg!("Warning levels (the item blinks)"),
        &[
            ("OSD_W_BATVOLT", msg!("Battery voltage")),
            ("OSD_W_RESTVOLT", msg!("Resting voltage")),
            ("OSD_W_AVGCELLV", msg!("Cell voltage")),
            ("OSD_W_ACRVOLT", msg!("Resting cell voltage")),
            ("OSD_W_RSSI", msg!("RSSI")),
            ("OSD_W_LQ", msg!("Link quality (RC_LQ)")),
            ("OSD_W_SNR", msg!("Link SNR (RC_SNR)")),
            ("OSD_W_NSAT", msg!("Satellites")),
            ("OSD_W_TERR", msg!("Height above terrain")),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    type Values<'a> = &'a [(&'a str, f64)];

    fn of<'a>(p: Values<'a>) -> impl Fn(&str) -> Option<f64> + 'a {
        move |n| p.iter().find(|x| x.0 == n).map(|x| x.1)
    }

    fn names<'a>(p: Values<'a>) -> Vec<&'a str> {
        p.iter().map(|x| x.0).collect()
    }

    fn at(id: &str, on: bool, x: i32, y: i32) -> Item {
        Item { id: id.into(), on, x, y }
    }

    #[test]
    fn every_item_with_a_position_also_unknown_ones() {
        let p: Values<'_> = &[
            ("OSD1_ENABLE", 1.0),
            ("OSD1_CHAN_MIN", 900.0),
            ("OSD1_BAT2_VLT_EN", 1.0),
            ("OSD1_BAT2_VLT_X", 3.0),
            ("OSD1_BAT2_VLT_Y", 4.0),
            ("OSD1_BRANDNEW_EN", 0.0),
            ("OSD1_BRANDNEW_X", 5.0),
            ("OSD1_BRANDNEW_Y", 6.0),
            ("OSD1_NOPOS_EN", 1.0),
            ("OSD2_SATS_EN", 1.0),
            ("OSD2_SATS_X", 0.0),
            ("OSD2_SATS_Y", 0.0),
        ];
        let got = items(1, names(p), &of(p));
        assert_eq!(got, [at("BAT2_VLT", true, 3, 4), at("BRANDNEW", false, 5, 6)]);
        assert_eq!(sample("BRANDNEW", &of(p)).lines, ["BRANDNEW"]);
    }

    #[test]
    fn hd_resolutions_only_with_displayport() {
        let grid = |screen, p: Values<'_>| {
            let g = grid_of(screen, &of(p));
            (g.cols, g.rows)
        };
        assert_eq!(grid(1, &[("OSD_TYPE", 1.0), ("OSD1_TXT_RES", 1.0)]), (30, 16));
        assert_eq!(grid(1, &[("OSD_TYPE", 5.0), ("OSD1_TXT_RES", 1.0)]), (50, 18));
        assert_eq!(grid(2, &[("OSD_TYPE", 1.0), ("OSD_TYPE2", 5.0), ("OSD2_TXT_RES", 2.0)]), (60, 22));
        assert_eq!(grid(1, &[("OSD_TYPE", 5.0), ("OSD1_TXT_RES", 3.0)]), (53, 20));
        assert_eq!(grid(1, &[("OSD_TYPE", 5.0), ("OSD1_TXT_RES", 9.0)]), (30, 16));
    }

    #[test]
    fn horizon_is_centered_and_sidebars_widen() {
        let h = sample("HORIZON", &of(&[]));
        assert_eq!((h.dx, h.dy, h.size()), (-4, -4, (9, 9)));
        let size = |p: Values<'_>| sample("SIDEBARS", &of(p)).size();
        assert_eq!(size(&[("OSD_SB_H_OFS", 4.0), ("OSD_SB_V_EXT", 1.0)]), (size(&[]).0 + 4, 9));
        assert_eq!(size(&[("OSD_SB_H_OFS", 1e30), ("OSD_SB_V_EXT", f64::NAN)]).1, 7);
    }

    #[test]
    fn msp_only_items_need_msp() {
        let can = |id, p: Values<'_>| drawable(id, &of(p));
        assert!(!can("BATTBAR", &[("OSD_TYPE", 1.0)]) && !can("BATTBAR", &[("OSD_TYPE", 5.0)]));
        assert!(can("BATTBAR", &[("OSD_TYPE", 1.0), ("OSD_TYPE2", 3.0)]) && can("RSSI", &[("OSD_TYPE", 1.0)]));
        // MSP telemetry beside the built-in OSD.
        assert!(can("BATTBAR", &[("OSD_TYPE", 1.0), ("SERIAL2_PROTOCOL", 32.0)]));
        assert!(!can("BATTBAR", &[("OSD_TYPE", 5.0), ("SERIAL2_PROTOCOL", 42.0)]));
    }

    #[test]
    fn plain_msp_telemetry_shows_fewer_items() {
        let note = |id, p: Values<'_>| telemetry_note(id, &of(p)).is_some();
        let plain: Values<'_> = &[("OSD_TYPE", 3.0), ("SERIAL2_PROTOCOL", 32.0)];
        assert!(note("RNGF", plain) && note("WIND", plain) && !note("RSSI", plain) && !note("STATS", plain));
        assert!(!note("RNGF", &[("OSD_TYPE", 3.0), ("SERIAL2_PROTOCOL", 33.0)]));
        assert!(!note("RNGF", &[("OSD_TYPE", 1.0), ("SERIAL2_PROTOCOL", 32.0)]));
        assert!(!note("RNGF", &[("OSD_TYPE", 3.0)]));
    }

    #[test]
    fn two_osds_of_one_type() {
        let twice = |a, b| same_type_twice(&of(&[("OSD_TYPE", a), ("OSD_TYPE2", b)]));
        assert!(twice(1.0, 1.0) && !twice(1.0, 5.0) && !twice(0.0, 0.0));
    }

    #[test]
    fn overlaps_leave_out_the_horizon_and_what_is_not_drawn() {
        let all = [
            at("RSSI", true, 1, 1),
            at("ARMING", true, 1, 1),
            at("SATS", false, 1, 1),
            at("FLTMODE", true, 12, 8),
            at("HORIZON", true, 14, 8),
            at("HOME", true, 14, 1),
        ];
        assert!(overlaps(&all, &of(&[("OSD_TYPE", 1.0)])).is_empty());
        let found: Vec<_> = overlaps(&all, &of(&[("OSD_TYPE", 3.0)])).into_iter().collect();
        let one = |a: &str, b: &str| (a.to_string(), vec![b.to_string()]);
        assert_eq!(found, [one("ARMING", "RSSI"), one("RSSI", "ARMING")]);
    }

    #[test]
    fn copies_only_what_differs_of_what_both_have() {
        let p: Values<'_> = &[
            ("OSD1_SATS_EN", 1.0),
            ("OSD1_SATS_X", 1.0),
            ("OSD1_SATS_Y", 2.0),
            ("OSD1_RSSI_EN", 0.0),
            ("OSD1_RSSI_X", 3.0),
            ("OSD1_RSSI_Y", 4.0),
            ("OSD1_HOME_EN", 1.0),
            ("OSD1_HOME_X", 3.0),
            ("OSD1_HOME_Y", 4.0),
            ("OSD2_SATS_EN", 0.0),
            ("OSD2_SATS_X", 1.0),
            ("OSD2_SATS_Y", 9.0),
            ("OSD2_RSSI_EN", 0.0),
            ("OSD2_RSSI_X", 3.0),
            ("OSD2_RSSI_Y", 4.0),
        ];
        let got = copy_writes(1, 2, &names(p), &of(p));
        assert_eq!(got, [("OSD2_SATS_Y".into(), 2.0), ("OSD2_SATS_EN".into(), 1.0)]);
    }

    #[test]
    fn resets_only_to_known_defaults_on_that_screen() {
        let p: Values<'_> = &[
            ("OSD1_SATS_EN", 0.0),
            ("OSD1_SATS_X", 1.0),
            ("OSD1_SATS_Y", 2.0),
            ("OSD1_RSSI_EN", 1.0),
            ("OSD1_RSSI_X", 3.0),
            ("OSD1_RSSI_Y", 4.0),
            ("OSD2_SATS_EN", 0.0),
            ("OSD2_SATS_X", 9.0),
            ("OSD2_SATS_Y", 9.0),
        ];
        let defaults: Values<'_> = &[("OSD1_SATS_EN", 1.0), ("OSD1_SATS_X", 1.0), ("OSD1_SATS_Y", 0.0), ("OSD2_SATS_X", 1.0)];
        let got = reset_writes(1, &names(p), &of(p), &of(defaults));
        assert_eq!(got, [("OSD1_SATS_Y".into(), 0.0), ("OSD1_SATS_EN".into(), 1.0)]);
    }
}
