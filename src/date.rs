//! Calendar dates and GTFS clock times.
//!
//! GTFS times are seconds after "noon minus twelve hours" on the service day, which is midnight
//! except on the two days a year when the clocks change. They may run past 24:00:00 for trips that
//! started the evening before, so they are kept as plain `i32` seconds and never wrapped.

use std::fmt;

/// A day in the proleptic Gregorian calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    /// Days since 1970-01-01.
    days: i32,
}

impl Date {
    /// Builds a date from year, month (1 to 12) and day (1 to 31). Returns `None` for dates that do
    /// not exist, such as February 30.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Date> {
        if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
            return None;
        }
        Some(Date {
            days: days_from_civil(year, month, day),
        })
    }

    /// Parses `YYYYMMDD`, the form GTFS uses.
    pub fn parse_gtfs(s: &str) -> Option<Date> {
        let s = s.trim();
        if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Date::new(s[0..4].parse().ok()?, s[4..6].parse().ok()?, s[6..8].parse().ok()?)
    }

    /// Parses `YYYY-MM-DD` or `YYYYMMDD`.
    pub fn parse(s: &str) -> Option<Date> {
        let s = s.trim();
        let mut parts = s.split('-');
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(y), Some(m), Some(d), None) if y.len() == 4 && m.len() == 2 && d.len() == 2 => {
                Date::new(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?)
            }
            _ => Date::parse_gtfs(s),
        }
    }

    /// Year, month and day.
    pub fn ymd(self) -> (i32, u32, u32) {
        civil_from_days(self.days)
    }

    /// Day of the week, 0 for Monday through 6 for Sunday. This is the column order of
    /// `calendar.txt`.
    pub fn weekday(self) -> usize {
        // 1970-01-01 was a Thursday.
        (self.days + 3).rem_euclid(7) as usize
    }

    /// The date `n` days later (or earlier, for negative `n`).
    pub fn add_days(self, n: i32) -> Date {
        Date { days: self.days + n }
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = self.ymd();
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

// Howard Hinnant's days_from_civil and civil_from_days, which count in 400-year eras so that the
// month arithmetic never needs a table.
fn days_from_civil(y: i32, m: u32, d: u32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy as i32;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i32) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i32::from(m <= 2);
    (y, m, d)
}

/// Parses a GTFS time, `H:MM:SS` or `HH:MM:SS`, into seconds. Hours may exceed 23.
pub fn parse_time(s: &str) -> Option<i32> {
    let mut it = s.trim().split(':');
    let (h, m, sec) = (it.next()?, it.next()?, it.next()?);
    if it.next().is_some() || h.is_empty() || h.len() > 3 || m.len() != 2 || sec.len() != 2 {
        return None;
    }
    let all_digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(h) || !all_digits(m) || !all_digits(sec) {
        return None;
    }
    let (h, m, sec): (i32, i32, i32) = (h.parse().ok()?, m.parse().ok()?, sec.parse().ok()?);
    if m > 59 || sec > 59 {
        return None;
    }
    Some(h * 3600 + m * 60 + sec)
}

/// Parses a clock time given on the command line, `HH:MM` or `HH:MM:SS`.
pub fn parse_clock(s: &str) -> Option<i32> {
    let s = s.trim();
    if s.matches(':').count() == 1 {
        parse_time(&format!("{s}:00"))
    } else {
        parse_time(s)
    }
}

/// Formats seconds after midnight as `HH:MM`, rounding down, with hours past 23 kept as they are.
pub fn hhmm(t: i32) -> String {
    let t = t.max(0);
    format!("{:02}:{:02}", t / 3600, t / 60 % 60)
}

/// Formats seconds after midnight as `HH:MM:SS`.
pub fn hhmmss(t: i32) -> String {
    let t = t.max(0);
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_day_for_a_thousand_years() {
        let mut d = Date::new(1600, 1, 1).unwrap();
        let mut expect = (1600, 1, 1);
        for _ in 0..366_000 {
            assert_eq!(d.ymd(), expect);
            let (y, m, dd) = expect;
            expect = if dd < days_in_month(y, m) {
                (y, m, dd + 1)
            } else if m < 12 {
                (y, m + 1, 1)
            } else {
                (y + 1, 1, 1)
            };
            d = d.add_days(1);
        }
    }

    #[test]
    fn weekdays() {
        // 2026-12-14 is a Monday, 2027-02-28 a Sunday.
        assert_eq!(Date::new(2026, 12, 14).unwrap().weekday(), 0);
        assert_eq!(Date::new(2027, 2, 28).unwrap().weekday(), 6);
        assert_eq!(Date::new(2000, 2, 29).unwrap().weekday(), 1);
    }

    #[test]
    fn rejects_dates_that_do_not_exist() {
        assert!(Date::new(2027, 2, 29).is_none());
        assert!(Date::new(1900, 2, 29).is_none());
        assert!(Date::new(2000, 2, 29).is_some());
        assert!(Date::parse_gtfs("20261301").is_none());
        assert!(Date::parse_gtfs("2026121").is_none());
        assert_eq!(Date::parse("2026-12-14"), Date::parse("20261214"));
    }

    #[test]
    fn times() {
        assert_eq!(parse_time("10:12:42"), Some(36_762));
        assert_eq!(parse_time(" 7:05:00"), Some(25_500));
        assert_eq!(parse_time("24:55:00"), Some(89_700));
        assert_eq!(parse_time("10:60:00"), None);
        assert_eq!(parse_time("10:5:00"), None);
        assert_eq!(parse_time(""), None);
        assert_eq!(parse_time("-1:00:00"), None);
        assert_eq!(parse_clock("08:10"), Some(29_400));
        assert_eq!(hhmm(89_700), "24:55");
        assert_eq!(hhmmss(36_762), "10:12:42");
    }
}
