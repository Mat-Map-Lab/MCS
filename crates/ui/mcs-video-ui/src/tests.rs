//! With made-up video, encoded here by Windows, over 127.0.0.1 only.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, UdpSocket};
use std::sync::Arc;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

use windows::Win32::Media::MediaFoundation::*;
use windows::core::HSTRING;

use super::mf::{Data, Decoder, Media, Read, Reader};
use super::*;
use mcs_video::nal;

const FPS: u32 = 30;

/// Red above, blue below, a white block that moves to the right.
fn scene(w: usize, h: usize, n: usize) -> Vec<u8> {
    let mut nv12 = Vec::with_capacity(w * h * 3 / 2);
    let block = (n * 8) % (w - w / 8);
    for y in 0..h {
        for x in 0..w {
            let white = y < h / 4 && (block..block + w / 8).contains(&x);
            nv12.push(if white {
                235
            } else if y < h / 2 {
                81
            } else {
                41
            });
        }
    }
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let white = y < h / 8 && (block..block + w / 8).contains(&(x * 2));
            nv12.extend(if white {
                [128, 128]
            } else if y < h / 4 {
                [90, 240]
            } else {
                [240, 110]
            });
        }
    }
    nv12
}

fn sample(w: usize, h: usize, n: usize) -> IMFSample {
    let bytes = scene(w, h, n);
    unsafe {
        let b = MFCreateMemoryBuffer(bytes.len() as u32).unwrap();
        let mut at = std::ptr::null_mut();
        b.Lock(&mut at, None, None).unwrap();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
        b.Unlock().unwrap();
        b.SetCurrentLength(bytes.len() as u32).unwrap();
        let s = MFCreateSample().unwrap();
        s.AddBuffer(&b).unwrap();
        let each = 10_000_000 / i64::from(FPS);
        s.SetSampleTime(n as i64 * each).unwrap();
        s.SetSampleDuration(each).unwrap();
        s
    }
}

fn kind(subtype: &windows::core::GUID, w: usize, h: usize) -> IMFMediaType {
    unsafe {
        let t = MFCreateMediaType().unwrap();
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
        t.SetGUID(&MF_MT_SUBTYPE, subtype).unwrap();
        t.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64).unwrap();
        t.SetUINT64(&MF_MT_FRAME_RATE, u64::from(FPS) << 32 | 1).unwrap();
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).unwrap();
        t.SetUINT32(&MF_MT_AVG_BITRATE, 2_000_000).unwrap();
        t
    }
}

fn mp4(w: usize, h: usize, frames: usize) -> Vec<u8> {
    encoded(false, w, h, frames).unwrap()
}

/// None: this PC has no encoder for it.
fn encoded(h265: bool, w: usize, h: usize, frames: usize) -> Option<Vec<u8>> {
    let name = format!("mcs-native-video-{}-{:?}.mp4", std::process::id(), std::thread::current().id());
    let path = std::env::temp_dir().join(name.replace(['(', ')'], ""));
    unsafe {
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, None).unwrap();
        let to = kind(if h265 { &MFVideoFormat_HEVC } else { &MFVideoFormat_H264 }, w, h);
        if !h265 {
            to.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32).unwrap();
        }
        let i = writer.AddStream(&to).unwrap();
        if writer.SetInputMediaType(i, &kind(&MFVideoFormat_NV12, w, h), None).is_err() {
            drop(writer);
            let _ = std::fs::remove_file(path);
            return None;
        }
        writer.BeginWriting().unwrap();
        for n in 0..frames {
            writer.WriteSample(i, &sample(w, h, n)).unwrap();
        }
        writer.Finalize().unwrap();
    }
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    Some(bytes)
}

/// The frames of an MP4 as they are in it, and its avcC or hvcC box.
fn units(mp4: Vec<u8>, h265: bool) -> (Vec<u8>, Vec<Vec<u8>>) {
    let at = mp4.windows(4).position(|w| w == if h265 { b"hvcC" } else { b"avcC" }).unwrap();
    let size = u32::from_be_bytes(mp4[at - 4..at].try_into().unwrap()) as usize;
    let avcc = mp4[at + 4..at - 4 + size].to_vec();
    // One track, so its data is the frames one after another; a slice begins each.
    let at = mp4.windows(4).position(|w| w == b"mdat").unwrap();
    let size = u32::from_be_bytes(mp4[at - 4..at].try_into().unwrap()) as usize;
    // Windows leaves room for a longer size after the name.
    let mut rest = &mp4[at + 12..at - 4 + size];
    let (mut frames, mut frame, mut sliced) = (Vec::new(), Vec::new(), false);
    while let Some((len, after)) = rest.split_first_chunk::<4>() {
        let n = u32::from_be_bytes(*len) as usize;
        let Some((unit, after)) = after.split_at_checked(n).filter(|(u, _)| !u.is_empty()) else {
            break;
        };
        rest = after;
        let slice = if h265 { unit[0] >> 1 < 32 } else { matches!(unit[0] & 0x1f, 1 | 5) };
        // The top bit after the header: the first slice of a picture.
        if sliced && (!slice || unit[1 + usize::from(h265)] & 0x80 != 0) {
            frames.push(std::mem::take(&mut frame));
            sliced = false;
        }
        sliced |= slice;
        frame.extend_from_slice(len);
        frame.extend_from_slice(unit);
    }
    frames.push(frame);
    (avcc, frames)
}

fn annex_b(mp4: Vec<u8>) -> Vec<Vec<u8>> {
    let (avcc, frames) = units(mp4, false);
    let setup = nal::Setup::of(&avcc, false).unwrap();
    frames.into_iter().enumerate().map(|(i, f)| setup.frame(i == 0, f)).collect()
}

fn color(p: &Picture, x: f32, y: f32) -> [u8; 3] {
    let (x, y) = ((p.size[0] as f32 * x) as usize, (p.size[1] as f32 * y) as usize);
    let i = (y * p.size[0] + x) * 4;
    assert_eq!(p.bytes[i + 3], 255);
    if p.bgra {
        [p.bytes[i + 2], p.bytes[i + 1], p.bytes[i]]
    } else {
        [p.bytes[i], p.bytes[i + 1], p.bytes[i + 2]]
    }
}

/// Red above, blue below: the colors and the way up are right.
fn assert_scene(p: &Picture, size: [usize; 2]) {
    assert_eq!(p.size, size);
    let (above, below) = (color(p, 0.95, 0.4), color(p, 0.95, 0.9));
    assert!(above[0] > 200 && above[1] < 60 && above[2] < 60, "{above:?}");
    assert!(below[2] > 200 && below[0] < 60 && below[1] < 60, "{below:?}");
}

#[test]
fn h264_frames_become_pictures() {
    let _media = Media::start().unwrap();
    for (w, h) in [(320, 180), (1920, 1080)] {
        let frames = annex_b(mp4(w, h, 12));
        assert_eq!(frames.len(), 12);
        let mut d = Decoder::new(Codec::H264).unwrap();
        let (mut shown, mut first) = (0, None);
        let began = Instant::now();
        for (i, f) in frames.iter().enumerate() {
            d.push(f, i as f64 / f64::from(FPS)).unwrap();
            if let Some(p) = d.take().unwrap() {
                assert_scene(&p, [w, h]);
                first.get_or_insert(i);
                shown += 1;
            }
        }
        println!("{w}x{h}: {shown} pictures, the first after frame {first:?}, {:?} each", began.elapsed() / 12);
        assert!(shown >= 11 && first <= Some(1), "each comes out at once: {shown} {first:?}");
    }
}

#[test]
fn h265_frames_become_pictures() {
    let _media = Media::start().unwrap();
    // Both come with Windows' HEVC extension or the graphics driver, or not at all.
    let (Some(video), Ok(mut d)) = (encoded(true, 640, 360, 12), Decoder::new(Codec::H265)) else {
        println!("no H.265 on this PC: not tested");
        return;
    };
    let (hvcc, frames) = units(video, true);
    let setup = nal::Setup::of(&hvcc, true).unwrap();
    let mut shown = 0;
    for (i, f) in frames.into_iter().enumerate() {
        d.push(&setup.frame(i == 0, f), i as f64 / f64::from(FPS)).unwrap();
        if let Some(p) = d.take().unwrap() {
            assert_scene(&p, [640, 360]);
            shown += 1;
        }
    }
    println!("H.265: {shown} pictures of 12");
    assert!(shown > 0);
}

fn first_frame(r: &mut Reader) -> (f64, Picture) {
    loop {
        match r.read().unwrap() {
            Read::Frame(t, s) => return (t, r.picture(&s).unwrap()),
            Read::Nothing => {}
            Read::End => panic!("no frame"),
        }
    }
}

#[test]
fn a_file_is_read_and_sought_in() {
    let _media = Media::start().unwrap();
    let mut r = Reader::open(Data::memory(mp4(320, 180, 60)), "video/mp4").unwrap();
    assert!((r.duration().unwrap() - 2.0).abs() < 0.1);
    let (at, p) = first_frame(&mut r);
    assert!(at < 0.1);
    assert_scene(&p, [320, 180]);
    r.seek(1.5).unwrap();
    assert!(first_frame(&mut r).0 <= 1.51);
    assert!(Reader::open(Data::memory(vec![7; 5000]), "video/mp4").is_err());
}

/// H.264 frames as a Matroska file (RFC 9559), which WebM is a kind of: like most, it doesn't say how
/// many frames a second it has.
fn matroska(mp4: Vec<u8>, w: u16, h: u16) -> Vec<u8> {
    fn element(id: &[u8], content: &[u8]) -> Vec<u8> {
        let size = (1u64 << 56 | content.len() as u64).to_be_bytes();
        [id, &size, content].concat()
    }
    let (avcc, frames) = units(mp4, false);
    let head = [element(&[0x42, 0x82], b"matroska"), element(&[0x42, 0x87], &[4]), element(&[0x42, 0x85], &[2])].concat();
    let ms = |n: usize| n as u32 * 1000 / FPS;
    let length = (ms(frames.len()) as f32).to_be_bytes();
    let info = [element(&[0x2a, 0xd7, 0xb1], &1_000_000u32.to_be_bytes()), element(&[0x44, 0x89], &length)].concat();
    let size = [element(&[0xb0], &w.to_be_bytes()), element(&[0xba], &h.to_be_bytes())].concat();
    let track = [
        element(&[0xd7], &[1]),
        element(&[0x73, 0xc5], &[1]),
        element(&[0x83], &[1]),
        element(&[0x86], b"V_MPEG4/ISO/AVC"),
        element(&[0x63, 0xa2], &avcc),
        element(&[0xe0], &size),
    ];
    let mut cluster = element(&[0xe7], &[0]);
    for (i, f) in frames.iter().enumerate() {
        let block = [&[0x81][..], &(ms(i) as u16).to_be_bytes(), &[if i == 0 { 0x80 } else { 0 }], f].concat();
        cluster.extend(element(&[0xa3], &block));
    }
    let segment = [
        element(&[0x15, 0x49, 0xa9, 0x66], &info),
        element(&[0x16, 0x54, 0xae, 0x6b], &element(&[0xae], &track.concat())),
        element(&[0x1f, 0x43, 0xb6, 0x75], &cluster),
    ];
    [element(&[0x1a, 0x45, 0xdf, 0xa3], &head), element(&[0x18, 0x53, 0x80, 0x67], &segment.concat())].concat()
}

#[test]
fn every_frame_of_a_file_comes_out() {
    let _media = Media::start().unwrap();
    let movie = mp4(320, 180, 30);
    for (kind, bytes) in [("video/mp4", movie.clone()), ("video/webm", matroska(movie, 320, 180))] {
        let mut r = Reader::open(Data::memory(bytes), kind).unwrap();
        assert_scene(&first_frame(&mut r).1, [320, 180]);
        let mut n = 1;
        loop {
            match r.read().unwrap() {
                Read::Frame(..) => n += 1,
                Read::Nothing => {}
                Read::End => break,
            }
        }
        assert_eq!(n, 30, "{kind}");
    }
}

/// The frames as an MPEG transport stream (ISO/IEC 13818-1): one program, one H.264 stream.
fn transport_stream(frames: &[Vec<u8>]) -> Vec<u8> {
    fn crc(b: &[u8]) -> u32 {
        b.iter().fold(!0, |mut c, x| {
            c ^= u32::from(*x) << 24;
            for _ in 0..8 {
                c = if c >> 31 == 1 { c << 1 ^ 0x04c1_1db7 } else { c << 1 };
            }
            c
        })
    }
    let mut out = Vec::new();
    let mut table = |pid: u16, body: &[u8]| {
        let mut p = vec![0x47, 0x40 | (pid >> 8) as u8, pid as u8, 0x10, 0];
        p.extend(body);
        p.extend(crc(body).to_be_bytes());
        p.resize(188, 0xff);
        out.extend(p);
    };
    table(0, &[0, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xe1, 0]);
    table(0x100, &[2, 0xb0, 18, 0, 1, 0xc1, 0, 0, 0xe1, 1, 0xf0, 0, 0x1b, 0xe1, 1, 0xf0, 0]);
    let mut count = 0u8;
    for (i, f) in frames.iter().enumerate() {
        let t = 90_000 + i as u64 * 3000;
        let stamp = [
            0x21 | (t >> 29) as u8 & 0x0e,
            (t >> 22) as u8,
            1 | (t >> 14) as u8 & 0xfe,
            (t >> 7) as u8,
            1 | (t << 1) as u8,
        ];
        let mut pes = vec![0, 0, 1, 0xe0, 0, 0, 0x80, 0x80, 5];
        pes.extend(stamp);
        // An access unit delimiter begins each frame in a transport stream.
        pes.extend([0, 0, 0, 1, 9, 0xf0]);
        pes.extend(f);
        let mut rest = &pes[..];
        while !rest.is_empty() {
            let start = rest.len() == pes.len();
            let clock = if start { 8 } else { 0 };
            let n = rest.len().min(184 - clock);
            let stuffing = 184 - n;
            out.extend([0x47, u8::from(start) << 6 | 1, 1, if stuffing > 0 { 0x30 } else { 0x10 } | count]);
            count = (count + 1) & 15;
            if stuffing > 0 {
                let mut field = vec![(stuffing - 1) as u8];
                if start {
                    field.push(if i == 0 { 0x50 } else { 0x10 });
                    let c = t - 9000;
                    field.extend([(c >> 25) as u8, (c >> 17) as u8, (c >> 9) as u8, (c >> 1) as u8, (c << 7) as u8 | 0x7e, 0]);
                } else if stuffing > 1 {
                    field.push(0);
                }
                field.resize(stuffing, 0xff);
                out.extend(field);
            }
            out.extend(&rest[..n]);
            rest = &rest[n..];
        }
    }
    assert_eq!(out.len() % 188, 0);
    out
}

#[test]
fn a_piece_of_an_hls_stream_is_read() {
    let _media = Media::start().unwrap();
    let ts = transport_stream(&annex_b(mp4(320, 180, 30)));
    let mut r = Reader::open(Data::memory(ts), "video/MP2T").unwrap();
    assert_scene(&first_frame(&mut r).1, [320, 180]);
    let mut n = 1;
    loop {
        match r.read().unwrap() {
            Read::Frame(..) => n += 1,
            Read::Nothing => {}
            Read::End => break,
        }
    }
    assert!(n >= 28, "{n}");
}

/// RTP packets of a frame (RFC 6184), its units sent whole or in parts.
fn rtp(frame: &[u8], time: u32, seq: &mut u16) -> Vec<Vec<u8>> {
    let mut starts: Vec<usize> = frame.windows(4).enumerate().filter(|(_, w)| *w == [0, 0, 0, 1]).map(|(i, _)| i).collect();
    starts.push(frame.len());
    let mut payloads: Vec<Vec<u8>> = Vec::new();
    for w in starts.windows(2) {
        let unit = &frame[w[0] + 4..w[1]];
        if unit.len() <= 1200 {
            payloads.push(unit.to_vec());
            continue;
        }
        let parts: Vec<_> = unit[1..].chunks(1200).collect();
        for (i, p) in parts.iter().enumerate() {
            let ends = u8::from(i == 0) << 7 | u8::from(i + 1 == parts.len()) << 6;
            payloads.push([&[unit[0] & 0x60 | 28, ends | unit[0] & 0x1f], *p].concat());
        }
    }
    let last = payloads.len() - 1;
    let packets = payloads.iter().enumerate().map(|(i, p)| {
        let mut out = vec![0x80, 96 | u8::from(i == last) << 7];
        out.extend(seq.to_be_bytes());
        out.extend(time.to_be_bytes());
        out.extend([0, 0, 0, 7]);
        out.extend(p);
        *seq = seq.wrapping_add(1);
        out
    });
    packets.collect()
}

/// Send the made-up video over and over, as long as it is wanted (asked with the time so far).
fn send(port: u16, w: usize, h: usize, wanted: impl Fn(Duration) -> bool) {
    let _media = Media::start().unwrap();
    let frames = annex_b(mp4(w, h, 60));
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let began = Instant::now();
    let mut seq = 0;
    for n in 0.. {
        let at = Duration::from_secs(1) * n / FPS;
        if !wanted(at) {
            break;
        }
        std::thread::sleep(at.saturating_sub(began.elapsed()));
        for p in rtp(&frames[n as usize % frames.len()], n * 3000, &mut seq) {
            // Nobody listening yet is no error.
            let _ = socket.send_to(&p, ("127.0.0.1", port));
        }
    }
}

/// Watch it like a panel does until `done`, or for 20 s.
fn watch(players: &mut Players, s: &Stream, mut done: impl FnMut(&Shown) -> bool) -> Shown {
    let ctx = egui::Context::default();
    let began = Instant::now();
    loop {
        let shown = players.watch(&ctx, s);
        if done(&shown) {
            return shown;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "{:?}", shown.state);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_udp_stream_plays_and_its_port_is_free_again_at_once() {
    // Until the test ends, also by failing: a busy computer may take long to start playing.
    let (done, ended) = mpsc::channel::<()>();
    let sender = std::thread::spawn(move || send(14957, 320, 180, |_| ended.try_recv() == Err(TryRecvError::Empty)));
    let s = Stream {
        id: "a".into(),
        kind: Kind::Udp,
        udp: source::Udp { port: 14957 },
        ..Stream::default()
    };
    let mut players = Players::new(None, true);
    watch(&mut players, &s, |s| s.state == State::Playing);
    players.stop("a");
    watch(&mut players, &s, |s| s.state == State::Playing);
    drop(players);
    drop(done);
    sender.join().unwrap();
}

fn base64(b: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = c.iter().fold(0, |n, x| n << 8 | u32::from(*x)) << (8 * (3 - c.len()));
        for i in 0..4 {
            let letter = LETTERS[(n >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= c.len() { letter as char } else { '=' });
        }
    }
    out
}

/// An RTSP camera for one viewer, its video over the same connection (RFC 2326).
fn camera(frames: Vec<Vec<u8>>, sets: Vec<Vec<u8>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (s, _) = listener.accept().unwrap();
        let mut out = s.try_clone().unwrap();
        let mut lines = BufReader::new(s).lines().map_while(Result::ok);
        while let Some(first) = lines.next() {
            let headers: Vec<_> = lines.by_ref().take_while(|l| !l.is_empty()).collect();
            let number = headers.iter().find_map(|l| l.strip_prefix("CSeq: ")).unwrap_or("0");
            let sets = sets.iter().map(|s| base64(s)).collect::<Vec<_>>().join(",");
            let sdp = format!(
                "v=0\r\no=- 0 0 IN IP4 127.0.0.1\r\ns=cam\r\nt=0 0\r\nm=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\n\
                 a=fmtp:96 packetization-mode=1;sprop-parameter-sets={sets}\r\na=control:video\r\n"
            );
            let answer = match first.split(' ').next().unwrap() {
                "DESCRIBE" => format!(
                    "Content-Type: application/sdp\r\nContent-Base: rtsp://127.0.0.1:{port}/\r\nContent-Length: {}\r\n\r\n{sdp}",
                    sdp.len()
                ),
                "SETUP" => "Session: 1;timeout=60\r\nTransport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n\r\n".into(),
                _ => "Session: 1\r\n\r\n".into(),
            };
            write!(out, "RTSP/1.0 200 OK\r\nCSeq: {number}\r\n{answer}").unwrap();
            if !first.starts_with("PLAY") {
                continue;
            }
            let mut seq = 0;
            for n in 0.. {
                for p in rtp(&frames[n % frames.len()], n as u32 * 3000, &mut seq) {
                    let head = [&[b'$', 0][..], &(p.len() as u16).to_be_bytes()].concat();
                    if out.write_all(&[head, p].concat()).is_err() {
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(33));
            }
        }
    });
    port
}

/// Its frames come with the parameter sets apart, as in an MP4.
#[test]
fn an_rtsp_camera_plays() {
    let (frames, sets) = {
        let _media = Media::start().unwrap();
        let (avcc, frames) = units(mp4(320, 180, 30), false);
        let sets = nal::Setup::of(&avcc, false).unwrap().sets;
        // Without them in the frames: only the SDP has them.
        let plain = nal::Setup::of(&[&avcc[..5], &[0xe0, 0]].concat(), false).unwrap();
        (frames.into_iter().map(|f| plain.frame(false, f)).collect(), split(&sets))
    };
    let mut s = Stream {
        id: "rtsp".into(),
        ..Stream::default()
    };
    s.rtsp.url = format!("127.0.0.1:{}/main", camera(frames, sets));
    let mut players = Players::new(None, true);
    watch(&mut players, &s, |s| s.state == State::Playing);
}

/// The units between start codes.
fn split(b: &[u8]) -> Vec<Vec<u8>> {
    let mut at: Vec<_> = (0..b.len().saturating_sub(3)).filter(|i| b[*i..i + 4] == [0, 0, 0, 1]).collect();
    at.push(b.len());
    at.windows(2).map(|w| b[w[0] + 4..w[1]].to_vec()).collect()
}

/// A web server with these files; the paths asked for are not kept.
fn serve(files: Vec<(&'static str, &'static str, Vec<u8>)>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let files = Arc::new(files);
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let files = files.clone();
            std::thread::spawn(move || {
                let mut out = s.try_clone().unwrap();
                let mut lines = BufReader::new(s).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                let range = lines.by_ref().take_while(|l| !l.is_empty()).find_map(|l| {
                    let l = l.to_ascii_lowercase();
                    let (a, b) = l.strip_prefix("range: bytes=")?.split_once('-')?;
                    Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()))
                });
                let path = first.split(' ').nth(1).unwrap_or_default();
                let Some((_, kind, bytes)) = files.iter().find(|f| f.0 == path) else {
                    let _ = write!(out, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    return;
                };
                if kind.starts_with("multipart") {
                    let _ = write!(out, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nConnection: close\r\n\r\n");
                    while out.write_all(bytes).is_ok() {
                        std::thread::sleep(Duration::from_millis(30));
                    }
                    return;
                }
                let (a, b) = range.map_or((0, bytes.len() - 1), |(a, b)| (a, b.unwrap_or(usize::MAX).min(bytes.len() - 1)));
                let status = if range.is_some() { "206 Partial Content" } else { "200 OK" };
                let _ = write!(
                    out,
                    "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Range: bytes {a}-{b}/{}\r\nConnection: close\r\n\r\n",
                    b + 1 - a,
                    bytes.len()
                );
                let _ = out.write_all(&bytes[a..=b]);
            });
        }
    });
    port
}

fn web(id: &str, port: u16, path: &str) -> Stream {
    let mut s = Stream {
        id: id.into(),
        kind: Kind::Web,
        ..Stream::default()
    };
    s.web.url = format!("127.0.0.1:{port}{path}");
    s
}

#[test]
fn web_streams_play() {
    let (movie, ts, jpeg) = {
        let _media = Media::start().unwrap();
        let movie = mp4(320, 180, 45);
        let ts = transport_stream(&annex_b(movie.clone()));
        let mut jpeg = Vec::new();
        let picture = image::RgbImage::from_pixel(64, 32, image::Rgb([200, 0, 0]));
        picture.write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).unwrap();
        (movie, ts, jpeg)
    };
    let part = [format!("--b\r\nContent-Length: {}\r\n\r\n", jpeg.len()).as_bytes(), &jpeg, b"\r\n"].concat();
    // Encrypted by hand with the crate that decrypts it, the piece's number its IV.
    let locked = {
        use aws_lc_rs::cipher::{AES_128, EncryptionContext, PaddedBlockEncryptingKey, UnboundCipherKey};
        let key = PaddedBlockEncryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_128, &[7; 16]).unwrap()).unwrap();
        let mut b = ts.clone();
        key.less_safe_encrypt(&mut b, EncryptionContext::Iv128(5u128.to_be_bytes().into())).unwrap();
        b
    };
    let secret = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:4\n#EXT-X-GAP\n#EXTINF:1.5,\ngone.ts\n\
                  #EXT-X-KEY:METHOD=AES-128,URI=\"key\"\n#EXTINF:1.5,\nlocked.ts\n#EXT-X-ENDLIST\n";
    let list = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:1.5,\na.ts\n#EXTINF:1.5,\na.ts\n#EXT-X-ENDLIST\n";
    let port = serve(vec![
        ("/a.mp4", "video/mp4", movie),
        ("/a.ts", "video/MP2T", ts),
        ("/locked.ts", "video/MP2T", locked),
        ("/key", "application/octet-stream", vec![7; 16]),
        ("/secret.m3u8", "application/vnd.apple.mpegurl", secret.into()),
        ("/live.m3u8", "application/vnd.apple.mpegurl", list.into()),
        ("/cam", "multipart/x-mixed-replace; boundary=b", part),
    ]);
    let mut players = Players::new(None, true);
    watch(&mut players, &web("hls", port, "/live.m3u8"), |s| s.state == State::Playing);
    watch(&mut players, &web("secret", port, "/secret.m3u8"), |s| s.state == State::Playing);
    watch(&mut players, &web("mjpeg", port, "/cam"), |s| s.state == State::Playing);

    let file = web("file", port, "/a.mp4");
    let shown = watch(&mut players, &file, |s| s.file.is_some_and(|f| f.at > 0.2));
    assert!((shown.file.unwrap().length - 1.5).abs() < 0.1);
    players.pause("file", true);
    players.seek("file", 1.0);
    watch(&mut players, &file, |s| s.file.is_some_and(|f| f.paused && f.seek.is_none() && f.at >= 0.99));
    std::thread::sleep(Duration::from_millis(300));
    watch(&mut players, &file, |s| s.file.is_some_and(|f| f.at < 1.1));
    players.pause("file", false);
    // To its end, where it waits.
    watch(&mut players, &file, |s| s.file.is_some_and(|f| f.paused && f.at > 1.4));
    players.pause("file", false);
    watch(&mut players, &file, |s| s.file.is_some_and(|f| !f.paused && f.at < 1.0));

    let shown = watch(&mut players, &web("none", port, "/nothing"), |s| matches!(s.state, State::Ended { .. }));
    assert!(matches!(shown.state, State::Ended { again: true, .. }));
}

#[test]
fn the_picture_keeps_its_shape() {
    let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 100.0));
    let (to, part) = placed(area, [200, 100], false);
    assert_eq!((to.size(), part.size()), (vec2(200.0, 100.0), vec2(1.0, 1.0)));
    let (to, part) = placed(area, [200, 100], true);
    assert_eq!((to, part.size()), (area, vec2(1.0, 0.5)));
}

/// For looking at the panel: `cargo test --lib send_for_a_picture -- --ignored`.
#[test]
#[ignore = "only a sender for trying the panel by hand"]
fn send_for_a_picture() {
    send(14956, 1280, 720, |at| at < Duration::from_secs(40));
}
