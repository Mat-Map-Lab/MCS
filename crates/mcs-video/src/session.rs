//! One open stream: the queue between the thread that receives it and the panel that shows it.
//!
//! The panel takes everything waiting in one answer, a list of records, little-endian:
//! `kind u8, key u8, 0 u16, length u32, time f64 (µs)`, then `length` bytes. Kinds: [`CONFIG`]
//! (JSON, [`VideoConfig`]), [`FRAME`] (`key`: 1 when it can be decoded without those before it),
//! [`PLAY`] (JSON, a [`WebStreamKind`] the WebView plays itself), [`END`] (JSON, [`VideoEnd`]; the
//! last one). The UI reads them in `src/panels/video/records.ts`.
//!
//! Live video that waits is worthless: when the panel falls behind, the waiting frames are dropped
//! and the queue goes on from the next key frame.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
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

pub(crate) struct Session {
    queue: Mutex<Queue>,
    arrived: Notify,
    stopping: AtomicBool,
    stopped: Notify,
    /// A web stream's address, for the requests its player makes.
    target: Mutex<Option<std::sync::Arc<Target>>>,
    /// Run once the panel closed the stream, on a thread of its own.
    on_stop: Mutex<Option<OnStop>>,
}

type OnStop = Box<dyn FnOnce() + Send>;

impl Default for Session {
    fn default() -> Self {
        Session {
            queue: Mutex::new(Queue {
                records: VecDeque::new(),
                skipping: false,
                ended: false,
                taken: Instant::now(),
            }),
            arrived: Notify::new(),
            stopping: AtomicBool::new(false),
            stopped: Notify::new(),
            target: Mutex::new(None),
            on_stop: Mutex::new(None),
        }
    }
}

impl Session {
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

    pub fn config(&self, c: &VideoConfig) {
        self.push(CONFIG, serde_json::to_vec(c).unwrap_or_default());
    }

    /// The WebView plays this one: `target` is kept for its requests.
    pub fn play(&self, kind: WebStreamKind, target: Target) {
        *self.target.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::sync::Arc::new(target));
        self.push(PLAY, serde_json::to_vec(&kind).unwrap_or_default());
    }

    pub fn target(&self) -> Option<std::sync::Arc<Target>> {
        self.target.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn end(&self, end: VideoEnd) {
        if !self.stopping() {
            log::info!("video: ended ({:?})", end.reason);
        }
        self.push(END, serde_json::to_vec(&end).unwrap_or_default());
    }

    /// Queue a frame. `alone`: every frame can be decoded alone (JPEG), so only the newest waits.
    /// False: nobody wants more.
    pub fn frame(&self, key: bool, alone: bool, time_us: f64, bytes: Vec<u8>) -> bool {
        if self.stopping() || self.abandoned() {
            return false;
        }
        let mut q = self.queue();
        let waiting = q.records.iter().filter(|r| r.kind == FRAME);
        let (count, size) = waiting.fold((0, 0), |(n, b), r| (n + 1, b + r.bytes.len()));
        if alone || count >= MAX_FRAMES || size + bytes.len() > MAX_BYTES {
            q.records.retain(|r| r.kind != FRAME);
            q.skipping |= !alone;
        }
        if q.skipping && !key {
            return true;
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
        true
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

    pub fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        self.stopped.notify_one();
        let then = self.on_stop.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(f) = then {
            let _ = std::thread::Builder::new().name("video-goodbye".into()).spawn(f);
        }
    }

    /// What to do when the panel closes the stream (now, if it already has).
    pub fn on_stop(&self, f: impl FnOnce() + Send + 'static) {
        *self.on_stop.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(f));
        if self.stopping() {
            self.stop();
        }
    }

    /// Resolves when the panel closed the stream.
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
        assert_eq!(read(&s.take().await), [(CONFIG, false, b'{'), (FRAME, true, 202), (FRAME, false, 203)]);
    }

    #[tokio::test]
    async fn only_the_newest_picture_waits() {
        let s = Session::default();
        s.frame(true, true, 0.0, vec![1]);
        s.frame(true, true, 0.0, vec![2]);
        assert_eq!(read(&s.take().await), [(FRAME, true, 2)]);
    }

    #[tokio::test]
    async fn nothing_follows_the_end() {
        let s = Session::default();
        s.end(VideoEnd::lost("first"));
        s.end(VideoEnd::lost("second"));
        assert_eq!(read(&s.take().await).len(), 1);
        s.stop();
        assert!(!s.frame(true, false, 0.0, vec![1]));
    }
}
