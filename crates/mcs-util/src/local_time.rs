//! The PC's local date and time, for names people read (a telemetry log's file name). Windows asks
//! the system (its time zone and daylight saving); elsewhere UTC, which is still a valid, sortable
//! name.

/// A calendar date and time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl LocalTime {
    /// `2026-12-08 14-03-22`: sorts by time, and has no character Windows refuses in a file name.
    pub fn file_stamp(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}-{:02}-{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// Now, in the PC's time zone (UTC off Windows).
pub fn now() -> LocalTime {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        // SAFETY: GetLocalTime only fills in the struct it is given.
        let t = unsafe {
            let mut t = std::mem::zeroed();
            GetLocalTime(&mut t);
            t
        };
        LocalTime {
            year: t.wYear,
            month: t.wMonth as u8,
            day: t.wDay as u8,
            hour: t.wHour as u8,
            minute: t.wMinute as u8,
            second: t.wSecond as u8,
        }
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        from_unix_utc(secs)
    }
}

/// A Unix time (seconds) in the PC's time zone, with the daylight saving of that date (UTC off
/// Windows).
pub fn from_unix_local(secs: u64) -> LocalTime {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
        let u = from_unix_utc(secs);
        let utc = SYSTEMTIME {
            wYear: u.year,
            wMonth: u.month.into(),
            wDayOfWeek: 0,
            wDay: u.day.into(),
            wHour: u.hour.into(),
            wMinute: u.minute.into(),
            wSecond: u.second.into(),
            wMilliseconds: 0,
        };
        // SAFETY: a null time zone is the PC's own; the call only fills in `t`.
        let (ok, t) = unsafe {
            let mut t: SYSTEMTIME = std::mem::zeroed();
            (SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut t), t)
        };
        if ok == 0 {
            return u;
        }
        LocalTime {
            year: t.wYear,
            month: t.wMonth as u8,
            day: t.wDay as u8,
            hour: t.wHour as u8,
            minute: t.wMinute as u8,
            second: t.wSecond as u8,
        }
    }
    #[cfg(not(windows))]
    {
        from_unix_utc(secs)
    }
}

/// A Unix time (seconds) as a UTC calendar date and time.
pub fn from_unix_utc(secs: u64) -> LocalTime {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's days_from_civil, inverted).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as u16;
    LocalTime {
        year,
        month,
        day,
        hour: (rem / 3600) as u8,
        minute: (rem / 60 % 60) as u8,
        second: (rem % 60) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_times_become_calendar_dates() {
        assert_eq!(from_unix_utc(0).file_stamp(), "1970-01-01 00-00-00");
        // 2000-02-29 (leap day) 12:34:56 UTC
        assert_eq!(from_unix_utc(951_827_696).file_stamp(), "2000-02-29 12-34-56");
        // 2026-12-08 14:03:22 UTC
        assert_eq!(from_unix_utc(1_796_738_602).file_stamp(), "2026-12-08 14-03-22");
    }

    #[test]
    fn now_is_a_plausible_date() {
        let t = now();
        assert!(t.year >= 2024 && (1..=12).contains(&t.month) && (1..=31).contains(&t.day), "{t:?}");
    }
}
