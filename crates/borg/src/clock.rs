//! Wall-clock units and formats, each defined once: a day, the civil calendar, how long ago.
//!
//! The calendar is borg-trace's (it parses transcript stamps with it), re-exported here so that
//! every crate on top of borg reaches the one routine. The web page (borg-web ui, its own wasm
//! workspace) has its own copy in ui/src/util.rs.

pub use borg_trace::{civil_from_days, days_from_civil};

/// A day in milliseconds. Derived: 24 h of 60 min of 60 s of 1000 ms, a unit, not a choice. Every
/// "a day" or "a week" in borg is a multiple of it.
pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// The wall clock of this machine at `ms`, in the time zone the process started with. None for a time the
/// system's calendar cannot hold.
pub(crate) fn local(ms: i64) -> Option<libc::tm> {
    let t = libc::time_t::try_from(ms.div_euclid(1000)).ok()?;
    // SAFETY: `libc::tm` holds only integers and a `*const c_char` (`tm_zone`), so all-zero bytes are a
    // valid value (null pointer, zero fields).
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers come from live, correctly typed locals that outlive the call;
    // `localtime_r` is the reentrant variant and writes only into `tm`.
    let known = !unsafe { libc::localtime_r(&raw const t, &raw mut tm) }.is_null();
    known.then_some(tm)
}

/// The day `ms` falls on by this machine's calendar, as days since 1970-01-01. The system knows when
/// the clocks change, so a day of 23 or 25 hours is still one day. In UTC where [`local`] has no answer.
#[must_use]
pub fn local_day(ms: i64) -> i64 {
    local(ms).map_or_else(|| ms.div_euclid(DAY_MS), |tm| days_from_civil(i64::from(tm.tm_year) + 1900, i64::from(tm.tm_mon) + 1, i64::from(tm.tm_mday)))
}

/// How long ago something was, from its age in ms, in at most 6 characters for an age under 100
/// days: `45s`, `12m`, `3h05m` under a day, `2d` from a day on. A negative age (a sender's clock
/// ahead of this one) is `0s`.
pub fn ago(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    let day = DAY_MS / 1000;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        _ if s < day => format!("{}h{:02}m", s / 3600, (s % 3600) / 60),
        _ => format!("{}d", s / day),
    }
}

/// How long something has lasted so far, to the second under an hour, in at most 6 characters under 100
/// days: `42s`, `4m12s`, `3h05m`, `2d03h`.
#[must_use]
pub fn lasting(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        3600..86_400 => format!("{}h{:02}m", s / 3600, s % 3600 / 60),
        _ => format!("{}d{:02}h", s / 86_400, s % 86_400 / 3600),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_day_is_a_day() {
        assert_eq!(DAY_MS, 86_400_000);
    }

    #[test]
    fn an_age_reads_in_its_largest_unit() {
        assert_eq!(ago(-5_000), "0s");
        assert_eq!(ago(59_999), "59s");
        assert_eq!(ago(60_000), "1m");
        assert_eq!(ago(3_599_999), "59m");
        assert_eq!(ago(3_600_000), "1h00m");
        assert_eq!(ago(3 * 3_600_000 + 5 * 60_000 + 59_000), "3h05m");
        assert_eq!(ago(DAY_MS - 1), "23h59m");
        assert_eq!(ago(DAY_MS), "1d");
        assert_eq!(ago(7 * DAY_MS - 1), "6d");
        assert!(ago(99 * DAY_MS).len() <= 6 && ago(DAY_MS - 1).len() <= 6, "fits a 6-wide column");
    }

    #[test]
    fn a_duration_keeps_its_seconds_for_an_hour() {
        let at = |s: u64| lasting(s * 1000 + 999);
        assert_eq!([at(0), at(59), at(60), at(252), at(3599)], ["0s", "59s", "1m00s", "4m12s", "59m59s"]);
        assert_eq!([at(3600), at(86_399), at(86_400), at(99 * 86_400 + 86_399)], ["1h00m", "23h59m", "1d00h", "99d23h"]);
    }

    /// The rules of central Europe, as POSIX writes them: no time zone files are needed.
    const ZONE: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

    /// Whether this process has the clock of central Europe. The zone belongs to a whole process, so elsewhere
    /// the test `name` runs, and must pass, once more in one of its own.
    pub(crate) fn in_central_europe(name: &str) -> bool {
        if std::env::var_os("TZ").is_some_and(|zone| zone == ZONE) {
            return true;
        }
        let me = std::env::current_exe().unwrap();
        let out = std::process::Command::new(me).args(["--exact", name]).env("TZ", ZONE).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("1 passed"), "{said}");
        false
    }

    #[test]
    fn a_local_day_has_23_to_25_hours() {
        if !in_central_europe("clock::tests::a_local_day_has_23_to_25_hours") {
            return;
        }
        let hour = 3_600_000;
        let utc = |y, m, d, h| days_from_civil(y, m, d) * DAY_MS + h * hour;
        for (from, hours, (m, d)) in [(utc(2027, 3, 27, 23), 23, (3, 28)), (utc(2027, 10, 30, 22), 25, (10, 31)), (utc(2027, 7, 1, 22), 24, (7, 2))] {
            let day = days_from_civil(2027, m, d);
            let end = from + hours * hour;
            assert_eq!([from - 1, from, end - 1, end].map(local_day), [day - 1, day, day, day + 1], "{m}-{d}");
        }
        assert_eq!(local_day(-1), 0, "one in the morning of 1970-01-01");
    }

    #[test]
    fn a_time_past_the_calendar_still_has_a_day() {
        assert!(local_day(i64::MAX).abs_diff(i64::MAX / DAY_MS) <= 1);
    }

    #[test]
    fn the_calendar_is_reachable_here() {
        assert_eq!(civil_from_days(days_from_civil(2026, 10, 28)), (2026, 10, 28));
    }
}
