//! `date`: proleptic Gregorian dates as a day count from 1970-01-01, each `YYYY-MM-DDTHH:MM:SS`
//! stamp in Kindle-local wall clock with no zone, a day the clock moved on 23 or 25 hours long.

use crate::lang::{DateOrder, Strings};
use crate::settings::WeekStart;

/// `days_from_civil`: `(y, m, d)` as days since 1970-01-01, negative before it.
pub const fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `civil_from_days`: the day count `z` back to `(year, month, day)`.
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

/// `is_valid`: whether `(y, m, d)` names a day that exists.
pub fn is_valid(y: i64, m: i64, d: i64) -> bool {
    (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m)
}

pub fn is_leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

pub fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

/// `weekday`: 0 for Monday through 6 for Sunday, day 0 (1970-01-01) a Thursday.
pub fn weekday(days: i64) -> usize {
    (days + 3).rem_euclid(7) as usize
}

/// `parse_day`: the `YYYY-MM-DD` `key` as a day count, `None` where it names no day.
pub fn parse_day(key: &str) -> Option<i64> {
    let b = key.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i64 = key[0..4].parse().ok()?;
    let m: i64 = key[5..7].parse().ok()?;
    let d: i64 = key[8..10].parse().ok()?;
    is_valid(y, m, d).then(|| days_from_civil(y, m, d))
}

/// `day_of`: the `YYYY-MM-DD` part of the instant `at`.
pub fn day_of(at: &str) -> &str {
    at.get(..10).unwrap_or(at)
}

/// `secs_of`: the seconds into its day of the `YYYY-MM-DDTHH:MM:SS` instant `at`.
pub fn secs_of(at: &str) -> i64 {
    let Some(clock) = at.get(11..19) else {
        return 0;
    };
    let n = |r: std::ops::Range<usize>| clock[r].parse::<i64>().unwrap_or(0);
    n(0..2) * 3600 + n(3..5) * 60 + n(6..8)
}

/// `now`: the local clock as `(day count, seconds into the day)`.
pub fn now() -> (i64, i64) {
    local_of(epoch_now()).unwrap_or((0, 0))
}

/// `epoch_now`: the clock as an epoch second, the form [`crate::zone`] takes.
pub fn epoch_now() -> i64 {
    // SAFETY: `libc::time` takes a null pointer and answers the clock.
    unsafe { libc::time(std::ptr::null_mut()) as i64 }
}

/// `FIRST_DAY` to `LAST_DAY`: the days [`local_at`] names, an epoch second outside them none.
const FIRST_DAY: i64 = days_from_civil(1900, 1, 1);
const LAST_DAY: i64 = days_from_civil(9999, 12, 31);

/// `local_of`: `epoch` as `(day count, seconds into the day)` on the Kindle's own clock, through
/// the zone file [`crate::zone`] reads.
pub fn local_of(epoch: i64) -> Option<(i64, i64)> {
    local_at(epoch, crate::zone::offset_at(epoch))
}

/// `local_at`: [`local_of`] with `offset` supplied, `None` where the Kindle keeps no zone file
/// [`crate::zone`] reads.
pub fn local_at(epoch: i64, offset: Option<i64>) -> Option<(i64, i64)> {
    let (days, secs) = match offset {
        Some(offset) => {
            let local = epoch.checked_add(offset)?;
            (local.div_euclid(86_400), local.rem_euclid(86_400))
        }
        None => libc_local_of(epoch)?,
    };
    (FIRST_DAY..=LAST_DAY)
        .contains(&days)
        .then_some((days, secs))
}

/// `libc_local_of`: [`local_of`] through `libc::localtime_r`, its zone the process environment's.
fn libc_local_of(epoch: i64) -> Option<(i64, i64)> {
    // SAFETY: `localtime_r` fills the caller-owned `tm`; no pointer outlives the call.
    unsafe {
        // `clock`: `epoch` at `time_t`'s width, 32 bits on the Kindle and 64 on the host; `None`
        // where `epoch` overflows it.
        let clock = epoch as _;
        #[allow(clippy::unnecessary_cast)]
        if clock as i64 != epoch {
            return None;
        }
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&clock, &mut tm).is_null() {
            return None;
        }
        Some((
            days_from_civil(
                tm.tm_year as i64 + 1900,
                tm.tm_mon as i64 + 1,
                tm.tm_mday as i64,
            ),
            tm.tm_hour as i64 * 3600 + tm.tm_min as i64 * 60 + tm.tm_sec as i64,
        ))
    }
}

/// `(day count, seconds into the day)` as the `YYYY-MM-DDTHH:MM:SS` a sitting
/// is stored under, the form [`day_of`] and [`secs_of`] read back.
pub fn stamp(days: i64, secs: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    let secs = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        secs / 3600,
        secs / 60 % 60,
        secs % 60,
    )
}

/// `short_day`: "Aug 9", "9. Aug" or "8月9日", in the order `s.dates` runs.
pub fn short_day(days: i64, s: &Strings) -> String {
    let (_, m, d) = civil_from_days(days);
    let month = s.months_short[(m - 1).clamp(0, 11) as usize];
    match s.dates {
        DateOrder::MonthDay => format!("{month} {d}"),
        DateOrder::DayMonth => format!("{d}. {month}"),
        DateOrder::YearMonthDay => format!("{month}{d}日"),
    }
}

/// `year_day`: [`short_day`] placed in its year: "Aug 9, 2026", "9. Aug 2026" or "2026年8月9日".
pub fn year_day(days: i64, s: &Strings) -> String {
    let (y, m, d) = civil_from_days(days);
    let month = s.months_short[(m - 1).clamp(0, 11) as usize];
    match s.dates {
        DateOrder::MonthDay => format!("{month} {d}, {y}"),
        DateOrder::DayMonth => format!("{d}. {month} {y}"),
        DateOrder::YearMonthDay => format!("{y}年{month}{d}日"),
    }
}

/// `long_day`: "Sun, 9 August 2026", "So, 9. August 2026" or "2026年8月9日 日".
pub fn long_day(days: i64, s: &Strings) -> String {
    let (y, m, d) = civil_from_days(days);
    let weekday = s.weekdays_short[weekday(days)];
    let at = (m - 1).clamp(0, 11) as usize;
    match s.dates {
        DateOrder::MonthDay => format!("{weekday}, {d} {} {y}", s.months[at]),
        DateOrder::DayMonth => format!("{weekday}, {d}. {} {y}", s.months[at]),
        DateOrder::YearMonthDay => format!("{y}年{}{d}日 {weekday}", s.months_short[at]),
    }
}

/// `month_name`: "August 2026", or "2026年8月" where `s.dates` runs year first.
pub fn month_name(year: i64, month: i64, s: &Strings) -> String {
    let at = (month - 1).clamp(0, 11) as usize;
    match s.dates {
        DateOrder::YearMonthDay => format!("{year}年{}", s.months_short[at]),
        DateOrder::MonthDay | DateOrder::DayMonth => format!("{} {year}", s.months[at]),
    }
}

/// `week_of_year`: the year owning the week `day` falls in, the year holding that week's fourth
/// day, and the week's number in it from one.
pub fn week_of_year(day: i64, week: WeekStart) -> (i64, i64) {
    let opens = |d: i64| d - week.column_of(weekday(d)) as i64;
    let first = opens(day);
    let (year, _, _) = civil_from_days(first + 3);
    // `one`: the first day of week one, the week holding the year's fourth day.
    let one = opens(days_from_civil(year, 1, 1) + 3);
    (year, (first - one) / 7 + 1)
}

/// `shift_months`: `day` moved `by` months, a day past a shorter month's end on its last: 31
/// March back one is the end of February.
pub fn shift_months(day: i64, by: i64) -> i64 {
    let (y, m, d) = civil_from_days(day);
    let months = y * 12 + (m - 1) + by;
    let (year, month) = (months.div_euclid(12), months.rem_euclid(12) + 1);
    days_from_civil(year, month, d.min(days_in_month(year, month)))
}

/// `secs` as whole hours and the minutes left over, rounded to the nearest
/// minute and carried where that fills the hour. [`duration`],
/// [`duration_coarse`] and [`duration_tight`] all land on this pair.
pub fn hours_and_minutes(secs: i64) -> (i64, i64) {
    let hours = secs / 3600;
    let mins = (secs % 3600 + 30) / 60;
    match mins == 60 {
        true => (hours + 1, 0),
        false => (hours, mins),
    }
}

pub fn duration(secs: i64, s: &Strings) -> String {
    let sp = if s.unit_space { " " } else { "" };
    let (h, m) = (s.hours, s.minutes);
    // `secs` at or below zero is "0m", never "<1m".
    if secs <= 0 {
        return format!("0{sp}{m}");
    }
    if secs < 60 {
        return format!("<1{sp}{m}");
    }
    let (hours, mins) = hours_and_minutes(secs);
    match (hours, mins) {
        (0, mins) => format!("{mins}{sp}{m}"),
        (hours, 0) => format!("{hours}{sp}{h}"),
        (hours, mins) => format!("{hours}{sp}{h} {mins}{sp}{m}"),
    }
}

/// `duration_coarse`: whole hours from `24 * 3600` up, [`duration`] below it.
pub fn duration_coarse(secs: i64, s: &Strings) -> String {
    if secs < 24 * 3600 {
        return duration(secs, s);
    }
    let space = if s.unit_space { " " } else { "" };
    format!("{}{space}{}", (secs + 1800) / 3600, s.hours)
}

/// [`duration`] narrowed for a cell with no room: "4h12", "37m". `secs` under
/// 60 is "·".
pub fn duration_tight(secs: i64, s: &Strings) -> String {
    if secs < 60 {
        return "·".into();
    }
    let (hours, mins) = hours_and_minutes(secs);
    match hours {
        0 => format!("{mins}{}", s.minutes),
        _ => format!("{hours}{}{mins:02}", s.hours),
    }
}

/// `words`: the count `n` as "1.2M", "48k" or "812".
pub fn words(n: i64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1_000_000.0),
        n if n >= 1_000 => format!("{}k", (n as f64 / 1000.0).round() as i64),
        n => n.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_epoch_second_reads_as_the_local_clock_and_back() {
        // `local_of` reads the machine's zone: the assertions hold in any.
        let (day, secs) = local_of(1_757_000_000).expect("a breakable instant");
        let (later, then) = local_of(1_757_000_600).expect("a breakable instant");
        assert_eq!((later - day) * 86_400 + then - secs, 600);
        let at = stamp(day, secs);
        assert_eq!(at.len(), 19);
        assert_eq!(parse_day(day_of(&at)), Some(day));
        assert_eq!(secs_of(&at), secs);
    }

    #[test]
    fn an_offset_places_an_instant_on_the_local_clock() {
        let day = days_from_civil(2026, 9, 9);
        let noon = day * 86_400 + 11 * 3600;
        // 7260 is +02:01, an offset off the quarter hour.
        assert_eq!(local_at(noon, Some(7260)), Some((day, 13 * 3600 + 60)));
        assert_eq!(local_at(noon, Some(0)), Some((day, 11 * 3600)));
        // `14 * 3600` carries `noon` into the next day, `-12 * 3600` back into the one before.
        assert_eq!(local_at(noon, Some(14 * 3600)), Some((day + 1, 3600)));
        assert_eq!(local_at(noon, Some(-12 * 3600)), Some((day - 1, 23 * 3600)));
    }

    #[test]
    fn an_instant_outside_the_calendar_names_no_day() {
        assert!(local_of(i64::MAX).is_none());
        assert!(local_of(i64::MIN).is_none());
        // `FIRST_DAY..=LAST_DAY`: a day either side of it out, one inside it in.
        assert!(local_of(days_from_civil(1899, 12, 30) * 86_400).is_none());
        assert!(local_of(days_from_civil(10_000, 1, 2) * 86_400).is_none());
        assert!(local_of(days_from_civil(2026, 9, 9) * 86_400 + 12 * 3600).is_some());
    }

    #[test]
    fn a_stamp_is_the_form_a_sitting_is_stored_under() {
        let day = days_from_civil(2026, 6, 8);
        assert_eq!(stamp(day, 19 * 3600 + 3 * 60 + 7), "2026-06-08T19:03:07");
        assert_eq!(stamp(day, 0), "2026-06-08T00:00:00");
        // `secs` outside the day wraps into it.
        assert_eq!(stamp(day, 86_400), "2026-06-08T00:00:00");
    }

    use crate::lang::Lang;

    /// `en`: English, the `Strings` the assertions read.
    fn en() -> &'static Strings {
        Lang::English.strings()
    }

    #[test]
    fn the_epoch_is_day_zero_and_a_thursday() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(weekday(0), 3);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }

    #[test]
    fn a_day_count_round_trips_through_a_century() {
        for day in -30_000..30_000 {
            let (y, m, d) = civil_from_days(day);
            assert_eq!(days_from_civil(y, m, d), day, "{y}-{m}-{d}");
            assert!(is_valid(y, m, d));
        }
    }

    #[test]
    fn february_knows_its_leap_years() {
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
        assert!(!is_valid(2026, 2, 29));
        assert!(is_valid(2024, 2, 29));
    }

    #[test]
    fn a_day_key_reads_back_and_rejects_a_day_that_is_not_one() {
        let day = days_from_civil(2026, 8, 29);
        assert_eq!(parse_day("2026-08-29"), Some(day));
        assert_eq!(parse_day("2026-02-30"), None);
        assert_eq!(parse_day("2026-13-01"), None);
        assert_eq!(parse_day("not-a-day"), None);
    }

    #[test]
    fn an_instant_gives_up_its_day_and_its_clock() {
        assert_eq!(day_of("2026-08-29T21:03:07"), "2026-08-29");
        assert_eq!(secs_of("2026-08-29T21:03:07"), 21 * 3600 + 3 * 60 + 7);
        assert_eq!(secs_of("2026-08-29T00:00:00"), 0);
    }

    #[test]
    fn durations_round_to_the_minute_and_carry() {
        assert_eq!(duration(0, en()), "0m");
        assert_eq!(duration(59, en()), "<1m");
        assert_eq!(duration(1, en()), "<1m");
        assert_eq!(duration(120, en()), "2m");
        assert_eq!(duration(3600, en()), "1h");
        assert_eq!(duration(4 * 3600 + 12 * 60, en()), "4h 12m");
        // 59m30s rounds to 60 minutes, which is an hour and not "0h 60m".
        assert_eq!(duration(3570, en()), "1h");
        assert_eq!(duration_tight(4 * 3600 + 12 * 60, en()), "4h12");
        assert_eq!(duration_tight(30, en()), "·");
    }

    #[test]
    fn a_narrowed_duration_lands_on_the_minute_the_wide_one_does() {
        // `duration` and `duration_tight` differ in width, never in the minute.
        assert_eq!(duration(1071, en()), "18m");
        assert_eq!(duration_tight(1071, en()), "18m");
        assert_eq!(duration(3540, en()), "59m");
        assert_eq!(duration_tight(3540, en()), "59m");
        // `duration_tight` carries the rounded minute into the hour too.
        assert_eq!(duration(3570, en()), "1h");
        assert_eq!(duration_tight(3570, en()), "1h00");
        assert_eq!(duration(7170, en()), "2h");
        assert_eq!(duration_tight(7170, en()), "2h00");
    }

    #[test]
    fn a_year_first_date_names_its_month() {
        let day = days_from_civil(2026, 9, 3);
        let ja = Lang::Japanese.strings();
        assert_eq!(long_day(day, ja), "2026年9月3日 木");
        assert_eq!(month_name(2026, 9, ja), "2026年9月");
        assert_eq!(long_day(day, en()), "Thu, 3 September 2026");
        assert_eq!(month_name(2026, 9, en()), "September 2026");
    }

    #[test]
    fn a_dated_row_places_its_day_in_a_year() {
        let day = days_from_civil(2026, 9, 3);
        let ja = Lang::Japanese.strings();
        assert_eq!(short_day(day, en()), "Sep 3");
        assert_eq!(year_day(day, en()), "Sep 3, 2026");
        assert_eq!(year_day(day, ja), "2026年9月3日");
        // `year_day` states the year a day falls in, 2019 included.
        assert_eq!(year_day(days_from_civil(2019, 1, 31), en()), "Jan 31, 2019");
    }

    #[test]
    fn a_german_date_runs_day_first() {
        let day = days_from_civil(2026, 9, 3);
        let de = Lang::German.strings();
        assert_eq!(short_day(day, de), "3. Sep");
        assert_eq!(year_day(day, de), "3. Sep 2026");
        assert_eq!(long_day(day, de), "Do, 3. September 2026");
        assert_eq!(month_name(2026, 9, de), "September 2026");
    }

    #[test]
    fn a_month_step_lands_on_a_day_the_month_has() {
        let end = days_from_civil(2026, 3, 31);
        assert_eq!(shift_months(end, -1), days_from_civil(2026, 2, 28));
        assert_eq!(
            shift_months(days_from_civil(2024, 3, 31), -1),
            days_from_civil(2024, 2, 29)
        );
        // `shift_months` across both year boundaries, and twelve at a time.
        assert_eq!(
            shift_months(days_from_civil(2026, 1, 15), -1),
            days_from_civil(2025, 12, 15)
        );
        assert_eq!(
            shift_months(days_from_civil(2026, 12, 15), 1),
            days_from_civil(2027, 1, 15)
        );
        assert_eq!(shift_months(end, 12), days_from_civil(2027, 3, 31));
        assert_eq!(shift_months(end, 0), end);
    }

    #[test]
    fn a_week_takes_its_number_from_the_year_holding_most_of_it() {
        let mon = WeekStart::Monday;
        let of = |y, m, d| week_of_year(days_from_civil(y, m, d), mon);
        // 2026 opens on a Thursday and the week across that New Year is
        // 2026's first; 2016 opens on a Friday and its own first days close
        // 2015.
        assert_eq!(of(2026, 1, 1), (2026, 1));
        assert_eq!(of(2025, 12, 29), (2026, 1));
        assert_eq!(of(2025, 12, 28), (2025, 52));
        assert_eq!(of(2016, 1, 1), (2015, 53));
        assert_eq!(of(2026, 9, 16), (2026, 38));
    }

    #[test]
    fn every_week_of_a_year_is_numbered_once_and_in_order() {
        for week in [WeekStart::Monday, WeekStart::Sunday] {
            let mut day = days_from_civil(2020, 1, 1);
            let mut seen = week_of_year(day, week);
            while day < days_from_civil(2030, 1, 1) {
                let now = week_of_year(day, week);
                assert!(now.1 >= 1 && now.1 <= 53, "{now:?} at {day}");
                // `stepped`: `now` holds for seven days, then steps by one or turns the year.
                let stepped = now == seen
                    || now == (seen.0, seen.1 + 1)
                    || (now.0 == seen.0 + 1 && now.1 == 1);
                assert!(stepped, "{seen:?} to {now:?} at {day}");
                seen = now;
                day += 1;
            }
        }
    }

    #[test]
    fn word_counts_shorten_by_magnitude() {
        assert_eq!(words(812), "812");
        assert_eq!(words(48_000), "48k");
        assert_eq!(words(1_200_000), "1.2M");
    }
}
