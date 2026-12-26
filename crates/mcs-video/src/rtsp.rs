//! RTSP cameras, with the `retina` library. It connects by itself, so the gate is asked first
//! (`mcs_net::check_stream`). `rtsps://` (RTSP over TLS) isn't supported by it.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use retina::client::{
    Credentials, InitialTimestampPolicy, PlayOptions, Session as Rtsp, SessionGroup, SessionIdPolicy, SessionOptions, SetupOptions, TcpTransportOptions,
    Transport, UdpTransportOptions, UnknownRtcpSsrcPolicy,
};
use retina::codec::{CodecItem, FrameFormat, ParametersRef};

use crate::session::Session;
use crate::{RtspTransport, Target, VideoAddress, VideoConfig, VideoEnd};

/// To connect and start the video.
const START: Duration = Duration::from_secs(10);
/// No video for this long: the stream is lost.
const SILENCE: Duration = Duration::from_secs(8);
/// To say goodbye to the camera (some allow only a few viewers, and count one that just left).
const GOODBYE: Duration = Duration::from_secs(2);
/// UDP errors in a row, without video between them, that don't end the stream.
const MAX_UDP_ERRORS: u32 = 50;
/// A camera's answers are a few kB.
const MAX_MESSAGE: usize = 1 << 20;

/// RTSP's encoding names for what the UI can decode.
const ENCODINGS: [&str; 3] = ["h264", "h265", "jpeg"];

pub(crate) fn run(session: &Session, address: &VideoAddress, transport: RtspTransport) -> Result<(), VideoEnd> {
    let target = Target::of(address)?;
    match target.url.scheme() {
        "rtsp" => {}
        "rtsps" => return Err(VideoEnd::unsupported("Encrypted RTSP (rtsps://) isn't supported.")),
        _ => return Err(VideoEnd::unsupported("An RTSP address starts with rtsp://")),
    }
    let host = target.url.host_str().unwrap_or_default();
    let port = target.url.port().unwrap_or(554);
    mcs_net::check_stream(mcs_net::Service::VideoStreams, &format!("http://{host}:{port}/"))?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| VideoEnd::lost(e.to_string()))?;
    runtime.block_on(async {
        let group = Arc::new(SessionGroup::default());
        let result = tokio::select! {
            r = receive(session, target, transport, group.clone()) => r,
            () = session.stopped() => Ok(()),
        };
        let _ = tokio::time::timeout(GOODBYE, group.await_teardown()).await;
        result
    })
}

async fn receive(session: &Session, target: Target, transport: RtspTransport, group: Arc<SessionGroup>) -> Result<(), VideoEnd> {
    let started = tokio::time::timeout(START, start(target, transport, group)).await;
    let (mut frames, stream) = started.map_err(|_| VideoEnd::lost("The camera didn't answer in time."))??;
    let mut config: Option<VideoConfig> = None;
    let mut last_video = tokio::time::Instant::now();
    let mut udp_errors = 0;
    loop {
        let item = tokio::time::timeout_at(last_video + SILENCE, frames.next())
            .await
            .map_err(|_| VideoEnd::lost("The video stopped arriving."))?;
        let frame = match item {
            None => return Err(VideoEnd::lost("The camera ended the stream.")),
            // Windows says "connection reset" on a UDP socket when a packet sent from it found nobody
            // listening (some cameras ignore RTCP): the video still comes. The library only knows
            // the Linux error for that. SILENCE ends a stream that is really gone.
            Some(Err(e)) if udp_errors < MAX_UDP_ERRORS && e.to_string().starts_with("Error receiving UDP packet") => {
                udp_errors += 1;
                continue;
            }
            Some(Err(e)) => return Err(failed(&e)),
            Some(Ok(CodecItem::VideoFrame(f))) if f.stream_id() == stream => f,
            Some(Ok(_)) => continue,
        };
        last_video = tokio::time::Instant::now();
        udp_errors = 0;
        if config.is_none() || frame.has_new_parameters() {
            let new = match frames.streams().get(stream).and_then(|s| s.parameters()) {
                Some(ParametersRef::Video(p)) => config_of(p),
                // Not sent yet: nothing can be decoded without them.
                _ => continue,
            };
            if config.as_ref() != Some(&new) {
                session.config(&new);
                config = Some(new);
            }
        }
        let jpeg = config.as_ref().is_some_and(|c| c.codec == "jpeg");
        let time_us = frame.timestamp().elapsed_secs() * 1e6;
        if !session.frame(jpeg || frame.is_random_access_point(), jpeg, time_us, frame.into_data()) {
            return Ok(());
        }
    }
}

fn config_of(p: &retina::codec::VideoParameters) -> VideoConfig {
    if matches!(p.codec_params(), retina::codec::VideoParametersCodec::Jpeg) {
        return VideoConfig {
            codec: "jpeg".into(),
            description: Vec::new(),
        };
    }
    VideoConfig {
        codec: p.rfc6381_codec().to_string(),
        description: p.extra_data().to_vec(),
    }
}

/// Connect and play the first video stream MCS can show; its number with the frames.
async fn start(target: Target, transport: RtspTransport, group: Arc<SessionGroup>) -> Result<(retina::client::Demuxed, usize), VideoEnd> {
    let creds = target.login.map(|(username, password)| Credentials { username, password });
    let options = SessionOptions::default()
        .creds(creds)
        .user_agent(mcs_net::user_agent())
        .session_group(group)
        .session_id(SessionIdPolicy::UseFirst)
        .max_message_size(MAX_MESSAGE);
    let host = target.url.host_str().unwrap_or_default().to_string();
    let mut rtsp = Rtsp::describe(target.url, options).await.map_err(|e| failed(&e))?;
    let videos: Vec<_> = rtsp.streams().iter().enumerate().filter(|(_, s)| s.media() == "video").collect();
    let Some(stream) = videos.iter().find(|(_, s)| ENCODINGS.contains(&s.encoding_name())).map(|(i, _)| *i) else {
        let sent: Vec<_> = videos.iter().map(|(_, s)| s.encoding_name().to_uppercase()).collect();
        return Err(VideoEnd::unsupported(if sent.is_empty() {
            "The camera's stream has no video.".to_string()
        } else {
            format!("The camera sends {}: MCS plays H.264, H.265 and MJPEG.", sent.join(", "))
        }));
    };
    let udp = transport == RtspTransport::Udp;
    let transport = match transport {
        RtspTransport::Tcp => Transport::Tcp(TcpTransportOptions::default()),
        RtspTransport::Udp => Transport::Udp(UdpTransportOptions::default()),
    };
    // Length-prefixed units with the parameter sets apart: what WebCodecs takes with an avcC / hvcC.
    let setup = SetupOptions::default().transport(transport).frame_format(FrameFormat::MP4);
    rtsp.setup(stream, setup).await.map_err(|e| failed(&e))?;
    if udp {
        let ctx = rtsp.streams().get(stream).and_then(|s| s.ctx()).map(ToString::to_string).unwrap_or_default();
        check_udp_peer(&host, &ctx)?;
    }
    // Lenient where cameras are known to be sloppy.
    let play = PlayOptions::default()
        .initial_timestamp(InitialTimestampPolicy::Permissive)
        .unknown_rtcp_ssrc(UnknownRtcpSsrcPolicy::DropPackets);
    let playing = rtsp.play(play).await.map_err(|e| failed(&e))?;
    Ok((playing.demuxed().map_err(|e| failed(&e))?, stream))
}

/// A camera may name another machine that sends its video over UDP, and gets packets back: that one
/// goes through the gate too. The library has sent it two empty packets by now (it can't be asked
/// before), but nothing follows them. `ctx`: the library's text for the stream, the only place it
/// tells (`…(me) -> 192.168.1.9:5000-5001`); not understood, the stream isn't played.
fn check_udp_peer(host: &str, ctx: &str) -> Result<(), VideoEnd> {
    use std::net::{IpAddr, ToSocketAddrs};
    let peer = ctx.rsplit_once("-> ").and_then(|(_, to)| to.rsplit_once(':'));
    let Some((ip, port)) = peer.and_then(|(ip, ports)| Some((ip.parse::<IpAddr>().ok()?, ports.split('-').next()?))) else {
        return Err(VideoEnd::unsupported("The camera's answer about UDP can't be used. Choose TCP."));
    };
    let bare = host.trim_matches(['[', ']']);
    if (bare, 0)
        .to_socket_addrs()
        .is_ok_and(|mut own| own.any(|a| a.ip().to_canonical() == ip.to_canonical()))
    {
        return Ok(());
    }
    let ip = if ip.is_ipv6() { format!("[{ip}]") } else { ip.to_string() };
    Ok(mcs_net::check_stream(mcs_net::Service::VideoStreams, &format!("http://{ip}:{port}/"))?)
}

/// Only the first line of the library's error, the rest names addresses and packets; and not that
/// either if it has an address in it (which can carry a password).
fn failed(e: &retina::Error) -> VideoEnd {
    match e.status_code() {
        // Answered, but not with something the library understands: asking again brings the same.
        Some(200..300) => VideoEnd::unsupported("The camera's answer isn't a video stream MCS understands."),
        Some(status) => VideoEnd::status(status),
        None => {
            let text = e.to_string();
            let first = text.lines().next().filter(|l| !l.contains("://"));
            VideoEnd::lost(first.unwrap_or("The connection to the camera failed."))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_udp_packets_go() {
        assert!(check_udp_peer("127.0.0.1", "127.0.0.1:4000-4001(me) -> 127.0.0.1:5000-5001").is_ok());
        assert!(check_udp_peer("[::1]", "::1:4000-4001(me) -> ::1:5000-5001").is_ok());
        for odd in ["", "TCP, interleaved channel ids 0-1", "a -> b:1-2"] {
            assert!(check_udp_peer("127.0.0.1", odd).is_err(), "{odd}");
        }
        // Another machine: only where the gate lets a camera be.
        let elsewhere = |ip: &str| check_udp_peer("127.0.0.1", &format!("127.0.0.1:4000-4001(me) -> {ip}:5000-5001"));
        mcs_net::set_state(mcs_net::NetworkState::Off).unwrap();
        let (public, private) = (elsewhere("203.0.113.5"), elsewhere("192.168.1.9"));
        mcs_net::set_state(mcs_net::NetworkState::Online).unwrap();
        assert_eq!(public.unwrap_err().reason, crate::VideoEndReason::NotAllowed);
        assert!(private.is_ok());
    }
}
