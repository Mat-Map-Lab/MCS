//! What the setup pages' tests share: the real Hub and parameter store, a fake vehicle on this PC
//! (127.0.0.1), and a user who reads and clicks.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2};
use mcs_vehicle::hub::{Hub, Snapshot};
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::mavlink::dialects::ardupilotmega::MavCmd;
use mcs_vehicle::vehicle::VehicleState;

use super::fake_vehicle::{World, run};
use super::{Page, Setup};
use mcs_pages::Commands;
use mcs_pages::messages::{Inbox, Messages};
use mcs_pages::params::Params;
use mcs_pages::setup_screen::Cx;
use mcs_ui::theme;
use mcs_ui::toast;

pub struct Bench {
    pub setup: Setup,
    pub hub: Arc<Hub>,
    pub params: Params,
    ctx: Context,
    commands: Commands,
    messages: Messages,
    snapshot: Snapshot,
    world: Arc<Mutex<World>>,
    page: Option<Page>,
    pub texts: Vec<(String, Rect)>,
}

impl Bench {
    /// Connected, the parameters read.
    pub fn new(copter: bool, params: &str) -> Self {
        // SAFETY: set to the same value by every test that uses it.
        unsafe { std::env::set_var("MCS_PARAM_DOCS_DIR", std::env::temp_dir().join("mcs-native-no-docs")) };
        let _ = mcs_net::config::set_state(mcs_net::config::NetworkState::Off);
        let hub = Arc::new(Hub::new(|_| {}));
        // Another test may take the free port found before the hub does: then another one.
        let connected = (0..20).find_map(|_| {
            let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            hub.connect(LinkConfig::UdpIn { port, local_only: true }).ok().map(|_| port)
        });
        let port = connected.expect("a free port");
        let world = Arc::new(Mutex::new(World::new(copter, params)));
        let w = world.clone();
        std::thread::spawn(move || run(&format!("127.0.0.1:{port}"), &w));
        let (ctx, inbox) = (Context::default(), Inbox::default());
        theme::set_fonts(&ctx);
        theme::apply(&ctx, theme::DEFAULT);
        let mut me = Self {
            setup: Setup::default(),
            params: Params::new(hub.clone(), inbox.clone(), &ctx),
            commands: Commands {
                hub: hub.clone(),
                inbox: inbox.clone(),
                transfer: Default::default(),
            },
            messages: Messages::new(inbox, &ctx),
            snapshot: hub.snapshot(),
            hub,
            ctx,
            world,
            page: None,
            texts: Vec::new(),
        };
        me.until(|b| b.params.view().editable());
        me.world(|w| w.commands.clear());
        me
    }

    pub fn vehicle(&self) -> Option<&VehicleState> {
        self.snapshot.vehicles.first()
    }

    pub fn world<R>(&self, f: impl FnOnce(&mut World) -> R) -> R {
        f(&mut self.world.lock().unwrap())
    }

    /// What the vehicle was told, all of it.
    pub fn commands(&self) -> Vec<(MavCmd, [f32; 7])> {
        self.world(|w| w.commands.clone())
    }

    pub fn open(&mut self, page: Page) {
        self.page = Some(page);
        self.frame(Vec::new());
        self.frame(Vec::new());
    }

    /// The page closes; the program goes on.
    pub fn close(&mut self) {
        self.page = None;
    }

    pub fn frame(&mut self, events: Vec<Event>) {
        self.snapshot = self.hub.snapshot();
        let vehicle = self.snapshot.vehicles.first();
        self.params.follow(&self.snapshot, vehicle.map(|v| v.sysid), true);
        let mut cx = Cx {
            commands: &self.commands,
            snapshot: Some(&self.snapshot),
            vehicle,
            messages: &self.messages,
            services: None,
            dock: None,
            params: &self.params,
            p: &self.params.view(),
            pages: &[],
            open: None,
        };
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 2400.0))),
            events,
            ..Default::default()
        };
        let (setup, page) = (&mut self.setup, self.page);
        let mut out = self.ctx.run_ui(input, |ui| {
            setup.poll(ui.ctx(), &cx);
            if let Some(page) = page {
                setup.ui(ui, page, &mut cx);
            }
        });
        assert!(!self.setup.broken);
        out.textures_delta.clear();
        self.texts.clear();
        for s in out.shapes {
            collect(&s.shape, &mut self.texts);
        }
    }

    /// Frames until `f`.
    pub fn until(&mut self, f: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            self.frame(Vec::new());
            if f(self) {
                return;
            }
            let texts: Vec<_> = self.texts.iter().map(|t| &t.0).collect();
            assert!(Instant::now() < end, "{texts:#?}\n{:?}", toast::texts(&self.ctx));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Frames for this long.
    pub fn wait(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.frame(Vec::new());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(text))
    }

    /// Where it says just this.
    pub fn place(&self, text: &str) -> Rect {
        let at = self.texts.iter().find(|(t, _)| t == text);
        at.unwrap_or_else(|| panic!("no {text}: {:#?}", self.texts)).1
    }

    pub fn said(&self, text: &str) -> bool {
        toast::texts(&self.ctx).iter().any(|t| t.contains(text))
    }

    pub fn click(&mut self, text: &str) {
        self.click_nth(text, 0);
    }

    /// The `n`th place that says just this.
    pub fn click_nth(&mut self, text: &str, n: usize) {
        self.frame(Vec::new());
        let at = self.texts.iter().filter(|(t, _)| t == text).nth(n);
        let at = at.unwrap_or_else(|| panic!("no {text}: {:#?}", self.texts)).1.center();
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        // What it changed shows a frame later.
        self.frame(Vec::new());
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // A test that failed holding it: nothing more to stop.
        if let Ok(mut w) = self.world.lock() {
            w.stop = true;
        }
        self.hub.disconnect();
    }
}

fn collect(s: &Shape, to: &mut Vec<(String, Rect)>) {
    match s {
        Shape::Vec(v) => v.iter().for_each(|s| collect(s, to)),
        Shape::Text(t) => to.push((t.galley.text().to_owned(), t.visual_bounding_rect())),
        _ => {}
    }
}
