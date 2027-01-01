//! The loops laid over the maps (src/panels/map/loopOverlay.ts): weather radar and the users' own
//! loop servers. Each has its frames and one playback, shared by every map that shows it.

use mcs_ui::tr;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::Context;
use mcs_map::frame_loop::LoopStatus;
use mcs_util::local_time::{from_unix_local, from_unix_utc};

use super::overlays::{Loop, Overlay, What};
use crate::net_ui::{self, Polled};
use crate::tiles::{MapLayer, TileSource};

/// The newest radar frame is this old or older: its age is a caution.
const CAUTION_MIN: i64 = 15;
const STEP: Duration = Duration::from_millis(500);
/// Steps the newest frame stays before the loop starts over.
const HOLD: u8 = 4;
const ASK_EVERY: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Loops {
    feeds: BTreeMap<String, Feed>,
    frame: u64,
}

pub struct Feed {
    status: Polled<LoopStatus>,
    /// `net_ui::back_online` when it was asked.
    online: u64,
    /// The frames known, oldest first (s since 1970).
    pub frames: Vec<i64>,
    refused_until_ms: Option<i64>,
    pub playing: bool,
    /// Counted from the oldest; None: the newest, also as newer ones come.
    index: Option<usize>,
    /// Frames (s since 1970) whose tiles in view are all there on every map that showed them
    /// last; a frame no map lays out now keeps what was known. Only these play.
    loaded: BTreeMap<i64, bool>,
    /// What the maps report in this frame, for [`Self::loaded`] in the next.
    reports: BTreeMap<i64, bool>,
    step: Instant,
    hold: u8,
    seen: u64,
}

impl Loops {
    /// Before a frame: what no map shows any more is stopped and given up; the others play on.
    pub fn begin(&mut self, ctx: &Context) {
        let last = self.frame;
        self.frame += 1;
        self.feeds.retain(|_, f| f.seen == last);
        for f in self.feeds.values_mut() {
            f.take_reports();
        }
        for f in self.feeds.values_mut().filter(|f| f.playing) {
            let waited = f.step.elapsed();
            if waited >= STEP {
                f.step = Instant::now();
                f.advance();
            }
            ctx.request_repaint_after(STEP.saturating_sub(f.step.elapsed()));
        }
    }

    /// The feed of an overlay a map shows in this frame.
    pub fn show(&mut self, ctx: &Context, source: &Arc<dyn TileSource>, o: &Overlay, l: &Loop) -> &mut Feed {
        let feed = self.feeds.entry(o.id.to_string()).or_insert_with(Feed::new);
        if feed.seen != self.frame {
            feed.seen = self.frame;
            let online = net_ui::back_online();
            if std::mem::replace(&mut feed.online, online) != online {
                feed.status.stale();
            }
            let (source, what) = (source.clone(), l.source.clone());
            if let Some(s) = feed.status.get(ctx, ASK_EVERY, move || source.loop_status(&what)) {
                feed.refused_until_ms = s.refused_until_ms;
                if !feed.frames.iter().map(|t| t * 1000).eq(s.frames_ms.iter().copied()) {
                    feed.frames = s.frames_ms.iter().map(|ms| ms / 1000).collect();
                }
            }
        }
        feed
    }

    pub fn get(&mut self, o: &Overlay) -> Option<&mut Feed> {
        self.feeds.get_mut(&*o.id)
    }
}

impl Feed {
    fn new() -> Self {
        Self {
            status: Polled::default(),
            online: net_ui::back_online(),
            frames: Vec::new(),
            refused_until_ms: None,
            playing: false,
            index: None,
            loaded: BTreeMap::new(),
            reports: BTreeMap::new(),
            step: Instant::now(),
            hold: 0,
            seen: 0,
        }
    }

    /// A map laid these frames out (their times, and whether all their tiles in view are there).
    pub fn report(&mut self, frames: &[(i64, bool)]) {
        for &(t, all_here) in frames {
            let known = self.reports.entry(t).or_insert(true);
            *known &= all_here;
        }
    }

    fn take_reports(&mut self) {
        self.loaded.append(&mut self.reports);
        let frames = &self.frames;
        self.loaded.retain(|t, _| frames.binary_search(t).is_ok());
    }

    /// The oldest frame that plays: the newest, and before it the frames loaded without a gap.
    pub fn first(&self) -> usize {
        let mut i = self.frames.len().saturating_sub(1);
        while i > 0 && self.frames.get(i - 1).is_some_and(|t| self.loaded.get(t) == Some(&true)) {
            i -= 1;
        }
        i
    }

    /// The frame shown, from the oldest.
    pub fn shown(&self) -> usize {
        let last = self.frames.len().saturating_sub(1);
        self.index.map_or(last, |i| i.clamp(self.first(), last))
    }

    fn advance(&mut self) {
        let n = self.frames.len();
        if n < 2 {
            return;
        }
        let last = self.shown() == n - 1;
        if last && self.hold < HOLD {
            self.hold += 1;
            return;
        }
        self.hold = 0;
        self.index = Some(if last { self.first() } else { self.shown() + 1 });
    }

    /// From the oldest frame loaded, unless an earlier one than the newest was picked. The rest
    /// load meanwhile, the newest first, and join the loop as they come.
    pub fn play(&mut self, on: bool) {
        if on && self.shown() + 1 >= self.frames.len() {
            self.index = Some(self.first());
        }
        (self.playing, self.hold, self.step) = (on, 0, Instant::now());
    }

    /// Show one frame, and stop.
    pub fn pick(&mut self, i: usize) {
        self.playing = false;
        self.index = (i + 1 < self.frames.len()).then_some(i);
    }

    /// Its layers with what to do of each: shown or, for the loop to run smoothly, loaded only.
    pub fn layers<'a>(&'a self, l: &'a Loop) -> impl Iterator<Item = (MapLayer, bool)> + 'a {
        let ahead = self.playing || !l.ahead_only_playing;
        let shown = self.shown();
        let frames = self.frames.iter().enumerate();
        frames.filter(move |(i, _)| ahead || *i == shown).map(move |(i, t)| {
            let layer = MapLayer {
                name: format!("{}@{t}", l.base).into(),
                min_zoom: u8::from(l.radar),
                max_zoom: l.max_zoom,
                attribution: l.attribution.clone(),
            };
            (layer, i == shown)
        })
    }
}

/// "03:40Z"
pub fn zulu(s: i64) -> String {
    let t = from_unix_utc(s.max(0) as u64);
    format!("{:02}:{:02}Z", t.hour, t.minute)
}

/// A line on the map.
#[derive(Debug, PartialEq)]
pub struct Advice {
    pub text: String,
    pub detail: String,
    pub caution: bool,
}

/// How old the newest frame is: the time it shows, not when it was loaded.
pub fn advice(o: &Overlay, feed: &Feed, now_ms: i64, online: bool) -> Advice {
    let radar = matches!(&o.what, What::Loop(l) if l.radar);
    let (name, about) = (&o.label, &o.about);
    let say = |caution, text: String, detail: String| Advice { text, detail, caution };

    if let Some(until) = feed.refused_until_ms.filter(|u| online && *u > now_ms) {
        let min = ((until - now_ms + 59_999) / 60_000).max(1);
        let text = if radar {
            tr!("⚠ {name}: the service is refusing requests, trying again in {min} min", name, min)
        } else {
            tr!("{name}: the server is refusing requests, trying again in {min} min", name, min)
        };
        let why = tr!("It answered \"too many requests\": MCS leaves it alone for a few minutes. Frames already loaded still show.");
        return say(radar, text, format!("{why} {about}"));
    }
    let Some(&latest) = feed.frames.last() else {
        return if online {
            let text = if radar {
                tr!("Radar: looking for the latest frame…").into()
            } else {
                tr!("{name}: looking for the latest frame…", name)
            };
            say(false, text, about.to_string())
        } else {
            let text = if radar {
                tr!("⚠ Radar: offline, no frames loaded").into()
            } else {
                tr!("{name}: offline, no frames loaded", name)
            };
            say(radar, text, format!("{} {about}", tr!("Go online to load it.")))
        };
    };
    let min = ((now_ms / 1000 - latest) / 60).max(0);
    let local = from_unix_local(latest.max(0) as u64);
    let (time, local) = (zulu(latest), format!("{:02}:{:02}", local.hour, local.minute));
    let as_of = if radar {
        tr!("Latest frame: radar as of {time} ({local} local).", time, local)
    } else {
        tr!("Latest frame: {name} as of {time} ({local} local).", name, time, local)
    };
    let detail = if online {
        format!("{as_of} {about}")
    } else {
        format!("{as_of} {} {about}", tr!("Offline: go online for newer frames."))
    };
    let age = match min {
        0..120 => tr!("{n} minute" | "{n} minutes" % min),
        _ => tr!("{n} hour" | "{n} hours" % min / 60),
    };
    match radar {
        false => say(false, tr!("{name}: latest frame is {age} old", name, age), detail),
        true if min >= CAUTION_MIN => say(true, tr!("⚠ Caution: latest radar frame is {age} old", age), detail),
        true => say(false, tr!("Latest radar frame is {age} old", age), detail),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Its frames 5 minutes apart, all loaded.
    fn feed(frames: usize) -> Feed {
        let frames: Vec<i64> = (0..frames as i64).map(|i| i * 300).collect();
        Feed {
            loaded: frames.iter().map(|t| (*t, true)).collect(),
            frames,
            ..Feed::new()
        }
    }

    #[test]
    fn plays_from_the_oldest_and_rests_on_the_newest() {
        let mut f = feed(3);
        assert_eq!(f.shown(), 2, "the newest");
        f.play(true);
        let mut seen = vec![f.shown()];
        for _ in 0..7 {
            f.advance();
            seen.push(f.shown());
        }
        assert_eq!(seen, [0, 1, 2, 2, 2, 2, 2, 0]);
        f.pick(1);
        assert!(!f.playing && f.shown() == 1);
        f.pick(2);
        f.frames.push(900);
        assert_eq!(f.shown(), 3, "the newest stays the newest");
        assert_eq!(feed(0).shown(), 0);
    }

    #[test]
    fn plays_only_the_frames_loaded_back_from_the_newest() {
        let mut f = feed(4);
        f.loaded.clear();
        f.play(true);
        assert_eq!(f.shown(), 3, "nothing older is loaded yet");
        f.report(&[(600, true), (300, true), (0, true)]);
        f.report(&[(300, false)]); // another map still waits for it
        f.take_reports();
        assert_eq!(f.first(), 2, "a gap ends the loop");
        f.report(&[(300, true)]);
        f.take_reports();
        assert_eq!(f.first(), 0);
        let mut seen = vec![];
        for _ in 0..8 {
            f.advance();
            seen.push(f.shown());
        }
        assert_eq!(seen, [3, 3, 3, 3, 0, 1, 2, 3], "it rests on the newest, then starts from the oldest loaded");
        f.report(&[(0, false)]); // panned: the oldest goes
        f.take_reports();
        assert_eq!(f.shown(), 3);
        f.frames.remove(0);
        f.take_reports();
        assert!(!f.loaded.contains_key(&0), "a frame that left the loop is forgotten");
    }

    #[test]
    fn hidden_frames_load_only_while_it_plays() {
        let all = super::super::overlays::offered(&[]);
        let What::Loop(l) = &all[1].what else { panic!() };
        let mut f = feed(3);
        assert_eq!(
            f.layers(l).map(|(l, on)| (l.name.to_string(), on)).collect::<Vec<_>>(),
            [("IemRadar@600".into(), true)]
        );
        f.play(true);
        assert_eq!(f.layers(l).filter(|(_, on)| *on).count(), 1);
        assert_eq!(f.layers(l).count(), 3);
    }

    #[test]
    fn old_radar_is_a_caution() {
        let all = super::super::overlays::offered(&[]);
        let (iem, mut f) = (&all[1], feed(2));
        let at = |f: &Feed, min: i64, online| advice(iem, f, (300 + min * 60) * 1000, online);
        assert_eq!(at(&f, 14, true).text, "Latest radar frame is 14 minutes old");
        let a = at(&f, 15, false);
        assert!(a.caution && a.text.starts_with("⚠ Caution") && a.detail.contains("Offline"));
        assert!(at(&f, 130, true).text.contains("2 hours"));
        f.refused_until_ms = Some(1_000_000);
        assert!(at(&f, 0, true).text.ends_with("trying again in 12 min"));
        assert!(at(&feed(0), 0, false).caution);
    }
}
