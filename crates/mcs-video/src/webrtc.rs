//! WebRTC cameras and servers, set up over HTTP (WHEP): MCS offers to receive video, the server
//! answers, and the media comes over UDP, encrypted, straight from the server. The `str0m` crate
//! speaks the protocol and never touches the network; the sockets are here.
//!
//! WHEP: <https://datatracker.ietf.org/doc/draft-ietf-wish-whep/>. No STUN or TURN server is
//! asked: nothing but the user's own server. The frames go to the app like those of [`crate::rtp`]:
//! H.264 and H.265 in Annex B form, the parameter sets in front of each key frame.

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use mcs_net::{Refusal, Service, same_origin};
use str0m::change::SdpAnswer;
use str0m::format::Codec;
use str0m::media::{Direction, KeyframeRequestKind, MediaData, MediaKind, Mid};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc};
use tokio::net::UdpSocket;

use crate::session::Session;
use crate::{Target, VideoConfig, VideoEnd, VideoEndReason};

const SERVICE: Service = Service::VideoStreams;
/// The server answered, but no video comes.
const START: Duration = Duration::from_secs(10);
/// Video arrives, but nothing it can start with (a server that can't ask the camera for a key frame).
const KEY_FRAME: Duration = Duration::from_secs(30);
/// No video for this long: the stream is lost.
const SILENCE: Duration = Duration::from_secs(8);
/// A key frame is asked for this often at most.
const ASK_EVERY: Duration = Duration::from_secs(1);
/// A key frame arrives as a burst: Windows' own buffer (64 kB) can be too small for it.
const RECEIVE_BUFFER: usize = 4 << 20;
/// Parameter sets waiting for their frame. Real ones are a few hundred bytes.
const MAX_SETS: usize = 64 << 10;

/// `local`: only a server on this PC.
pub(crate) fn run(session: &Session, target: Target, local: bool) -> Result<(), VideoEnd> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| VideoEnd::lost(e.to_string()))?;
    runtime.block_on(async {
        tokio::select! {
            r = receive(session, target, local) => r,
            () = session.stopped() => Ok(()),
        }
    })
}

/// Ends the server's session when dropped (some count viewers), without waiting for it.
struct Goodbye {
    at: String,
    login: Option<(String, String)>,
}

impl Drop for Goodbye {
    fn drop(&mut self) {
        let (at, login) = (std::mem::take(&mut self.at), self.login.take());
        let run = move || {
            let login = login.as_ref().map(|(u, p)| (u.as_str(), p.as_str()));
            let _ = mcs_net::delete(SERVICE, &at, login);
        };
        let _ = std::thread::Builder::new().name("video-goodbye".into()).spawn(run);
    }
}

fn failed(e: impl std::fmt::Display) -> VideoEnd {
    log::warn!("video: WebRTC: {e}");
    VideoEnd::lost("The WebRTC connection failed.")
}

async fn receive(session: &Session, target: Target, local: bool) -> Result<(), VideoEnd> {
    let url = target.url.as_str();
    mcs_net::check_stream(SERVICE, url)?;
    let servers = target
        .url
        .socket_addrs(|| None)
        .map_err(|_| VideoEnd::lost("The server's name can't be found on the network."))?;
    let mut rtc = Rtc::builder()
        .clear_codecs()
        .enable_h264(true)
        .enable_h265(true)
        .enable_vp8(true)
        .enable_vp9(true)
        .enable_av1(true)
        .build(Instant::now());
    let mut sockets = Vec::new();
    for s in &servers {
        reach(&mut rtc, &mut sockets, *s);
    }
    let mut api = rtc.sdp_api();
    let mid = api.add_media(MediaKind::Video, Direction::RecvOnly, None, None, None);
    let (offer, pending) = api.apply().ok_or_else(|| failed("no offer"))?;

    let posted = mcs_net::post(SERVICE, url, "application/sdp", &offer.to_sdp_string(), target.login())?;
    // The offer may have been sent on to another server: the login isn't for that one.
    let _goodbye = posted.location.filter(|l| same_origin(l, &posted.url)).map(|at| Goodbye {
        login: target.login.clone().filter(|_| same_origin(&at, url)),
        at,
    });
    if posted.body.lines().any(|l| l.starts_with("m=video 0 ")) {
        return Err(VideoEnd::unsupported("The server sends no video that MCS can play."));
    }
    let known: Vec<IpAddr> = servers.iter().map(SocketAddr::ip).collect();
    let (answer, media) = allowed(&posted.body, |to| {
        if local && !to.ip().is_loopback() {
            return Err(Refusal::NotItsAddress);
        }
        // The server itself was let through already, by its name.
        if known.contains(&to.ip()) {
            return Ok(());
        }
        mcs_net::may_stream_on(SERVICE, url, to)
    })?;
    for to in media {
        reach(&mut rtc, &mut sockets, to);
    }
    let answer = SdpAnswer::from_sdp_string(&answer).map_err(failed)?;
    rtc.sdp_api().accept_answer(pending, answer).map_err(failed)?;
    media_loop(session, &mut rtc, &sockets, mid).await
}

/// A socket on the network of this PC that leads to `to`, unless there is one. Its address is found
/// out by the system's routes; nothing is sent.
fn reach(rtc: &mut Rtc, sockets: &mut Vec<UdpSocket>, to: SocketAddr) {
    let open = || -> std::io::Result<Option<UdpSocket>> {
        let any: SocketAddr = if to.is_ipv4() { ([0; 4], 0).into() } else { ([0u16; 8], 0).into() };
        let probe = std::net::UdpSocket::bind(any)?;
        probe.connect(to)?;
        let mine = probe.local_addr()?.ip();
        if sockets.iter().any(|s| s.local_addr().is_ok_and(|a| a.ip() == mine)) {
            return Ok(None);
        }
        let s = std::net::UdpSocket::bind((mine, 0))?;
        let _ = socket2::SockRef::from(&s).set_recv_buffer_size(RECEIVE_BUFFER);
        s.set_nonblocking(true)?;
        UdpSocket::from_std(s).map(Some)
    };
    let Ok(Some(socket)) = open() else { return };
    let candidate = socket.local_addr().ok().and_then(|a| Candidate::host(a, "udp").ok());
    if let Some(c) = candidate {
        rtc.add_local_candidate(c);
        sockets.push(socket);
    }
}

/// The answer without the addresses MCS may not send to, and those that are left. An answer that
/// names none is fine: the server then finds MCS.
fn allowed(answer: &str, may: impl Fn(SocketAddr) -> Result<(), Refusal>) -> Result<(String, Vec<SocketAddr>), VideoEnd> {
    let (mut text, mut left, mut refused) = (String::new(), Vec::new(), None);
    for line in answer.lines() {
        if let Some(c) = line.strip_prefix("a=candidate:") {
            // foundation, component, protocol, priority, address, port (RFC 8839, 5.1)
            let part: Vec<_> = c.split_ascii_whitespace().collect();
            let to = match part[..] {
                [_, _, udp, _, ip, port, ..] if udp.eq_ignore_ascii_case("udp") => ip.parse::<IpAddr>().ok().zip(port.parse().ok()).map(SocketAddr::from),
                _ => None,
            };
            let Some(to) = to else { continue };
            if let Err(r) = may(to) {
                refused = Some(r);
                continue;
            }
            if !left.contains(&to) {
                left.push(to);
            }
        }
        text.push_str(line);
        text.push_str("\r\n");
    }
    match refused {
        Some(r) if left.is_empty() => Err(VideoEnd::new(VideoEndReason::NotAllowed, r.to_string())),
        _ => Ok((text, left)),
    }
}

/// WebCodecs' name, as far as the app needs it.
fn name_of(codec: Codec) -> Option<&'static str> {
    Some(match codec {
        Codec::H264 => "avc1",
        Codec::H265 => "hev1",
        Codec::Vp8 => "vp8",
        Codec::Vp9 => "vp09",
        Codec::Av1 => "av01",
        _ => return None,
    })
}

#[derive(Default)]
struct Shown {
    codec: Option<Codec>,
    any: Option<Instant>,
    /// Something was lost, or nothing came yet: a key frame would help.
    need_key: bool,
    asked: Option<Instant>,
    /// Parameter sets that came apart from their key frame.
    sets: Vec<u8>,
}

/// Only parameter sets and the like (Annex B), no part of a picture.
fn only_sets(codec: Codec, data: &[u8]) -> bool {
    let picture = |head: u8| match codec {
        Codec::H264 => matches!(head & 0x1f, 1..=5),
        Codec::H265 => (head >> 1) & 0x3f < 32,
        _ => true,
    };
    let mut heads = data
        .array_windows()
        .filter_map(|w| match w {
            [0, 0, 1, head] => Some(*head),
            _ => None,
        })
        .peekable();
    heads.peek().is_some() && !heads.any(picture)
}

impl Shown {
    /// False: nobody wants more.
    fn frame(&mut self, session: &Session, d: &MediaData) -> bool {
        let key = d.is_keyframe();
        self.any = Some(Instant::now());
        self.need_key |= !d.contiguous;
        if key {
            self.need_key = false;
        }
        let codec = d.params.spec().codec;
        if only_sets(codec, &d.data) {
            if self.sets.len() + d.data.len() <= MAX_SETS {
                self.sets.extend_from_slice(&d.data);
            }
            return !session.stopping();
        }
        let mut data = std::mem::take(&mut self.sets);
        data.extend_from_slice(&d.data);
        if self.codec != Some(codec) {
            // Nothing can be shown before the first key frame.
            let Some(name) = name_of(codec).filter(|_| key) else {
                self.need_key = true;
                return !session.stopping();
            };
            self.codec = Some(codec);
            session.config(&VideoConfig {
                codec: name.into(),
                description: Vec::new(),
            });
        }
        session.frame(key, false, d.time.as_seconds() * 1e6, data)
    }

    fn ask(&mut self, now: Instant) -> bool {
        let due = self.need_key && self.any.is_some() && self.asked.is_none_or(|at| now - at >= ASK_EVERY);
        if due {
            self.asked = Some(now);
        }
        due
    }
}

async fn media_loop(session: &Session, rtc: &mut Rtc, sockets: &[UdpSocket], mid: Mid) -> Result<(), VideoEnd> {
    let began = Instant::now();
    let mut shown = Shown::default();
    let mut buf = vec![0; 1 << 16];
    loop {
        // Everything it has to say, before anything else is told to it.
        let timeout = loop {
            match rtc.poll_output().map_err(failed)? {
                Output::Timeout(t) => break t,
                Output::Transmit(t) => {
                    let from = sockets.iter().find(|s| s.local_addr().is_ok_and(|a| a == t.source));
                    // Not sent: one lost on the way.
                    let _ = from.map(|s| s.try_send_to(&t.contents, t.destination));
                }
                Output::Event(Event::MediaData(d)) => {
                    if !shown.frame(session, &d) {
                        return Ok(());
                    }
                }
                Output::Event(_) => {}
            }
        };
        let now = Instant::now();
        if shown.ask(now)
            && let Some(mut w) = rtc.writer(mid)
        {
            // A server that offers no way to ask sends one by itself, sooner or later.
            let _ = w.request_keyframe(None, KeyframeRequestKind::Pli);
            continue;
        }
        let until = match shown.any {
            Some(at) if shown.codec.is_some() => at + SILENCE,
            Some(at) => (at + SILENCE).min(began + KEY_FRAME),
            None => began + START,
        };
        if now >= until {
            return Err(VideoEnd::lost(match shown.any {
                None => "The server answered, but no video arrived.",
                Some(at) if now - at >= SILENCE => "The video stopped arriving.",
                Some(_) => "Video arrives, but no key frame to start with.",
            }));
        }
        let got = tokio::time::timeout_at(timeout.min(until).into(), next(sockets, &mut buf)).await;
        let now = Instant::now();
        match got {
            Err(_) => rtc.handle_input(Input::Timeout(now)).map_err(failed)?,
            // An answer that a port is closed, or something that isn't WebRTC.
            Ok(None) => {}
            Ok(Some((destination, source, len))) => {
                let Some(Ok(contents)) = buf.get(..len).map(TryInto::try_into) else {
                    continue;
                };
                let packet = Receive {
                    proto: Protocol::Udp,
                    source,
                    destination,
                    contents,
                };
                rtc.handle_input(Input::Receive(now, packet)).map_err(failed)?;
            }
        }
    }
}

/// The next packet: the address it came to, its sender, its length.
async fn next(sockets: &[UdpSocket], buf: &mut [u8]) -> Option<(SocketAddr, SocketAddr, usize)> {
    if sockets.is_empty() {
        return std::future::pending().await;
    }
    let ready = sockets.iter().map(|s| Box::pin(s.readable()));
    let (_, i, _) = futures_util::future::select_all(ready).await;
    let socket = sockets.get(i)?;
    let (len, from) = socket.try_recv_from(buf).ok()?;
    Some((socket.local_addr().ok()?, from, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = "v=0\r\nm=video 9 UDP/TLS/RTP/SAVPF 96\r\n\
        a=candidate:1 1 udp 2130706431 192.168.1.5 8189 typ host\r\n\
        a=candidate:1 1 UDP 2130706431 203.0.113.7 8189 typ host\r\n\
        a=candidate:2 1 tcp 1671430143 192.168.1.5 8189 typ host tcptype passive\r\n\
        a=candidate:3 1 udp 1 1234.local 8189 typ host\r\na=end-of-candidates\r\n";

    #[test]
    fn parameter_sets_without_a_picture() {
        assert!(only_sets(Codec::H265, &[0, 0, 0, 1, 0x40, 1, 9, 0, 0, 0, 1, 0x42, 1, 9]));
        assert!(!only_sets(Codec::H265, &[0, 0, 0, 1, 0x42, 1, 9, 0, 0, 0, 1, 0x26, 1, 9]), "a key frame too");
        assert!(only_sets(Codec::H264, &[0, 0, 0, 1, 0x67, 9, 0, 0, 1, 0x68, 9]));
        assert!(!only_sets(Codec::H264, &[0, 0, 0, 1, 0x65, 9]));
        assert!(!only_sets(Codec::Vp8, &[0, 0, 1, 0x67]));
    }

    #[test]
    fn only_the_addresses_that_are_allowed_are_left() {
        let lan = |to: SocketAddr| {
            if to.ip().to_string().starts_with("192.") {
                Ok(())
            } else {
                Err(Refusal::NotItsAddress)
            }
        };
        let (text, left) = allowed(ANSWER, lan).unwrap();
        assert_eq!(left, ["192.168.1.5:8189".parse().unwrap()]);
        assert_eq!(text.matches("a=candidate").count(), 1, "{text}");
        assert!(text.starts_with("v=0\r\nm=video 9") && text.ends_with("a=end-of-candidates\r\n"));
        let end = allowed(ANSWER, |_| Err(Refusal::NotItsAddress)).unwrap_err();
        assert_eq!(end.reason, VideoEndReason::NotAllowed);
        assert!(
            allowed("v=0\r\n", |_| Err(Refusal::NotItsAddress)).unwrap().1.is_empty(),
            "none named: none refused"
        );
    }
}
