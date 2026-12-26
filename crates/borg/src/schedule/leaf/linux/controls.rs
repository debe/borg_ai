//! Parse only cgroup evidence we can verify; a missing field is not an idle interval.

use std::ffi::CStr;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::FileExt as _;

use crate::schedule::platform::{self, MIB};
use crate::schedule::{Counters, CpuSet, report};

use super::{Reading, delegation, fd};

/// Protocol: Linux 6.16 added the `memory.high` `O_NONBLOCK` synchronous-reclaim bypass.
/// See <https://lists.openwall.net/linux-kernel/2025/05/31/360>.
const NONBLOCK_MEMORY_HIGH: (u32, u32) = (6, 16);
/// Derived: 25% safe-return margin is 5/4 of observed resident memory.
const MEMORY_MARGIN: (u128, u128) = (5, 4);

pub(super) fn initial_memory(dir: &File, mib: u64, buffer: &mut String) -> io::Result<bool> {
    let Some(file) = delegation::writer(dir, c"memory.high")? else { return Ok(false) };
    if !fs::read_to_string("/proc/sys/kernel/osrelease").is_ok_and(|release| nonblocking(&release)) {
        report(format_args!("live memory.high requires Linux 6.16 or newer; retaining accounting only"));
        return Ok(false);
    }
    let bytes = memory_bytes(mib)?;
    write_value(&file, bytes, buffer)?;
    if scalar(dir, c"memory.high", buffer) != Some(bytes) {
        return Err(invalid("memory.high did not retain the initial grant"));
    }
    Ok(true)
}

fn nonblocking(release: &str) -> bool {
    let mut parts = release.trim_ascii().split(['.', '-']);
    let version = parts.next().and_then(|major| major.parse().ok()).zip(parts.next().and_then(|minor| minor.parse().ok()));
    version.is_some_and(|version| version >= NONBLOCK_MEMORY_HIGH)
}

pub(super) fn memory_bytes(mib: u64) -> io::Result<u64> {
    mib.checked_mul(MIB).filter(|&bytes| bytes > 0).ok_or_else(|| invalid("memory.high grant cannot be expressed in bytes"))
}

pub(super) fn initial_cpus(dir: &File, ids: &CpuSet, buffer: &mut String) -> io::Result<bool> {
    let Some(file) = delegation::writer(dir, c"cpuset.cpus")? else { return Ok(false) };
    write_cpus(&file, ids, buffer)?;
    if !cpus_match(dir, ids, buffer) {
        return Err(invalid("cpuset did not retain the initial grant"));
    }
    Ok(true)
}

pub(super) fn cpus_match(dir: &File, ids: &CpuSet, buffer: &mut String) -> bool {
    check_masks(dir, buffer, |actual| actual == *ids)
}

pub(super) fn check_masks(dir: &File, buffer: &mut String, mut matches: impl FnMut(CpuSet) -> bool) -> bool {
    [c"cpuset.cpus", c"cpuset.cpus.effective"]
        .into_iter()
        .all(|name| fd::read(dir, name, buffer).is_ok() && platform::parse_ids(buffer).is_ok_and(&mut matches))
}

pub(super) fn check_cpus(ids: &CpuSet, inherited: CpuSet) -> io::Result<()> {
    if !ids.is_empty() && ids.difference(&inherited).is_empty() { Ok(()) } else { Err(invalid("inherited affinity no longer allows the granted CPU IDs")) }
}

pub(super) fn write_cpus(file: &File, ids: &CpuSet, buffer: &mut String) -> io::Result<()> {
    buffer.clear();
    for id in ids.iter() {
        if !buffer.is_empty() {
            buffer.push(',');
        }
        write!(buffer, "{id}").map_err(io::Error::other)?;
    }
    fd::write(file, buffer)
}

pub(super) fn write_value(file: &File, value: u64, buffer: &mut String) -> io::Result<()> {
    buffer.clear();
    write!(buffer, "{value}").map_err(io::Error::other)?;
    fd::write(file, buffer)
}

pub(super) fn scalar(dir: &File, name: &CStr, buffer: &mut String) -> Option<u64> {
    fd::read(dir, name, buffer).ok()?;
    unsigned(buffer.trim_ascii())
}

fn unsigned(word: &str) -> Option<u64> {
    word.bytes().all(|b| b.is_ascii_digit()).then(|| word.parse().ok()).flatten()
}

pub(super) fn field(buffer: &str, name: &str) -> Option<u64> {
    let mut entries = buffer.lines().filter_map(|line| {
        let mut words = line.split_ascii_whitespace();
        (words.next()? == name).then(|| {
            let value = unsigned(words.next()?)?;
            words.next().is_none().then_some(value)
        })
    });
    let value = entries.next().flatten()?;
    entries.next().is_none().then_some(value)
}

pub(super) fn pressure(dir: &File, name: &CStr, buffer: &mut String) -> Option<u64> {
    fd::read(dir, name, buffer).ok()?;
    let mut lines = buffer.lines().map(str::split_ascii_whitespace).filter_map(|mut row| (row.next()? == "some").then_some(row));
    let row = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    let mut totals = row.filter_map(|word| word.strip_prefix("total="));
    let value = unsigned(totals.next()?)?;
    totals.next().is_none().then_some(value)
}

pub(super) fn sample(dir: &File, buffer: &mut String) -> Counters {
    let current_bytes = scalar(dir, c"memory.current", buffer);
    let peak_bytes = scalar(dir, c"memory.peak", buffer);
    let limit = scalar(dir, c"memory.high", buffer);
    let (high, tree_high, oom) = events(dir, buffer);
    let high_bytes = limit.filter(|limit| scalar(dir, c"memory.high", buffer) == Some(*limit));
    let memory_some_us = pressure(dir, c"memory.pressure", buffer);
    let cpu_usage_us = fd::read(dir, c"cpu.stat", buffer).ok().and_then(|()| field(buffer, "usage_usec"));
    let cpu_some_us = pressure(dir, c"cpu.pressure", buffer);
    Counters { current_bytes, peak_bytes, high_bytes, high, tree_high, oom, memory_some_us, cpu_usage_us, cpu_some_us, interval_peak_bytes: None }
}

fn events(dir: &File, buffer: &mut String) -> (Option<u64>, Option<u64>, Option<u64>) {
    // memory.events normally includes descendants. Their own throttles are not evidence
    // that this leaf's threshold fired. Never substitute the aggregate for a missing local.
    let local = fd::read(dir, c"memory.events.local", buffer).ok().and_then(|()| field(buffer, "high"));
    if fd::read(dir, c"memory.events", buffer).is_err() {
        return (local, None, None);
    }
    // An ancestor or system OOM counts its victim here even if the leaf never hit its own max.
    // All consumers ask only whether the counter advanced. One incident can increment both.
    let oom = field(buffer, "oom").zip(field(buffer, "oom_kill")).and_then(|(oom, killed)| oom.checked_add(killed));
    (local, field(buffer, "high"), oom)
}

/// Linux 6.18's `peak_write` resets the local watermark shared by all resettable readers. Read
/// before resetting even if another descriptor could be opened. A fresh, never-written descriptor
/// still sees the lifetime peak for history. Only jobs with a memory loan need a local watermark.
pub(super) struct Peaks(File);

impl Peaks {
    pub(super) fn open(dir: &File) -> io::Result<Self> {
        fd::peak(dir).map(Self)
    }

    pub(super) fn roll(&mut self) -> Option<u64> {
        self.read(true)
    }

    fn read(&self, reset: bool) -> Option<u64> {
        // Two adjacent syscalls, not an atomic exchange. Also check usage at both ends of the
        // interval and re-read the running peak without a reset immediately before a return.
        let mut bytes = [0; 32]; // Buffer: one decimal u64 and newline.
        let n = self.0.read_at(&mut bytes, 0).ok()?;
        if reset && self.0.write_at(b"1", 0).ok()? != 1 {
            return None;
        }
        unsigned(std::str::from_utf8(bytes[..n].strip_suffix(b"\n")?).ok()?)
    }
}

fn unchanged_events(dir: &File, last: &Counters, buffer: &mut String) -> bool {
    let (high, tree_high, oom) = events(dir, buffer);
    high.is_some() && high == last.high && tree_high.is_some() && tree_high == last.tree_high && oom.is_some() && oom == last.oom
}

pub(super) fn memory_return(dir: &File, target_bytes: u64, last: Reading<'_>, peaks: Option<&Peaks>, buffer: &mut String) -> bool {
    let (last, sampled) = last;
    let span = sampled.elapsed();
    let fresh_pressure = pressure(dir, c"memory.pressure", buffer);
    if !crate::schedule::control::Window::memory_quiet(last.memory_some_us, fresh_pressure, span) || !unchanged_events(dir, last, buffer) {
        return false;
    }
    let current = scalar(dir, c"memory.current", buffer);
    let peak = peaks.and_then(|p| p.read(false)).or_else(|| scalar(dir, c"memory.peak", buffer));
    current.zip(peak).is_some_and(|(now, peak)| u128::from(now.max(peak)) * MEMORY_MARGIN.0 <= u128::from(target_bytes) * MEMORY_MARGIN.1)
}

pub(super) fn useful(dir: &File, buffer: &mut String) -> bool {
    sample(dir, buffer) != Counters::default() || fd::read(dir, c"io.stat", buffer).is_ok() || pressure(dir, c"io.pressure", buffer).is_some()
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_memory_requires_nonblocking_reclaim_support() {
        assert!(!nonblocking("6.15.12-generic"));
        assert!(!nonblocking("unknown"));
        assert!(nonblocking("6.16.0"));
        assert!(nonblocking("7.1.0-generic"));
    }
}
