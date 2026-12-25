//! Web streams from a server on loopback: MJPEG, an HLS playlist, a file in parts, a WHEP answer.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;

use mcs_video::{VideoAddress, VideoSource, Videos, WebStreamKind};

/// Answers each request with what `answer` gives for its first line (status, headers, body); each
/// request (its headers and body) is sent to the returned channel.
fn server(answer: impl Fn(&str) -> (u16, String, Vec<u8>) + Send + 'static) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for sock in listener.incoming().flatten() {
            let mut input = BufReader::new(sock.try_clone().unwrap());
            let mut request = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                if input.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                request.push_str(&line);
            }
            let mut body = vec![0; length];
            input.read_exact(&mut body).unwrap();
            request.push_str(&String::from_utf8_lossy(&body));
            let (status, headers, body) = answer(request.lines().next().unwrap_or_default());
            let _ = tx.send(request);
            let mut sock = sock;
            let _ = write!(sock, "HTTP/1.1 {status} X\r\n{headers}Connection: close\r\n\r\n");
            let _ = sock.write_all(&body);
        }
    });
    (base, rx)
}

fn web(url: String, stream: Option<WebStreamKind>) -> VideoSource {
    VideoSource::Web {
        address: VideoAddress {
            url,
            username: "me".into(),
            password: "secret".into(),
        },
        stream,
    }
}

/// The next records, as text (`kind:bytes`).
async fn next(videos: &Videos, id: u32) -> Vec<String> {
    for _ in 0..10 {
        let b = videos.take(id).await.unwrap();
        let (mut out, mut i) = (Vec::new(), 0);
        while i < b.len() {
            let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
            out.push(format!("{}:{}", b[i], String::from_utf8_lossy(&b[i + 16..i + 16 + len])));
            i += 16 + len;
        }
        if !out.is_empty() {
            return out;
        }
    }
    panic!("nothing arrived");
}

#[tokio::test]
async fn mjpeg_is_found_out_and_received() {
    let (base, asked) = server(|_| {
        let body = b"--f\r\nContent-Length: 3\r\n\r\none\r\n--f\r\nContent-Length: 3\r\n\r\ntwo\r\n--f--\r\n".to_vec();
        (200, "Content-Type: multipart/x-mixed-replace;boundary=f\r\n".into(), body)
    });
    let videos = Videos::default();
    let id = videos.open(web(format!("{base}/video.cgi"), None));
    let mut got = next(&videos, id).await;
    while !got.last().unwrap().starts_with("4:") {
        got.extend(next(&videos, id).await);
    }
    assert!(got[0].starts_with("1:{\"codec\":\"jpeg\""), "{got:?}");
    // Only the newest picture waits: "one" may be gone, "two" never is.
    assert!(got.contains(&"2:two".to_string()), "{got:?}");
    assert!(got.last().unwrap().contains("\"lost\""), "{got:?}");
    assert!(asked.recv().unwrap().to_lowercase().contains("authorization: basic"));
}

#[tokio::test]
async fn a_web_page_is_not_a_stream() {
    let (base, _) = server(|_| (200, "Content-Type: text/html\r\n".into(), b"<html>".to_vec()));
    let videos = Videos::default();
    let id = videos.open(web(format!("{base}/"), None));
    let got = next(&videos, id).await;
    assert!(got[0].contains("\"unsupported\"") && got[0].contains("web page"), "{got:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn hls_requests_go_through_its_session() {
    let (base, asked) = server(|first| match first {
        f if f.contains("/live.m3u8") => (200, "Content-Type: application/vnd.apple.mpegurl\r\n".into(), b"#EXTM3U".to_vec()),
        _ => (403, String::new(), Vec::new()),
    });
    let videos = Videos::default();
    let url = format!("{base}/live.m3u8");
    let id = videos.open(web(url.clone(), None));
    assert_eq!(next(&videos, id).await, ["3:\"hls\""]);
    let f = videos.fetch(id, &url, None, None).unwrap();
    assert_eq!((f.head.url.as_str(), f.bytes.as_slice()), (url.as_str(), &b"#EXTM3U"[..]));
    assert!(asked.recv().unwrap().to_lowercase().contains("authorization: basic"));
    // The server ignored the range and sent the whole.
    assert_eq!(videos.fetch(id, &url, Some(1), Some(3)).unwrap().bytes, b"EXT");
    // Another server never gets the login.
    let (other, other_asked) = server(|_| (200, String::new(), b"x".to_vec()));
    videos.fetch(id, &format!("{other}/a.ts"), None, None).unwrap();
    assert!(!other_asked.recv().unwrap().to_lowercase().contains("authorization"));
    // A refused login ends the stream, with its reason.
    videos.fetch(id, &format!("{base}/seg.ts"), None, None).unwrap_err();
    assert!(next(&videos, id).await[0].contains("\"login\""));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_played_in_parts() {
    let (base, asked) = server(|_| {
        (
            206,
            "Content-Type: video/mp4\r\nContent-Range: bytes 0-0/9\r\nContent-Length: 1\r\n".into(),
            b"a".to_vec(),
        )
    });
    let videos = Videos::default();
    let id = videos.open(web(format!("{base}/clip.mp4"), None));
    assert_eq!(next(&videos, id).await, ["3:\"file\""]);
    asked.recv().unwrap();
    let p = videos.file_part(id, Some("bytes=0-")).unwrap();
    assert_eq!(
        (p.content_type.as_str(), p.content_range.as_str(), p.bytes.as_slice()),
        ("video/mp4", "bytes 0-0/9", &b"a"[..])
    );
    // Never the whole file at once.
    assert!(asked.recv().unwrap().to_lowercase().contains("range: bytes=0-2097151"));

    let (whole, _) = server(|_| (200, "Content-Type: video/mp4\r\n".into(), b"abc".to_vec()));
    let id = videos.open(web(format!("{whole}/clip.mp4"), None));
    assert!(next(&videos, id).await[0].contains("\"unsupported\""));
}

/// Lines without end, never a picture: closing the panel lets go of the connection.
#[tokio::test(flavor = "multi_thread")]
async fn closing_ends_a_stream_that_never_sends_a_picture() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v", listener.local_addr().unwrap());
    let (tx, left) = mpsc::channel();
    let (tx_started, started) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let _ = BufReader::new(sock.try_clone().unwrap()).read_line(&mut String::new());
        let _ = write!(sock, "HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace;boundary=f\r\n\r\n");
        let _ = tx_started.send(());
        while sock.write_all(b"junk\r\n").is_ok() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let _ = tx.send(());
    });
    let videos = Videos::default();
    let id = videos.open(web(url, None));
    started.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(next(&videos, id).await[0].starts_with("1:"));
    videos.close(id);
    left.recv_timeout(std::time::Duration::from_secs(5)).expect("still connected");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whep_session_on_another_server_is_ended_without_the_login() {
    let (second, asked) = server(|first| match first {
        f if f.starts_with("POST") => (201, "Location: 7\r\nContent-Length: 3\r\n".into(), b"v=0".to_vec()),
        _ => (200, String::new(), Vec::new()),
    });
    let (first, _) = server(move |_| (307, format!("Location: {second}/new/whep\r\n"), Vec::new()));
    let videos = Videos::default();
    videos.open(web(format!("{first}/old/whep"), None));
    let wait = std::time::Duration::from_secs(5);
    let (post, delete) = (asked.recv_timeout(wait).unwrap(), asked.recv_timeout(wait).unwrap());
    assert!(delete.starts_with("DELETE /new/7 "), "{delete}");
    assert!(!format!("{post}{delete}").to_lowercase().contains("authorization"), "{post}{delete}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whep_session_without_video_is_ended() {
    let answer = b"v=0\r\nm=video 0 UDP/TLS/RTP/SAVPF 96\r\n".to_vec();
    let (base, asked) = server(move |first| match first {
        f if f.starts_with("POST") => (201, format!("Location: /cam/whep/7\r\nContent-Length: {}\r\n", answer.len()), answer.clone()),
        _ => (200, String::new(), Vec::new()),
    });
    let videos = Videos::default();
    let id = videos.open(web(format!("{base}/cam/whep"), None));
    assert!(next(&videos, id).await[0].contains("\"unsupported\""));
    let post = asked.recv().unwrap();
    assert!(
        post.starts_with("POST /cam/whep ") && post.to_lowercase().contains("authorization: basic"),
        "{post}"
    );
    assert!(
        post.contains("a=recvonly") && post.contains("H264/90000") && post.contains(" 127.0.0.1 "),
        "{post}"
    );
    let wait = std::time::Duration::from_secs(5);
    assert!(asked.recv_timeout(wait).unwrap().starts_with("DELETE /cam/whep/7 "));
}
