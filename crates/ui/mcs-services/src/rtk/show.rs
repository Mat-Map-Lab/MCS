//! Values as the page shows them: each quantity in one place.

use mcs_rtk::BasePosition;
use mcs_ui::tr;

use mcs_ui::units::{self, Quantity};

/// Radii and other short lengths.
pub fn short(m: f64, decimals: usize) -> String {
    units::saved().format(Quantity::Short, m, decimals)
}

pub fn short_unit() -> &'static str {
    units::saved().label(Quantity::Short)
}

/// Along the ground.
pub fn dist(m: f64) -> String {
    units::saved().format(Quantity::Dist, m, 0)
}

fn altitude(m: f64) -> String {
    units::saved().format(Quantity::Alt, m, 3)
}

pub fn position(p: &BasePosition) -> String {
    let (height, accuracy) = (altitude(p.height_m), short(p.accuracy_m, 2));
    let at = units::saved().position(p.lat, p.lon, 7);
    tr!("{position} · {height} (ellipsoid) · ±{accuracy}", position = at, height, accuracy)
}

/// How long ago, short: "now" within a second and a half.
pub fn ms_ago(ms: u64) -> String {
    if ms < 1500 {
        tr!("how long ago: just now" => "now").into()
    } else {
        tr!("{secs} s ago", secs = (ms + 500) / 1000)
    }
}

/// How long ago on the plots.
pub fn ago(seconds: f64) -> String {
    match seconds.max(0.0).round() as u64 {
        0 | 1 => tr!("how long ago: just now" => "now").into(),
        s @ ..60 => tr!("{secs} s ago", secs = s),
        s => tr!("{min} min {sec} s ago", min = s / 60, sec = s % 60),
    }
}

/// 12,345
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A text with the count `n` in it, as "12,345 messages".
pub fn count(n: u64, text: &str) -> String {
    text.replacen(&n.to_string(), &grouped(n), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_words() {
        assert_eq!([1, 999, 1000, 1_234_567].map(grouped), ["1", "999", "1,000", "1,234,567"]);
        assert_eq!([1499, 1500, 2499].map(ms_ago), ["now", "2 s ago", "2 s ago"]);
        assert_eq!([1.4, 59.0, 61.0].map(ago), ["now", "59 s ago", "1 min 1 s ago"]);
        assert_eq!(
            [(1, "1 message"), (1234, "1234 messages")].map(|(n, text)| count(n, text)),
            ["1 message", "1,234 messages"]
        );
    }
}
