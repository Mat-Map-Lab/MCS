//! A fake RTK base for trying SETTINGS > RTK / GPS Inject without hardware: on 127.0.0.1 (port
//! `MCS_FAKE_BASE_PORT`, default 2101) it streams RTCM 3 frames once a second (base position,
//! GPS / GLONASS / Galileo / BeiDou MSM4, GLONASS biases), filled with zeros: the framing is real,
//! the contents are not. A client that sends an HTTP request is treated as an NTRIP client: "GET /"
//! gets a source table, "GET /<mount>" the stream after "ICY 200 OK". Anything else (MCS's TCP
//! source) gets the stream at once.
//!
//! `cargo run -p mcs-rtk --example fake_base` (from the repository root).

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use mcs_rtk::packets::rtcm_frame;

/// Message number and payload length of each frame in a second.
const EPOCH: &[(u16, usize)] = &[(1005, 19), (1074, 180), (1084, 150), (1094, 160), (1124, 140), (1230, 6)];

fn frame(number: u16, len: usize) -> Vec<u8> {
    let mut p = vec![0u8; len];
    p[0] = (number >> 4) as u8;
    p[1] = ((number & 0x0f) << 4) as u8;
    rtcm_frame(&p)
}

fn serve(sock: TcpStream) -> std::io::Result<()> {
    let peer = sock.peer_addr()?;
    sock.set_read_timeout(Some(Duration::from_millis(300)))?;
    let mut reader = BufReader::new(sock.try_clone()?);
    let mut first = String::new();
    let mut w = sock;
    // An NTRIP client speaks first; a plain TCP client waits for data.
    if reader.read_line(&mut first).is_ok() && first.starts_with("GET ") {
        let mount = first.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/').to_string();
        loop {
            let mut l = String::new();
            if reader.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" {
                break;
            }
        }
        if mount.is_empty() {
            println!("{peer}: source table");
            w.write_all(
                b"SOURCETABLE 200 OK\r\nServer: MCS fake base/1.0\r\nContent-Type: text/plain\r\n\r\n\
                  STR;MEIGS;Chicago;RTCM 3.2;1005(1),1074(1),1084(1),1094(1),1124(1),1230(1);2;GPS+GLO+GAL+BDS;MCS;USA;41.86;-87.61;0;0;fake;none;N;N;5000;fake base\r\n\
                  STR;VRS;Chicago network;RTCM 3.2;1074(1);2;GPS;MCS;USA;41.90;-87.65;1;1;fake;none;N;N;5000;needs GGA\r\n\
                  ENDSOURCETABLE\r\n",
            )?;
            return Ok(());
        }
        println!("{peer}: NTRIP stream {mount}");
        w.write_all(b"ICY 200 OK\r\n")?;
    } else {
        println!("{peer}: TCP stream");
    }
    w.set_write_timeout(Some(Duration::from_secs(2)))?;
    loop {
        for &(n, len) in EPOCH {
            w.write_all(&frame(n, len))?;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn main() {
    let port: u16 = std::env::var("MCS_FAKE_BASE_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(2101);
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("listen");
    println!("fake RTK base on 127.0.0.1:{port} (TCP stream, or NTRIP mountpoints MEIGS and VRS)");
    for sock in listener.incoming().flatten() {
        std::thread::spawn(move || {
            if let Err(e) = serve(sock) {
                println!("client gone: {e}");
            }
        });
    }
}
