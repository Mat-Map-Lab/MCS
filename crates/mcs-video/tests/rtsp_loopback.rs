//! An RTSP camera on loopback: sign-in, H.264 frames over the RTSP connection, and how it ends.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::JoinHandle;

use mcs_video::{RtspTransport, VideoAddress, VideoSource, Videos};

// Parameter sets of a real 640 x 480 Baseline stream (as in RFC 6184's `sprop-parameter-sets`).
const SPS_PPS: &str = "Z0IAHpWoKA9k,aM48gA==";

struct Camera {
    port: u16,
    /// Every request line, and whether each came with a login.
    run: JoinHandle<Vec<(String, bool)>>,
}

/// Serves one viewer. `encoding`: what its SDP names. Sends a key frame and two others, then waits
/// for the viewer to leave.
fn camera(encoding: &'static str, login: bool) -> Camera {
    let (go, wait) = std::sync::mpsc::channel();
    go.send(()).unwrap();
    camera_that_waits(encoding, login, wait)
}

/// The same; its frames are sent once `go` says so.
fn camera_that_waits(encoding: &'static str, login: bool, go: std::sync::mpsc::Receiver<()>) -> Camera {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let run = std::thread::spawn(move || {
        let (sock, _) = listener.accept().unwrap();
        let mut out = sock.try_clone().unwrap();
        let mut input = BufReader::new(sock);
        let mut asked = Vec::new();
        // Where the viewer wants UDP, and the socket it is sent from.
        let mut udp: Option<(std::net::UdpSocket, u16)> = None;
        while let Some((request, cseq, authorized, client_port)) = read_request(&mut input) {
            let method = request.split(' ').next().unwrap().to_string();
            asked.push((request, authorized));
            if login && !authorized {
                let _ = write!(
                    out,
                    "RTSP/1.0 401 Unauthorized\r\nCSeq: {cseq}\r\nWWW-Authenticate: Digest realm=\"cam\", nonce=\"abc\"\r\n\r\n"
                );
                continue;
            }
            let (headers, body) = match method.as_str() {
                // An answer the library refuses, naming the whole address in its error.
                "DESCRIBE" if encoding == "HTML" => ("Content-Type: text/html\r\n".into(), String::new()),
                "DESCRIBE" => {
                    let sdp = format!(
                        "v=0\r\no=- 0 0 IN IP4 127.0.0.1\r\ns=cam\r\nt=0 0\r\nm=audio 0 RTP/AVP 0\r\na=control:audio\r\n\
                         m=video 0 RTP/AVP 96\r\na=rtpmap:96 {encoding}/90000\r\n\
                         a=fmtp:96 packetization-mode=1;sprop-parameter-sets={SPS_PPS}\r\na=control:video\r\n"
                    );
                    (
                        format!(
                            "Content-Type: application/sdp\r\nContent-Base: rtsp://127.0.0.1:{port}/main/\r\nContent-Length: {}\r\n",
                            sdp.len()
                        ),
                        sdp,
                    )
                }
                "SETUP" if client_port.is_some() => {
                    let from = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
                    let (to, own) = (client_port.unwrap(), from.local_addr().unwrap().port());
                    udp = Some((from, to));
                    let ports = format!("client_port={to}-{};server_port={own}-{}", to + 1, own.saturating_add(1));
                    (format!("Session: 1;timeout=60\r\nTransport: RTP/AVP;unicast;{ports}\r\n"), String::new())
                }
                "SETUP" => (
                    "Session: 1;timeout=60\r\nTransport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n".into(),
                    String::new(),
                ),
                _ => ("Session: 1\r\n".into(), String::new()),
            };
            let _ = write!(out, "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\n{headers}\r\n{body}");
            if method == "PLAY" {
                go.recv().unwrap();
                // Coded slices: IDR (type 5), then two others (type 1), each a frame of its own.
                for (i, nal) in [&[0x65u8, 0x88, 1][..], &[0x41, 0x9a, 2], &[0x41, 0x9a, 3], &[0x41, 0x9a, 4]]
                    .iter()
                    .enumerate()
                {
                    let p = rtp(i as u16, 3000 * i as u32, nal);
                    if let Some((from, to)) = &udp {
                        from.send_to(&p, ("127.0.0.1", *to)).unwrap();
                        continue;
                    }
                    let mut m = vec![b'$', 0];
                    m.extend_from_slice(&(p.len() as u16).to_be_bytes());
                    m.extend_from_slice(&p);
                    let _ = out.write_all(&m);
                }
            }
        }
        asked
    });
    Camera { port, run }
}

fn read_request(input: &mut BufReader<TcpStream>) -> Option<(String, String, bool, Option<u16>)> {
    let (mut first, mut cseq, mut authorized, mut client_port) = (String::new(), String::new(), false, None);
    loop {
        // RTCP from the viewer, interleaved with its requests.
        if first.is_empty() && *input.fill_buf().ok()?.first()? == b'$' {
            let mut head = [0; 4];
            input.read_exact(&mut head).ok()?;
            let mut rest = vec![0; u16::from_be_bytes([head[2], head[3]]) as usize];
            input.read_exact(&mut rest).ok()?;
            continue;
        }
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            return Some((first, cseq, authorized, client_port));
        }
        if first.is_empty() {
            first = line.to_string();
        } else if let Some((name, value)) = line.split_once(':') {
            match name.to_ascii_lowercase().as_str() {
                "cseq" => cseq = value.trim().to_string(),
                "transport" => {
                    client_port = value.split("client_port=").nth(1).and_then(|p| p.split(['-', ';']).next()?.trim().parse().ok());
                }
                "authorization" => authorized = value.contains("username=\"me\""),
                _ => {}
            }
        }
    }
}

fn rtp(seq: u16, time: u32, nal: &[u8]) -> Vec<u8> {
    let mut p = vec![0x80, 0x80 | 96]; // version 2; marker (the frame's last packet), type 96
    p.extend_from_slice(&seq.to_be_bytes());
    p.extend_from_slice(&time.to_be_bytes());
    p.extend_from_slice(&7u32.to_be_bytes());
    p.extend_from_slice(nal);
    p
}

fn source(url: String, username: &str) -> VideoSource {
    VideoSource::Rtsp {
        address: VideoAddress {
            url,
            username: username.into(),
            password: "secret".into(),
        },
        transport: RtspTransport::Tcp,
    }
}

/// (kind, key, bytes) of every record until there are `n`.
async fn records(videos: &Videos, id: u32, n: usize) -> Vec<(u8, bool, Vec<u8>)> {
    let mut out = Vec::new();
    for _ in 0..20 {
        let b = videos.take(id).await.unwrap();
        let mut i = 0;
        while i < b.len() {
            let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
            out.push((b[i], b[i + 1] == 1, b[i + 16..i + 16 + len].to_vec()));
            i += 16 + len;
        }
        if out.len() >= n {
            return out;
        }
    }
    panic!("only {} records arrived", out.len());
}

fn text(r: &(u8, bool, Vec<u8>)) -> &str {
    std::str::from_utf8(&r.2).unwrap()
}

#[tokio::test]
async fn h264_from_a_camera_that_wants_a_login() {
    let cam = camera("H264", true);
    let videos = Videos::default();
    let id = videos.open(source(format!("rtsp://127.0.0.1:{}/main", cam.port), "me"));
    let r = records(&videos, id, 4).await;
    assert_eq!(r[0].0, 1, "{}", text(&r[0]));
    assert!(text(&r[0]).contains("\"codec\":\"avc1.42001E\""), "{}", text(&r[0]));
    // Length-prefixed, as WebCodecs wants them with an avcC.
    assert_eq!(r[1], (2, true, vec![0, 0, 0, 3, 0x65, 0x88, 1]));
    assert_eq!(r[2], (2, false, vec![0, 0, 0, 3, 0x41, 0x9a, 2]));

    videos.close(id);
    assert!(videos.take(id).await.is_err());
    // The camera is told, not just left.
    let asked = cam.run.join().unwrap();
    assert!(asked.last().unwrap().0.starts_with("TEARDOWN"), "{asked:?}");
    // The video, not the audio before it.
    let setup = asked.iter().find(|(r, _)| r.starts_with("SETUP")).unwrap();
    assert!(setup.0.contains("/main/video"), "{asked:?}");
}

#[tokio::test]
async fn h264_over_udp() {
    let cam = camera("H264", false);
    let videos = Videos::default();
    let VideoSource::Rtsp { address, .. } = source(format!("rtsp://127.0.0.1:{}/main", cam.port), "") else {
        unreachable!()
    };
    let transport = RtspTransport::Udp;
    let id = videos.open(VideoSource::Rtsp { address, transport });
    let r = records(&videos, id, 2).await;
    assert!(text(&r[0]).contains("\"codec\":\"avc1.42001E\""), "{}", text(&r[0]));
    assert_eq!(r[1], (2, true, vec![0, 0, 0, 3, 0x65, 0x88, 1]));
}

#[tokio::test]
async fn an_answer_that_is_no_stream_ends_it_without_naming_the_address() {
    let cam = camera("HTML", false);
    let videos = Videos::default();
    let id = videos.open(source(format!("rtsp://127.0.0.1:{}/main?password=SECRET", cam.port), ""));
    let r = records(&videos, id, 1).await;
    assert!(text(&r[0]).contains("\"reason\":\"unsupported\""), "{}", text(&r[0]));
    assert!(!text(&r[0]).contains("SECRET") && !text(&r[0]).contains("rtsp:"), "{}", text(&r[0]));
}

/// The fake camera takes one connection: a second one would get nothing.
#[tokio::test]
async fn two_panels_share_one_connection() {
    // Both watch before it sends: it sends its key frame only once.
    let (go, wait) = std::sync::mpsc::channel();
    let cam = camera_that_waits("H264", false, wait);
    let videos = Videos::default();
    let url = format!("rtsp://127.0.0.1:{}/main", cam.port);
    let (a, b) = (videos.open(source(url.clone(), "")), videos.open(source(url, "")));
    go.send(()).unwrap();
    for id in [a, b] {
        assert_eq!(records(&videos, id, 2).await[1], (2, true, vec![0, 0, 0, 3, 0x65, 0x88, 1]));
    }
    videos.close(a);
    assert!(videos.take(b).await.is_ok());
    videos.close(b);
    let asked = cam.run.join().unwrap();
    assert_eq!(asked.iter().filter(|(r, _)| r.starts_with("DESCRIBE")).count(), 1, "{asked:?}");
}

#[tokio::test]
async fn a_wrong_login_is_said_and_not_tried_again() {
    let cam = camera("H264", true);
    let videos = Videos::default();
    let id = videos.open(source(format!("rtsp://127.0.0.1:{}/main", cam.port), "someone"));
    let r = records(&videos, id, 1).await;
    assert_eq!(r[0].0, 4);
    assert!(text(&r[0]).contains("\"reason\":\"login\""), "{}", text(&r[0]));
}

#[tokio::test]
async fn a_codec_mcs_cannot_play_is_named() {
    let cam = camera("MP4V-ES", false);
    let videos = Videos::default();
    let id = videos.open(source(format!("rtsp://127.0.0.1:{}/main", cam.port), ""));
    let r = records(&videos, id, 1).await;
    assert!(
        text(&r[0]).contains("\"reason\":\"unsupported\"") && text(&r[0]).contains("MP4V-ES"),
        "{}",
        text(&r[0])
    );
}

#[tokio::test]
async fn no_camera_there() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let videos = Videos::default();
    let id = videos.open(source(format!("rtsp://127.0.0.1:{port}/main"), ""));
    let r = records(&videos, id, 1).await;
    assert!(text(&r[0]).contains("\"reason\":\"lost\""), "{}", text(&r[0]));
    let id = videos.open(source("rtsps://127.0.0.1/main".into(), ""));
    assert!(text(&records(&videos, id, 1).await[0]).contains("rtsps"));
}
