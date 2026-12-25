//! The page itself, clicked through without a window; the way to the vehicle is in tests/rtk.rs.

use std::io::{Read, Write};
use std::net::TcpListener;

use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2};
use mcs_rtk::SurveyInStatus;

use super::*;
use crate::messages::Inbox;
use crate::services::transfer::Transfer;
use crate::theme;

/// A u-blox base that has surveyed in.
pub fn base_status() -> RtkStatus {
    let hub = Arc::new(Hub::new(|_| {}));
    let off = Rtk::new(Arc::new(move |f: &[u8]| hub.send_rtcm(f)), Arc::new(|| None)).status();
    let base = BasePosition {
        lat: 41.8586,
        lon: -87.6081,
        height_m: 150.25,
        accuracy_m: 1.8,
    };
    RtkStatus {
        state: RtkState::Connected,
        source: Some("base GPS on COM77 at 115200".into()),
        can_configure: true,
        survey_in_starts: 1,
        survey_in: Some(SurveyInStatus {
            duration_s: 75,
            position: Some(base.clone()),
            observations: 75,
            valid: true,
            active: false,
        }),
        base: Some(base),
        ..off
    }
}

struct Window {
    ctx: Context,
    commands: Commands,
    rtk: RtkInject,
    time: f64,
    texts: Vec<(String, Rect)>,
}

impl Window {
    fn new() -> Self {
        // Nothing of these tests is kept, nor read from what the user has.
        static DIR: std::sync::Once = std::sync::Once::new();
        DIR.call_once(|| {
            if std::env::var_os("MCS_SERVICES_DIR").is_none() {
                // SAFETY: Windows guards its environment with a lock; MCS's window is for Windows.
                unsafe { std::env::set_var("MCS_SERVICES_DIR", std::env::temp_dir().join("mcs-native-tests")) };
            }
        });
        let ctx = Context::default();
        theme::set_fonts(&ctx);
        let commands = Commands {
            hub: Arc::new(Hub::new(|_| {})),
            inbox: Inbox::default(),
            transfer: Transfer::default(),
        };
        let mut rtk = RtkInject::start(&commands, &ctx);
        (rtk.settings, rtk.positions) = (RtkSettings::default(), Vec::new());
        let mut w = Self {
            ctx,
            commands,
            rtk,
            time: 0.0,
            texts: Vec::new(),
        };
        w.frame(vec![]);
        w
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 3000.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let env = Env {
            commands: &self.commands,
            snapshot: None,
            v: None,
        };
        let rtk = &mut self.rtk;
        let mut out = self.ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            rtk.poll(env, &ctx);
            rtk.ui(ui, env);
        });
        out.textures_delta.clear();
        self.texts.clear();
        for s in out.shapes {
            collect(&s.shape, &mut self.texts);
        }
    }

    fn at(&self, text: &str) -> Pos2 {
        let found = self.texts.iter().find(|t| t.0 == text);
        found.unwrap_or_else(|| panic!("{text:?} isn't shown: {:?}", self.shown())).1.center()
    }

    fn shown(&self) -> Vec<&str> {
        self.texts.iter().map(|t| t.0.as_str()).collect()
    }

    fn has(&self, part: &str) -> bool {
        self.texts.iter().any(|t| t.0.contains(part))
    }

    fn click(&mut self, text: &str) {
        let pos = self.at(text);
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let button = PointerButton::Primary;
            self.frame(vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frame(vec![]);
    }

    /// Frames until `ok`.
    fn until(&mut self, what: &str, ok: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !ok(self) {
            assert!(Instant::now() < end, "waiting for {what}: {:?}", self.shown());
            std::thread::sleep(Duration::from_millis(20));
            self.frame(vec![]);
        }
    }
}

fn collect(shape: &Shape, into: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Text(t) => into.push((t.galley.text().into(), t.visual_bounding_rect())),
        Shape::Vec(v) => v.iter().for_each(|s| collect(s, into)),
        _ => {}
    }
}

#[test]
fn a_pasted_caster_its_list_and_the_connection() {
    let caster = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = caster.local_addr().unwrap().port();
    let (tx, requests) = channel();
    std::thread::spawn(move || {
        for sock in caster.incoming() {
            let mut sock = sock.unwrap();
            let mut request = Vec::new();
            let mut b = [0; 512];
            while !request.ends_with(b"\r\n\r\n") {
                match sock.read(&mut b) {
                    Ok(n) if n > 0 => request.extend(&b[..n]),
                    _ => break,
                }
            }
            let request = String::from_utf8_lossy(&request).into_owned();
            let list = request.starts_with("GET / ");
            let _ = tx.send((request, sock.try_clone().unwrap()));
            if list {
                let table = "SOURCETABLE 200 OK\r\n\r\n\
                    STR;NEAR1;Chicago;RTCM 3.2;1005(1);2;GPS+GLO;MCS;USA;41.86;-87.61;0;0;f;none;B;N;5000;\r\n\
                    STR;VRS3;Network;RTCM 3.2;1074(1);2;GPS;MCS;USA;41.90;-87.65;1;1;f;none;B;N;5000;\r\nENDSOURCETABLE\r\n";
                sock.write_all(table.as_bytes()).unwrap();
            } else {
                sock.write_all(b"ICY 200 OK\r\n").unwrap();
            }
        }
    });

    let mut w = Window::new();
    w.click("NTRIP caster");
    w.click("http://user:password@caster:2101/MOUNT (fills in the fields)");
    w.frame(vec![Event::Text(format!("http://me:pw%3Asecret@127.0.0.1:{port}/OLD"))]);
    // One click both takes the text and asks.
    w.frame(vec![]);
    w.click("Caster");
    assert_eq!(w.rtk.settings.ntrip.caster.password, "pw:secret");
    assert!(w.has("OLD") && w.has("127.0.0.1") && !w.has("secret"), "{:?}", w.shown());
    w.click("List mountpoints");
    w.until("the list", |w| w.has("VRS3"));
    assert!(w.has("(network)"));
    let use_vrs = {
        let y = w.at("VRS3").y;
        let button = w.texts.iter().find(|t| t.0 == "Use" && (t.1.center().y - y).abs() < 10.0).unwrap();
        button.1.center()
    };
    w.frame(vec![Event::PointerMoved(use_vrs)]);
    for pressed in [true, false] {
        w.frame(vec![Event::PointerButton {
            pos: use_vrs,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    assert!(w.rtk.settings.ntrip.mountpoint == "VRS3" && w.rtk.settings.ntrip.send_position);
    w.frame(vec![]);
    w.click("Connect");
    w.until("the connection", |w| w.has(&format!("Connected to NTRIP 127.0.0.1:{port}/VRS3")));
    let asked: Vec<String> = requests.try_iter().map(|r| r.0).collect();
    assert!(
        asked[1].starts_with("GET /VRS3 ") && asked[1].contains("Authorization: Basic bWU6cHc6c2VjcmV0"),
        "{asked:?}"
    );
    // The source can't change while connected; the same button disconnects.
    w.click("TCP");
    assert!(w.rtk.settings.kind == settings::Kind::Ntrip);
    w.click("Disconnect");
    w.until("the end", |w| w.has("Not connected"));
}

/// What is typed counts for the button clicked straight after it.
#[test]
fn typed_then_connect() {
    let mut w = Window::new();
    w.click("TCP");
    w.click("Connect");
    w.until("the refusal", |w| w.rtk.work.is_none());
    assert!(!w.rtk.is_connected());
    let base = TcpListener::bind("127.0.0.1:0").unwrap();
    w.rtk.settings.tcp.port = base.local_addr().unwrap().port();
    w.frame(vec![]);
    w.click("192.168.1.30");
    w.frame(vec![Event::Text("127.0.0.1".into())]);
    w.click("Connect");
    w.until("the connection", |w| w.has("Connected to TCP 127.0.0.1:"));
    let t = Instant::now();
    w.rtk.stop();
    assert!(t.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_surveyed_position_is_saved_and_removed() {
    let mut w = Window::new();
    assert!(w.has("Connect the base GPS to survey in.") && w.has("None yet: survey in"));
    // The status isn't asked for again meanwhile.
    w.rtk.status = base_status();
    w.rtk.asked = Some(Instant::now() + Duration::from_secs(60));
    w.frame(vec![]);
    let position = "41.8586000, -87.6081000 · 150.250 m (ellipsoid) · ±1.80 m";
    assert!(w.has("Position is valid · 75 s · 75 observations") && w.has(position), "{:?}", w.shown());
    w.click("Field name");
    w.frame(vec![Event::Text(" North field ".into())]);
    w.click("Save position");
    assert!(w.rtk.positions[0].name == "North field" && w.rtk.positions[0].id == "base1");
    assert!(w.has("Field name"), "the name is for one position");
    w.click("Save position");
    assert!(w.rtk.positions[1].name.starts_with("Base "));
    w.click("Remove");
    assert_eq!(w.rtk.positions.len(), 2, "asks first");
    w.click("Remove it?");
    assert!(w.rtk.positions.len() == 1 && w.rtk.positions[0].id == "base2");
    // No serial port is open: the base refuses, and says so.
    w.click("Use");
    w.click("Use it?");
    w.until("the answer", |w| w.rtk.work.is_none());
}
