//! The Islamic (Hijri) date, offline.
//!
//! From 1440 to 1500 AH (September 2018 to November 2077) dates follow the
//! Umm al-Qura calendar, from a table of month lengths taken from the
//! hijridate package (MIT licence, Mohammed Alshehri), which reproduces the
//! official Umm al-Qura tables. Outside that range the arithmetical
//! (tabular) Islamic calendar is used, which can differ by a day or two.
//! Local moon sightings differ too, so the settings offer a day adjustment.

use super::calc::Date;

pub const MONTHS: [&str; 12] = [
    "Muharram",
    "Safar",
    "Rabi\u{2019} al-Awwal",
    "Rabi\u{2019} al-Thani",
    "Jumada al-Ula",
    "Jumada al-Akhirah",
    "Rajab",
    "Sha\u{2019}ban",
    "Ramadan",
    "Shawwal",
    "Dhu al-Qi\u{2019}dah",
    "Dhu al-Hijjah",
];

/// A date in the Islamic calendar; `month` and `day` count from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HijriDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl HijriDate {
    /// "6 Rajab 1448"
    pub fn label(&self) -> String {
        format!("{} {} {}", self.day, MONTHS[(self.month as usize - 1) % 12], self.year)
    }
}

/// First year in `LENGTHS`, and the Julian day number of its 1 Muharram.
const FIRST_YEAR: i32 = 1440;
const FIRST_JDN: i64 = 2_458_373;

/// Umm al-Qura month lengths for 1440..=1500 AH: bit `m` set means month
/// `m + 1` has 30 days, otherwise 29.
const LENGTHS: [u16; 61] = [
    0x2ba, 0x5b5, 0x5aa, 0xd55, 0xa9a, 0x92e, 0x26e, 0x55d, 0xada, 0x6d4, 0x6a5, 0x54b, 0xa97, 0x54e, 0xaae, 0x5ac, 0xba9, 0xd92, 0xb25,
    0x64b, 0xcab, 0x55a, 0xb55, 0x6d2, 0xea5, 0xe4a, 0xa95, 0x52d, 0xaad, 0x36c, 0x759, 0x6d2, 0x695, 0x52d, 0xa5b, 0x4ba, 0x9ba, 0x3b4,
    0xb69, 0xb52, 0xaa6, 0x4b6, 0x96d, 0x2ec, 0x6d9, 0xeb2, 0xd54, 0xd2a, 0xa56, 0x4ae, 0x96d, 0xd6a, 0xb54, 0xb29, 0xa93, 0x52b, 0xa57,
    0x536, 0xab5, 0x6aa, 0xe93,
];

/// Julian day number of a Gregorian date.
pub fn jdn(date: Date) -> i64 {
    let (y, m, d) = (date.year as i64, date.month as i64, date.day as i64);
    let a = (14 - m) / 12;
    let y = y + 4800 - a;
    let m = m + 12 * a - 3;
    d + (153 * m + 2) / 5 + 365 * y + y / 4 - y / 100 + y / 400 - 32045
}

/// The Hijri date of the Gregorian `date`, moved by `adjust` days.
pub fn from_gregorian(date: Date, adjust: i32) -> HijriDate {
    from_jdn(jdn(date) + adjust as i64)
}

fn from_jdn(day: i64) -> HijriDate {
    if day >= FIRST_JDN {
        let mut start = FIRST_JDN;
        for (k, bits) in LENGTHS.iter().enumerate() {
            for month in 0..12 {
                let len = if bits & (1 << month) != 0 { 30 } else { 29 };
                if day < start + len {
                    return HijriDate {
                        year: FIRST_YEAR + k as i32,
                        month: month + 1,
                        day: (day - start + 1) as u32,
                    };
                }
                start += len;
            }
        }
    }
    tabular(day)
}

/// The arithmetical Islamic calendar (civil epoch).
fn tabular(jd: i64) -> HijriDate {
    let l = jd - 1_948_440 + 10_632;
    let n = (l - 1) / 10_631;
    let l = l - 10_631 * n + 354;
    let j = ((10_985 - l) / 5_316) * ((50 * l) / 17_719) + (l / 5_670) * ((43 * l) / 15_238);
    let l = l - ((30 - j) / 15) * ((17_719 * j) / 50) - (j / 16) * ((15_238 * j) / 43) + 29;
    let month = (24 * l) / 709;
    let day = l - (709 * month) / 24;
    HijriDate {
        year: (30 * n + j - 30) as i32,
        month: month as u32,
        day: day as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(year: i32, month: i32, day: i32) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn umm_al_qura_dates() {
        // Adam's reference: Tuesday 15 December 2026 is 6 Rajab 1448.
        assert_eq!(from_gregorian(d(2026, 12, 15), 0).label(), "6 Rajab 1448");
        assert_eq!(
            from_gregorian(d(2018, 9, 11), 0),
            HijriDate {
                year: 1440,
                month: 1,
                day: 1
            }
        );
        assert_eq!(
            from_gregorian(d(2025, 6, 26), 0),
            HijriDate {
                year: 1447,
                month: 1,
                day: 1
            }
        );
        assert_eq!(
            from_gregorian(d(2027, 2, 7), 0),
            HijriDate {
                year: 1448,
                month: 8,
                day: 30
            }
        );
        assert_eq!(
            from_gregorian(d(2030, 1, 1), 0),
            HijriDate {
                year: 1451,
                month: 8,
                day: 26
            }
        );
        assert_eq!(
            from_gregorian(d(2077, 11, 16), 0),
            HijriDate {
                year: 1500,
                month: 12,
                day: 30
            }
        );
    }

    #[test]
    fn adjustment_moves_by_whole_days() {
        assert_eq!(from_gregorian(d(2026, 12, 15), -1).label(), "5 Rajab 1448");
        assert_eq!(from_gregorian(d(2026, 12, 15), 1).label(), "7 Rajab 1448");
    }

    #[test]
    fn outside_the_table_falls_back_to_the_tabular_calendar() {
        // 1 January 2000 is 24 Ramadan 1420 in the tabular calendar.
        assert_eq!(
            from_gregorian(d(2000, 1, 1), 0),
            HijriDate {
                year: 1420,
                month: 9,
                day: 24
            }
        );
        assert_eq!(from_gregorian(d(2080, 1, 1), 0).year, 1503);
    }
}
