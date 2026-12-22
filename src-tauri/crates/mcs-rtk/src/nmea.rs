//! The NMEA GGA sentence an NTRIP client sends a caster that asks for its position (a virtual
//! reference station, or the nearest base). Fields as u-blox documents GGA (F9 HPG 1.32
//! Interface Description, UBX-22008968, section 2.7.5): time, lat ddmm.mmmmm, N/S, lon
//! dddmm.mmmmm, E/W, quality, satellites, HDOP, altitude, M, geoid separation, M, age, station.

/// A GGA sentence for a position (degrees, meters above mean sea level) at UTC `secs_of_day`.
/// The quality is 1 (a GPS fix), 10 satellites and HDOP 1.0: the caster only needs the position.
pub fn gga(lat: f64, lon: f64, alt_msl: f64, secs_of_day: f64) -> String {
    // Rounded once to what is written, so 59.999996' is 1° 00.00000', never 0° 60.00000'.
    let cs = (secs_of_day.rem_euclid(86_400.0) * 100.0).round() as u64 % 8_640_000;
    let (h, m, s) = (cs / 360_000, cs / 6000 % 60, (cs % 6000) as f64 / 100.0);
    let dm = |deg: f64| {
        let n = (deg.abs() * 60.0 * 100_000.0).round() as u64;
        (n / 6_000_000, (n % 6_000_000) as f64 / 100_000.0)
    };
    let ((lat_d, lat_m), (lon_d, lon_m)) = (dm(lat), dm(lon));
    let body = format!(
        "GPGGA,{h:02}{m:02}{s:05.2},{lat_d:02}{lat_m:08.5},{},{lon_d:03}{lon_m:08.5},{},1,10,1.0,{alt_msl:.1},M,0.0,M,,",
        if lat < 0.0 { 'S' } else { 'N' },
        if lon < 0.0 { 'W' } else { 'E' },
    );
    format!("${body}*{:02X}\r\n", checksum(&body))
}

/// XOR of the bytes between `$` and `*`.
pub fn checksum(body: &str) -> u8 {
    body.bytes().fold(0, |c, b| c ^ b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_of_u_bloxs_example() {
        // UBX-22008968, 2.7.5: $GPGGA,092725.00,4717.11399,N,00833.91590,E,1,08,1.01,499.6,M,48.0,M,,*5B
        assert_eq!(checksum("GPGGA,092725.00,4717.11399,N,00833.91590,E,1,08,1.01,499.6,M,48.0,M,,"), 0x5b);
    }

    #[test]
    fn writes_position_and_time() {
        // 47° 17.11399' N, 8° 33.91590' E at 09:27:25.
        let s = gga(47.0 + 17.11399 / 60.0, 8.0 + 33.91590 / 60.0, 499.6, 9.0 * 3600.0 + 27.0 * 60.0 + 25.0);
        assert!(s.starts_with("$GPGGA,092725.00,4717.11399,N,00833.91590,E,1,10,1.0,499.6,M,0.0,M,,*"), "{s}");
        assert!(s.ends_with("\r\n"));
        let s = gga(-35.5, -149.25, 10.0, 0.0);
        assert!(s.contains(",3530.00000,S,14915.00000,W,"), "{s}");
        assert!(gga(10.999_999_99, 20.0, 0.0, 86_399.999).starts_with("$GPGGA,000000.00,1100.00000,N,"));
        let body = &s[1..s.find('*').unwrap()];
        assert_eq!(&s[s.find('*').unwrap() + 1..s.len() - 2], format!("{:02X}", checksum(body)));
    }
}
