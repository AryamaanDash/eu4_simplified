//! Game calendar: a fixed 365-day year (no leap days), one tick per day.

use serde::{Deserialize, Serialize};
use std::fmt;

const MONTH_DAYS: [u8; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Date {
    pub year: i16,
    /// 1..=12
    pub month: u8,
    /// 1..=days in month
    pub day: u8,
}

impl Date {
    pub const START: Date = Date {
        year: 1750,
        month: 1,
        day: 1,
    };
    pub const END: Date = Date {
        year: 1912,
        month: 1,
        day: 1,
    };

    pub fn new(year: i16, month: u8, day: u8) -> Option<Self> {
        let valid = (1..=12).contains(&month) && day >= 1 && day <= MONTH_DAYS[month as usize - 1];
        valid.then_some(Self { year, month, day })
    }

    /// Advances by one day.
    pub fn next_day(self) -> Self {
        let mut d = self;
        if d.day < MONTH_DAYS[d.month as usize - 1] {
            d.day += 1;
        } else if d.month < 12 {
            d.month += 1;
            d.day = 1;
        } else {
            d.year += 1;
            d.month = 1;
            d.day = 1;
        }
        d
    }

    pub fn is_month_start(self) -> bool {
        self.day == 1
    }

    pub fn is_quarter_start(self) -> bool {
        self.day == 1 && (self.month - 1).is_multiple_of(3)
    }

    pub fn is_year_start(self) -> bool {
        self.day == 1 && self.month == 1
    }

    /// Inverse of [`Date::ordinal`].
    pub fn from_ordinal(ord: i64) -> Self {
        let year = ord.div_euclid(365);
        let mut rem = ord.rem_euclid(365) as u32;
        let mut month = 1u8;
        for &d in &MONTH_DAYS {
            if rem < d as u32 {
                break;
            }
            rem -= d as u32;
            month += 1;
        }
        Date {
            year: year as i16,
            month,
            day: rem as u8 + 1,
        }
    }

    pub fn add_days(self, days: i64) -> Self {
        Self::from_ordinal(self.ordinal() + days)
    }

    pub fn add_years(self, years: i16) -> Self {
        Date {
            year: self.year + years,
            ..self
        }
    }

    /// Whole days from `self` until `later` (negative if `later` is earlier).
    pub fn days_until(self, later: Date) -> i64 {
        later.ordinal() - self.ordinal()
    }

    /// Long form, e.g. "1 January 1750".
    pub fn long(self) -> String {
        const NAMES: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        format!(
            "{} {} {}",
            self.day,
            NAMES[self.month as usize - 1],
            self.year
        )
    }

    /// Parses "YYYY-MM-DD".
    pub fn parse(s: &str) -> Option<Self> {
        let mut it = s.split('-');
        let y = it.next()?.parse().ok()?;
        let m = it.next()?.parse().ok()?;
        let d = it.next()?.parse().ok()?;
        Self::new(y, m, d)
    }

    /// Days since 1 Jan of year 0 (used for durations and RNG stream keys).
    pub fn ordinal(self) -> i64 {
        let before: u32 = MONTH_DAYS[..self.month as usize - 1]
            .iter()
            .map(|&d| d as u32)
            .sum();
        self.year as i64 * 365 + before as i64 + self.day as i64 - 1
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolls_over_month_and_year() {
        assert_eq!(
            Date::new(1750, 1, 31).unwrap().next_day(),
            Date::new(1750, 2, 1).unwrap()
        );
        assert_eq!(
            Date::new(1750, 12, 31).unwrap().next_day(),
            Date::new(1751, 1, 1).unwrap()
        );
        assert!(Date::new(1752, 2, 29).is_none(), "no leap days");
    }

    #[test]
    fn campaign_length_in_days() {
        assert_eq!(Date::END.ordinal() - Date::START.ordinal(), 162 * 365);
        let mut d = Date::START;
        for _ in 0..365 {
            d = d.next_day();
        }
        assert_eq!(d, Date::new(1751, 1, 1).unwrap());
    }

    #[test]
    fn ordinal_roundtrip_and_helpers() {
        for ord in [0i64, 1, 59, 364, 365, 638_750, 638_750 + 200] {
            assert_eq!(Date::from_ordinal(ord).ordinal(), ord);
        }
        assert_eq!(Date::START.add_days(31), Date::new(1750, 2, 1).unwrap());
        assert_eq!(Date::parse("1756-08-29"), Date::new(1756, 8, 29));
        assert_eq!(Date::START.long(), "1 January 1750");
        assert_eq!(Date::START.days_until(Date::START.add_years(1)), 365);
    }

    #[test]
    fn cadence_flags() {
        assert!(Date::new(1750, 4, 1).unwrap().is_quarter_start());
        assert!(!Date::new(1750, 5, 1).unwrap().is_quarter_start());
        assert!(Date::START.is_year_start());
        assert_eq!(Date::START.to_string(), "1750-01-01");
    }
}
