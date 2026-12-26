//! Where a borrower runs (lend.rs): a group of its own that gives way to everything else below the user's service manager.
//!
//! The kernel compares a group only with its siblings. So the scope stands beside `app.slice`, directly below the
//! user's service manager, and not in it: an idle group in a slice competes with the other slices at the full weight of
//! its own one, and took half of the CPUs of a job in another slice in a trial. The kernel lets no ordinary user turn on
//! the CPU controller in a group with processes, such as that of a terminal, so the service manager makes the scope.
//! Owners stay where they are. For the same reason it is the equal of what runs beside the service manager, as in the scope
//! of a login by ssh.
//!
//! **What the scope leaves.** The job leaves the group borg was started in, with every limit of it. So there is a scope
//! only if none of the groups it leaves has a limit ([`unlimited`]), and only from below the same service manager, in the
//! first namespaces of the machine: never in a container. Limits of the process itself (rlimits, seccomp, Landlock)
//! stay with it. **Assumed**, since only root can look: nobody attached BPF programs or firewall rules by hand to a group
//! below the user's service manager, which has no right to do so itself.
//!
//! **What ends it.** A guard lives in the scope and waits for the end of borg, however that comes. Then it kills the
//! scope. So ending the whole session, with the watchdog in it (runner.rs), leaves nothing behind either.

use std::ffi::CStr;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write as _};
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

use super::{controls, fd, refused};
use crate::runner::run_capped;
use crate::schedule::{LeafId, place, platform};

#[cfg(test)]
mod tests;

/// Guard: a service manager that does not answer in time costs the loan, not the job.
const MANAGER_WAIT: Duration = Duration::from_secs(2);
/// Method: how often to look whether the scope is there. It takes some 4 ms.
const LOOK: Duration = Duration::from_millis(5);
/// Protocol: the weight of a group nobody gave one (`cpu.weight`).
const DEFAULT_WEIGHT: &str = "100";
/// A number of processes is a limit the scope can be held to.
const PIDS: &str = "pids.max";

/// Protocol: the name the kernel gives the first cgroup namespace of a machine (`PROC_CGROUP_INIT_INO`).
const GROUPS: &str = "cgroup:[4026531835]";

/// What each file says in a group that is not held back. One that is not there holds nothing back. Beside these every
/// `*.max` and `*.high` counts ([`most`]).
const FREE: [(&str, &str); 12] = [
    ("cpu.weight", "100"),
    ("cpu.idle", "0"),
    ("cpuset.cpus", ""),
    ("cpuset.mems", ""),
    ("memory.zswap.writeback", "1"),
    ("io.weight", "default 100"),
    ("io.bfq.weight", "default 100"),
    ("io.latency", ""),
    ("io.prio.class", "no-change"),
    ("cgroup.max.depth", "max"),
    ("cgroup.max.descendants", "max"),
    ("cgroup.freeze", "0"),
];

/// Protocol: `cpu.max` of a group without a limit, and the least time the kernel takes in its usual period: one percent
/// of one CPU, with which a job still sees signals.
const UNBOUND: &str = "max 100000";
const BARELY: &str = "1000 100000";

/// How the scope stands to the other groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Pace {
    /// An equal, with CPUs of its own.
    Share,
    /// It gives way to every other group of the service manager.
    Idle,
    /// It nearly stands still: on its CPUs is a job that it could not give way to.
    Barely,
}

/// The user's service manager, whose groups a scope may be beside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::schedule) struct Manager {
    dir: PathBuf,
    device: u64,
    inode: u64,
    /// The most processes borg's own groups let it have.
    pids: u64,
}

impl Manager {
    /// None where nothing may be lent: another system, a container, a limit that the scope would escape.
    pub(in crate::schedule) fn find() -> Option<Self> {
        if !place::shared() || !fs::read_link("/proc/self/ns/cgroup").is_ok_and(|name| name == Path::new(GROUPS)) {
            return None;
        }
        let (mount, own) = platform::cgroup(0)?;
        // SAFETY: geteuid has no preconditions and cannot fail.
        let user = unsafe { libc::geteuid() };
        let dir = mount.join(format!("user.slice/user-{user}.slice/user@{user}.service"));
        let left = own.ancestors().take_while(|group| *group != dir);
        // A process outside, as in the scope of a login, could not move its child in.
        let pids = own.starts_with(&dir).then(|| unlimited(left))??;
        let meta = fs::metadata(&dir).ok().filter(|meta| meta.uid() == user)?;
        Some(Self { dir, device: meta.dev(), inode: meta.ino(), pids })
    }

    /// Whether a job with this group comes before every borrower.
    pub(in crate::schedule) fn holds(&self, leaf: &LeafId) -> bool {
        leaf.device == self.device && leaf.parents.contains(&self.inode)
    }
}

/// The most processes `groups` let one have, if they set no other limit.
fn unlimited<'a>(groups: impl Iterator<Item = &'a Path>) -> Option<u64> {
    groups.map(most).try_fold(u64::MAX, |least, most| Some(least.min(most?)))
}

/// The most processes `group` lets one have. None if it has another limit, or one that cannot be read. All its files are
/// looked at: a kernel or a service manager may have controllers this list does not know.
fn most(group: &Path) -> Option<u64> {
    for entry in fs::read_dir(group).ok()? {
        limits_nothing(group, &entry.ok()?.file_name().into_string().ok()?)?;
    }
    pids(group)
}

/// None if `file` of `group` is a limit that is set, other than the number of processes, or cannot be read.
fn limits_nothing(group: &Path, file: &str) -> Option<()> {
    let read = || fs::read_to_string(group.join(file)).ok();
    let free = match FREE.iter().find(|(name, _)| *name == file) {
        Some((_, free)) => read()?.trim_ascii() == *free,
        None if file != PIDS && (file.ends_with(".max") || file.ends_with(".high")) => read()?.lines().all(unbound),
        None => true,
    };
    free.then_some(())
}

/// Whether a line of a limit sets none: it is blank, or says `max`, `max` and a period, a resource and `max`, or
/// `key=max` for every key.
fn unbound(line: &str) -> bool {
    let words = || line.split_ascii_whitespace();
    let mut values = words().filter_map(|word| word.split_once('=')).map(|(_, value)| value).peekable();
    if values.peek().is_some() {
        return values.all(|value| value == "max");
    }
    words().next().is_none() || words().any(|word| word == "max")
}

fn pids(group: &Path) -> Option<u64> {
    match fs::read_to_string(group.join(PIDS)) {
        Ok(text) if text.trim_ascii() == "max" => Some(u64::MAX),
        Ok(text) => text.trim_ascii().parse().ok(),
        Err(e) => (e.kind() == ErrorKind::NotFound).then_some(u64::MAX),
    }
}

/// A scope with nothing in it but its guard, until a job is [taken in](Self::take_in).
#[derive(Debug)]
pub(in crate::schedule) struct Scope {
    dir: File,
    guard: Child,
    /// Closing it ends the scope.
    alive: Option<ChildStdin>,
}

impl Scope {
    /// Takes some milliseconds, and [`MANAGER_WAIT`] at most twice. None if the service manager did not make it.
    pub(in crate::schedule) fn make(manager: &Manager, ticket: u64) -> Option<Self> {
        let unit = format!("borg-{}-{ticket}.scope", std::process::id());
        let dir = manager.dir.join(&unit);
        // Its own process group: a stop at the terminal is for the job, and borg decides when that is over.
        let mut guard = Command::new("/bin/sh")
            .args(["-c", "trap '' HUP INT QUIT TERM; read -r kill && { read -r _; printf 1 >\"$kill\"; }"])
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let made = guard.stdin.take().and_then(|mut alive| {
            let made = entered(&unit, &dir, guard.id(), manager.pids)?;
            // Only now: the scope of that name could have been another one's.
            writeln!(alive, "{}", dir.join("cgroup.kill").display()).ok()?;
            Some((made, alive))
        });
        let Some((dir, alive)) = made else {
            // Its pipe is closed, so it ends, and with it a scope that has nothing else in it.
            let _ = guard.wait();
            return None;
        };
        Some(Self { dir, guard, alive: Some(alive) })
    }

    /// A process that stays in the scope, outside the job's own group.
    pub(in crate::schedule) fn guard(&self) -> u32 {
        self.guard.id()
    }

    /// Moves borg's own child in, before it does anything.
    pub(in crate::schedule) fn take_in(&self, child: u32) -> io::Result<()> {
        controls::write_value(&fd::writer(&self.dir, c"cgroup.procs")?, child.into(), &mut String::new())
    }

    /// Lets the scope run at `pace`. The service manager may set its own values back at any time, so this is for every
    /// tick: it only writes what has to change.
    pub(in crate::schedule) fn hold(&self, pace: Pace) -> io::Result<()> {
        let mut buffer = String::new();
        for &(file, value) in pace.values() {
            if !self.says(file, value, &mut buffer) {
                fd::write(&fd::writer(&self.dir, file)?, value)?;
            }
        }
        let held = pace.values().iter().all(|&(file, value)| self.says(file, value, &mut buffer));
        if held { Ok(()) } else { Err(refused("the kernel did not take the weight of the scope")) }
    }

    /// A kernel without a limit for the CPU time has no file for it.
    fn says(&self, file: &CStr, value: &str, buffer: &mut String) -> bool {
        match fd::read(&self.dir, file, buffer) {
            Ok(()) => buffer.trim_ascii() == value,
            Err(e) => e.kind() == ErrorKind::NotFound && value == UNBOUND,
        }
    }
}

impl Pace {
    /// In this order: a group has no weight while it is idle.
    fn values(self) -> &'static [(&'static CStr, &'static str)] {
        match self {
            Self::Share => &[(c"cpu.idle", "0"), (c"cpu.weight", DEFAULT_WEIGHT), (c"cpu.max", UNBOUND)],
            Self::Idle => &[(c"cpu.idle", "1"), (c"cpu.max", UNBOUND)],
            Self::Barely => &[(c"cpu.idle", "1"), (c"cpu.max", BARELY)],
        }
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        drop(self.alive.take());
        // It writes one byte and is gone with it. Somebody else may have waited for it already (run/process.rs).
        let _ = self.guard.wait();
    }
}

/// Asks for the scope and waits until the guard is in it. None if it is not what was asked for.
fn entered(unit: &str, path: &Path, guard: u32, pids_before: u64) -> Option<File> {
    let mut ask = Command::new("busctl");
    ask.args(["--user", "--timeout=2", "--", "call", "org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager"])
        .args(["StartTransientUnit", "ssa(sv)a(sa(sv))", unit, "fail", "6", "Description", "s", "a borg job on idle CPUs", "PIDs", "au", "1"])
        .arg(guard.to_string())
        .args(["Slice", "s", "-.slice", "Delegate", "b", "true", "CPUWeight", "t", "0", "CollectMode", "s", "inactive-or-failed", "0"]);
    let asked = Instant::now();
    run_capped(ask, None, MANAGER_WAIT)?;
    while platform::cgroup(guard)?.1 != path {
        if asked.elapsed() >= MANAGER_WAIT {
            return None;
        }
        std::thread::sleep(LOOK);
    }
    let dir = fd::root(path).ok()?;
    let mut buffer = String::new();
    let idle = controls::scalar(&dir, c"cpu.idle", &mut buffer) == Some(1);
    (idle && pids(path)? <= pids_before).then_some(dir)
}
