//! The processes of a job's tree, whatever process group or session they moved to.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, ErrorKind, Read as _, Write as _};
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;

use super::{fd, path};
use crate::schedule::{CpuSet, platform};

/// Protocol: a cgroup directory has two links of its own and one more for each group in it.
const OWN_LINKS: u64 = 2;

/// Calls `visit` for every process in `dir` and in the groups below it, as the kernel lists them one group
/// after the other: one that moves or forks meanwhile may be missed. O(processes of the job), and without
/// groups of its own no allocation once `buffer` is large enough.
pub(super) fn each(dir: &File, buffer: &mut String, mut visit: impl FnMut(u32)) -> io::Result<()> {
    let mut below = Vec::new();
    list(dir, buffer, &mut visit, &mut below)?;
    while let Some(group) = below.pop() {
        match list(&group, buffer, &mut visit, &mut below) {
            Err(e) if !gone(&e) => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

fn list(dir: &File, buffer: &mut String, visit: &mut impl FnMut(u32), below: &mut Vec<File>) -> io::Result<()> {
    match fd::read(dir, c"cgroup.procs", buffer) {
        Ok(()) => buffer.lines().filter_map(|line| line.parse().ok()).for_each(visit),
        // A threaded group: the group above it lists its processes.
        Err(e) if e.raw_os_error() == Some(libc::EOPNOTSUPP) => {}
        Err(e) => return Err(e),
    }
    if dir.metadata()?.nlink() > OWN_LINKS { groups(dir, below) } else { Ok(()) }
}

/// Opens the groups directly in `dir`.
fn groups(dir: &File, below: &mut Vec<File>) -> io::Result<()> {
    for entry in fd::entries(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        match fd::directory(dir, &fd::component(&entry.file_name())?) {
            Ok(group) => below.push(group),
            Err(e) if gone(&e) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The job may remove its own groups at any time.
fn gone(error: &io::Error) -> bool {
    error.kind() == ErrorKind::NotFound || error.raw_os_error() == Some(libc::ENODEV)
}

/// Sends `signal` to `pid` if it is in the tree of `dir` and outside the process group `group`.
pub(super) fn ask(dir: &File, pid: u32, group: libc::pid_t, signal: libc::c_int) {
    let Ok(native) = libc::pid_t::try_from(pid) else { return };
    let Some(process) = pin(native) else { return };
    // Looked at only now: a number that another process took over since the listing is not signalled.
    // SAFETY: getpgid only reads kernel state.
    if unsafe { libc::getpgid(native) } == group || !path::contains_pid(dir, pid, true) {
        return;
    }
    let none = std::ptr::null::<libc::siginfo_t>();
    // SAFETY: the descriptor is open and names one process for good; no siginfo and no flags are passed.
    // A process that ended meanwhile needs no signal, so the result says nothing.
    unsafe { libc::syscall(libc::SYS_pidfd_send_signal, process.as_raw_fd(), signal, none, 0) };
}

/// Gives every thread of `pid` the CPUs `ids`. False if one had others until now or is gone: it may have started a
/// process that has them still.
pub(super) fn confine(pid: u32, ids: &CpuSet) -> io::Result<bool> {
    let ended = |e: &io::Error| gone(e) || e.raw_os_error() == Some(libc::ESRCH);
    let mut held = true;
    let threads = match std::fs::read_dir(format!("/proc/{pid}/task")) {
        Err(e) if ended(&e) => return Ok(false),
        threads => threads?,
    };
    for thread in threads {
        let placed = thread.and_then(|thread| {
            let number = thread.file_name().to_str().and_then(|name| name.parse().ok());
            platform::confine(number.ok_or(ErrorKind::InvalidData)?, ids)
        });
        match placed {
            Err(e) if ended(&e) => held = false,
            placed => held &= placed?,
        }
    }
    Ok(held)
}

/// A handle that stays with this process. Every kernel that can kill a job's group has them.
fn pin(pid: libc::pid_t) -> Option<OwnedFd> {
    // SAFETY: pidfd_open takes a number and flags, and only returns a new descriptor.
    let raw = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    let raw = libc::c_int::try_from(raw).ok().filter(|&fd| fd >= 0)?;
    // SAFETY: pidfd_open returned a new descriptor owned by nobody else.
    Some(unsafe { OwnedFd::from_raw_fd(raw) })
}

/// What `pid` holds in memory, pages it shares with others included: 0 once it is gone.
pub(super) fn resident_bytes(pid: u32) -> Option<u64> {
    let mut buffer = [0; PROC_BYTES];
    match of_process(pid, "statm", &mut buffer) {
        Ok(text) => text.split_ascii_whitespace().nth(1)?.parse::<u64>().ok()?.checked_mul(page_bytes()?),
        Err(e) if gone(&e) || e.raw_os_error() == Some(libc::ESRCH) => Some(0),
        Err(_) => None,
    }
}

/// Whether `pid` runs a program that lets a daemon do its work.
pub(super) fn is_client(pid: u32) -> bool {
    let mut buffer = [0; PROC_BYTES];
    of_process(pid, "comm", &mut buffer).is_ok_and(|name| crate::schedule::daemon::client(name.trim_end()))
}

/// Buffer: "/proc/<u32>/statm", then seven decimal numbers.
const PROC_BYTES: usize = 160;

/// A short file of `/proc/<pid>`, without an allocation.
fn of_process<'a>(pid: u32, name: &str, bytes: &'a mut [u8; PROC_BYTES]) -> io::Result<&'a str> {
    let mut rest = bytes.as_mut_slice();
    write!(rest, "/proc/{pid}/{name}")?;
    let left = rest.len();
    let length = bytes.len() - left;
    let mut file = File::open(OsStr::from_bytes(&bytes[..length]))?;
    let length = file.read(bytes)?;
    std::str::from_utf8(&bytes[..length]).map_err(|e| io::Error::new(ErrorKind::InvalidData, e))
}

fn page_bytes() -> Option<u64> {
    // SAFETY: sysconf only reads a constant of the running system.
    u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()
}
