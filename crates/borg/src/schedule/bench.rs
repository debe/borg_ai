//! Prepared real workloads for the out-of-crate bench. The timed closures perform no setup, and no I/O but
//! the journal's, which is all it does.

use std::io;

pub use super::overview::fixture;

/// The pure part of `admit`: fit arithmetic over the same queue, without the net.
pub fn select(rows: usize) -> impl FnMut() -> u64 {
    super::queue::bench_standing(rows)
}

pub fn admit(rows: usize) -> impl FnMut() -> u64 {
    super::queue::bench(rows)
}

pub fn estimate(samples: usize) -> impl FnMut() -> u64 {
    super::model::bench(samples)
}

/// The pure part of `estimate`.
pub fn measure(samples: usize) -> impl FnMut() -> u64 {
    super::model::bench_options(samples)
}

/// The pure part of `control`.
pub fn propose() -> impl FnMut() -> u64 {
    super::control::bench_proposals()
}

pub fn control() -> impl FnMut() -> u64 {
    super::control::bench()
}

pub fn io(disks: usize) -> impl FnMut() -> u64 {
    super::io::bench(disks)
}

/// One tick's bookkeeping of what a job uses.
pub fn gauge() -> impl FnMut() -> u64 {
    super::gauge::bench()
}

/// One more run in a full `usage.json`, from its bytes to its new bytes.
///
/// # Errors
/// The fixture could not be made.
pub fn usage() -> io::Result<impl FnMut() -> u64> {
    super::usage::bench()
}

/// The memory of one job from 20 runs of its command and 20 of its kind.
///
/// # Errors
/// The fixture could not be made.
pub fn sizing() -> io::Result<impl FnMut() -> u64> {
    super::sizing::bench()
}

/// The runs of two keys out of a full `usage.json`, from its bytes.
///
/// # Errors
/// The fixture could not be made.
pub fn evidence() -> io::Result<impl FnMut() -> u64> {
    super::usage::bench_evidence()
}

/// The next turn in a full `turns.json`, from its bytes to its new bytes.
///
/// # Errors
/// The fixture could not be made.
pub fn turn() -> io::Result<impl FnMut() -> u64> {
    super::turns::bench()
}

/// What sizing would have done to the memory of the jobs that `dir` remembers. Read-only, and counts only.
///
/// # Errors
/// A file is there and cannot be read.
pub fn replay(dir: &std::path::Path) -> io::Result<String> {
    super::replay::report(dir)
}

/// A finished job written down, after a month of others.
///
/// # Errors
/// The fixture could not be written.
pub fn journal_append() -> io::Result<impl FnMut() -> u64> {
    super::journal::bench::append()
}

/// The finished jobs read for the view: their file `changed` since the last frame, or not.
///
/// # Errors
/// The fixture could not be written.
pub fn journal_view(changed: bool) -> io::Result<impl FnMut() -> u64> {
    super::journal::bench::view(changed)
}

/// The page's overview as JSON: `jobs` in the queue, half of them running, and the sums of a busy month. The
/// `first` look reads the whole month, a later one only that nothing changed.
///
/// # Errors
/// The fixture could not be written.
pub fn overview(jobs: usize, first: bool) -> io::Result<impl FnMut() -> u64> {
    super::overview::fixture::bench(jobs, first)
}
