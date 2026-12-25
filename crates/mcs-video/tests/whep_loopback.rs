//! A WebRTC (WHEP) server on loopback that sends made-up H.264 frames.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use mcs_video::{VideoAddress, VideoSource, Videos};
use str0m::change::SdpOffer;
use str0m::media::{MediaTime, Mid};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc};

const KEY: &[u8] = &[0, 0, 0, 1, 0x67, 0x42, 0, 0x1f, 1, 0, 0, 0, 1, 0x68, 1, 0, 0, 0, 1, 0x65, 0x88, 7];
const OTHER: &[u8] = &[0, 0, 0, 1, 0x41, 0x9a, 9];

/// One viewer's session: a key frame only when it is asked for one, as some servers do.
fn send(mut rtc: Rtc, socket: UdpSocket) {
    let me = socket.local_addr().unwrap();
    let began = Instant::now();
    let (mut mid, mut asked, mut sent): (Option<Mid>, bool, u32) = (None, false, 0);
    let mut buf = vec![0; 2000];
    while rtc.is_alive() && began.elapsed() < Duration::from_secs(20) {
        let timeout = loop {
            match rtc.poll_output().unwrap() {
                Output::Timeout(t) => break t,
                Output::Transmit(t) => drop(socket.send_to(&t.contents, t.destination)),
                Output::Event(Event::MediaAdded(m)) => mid = Some(m.mid),
                Output::Event(Event::KeyframeRequest(_)) => asked = true,
                Output::Event(_) => {}
            }
        };
        if let Some(mid) = mid.filter(|_| rtc.is_connected() && began.elapsed() > Duration::from_millis(33) * sent) {
            let writer = rtc.writer(mid).unwrap();
            let pt = writer.payload_params().next().unwrap().pt();
            let frame = if std::mem::take(&mut asked) { KEY } else { OTHER };
            writer.write(pt, Instant::now(), MediaTime::from_90khz(u64::from(sent) * 3000), frame).unwrap();
            sent += 1;
            continue;
        }
        let wait = timeout
            .saturating_duration_since(Instant::now())
            .clamp(Duration::from_millis(1), Duration::from_millis(10));
        socket.set_read_timeout(Some(wait)).unwrap();
        let input = match socket.recv_from(&mut buf) {
            Ok((n, source)) => Input::Receive(
                Instant::now(),
                Receive {
                    proto: Protocol::Udp,
                    source,
                    destination: me,
                    contents: buf[..n].try_into().unwrap(),
                },
            ),
            Err(_) => Input::Timeout(Instant::now()),
        };
        if rtc.handle_input(input).is_err() {
            return;
        }
    }
}

/// Its address, and the first line of each request.
fn server() -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/cam/whep", listener.local_addr().unwrap());
    let (tx, asked) = channel();
    std::thread::spawn(move || {
        for mut sock in listener.incoming().flatten() {
            let mut input = BufReader::new(sock.try_clone().unwrap());
            let lines: Vec<_> = input.by_ref().lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let length = lines
                .iter()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse().ok());
            let mut offer = vec![0; length.unwrap_or(0)];
            input.read_exact(&mut offer).unwrap();
            let mut answer = String::new();
            if lines[0].starts_with("POST") {
                let mut rtc = Rtc::builder().clear_codecs().enable_h264(true).build(Instant::now());
                let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
                rtc.add_local_candidate(Candidate::host(socket.local_addr().unwrap(), "udp").unwrap());
                let offer = SdpOffer::from_sdp_string(std::str::from_utf8(&offer).unwrap()).unwrap();
                answer = rtc.sdp_api().accept_offer(offer).unwrap().to_sdp_string();
                std::thread::spawn(move || send(rtc, socket));
            }
            let _ = tx.send(lines[0].clone());
            let _ = write!(
                sock,
                "HTTP/1.1 201 X\r\nLocation: /cam/whep/1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    (url, asked)
}

/// Kind, key, and content of the next `n` records.
async fn records(videos: &Videos, id: u32, n: usize) -> Vec<(u8, bool, Vec<u8>)> {
    let began = Instant::now();
    let mut out = Vec::new();
    while out.len() < n {
        assert!(began.elapsed() < Duration::from_secs(15), "only {out:?}");
        let b = videos.take(id).await.unwrap();
        let mut i = 0;
        while i < b.len() {
            let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
            out.push((b[i], b[i + 1] == 1, b[i + 16..i + 16 + len].to_vec()));
            i += 16 + len;
        }
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn frames_begin_at_a_key_frame_that_is_asked_for() {
    let (url, asked) = server();
    let source = VideoSource::Web {
        address: VideoAddress {
            url,
            username: String::new(),
            password: String::new(),
        },
        stream: None,
    };
    let videos = Videos::local();
    let first = videos.open(source.clone());
    let got = records(&videos, first, 4).await;
    assert_eq!((got[0].0, String::from_utf8_lossy(&got[0].2).contains("\"avc1\"")), (1, true), "{got:?}");
    assert_eq!((got[1].0, got[1].1, got[1].2.as_slice()), (2, true, KEY));
    assert_eq!((got[2].0, got[2].1, got[2].2.as_slice()), (2, false, OTHER));

    // Another panel watches along, on the same session.
    let second = videos.open(source);
    assert_eq!(records(&videos, second, 1).await[0].0, 1);
    videos.close(first);
    let wait = Duration::from_secs(5);
    assert!(asked.recv_timeout(wait).unwrap().starts_with("POST /cam/whep "));
    assert!(asked.try_recv().is_err(), "the other panel still watches");
    videos.close(second);
    assert!(asked.recv_timeout(wait).unwrap().starts_with("DELETE /cam/whep/1 "));
}
