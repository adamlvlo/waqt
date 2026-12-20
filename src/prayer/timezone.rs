//! IANA time-zone handling for prayer dates and event instants.

use jiff::civil::Date as JiffDate;
use jiff::tz::TimeZone;
use jiff::Timestamp;

use super::calc::{calculate, Calculation, Date};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalNow {
    pub date: Date,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl LocalNow {
    pub fn day_key(self) -> String {
        format!("{:04}-{:02}-{:02}", self.date.year, self.date.month, self.date.day)
    }

    pub fn minutes(self) -> f64 {
        self.hour as f64 * 60.0 + self.minute as f64 + self.second as f64 / 60.0
    }
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && TimeZone::get(name).is_ok()
}

/// Resolve the operating system's current time zone to an IANA identifier.
pub fn system_name() -> Result<String, String> {
    let zone = TimeZone::try_system().map_err(|error| error.to_string())?;
    zone.iana_name()
        .map(str::to_owned)
        .ok_or_else(|| "the system time zone has no IANA identifier".to_owned())
}

/// Turn the settings value into the concrete zone used by a schedule.
pub fn effective_name(setting: &str) -> Result<String, String> {
    if setting == "system" {
        system_name()
    } else if valid_name(setting) {
        Ok(setting.to_owned())
    } else {
        Err(format!("unknown IANA time zone: {setting}"))
    }
}

pub fn local_at(unix_seconds: f64, name: &str) -> Result<LocalNow, String> {
    let timestamp = Timestamp::from_millisecond((unix_seconds * 1000.0).round() as i64).map_err(|error| error.to_string())?;
    let zoned = timestamp.in_tz(name).map_err(|error| error.to_string())?;
    Ok(LocalNow {
        date: Date {
            year: zoned.year() as i32,
            month: zoned.month() as i32,
            day: zoned.day() as i32,
        },
        hour: zoned.hour() as u32,
        minute: zoned.minute() as u32,
        second: zoned.second() as u32,
    })
}

fn utc_midnight(date: Date) -> Result<Timestamp, String> {
    let date = JiffDate::new(date.year as i16, date.month as i8, date.day as i8).map_err(|error| error.to_string())?;
    let zoned = date
        .at(0, 0, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .map_err(|error| error.to_string())?;
    Ok(zoned.timestamp())
}

/// Calculate each event as an absolute Unix timestamp. Minute adjustments are
/// applied to the instant, so DST conversion cannot make them ambiguous.
pub fn calculate_timestamps(mut input: Calculation, name: &str) -> Result<[Option<i64>; 6], String> {
    TimeZone::get(name).map_err(|error| error.to_string())?;
    let offsets = input.minute_offsets;
    input.utc_offset = 0.0;
    input.minute_offsets = [0; 6];
    let utc_hours = calculate(input);
    let midnight = utc_midnight(input.date)?;
    let mut timestamps = [None; 6];
    for i in 0..6 {
        if utc_hours[i].is_finite() {
            timestamps[i] = Some(midnight.as_second() + (utc_hours[i] * 3600.0).round() as i64 + i64::from(offsets[i]) * 60);
        }
    }
    Ok(timestamps)
}

/// Calculate each astronomical event as an unambiguous UTC instant, then
/// convert that instant through the selected IANA zone. This avoids silently
/// resolving a nonexistent or repeated local wall-clock time at DST changes.
pub fn calculate_in_zone(mut input: Calculation, name: &str) -> Result<[f64; 6], String> {
    let timezone = TimeZone::get(name).map_err(|error| error.to_string())?;
    let offsets = input.minute_offsets;
    input.minute_offsets = [0; 6];
    let timestamps = calculate_timestamps(input, name)?;
    let mut local_hours = [f64::NAN; 6];
    for i in 0..6 {
        if let Some(second) = timestamps[i] {
            let timestamp = Timestamp::from_second(second).map_err(|error| error.to_string())?;
            let zoned = timestamp.to_zoned_datetime(timezone.clone());
            local_hours[i] = zoned.hour() as f64 + zoned.minute() as f64 / 60.0 + zoned.second() as f64 / 3600.0 + offsets[i] as f64 / 60.0;
        }
    }
    Ok(local_hours)
}

#[cfg(test)]
fn timestamp(value: &str) -> Timestamp {
    value.parse().unwrap()
}

#[cfg(test)]
fn offset_at(value: &str, zone: &str) -> i32 {
    timestamp(value).in_tz(zone).unwrap().offset().seconds()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prayer::calc::{AsrRule, CalculationMethod, Coordinates};

    #[test]
    fn validates_iana_identifiers() {
        assert!(valid_name("Europe/London"));
        assert!(valid_name("America/Toronto"));
        assert!(!valid_name("Not/A_Timezone"));
        assert!(!valid_name(""));
    }

    #[test]
    fn london_winter_and_summer_offsets_are_correct() {
        assert_eq!(offset_at("2026-01-15T12:00:00Z", "Europe/London"), 0);
        assert_eq!(offset_at("2026-07-15T12:00:00Z", "Europe/London"), 3600);
    }

    #[test]
    fn uk_dst_transition_instants_use_both_sides_explicitly() {
        assert_eq!(offset_at("2026-03-29T00:30:00Z", "Europe/London"), 0);
        assert_eq!(offset_at("2026-03-29T01:30:00Z", "Europe/London"), 3600);
        assert_eq!(offset_at("2026-10-25T00:30:00Z", "Europe/London"), 3600);
        assert_eq!(offset_at("2026-10-25T01:30:00Z", "Europe/London"), 0);
    }

    #[test]
    fn selected_zone_can_have_a_different_calendar_date_from_the_pc() {
        let unix = timestamp("2026-01-01T00:30:00Z").as_second() as f64;
        let los_angeles = local_at(unix, "America/Los_Angeles").unwrap();
        assert_eq!(
            los_angeles.date,
            Date {
                year: 2025,
                month: 12,
                day: 31
            }
        );
    }

    #[test]
    fn prayer_events_use_the_offset_for_the_requested_date() {
        let base = Calculation {
            date: Date {
                year: 2026,
                month: 1,
                day: 15,
            },
            coordinates: Coordinates {
                latitude: 51.5074,
                longitude: -0.1278,
            },
            utc_offset: 0.0,
            method: CalculationMethod::MuslimWorldLeague,
            asr_rule: AsrRule::Standard,
            minute_offsets: [0; 6],
        };
        let winter_utc = calculate(base);
        let winter_local = calculate_in_zone(base, "Europe/London").unwrap();
        assert!((winter_local[2] - winter_utc[2]).abs() < 0.001);

        let summer = Calculation {
            date: Date {
                year: 2026,
                month: 7,
                day: 15,
            },
            ..base
        };
        let summer_utc = calculate(summer);
        let summer_local = calculate_in_zone(summer, "Europe/London").unwrap();
        assert!((summer_local[2] - summer_utc[2] - 1.0).abs() < 0.001);
    }

    #[test]
    fn zoned_calculation_preserves_fixed_offset_results() {
        let input = Calculation {
            date: Date {
                year: 2026,
                month: 10,
                day: 27,
            },
            coordinates: Coordinates {
                latitude: 23.8103,
                longitude: 90.4125,
            },
            utc_offset: 6.0,
            method: CalculationMethod::Karachi,
            asr_rule: AsrRule::Hanafi,
            minute_offsets: [0, 1, 0, -1, 0, 2],
        };
        let original = calculate(input);
        let zoned = calculate_in_zone(input, "Asia/Dhaka").unwrap();
        for index in 0..6 {
            assert!((original[index] - zoned[index]).abs() < 0.001);
        }
    }
}
