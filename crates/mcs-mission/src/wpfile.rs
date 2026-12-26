//! Mission Planner / QGroundControl `.waypoints` files ("QGC WPL 110").
//!
//! ```text
//! QGC WPL 110
//! seq  current  frame  command  p1  p2  p3  p4  lat  lon  alt  autocontinue     (tab separated)
//! ```
//! Row 0 is home (absolute altitude). Output matches what Mission Planner writes
//! (`GCSViews/FlightPlanner.cs`): same column order, decimal places and CRLF line endings, so
//! files move freely between MCS, Mission Planner and the user's other tools.

use crate::{Mission, MissionItem};

const HEADER: &str = "QGC WPL 110";

pub fn parse(text: &str) -> Result<Mission, String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    match lines.next() {
        Some(h) if h.to_ascii_uppercase().starts_with("QGC WPL") => {}
        _ => return Err("not a .waypoints file (missing 'QGC WPL 110' header)".into()),
    }

    let mut mission = Mission::default();
    for (i, line) in lines.enumerate() {
        let n = i + 2; // human line number
        let cols: Vec<&str> = line.split_whitespace().collect();
        let col = |c: usize| cols.get(c).copied().unwrap_or_default();
        if cols.len() < 12 {
            return Err(format!("line {n}: expected 12 columns, found {}", cols.len()));
        }
        let int = |c: usize| col(c).parse::<i64>().map_err(|_| format!("line {n}: bad number '{}'", col(c)));
        let num = |c: usize| col(c).parse::<f64>().map_err(|_| format!("line {n}: bad number '{}'", col(c)));
        let seq = int(0)?;
        let item = MissionItem {
            command: u16::try_from(int(3)?).map_err(|_| format!("line {n}: bad command"))?,
            frame: u8::try_from(int(2)?).map_err(|_| format!("line {n}: bad frame"))?,
            param1: num(4)?,
            param2: num(5)?,
            param3: num(6)?,
            param4: num(7)?,
            x: num(8)?,
            y: num(9)?,
            z: num(10)?,
            autocontinue: int(11)? != 0,
        };
        if seq == 0 && mission.home.is_none() && mission.items.is_empty() {
            mission.home = Some(item);
        } else {
            mission.items.push(item);
        }
    }
    Ok(mission)
}

pub fn write(mission: &Mission) -> String {
    let mut out = String::from(HEADER);
    out.push_str("\r\n");
    match &mission.home {
        Some(h) => out.push_str(&format!("0\t1\t0\t16\t0\t0\t0\t0\t{:.7}\t{:.7}\t{:.6}\t1\r\n", h.x, h.y, h.z)),
        None => out.push_str("0\t1\t0\t16\t0\t0\t0\t0\t0\t0\t0\t1\r\n"),
    }
    for (i, it) in mission.items.iter().enumerate() {
        out.push_str(&format!(
            "{}\t0\t{}\t{}\t{:.8}\t{:.8}\t{:.8}\t{:.8}\t{:.8}\t{:.8}\t{:.6}\t{}\r\n",
            i + 1,
            it.frame,
            it.command,
            it.param1,
            it.param2,
            it.param3,
            it.param4,
            it.x,
            it.y,
            it.z,
            it.autocontinue as u8
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Written by Mission Planner (ArduPlane mission with a takeoff, waypoints, DO_JUMP and RTL).
    const SAMPLE: &str = "QGC WPL 110\r\n\
0\t1\t0\t16\t0\t0\t0\t0\t-35.3632621\t149.1652374\t584.090000\t1\r\n\
1\t0\t3\t22\t15.00000000\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t60.000000\t1\r\n\
2\t0\t3\t16\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.35900000\t149.16400000\t100.000000\t1\r\n\
3\t0\t3\t16\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.36100000\t149.17000000\t100.000000\t1\r\n\
4\t0\t0\t177\t2.00000000\t3.00000000\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t0.000000\t1\r\n\
5\t0\t0\t20\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t0.000000\t1\r\n";

    #[test]
    fn parses_mission_planner_file() {
        let m = parse(SAMPLE).unwrap();
        let home = m.home.as_ref().unwrap();
        assert!((home.x + 35.3632621).abs() < 1e-9);
        assert_eq!(m.items.len(), 5);
        assert_eq!(m.items[0].command, 22);
        assert_eq!(m.items[0].param1, 15.0);
        assert_eq!(m.items[3].command, 177);
        assert_eq!(m.items[3].param2, 3.0);
    }

    #[test]
    fn writes_byte_identical_to_mission_planner() {
        assert_eq!(write(&parse(SAMPLE).unwrap()), SAMPLE);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse("hello").is_err());
        assert!(parse("QGC WPL 110\n1 2 3").is_err());
    }
}
