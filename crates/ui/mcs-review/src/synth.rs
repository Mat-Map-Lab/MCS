//! A made-up DataFlash log, for tests, pictures and measuring (`--fake-log minutes,hz`).

use mcs_dataflash::synth::{Value as V, Writer};
use mcs_ui::tr;

/// `hz`: the attitude's rate (a real log's IMU has up to thousands).
pub fn log(seconds: f64, hz: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.units();
    let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
    let mode = w.format("MODE", "QMBB", "TimeUS,Mode,ModeNum,Rsn", None);
    let param = w.format("PARM", "QNff", "TimeUS,Name,Value,Default", None);
    let err = w.format("ERR", "QBB", "TimeUS,Subsys,ECode", None);
    let cmd = w.format("CMD", "QHHHffffLLfB", "TimeUS,CTot,CNum,CId,Prm1,Prm2,Prm3,Prm4,Lat,Lng,Alt,Frame", None);
    let mise = w.format("MISE", "QHHHffffLLfB", "TimeUS,CTot,CNum,CId,Prm1,Prm2,Prm3,Prm4,Lat,Lng,Alt,Frame", None);
    let att = w.format("ATT", "Qffff", "TimeUS,DesRoll,Roll,Pitch,Yaw", Some(("sdddd", "F0000")));
    let gps = w.format(
        "GPS",
        "QBBIHBfLLffff",
        "TimeUS,I,Status,GMS,GWk,NSats,HDop,Lat,Lng,Alt,Spd,GCrs,VZ",
        Some(("s#---S-DUmndn", "F------GG0000")),
    );
    let pos = w.format("POS", "QLLff", "TimeUS,Lat,Lng,Alt,RelHomeAlt", Some(("sDUmm", "FGG00")));
    let bat = w.format("BAT", "QBff", "TimeUS,Inst,Volt,Curr", Some(("s#vA", "F-00")));
    w.msg(msg, &[V::Q(1000), V::Z("ArduPlane V4.6.0 (c1a2b3d4)")]);
    for (name, value, default) in [
        ("AIRSPEED_CRUISE", 22.0, 12.0),
        ("AIRSPEED_MAX", 30.0, 22.0),
        ("AIRSPEED_MIN", 12.0, 9.0),
        ("ARMING_REQUIRE", 1.0, 1.0),
        ("SERVO1_FUNCTION", 4.0, 4.0),
        ("SERVO1_MAX", 1900.0, 1900.0),
        ("SERVO1_MIN", 1100.0, 1100.0),
        ("SERVO2_FUNCTION", 19.0, 19.0),
        ("SERVO2_MAX", 1950.0, 1900.0),
        ("WP_RADIUS", 60.0, 90.0),
    ] {
        w.msg(param, &[V::Q(2000), V::N(name), V::F(value), V::F(default)]);
    }
    // A square round Meigs Field, a corner every quarter of the log.
    let corner = |i: usize| match i % 4 {
        0 => (41.859, -87.609),
        1 => (41.867, -87.609),
        2 => (41.867, -87.598),
        _ => (41.859, -87.598),
    };
    let e7 = |d: f64| V::L((d * 1e7) as i32);
    for n in 0..5usize {
        let (lat, lon) = corner(n);
        let zero = [V::F(0.0); 4];
        let mut item = vec![V::Q(3000 + n as u64), V::H(5), V::H(n as u16), V::H(16)];
        item.extend(zero);
        item.extend([e7(lat), e7(lon), V::F(if n == 0 { 181.0 } else { 100.0 }), V::B(if n == 0 { 0 } else { 3 })]);
        w.msg(cmd, &item);
    }
    let steps = (seconds * f64::from(hz)) as u64;
    let every = |i: u64, rate: u32| i.is_multiple_of(u64::from((hz / rate).max(1)));
    let texts = [
        "Throttle armed",
        "Mission: 1 WP",
        "EKF3 IMU0 is using GPS",
        "Airspeed sensor calibrated",
        tr!("Battery low"),
    ];
    let when = |i: usize| seconds * (0.02 + 0.2 * i as f64);
    let mut events: Vec<(f64, usize, &str)> = texts.into_iter().enumerate().map(|(i, text)| (when(i), i, text)).collect();
    let mut modes = vec![(0.0, 0u8), (0.1, 10), (0.9, 11)];
    let mut legs: Vec<usize> = (1..5).collect();
    for i in 0..steps {
        let t = i as f64 / f64::from(hz);
        let us = 10_000 + (t * 1e6) as u64;
        let part = t / seconds;
        let noise = f64::from(((i.wrapping_mul(2_654_435_761)) >> 7) as u16) / 65_536.0 - 0.5;
        if modes.first().is_some_and(|m| part >= m.0) {
            let m = modes.remove(0).1;
            w.msg(mode, &[V::Q(us), V::B(m), V::B(m), V::B(1)]);
        }
        if events.first().is_some_and(|e| t >= e.0) {
            let (_, n, text) = events.remove(0);
            w.msg(msg, &[V::Q(us), V::Z(text)]);
            if n == 4 {
                w.msg(err, &[V::Q(us), V::B(6), V::B(1)]);
            }
        }
        let along = part * 4.0;
        if legs.first().is_some_and(|n| along >= (*n - 1) as f64) {
            let n = legs.remove(0);
            let (lat, lon) = corner(n);
            let mut item = vec![V::Q(us), V::H(5), V::H(n as u16), V::H(16)];
            item.extend([V::F(0.0); 4]);
            item.extend([e7(lat), e7(lon), V::F(100.0), V::B(3)]);
            w.msg(mise, &item);
        }
        let want = 25.0 * (t * 0.35).sin();
        let roll = want + 3.0 * noise + if i % 60_013 == 40_000 { 60.0 } else { 0.0 };
        let yaw = (90.0 * along.floor() + 5.0 * (t * 0.2).sin()).rem_euclid(360.0);
        w.msg(
            att,
            &[
                V::Q(us),
                V::F(want as f32),
                V::F(roll as f32),
                V::F((4.0 * (t * 0.11).sin() + noise) as f32),
                V::F(yaw as f32),
            ],
        );
        let (a, b, f) = (corner(along as usize), corner(along as usize + 1), along.fract());
        let (lat, lon) = (
            a.0 + (b.0 - a.0) * f + 0.0002 * (t * 0.3).sin(),
            a.1 + (b.1 - a.1) * f + 0.0002 * (t * 0.3).cos(),
        );
        let alt = 181.0 + 100.0 * (part * 10.0).min(1.0) + 4.0 * (t * 0.05).sin();
        if every(i, 25) {
            w.msg(pos, &[V::Q(us), e7(lat), e7(lon), V::F(alt as f32), V::F((alt - 181.0) as f32)]);
        }
        if every(i, 5) {
            let near = 0.00002 * noise;
            let mut g = vec![
                V::Q(us),
                V::B(0),
                V::B(4),
                V::I(300_000_000 + (t * 1000.0) as u32),
                V::H(2380),
                V::B(17),
                V::F(0.7),
            ];
            g.extend([
                e7(lat + near),
                e7(lon - near),
                V::F((alt + noise) as f32),
                V::F((22.0 + noise) as f32),
                V::F(yaw as f32),
                V::F(0.1),
            ]);
            w.msg(gps, &g);
        }
        if every(i, 10) {
            w.msg(
                bat,
                &[
                    V::Q(us),
                    V::B(0),
                    V::F((25.2 - 4.0 * part + 0.1 * noise) as f32),
                    V::F((18.0 + 6.0 * noise) as f32),
                ],
            );
        }
    }
    w.finish()
}
