//! Reading: the whole list when it was asked for, or a few parameters by name.

use mcs_ui::tr;
use std::collections::{BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::task::Poll;
use std::time::{Duration, Instant};

use mcs_vehicle::hub::Snapshot;
use mcs_vehicle::params::{self, ParamSet, ParamSource};

use mcs_platform as platform;

use super::{Component, List, Params, Shown, State};

/// After the mission, which is read first.
const SETTLE: Duration = Duration::from_secs(3);

/// Thrown out of the download by its progress callback: the only way to stop it from outside while
/// it blocks a thread.
struct Cancelled;

impl Params {
    /// Refresh Params: asks first while armed.
    pub fn ask_refresh(&self) {
        if self.view().armed() {
            self.ask(
                tr!("Refresh Params"),
                tr!("The vehicle is ARMED. Re-read all parameters anyway?"),
                Params::refresh_picked,
            );
        } else {
            self.refresh_picked();
        }
    }

    /// `ask_refresh` for the vehicle's autopilot, whatever is picked (its setup pages).
    pub fn ask_refresh_autopilot(&self) {
        let read = |p: &Params| match p.view().shown {
            Some(v) => p.refresh(
                Component {
                    sysid: v.sysid,
                    compid: v.compid,
                },
                None,
            ),
            None => p.problem(tr!("No vehicle connected")),
        };
        if self.view().armed() {
            self.ask(tr!("Refresh Params"), tr!("The vehicle is ARMED. Read all parameters anyway?"), read);
        } else {
            read(self);
        }
    }

    fn refresh_picked(&self) {
        let v = self.view();
        match (v.picked, v.shown) {
            (Some((c, name)), _) => self.refresh(c, Some(name)),
            (None, Some(v)) => self.refresh(
                Component {
                    sysid: v.sysid,
                    compid: v.compid,
                },
                None,
            ),
            _ => self.problem(tr!("No vehicle connected")),
        }
    }

    /// Read every parameter of `of` now. Whoever calls it has asked the user.
    /// `component`: its name, when it isn't an autopilot.
    pub(super) fn refresh(&self, of: Component, component: Option<String>) {
        let link = self.0.hub.link_id();
        // Before the read: a change the log passes meanwhile is read after it (`follow`).
        let playback = self.playback_generation();
        let read = {
            let mut s = self.state();
            if s.view.loading.is_some() {
                return;
            }
            s.view.loading = Some((0, 0));
            s.view.error = None;
            if component.is_none() {
                s.handled.insert(of.sysid);
                s.due.remove(&of.sysid);
                s.view.waiting_for_disarm.take_if(|w| *w == of.sysid);
            }
            self.0.cancel.store(false, Ordering::Relaxed);
            s.read += 1;
            s.read_on = link;
            s.read_playback = playback;
            s.read
        };
        self.away_async("param-read", move |me| async move {
            let result = me.download(of, read).await;
            let mut s = me.state();
            if s.read != read {
                return; // its link is gone
            }
            s.view.loading = None;
            match result {
                Ok(Some(set)) => {
                    s.generation += 1;
                    let firmware = component.is_none().then(|| me.0.hub.firmware_of(of.sysid));
                    let list = List {
                        of: Some(of),
                        component,
                        link,
                        firmware,
                        has_defaults: set.has_defaults,
                        from_log: matches!(set.via, ParamSource::Log),
                        source: match set.via {
                            ParamSource::Ftp => "MAVFTP",
                            ParamSource::List => tr!("parameter list"),
                            ParamSource::Log => tr!("telemetry log"),
                        }
                        .into(),
                        generation: s.generation,
                        ..Default::default()
                    };
                    if s.view.list.of != Some(of) {
                        s.view.pending = Arc::default();
                    }
                    s.view.list = Arc::new(list.with(set.params));
                }
                Ok(None) => s.view.error = Some(tr!("Reading cancelled").into()),
                Err(_) if me.0.hub.link_id() != link => {} // no news of a vehicle that is gone
                Err(e) => {
                    s.view.error = Some(e.clone());
                    drop(s);
                    me.0.inbox.say(4, format!("Could not read parameters from vehicle {}: {e}", of.sysid));
                }
            }
        });
    }

    fn playback_generation(&self) -> Option<u32> {
        self.0.hub.playback().map(|p| p.status().generation)
    }

    /// The read numbered `read`. None: cancelled.
    async fn download(&self, of: Component, read: u64) -> Result<Option<ParamSet>, String> {
        let over = |s: &State| s.read != read || self.0.cancel.load(Ordering::Relaxed);
        let progress = |done, total| {
            let mut s = self.state();
            // (A page can't unwind: there it is looked at below, each time the read goes on.)
            if platform::DESKTOP && over(&s) {
                drop(s);
                // Unwinds without a panic message; it frees what the download holds.
                resume_unwind(Box::new(Cancelled));
            }
            s.view.loading = Some((done, total));
            drop(s);
            self.0.shown.request_repaint();
        };
        let mut run = pin!(params::download_async(&self.0.hub, of.sysid, Some(of.compid), &progress));
        let run = std::future::poll_fn(|cx| {
            if over(&self.look()) {
                return Poll::Ready(Err(Box::new(Cancelled) as Box<dyn std::any::Any + Send>));
            }
            match catch_unwind(AssertUnwindSafe(|| run.as_mut().poll(cx))) {
                Ok(p) => p.map(Ok),
                Err(e) => Poll::Ready(Err(e)),
            }
        });
        match run.await {
            Ok(_) if self.0.cancel.load(Ordering::Relaxed) => Ok(None),
            Ok(r) => r.map(Some),
            Err(e) if e.is::<Cancelled>() => Ok(None),
            Err(_) => Err(tr!("reading them stopped unexpectedly").into()),
        }
    }

    /// Read these from the shown vehicle one by one, unless its full list is here. Each is asked
    /// for once per connection, so it may be called every frame; one it doesn't have stays unknown.
    pub fn ask_for(&self, names: &[&str]) {
        let mut s = self.look();
        let Some(sysid) = s.view.shown.as_ref().filter(|v| v.connected).map(|v| v.sysid) else {
            return;
        };
        if s.view.editable() || s.view.loading.is_some() {
            return;
        }
        for n in names {
            if s.asked.insert((sysid, (*n).to_string())) {
                s.to_ask.push((sysid, (*n).to_string()));
            }
        }
        if s.asking || s.to_ask.is_empty() {
            return;
        }
        s.asking = true;
        drop(s);
        self.away_async("param-ask", |me| async move {
            loop {
                let link = me.0.hub.link_id();
                let (sysid, name) = {
                    let mut s = me.state();
                    if s.to_ask.is_empty() {
                        s.asking = false;
                        return;
                    }
                    s.to_ask.remove(0)
                };
                let Ok((value, _)) = params::read_one_async(&me.0.hub, sysid, &name).await else {
                    continue;
                };
                let mut s = me.state();
                if me.0.hub.link_id() != link {
                    continue;
                }
                let singles = Arc::make_mut(&mut s.view.singles);
                if singles.0 != Some(sysid) {
                    *singles = (Some(sysid), HashMap::new());
                }
                singles.1.insert(name, value);
                drop(s);
                me.0.shown.request_repaint();
            }
        });
    }

    /// Whether [`Params::ask_for`] still has some to read.
    pub fn is_asking(&self) -> bool {
        self.look().asking
    }

    /// Every frame, before the panels: who is shown, the docs for it, and the read on connect.
    pub fn follow(&self, snapshot: &Snapshot, selected: Option<u8>, pull_on_connect: bool) {
        let playback = self.playback_generation();
        let mut s = self.look();
        if s.view.link != snapshot.link {
            new_link(&mut s, snapshot.link);
        }
        let on_link = snapshot.components.iter().map(|c| Component {
            sysid: c.sysid,
            compid: c.compid,
        });
        let on_link: Vec<_> = on_link.collect();
        if *s.view.on_link != on_link {
            s.view.on_link = Arc::new(on_link);
        }
        let armed: Vec<u8> = snapshot.vehicles.iter().filter(|v| v.armed).map(|v| v.sysid).collect();
        if *s.view.armed_ids != armed {
            s.view.armed_ids = Arc::new(armed);
        }
        let shown = snapshot.vehicles.iter().find(|v| Some(v.sysid) == selected).map(|v| Shown {
            sysid: v.sysid,
            compid: v.compid,
            armed: v.armed,
            connected: v.connected,
            firmware: v.firmware,
            version: v.firmware_version.clone(),
        });
        if shown.as_ref().map(|v| v.sysid) != s.view.shown.as_ref().map(|v| v.sysid) {
            // Read by name again when it is shown again.
            s.asked.clear();
        }
        // Until it leaves the link or another vehicle is shown (a click on the map). A radio with a
        // system id of its own belongs to no vehicle: it stays.
        let others = |c: &Component| Some(c.sysid) != selected && snapshot.vehicles.iter().any(|v| v.sysid == c.sysid);
        let on_link = s.view.on_link.clone();
        if s.view.picked.take_if(|(c, _)| others(c) || !on_link.contains(c)).is_some() {
            s.view.revision += 1;
        }
        s.view.shown = shown;

        // The docs of the list shown, else of the vehicle; not over a file being looked at.
        let list = &s.view.list;
        let of = match list.of {
            Some(c) if list.link == snapshot.link => Some(c.sysid),
            None if !list.params.is_empty() => None,
            _ => selected,
        };
        let docs_for = snapshot.vehicles.iter().find(|v| Some(v.sysid) == of && v.connected);

        // The web demo's plane is in the air from the start, and only pretends.
        let made_up = platform::edition() == platform::Edition::Demo;
        let mut read = None;
        let mut say = Vec::new();
        for v in snapshot.vehicles.iter().filter(|v| v.connected) {
            if s.handled.contains(&v.sysid) {
                continue;
            }
            // From a log it is quick and sends nothing: neither the choice nor arming hold it back.
            if playback.is_none() && !pull_on_connect {
                s.handled.insert(v.sysid);
                s.view.waiting_for_disarm.take_if(|w| *w == v.sysid);
            } else if playback.is_none() && v.armed && !made_up {
                if s.view.waiting_for_disarm != Some(v.sysid) && Some(v.sysid) == selected {
                    s.view.waiting_for_disarm = Some(v.sysid);
                    say.push(format!(
                        "Vehicle {} is armed: parameters will be read when it disarms (or press Refresh Params on VEHICLE).",
                        v.sysid
                    ));
                }
            } else {
                s.view.waiting_for_disarm.take_if(|w| *w == v.sysid);
                s.handled.insert(v.sysid);
                s.due.insert(v.sysid, Instant::now() + SETTLE);
            }
        }
        if let Some((&sysid, &at)) = s.due.iter().min_by_key(|(_, at)| **at) {
            let left = at.saturating_duration_since(Instant::now());
            // One read at a time: during another it stays due, and is looked at again after it.
            let busy = s.view.loading.is_some();
            if left.is_zero() && !busy {
                s.due.remove(&sysid);
                // Only the vehicle shown; armed meanwhile: when it disarms.
                match snapshot.vehicles.iter().find(|v| v.sysid == sysid) {
                    Some(v) if v.armed && playback.is_none() && !made_up => {
                        s.handled.remove(&sysid);
                    }
                    Some(v) if Some(sysid) == selected => {
                        read = Some((Component { sysid, compid: v.compid }, None));
                    }
                    _ => {}
                }
            }
            if !(left.is_zero() && busy) {
                self.0.shown.ctx().request_repaint_after(left);
            }
        }
        // The log went past another reading of them, or jumped, since the last read began; while one
        // runs, this waits for its end.
        let passed = playback.is_some() && s.read_playback != playback && s.view.loading.is_none();
        if passed && s.view.list.from_log && s.view.on_this_link() {
            let list = &s.view.list;
            read = read.or(list.of.map(|c| (c, list.component.clone())));
        }
        drop(s);
        for text in say {
            self.0.inbox.say(5, text);
        }
        if let Some(v) = docs_for {
            self.load_docs(Some(v.sysid), v.firmware, v.firmware_version.as_ref());
        }
        if let Some((c, component)) = read {
            self.refresh(c, component);
        }
    }
}

fn new_link(s: &mut State, link: u64) {
    s.view.link = link;
    if s.view.loading.is_some() && s.read_on != link {
        // Left behind: it holds up no read on this link.
        s.read += 1;
        s.view.loading = None;
    }
    s.handled.clear();
    s.due.clear();
    s.asked = BTreeSet::new();
    s.to_ask.clear();
    s.docs_wanted = None;
    s.view.singles = Arc::default();
    s.view.waiting_for_disarm = None;
    s.view.picked = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::Inbox;
    use mcs_vehicle::hub::Hub;
    use mcs_vehicle::link::LinkConfig;
    use mcs_vehicle::vehicle::VehicleState;

    use super::super::View;

    /// Vehicle 8 (disarmed) is shown, and its time to be read has come while another is read.
    fn due_during_a_read() -> (Params, Snapshot) {
        let p = Params::new(Arc::new(Hub::new(|_| {})), Inbox::default(), &egui::Context::default());
        let mut v = VehicleState::new(8, 1);
        v.connected = true;
        let snapshot = Snapshot {
            version: 1,
            link: 0,
            vehicles: vec![v],
            components: Vec::new(),
            playback_ms: None,
        };
        p.follow(&snapshot, Some(8), true);
        {
            let mut s = p.look();
            assert!(s.due.contains_key(&8));
            s.due.insert(8, Instant::now());
            s.view.loading = Some((1, 10));
        }
        p.follow(&snapshot, Some(8), true);
        assert!(p.look().due.contains_key(&8), "still to be read");
        (p, snapshot)
    }

    #[test]
    fn a_vehicle_selected_during_a_read_is_read_after_it() {
        let (p, snapshot) = due_during_a_read();
        p.look().view.loading = None;
        p.follow(&snapshot, Some(8), true);
        assert!(p.look().due.is_empty());
        // It was asked for: there is no link here, so it fails.
        let start = Instant::now();
        while p.view().error.is_none() {
            assert!(start.elapsed() < Duration::from_secs(10), "never read");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Armed by then, it waits until it disarms; no longer shown, it isn't read.
    #[test]
    fn what_holds_a_read_back_is_looked_at_when_the_other_ends() {
        let (p, mut snapshot) = due_during_a_read();
        p.look().view.loading = None;
        snapshot.vehicles[0].armed = true;
        p.follow(&snapshot, Some(8), true);
        p.follow(&snapshot, Some(8), true);
        let v = p.view();
        assert!(v.loading.is_none() && v.error.is_none() && v.waiting_for_disarm == Some(8));

        let (p, snapshot) = due_during_a_read();
        p.look().view.loading = None;
        p.follow(&snapshot, None, true);
        assert!(p.look().due.is_empty() && p.view().loading.is_none());
    }

    #[test]
    fn refreshed_by_hand_it_isnt_read_twice() {
        let (p, _) = due_during_a_read();
        p.look().view.loading = None;
        p.refresh(Component { sysid: 8, compid: 1 }, None);
        assert!(p.look().due.is_empty());
    }

    /// A log in which RTL_ALT goes from 1500 to 3000 after 5 s, paused at 2 s, and its parameters read.
    fn log_read(name: &str) -> (Params, std::path::PathBuf) {
        use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
        use mcs_vehicle::mavlink::{MavHeader, MavlinkVersion, write_versioned_msg};
        // Docs only from an empty folder and never from the network.
        // SAFETY: set to the same value by every test that uses it.
        unsafe { std::env::set_var("MCS_PARAM_DOCS_DIR", std::env::temp_dir().join("mcs-native-no-docs")) };
        let _ = mcs_net::config::set_state(mcs_net::config::NetworkState::Off);
        let beat = || {
            MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                mavlink_version: 3,
                ..Default::default()
            })
        };
        let alt = |value, index| {
            MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
                param_id: "RTL_ALT".into(),
                param_value: value,
                param_type: apm::MavParamType::MAV_PARAM_TYPE_REAL32,
                param_count: 1,
                param_index: index,
            })
        };
        let mut all: Vec<_> = (0..=20_u64).map(|n| (n * 500, beat())).collect();
        all.extend([(100, alt(1500.0, 0)), (5100, alt(3000.0, u16::MAX))]);
        all.sort_by_key(|m| m.0);
        let mut bytes = Vec::new();
        for (ms, m) in all {
            bytes.extend((1_700_000_000_000_000 + ms * 1000).to_be_bytes());
            let of = MavHeader {
                system_id: 1,
                component_id: 1,
                sequence: 0,
            };
            write_versioned_msg(&mut bytes, MavlinkVersion::V2, of, &m).unwrap();
        }
        let path = std::env::temp_dir().join(format!("mcs-{name}-{}.tlog", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let hub = Arc::new(Hub::new(|_| {}));
        hub.connect(LinkConfig::Tlog {
            path: path.display().to_string(),
        })
        .unwrap();
        hub.playback().unwrap().set_playing(false);
        let p = Params::new(hub, Inbox::default(), &egui::Context::default());
        jump(&p, 2.0);
        p.refresh(Component { sysid: 1, compid: 1 }, None);
        frames(&p, |v| v.loading.is_none() && v.get("RTL_ALT") == Some(1500.0));
        (p, path)
    }

    fn frame(p: &Params) {
        p.follow(&p.hub().snapshot(), Some(1), true);
    }

    fn frames(p: &Params, done: impl Fn(&View) -> bool) {
        let start = Instant::now();
        loop {
            frame(p);
            let v = p.view();
            if done(&v) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "{:?} {:?} {:?}", v.list.params, v.loading, v.error);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// To `at` s, and until the log is there.
    fn jump(p: &Params, at: f64) {
        let log = p.hub().playback().unwrap();
        let before = log.status().generation;
        log.seek(at);
        let start = Instant::now();
        while log.status().generation == before {
            assert!(start.elapsed() < Duration::from_secs(10), "the log never got there");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn what_a_log_passes_during_a_read_is_read_after_it() {
        // `first`: no list is there yet while the read runs.
        for first in [false, true] {
            let (p, path) = log_read(if first { "first-read" } else { "later-read" });
            // Another read has begun here, and has these values.
            let mut read = {
                let mut s = p.look();
                s.view.loading = Some((0, 0));
                if first { std::mem::take(&mut s.view.list) } else { s.view.list.clone() }
            };
            jump(&p, 7.0);
            frame(&p);
            assert!(p.view().loading.is_some(), "one read at a time");
            // A part of the vehicle keeps its name.
            Arc::make_mut(&mut read).component = first.then(|| "1-ADSB".into());
            {
                let mut s = p.look();
                s.view.list = read;
                s.view.loading = None;
            }
            frames(&p, |v| v.loading.is_none() && v.list.param("RTL_ALT").is_some_and(|x| x.value == 3000.0));
            let v = p.view();
            assert_eq!(v.list.component.is_some(), first);
            // Once is enough.
            (0..5).for_each(|_| frame(&p));
            assert_eq!((p.view().list.generation, p.view().loading), (v.list.generation, None));
            p.hub().disconnect();
            let _ = std::fs::remove_file(path);
        }
    }
}
