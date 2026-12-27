//! The processes of a job's tree, whatever process group or session they moved to.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, ErrorKind, Read as _, Write as _};
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::time::Instant;

use super::{fd, path};
use crate::schedule::leaf::Share;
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

/// Baseline: shared memory that is less than one part in this many of the sum is not looked at closely.
const CLOSER: u64 = 20;

/// What processes hold in memory together, in KiB.
#[derive(Default)]
pub(super) struct Resident {
    /// Memory of their own.
    own: u64,
    /// Files, of the process that has most of them: the others mostly have the same, and the kernel can drop them.
    files: u64,
    /// Shared memory, by process. It may be the same in each, as in a database server, or another in each, as the
    /// heap of a JVM with ZGC. Older ones have it at several addresses, and the kernel counts each here.
    shared: Vec<(u32, u64)>,
    text: Vec<u8>,
}

impl Resident {
    /// Adds `pid`, or nothing if it is gone. None if it cannot be seen.
    pub(super) fn add(&mut self, pid: u32) -> Option<()> {
        if !self.read(pid, "status")? {
            return Some(());
        }
        // One that ended and nobody waited for has no such lines.
        let [own, files, shared] = ["RssAnon:", "RssFile:", "RssShmem:"].map(|name| kib(&self.text, name).unwrap_or(0));
        self.count(pid, own, files, shared);
        Some(())
    }

    fn count(&mut self, pid: u32, own: u64, files: u64, shared: u64) {
        self.own = self.own.saturating_add(own);
        self.files = self.files.max(files);
        if shared > 0 {
            self.shared.push((pid, shared));
        }
    }

    /// The sum in bytes. How much of the shared memory is really there is looked up when `share` allows.
    pub(super) fn bytes(mut self, share: &mut Share) -> u64 {
        let shared = self.shared.iter().fold(0_u64, |sum, &(_, kib)| sum.saturating_add(kib));
        let rest = self.own.saturating_add(self.files);
        let matters = shared > rest.saturating_add(shared) / CLOSER;
        let began = Instant::now();
        if matters && share.due(began, shared) {
            let (there, counted) = self.there();
            share.learn(there, counted, began, Instant::now());
        }
        let shared = if matters { share.of(shared) } else { shared };
        rest.saturating_add(shared).saturating_mul(1024)
    }

    /// The shared memory with each page divided by how often it is mapped, for which the kernel walks the page tables.
    /// Where it does not say, all that the process has: too large a need only wastes memory. The second number is what
    /// was counted for the same processes, without those that ended meanwhile.
    fn there(&mut self) -> (u64, u64) {
        let shared = std::mem::take(&mut self.shared);
        shared.iter().fold((0, 0), |(there, counted): (u64, u64), &(pid, all)| {
            let part = match self.read(pid, "smaps_rollup") {
                Some(true) => kib(&self.text, "Pss_Shmem:").unwrap_or(all),
                Some(false) => return (there, counted),
                None => all,
            };
            (there.saturating_add(part.min(all)), counted.saturating_add(all))
        })
    }

    /// Reads a file of `pid`. False if it is gone, None if it cannot be read.
    fn read(&mut self, pid: u32, name: &str) -> Option<bool> {
        self.text.clear();
        match File::open(format!("/proc/{pid}/{name}")).and_then(|mut file| file.read_to_end(&mut self.text)) {
            Ok(_) => Some(true),
            Err(e) if gone(&e) || e.raw_os_error() == Some(libc::ESRCH) => Some(false),
            Err(_) => None,
        }
    }
}

/// The number of the line `name` of a file of `/proc`, in KiB. Another line may have a program's name, in any bytes.
fn kib(text: &[u8], name: &str) -> Option<u64> {
    let line = text.split(|&byte| byte == b'\n').find_map(|line| line.strip_prefix(name.as_bytes()))?;
    std::str::from_utf8(line).ok()?.split_ascii_whitespace().next()?.parse().ok()
}

/// Whether `pid` runs a program that lets a daemon do its work.
pub(super) fn is_client(pid: u32) -> bool {
    let mut buffer = [0; PROC_BYTES];
    of_process(pid, "comm", &mut buffer).is_ok_and(|name| crate::schedule::daemon::client(name.trim_end()))
}

/// Buffer: "/proc/<u32>/comm", then a name of at most 16 bytes.
const PROC_BYTES: usize = 64;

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

#[cfg(test)]
mod tests {
    use std::process::{Child, Command, Stdio};

    use super::*;

    const GIB: u64 = 1024 * 1024;
    /// Its presence makes [`shared_memory_of_other_processes_is_all_counted`] such a process.
    const HOLDER: &str = "BORG_TEST_HOLDS_SHARED";
    const HELD: usize = 32 << 20;

    fn of(processes: &[(u64, u64, u64)]) -> Resident {
        let mut all = Resident::default();
        for &(own, files, shared) in processes {
            // No process can have this number.
            all.count(4_194_305, own, files, shared);
        }
        all
    }

    fn known(there: u64, sum: u64) -> Share {
        let (mut share, now) = (Share::default(), Instant::now());
        share.learn(there, sum, now, now + std::time::Duration::from_secs(60));
        share
    }

    #[test]
    fn files_count_once_and_what_is_their_own_for_each() {
        assert_eq!(of(&[(100, 600, 0), (50, 600, 0), (6, 4, 0)]).bytes(&mut Share::default()), 756 * 1024);
    }

    #[test]
    fn shared_memory_counts_as_often_as_it_is_there() {
        let two = || of(&[(GIB, 0, 4 * GIB), (GIB, 0, 4 * GIB)]);
        assert_eq!(two().bytes(&mut known(8 * GIB, 8 * GIB)), 10 * GIB * 1024, "another in each");
        assert_eq!(two().bytes(&mut known(4 * GIB, 8 * GIB)), 6 * GIB * 1024, "the same in each");
        assert_eq!(of(&[(GIB, 0, 3 * GIB)]).bytes(&mut known(GIB, 3 * GIB)), 2 * GIB * 1024, "at three addresses in one");
        let mut unasked = Share::default();
        assert_eq!(of(&[(4 * GIB, 0, 100), (GIB, 0, 100)]).bytes(&mut unasked), (5 * GIB + 200) * 1024);
        assert!(unasked.part.is_none(), "too little to matter");
    }

    /// One loads the memory, then many workers map it: what the one taught says nothing about them.
    #[test]
    fn a_job_that_changed_is_looked_at_again_at_once() {
        let (share, now) = (known(4 * GIB, 8 * GIB), Instant::now());
        assert!(!share.due(now, 8 * GIB) && !share.due(now, 10 * GIB) && !share.due(now, 6 * GIB));
        assert!(share.due(now, 11 * GIB) && share.due(now, 5 * GIB));
        assert!(share.due(now + std::time::Duration::from_secs(60 * 52), 8 * GIB), "after its rest too");
        assert_eq!(share.of(10 * GIB), 5 * GIB);
    }

    fn holder() -> Child {
        let module = module_path!().split_once("::").unwrap().1;
        let name = format!("{module}::shared_memory_of_other_processes_is_all_counted");
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", &name, "--nocapture"]).env(HOLDER, "1").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap()
    }

    fn hold() {
        // SAFETY: a new anonymous mapping, checked before it is written. It ends with the process.
        unsafe {
            let at = libc::mmap(std::ptr::null_mut(), HELD, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED | libc::MAP_ANONYMOUS, -1, 0);
            assert_ne!(at, libc::MAP_FAILED);
            libc::memset(at, 1, HELD);
        }
        println!("held");
        io::stdin().read_to_end(&mut Vec::new()).unwrap();
    }

    #[test]
    fn shared_memory_of_other_processes_is_all_counted() {
        if std::env::var_os(HOLDER).is_some() {
            return hold();
        }
        let mut two = [holder(), holder()];
        for child in &mut two {
            let mut said = Vec::new();
            let out = child.stdout.as_mut().unwrap();
            while !said.ends_with(b"held\n") {
                let mut byte = [0];
                out.read_exact(&mut byte).unwrap();
                said.push(byte[0]);
            }
        }
        let mut all = Resident::default();
        for child in &two {
            all.add(child.id()).unwrap();
        }
        all.shared.push((4_194_305, 7));
        let (there, sum) = all.there();
        for mut child in two {
            drop(child.stdin.take());
            // The end of its output would find nobody to read it otherwise.
            io::copy(child.stdout.as_mut().unwrap(), &mut io::sink()).unwrap();
            assert!(child.wait().unwrap().success());
        }
        // Kernels may count the pages of a process a little late.
        let least = 2 * HELD as u64 / 1024 * 9 / 10;
        assert!(sum >= least && there >= least, "{sum} KiB, {there} there");
        assert_eq!(all.there(), (0, 0), "each is asked once");
    }

    #[test]
    fn lines_of_the_kernel_are_read_by_their_name() {
        let text = b"Name:\tRssAnon: 5\xc3\nVmRSS:\t     900 kB\nRssAnon:\t     700 kB\nRssShmem:\t       0 kB\n";
        assert_eq!((kib(text, "RssAnon:"), kib(text, "RssShmem:"), kib(text, "RssFile:")), (Some(700), Some(0), None));
    }
}
