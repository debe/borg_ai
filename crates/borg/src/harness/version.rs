//! A harness CLI's release version (`2.1.163`), for the gates where a harness's behaviour changed at a
//! release: the minimum version a wiring entry needs (`borg install` and `borg doctor` compare it with
//! the probed CLI), and the version a session's transcript names (which shape a stop answer takes).
//!
//! A version is `major.minor` or `major.minor.patch`, decimal, optionally after a `v`; a missing patch is
//! 0. Anything else (a pre-release or build suffix, a fourth part, an empty part, a number past `u32`)
//! is not a version: unknown, which every gate (`meets`) reads as not meeting its minimum, so an
//! unknown CLI keeps the older behaviour.
//!
//! Cost: `Version::parse` is O(len) with no allocation; `Version::in_line` is O(len) over a line.

use std::fmt;

/// A release version; ordered by major, then minor, then patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

impl Version {
    #[must_use]
    pub(crate) const fn new(major: u32, minor: u32, patch: u32) -> Version {
        Version { major, minor, patch }
    }

    /// `s` as a version (the module's grammar), else None.
    #[must_use]
    pub(crate) fn parse(s: &str) -> Option<Version> {
        let mut parts = s.strip_prefix('v').unwrap_or(s).split('.');
        let mut next = || parts.next().map(number);
        let (major, minor) = (next()??, next()??);
        let patch = next().unwrap_or(Some(0))?;
        match next() {
            None => Some(Version { major, minor, patch }),
            Some(_) => None,
        }
    }

    /// The first word of a CLI's `--version` line that is a version: `2.1.350 (Claude Code)`,
    /// `omp 19.7.0`, `opencode v2.5.1`. Brackets and a trailing comma around a word are not part of it.
    #[must_use]
    pub(crate) fn in_line(line: &str) -> Option<Version> {
        line.split_whitespace().find_map(|w| Version::parse(w.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ','))))
    }
}

/// One part: decimal digits only, within `u32`.
fn number(p: &str) -> Option<u32> {
    if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    p.parse().ok()
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Whether a CLI at version `have` gets a behaviour that needs `since`: always without a minimum, never
/// when the version is unknown and there is one, else `have >= since`. The one comparison every
/// version gate makes (an install entry's minimum, a stop answer's shape).
#[must_use]
pub(crate) fn meets(have: Option<Version>, since: Option<Version>) -> bool {
    match (have, since) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(h), Some(s)) => h >= s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_parses_from_two_or_three_decimal_parts_and_nothing_else() {
        assert_eq!(Version::parse("2.1.163"), Some(Version::new(2, 1, 163)));
        assert_eq!(Version::parse("v19.7.0"), Some(Version::new(19, 7, 0)));
        assert_eq!(Version::parse("2.4"), Some(Version::new(2, 4, 0)));
        assert_eq!(Version::parse("02.1.0"), Some(Version::new(2, 1, 0)));
        for bad in [
            "",
            "2",
            "v",
            "2.",
            ".1",
            "2..1",
            "2.1.163.1",
            "2.1.163-beta.1",
            "2.1.163+build",
            "2.1.x",
            " 2.1.0",
            "-2.1.0",
            "+2.1.0",
            "V2.1.0",
            "4294967296.0.0",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn versions_order_by_their_parts_as_numbers() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("2.1.163") > v("2.1.162") && v("2.1.163") < v("2.1.350"));
        assert!(v("2.10.0") > v("2.9.99") && v("10.0.0") > v("9.99.99"));
        assert_eq!(v("2.4"), v("2.4.0"));
        assert_eq!(v("2.1.152").to_string(), "2.1.152");
    }

    #[test]
    fn a_cli_version_line_names_its_version() {
        assert_eq!(Version::in_line("2.1.350 (Claude Code)"), Some(Version::new(2, 1, 350)));
        assert_eq!(Version::in_line("omp 19.7.0"), Some(Version::new(19, 7, 0)));
        assert_eq!(Version::in_line("opencode v2.5.1\n"), Some(Version::new(2, 5, 1)));
        assert_eq!(Version::in_line("codex-cli (0.153.2)"), Some(Version::new(0, 153, 2)));
        assert_eq!(Version::in_line("0.0.0-dev-202612 (nightly)"), None, "a pre-release is unknown");
        assert_eq!(Version::in_line("command not found"), None);
        assert_eq!(Version::in_line(""), None);
    }

    #[test]
    fn a_gate_is_met_only_by_a_known_version_at_or_past_its_minimum() {
        let since = Some(Version::new(2, 1, 152));
        assert!(meets(Some(Version::new(2, 1, 152)), since));
        assert!(meets(Some(Version::new(2, 1, 350)), since));
        assert!(!meets(Some(Version::new(2, 1, 150)), since));
        assert!(!meets(None, since), "an unknown version keeps the older behaviour");
        assert!(meets(None, None) && meets(Some(Version::new(0, 0, 1)), None), "no minimum: always");
    }
}
