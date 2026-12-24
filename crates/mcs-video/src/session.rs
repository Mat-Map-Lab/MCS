//! One open stream: the queues between the thread that receives it and the panels that show it.
//!
//! A panel takes everything waiting in one answer, a list of records, little-endian:
//! `kind u8, key u8, 0 u16, length u32, time f64 (µs)`, then `length` bytes. Kinds: [`CONFIG`]
//! (JSON, [`VideoConfig`]), [`FRAME`] (`key`: 1 when it can be decoded without those before it),
//! [`PLAY`] (JSON, a [`WebStreamKind`] the WebView plays itself), [`END`] (JSON, [`VideoEnd`]; the
//! last one). The UI reads them in `src/panels/video/records.ts`.
//!
//! Live video that waits is worthless: when the panel falls behind, the waiting frames are dropped
//! and the queue goes on from the next key frame.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::{Target, VideoConfig, VideoEnd, WebStreamKind};

pub const CONFIG: u8 = 1;
pub const FRAME: u8 = 2;
pub const PLAY: u8 = 3;
pub const END: u8 = 4;

/// Frames that wait at most: about two seconds of video.
const MAX_FRAMES: usize = 60;
const MAX_BYTES: usize = 16 << 20;
/// The panel asks at least every second; silent this long, it is gone.
const ABANDONED: Duration = Duration::from_secs(20);
/// How long [`Session::take`] waits for something to arrive.
const WAIT: Duration = Duration::from_secs(1);

struct Record {
    kind: u8,
    key: bool,
    time_us: f64,
    bytes: Vec<u8>,
}

struct Queue {
    records: VecDeque<Record>,
    /// Dropping frames until the next key frame.
    skipping: bool,
    ended: bool,
    taken: Instant,
}

type Goodbye = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Leaving {
    left: bool,
    /// Run once the panel closed the stream, on a thread of its own.
    then: Vec<Goodbye>,
}

/// One panel watching: what waits for it.
pub(crate) struct Viewer {
    queue: Mutex<Queue>,
    arrived: Notify,
    leaving: Mutex<Leaving>,
}

impl Viewer {
    fn new() -> Self {
        Viewer {
            queue: Mutex::new(Queue {
                records: VecDeque::new(),
                skipping: false,
                ended: false,
                taken: Instant::now(),
            }),
            arrived: Notify::new(),
            leaving: Mutex::default(),
        }
    }

    /// What to do when this panel closes the stream (now, if it already has).
    pub fn on_leave(&self, f: impl FnOnce() + Send + 'static) {
        let mut l = self.leaving.lock().unwrap_or_else(|e| e.into_inner());
        l.then.push(Box::new(f));
        if l.left {
            Self::goodbye(&mut l);
        }
    }

    fn left(&self) {
        let mut l = self.leaving.lock().unwrap_or_else(|e| e.into_inner());
        l.left = true;
        Self::goodbye(&mut l);
    }

    fn goodbye(l: &mut Leaving) {
        let then = std::mem::take(&mut l.then);
        if !then.is_empty() {
            let run = move || then.into_iter().for_each(|f| f());
            let _ = std::thread::Builder::new().name("video-goodbye".into()).spawn(run);
        }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, kind: u8, bytes: Vec<u8>) {
        let mut q = self.queue();
        if q.ended {
            return;
        }
        q.ended = kind == END;
        q.records.push_back(Record {
            kind,
            key: false,
            time_us: 0.0,
            bytes,
        });
        drop(q);
        self.arrived.notify_one();
    }

    fn frame(&self, key: bool, alone: bool, time_us: f64, bytes: Vec<u8>) {
        let mut q = self.queue();
        let waiting = q.records.iter().filter(|r| r.kind == FRAME);
        let (count, size) = waiting.fold((0, 0), |(n, b), r| (n + 1, b + r.bytes.len()));
        if alone || count >= MAX_FRAMES || size + bytes.len() > MAX_BYTES {
            q.records.retain(|r| r.kind != FRAME);
            q.skipping |= !alone;
        }
        if q.skipping && !key {
            return;
        }
        q.skipping = false;
        q.records.push_back(Record {
            kind: FRAME,
            key,
            time_us,
            bytes,
        });
        drop(q);
        self.arrived.notify_one();
    }

    pub async fn take(&self) -> Vec<u8> {
        self.queue().taken = Instant::now();
        if self.queue().records.is_empty() {
            let _ = tokio::time::timeout(WAIT, self.arrived.notified()).await;
        }
        let mut q = self.queue();
        q.taken = Instant::now();
        let mut out = Vec::with_capacity(q.records.iter().map(|r| 16 + r.bytes.len()).sum());
        for r in q.records.drain(..) {
            out.extend_from_slice(&[r.kind, u8::from(r.key), 0, 0]);
            out.extend_from_slice(&(r.bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(&r.time_us.to_le_bytes());
            out.extend_from_slice(&r.bytes);
        }
        out
    }

    pub fn abandoned(&self) -> bool {
        self.queue().taken.elapsed() > ABANDONED
    }
}

#[derive(Default)]
struct Viewers {
    all: Vec<Arc<Viewer>>,
    /// The last [`CONFIG`], for one that joins later.
    config: Option<Vec<u8>>,
    ended: bool,
}

/// One stream being received, for every panel that watches it (one connection: some cameras take
/// only one or two viewers).
#[derive(Default)]
pub(crate) struct Session {
    viewers: Mutex<Viewers>,
    stopping: AtomicBool,
    stopped: Notify,
    /// A web stream's address, for the requests its player makes.
    target: Mutex<Option<Arc<Target>>>,
}

impl Session {
    fn viewers(&self) -> MutexGuard<'_, Viewers> {
        self.viewers.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One more panel. None: it has ended, or the WebView plays it (each player then makes its own
    /// requests, and a WebRTC server ends each separately).
    pub fn join(&self) -> Option<Arc<Viewer>> {
        let mut v = self.viewers();
        if v.ended || self.stopping() || self.target().is_some() {
            return None;
        }
        let viewer = Arc::new(Viewer::new());
        if let Some(config) = &v.config {
            viewer.push(CONFIG, config.clone());
            // It can only begin at a key frame.
            viewer.queue().skipping = true;
        }
        v.all.push(viewer.clone());
        Some(viewer)
    }

    /// A panel closed it; the last one stops it.
    pub fn leave(&self, viewer: &Arc<Viewer>) {
        let mut v = self.viewers();
        v.all.retain(|o| !Arc::ptr_eq(o, viewer));
        let last = v.all.is_empty();
        drop(v);
        viewer.left();
        if last {
            self.stop();
        }
    }

    pub fn config(&self, c: &VideoConfig) {
        let bytes = serde_json::to_vec(c).unwrap_or_default();
        let mut v = self.viewers();
        v.all.iter().for_each(|o| o.push(CONFIG, bytes.clone()));
        v.config = Some(bytes);
    }

    /// The WebView plays this one: `target` is kept for its requests.
    pub fn play(&self, kind: WebStreamKind, target: Target) {
        let v = self.viewers();
        *self.target.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(target));
        let bytes = serde_json::to_vec(&kind).unwrap_or_default();
        v.all.iter().for_each(|o| o.push(PLAY, bytes.clone()));
    }

    pub fn target(&self) -> Option<Arc<Target>> {
        self.target.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn end(&self, end: VideoEnd) {
        if !self.stopping() {
            log::info!("video: ended ({:?})", end.reason);
        }
        let bytes = serde_json::to_vec(&end).unwrap_or_default();
        let mut v = self.viewers();
        v.ended = true;
        v.all.iter().for_each(|o| o.push(END, bytes.clone()));
    }

    /// Queue a frame. `alone`: every frame can be decoded alone (JPEG), so only the newest waits.
    /// False: nobody wants more.
    pub fn frame(&self, key: bool, alone: bool, time_us: f64, bytes: Vec<u8>) -> bool {
        if self.stopping() || self.abandoned() {
            return false;
        }
        let v = self.viewers();
        if let Some((last, others)) = v.all.split_last() {
            others.iter().for_each(|o| o.frame(key, alone, time_us, bytes.clone()));
            last.frame(key, alone, time_us, bytes);
        }
        true
    }

    /// No panel asks any more.
    pub fn abandoned(&self) -> bool {
        self.viewers().all.iter().all(|o| o.abandoned())
    }

    pub fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        self.stopped.notify_one();
    }

    /// Resolves when the last panel closed the stream.
    pub async fn stopped(&self) {
        if !self.stopping() {
            self.stopped.notified().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (kind, key, first byte) of each record.
    fn read(b: &[u8]) -> Vec<(u8, bool, u8)> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
            out.push((b[i], b[i + 1] == 1, b[i + 16]));
            i += 16 + len;
        }
        out
    }

    #[tokio::test]
    async fn a_panel_that_falls_behind_goes_on_from_a_key_frame() {
        let s = Session::default();
        let v = s.join().unwrap();
        s.config(&VideoConfig {
            codec: "avc1".into(),
            description: vec![],
        });
        for i in 0..MAX_FRAMES as u8 {
            assert!(s.frame(i == 0, false, 0.0, vec![i]));
        }
        // One too many: all are dropped, and so are the ones that need them.
        s.frame(false, false, 0.0, vec![200]);
        s.frame(false, false, 0.0, vec![201]);
        s.frame(true, false, 0.0, vec![202]);
        s.frame(false, false, 0.0, vec![203]);
        assert_eq!(read(&v.take().await), [(CONFIG, false, b'{'), (FRAME, true, 202), (FRAME, false, 203)]);
    }

    #[tokio::test]
    async fn only_the_newest_picture_waits() {
        let s = Session::default();
        let v = s.join().unwrap();
        s.frame(true, true, 0.0, vec![1]);
        s.frame(true, true, 0.0, vec![2]);
        assert_eq!(read(&v.take().await), [(FRAME, true, 2)]);
    }

    #[tokio::test]
    async fn nothing_follows_the_end() {
        let s = Session::default();
        let v = s.join().unwrap();
        s.end(VideoEnd::lost("first"));
        s.end(VideoEnd::lost("second"));
        assert_eq!(read(&v.take().await).len(), 1);
        s.stop();
        assert!(!s.frame(true, false, 0.0, vec![1]));
    }

    #[tokio::test]
    async fn one_that_joins_later_gets_the_setup_and_begins_at_a_key_frame() {
        let s = Session::default();
        let first = s.join().unwrap();
        s.config(&VideoConfig {
            codec: "avc1".into(),
            description: vec![],
        });
        s.frame(true, false, 0.0, vec![1]);
        let second = s.join().unwrap();
        s.frame(false, false, 0.0, vec![2]);
        s.frame(true, false, 0.0, vec![3]);
        assert_eq!(
            read(&first.take().await),
            [(CONFIG, false, b'{'), (FRAME, true, 1), (FRAME, false, 2), (FRAME, true, 3)]
        );
        assert_eq!(read(&second.take().await), [(CONFIG, false, b'{'), (FRAME, true, 3)]);
        // One leaves: the other goes on. The last one stops it, and nobody joins after that.
        s.leave(&first);
        assert!(s.frame(false, false, 0.0, vec![4]));
        assert_eq!(read(&second.take().await), [(FRAME, false, 4)]);
        s.leave(&second);
        assert!(s.stopping() && s.join().is_none());
    }

    /// Two panels that joined before the stream was known to be WebRTC each have a session on the
    /// server.
    #[test]
    fn what_a_panel_leaves_behind_is_ended_when_that_one_leaves() {
        let s = Session::default();
        let (first, second) = (s.join().unwrap(), s.join().unwrap());
        let (said, heard) = std::sync::mpsc::channel();
        for (viewer, name) in [(&first, 1), (&second, 2)] {
            let said = said.clone();
            viewer.on_leave(move || said.send(name).unwrap());
        }
        let wait = std::time::Duration::from_secs(5);
        s.leave(&first);
        assert_eq!(heard.recv_timeout(wait), Ok(1));
        assert!(heard.try_recv().is_err() && !s.stopping());
        // The answer came after it had left.
        first.on_leave(move || said.send(3).unwrap());
        assert_eq!(heard.recv_timeout(wait), Ok(3));
        s.leave(&second);
        assert_eq!(heard.recv_timeout(wait), Ok(2));
    }
}
