//! The wall clock, as a civil date in UTC.
//!
//! Two formats need to write down when something happened, in two different
//! notations: a PDF date string (`D:YYYYMMDDHHmmSSZ`) and the ISO-8601
//! timestamps an `.oblix` archive carries. Both need the same conversion from a
//! Unix instant to a calendar date, and doing that arithmetic twice is how two
//! dates written by the same save end up a day apart across a leap year.
//!
//! Local time is deliberately absent. Every timestamp Titan writes into a file
//! is UTC, because a file travels and the zone it was written in does not.

/// Whole seconds since the Unix epoch, or `None` before it.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn unix_seconds_now() -> Option<u64> {
    Some(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs(),
    )
}

/// Whole seconds since the Unix epoch, or `None` before it.
///
/// A browser build has no standard-library clock (`SystemTime::now` panics
/// there), so the page's own `Date` is asked instead.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn unix_seconds_now() -> Option<u64> {
    let millis = js_sys::Date::now();
    (millis >= 0.0).then(|| (millis / 1000.0) as u64)
}

/// A civil date and time in UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Utc {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Utc {
    /// The current time, or `None` if the clock reads before the Unix epoch.
    ///
    /// Callers are expected to leave an existing value alone rather than
    /// replace it with something invented: a reader cannot tell the difference
    /// between "not recorded" and "recorded as 1970".
    pub fn now() -> Option<Self> {
        Some(Self::from_unix_seconds(unix_seconds_now()?))
    }

    /// Convert a Unix timestamp to its civil date.
    pub fn from_unix_seconds(seconds: u64) -> Self {
        let days = (seconds / 86_400) as i64;
        let time_of_day = seconds % 86_400;
        Self::from_days(
            days,
            (time_of_day / 3_600) as u32,
            ((time_of_day % 3_600) / 60) as u32,
            (time_of_day % 60) as u32,
        )
    }

    /// The date `days` after 1970-01-01, which may be negative.
    ///
    /// Signed on purpose. A spreadsheet's date serials reach back to 1900, so a
    /// conversion that only accepted a Unix timestamp would refuse every birth
    /// date written before the epoch.
    pub fn from_days(days: i64, hour: u32, minute: u32, second: u32) -> Self {
        // Howard Hinnant's civil-from-days: shift the year to start in March so
        // the leap day falls at the end of the cycle and needs no special case.
        // Saturating: callers bound their input to a real calendar, and a
        // date this far out is nonsense either way, but nonsense must not be
        // an arithmetic overflow, which aborts a debug build and silently wraps
        // a release one.
        let z = days.saturating_add(719_468);
        let era = z.div_euclid(146_097);
        let day_of_era = z.rem_euclid(146_097);
        let year_of_era =
            (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let year = year_of_era + era * 400;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
        let month = if shifted_month < 10 {
            shifted_month + 3
        } else {
            shifted_month - 9
        };
        let year = if month <= 2 { year + 1 } else { year };

        Self {
            year,
            month: month as u32,
            day: day as u32,
            hour,
            minute,
            second,
        }
    }

    /// How many days after 1970-01-01 a civil date falls, which may be negative.
    ///
    /// The exact inverse of `from_days`, and the same shifted-year trick read
    /// backwards. A month outside 1–12 or a day outside the month is *not*
    /// rejected here: the arithmetic rolls it over, so month 13 is January of
    /// the next year. That is what a spreadsheet's `DATE` wants, and a caller
    /// that needs strictness can check before it asks.
    pub fn to_days(year: i64, month: i64, day: i64) -> i64 {
        // Roll a month outside 1–12 into the year, so the era arithmetic below
        // always sees a real month.
        let (year, month) = (
            year + (month - 1).div_euclid(12),
            (month - 1).rem_euclid(12) + 1,
        );
        let shifted_year = if month <= 2 { year - 1 } else { year };
        let era = shifted_year.div_euclid(400);
        let year_of_era = shifted_year - era * 400;
        let shifted_month = if month > 2 { month - 3 } else { month + 9 };
        let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    /// Which day of the week `days` after 1970-01-01 falls on, `0` being Sunday.
    ///
    /// The epoch was a Thursday, which is where the `+ 4` comes from.
    pub fn weekday_of_days(days: i64) -> u32 {
        (days + 4).rem_euclid(7) as u32
    }

    /// `YYYY-MM-DDTHH:MM:SSZ`: what Dart's
    /// `DateTime.toUtc().toIso8601String()` writes, without the fractional
    /// seconds, and what `DateTime.parse` reads back.
    pub fn iso8601(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_the_first_of_january_1970() {
        let time = Utc::from_unix_seconds(0);
        assert_eq!(time.iso8601(), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn a_leap_day_is_not_the_first_of_march() {
        // 2024-02-29T12:34:56Z. A calendar that mishandles the leap year lands
        // a day out here, which is the whole reason this arithmetic is shared.
        let time = Utc::from_unix_seconds(1_709_210_096);
        assert_eq!(time.iso8601(), "2024-02-29T12:34:56Z");
    }

    #[test]
    fn a_century_that_is_not_a_leap_year_still_lands_right() {
        // 2100 is divisible by 4 but not a leap year. 2100-03-01T00:00:00Z.
        let time = Utc::from_unix_seconds(4_107_542_400);
        assert_eq!(time.iso8601(), "2100-03-01T00:00:00Z");
    }

    #[test]
    fn a_date_before_the_epoch_is_still_a_date() {
        // 1900-01-01 is 25567 days before the epoch, and it is the anchor every
        // spreadsheet date serial is measured from.
        let time = Utc::from_days(-25_567, 0, 0, 0);
        assert_eq!(time.iso8601(), "1900-01-01T00:00:00Z");
        assert_eq!(
            Utc::from_days(-1, 23, 59, 59).iso8601(),
            "1969-12-31T23:59:59Z"
        );
    }

    #[test]
    fn the_two_conversions_are_inverses() {
        // Across a leap day, a century that is not one, and the far side of the
        // epoch: the three places an off-by-one hides.
        for days in [-25_567i64, -1, 0, 19_782, 47_540, 0x7fff] {
            let date = Utc::from_days(days, 0, 0, 0);
            assert_eq!(
                Utc::to_days(date.year, date.month as i64, date.day as i64),
                days,
                "{}",
                date.iso8601()
            );
        }
    }

    #[test]
    fn a_month_or_day_out_of_range_rolls_over() {
        // What `DATE(2025, 13, 1)` means, and why `to_days` does not reject it.
        assert_eq!(Utc::to_days(2025, 13, 1), Utc::to_days(2026, 1, 1));
        assert_eq!(Utc::to_days(2025, 0, 1), Utc::to_days(2024, 12, 1));
        assert_eq!(Utc::to_days(2025, 1, 32), Utc::to_days(2025, 2, 1));
        assert_eq!(Utc::to_days(2025, 3, 0), Utc::to_days(2025, 2, 28));
        assert_eq!(Utc::to_days(2025, -1, 1), Utc::to_days(2024, 11, 1));
    }

    #[test]
    fn the_epoch_was_a_thursday() {
        assert_eq!(Utc::weekday_of_days(0), 4);
        assert_eq!(Utc::weekday_of_days(3), 0, "1970-01-04 was a Sunday");
        assert_eq!(Utc::weekday_of_days(-1), 3, "1969-12-31 was a Wednesday");
    }

    #[test]
    fn the_clock_reads_after_the_epoch() {
        let now = Utc::now().expect("the system clock is after 1970");
        assert!(now.year >= 2024, "unexpected year {}", now.year);
        assert!((1..=12).contains(&now.month));
        assert!((1..=31).contains(&now.day));
    }
}
