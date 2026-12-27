//! Waiting and recovery deliberately use different evidence: only an unreaped child owned by this
//! process is a safe signal target. Persisted PIDs are only read, never signalled.

use std::io;

use super::Process;

struct State {
    birth: u64,
    group: u32,
    live: bool,
}

pub(in crate::schedule) fn identity(pid: u32) -> io::Result<Process> {
    let birth = crate::procs::stat(pid).map(|(_, _, birth)| birth).or_else(|| probe(pid).map(|s| s.birth));
    Ok(Process { pid, birth: birth.ok_or_else(|| io::Error::other("could not read schedule child identity"))? })
}

impl Process {
    pub(in crate::schedule) fn alive(self) -> bool {
        probe(self.pid).map_or_else(|| os_pid(self.pid).is_some_and(exists), |s| s.birth == self.birth && s.live)
    }

    pub(in crate::schedule) fn group_alive(self) -> bool {
        let Some(pid) = os_pid(self.pid) else { return false };
        if let Some(state) = probe(self.pid) {
            // A numeric PID cannot be reused while a group still holds that PID as its PGID.
            if state.birth != self.birth {
                return false;
            }
            if state.live {
                return true;
            }
        }
        exists(-pid) && scan_group(self.pid, None, members).unwrap_or(true)
    }
}

fn os_pid(pid: u32) -> Option<libc::pid_t> {
    libc::pid_t::try_from(pid).ok().filter(|&n| n > 0)
}

fn exists(pid: libc::pid_t) -> bool {
    // SAFETY: signal 0 does not deliver a signal. A denial is not proof of death.
    (unsafe { libc::kill(pid, 0) == 0 }) || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

#[cfg(not(target_os = "macos"))]
fn probe(pid: u32) -> Option<State> {
    use std::io::Read as _;
    // Buffer: /proc stat has fixed numeric fields and a short kernel comm; no heap buffer per PID.
    let mut bytes = [0; 1024];
    let n = std::fs::File::open(format!("/proc/{pid}/stat")).ok()?.read(&mut bytes).ok()?;
    parse_stat(&bytes[..n])
}

#[cfg(not(target_os = "macos"))]
fn stat_fields(bytes: &[u8]) -> Option<impl Iterator<Item = &str>> {
    // The command name can contain spaces, closing parentheses and non-UTF-8 bytes.
    let end = bytes.iter().rposition(|&b| b == b')')?;
    Some(std::str::from_utf8(bytes.get(end + 1..)?).ok()?.split_ascii_whitespace())
}

#[cfg(not(target_os = "macos"))]
fn parse_stat(bytes: &[u8]) -> Option<State> {
    let mut fields = stat_fields(bytes)?;
    let state = fields.next()?;
    let group = fields.nth(1)?.parse().ok()?;
    let threads: u32 = fields.nth(14)?.parse().ok()?;
    let birth = fields.nth(1)?.parse().ok()?;
    // A zombie thread-group leader can still have other threads running.
    Some(State { birth, group, live: !matches!(state, "Z" | "X" | "x") || threads > 1 })
}

#[cfg(not(target_os = "macos"))]
fn group_pid(entry: io::Result<std::fs::DirEntry>, group: u32) -> io::Result<Option<u32>> {
    let Some(pid) = entry?.file_name().to_str().and_then(|name| name.parse().ok()) else { return Ok(None) };
    let Some(native) = os_pid(pid) else { return Ok(None) };
    // SAFETY: getpgid only reads kernel state. Avoid opening stat for unrelated processes.
    let actual_group = unsafe { libc::getpgid(native) };
    if actual_group >= 0 {
        return Ok((u32::try_from(actual_group) == Ok(group)).then_some(pid));
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) { Ok(None) } else { Err(error) }
}

#[cfg(target_os = "linux")]
fn members(group: u32) -> Option<Vec<libc::pid_t>> {
    let mut pids = Vec::new();
    for entry in std::fs::read_dir("/proc").ok()? {
        if let Some(pid) = group_pid(entry, group).ok()? {
            pids.push(os_pid(pid)?);
        }
    }
    pids.sort_unstable();
    Some(pids)
}

#[cfg(target_os = "macos")]
fn probe(pid: u32) -> Option<State> {
    let size = libc::c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: all-zero is valid for this plain C struct.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    // SAFETY: proc_pidinfo fills at most `size` bytes of the struct; arg 1 includes zombies.
    let n = unsafe { libc::proc_pidinfo(os_pid(pid)?, libc::PROC_PIDTBSDINFO, 1, (&raw mut info).cast(), size) };
    (n == size).then_some(State {
        birth: info.pbi_start_tvsec.saturating_mul(1_000_000).saturating_add(info.pbi_start_tvusec),
        group: info.pbi_pgid,
        live: info.pbi_status != libc::SZOMB,
    })
}

fn inert(pid: libc::pid_t, group: u32, guard: Option<u32>) -> bool {
    let Ok(pid) = u32::try_from(pid) else { return false };
    Some(pid) == guard || probe(pid).is_some_and(|s| s.group == group && !s.live)
}

/// Even after a leader disappears, unknown membership is not a release. A worker can fork a
/// successor between enumeration and the zombie check. Require a stable second enumeration
/// *after* all listed workers have become incapable of forking. Only the supervisor may exclude
/// its own unreaped watchdog; recovery readers count every live member.
fn scan_group(group: u32, guard: Option<u32>, mut list: impl FnMut(u32) -> Option<Vec<libc::pid_t>>) -> Option<bool> {
    let before = list(group)?;
    if before.is_empty() {
        return Some(exists(-os_pid(group)?));
    }
    if !before.iter().all(|&pid| inert(pid, group, guard)) {
        return Some(true);
    }
    Some(list(group)? != before)
}

#[cfg(target_os = "macos")]
fn members(group: u32) -> Option<Vec<libc::pid_t>> {
    // Wire: Darwin's <sys/proc_info.h> selector for a process-group snapshot, including zombies.
    const PROC_PGRP_ONLY: libc::c_uint = 2;
    // Capacity hint: typical command groups fit without resizing the buffer.
    let mut pids = vec![0; 32];
    loop {
        let bytes = libc::c_int::try_from(size_of_val(pids.as_slice())).ok()?;
        // SAFETY: libproc writes at most `bytes` bytes of pid_t values to the allocated buffer.
        let n = unsafe { libc::proc_listpids(PROC_PGRP_ONLY, group, pids.as_mut_ptr().cast(), bytes) };
        if n < bytes {
            let count = usize::try_from(n).ok()? / size_of::<libc::pid_t>();
            pids.truncate(count);
            pids.sort_unstable();
            return Some(pids);
        }
        let len = pids.len();
        pids.try_reserve_exact(len).ok()?;
        pids.resize(len.checked_mul(2)?, 0);
    }
}

pub(super) fn subreaper() -> bool {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: the prctl operation takes only a flag. Orphans of the CLI's child tree are
        // reparented here, so a vanished leader does not hide a still-running descendant.
        unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) == 0 }
    }
    #[cfg(not(target_os = "linux"))]
    false
}

pub(super) fn live_children(group: u32, guard: Option<u32>, subreaper: bool) -> bool {
    // On Linux the single-threaded subreaper has adopted the leader's orphans before WEXITED.
    // Of the group we reap nothing during supervision, and nothing else while this looks. If only our two known
    // children remain, no intervening fork can be hidden by a reap and we can avoid walking every process on the host.
    if subreaper
        && let Some(watch) = guard
        && only_children(group, watch)
    {
        return false;
    }
    scan_group(group, guard, members).unwrap_or(true)
}

/// Whether a process of the group still runs its program. One that is unknown counts.
pub(super) fn working(group: u32, guard: Option<u32>) -> bool {
    let inert = |pid: libc::pid_t| inert(pid, group, guard) || u32::try_from(pid).is_ok_and(exiting);
    members(group).is_none_or(|pids| !pids.into_iter().all(inert))
}

/// Whether every thread of `pid` is on its way out of the kernel. It takes a process out of its cgroup before it
/// makes a zombie of it.
#[cfg(target_os = "linux")]
fn exiting(pid: u32) -> bool {
    match std::fs::read_dir(format!("/proc/{pid}/task")) {
        Ok(threads) => leaving(threads.flatten().map(|thread| std::fs::read(thread.path().join("stat")))),
        Err(e) => gone(&e),
    }
}

/// Every thread, by its `stat`. One that vanished meanwhile has left.
#[cfg(target_os = "linux")]
fn leaving(mut threads: impl Iterator<Item = io::Result<Vec<u8>>>) -> bool {
    /// Wire: `PF_EXITING` of the kernel's `sched.h`, in the flags of `/proc/<pid>/stat`.
    const EXITING: u64 = 4;
    // State, parent, group, session, terminal, its group, and then the flags.
    let flags = |bytes: &[u8]| stat_fields(bytes)?.nth(6)?.parse::<u64>().ok();
    threads.all(|stat| match stat {
        Ok(bytes) => flags(&bytes).is_some_and(|flags| flags & EXITING != 0),
        Err(e) => gone(&e),
    })
}

#[cfg(target_os = "linux")]
fn gone(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ESRCH)
}

#[cfg(not(target_os = "linux"))]
fn exiting(_: u32) -> bool {
    false
}

/// The children of this single-threaded process, also those that ended.
const CHILDREN: &str = "/proc/thread-self/children";

fn only_children(leader: u32, watch: u32) -> bool {
    let Ok(text) = std::fs::read_to_string(CHILDREN) else { return false };
    let mut children = text.split_ascii_whitespace().map(str::parse::<u32>);
    match (children.next(), children.next(), children.next()) {
        (Some(Ok(a)), Some(Ok(b)), None) => (a, b) == (leader, watch) || (a, b) == (watch, leader),
        _ => false,
    }
}

pub(super) fn exit_status(pid: libc::pid_t) -> io::Result<Option<i32>> {
    let id = u32::try_from(pid).map_err(|_| io::Error::other("invalid schedule child PID"))?;
    let info = wait_info(libc::P_PID, id, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT)?;
    // SAFETY: the waitid siginfo union, zeroed when no child event was returned.
    let pid = unsafe { info.si_pid() };
    if pid == 0 {
        return Ok(None);
    }
    // SAFETY: WEXITED returned a nonzero PID and filled the child-status variant.
    let status = unsafe { info.si_status() };
    Ok(Some(if info.si_code == libc::CLD_EXITED { status } else { 128 + status }))
}

fn wait_info(kind: libc::idtype_t, id: libc::id_t, flags: libc::c_int) -> io::Result<libc::siginfo_t> {
    loop {
        // SAFETY: all-zero is valid, including on platforms that leave it untouched on WNOHANG.
        let mut info = unsafe { std::mem::zeroed::<libc::siginfo_t>() };
        // SAFETY: waitid writes only to the initialized, correctly sized struct.
        if unsafe { libc::waitid(kind, id, &raw mut info, flags) } == 0 {
            return Ok(info);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(super) fn reap(pid: libc::pid_t) -> io::Result<libc::rusage> {
    loop {
        let mut usage = std::mem::MaybeUninit::uninit();
        // SAFETY: wait4 receives an owned child PID, no status output and a sized output struct.
        if unsafe { libc::wait4(pid, std::ptr::null_mut(), 0, usage.as_mut_ptr()) } == pid {
            // SAFETY: wait4 filled usage when it returned the waited-for PID.
            return Ok(unsafe { usage.assume_init() });
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(super) fn reap_orphans(group: libc::pid_t) {
    // SAFETY: waitpid only reaps our own adopted children. Does not wait for daemonized jobs.
    while unsafe { libc::waitpid(-group, std::ptr::null_mut(), libc::WNOHANG) } > 0 {}
}

/// Reaps the adopted children that ended outside the group of `leader`. The watchdog never leaves that group. The
/// leader can, and its status and usage are still to be read.
pub(super) fn reap_strays(leader: libc::pid_t) {
    let text = std::fs::read_to_string(CHILDREN).unwrap_or_default();
    for pid in text.split_ascii_whitespace().filter_map(|pid| pid.parse::<libc::pid_t>().ok()).filter(|&pid| pid != leader) {
        // SAFETY: both only take integers and a null output. The number is that of an unreaped child of this
        // process, so nobody else has it.
        unsafe {
            if libc::getpgid(pid) != leader {
                libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG);
            }
        }
    }
}

pub(super) fn cpu_ms(usage: &libc::rusage) -> Option<u64> {
    let us = |t: libc::timeval| Some(u64::try_from(t.tv_sec).ok()?.saturating_mul(1_000_000).saturating_add(u64::try_from(t.tv_usec).ok()?));
    Some(us(usage.ru_utime)?.saturating_add(us(usage.ru_stime)?) / 1000)
}

pub(super) fn peak_mib(usage: &libc::rusage) -> Option<u64> {
    // Native units for ru_maxrss: Darwin bytes, Linux KiB. Neither reports aggregate tree peak.
    let rss = u64::try_from(usage.ru_maxrss).ok().filter(|&rss| rss != 0)?;
    Some(rss.div_ceil(if cfg!(target_os = "macos") { 1024 * 1024 } else { 1024 }))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn stat_parses_non_utf8_names_without_discarding_live_threads() {
        let line = b"45 (non-\xff ) comm) Z 44 45 45 0 -1 0 0 0 0 0 0 0 0 0 20 0 2 0 913 4096\n";
        let state = parse_stat(line).unwrap();
        assert_eq!((state.group, state.birth, state.live), (45, 913, true));
        let mut dead = line.to_vec();
        let threads = dead.windows(8).position(|w| w == b" 2 0 913").unwrap() + 1;
        dead[threads] = b'1';
        assert!(!parse_stat(&dead).unwrap().live);
    }

    #[test]
    fn a_zombie_is_not_a_live_owner_or_a_live_group() {
        use std::os::unix::process::CommandExt as _;
        use std::time::{Duration, Instant};

        let mut child = std::process::Command::new("/usr/bin/true").process_group(0).spawn().unwrap();
        let saved = identity(child.id()).unwrap();
        let pid = os_pid(saved.pid).unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        let mut zombie = false;
        while Instant::now() < until {
            if exit_status(pid).unwrap().is_some() {
                zombie = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let (owner_live, group_live) = (saved.alive(), saved.group_alive());
        child.wait().unwrap();
        assert!(zombie);
        assert!(!owner_live);
        assert!(!group_live);
    }

    #[test]
    fn a_fork_between_enumeration_and_zombie_observation_retains_the_group() {
        use std::io::Write as _;
        use std::os::unix::process::CommandExt as _;
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};

        let mut leader = Command::new("/bin/sh")
            .args(["-c", "read -r go; exec 3<&0; cat <&3 & exit 0"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = os_pid(leader.id()).unwrap();
        let mut launch = true;
        let visible = scan_group(leader.id(), None, |group| {
            let snapshot = members(group)?;
            if std::mem::take(&mut launch) {
                assert_eq!(snapshot, [pid]);
                leader.stdin.as_mut().unwrap().write_all(b"go\n").unwrap();
                let until = Instant::now() + Duration::from_secs(2);
                while exit_status(pid).unwrap().is_none() {
                    assert!(Instant::now() < until);
                    std::thread::yield_now();
                }
            }
            Some(snapshot)
        });
        drop(leader.stdin.take());
        leader.wait().unwrap();
        assert_eq!(visible, Some(true), "the successor was not in the initial enumeration");
    }

    #[test]
    fn a_reused_pid_does_not_count_as_the_saved_owner_or_group() {
        let mut current = identity(std::process::id()).unwrap();
        assert!(current.alive());
        current.birth ^= 1;
        assert!(!current.alive());
        assert!(!current.group_alive());
    }

    /// The kernel marks a thread long before it is a zombie, and keeps the mark there.
    #[test]
    fn who_is_about_to_end_runs_no_program_any_more() {
        use std::os::unix::process::CommandExt as _;
        use std::process::{Command, Stdio};

        assert!(!exiting(std::process::id()));
        let mut child = Command::new("cat").process_group(0).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let pid = child.id();
        assert!(!exiting(pid) && working(pid, None));
        drop(child.stdin.take());
        // SAFETY: waitid writes one siginfo to a valid place, and WNOWAIT leaves the zombie to `child`.
        assert_eq!(unsafe { libc::waitid(libc::P_PID, pid, &mut std::mem::zeroed(), libc::WEXITED | libc::WNOWAIT) }, 0);
        assert!(exiting(pid) && !working(pid, None));
        child.wait().unwrap();
        assert!(exiting(pid), "and one that is gone does not either");
    }

    /// Some threads of a program end while others go on.
    #[test]
    fn one_running_thread_is_a_program_that_runs() {
        let thread = |flags: u64| Ok(format!("45 (a) b) R 1 45 45 0 -1 {flags} 0 0 0\n").into_bytes());
        let ended = || Err(io::Error::from_raw_os_error(libc::ESRCH));
        assert!(leaving([thread(0x40_0044), ended()].into_iter()));
        for running in [thread(0x40_0040), Ok(b"45 (a".to_vec()), Err(io::ErrorKind::PermissionDenied.into())] {
            assert!(!leaving([thread(0x40_0044), running, ended()].into_iter()));
        }
    }
}
