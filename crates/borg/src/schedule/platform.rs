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

/// Advisory capacity; Darwin has no Linux-style CPU IDs or per-job cgroups. The free memory is that of now.
#[cfg(target_os = "macos")]
pub(super) fn limits(policy: &Policy, _pid: u32) -> io::Result<Limits> {
    let cpu = u32::try_from(std::thread::available_parallelism()?.get()).map_err(|_| invalid("invalid Darwin CPU count"))?;
    if cpu > CpuSet::MAX {
        return Err(invalid("Darwin CPU count exceeds the scheduler mask"));
    }
    let mut bytes = [0; size_of::<u64>()];
    let value = sysctl(c"hw.memsize", &mut bytes)?.try_into().map_err(|_| invalid("invalid hw.memsize length"))?;
    KernelLimits { cpu, memory: u64::from_ne_bytes(value), available: available() }.apply((0..cpu).collect(), policy)
}

// SAFETY: as `<mach/mach_init.h>` declares it, in the system library that every program has. It takes nothing and returns
// a number. The libc crate has it too, but deprecated.
#[cfg(target_os = "macos")]
unsafe extern "C" {
    safe fn mach_host_self() -> libc::mach_port_t;
}

/// None if the system does not tell.
#[cfg(target_os = "macos")]
fn available() -> Option<u64> {
    // One port for the whole process: each call would count one more use of it.
    static HOST: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
    // SAFETY: a plain C struct of integers, all zeroes valid.
    let mut pages: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    let host = *HOST.get_or_init(mach_host_self);
    // SAFETY: the call writes at most `count` integers, the size of the struct.
    let result = unsafe { libc::host_statistics64(host, libc::HOST_VM_INFO64, (&raw mut pages).cast(), &raw mut count) };
    // SAFETY: sysconf only reads a constant of the system.
    let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
    let mut bytes = [0; size_of::<libc::c_int>()];
    let pressure = sysctl(c"kern.memorystatus_vm_pressure_level", &mut bytes).ok().and_then(|value| Some(libc::c_int::from_ne_bytes(value.try_into().ok()?)));
    (result == libc::KERN_SUCCESS).then(|| free_bytes((pages.free_count, pages.inactive_count), page, pressure))
}

/// What a new job can have without others being swapped out: free pages, among them those read ahead, and pages nobody used
/// lately, which the system compresses or drops. Nothing once the system itself says that memory is short.
#[cfg(any(test, target_os = "macos"))]
fn free_bytes((free, inactive): (u32, u32), page: u64, pressure: Option<i32>) -> u64 {
    /// Protocol: `kern.memorystatus_vm_pressure_level` is 1 for normal, 2 for a warning and 4 for critical.
    const NORMAL: i32 = 1;
    if pressure.is_some_and(|level| level > NORMAL) {
        return 0;
    }
    (u64::from(free) + u64::from(inactive)).saturating_mul(page)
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
        let status = if pid == 0 { std::fs::read("/proc/thread-self/status") } else { std::fs::read(format!("/proc/{pid}/status")) }?;
        let status = String::from_utf8_lossy(&status);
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

/// Gives one thread the CPUs `ids`. True if it had just those before.
#[cfg(target_os = "linux")]
pub(super) fn confine(thread: u32, ids: &CpuSet) -> io::Result<bool> {
    let before = affinity(thread)?;
    if before == *ids {
        return Ok(true);
    }
    match set_and_verify_affinity(thread, ids, &before)? {
        Backend::Affinity => Ok(false),
        _ => Err(ErrorKind::PermissionDenied.into()),
    }
}

/// How long the CPUs `ids` have been idle since boot, added up, in microseconds. Whoever used them otherwise.
#[cfg(target_os = "linux")]
pub(super) fn idle_us(ids: &CpuSet) -> io::Result<u64> {
    let ticks = idle_ticks(&std::fs::read_to_string("/proc/stat")?, ids).ok_or_else(|| invalid("invalid CPU times in /proc/stat"))?;
    Ok(ticks.saturating_mul(1_000_000) / clock_ticks()?)
}

/// Nobody can be lent anything here (leaf.rs `Manager`).
#[cfg(target_os = "macos")]
pub(super) fn idle_us(_ids: &CpuSet) -> io::Result<u64> {
    Err(ErrorKind::Unsupported.into())
}

/// None unless every one of `ids` is there. A CPU that waits for the disk is idle too.
#[cfg(target_os = "linux")]
fn idle_ticks(stat: &str, ids: &CpuSet) -> Option<u64> {
    let (mut idle, mut missing) = (0_u64, *ids);
    for line in stat.lines().take_while(|line| line.starts_with("cpu")) {
        let mut fields = line.strip_prefix("cpu")?.split(' ');
        // The first line sums up all of them, and has no number.
        if !fields.next()?.parse().is_ok_and(|id| missing.remove(id)) {
            continue;
        }
        // user, nice, system, idle, iowait
        let mut times = fields.skip(3).map_while(|n| n.parse::<u64>().ok());
        idle = idle.checked_add(times.next()?)?.checked_add(times.next()?)?;
    }
    missing.is_empty().then_some(idle)
}

#[cfg(target_os = "linux")]
fn clock_ticks() -> io::Result<u64> {
    // SAFETY: sysconf only reads a constant of the system.
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    u64::try_from(ticks).ok().filter(|&n| n > 0).ok_or_else(|| invalid("invalid kernel clock tick"))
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
pub(super) const UUID_LEN: usize = 36;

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

/// When this boot began, by the wall clock as it is set now.
pub(super) fn booted() -> io::Result<std::time::SystemTime> {
    let up = std::time::Duration::from_millis(now_ms()?);
    std::time::SystemTime::now().checked_sub(up).ok_or_else(|| invalid("the clock is before this boot"))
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

/// The machine's load over the last minute; None where the system does not say.
pub(super) fn load() -> Option<f64> {
    let mut loads = [0.0; 1];
    // SAFETY: `loads` is writable for the one sample asked for.
    let samples = unsafe { libc::getloadavg(loads.as_mut_ptr(), 1) };
    (samples == 1).then_some(loads[0])
}

/// The clock a process's start time (procs.rs `stat`) counts on, read once per view: Linux counts
/// scheduler ticks since boot, Darwin microseconds since the epoch.
#[derive(Clone, Copy, Debug)]
pub(super) struct BirthClock {
    now_ms: u64,
    per_second: u64,
}

impl BirthClock {
    #[cfg(target_os = "linux")]
    pub fn read() -> io::Result<Self> {
        Ok(Self { now_ms: now_ms()?, per_second: clock_ticks()? })
    }

    #[cfg(target_os = "macos")]
    pub fn read() -> io::Result<Self> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(io::Error::other)?;
        // Derived: procs.rs `stat` joins the kernel's seconds and microseconds.
        Ok(Self { now_ms: u64::try_from(now.as_millis()).map_err(io::Error::other)?, per_second: 1_000_000 })
    }

    /// Milliseconds since `birth`; zero for one ahead of a wall clock that was set back.
    pub fn since_ms(self, birth: u64) -> u64 {
        let born = u128::from(birth) * 1000 / u128::from(self.per_second.max(1));
        self.now_ms.saturating_sub(u64::try_from(born).unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "linux")]
    fn idle_time_is_that_of_every_cpu_asked_for_or_unknown() {
        let stat = "cpu  9 9 9 999 9 0 0\ncpu0 1 0 1 100 7 0 0\ncpu1 1 0 1 40 2 0 0\ncpu3 1 0 1 8 0 0 0\nintr 5\n";
        let idle = |ids: &[u32]| idle_ticks(stat, &ids.iter().copied().collect());
        assert_eq!((idle(&[0]), idle(&[0, 3]), idle(&[1, 3])), (Some(107), Some(115), Some(50)));
        assert_eq!(idle(&[0, 2]), None, "a CPU that is not there");
        assert_eq!(idle_ticks("cpu0 1 0 1 x 7\n", &[0].into_iter().collect()), None);
    }

    #[test]
    fn a_mac_has_its_free_and_its_unused_pages_unless_it_says_that_memory_is_short() {
        assert_eq!([None, Some(1), Some(2), Some(4)].map(|level| free_bytes((3, 5), 16384, level)), [8 * 16384, 8 * 16384, 0, 0]);
        assert_eq!(free_bytes((u32::MAX, u32::MAX), 16384, Some(1)), 2 * u64::from(u32::MAX) * 16384);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn this_mac_says_how_much_memory_is_free() {
        let limits = limits(&Policy::default(), 0).unwrap();
        assert!(limits.capacity.available_mib.unwrap() <= limits.capacity.memory_mib);
        assert!(available().unwrap() > 0 || sysctl(c"kern.memorystatus_vm_pressure_level", &mut [0; 4]).unwrap() != 1_i32.to_ne_bytes());
    }

    #[test]
    fn a_start_time_becomes_a_duration_in_either_unit() {
        let linux = BirthClock { now_ms: 3_600_000, per_second: 100 };
        assert_eq!(linux.since_ms(334_800), 252_000);
        assert_eq!(BirthClock { per_second: 1000, ..linux }.since_ms(3_348_000), 252_000);
        let darwin = BirthClock { now_ms: 1_798_000_252_000, per_second: 1_000_000 };
        assert_eq!(darwin.since_ms(1_798_000_000_000_000), 252_000);
        assert_eq!((darwin.since_ms(u64::MAX), linux.since_ms(u64::MAX)), (0, 0));
    }

    #[test]
    fn this_machines_clock_and_start_times_share_an_origin() {
        let mut child = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let birth = crate::procs::stat(child.id()).unwrap().2;
        std::thread::sleep(std::time::Duration::from_millis(300));
        let age = BirthClock::read().unwrap().since_ms(birth);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!((250..10_000).contains(&age), "{age} ms");
    }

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
