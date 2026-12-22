//! A job beneath the caller keeps its restrictions naturally. A sibling may only replace the
//! dedicated borg-origin subgroup when settings agree and no cgroup program restricts the move.

use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::fd::AsRawFd as _;

use super::{CpuSet, fd, platform};

/// Protocol: Linux `uapi/linux/bpf.h`, `bpf_cmd` and the effective (including inherited) query flag.
const BPF_PROG_QUERY: libc::c_int = 16;
/// Protocol: request only the count of programs that actually run at this cgroup.
const BPF_F_QUERY_EFFECTIVE: u32 = 1;
/// Protocol: `BPF_CGROUP_*` and `BPF_LSM_CGROUP` in Linux 6.18's enum `bpf_attach_type`. In particular
/// `BPF_CGROUP_DEVICE` (6) has **no** corresponding cgroupfs setting to compare between two groups.
const CGROUP_HOOKS: &[u32] = &[0, 1, 2, 3, 6, 8, 9, 10, 11, 12, 13, 14, 15, 18, 19, 20, 21, 22, 29, 30, 31, 32, 34, 43, 49, 50, 51, 52, 53];

/// Linux `bpf_attr.query`. No program IDs, handles or per-program flags are requested.
#[repr(C, align(8))]
#[derive(Default)]
struct AttachmentQuery {
    target_fd: libc::c_int,
    attach_type: u32,
    query_flags: u32,
    attach_flags: u32,
    prog_ids: u64,
    prog_cnt: u32,
    reserved: u32,
    prog_attach_flags: u64,
    link_ids: u64,
    link_attach_flags: u64,
    revision: u64,
}

fn count(dir: &File, attach_type: u32) -> Option<u32> {
    let mut query =
        AttachmentQuery { target_fd: dir.as_raw_fd(), attach_type, query_flags: BPF_F_QUERY_EFFECTIVE, prog_cnt: u32::MAX, ..AttachmentQuery::default() };
    // SAFETY: the descriptor is pinned. The initialized, aligned query is writable for its full
    // length and contains no user pointers. The kernel returns only flags, count and revision.
    let result = unsafe { libc::syscall(libc::SYS_bpf, BPF_PROG_QUERY, &raw mut query, size_of::<AttachmentQuery>()) };
    (result == 0).then_some(query.prog_cnt)
}

fn unrestricted(mut read: impl FnMut(u32) -> Option<u32>) -> bool {
    CGROUP_HOOKS.iter().all(|&kind| read(kind) == Some(0))
}

/// An unsupported hook, a denied query or a nonzero count cannot authorize lateral placement.
/// In particular, a normal unprivileged user delegation stays below its original group.
pub(super) fn clear(dir: &File) -> bool {
    unrestricted(|kind| count(dir, kind))
}

pub(super) fn domain(dir: &File, buffer: &mut String) -> bool {
    fd::read(dir, c"cgroup.type", buffer).is_ok() && buffer.trim_ascii() == "domain"
}

/// Evidence from the pristine comparison, used only during launch. The original settings
/// stay fixed; the candidate can differ by exactly the controls Borg intended to write.
pub(super) struct Policy {
    origin: Settings,
    candidate: Settings,
}

impl Policy {
    pub(super) fn pristine(origin: &File, candidate: &File, buffer: &mut String) -> io::Result<Self> {
        let candidate = Settings::read(candidate, buffer)?;
        let origin = Settings::read(origin, buffer)?;
        if candidate != origin {
            return Err(refused("origin settings differ from the fresh sibling"));
        }
        Ok(Self { origin, candidate })
    }

    pub(super) fn allow_controls(&mut self, cpus: Option<&CpuSet>, high: Option<u64>) -> bool {
        // A live memory control could later outgrow a finite origin threshold.
        if cpus.is_some_and(|ids| self.origin.cpus.is_none() || !self.origin.effective.is_some_and(|allowed| allowed.covers(ids)))
            || (high.is_some() && self.origin.high != Some(High::Max))
        {
            return false;
        }
        if let Some(ids) = cpus {
            self.candidate.cpus = Some(*ids);
            self.candidate.effective = Some(*ids);
        }
        if let Some(bytes) = high {
            self.candidate.high = Some(High::Bytes(bytes));
        }
        true
    }

    pub(super) fn matches(&self, origin: &File, candidate: &File, buffer: &mut String) -> bool {
        Settings::read(candidate, buffer).is_ok_and(|settings| settings == self.candidate)
            && Settings::read(origin, buffer).is_ok_and(|settings| settings == self.origin)
    }
}

#[derive(Default, PartialEq, Eq)]
struct Settings {
    fixed: [u8; blake3::OUT_LEN],
    cpus: Option<CpuSet>,
    effective: Option<CpuSet>,
    high: Option<High>,
    domain: bool,
}

impl Settings {
    fn read(dir: &File, buffer: &mut String) -> io::Result<Self> {
        let mut settings = Self::default();
        for entry in fd::entries(dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                return Err(refused("non-interface entry in sibling policy"));
            }
            let name = entry.file_name();
            match name.to_str().map(setting) {
                Some(Setting::Evidence) => {}
                Some(Setting::Comparable) => {
                    fd::read(dir, &fd::component(&name)?, buffer)?;
                    settings.record(name.as_encoded_bytes(), buffer.trim_ascii())?;
                }
                _ => return Err(refused("unknown interface in sibling policy")),
            }
        }
        if !settings.domain {
            return Err(refused("sibling policy requires a cgroup domain"));
        }
        Ok(settings)
    }

    fn record(&mut self, name: &[u8], value: &str) -> io::Result<()> {
        match name {
            b"cpuset.cpus" => self.cpus = Some(platform::parse_ids(value)?),
            b"cpuset.cpus.effective" => self.effective = Some(platform::parse_ids(value)?),
            b"memory.high" => self.high = Some(High::read(value)?),
            _ => self.record_fixed(name, value),
        }
        Ok(())
    }

    fn record_fixed(&mut self, name: &[u8], value: &str) {
        self.domain |= name == b"cgroup.type" && value == "domain";
        let mut hash = blake3::Hasher::new();
        hash.update(name).update(b"\0").update(value.as_bytes());
        // Directory iteration order is unspecified. Names are unique, so fold each name/value
        // digest once to fingerprint the fixed settings without collecting or sorting entries.
        for (total, byte) in self.fixed.iter_mut().zip(hash.finalize().as_bytes()) {
            *total ^= *byte;
        }
    }
}

#[derive(PartialEq, Eq)]
enum High {
    Max,
    Bytes(u64),
}

impl High {
    fn read(value: &str) -> io::Result<Self> {
        match value {
            "max" => Ok(Self::Max),
            _ => value.parse::<u64>().map(Self::Bytes).map_err(|_| refused("invalid sibling memory.high")),
        }
    }
}

/// Refuse unknown controls rather than assuming a sibling preserves their effect.
enum Setting {
    Comparable,
    Evidence,
    Unknown,
}

fn setting(name: &str) -> Setting {
    if comparable(name) {
        Setting::Comparable
    } else if evidence(name) {
        Setting::Evidence
    } else {
        hugetlb_setting(name)
    }
}

fn comparable(name: &str) -> bool {
    matches!(
        name,
        "cgroup.controllers"
            | "cgroup.type"
            | "cgroup.subtree_control"
            | "cgroup.max.depth"
            | "cgroup.max.descendants"
            | "cgroup.freeze"
            | "cgroup.pressure"
            | "cgroup.features"
            | "cpu.idle"
            | "cpu.max"
            | "cpu.max.burst"
            | "cpu.weight"
            | "cpu.weight.nice"
            | "cpu.uclamp.min"
            | "cpu.uclamp.max"
            | "cpuset.cpus"
            | "cpuset.cpus.effective"
            | "cpuset.cpus.exclusive"
            | "cpuset.cpus.exclusive.effective"
            | "cpuset.cpus.partition"
            | "cpuset.mems"
            | "cpuset.mems.effective"
            | "memory.min"
            | "memory.low"
            | "memory.high"
            | "memory.max"
            | "memory.oom.group"
            | "memory.swap.high"
            | "memory.swap.max"
            | "memory.zswap.max"
            | "memory.zswap.writeback"
            | "pids.max"
            | "io.weight"
            | "io.max"
            | "io.latency"
            | "io.prio.class"
            | "rdma.max"
            | "misc.max"
    )
}

fn evidence(name: &str) -> bool {
    matches!(
        name,
        "cgroup.procs"
            | "cgroup.threads"
            | "cgroup.events"
            | "cgroup.stat"
            | "cgroup.stat.local"
            | "cgroup.kill"
            | "cgroup.dying"
            | "cpu.stat"
            | "cpu.stat.local"
            | "cpu.pressure"
            | "memory.current"
            | "memory.peak"
            | "memory.events"
            | "memory.events.local"
            | "memory.stat"
            | "memory.numa_stat"
            | "memory.pressure"
            | "memory.reclaim"
            | "memory.swap.current"
            | "memory.swap.peak"
            | "memory.swap.events"
            | "memory.zswap.current"
            | "io.stat"
            | "io.pressure"
            | "irq.pressure"
            | "pids.current"
            | "pids.peak"
            | "pids.events"
            | "pids.events.local"
            | "rdma.current"
            | "misc.current"
            | "misc.peak"
            | "misc.events"
            | "misc.events.local"
    )
}

fn hugetlb_setting(name: &str) -> Setting {
    let Some((_, field)) = name.strip_prefix("hugetlb.").and_then(|name| name.split_once('.')) else { return Setting::Unknown };
    match field {
        "max" | "rsvd.max" => Setting::Comparable,
        "current" | "rsvd.current" | "numa_stat" | "events" | "events.local" => Setting::Evidence,
        _ => Setting::Unknown,
    }
}

pub(super) fn writer(dir: &File, name: &std::ffi::CStr) -> io::Result<Option<File>> {
    match fd::writer(dir, name) {
        Ok(file) => Ok(Some(file)),
        Err(err) if fd::unavailable(&err) => Ok(None),
        Err(err) => Err(err),
    }
}

pub(super) fn refused(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::WouldBlock, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_device_or_network_policy_or_an_unreadable_hook_prevents_a_sibling_move() {
        assert!(unrestricted(|_| Some(0)));
        for hook in [0, 6, 18, 43, 53] {
            for blocked in [Some(1), None] {
                assert!(!unrestricted(|kind| if kind == hook { blocked } else { Some(0) }));
            }
        }
    }
}
