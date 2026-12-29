//! The connection end to end on 127.0.0.1: a fake NTRIP caster (Ntrip 1.0 and 2.0 answers, a
//! stream that needs the position, a refused account, the source table), a fake TCP base and a
//! fake u-blox base surveying in. The sink stands in for the vehicle link.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_geo::ecef;
use mcs_rtk::ntrip::{self, Caster};
use mcs_rtk::packets::{rtcm_frame, ubx_frame};
use mcs_rtk::ubx;
use mcs_rtk::{RoverPosition, Rtk, RtkConnect, RtkSource, RtkState, RtkStatus, SurveyInSettings};

fn payload(number: u16, len: usize) -> Vec<u8> {
    let mut p = vec![0u8; len];
    p[0] = (number >> 4) as u8;
    p[1] = ((number & 0x0f) << 4) as u8;
    p
}

/// An Rtk whose sink records what reached the "vehicle", with a vehicle position.
fn rtk() -> (Rtk, Arc<Mutex<Vec<Vec<u8>>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let s = sent.clone();
    let rtk = Rtk::new(
        Arc::new(move |f: &[u8]| {
            s.lock().unwrap().push(f.to_vec());
            Ok(())
        }),
        Arc::new(|| {
            Some(RoverPosition {
                lat: 41.8586,
                lon: -87.6081,
                alt_msl: 180.0,
            })
        }),
    );
    (rtk, sent)
}

fn wait(rtk: &Rtk, what: &str, ok: impl Fn(&RtkStatus) -> bool) -> RtkStatus {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let s = rtk.status();
        if ok(&s) {
            return s;
        }
        assert!(Instant::now() < until, "waiting for {what}: {s:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn ntrip(port: u16, mountpoint: &str, username: &str, send_position: bool) -> RtkConnect {
    RtkConnect {
        source: RtkSource::Ntrip {
            caster: Caster {
                host: "127.0.0.1".into(),
                port,
                username: username.into(),
                password: "pw".into(),
            },
            mountpoint: mountpoint.into(),
            send_position,
        },
        ublox_setup: false,
        survey_in: SurveyInSettings::default(),
    }
}

/// The request's lines up to the blank one.
fn read_request(r: &mut BufReader<TcpStream>) -> Vec<String> {
    let mut lines = Vec::new();
    loop {
        let mut l = String::new();
        if r.read_line(&mut l).unwrap() == 0 || l == "\r\n" {
            return lines;
        }
        lines.push(l.trim_end().to_string());
    }
}

#[test]
fn ntrip_1_stream_that_needs_the_position() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (sock, _) = listener.accept().unwrap();
        let mut r = BufReader::new(sock.try_clone().unwrap());
        let request = read_request(&mut r);
        let mut w = sock;
        w.write_all(b"ICY 200 OK\r\n").unwrap();
        // Data only after the position came (a virtual reference station).
        let mut gga = String::new();
        r.read_line(&mut gga).unwrap();
        tx.send((request, gga)).unwrap();
        for n in [1005u16, 1074, 1084, 1094, 1124] {
            w.write_all(&rtcm_frame(&payload(n, 60))).unwrap();
        }
        // Too long for GPS_RTCM_DATA's 4 fragments.
        w.write_all(&rtcm_frame(&payload(1077, 800))).unwrap();
        std::thread::sleep(Duration::from_secs(5));
    });
    let (rtk, sent) = rtk();
    rtk.connect(ntrip(port, "VRS3", "me", true)).unwrap();
    let (request, gga) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(request[0], "GET /VRS3 HTTP/1.0");
    assert!(request.iter().any(|l| l.starts_with("User-Agent: NTRIP ")), "{request:?}");
    assert!(request.contains(&"Authorization: Basic bWU6cHc=".to_string()), "{request:?}");
    assert!(gga.starts_with("$GPGGA,") && gga.contains(",4151.51600,N,08736.48600,W,"), "{gga}");

    let s = wait(&rtk, "six frames", |s| s.frames == 6);
    assert_eq!(s.state, RtkState::Connected);
    assert_eq!(s.sent, 5);
    assert_eq!(s.too_long, 1);
    assert_eq!(sent.lock().unwrap().len(), 5);
    assert_eq!(
        s.messages.iter().map(|m| m.number).collect::<Vec<_>>(),
        vec![1005, 1074, 1077, 1084, 1094, 1124]
    );
    assert_eq!(s.constellations.len(), 4);
    assert!(!s.can_configure, "a caster isn't a base MCS can set up");
    assert!(rtk.restart_survey_in(SurveyInSettings::default()).is_err());
    assert_eq!(rtk.disconnect().state, RtkState::Off);
}

#[test]
fn ntrip_2_chunked_and_inject_off() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (sock, _) = listener.accept().unwrap();
        let mut r = BufReader::new(sock.try_clone().unwrap());
        read_request(&mut r);
        let mut w = sock;
        w.write_all(b"HTTP/1.1 200 OK\r\nNtrip-Version: Ntrip/2.0\r\nTransfer-Encoding: chunked\r\n\r\n")
            .unwrap();
        // Two frames split across chunks at awkward places.
        let mut data = rtcm_frame(&payload(1074, 100));
        data.extend(rtcm_frame(&payload(1084, 50)));
        for part in data.chunks(37) {
            w.write_all(format!("{:x}\r\n", part.len()).as_bytes()).unwrap();
            w.write_all(part).unwrap();
            w.write_all(b"\r\n").unwrap();
        }
        std::thread::sleep(Duration::from_secs(5));
    });
    let (rtk, sent) = rtk();
    rtk.set_inject(false);
    rtk.connect(ntrip(port, "M", "", false)).unwrap();
    let s = wait(&rtk, "two frames", |s| s.frames == 2);
    assert!(!s.inject);
    assert_eq!(s.sent, 0, "shown, not sent");
    assert!(sent.lock().unwrap().is_empty());
    assert!(!s.waiting_for_position);
}

#[test]
fn ntrip_refusals_say_why() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for answer in [&b"HTTP/1.0 401 Unauthorized\r\n\r\n"[..], b"SOURCETABLE 200 OK\r\n\r\nENDSOURCETABLE\r\n"] {
            let (sock, _) = listener.accept().unwrap();
            let mut r = BufReader::new(sock.try_clone().unwrap());
            read_request(&mut r);
            let mut w = sock;
            w.write_all(answer).unwrap();
        }
    });
    let (rtk, _) = rtk();
    rtk.connect(ntrip(port, "M", "me", false)).unwrap();
    let s = wait(&rtk, "a refusal", |s| s.state == RtkState::Retrying);
    assert_eq!(s.error.as_deref(), Some("the caster refused the username or password"));
    let s = wait(&rtk, "no such mountpoint", |s| s.error.as_deref().is_some_and(|e| e.contains("no mountpoint")));
    assert_eq!(s.state, RtkState::Retrying);
    rtk.disconnect();
}

#[test]
fn ntrip_source_table() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (sock, _) = listener.accept().unwrap();
        let mut r = BufReader::new(sock.try_clone().unwrap());
        let request = read_request(&mut r);
        assert_eq!(request[0], "GET / HTTP/1.0");
        let mut w = sock;
        w.write_all(
            b"SOURCETABLE 200 OK\r\nServer: Fake/1.0\r\nContent-Type: text/plain\r\n\r\n\
              STR;NEAR1;Chicago;RTCM 3.2;1005(10),1074(1);2;GPS+GLO;Net;USA;41.86;-87.61;0;0;x;none;B;N;2400;\r\n\
              STR;VRS;Network;RTCM 3.2;1074(1);2;GPS;Net;USA;41.90;-87.60;1;1;x;none;B;N;2400;\r\n\
              ENDSOURCETABLE\r\n",
        )
        .unwrap();
        // Doesn't close: the client stops at ENDSOURCETABLE.
        let mut b = [0u8; 1];
        let _ = w.read(&mut b);
    });
    let caster = Caster {
        host: "127.0.0.1".into(),
        port,
        username: String::new(),
        password: String::new(),
    };
    let m = ntrip::mountpoints(&caster).unwrap();
    assert_eq!(m.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), vec!["NEAR1", "VRS"]);
    assert!(!m[0].needs_position && m[1].needs_position);
}

#[test]
fn tcp_source_reconnects_after_a_drop() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for n in [1005u16, 1074] {
            let (mut sock, _) = listener.accept().unwrap();
            // Noise first (a base also sends NMEA), then a frame, then the connection drops.
            sock.write_all(b"$GNGGA,,,,,,0,,,,,,,,*66\r\n").unwrap();
            sock.write_all(&rtcm_frame(&payload(n, 30))).unwrap();
            std::thread::sleep(Duration::from_millis(200));
        }
        std::thread::sleep(Duration::from_secs(10));
    });
    let (rtk, sent) = rtk();
    rtk.connect(RtkConnect {
        source: RtkSource::Tcp {
            host: "127.0.0.1".into(),
            port,
        },
        ublox_setup: false,
        survey_in: SurveyInSettings::default(),
    })
    .unwrap();
    let s = wait(&rtk, "a frame from each connection", |s| s.frames == 2);
    assert_eq!(s.sent, 2);
    let numbers: Vec<u16> = sent.lock().unwrap().iter().map(|f| mcs_rtk::packets::message_number(f).unwrap()).collect();
    assert_eq!(numbers, vec![1005, 1074]);
    rtk.disconnect();
}

/// UBX-NAV-SVIN as a u-blox receiver sends it (the F9 HPG Interface Description, UBX-22008968):
/// the mean ECEF position in cm plus 0.1 mm, its accuracy in 0.1 mm.
fn nav_svin(duration_s: u32, mean: [f64; 3], accuracy_m: f64, observations: u32, valid: bool, active: bool) -> Vec<u8> {
    let mut p = [0u8; 40];
    p[8..12].copy_from_slice(&duration_s.to_le_bytes());
    for (i, v) in mean.iter().enumerate() {
        let tenths_mm = (v * 10_000.0).round() as i64;
        let (cm, hp) = (tenths_mm / 100, tenths_mm % 100);
        p[12 + 4 * i..16 + 4 * i].copy_from_slice(&(cm as i32).to_le_bytes());
        p[24 + i] = hp as i8 as u8;
    }
    p[28..32].copy_from_slice(&((accuracy_m * 10_000.0) as u32).to_le_bytes());
    p[32..36].copy_from_slice(&observations.to_le_bytes());
    p[36] = valid as u8;
    p[37] = active as u8;
    ubx_frame(ubx::CLASS_NAV, ubx::NAV_SVIN, &p)
}

/// The positions the page gets are absent or all numbers: serde writes NaN as null.
fn positions_are_numbers(s: &RtkStatus) {
    let json = serde_json::to_value(s).unwrap();
    for p in [&json["surveyIn"]["position"], &json["base"]] {
        if !p.is_null() {
            for k in ["lat", "lon", "heightM", "accuracyM"] {
                assert!(p[k].is_number(), "{k} is {} in {p}", p[k]);
            }
        }
    }
}

/// Issue #250: a u-blox base starting a survey-in reports no observations and a mean at Earth's
/// center first; that became NaN, null on the page, and the page crashed. Then the survey-in
/// finishes and its position becomes the base's.
#[test]
fn ublox_base_survey_in_from_start_to_finish() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (next, go) = std::sync::mpsc::channel::<()>();
    let here = ecef::llh_to_ecef(41.8586, -87.6081, 150.25);
    std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        sock.write_all(&nav_svin(0, [0.0; 3], 0.0, 0, false, true)).unwrap();
        sock.write_all(&rtcm_frame(&payload(1005, 19))).unwrap();
        go.recv().unwrap();
        sock.write_all(&nav_svin(75, here, 1.8, 75, true, false)).unwrap();
        sock.write_all(&rtcm_frame(&payload(1074, 30))).unwrap();
        std::thread::sleep(Duration::from_secs(10));
    });
    let (rtk, _) = rtk();
    rtk.connect(RtkConnect {
        source: RtkSource::Tcp {
            host: "127.0.0.1".into(),
            port,
        },
        ublox_setup: false,
        survey_in: SurveyInSettings::default(),
    })
    .unwrap();

    let s = wait(&rtk, "the survey-in's start", |s| s.survey_in.is_some() && s.frames == 1);
    let sv = s.survey_in.as_ref().unwrap();
    assert!(sv.active && !sv.valid && sv.observations == 0);
    assert_eq!(sv.position, None, "no observations: no position yet");
    assert_eq!(s.base, None);
    positions_are_numbers(&s);

    next.send(()).unwrap();
    let s = wait(&rtk, "the survey-in's end", |s| s.frames == 2 && s.survey_in.as_ref().is_some_and(|v| v.valid));
    let p = s.survey_in.as_ref().unwrap().position.clone().expect("a finished survey-in has a position");
    assert!((p.lat - 41.8586).abs() < 1e-7 && (p.lon - -87.6081).abs() < 1e-7, "{p:?}");
    assert!((p.height_m - 150.25).abs() < 1e-3 && (p.accuracy_m - 1.8).abs() < 1e-9, "{p:?}");
    assert_eq!(s.base, Some(p));
    positions_are_numbers(&s);
    rtk.disconnect();
}

#[test]
fn refuses_what_cant_connect() {
    let (rtk, _) = rtk();
    let bad = |source| RtkConnect {
        source,
        ublox_setup: true,
        survey_in: SurveyInSettings::default(),
    };
    assert!(
        rtk.connect(bad(RtkSource::Serial {
            port: "".into(),
            baud: 115_200
        }))
        .is_err()
    );
    assert!(rtk.connect(bad(RtkSource::Tcp { host: "".into(), port: 1 })).is_err());
    assert!(rtk.connect(ntrip(2101, "", "", false)).is_err());
    assert_eq!(rtk.status().state, RtkState::Off);
}
