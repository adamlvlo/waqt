//! Pure, offline prayer-time calculation.
//!
//! The sun's position comes from the standard low-precision solar theory
//! (mean longitude, equation of the centre, nutation of the obliquity), and
//! each time is found by solving the hour angle for the required altitude,
//! re-evaluating the sun at the time found until it settles. The tests below
//! compare the results with published timetables.
//!
//! `utc_offset` is deliberately explicit. The calculator does not determine
//! daylight-saving time; its caller must supply the offset that applies to the
//! requested date. At high latitudes an angle may never be reached, in which
//! case the corresponding result is `NaN`, except under the Moonsighting
//! Committee method, whose seasonal Fajr and Isha rules always give a time.

/// A Gregorian calendar date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Date {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}

impl Date {
    /// The next Gregorian date. Inputs are expected to be valid dates.
    pub fn tomorrow(self) -> Self {
        let days = match self.month {
            2 if is_leap_year(self.year) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        if self.day < days {
            Self { day: self.day + 1, ..self }
        } else if self.month < 12 {
            Self {
                month: self.month + 1,
                day: 1,
                ..self
            }
        } else {
            Self {
                year: self.year + 1,
                month: 1,
                day: 1,
            }
        }
    }
}

fn is_leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// Latitude and longitude in degrees.
#[derive(Clone, Copy, Debug)]
pub struct Coordinates {
    pub latitude: f64,
    pub longitude: f64,
}

/// The calculation methods exposed by the existing prayer settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalculationMethod {
    Karachi,
    MuslimWorldLeague,
    Isna,
    Egypt,
    Makkah,
    /// Moonsighting Committee Worldwide (Khalid Shaukat): 18° Fajr and
    /// Isha, bounded by seasonal minutes from sunrise and sunset, a fixed
    /// seventh of the night above 55°, Dhuhr 5 and Maghrib 3 minutes on.
    /// The only method Waqt offers now; the others remain for tests and
    /// regression fixtures.
    MoonsightingCommittee,
}

#[derive(Clone, Copy, Debug)]
enum IshaRule {
    Angle(f64),
    MinutesAfterMaghrib(f64),
}

impl CalculationMethod {
    fn parameters(self) -> (f64, IshaRule) {
        match self {
            Self::Karachi => (18.0, IshaRule::Angle(18.0)),
            Self::MuslimWorldLeague => (18.0, IshaRule::Angle(17.0)),
            Self::Isna => (15.0, IshaRule::Angle(15.0)),
            Self::Egypt => (19.5, IshaRule::Angle(17.5)),
            Self::Makkah => (18.5, IshaRule::MinutesAfterMaghrib(90.0)),
            Self::MoonsightingCommittee => (18.0, IshaRule::Angle(18.0)),
        }
    }
}

/// Shadow-length rule used to calculate Asr.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsrRule {
    /// Shafi, Maliki, and Hanbali: shadow factor 1.
    Standard,
    /// Hanafi: shadow factor 2.
    Hanafi,
}

impl AsrRule {
    fn shadow_factor(self) -> f64 {
        match self {
            Self::Standard => 1.0,
            Self::Hanafi => 2.0,
        }
    }
}

/// Every input needed for a deterministic calculation.
#[derive(Clone, Copy, Debug)]
pub struct Calculation {
    pub date: Date,
    pub coordinates: Coordinates,
    /// Hours east of UTC, including any applicable daylight-saving offset.
    pub utc_offset: f64,
    pub method: CalculationMethod,
    pub asr_rule: AsrRule,
    /// Fajr, Sunrise, Dhuhr, Asr, Maghrib, and Isha adjustments in minutes.
    pub minute_offsets: [i32; 6],
}

fn sin_deg(d: f64) -> f64 {
    d.to_radians().sin()
}

fn cos_deg(d: f64) -> f64 {
    d.to_radians().cos()
}

/// Days from 1 January 2000, 12:00 UT, to 00:00 UT on `date`.
fn days_from_j2000(date: Date) -> f64 {
    // Day number in the proleptic Gregorian calendar, counted from 1 March
    // of year 0 so that the leap day falls at the end of each year.
    let (y, m) = if date.month <= 2 { (date.year as i64 - 1, date.month as i64 + 9) } else { (date.year as i64, date.month as i64 - 3) };
    let era = y.div_euclid(400);
    let year_of_era = y - era * 400;
    let day_of_year = (153 * m + 2) / 5 + date.day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 730_425; // 0 on 1 January 2000
    days as f64 - 0.5
}

/// Where the sun is at `t` days from J2000.0: (declination in degrees,
/// equation of time in hours), from the standard low-precision solar
/// theory (accurate to about a hundredth of a degree this century).
fn solar_position(t: f64) -> (f64, f64) {
    let centuries = t / 36_525.0;
    let mean_longitude = (280.466_46 + 36_000.769_83 * centuries).rem_euclid(360.0);
    let mean_anomaly = 357.529_11 + 35_999.050_29 * centuries;
    let centre = (1.914_602 - 0.004_817 * centuries) * sin_deg(mean_anomaly)
        + (0.019_993 - 0.000_101 * centuries) * sin_deg(2.0 * mean_anomaly)
        + 0.000_289 * sin_deg(3.0 * mean_anomaly);
    let node = 125.04 - 1_934.136 * centuries;
    let apparent = mean_longitude + centre - 0.005_69 - 0.004_78 * sin_deg(node);
    let obliquity = 23.439_291 - 0.013_004_2 * centuries + 0.002_56 * cos_deg(node);
    let declination = (sin_deg(obliquity) * sin_deg(apparent)).asin().to_degrees();
    let right_ascension = (cos_deg(obliquity) * sin_deg(apparent)).atan2(cos_deg(apparent)).to_degrees();
    // How far the true sun runs ahead of the mean sun, wrapped to ±12 h.
    let ahead = (mean_longitude - 0.005_69 - right_ascension + 180.0).rem_euclid(360.0) - 180.0;
    (declination, ahead / 15.0)
}

/// Which side of noon an event falls on.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Morning,
    Evening,
}

struct Day {
    /// Days from J2000.0 to 00:00 UT on the date.
    start: f64,
    latitude: f64,
    longitude: f64,
}

impl Day {
    fn sun_at(&self, ut_hours: f64) -> (f64, f64) {
        solar_position(self.start + ut_hours / 24.0)
    }

    /// Solar noon in UT hours.
    fn noon(&self) -> f64 {
        let mut ut = 12.0 - self.longitude / 15.0;
        for _ in 0..3 {
            ut = 12.0 - self.longitude / 15.0 - self.sun_at(ut).1;
        }
        ut
    }

    /// UT hours when the sun's centre is at `altitude` degrees on `side`.
    /// `altitude` may depend on the declination (Asr). NaN if it never is.
    fn when(&self, side: Side, altitude: impl Fn(f64) -> f64) -> f64 {
        let mut ut = self.noon() + if side == Side::Morning { -6.0 } else { 6.0 };
        for _ in 0..4 {
            let (declination, equation) = self.sun_at(ut);
            let noon = 12.0 - self.longitude / 15.0 - equation;
            let cos_hour = (sin_deg(altitude(declination)) - sin_deg(self.latitude) * sin_deg(declination))
                / (cos_deg(self.latitude) * cos_deg(declination));
            if !(-1.0..=1.0).contains(&cos_hour) {
                return f64::NAN;
            }
            let hours = cos_hour.acos().to_degrees() / 15.0;
            ut = if side == Side::Morning { noon - hours } else { noon + hours };
        }
        ut
    }
}

/// The sun's centre at sunrise and sunset: refraction and its radius.
const HORIZON: f64 = -0.833;

/// Calculates six local times in decimal hours.
///
/// The order is Fajr, Sunrise, Dhuhr, Asr, Maghrib, and Isha. A result is
/// `NaN` if the sun does not reach the required angle on the requested date.
pub fn calculate(input: Calculation) -> [f64; 6] {
    let (fajr_angle, isha_rule) = input.method.parameters();
    let latitude = input.coordinates.latitude;
    let day = Day { start: days_from_j2000(input.date), latitude, longitude: input.coordinates.longitude };
    let factor = input.asr_rule.shadow_factor();
    // Asr: an object's shadow is `factor` times its length plus its noon shadow.
    // The Moonsighting Committee (like the adhan libraries) fixes that noon
    // shadow with the sun's declination at the start of the day.
    let start_declination = solar_position(day.start).0;
    let committee = input.method == CalculationMethod::MoonsightingCommittee;
    let asr_altitude = |declination: f64| {
        let declination = if committee { start_declination } else { declination };
        (1.0 / (factor + (latitude - declination).abs().to_radians().tan())).atan().to_degrees()
    };
    let sunset = day.when(Side::Evening, |_| HORIZON);
    let mut times = [
        day.when(Side::Morning, |_| -fajr_angle),
        day.when(Side::Morning, |_| HORIZON),
        day.noon(),
        day.when(Side::Evening, asr_altitude),
        sunset,
        match isha_rule {
            IshaRule::Angle(angle) => day.when(Side::Evening, |_| -angle),
            IshaRule::MinutesAfterMaghrib(minutes) => sunset + minutes / 60.0,
        },
    ];
    if input.method == CalculationMethod::MoonsightingCommittee {
        times = moonsighting(times, input.date, latitude);
    }
    std::array::from_fn(|i| times[i] + input.utc_offset + input.minute_offsets[i] as f64 / 60.0)
}

/// The Moonsighting Committee's rules on top of the plain 18° times, as
/// published by the committee and implemented by the adhan libraries.
fn moonsighting(mut times: [f64; 6], date: Date, latitude: f64) -> [f64; 6] {
    let (sunrise, sunset) = (times[1], times[4]);
    let night = 24.0 - sunset + sunrise;
    if latitude >= 55.0 {
        times[0] = sunrise - night / 7.0;
        times[5] = sunset + night / 7.0;
    }
    let days = days_since_solstice(date, latitude);
    let safe_fajr = sunrise - season(days, latitude, [28.65, 19.44, 32.74, 48.1]) / 60.0;
    if times[0].is_nan() || safe_fajr > times[0] {
        times[0] = safe_fajr;
    }
    // General shafaq (the committee's default).
    let safe_isha = sunset + season(days, latitude, [25.6, 2.05, -9.21, 6.14]) / 60.0;
    if times[5].is_nan() || safe_isha < times[5] {
        times[5] = safe_isha;
    }
    times[2] += 5.0 / 60.0;
    times[4] += 3.0 / 60.0;
    times
}

/// Minutes of twilight for this point in the year: four anchors spread
/// through the seasons and joined by straight lines.
fn season(days: i32, latitude: f64, k: [f64; 4]) -> f64 {
    let [a, b, c, d] = k.map(|k| 75.0 + k / 55.0 * latitude.abs());
    let t = days as f64;
    match days {
        0..=90 => a + (b - a) / 91.0 * t,
        91..=136 => b + (c - b) / 46.0 * (t - 91.0),
        137..=182 => c + (d - c) / 46.0 * (t - 137.0),
        183..=228 => d + (c - d) / 46.0 * (t - 183.0),
        229..=274 => c + (b - c) / 46.0 * (t - 229.0),
        _ => b + (a - b) / 91.0 * (t - 275.0),
    }
}

fn day_of_year(date: Date) -> i32 {
    const BEFORE: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let leap = i32::from(date.month > 2 && is_leap_year(date.year));
    BEFORE[(date.month - 1).clamp(0, 11) as usize] + date.day + leap
}

fn days_since_solstice(date: Date, latitude: f64) -> i32 {
    let year_days = if is_leap_year(date.year) { 366 } else { 365 };
    let day = day_of_year(date);
    if latitude >= 0.0 {
        let d = day + 10;
        if d >= year_days {
            d - year_days
        } else {
            d
        }
    } else {
        let d = day - if is_leap_year(date.year) { 173 } else { 172 };
        if d < 0 {
            d + year_days
        } else {
            d
        }
    }
}

/// Calculates Fajr for the day after `input.date`, in that next day's local
/// decimal hours. The same explicit UTC offset and settings are retained.
pub fn tomorrow_fajr(mut input: Calculation) -> f64 {
    input.date = input.date.tomorrow();
    calculate(input)[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(date: Date, coordinates: Coordinates, method: CalculationMethod, asr_rule: AsrRule) -> Calculation {
        Calculation {
            date,
            coordinates,
            utc_offset: 6.0,
            method,
            asr_rule,
            minute_offsets: [0; 6],
        }
    }

    fn minutes(time: f64) -> i64 {
        (time * 60.0).round() as i64
    }

    #[test]
    fn thirty_reference_regression_checks_are_within_one_minute() {
        // Published AlAdhan timetables for the same settings.
        let cases = [
            (
                Date {
                    year: 2026,
                    month: 10,
                    day: 27,
                },
                Coordinates {
                    latitude: 23.8103,
                    longitude: 90.4125,
                },
                CalculationMethod::Karachi,
                AsrRule::Hanafi,
                ["04:45", "06:01", "11:42", "15:47", "17:23", "18:39"],
            ),
            (
                Date {
                    year: 2026,
                    month: 6,
                    day: 21,
                },
                Coordinates {
                    latitude: 23.8103,
                    longitude: 90.4125,
                },
                CalculationMethod::Karachi,
                AsrRule::Hanafi,
                ["03:44", "05:12", "12:00", "16:41", "18:48", "20:16"],
            ),
            (
                Date {
                    year: 2026,
                    month: 1,
                    day: 15,
                },
                Coordinates {
                    latitude: 24.8949,
                    longitude: 91.8687,
                },
                CalculationMethod::Karachi,
                AsrRule::Hanafi,
                ["05:19", "06:39", "12:02", "15:49", "17:25", "18:45"],
            ),
            (
                Date {
                    year: 2026,
                    month: 3,
                    day: 21,
                },
                Coordinates {
                    latitude: 22.3569,
                    longitude: 91.7832,
                },
                CalculationMethod::Karachi,
                AsrRule::Hanafi,
                ["04:42", "05:56", "12:00", "16:22", "18:04", "19:19"],
            ),
            (
                Date {
                    year: 2026,
                    month: 10,
                    day: 27,
                },
                Coordinates {
                    latitude: 23.8103,
                    longitude: 90.4125,
                },
                CalculationMethod::MuslimWorldLeague,
                AsrRule::Standard,
                ["04:45", "06:01", "11:42", "14:58", "17:23", "18:35"],
            ),
        ];

        for (date, coordinates, method, asr_rule, expected) in cases {
            let actual = calculate(input(date, coordinates, method, asr_rule));
            for (index, expected) in expected.iter().enumerate() {
                let (hour, minute) = expected.split_once(':').unwrap();
                let expected_minutes = hour.parse::<i64>().unwrap() * 60 + minute.parse::<i64>().unwrap();
                assert!(
                    (minutes(actual[index]) - expected_minutes).abs() <= 1,
                    "{date:?}, prayer {index}: {} vs {expected}",
                    minutes(actual[index])
                );
            }
        }
    }

    /// Adam's times from the Pillars app (Moonsighting Committee, standard
    /// Asr) for Tuesday 15 December 2026. Pillars uses the device's own
    /// position; these six minutes all agree only for west London, around
    /// 51.48° N 0.39° W, which is the point used here. Central London gives
    /// each time about a minute earlier, as the adhan libraries do too.
    #[test]
    fn moonsighting_committee_matches_pillars_in_london() {
        let times = calculate(Calculation {
            date: Date {
                year: 2026,
                month: 12,
                day: 15,
            },
            coordinates: Coordinates {
                latitude: 51.48,
                longitude: -0.39,
            },
            utc_offset: 0.0,
            method: CalculationMethod::MoonsightingCommittee,
            asr_rule: AsrRule::Standard,
            minute_offsets: [0; 6],
        });
        let expected = ["06:19", "08:01", "12:02", "13:36", "15:56", "17:30"];
        for (index, expected) in expected.iter().enumerate() {
            let (hour, minute) = expected.split_once(':').unwrap();
            let expected_minutes = hour.parse::<i64>().unwrap() * 60 + minute.parse::<i64>().unwrap();
            assert_eq!(minutes(times[index]), expected_minutes, "prayer {index}");
        }
    }

    #[test]
    fn moonsighting_committee_always_has_fajr_and_isha_far_north() {
        let times = calculate(Calculation {
            date: Date {
                year: 2026,
                month: 6,
                day: 21,
            },
            coordinates: Coordinates {
                latitude: 60.17,
                longitude: 24.94,
            },
            utc_offset: 3.0,
            method: CalculationMethod::MoonsightingCommittee,
            asr_rule: AsrRule::Standard,
            minute_offsets: [0; 6],
        });
        assert!(times.iter().all(|t| t.is_finite()));
        assert!(times[0] < times[1] && times[4] < times[5]);
    }

    #[test]
    fn date_rollover_handles_month_year_and_leap_day() {
        assert_eq!(
            Date {
                year: 2026,
                month: 1,
                day: 31
            }
            .tomorrow(),
            Date {
                year: 2026,
                month: 2,
                day: 1
            }
        );
        assert_eq!(
            Date {
                year: 2026,
                month: 12,
                day: 31
            }
            .tomorrow(),
            Date {
                year: 2027,
                month: 1,
                day: 1
            }
        );
        assert_eq!(
            Date {
                year: 2028,
                month: 2,
                day: 28
            }
            .tomorrow(),
            Date {
                year: 2028,
                month: 2,
                day: 29
            }
        );
        assert_eq!(
            Date {
                year: 2028,
                month: 2,
                day: 29
            }
            .tomorrow(),
            Date {
                year: 2028,
                month: 3,
                day: 1
            }
        );
    }

    #[test]
    fn explicit_utc_offset_shifts_every_time() {
        let base = input(
            Date {
                year: 2026,
                month: 10,
                day: 27,
            },
            Coordinates {
                latitude: 23.8103,
                longitude: 90.4125,
            },
            CalculationMethod::Karachi,
            AsrRule::Hanafi,
        );
        let utc_six = calculate(base);
        let utc_five_thirty = calculate(Calculation { utc_offset: 5.5, ..base });
        for i in 0..6 {
            assert!((utc_six[i] - utc_five_thirty[i] - 0.5).abs() < 1e-9);
        }
    }

    #[test]
    fn minute_offsets_are_part_of_the_pure_input() {
        let base = input(
            Date {
                year: 2026,
                month: 10,
                day: 27,
            },
            Coordinates {
                latitude: 23.8103,
                longitude: 90.4125,
            },
            CalculationMethod::Karachi,
            AsrRule::Hanafi,
        );
        let adjusted = calculate(Calculation {
            minute_offsets: [1, -2, 3, -4, 5, -6],
            ..base
        });
        let unadjusted = calculate(base);
        for (i, offset) in [1, -2, 3, -4, 5, -6].iter().enumerate() {
            assert!((adjusted[i] - unadjusted[i] - *offset as f64 / 60.0).abs() < 1e-9);
        }
    }

    #[test]
    fn tomorrow_fajr_uses_the_next_calendar_date() {
        let today = input(
            Date {
                year: 2026,
                month: 12,
                day: 31,
            },
            Coordinates {
                latitude: 23.8103,
                longitude: 90.4125,
            },
            CalculationMethod::Karachi,
            AsrRule::Hanafi,
        );
        let next_day = Calculation {
            date: Date {
                year: 2027,
                month: 1,
                day: 1,
            },
            ..today
        };
        assert_eq!(tomorrow_fajr(today), calculate(next_day)[0]);
    }

    #[test]
    fn unreachable_high_latitude_angles_remain_nan() {
        let arctic_summer = input(
            Date {
                year: 2026,
                month: 6,
                day: 21,
            },
            Coordinates {
                latitude: 70.0,
                longitude: 20.0,
            },
            CalculationMethod::Karachi,
            AsrRule::Standard,
        );
        let times = calculate(Calculation {
            utc_offset: 2.0,
            ..arctic_summer
        });
        assert!(times[0].is_nan());
        assert!(times[5].is_nan());
    }
}
