//! Wall-clock reading and the clock format the user picked.
//!
//! Waqt reads the local calendar time from Windows once per call and keeps
//! no clock state of its own, so a time-zone change or a resume from sleep
//! is picked up on the next read.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime};
use windows::Win32::Foundation::SYSTEMTIME;

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTH_NAMES: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Seconds between 1601-01-01 (the Windows epoch) and 1970-01-01.
const EPOCH_GAP_SECS: f64 = 11_644_473_600.0;

/// Whether times are written on a 12-hour face. Mirrors the setting so
/// formatting helpers need no access to it.
static TWELVE_HOUR: AtomicBool = AtomicBool::new(true);

pub fn set_twelve_hour(on: bool) {
    TWELVE_HOUR.store(on, Ordering::Relaxed);
}

pub fn twelve_hour() -> bool {
    TWELVE_HOUR.load(Ordering::Relaxed)
}

/// A compact clock face: "4:05" on a 12-hour face, "16:05" otherwise.
pub fn clock(hour: u32, minute: u32) -> String {
    let hour = hour % 24;
    if twelve_hour() {
        let shown = if hour % 12 == 0 { 12 } else { hour % 12 };
        format!("{shown}:{minute:02}")
    } else {
        format!("{hour:02}:{minute:02}")
    }
}

/// A clock face with its half of the day: "4:05 PM", or "16:05".
pub fn clock_full(hour: u32, minute: u32) -> String {
    let face = clock(hour, minute);
    if twelve_hour() {
        let half = if hour % 24 >= 12 { "PM" } else { "AM" };
        format!("{face} {half}")
    } else {
        face
    }
}

/// "4:07" for a short span, "1:04:07" once it passes an hour.
pub fn duration(secs: f64) -> String {
    let total = if secs.is_finite() { secs.max(0.0) as u64 } else { 0 };
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// One instant: as Unix seconds, and as the wall clock and calendar
/// show it here.
#[derive(Clone, Copy, Debug, Default)]
pub struct Now {
    /// Seconds since 1970-01-01 UTC, with the fraction kept.
    pub unix: f64,
    pub hour: u16,
    pub min: u16,
    pub sec: u16,
    pub day: u16,
    pub month: u16,
    pub year: u16,
    /// Sunday is 0, Saturday 6.
    pub weekday: u16,
}

impl Now {
    /// Reads the clock once, so every field describes the same moment.
    pub fn get() -> Now {
        let unix = unix_now();
        let SYSTEMTIME { wYear, wMonth, wDay, wDayOfWeek, wHour, wMinute, wSecond, .. } = unsafe { GetLocalTime() };
        Now { unix, hour: wHour, min: wMinute, sec: wSecond, day: wDay, month: wMonth, year: wYear, weekday: wDayOfWeek }
    }

    /// "2026-12-15": names one calendar day in stored logs.
    pub fn day_key(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn minutes_into_day(&self) -> u32 {
        u32::from(self.hour) * 60 + u32::from(self.min)
    }

    pub fn hhmm(&self) -> String {
        clock(self.hour.into(), self.min.into())
    }

    /// "Tue 15 Dec".
    pub fn short_date(&self) -> String {
        let weekday = WEEKDAYS[usize::from(self.weekday) % 7];
        let month = MONTH_NAMES[usize::from(self.month.clamp(1, 12)) - 1];
        format!("{weekday} {} {month}", self.day)
    }
}

/// Seconds since the Unix epoch, from the system clock.
pub fn unix_now() -> f64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    windows_ticks_to_unix(ticks as i64)
}

/// 100-nanosecond ticks since 1601 (FILETIME, WinRT DateTime) to Unix seconds.
pub fn windows_ticks_to_unix(ticks: i64) -> f64 {
    ticks as f64 / 1e7 - EPOCH_GAP_SECS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_faces_follow_the_setting() {
        set_twelve_hour(true);
        assert_eq!(clock(0, 5), "12:05");
        assert_eq!(clock_full(13, 7), "1:07 PM");
        assert_eq!(clock_full(11, 59), "11:59 AM");
        set_twelve_hour(false);
        assert_eq!(clock(7, 3), "07:03");
        assert_eq!(clock_full(23, 0), "23:00");
        set_twelve_hour(true);
    }

    #[test]
    fn durations_grow_an_hour_field_only_when_needed() {
        assert_eq!(duration(65.4), "1:05");
        assert_eq!(duration(3725.0), "1:02:05");
        assert_eq!(duration(-3.0), "0:00");
    }

    #[test]
    fn windows_ticks_convert_to_unix_seconds() {
        assert_eq!(windows_ticks_to_unix(116_444_736_000_000_000), 0.0);
        assert_eq!(windows_ticks_to_unix(116_444_736_010_000_000), 1.0);
    }
}
