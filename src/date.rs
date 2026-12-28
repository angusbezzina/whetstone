//! A calendar date, and today's: what a rulebook's dated promises are
//! measured against.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// The environment variable that stands in for today's date, as
/// `YYYY-MM-DD`.
pub const TODAY_VARIABLE: &str = "WH_TODAY";

const SECONDS_PER_DAY: u64 = 86_400;

/// A calendar date from 0001-01-01 to 9999-12-31, written `YYYY-MM-DD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Date {
    year: u16,
    month: u8,
    day: u8,
}

impl Date {
    const FIRST: Self = Self {
        year: 1,
        month: 1,
        day: 1,
    };
    const LAST: Self = Self {
        year: 9999,
        month: 12,
        day: 31,
    };

    /// The UTC date now, or the one `WH_TODAY` gives. A `WH_TODAY` that is
    /// not a date is an error for the command to report.
    pub fn today() -> Result<Self, String> {
        match std::env::var_os(TODAY_VARIABLE) {
            Some(value) => value.to_string_lossy().parse().map_err(|error| {
                format!("{TODAY_VARIABLE} cannot stand in for today's date: {error}; correct it or unset it.")
            }),
            None => {
                let seconds = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_secs());
                Ok(Self::from_epoch_days((seconds / SECONDS_PER_DAY) as i64))
            }
        }
    }

    /// The date `days` later, stopping at 9999-12-31.
    pub fn plus_days(self, days: u32) -> Self {
        Self::from_epoch_days(self.epoch_days() + i64::from(days))
    }

    pub fn minus_days(self, days: u32) -> Self {
        Self::from_epoch_days(self.epoch_days() - i64::from(days))
    }

    /// Days from this date to `other`: negative when `other` is earlier.
    pub fn days_until(self, other: Self) -> i64 {
        other.epoch_days() - self.epoch_days()
    }

    /// Days from `other` to this date: negative when `other` is later.
    pub fn days_since(self, other: Self) -> i64 {
        other.days_until(self)
    }

    /// Days since 1970-01-01. Years are counted from March, so a leap day
    /// is the last day of its year.
    fn epoch_days(self) -> i64 {
        let (month, day) = (i64::from(self.month), i64::from(self.day));
        let year = i64::from(self.year) - i64::from(month <= 2);
        let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
        year * 365 + year / 4 - year / 100 + year / 400 + day_of_year - 719_468
    }

    fn from_epoch_days(days: i64) -> Self {
        let days = days.clamp(Self::FIRST.epoch_days(), Self::LAST.epoch_days()) + 719_468;
        let era = days / 146_097;
        let day_of_era = days % 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let from_march = (5 * day_of_year + 2) / 153;
        let month = (from_march + 2) % 12 + 1;
        Self {
            year: (era * 400 + year_of_era + i64::from(month <= 2)) as u16,
            month: month as u8,
            day: (day_of_year - (153 * from_march + 2) / 5 + 1) as u8,
        }
    }
}

fn days_in(year: u16, month: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

impl FromStr for Date {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let read = || {
            let shaped = value.len() == 10
                && value.bytes().enumerate().all(|(index, byte)| match index {
                    4 | 7 => byte == b'-',
                    _ => byte.is_ascii_digit(),
                });
            if !shaped {
                return None;
            }
            let date = Self {
                year: value[..4].parse().ok()?,
                month: value[5..7].parse().ok()?,
                day: value[8..].parse().ok()?,
            };
            (date.year >= 1
                && (1..=12).contains(&date.month)
                && (1..=days_in(date.year, date.month)).contains(&date.day))
            .then_some(date)
        };
        read().ok_or_else(|| format!("{value:?} is not a calendar date written YYYY-MM-DD"))
    }
}

impl TryFrom<String> for Date {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<Date> for String {
    fn from(value: Date) -> Self {
        value.to_string()
    }
}

impl fmt::Display for Date {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{:04}-{:02}-{:02}",
            self.year, self.month, self.day
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(value: &str) -> Date {
        value.parse().expect("a date")
    }

    #[test]
    fn a_date_reads_and_writes_as_one_string_and_orders_by_time() {
        for value in ["0001-01-01", "1970-01-01", "2024-02-29", "9999-12-31"] {
            assert_eq!(date(value).to_string(), value);
            assert_eq!(
                serde_json::to_value(date(value)).expect("json"),
                serde_json::json!(value)
            );
        }
        assert!(date("2026-12-31") < date("2027-01-01"));
        assert!(date("2026-09-30") < date("2026-10-01"));
    }

    #[test]
    fn what_is_not_a_calendar_date_is_refused() {
        for value in [
            "",
            "2026-1-01",
            "2026-02-29",
            "2100-02-29",
            "2026-04-31",
            "2026-13-01",
            "2026-00-10",
            "2026-01-00",
            "0000-01-01",
            "2026/01/01",
            "2026-01-01T00:00:00Z",
            "+026-01-01",
            "٢٠٢٦-٠١",
        ] {
            let error = value.parse::<Date>().expect_err(value);
            assert!(error.contains("YYYY-MM-DD"), "{error}");
        }
        assert!(serde_json::from_str::<Date>("\"tomorrow\"").is_err());
    }

    #[test]
    fn days_are_counted_across_months_leap_years_and_centuries() {
        assert_eq!(date("1970-01-01").epoch_days(), 0);
        assert_eq!(date("2000-03-01").epoch_days(), 11_017);
        assert_eq!(date("2026-12-28").plus_days(30), date("2027-01-27"));
        assert_eq!(date("2024-02-28").plus_days(1), date("2024-02-29"));
        assert_eq!(date("2023-02-28").plus_days(1), date("2023-03-01"));
        assert_eq!(date("9999-12-31").plus_days(1), date("9999-12-31"));
        assert_eq!(date("2026-01-01").days_until(date("2027-01-01")), 365);
        assert_eq!(date("2026-01-01").days_since(date("2026-01-08")), -7);
        // Every day of a 400-year cycle comes back as itself, in order.
        let mut day = date("1900-01-01");
        for _ in 0..146_097 {
            let next = day.plus_days(1);
            assert!(next > day);
            assert_eq!(day.days_until(next), 1);
            day = next;
        }
        assert_eq!(day, date("2300-01-01"));
    }
}
