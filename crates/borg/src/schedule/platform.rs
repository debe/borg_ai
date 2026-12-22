//! Read current inherited resources and the boot clock. The only mutation is placement of the gated child.

use std::io::{self, ErrorKind};

use super::{Backend, Capacity, CpuSet, Limits};
use crate::evolution::Policy;

#[cfg(target_os = "linux")]
mod cgroups;
#[cfg(target_os = "linux")]
pub(super) use cgroups::Comparison;

/// Derived: bytes per MiB, the scheduler's memory unit.
pub(super) const MIB: u64 = 1024 * 1024;
/// Baseline: leave one fifth of effective memory outside the pool unless an explicit cap replaces headroom.
const MEMORY_RESERVE_DIVISOR: u64 = 5;
/// Baseline: leave one CPU lane outside the pool by default, where possible.
const CPU_RESERVE: u32 = 1;

struct KernelLimits {
    cpu: u32,
    memory: u64,
    available: Option<u64>,
}

impl KernelLimits {
    fn apply(&self, allowed: CpuSet, policy: &Policy) -> io::Result<Limits> {
        if self.cpu == 0 || allowed.is_empty() || self.memory < MIB {
            return Err(invalid("no positive effective scheduler capacity"));
        }
        let budget = |width: u32| policy.max_cpu.map_or_else(|| width.saturating_sub(CPU_RESERVE).max(1), |cap| cap.get().min(width));
        let cpu = budget(self.cpu.min(allowed.len()));
        let headroom = if policy.max_memory_mib.is_some() { 0 } else { self.memory.div_ceil(MEMORY_RESERVE_DIVISOR).min(self.memory - MIB) };
        let effective_mib = (self.memory - headroom) / MIB;
        let memory_mib = policy.max_memory_mib.map_or(effective_mib, |cap| cap.get().min(effective_mib));
        // Available bytes already account for kernel usage. Reservations apply to the total pool separately.
        let available_mib = self.available.map(|free| (free.saturating_sub(headroom) / MIB).min(memory_mib));
        Ok(Limits { allowed, shared_cpu: budget(self.cpu), capacity: Capacity { cpu, memory_mib, available_mib }, private: None })
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

/// Read one supervisor's online affinity and ancestor limits. PID zero selects this process;
/// a resize caller must not substitute its own restrictions for those of the job's owner.
#[cfg(target_os = "linux")]
pub(super) fn limits(policy: &Policy, pid: u32) -> io::Result<Limits> {
    let (caps, allowed) = inherited(pid)?;
    caps.apply(allowed, policy)
}

#[cfg(target_os = "linux")]
fn inherited(pid: u32) -> io::Result<(KernelLimits, CpuSet)> {
    let online = online()?;
    let allowed = online.intersection(&inherited_affinity(pid)?);
    let caps = cgroups::effective(online.len(), cgroups::current(pid)?.as_ref(), &std::fs::read_to_string("/proc/meminfo")?)?;
    Ok((caps, allowed))
}

/// Project the same policy over the inherited pool and the target's private hard quotas.
/// A cpuset loan must not use the child's already narrowed affinity as its upper bound.
#[cfg(target_os = "linux")]
pub(super) fn job_limits(policy: &Policy, pid: u32, buffer: &mut String, read: impl FnMut(&'static str, &mut String) -> io::Result<()>) -> io::Result<Limits> {
    let (mut caps, allowed) = inherited(pid)?;
    let mut limits = caps.apply(allowed, policy)?;
    cgroups::constrain_leaf(&mut caps, true, buffer, read)?;
    limits.private = Some(caps.apply(allowed, policy)?.capacity);
    Ok(limits)
}

/// Advisory capacity; Darwin has no Linux-style CPU IDs or per-job cgroups.
#[cfg(target_os = "macos")]
pub(super) fn limits(policy: &Policy, _pid: u32) -> io::Result<Limits> {
    let cpu = u32::try_from(std::thread::available_parallelism()?.get()).map_err(|_| invalid("invalid Darwin CPU count"))?;
    if cpu > CpuSet::MAX {
        return Err(invalid("Darwin CPU count exceeds the scheduler mask"));
    }
    let mut bytes = [0; size_of::<u64>()];
    let value = sysctl(c"hw.memsize", &mut bytes)?.try_into().map_err(|_| invalid("invalid hw.memsize length"))?;
    KernelLimits { cpu, memory: u64::from_ne_bytes(value), available: None }.apply((0..cpu).collect(), policy)
}

/// Mount and projected cgroup path in our namespace. PID zero selects the caller.
#[cfg(target_os = "linux")]
pub(super) fn cgroup(pid: u32) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    cgroups::current(pid).ok().flatten().map(|location| location.paths)
}

/// Parse a kernel CPU list. Empty is meaningful for `cpuset.cpus` (inherit the parent).
#[cfg(target_os = "linux")]
pub(super) fn parse_ids(text: &str) -> io::Result<CpuSet> {
    let mut ids = CpuSet::default();
    let text = text.trim_ascii();
    if text.is_empty() {
        return Ok(ids);
    }
    for item in text.split(',') {
        let (first, last) = if let Some((lo, hi)) = item.split_once('-') {
            (parse_cpu(lo)?, parse_cpu(hi)?)
        } else {
            let cpu = parse_cpu(item)?;
            (cpu, cpu)
        };
        if first > last || (first..=last).any(|cpu| !ids.insert(cpu)) {
            return Err(invalid("reversed or overlapping CPU ranges"));
        }
    }
    Ok(ids)
}

#[cfg(target_os = "linux")]
fn parse_cpu(text: &str) -> io::Result<u32> {
    let error = || invalid("invalid CPU ID or ID exceeds the scheduler mask");
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(error());
    }
    let id = text.parse::<u32>().map_err(|_| error())?;
    if id >= CpuSet::MAX { Err(error()) } else { Ok(id) }
}

/// The CPU IDs the kernel currently considers online, not a contiguous count.
#[cfg(target_os = "linux")]
pub(super) fn online() -> io::Result<CpuSet> {
    parse_ids(&std::fs::read_to_string("/sys/devices/system/cpu/online")?)
}

#[cfg(target_os = "linux")]
fn native_mask() -> libc::cpu_set_t {
    // SAFETY: cpu_set_t is an integer bit set; all zeroes are the valid empty mask.
    unsafe { std::mem::zeroed() }
}

/// Read the kernel's effective affinity mask; pid zero selects the calling thread.
#[cfg(target_os = "linux")]
pub(super) fn affinity(pid: u32) -> io::Result<CpuSet> {
    let pid = libc::pid_t::try_from(pid).map_err(|_| invalid("invalid affinity PID"))?;
    let mut mask = native_mask();
    // SAFETY: `mask` is writable for exactly the supplied size. pid has been checked.
    if unsafe { libc::sched_getaffinity(pid, size_of::<libc::cpu_set_t>(), &raw mut mask) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((0..CpuSet::MAX)
        // SAFETY: every CPU ID is inside libc's 1024-bit mask.
        .filter(|&cpu| unsafe { libc::CPU_ISSET(cpu as usize, &mask) })
        .collect())
}

#[cfg(target_os = "linux")]
fn affinity_unavailable(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENOSYS | libc::EPERM | libc::EACCES))
}

#[cfg(target_os = "linux")]
fn inherited_affinity(pid: u32) -> io::Result<CpuSet> {
    affinity(pid).or_else(|error| {
        if !affinity_unavailable(&error) {
            return Err(error);
        }
        let status = if pid == 0 { std::fs::read_to_string("/proc/thread-self/status") } else { std::fs::read_to_string(format!("/proc/{pid}/status")) }?;
        let list = status.lines().find_map(|line| line.strip_prefix("Cpus_allowed_list:")).ok_or(error)?;
        parse_ids(list)
    })
}

/// Apply initial placement only to the caller's gated child, then verify the exact effective mask.
/// Darwin reports advisory placement and does not change affinity.
pub(super) fn pin(pid: u32, ids: &CpuSet) -> io::Result<Backend> {
    if pid == 0 || ids.is_empty() {
        return Err(io::Error::new(ErrorKind::InvalidInput, "placement needs a child PID and a nonempty CPU mask"));
    }
    #[cfg(target_os = "linux")]
    {
        pin_linux(pid, ids)
    }
    #[cfg(target_os = "macos")]
    {
        Ok(Backend::Advisory)
    }
}

#[cfg(target_os = "linux")]
fn pin_linux(pid: u32, ids: &CpuSet) -> io::Result<Backend> {
    let before = match affinity(pid) {
        Err(error) if affinity_unavailable(&error) => return Ok(Backend::Advisory),
        result => result?,
    };
    if !ids.difference(&before).is_empty() {
        return Err(invalid("child affinity no longer permits the granted CPU IDs"));
    }
    set_and_verify_affinity(pid, ids, &before)
}

#[cfg(target_os = "linux")]
fn set_and_verify_affinity(pid: u32, ids: &CpuSet, before: &CpuSet) -> io::Result<Backend> {
    let mut mask = native_mask();
    for cpu in ids.iter() {
        // SAFETY: CpuSet only contains IDs inside libc's 1024-bit mask.
        unsafe { libc::CPU_SET(cpu as usize, &mut mask) };
    }
    let native_pid = libc::pid_t::try_from(pid).map_err(|_| invalid("invalid affinity PID"))?;
    // SAFETY: the live gated child owns `native_pid`; `mask` is readable for exactly the supplied size.
    if unsafe { libc::sched_setaffinity(native_pid, size_of::<libc::cpu_set_t>(), &raw const mask) } != 0 {
        let error = io::Error::last_os_error();
        return if affinity_unavailable(&error) && affinity(pid)? == *before { Ok(Backend::Advisory) } else { Err(error) };
    }
    if affinity(pid)? != *ids {
        return Err(invalid("child affinity did not match the granted CPU IDs"));
    }
    Ok(Backend::Affinity)
}

/// Boot identity used to distinguish persisted leases from records left by a previous boot.
pub(super) fn boot_id() -> io::Result<String> {
    #[cfg(target_os = "linux")]
    {
        boot_uuid(&std::fs::read_to_string("/proc/sys/kernel/random/boot_id")?)
    }
    #[cfg(target_os = "macos")]
    {
        let mut bytes = [0; UUID_LEN + 1];
        let value = std::ffi::CStr::from_bytes_with_nul(sysctl(c"kern.bootsessionuuid", &mut bytes)?).map_err(|_| invalid("invalid kern.bootsessionuuid"))?;
        boot_uuid(value.to_str().map_err(|_| invalid("invalid kern.bootsessionuuid"))?)
    }
}

#[cfg(target_os = "macos")]
fn sysctl<'a>(name: &std::ffi::CStr, bytes: &'a mut [u8]) -> io::Result<&'a [u8]> {
    let mut size = bytes.len();
    // SAFETY: `name` is NUL terminated, `bytes` is writable for `size` bytes, and the null new-value pointer requests no writes to the sysctl itself.
    let result = unsafe { libc::sysctlbyname(name.as_ptr(), bytes.as_mut_ptr().cast(), &raw mut size, std::ptr::null_mut(), 0) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    bytes.get(..size).ok_or_else(|| invalid("invalid sysctl result length"))
}

/// Protocol: boot UUIDs are canonical 36-character hex strings, including hyphens.
const UUID_LEN: usize = 36;

fn valid_boot_uuid(text: &str) -> bool {
    let valid_char = |(i, b): (usize, u8)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() };
    text.len() == UUID_LEN && text.bytes().enumerate().all(valid_char) && text.bytes().any(|b| b.is_ascii_hexdigit() && b != b'0')
}

/// The kernel source is normalized at ingress; a persisted value must already be canonical.
pub(super) fn canonical_boot_uuid(text: &str) -> bool {
    valid_boot_uuid(text) && !text.bytes().any(|b| b.is_ascii_uppercase())
}

fn boot_uuid(text: &str) -> io::Result<String> {
    let text = text.trim_ascii();
    if !valid_boot_uuid(text) {
        return Err(invalid("invalid kernel boot UUID"));
    }
    Ok(text.to_ascii_lowercase())
}

/// Milliseconds on a shared monotonic clock that includes suspend. Never substitute wall time or
/// a sentinel: either could make a persisted deadline appear expired or never elapse.
pub(super) fn now_ms() -> io::Result<u64> {
    #[cfg(target_os = "linux")]
    let clock = libc::CLOCK_BOOTTIME;
    #[cfg(target_os = "macos")]
    let clock = libc::CLOCK_MONOTONIC_RAW; // Darwin's suspend-inclusive mach_continuous_time clock.
    let mut stamp = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: stamp is writable and the provided clock ID is the platform's suspend-inclusive clock.
    if unsafe { libc::clock_gettime(clock, &raw mut stamp) } != 0 {
        return Err(io::Error::last_os_error());
    }
    stamp_ms(stamp)
}

fn stamp_ms(stamp: libc::timespec) -> io::Result<u64> {
    let error = || invalid("invalid kernel boot clock value");
    let seconds = u64::try_from(stamp.tv_sec).map_err(|_| error())?;
    let nanos = u32::try_from(stamp.tv_nsec).map_err(|_| error())?;
    // Derived: one billion nanoseconds constitute one second; timespec stores the subsecond remainder.
    if nanos >= 1_000_000_000 {
        return Err(error());
    }
    u64::try_from(std::time::Duration::new(seconds, nanos).as_millis()).map_err(|_| error())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_submitters_affinity_is_not_charged_against_a_private_mask() {
        use crate::schedule::{Demand, Phase, Row, queue};
        let kernel = KernelLimits { cpu: 8, memory: 1024 * MIB, available: None };
        let policy = Policy { max_cpu: std::num::NonZeroU32::new(2), ..Policy::default() };
        let limits = kernel.apply([5].into_iter().collect(), &policy).unwrap();
        assert_eq!((limits.capacity.cpu, limits.shared_cpu), (1, 2));
        let request = Demand { cpu: 1, memory_mib: 32 };
        let running = |ticket, id| {
            let mut row = Row { ticket, request, phase: Phase::Running, allowed: [id].into_iter().collect(), ..Row::default() };
            row.grant(row.allowed);
            row
        };
        let waiting = || Row { ticket: 3, allowed: limits.allowed, request, ..Row::default() };
        let select = |rows: &[Row]| queue::select(rows, |_| Some(limits), 0);
        assert_eq!(select(&[running(1, 2), waiting()]), queue::Selection::Winner { ticket: 3, ids: limits.allowed });
        assert_eq!(select(&[running(1, 5), waiting()]), queue::Selection::Wait);
        assert_eq!(select(&[running(1, 2), running(2, 4), waiting()]), queue::Selection::Wait);
    }

    #[test]
    fn malformed_boot_identity_never_authorizes_a_new_boot() {
        assert_eq!(boot_uuid("36F83995-C500-4156-9E2D-849C3CE8DDA1\n").unwrap(), "36f83995-c500-4156-9e2d-849c3ce8dda1");
        for malformed in ["", "00000000-0000-0000-0000-000000000000", "36f83995-c500-4156-9e2d-849c3ce8ddag", "36f83995-c500-4156-9e2d-849c3ce8dda1\nextra"] {
            assert!(boot_uuid(malformed).is_err(), "{malformed:?}");
        }
    }

    #[test]
    fn boot_clock_preserves_milliseconds_and_rejects_bad_timespecs() {
        assert_eq!(stamp_ms(libc::timespec { tv_sec: 12, tv_nsec: 345_678_901 }).unwrap(), 12_345);
        for stamp in
            [libc::timespec { tv_sec: -1, tv_nsec: 0 }, libc::timespec { tv_sec: 1, tv_nsec: -1 }, libc::timespec { tv_sec: 1, tv_nsec: 1_000_000_000 }]
        {
            assert!(stamp_ms(stamp).is_err());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn cpu_lists_keep_sparse_ids_and_reject_invalid_masks() {
        let online = parse_ids("0-3,6,9-10,1023\n").unwrap();
        let inherited = parse_ids("2-4,9,15,1023").unwrap();
        assert_eq!(online.intersection(&inherited).iter().collect::<Vec<_>>(), [2, 3, 9, 1023]);
        for malformed in ["0-1024", "3-2", "0,0", "0-3,2-4", "0,", "1-2-3", "-1", "+1", "1, 2"] {
            assert!(parse_ids(malformed).is_err(), "{malformed:?}");
        }
    }
}
