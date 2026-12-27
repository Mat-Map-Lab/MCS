//! Plays one source once, on the player's thread. mcs-video receives RTSP, UDP, WebRTC and MJPEG and
//! hands over the frames, and makes the requests of HLS streams and files; Windows decodes.

use mcs_ui::tr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mcs_video::{VideoEnd, VideoEndReason, WebStreamKind};
use serde_json::Value;

use super::form::is_device;
use super::mf::{Data, Decoder, Read, Reader, device_end};
use super::player::{File, Shared};
use super::source::{Device, Kind, Stream};
use super::{Codec, Picture, lost, unsupported};
use mcs_video::hls;
use mcs_video::nal::Setup;

/// Decoder errors in a row (a frame lost on the way can cause one) before giving up.
const MAX_ERRORS: u32 = 5;
/// mcs-video gives a stream up that nobody asks about for 20 s.
const ASK_EVERY: Duration = Duration::from_secs(1);
/// A file is fetched in parts of this size (mcs-video's most), the last few kept.
const BLOCK: u64 = 2 << 20;
const BLOCKS: usize = 4;
/// Later than this, the clock is set again instead of rushing through what is late.
const LATE: Duration = Duration::from_millis(500);

pub enum Stop {
    /// Nobody looks at it any more.
    Unwanted,
    End(VideoEnd),
}

impl From<VideoEnd> for Stop {
    fn from(e: VideoEnd) -> Self {
        Self::End(e)
    }
}

enum Record {
    Config { codec: String, description: Vec<u8> },
    Frame { key: bool, seconds: f64, data: Vec<u8> },
    Play(WebStreamKind),
    End(VideoEnd),
}

/// What `Videos::take` brings (crates/mcs-video/src/session.rs), little-endian: kind u8, key u8,
/// 0 u16, length u32, time f64 (µs), then `length` bytes.
fn records(mut bytes: &[u8]) -> Vec<Record> {
    let mut all = Vec::new();
    while let Some((head, rest)) = bytes.split_first_chunk::<16>() {
        let [kind, key, _, _, l0, l1, l2, l3, time @ ..] = *head;
        let length = u32::from_le_bytes([l0, l1, l2, l3]) as usize;
        let Some((data, rest)) = rest.split_at_checked(length) else { break };
        bytes = rest;
        let json = || serde_json::from_slice::<Value>(data).unwrap_or_default();
        let record = match kind {
            1 => {
                let c = json();
                let number = |v: &Value| v.as_u64().map(|n| n as u8);
                Record::Config {
                    codec: c.get("codec").and_then(Value::as_str).unwrap_or_default().into(),
                    description: c
                        .get("description")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(number)
                        .collect(),
                }
            }
            2 => Record::Frame {
                key: key == 1,
                seconds: f64::from_le_bytes(time) / 1e6,
                data: data.to_vec(),
            },
            3 => match serde_json::from_value(json()) {
                Ok(kind) => Record::Play(kind),
                Err(_) => continue,
            },
            4 => {
                let e = json();
                let reason = match e.get("reason").and_then(Value::as_str) {
                    Some("notAllowed") => VideoEndReason::NotAllowed,
                    Some("login") => VideoEndReason::Login,
                    Some("unsupported") => VideoEndReason::Unsupported,
                    _ => VideoEndReason::Lost,
                };
                let message = e.get("message").and_then(Value::as_str).unwrap_or_default().into();
                Record::End(VideoEnd { reason, message })
            }
            _ => continue,
        };
        all.push(record);
    }
    all
}

/// Turns the frames mcs-video hands over into pictures.
enum Frames {
    Waiting,
    Jpeg(Option<Picture>),
    Units {
        codec: Codec,
        setup: Setup,
        decoder: Option<Decoder>,
        need_key: bool,
        errors: u32,
    },
}

impl Frames {
    fn configure(codec: &str, description: &[u8]) -> Result<Self, VideoEnd> {
        if codec == "jpeg" {
            return Ok(Self::Jpeg(None));
        }
        let known = Codec::of(codec);
        let name = known.map_or_else(|| codec.to_string(), |c| c.label().into());
        let cannot = || {
            unsupported(tr!(
                "This computer can't decode {codec} video. Set the camera to H.264 if it can send that.",
                codec = name
            ))
        };
        let codec = known.ok_or_else(cannot)?;
        let setup = Setup::of(description, codec == Codec::H265).ok_or_else(cannot)?;
        let decoder = Decoder::new(codec).map_err(|e| {
            log::warn!("video: no {name} decoder: {e}");
            cannot()
        })?;
        Ok(Self::Units {
            codec,
            setup,
            decoder: Some(decoder),
            need_key: true,
            errors: 0,
        })
    }

    fn push(&mut self, key: bool, seconds: f64, data: Vec<u8>) -> Result<(), VideoEnd> {
        match self {
            Self::Waiting => {}
            // One broken picture is skipped: the next comes right after it.
            Self::Jpeg(p) => {
                if let Ok(i) = image::load_from_memory_with_format(&data, image::ImageFormat::Jpeg) {
                    *p = Some(Picture {
                        size: [i.width() as usize, i.height() as usize],
                        bytes: i.into_rgba8().into_raw(),
                        bgra: false,
                    });
                }
            }
            Self::Units { need_key: true, .. } if !key => {}
            Self::Units {
                codec,
                setup,
                decoder,
                need_key,
                ..
            } => {
                let data = setup.frame(key, data);
                let mut decode = || {
                    let d = match decoder {
                        Some(d) => d,
                        None => decoder.insert(Decoder::new(*codec)?),
                    };
                    d.push(&data, seconds)
                };
                let done = decode();
                *need_key = false;
                self.check(done)?;
            }
        }
        Ok(())
    }

    /// After an error: on with a new decoder from the next key frame, a few times.
    fn check<E: std::fmt::Display>(&mut self, done: Result<(), E>) -> Result<(), VideoEnd> {
        let (Err(e), Self::Units { decoder, need_key, errors, .. }) = (done, self) else {
            return Ok(());
        };
        (*decoder, *need_key) = (None, true);
        *errors += 1;
        if *errors >= MAX_ERRORS {
            log::warn!("video: the decoder failed: {e}");
            return Err(lost(tr!("The video can't be decoded.")));
        }
        Ok(())
    }

    fn take(&mut self) -> Result<Option<Picture>, VideoEnd> {
        let taken = match self {
            Self::Jpeg(p) => return Ok(p.take()),
            Self::Units { decoder: Some(d), .. } => d.take(),
            _ => return Ok(None),
        };
        match taken {
            Ok(p) => {
                if let (Some(_), Self::Units { errors, .. }) = (&p, self) {
                    *errors = 0;
                }
                Ok(p)
            }
            Err(e) => self.check(Err(e)).map(|()| None),
        }
    }
}

/// An open stream of mcs-video; closed when dropped.
struct Open<'a> {
    shared: &'a Shared,
    id: u32,
    runtime: tokio::runtime::Runtime,
    asked: Instant,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.shared.videos.close(self.id);
    }
}

impl Open<'_> {
    /// What arrived; waits up to a second for something.
    fn take(&mut self) -> Result<Vec<Record>, Stop> {
        self.asked = Instant::now();
        // Closed: by the player, which wants no more of it.
        let bytes = self.runtime.block_on(self.shared.videos.take(self.id)).map_err(|_| Stop::Unwanted)?;
        Ok(records(&bytes))
    }

    /// While something else than its frames plays: whether to go on. Asks for its end now and then.
    fn alive(&mut self) -> Result<(), Stop> {
        if !self.shared.wanted() {
            return Err(Stop::Unwanted);
        }
        if self.asked.elapsed() < ASK_EVERY {
            return Ok(());
        }
        self.asked = Instant::now();
        let ask = async { tokio::time::timeout(Duration::from_millis(1), self.shared.videos.take(self.id)).await };
        let bytes = match self.runtime.block_on(ask) {
            Ok(b) => b.map_err(|_| Stop::Unwanted)?,
            Err(_) => return Ok(()),
        };
        self.end_in(records(&bytes))
    }

    fn end_in(&self, all: Vec<Record>) -> Result<(), Stop> {
        let end = all.into_iter().find_map(|r| if let Record::End(e) = r { Some(e) } else { None });
        end.map_or(Ok(()), |e| Err(e.into()))
    }

    /// Something of it failed: mcs-video may know a better reason (a refused login).
    fn failed(&mut self, why: String) -> Stop {
        self.asked = Instant::now() - ASK_EVERY;
        self.alive().err().unwrap_or_else(|| lost(why).into())
    }

    /// Wait until then; false: a button was pressed meanwhile.
    fn wait_until(&mut self, at: Instant) -> Result<bool, Stop> {
        loop {
            self.alive()?;
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(true);
            }
            if self.shared.wait(left.min(ASK_EVERY)) {
                return Ok(false);
            }
        }
    }
}

/// When a frame is due: the first one now, the others as far from it as their times say.
#[derive(Default)]
struct Clock(Option<(Instant, f64)>);

impl Clock {
    fn due(&mut self, seconds: f64) -> Instant {
        let now = Instant::now();
        if let Some((start, first)) = self.0 {
            let after = Duration::try_from_secs_f64(seconds - first).unwrap_or_default();
            // A jump forward in the times is no reason to wait for minutes.
            if start + after + LATE > now && start + after < now + Duration::from_secs(5) {
                return start + after;
            }
        }
        self.0 = Some((now, seconds));
        now
    }
}

/// Until it ends by itself or nobody wants it.
pub fn play(shared: &Shared, stream: &Stream) -> Stop {
    let done = match stream.kind {
        Kind::Device => device(shared, &stream.device),
        _ => receive(shared, stream),
    };
    done.err().unwrap_or(Stop::Unwanted)
}

fn device(shared: &Shared, chosen: &Device) -> Result<(), Stop> {
    let mut reader = Reader::device(|id, name| is_device(chosen, id, name)).map_err(|e| device_end(&e))?;
    while shared.wanted() {
        match reader.read().map_err(|e| device_end(&e))? {
            Read::Frame(_, sample) => shared.show(reader.picture(&sample).map_err(|e| device_end(&e))?),
            Read::Nothing => {}
            Read::End => return Err(lost(tr!("The device was disconnected.")).into()),
        }
    }
    Err(Stop::Unwanted)
}

fn receive(shared: &Shared, stream: &Stream) -> Result<(), Stop> {
    let Some(source) = stream.to_open() else { return Err(Stop::Unwanted) };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .map_err(|e| lost(e.to_string()))?;
    let mut open = Open {
        shared,
        id: shared.videos.open(source),
        runtime,
        asked: Instant::now(),
    };
    shared.opened(open.id);
    let mut frames = Frames::Waiting;
    while shared.wanted() {
        for r in open.take()? {
            match r {
                Record::Config { codec, description } => frames = Frames::configure(&codec, &description)?,
                Record::Frame { key, seconds, data } => frames.push(key, seconds, data)?,
                Record::End(e) => return Err(e.into()),
                Record::Play(WebStreamKind::Hls) => return hls(&mut open, stream),
                Record::Play(WebStreamKind::File) => return file(&mut open),
                // Received by mcs-video: their frames come instead.
                Record::Play(WebStreamKind::Mjpeg | WebStreamKind::Webrtc) => {}
            }
        }
        // Of several that waited, only the newest is worth showing.
        if let Some(p) = frames.take()? {
            shared.show(p);
        }
    }
    Err(Stop::Unwanted)
}

/// Seconds from a piece's first frame. In a piece of an MP4, Windows can count from the stream's
/// beginning for the first one, and from the piece's for the others.
fn since_first(first: &mut Option<f64>, t: f64) -> f64 {
    let from = first.get_or_insert(t);
    if t < *from {
        *from = 0.0;
    }
    t - *from
}

fn hls(open: &mut Open<'_>, stream: &Stream) -> Result<(), Stop> {
    let mut url = stream
        .to_open()
        .and_then(|s| match s {
            mcs_video::VideoSource::Web { address, .. } => url::Url::parse(&address.url).ok(),
            _ => None,
        })
        .ok_or_else(|| unsupported(tr!("The address is not valid.")))?;
    // mcs-video adds the login itself, only for the server it is for.
    let _ = (url.set_username(""), url.set_password(None));
    let pieces = hls::pieces(open.shared.videos.clone(), open.id, url);
    let mut clock = Clock::default();
    // Each piece's times begin where it likes: the end of the last one is the beginning of the next.
    let mut end = 0.0;
    loop {
        let piece = match pieces.recv_timeout(ASK_EVERY / 4) {
            Ok(Ok(p)) => p,
            Ok(Err(why)) => return Err(open.failed(why)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                open.alive()?;
                continue;
            }
            // A recording's end: its last picture stays.
            Err(_) => loop {
                open.wait_until(Instant::now() + ASK_EVERY)?;
            },
        };
        let kind = if piece.first() == Some(&0x47) { "video/MP2T" } else { "video/mp4" };
        let cannot = |e: &dyn std::fmt::Display| {
            log::warn!("video: a piece of an HLS stream can't be decoded: {e}");
            unsupported(tr!("This HLS stream can't be decoded on this computer."))
        };
        let mut reader = Reader::open(Data::memory(piece), kind).map_err(|e| cannot(&e))?;
        let (begin, mut first, mut last, mut frame) = (end, None, end, 0.0);
        loop {
            match reader.read().map_err(|e| cannot(&e))? {
                Read::Frame(t, sample) => {
                    let at = (begin + since_first(&mut first, t)).max(last);
                    (frame, last) = (at - last, at);
                    open.wait_until(clock.due(at))?;
                    open.shared.show(reader.picture(&sample).map_err(|e| cannot(&e))?);
                }
                Read::Nothing => open.alive()?,
                Read::End => break,
            }
        }
        end = last + frame.clamp(0.0, 0.2);
    }
}

fn file(open: &mut Open<'_>) -> Result<(), Stop> {
    let (videos, id) = (Arc::clone(&open.shared.videos), open.id);
    let part = |first: u64| {
        let range = format!("bytes={first}-{}", first + BLOCK - 1);
        videos.file_part(id, Some(&range))
    };
    let head = part(0).map_err(|e| open.failed(e))?;
    let size = head.content_range.rsplit_once('/').and_then(|(_, s)| s.trim().parse::<u64>().ok());
    let Some(size) = size else {
        return Err(unsupported(tr!("The server can't send this video in parts, which MCS needs to play it.")).into());
    };
    let mut blocks = vec![(0, head.bytes)];
    let videos = Arc::clone(&open.shared.videos);
    let data = Data::new(size, move |at, out| {
        if at >= size {
            return Ok(0);
        }
        let first = at / BLOCK * BLOCK;
        let i = match blocks.iter().position(|(f, _)| *f == first) {
            Some(i) => i,
            None => {
                let range = format!("bytes={first}-{}", first + BLOCK - 1);
                let part = videos.file_part(id, Some(&range)).map_err(std::io::Error::other)?;
                if blocks.len() >= BLOCKS {
                    blocks.remove(0);
                }
                blocks.push((first, part.bytes));
                blocks.len() - 1
            }
        };
        // Not "nothing more to read", which would end the video.
        let (_, block) = blocks.get(i).ok_or_else(|| std::io::Error::other("that part isn't there"))?;
        let mut rest = block.get((at - first) as usize..).unwrap_or_default();
        std::io::Read::read(&mut rest, out)
    });
    let mut reader = Reader::open(data, &head.content_type).map_err(|e| {
        log::warn!("video: the file can't be played: {e}");
        open.failed(String::new());
        unsupported(tr!("This video file can't be played."))
    })?;
    let length = reader.duration().unwrap_or(0.0);
    let mut clock = Clock::default();
    // Frames before the place asked for are decoded, not shown.
    let mut from = 0.0;
    let mut ended = false;
    // The picture at a new place, also while paused.
    let mut one = true;
    open.shared.file(File { length, ..File::default() });
    loop {
        open.alive()?;
        let asked = open.shared.take_file();
        let again = ended && !asked.paused && asked.seek.is_none();
        if let Some(to) = asked.seek.or(again.then_some(0.0)) {
            reader.seek(to).map_err(|e| open.failed(e.to_string()))?;
            (from, ended, one, clock) = (to, false, true, Clock::default());
        }
        if ended || (asked.paused && !one) {
            clock = Clock::default();
            open.wait_until(Instant::now() + ASK_EVERY / 4)?;
            continue;
        }
        match reader.read().map_err(|e| open.failed(e.to_string()))? {
            Read::Frame(t, _) if t + 0.001 < from => {}
            Read::Frame(t, sample) => {
                if !one && !open.wait_until(clock.due(t))? {
                    // Paused before its time: it is where playing goes on.
                    if open.shared.is_paused() {
                        reader.seek(t).map_err(|e| open.failed(e.to_string()))?;
                        from = t;
                    }
                    continue;
                }
                one = false;
                open.shared.show(reader.picture(&sample).map_err(|e| open.failed(e.to_string()))?);
                open.shared.file_at(t);
            }
            Read::Nothing => {}
            Read::End => {
                ended = true;
                open.shared.file_ended(length);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_mcs_video_brings() {
        let mut b = Vec::new();
        let mut put = |kind: u8, key: u8, us: f64, data: &[u8]| {
            b.extend([kind, key, 0, 0]);
            b.extend((data.len() as u32).to_le_bytes());
            b.extend(us.to_le_bytes());
            b.extend(data);
        };
        put(1, 0, 0.0, br#"{"codec":"avc1.64001f","description":[1,2]}"#);
        put(2, 1, 5e5, &[9, 8]);
        put(3, 0, 0.0, br#""hls""#);
        put(4, 0, 0.0, br#"{"reason":"login","message":"No."}"#);
        b.extend([2, 0, 0, 0, 99, 0, 0]);
        let all = records(&b);
        assert!(matches!(&all[0], Record::Config { codec, description } if codec == "avc1.64001f" && *description == [1, 2]));
        assert!(matches!(&all[1], Record::Frame { key: true, seconds, data } if *seconds == 0.5 && *data == [9, 8]));
        assert!(matches!(all[2], Record::Play(WebStreamKind::Hls)));
        assert!(matches!(&all[3], Record::End(e) if e.reason == VideoEndReason::Login && e.message == "No."));
        assert_eq!(all.len(), 4, "one cut off is left out");
    }

    #[test]
    fn a_piece_whose_times_begin_anew_after_its_first_frame() {
        let mut first = None;
        assert_eq!([3.0, 0.25, 0.5].map(|t| since_first(&mut first, t)), [0.0, 0.25, 0.5]);
        let mut first = None;
        assert_eq!([0.75, 1.0].map(|t| since_first(&mut first, t)), [0.0, 0.25]);
    }

    #[test]
    fn frames_are_as_far_apart_as_their_times() {
        let mut c = Clock::default();
        let first = c.due(100.0);
        assert_eq!(c.due(100.2) - first, Duration::from_millis(200));
        let jumped = c.due(9000.0);
        assert!(jumped - first < Duration::from_millis(100), "not after hours");
        assert_eq!(c.due(9000.1) - jumped, Duration::from_millis(100));
    }
}
