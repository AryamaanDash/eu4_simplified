//! Game calendar: a fixed 365-day year (no leap days), one tick per day.

use std::fmt;

const MONTH_DAYS: [u8; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
    fn cadence_flags() {
        assert!(Date::new(1750, 4, 1).unwrap().is_quarter_start());
        assert!(!Date::new(1750, 5, 1).unwrap().is_quarter_start());
        assert!(Date::START.is_year_start());
        assert_eq!(Date::START.to_string(), "1750-01-01");
    }
}
