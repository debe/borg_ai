//! The process that writes what waits. A private route of this program, `borg schedule --late`, like the one that
//! starts a job's command.
//!
//! **Let go of the caller.** It has a session of its own, no standard stream and no other open file of the caller's,
//! so a pipe or a terminal is free at once. A systemd service, though, ends only when its cgroup is empty, and a
//! process that waits for the disk cannot even be killed. So it moves to where the user's own service manager runs, if it
//! may: in a session of `sshd`, a container or a system service it stays, and is ended with that.
//!
//! **Where it cannot outlive the caller** no writer would ever get to its end, so the caller stays until its own has
//! ([`stay`]): in a process namespace, which a container or a sandbox ends with its first process, and wherever records
//! show that the writers before did not get far. There the caller may wait for the disk.
//!
//! **Who collects it** when it ended is its new parent: the system, a `borg schedule run` around this one, or a caller
//! that stayed. A harness that takes in orphans and never waits for them keeps it, like every other process that was let
//! go of. Only a caller that waits could change that.
//!
//! **No end is a bad one.** It takes SIGTERM as any program does and may die at any step: see late.rs on what the next
//! one finds. A file that is busy for longer than a job would wait ends it as well.
//!
//! **Nobody is forgotten.** A job first puts its records there and then looks for a writer; a writer first lets the
//! lock go and then looks for records.

use std::fs;
use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use super::{DISK, Intent, Kind, NEW, Shelf, gone, report};
use crate::schedule::store::{self, HELD, LOCK_POLL, Patience, Store, Wait};
use crate::schedule::{history, journal, place, platform, run, turns, usage};

/// The private flag of this route.
pub(in crate::schedule) const FLAG: &str = "--late";

/// Starts a writer if something waits and there is none. Never fails: the next job tries again.
pub(in crate::schedule) fn wake(store: &Store) {
    let idle = |shelf: &&Shelf| Ok::<_, io::Error>(shelf.waits()? && shelf.claim()?.is_some());
    let shelves = Shelf::all(store);
    let idle: Vec<_> = shelves.iter().filter(|shelf| idle(shelf).unwrap_or(false)).collect();
    if idle.is_empty() {
        return;
    }
    let stays = place::contained() || idle.iter().any(|shelf| shelf.forsaken().unwrap_or(false));
    if let Err(e) = start().and_then(|writer| if stays { stay(writer) } else { Ok(()) }) {
        report(format_args!("what this job taught waits for the next one to end: {e}"));
    }
}

/// Until `writer` has ended, for as long as it would wait for a file itself. A stop signal cuts this short.
fn stay(mut writer: Child) -> io::Result<()> {
    let patience = Patience::new(Wait::Release);
    while writer.try_wait()?.is_none() {
        if patience.left()?.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the disk is busy"));
        }
        std::thread::sleep(LOCK_POLL);
    }
    Ok(())
}

/// Nobody waits for it, unless the caller does: this process ends now, and then it is the system's.
fn start() -> io::Result<Child> {
    let mut cmd = Command::new(run::program()?);
    cmd.args(["schedule", FLAG]).current_dir("/").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) {
        // It finds the store by it, but from another directory.
        cmd.env("HOME", std::path::absolute(home)?);
    }
    // SAFETY: after the fork the closure only makes system calls that are safe there: it allocates nothing and takes no
    // lock.
    unsafe { cmd.pre_exec(let_go) };
    cmd.spawn()
}

/// Out of the caller's session, and none of its files beyond the program's start. Only marked, not closed: the
/// standard library still reports through one of them.
fn let_go() -> io::Result<()> {
    // SAFETY: setsid takes nothing and touches no memory.
    if unsafe { libc::setsid() } < 0 {
        return Err(io::Error::last_os_error());
    }
    #[cfg(target_os = "linux")]
    // SAFETY: close_range takes only integers and touches no memory.
    if unsafe { libc::syscall(libc::SYS_close_range, libc::STDERR_FILENO + 1, libc::c_int::MAX, libc::CLOSE_RANGE_CLOEXEC) } == 0 {
        return Ok(());
    }
    // SAFETY: getdtablesize takes nothing and touches no memory.
    let most = unsafe { libc::getdtablesize() };
    for fd in libc::STDERR_FILENO + 1..most {
        // SAFETY: fcntl with F_SETFD takes only integers. A number without a file is an error that changes nothing.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    Ok(())
}

/// Entry point of the process.
pub(in crate::schedule) fn write() -> i32 {
    #[cfg(target_os = "linux")]
    leave_service();
    // Nothing that a busy disk can hold up belongs here: only with a shelf's lock is this the only writer.
    i32::from(Store::open().and_then(|store| all(&store)).is_err())
}

/// See the module's word on the caller's cgroup. What is not allowed changes nothing.
#[cfg(target_os = "linux")]
fn leave_service() {
    let Some((_, current)) = crate::schedule::platform::cgroup(0) else { return };
    let manager = |path: &&Path| path.file_name().is_some_and(|name| name.as_encoded_bytes().starts_with(b"user@"));
    if let Some(manager) = current.ancestors().find(manager) {
        // The kernel takes 0 for the process that writes it.
        let _ = fs::File::options().write(true).open(manager.join("init.scope/cgroup.procs")).and_then(|mut file| io::Write::write_all(&mut file, b"0"));
    }
}

fn forget_other_boots(store: &Store) {
    let (own, Some(root)) = (store.shelf(), store.history.parent()) else { return };
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        if entry.file_name().as_encoded_bytes().starts_with(DISK.as_bytes()) && entry.path() != own {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Writes what waits on every shelf that no other writer has.
pub(in crate::schedule) fn all(store: &Store) -> io::Result<()> {
    // One after the other, and one that fails does not stop the next.
    Shelf::all(store).iter().map(|shelf| shelf.serve(store)).fold(Ok(()), Result::and)
}

impl Shelf {
    /// Until nothing waits, or an error leaves the rest to the next writer.
    fn serve(&self, store: &Store) -> io::Result<()> {
        while self.waits()? {
            let Some(_writer) = self.claim()? else { return Ok(()) };
            while self.waits()? {
                self.batch(store)?;
            }
            self.sweep()?;
            forget_other_boots(store);
        }
        Ok(())
    }

    /// One round: every file is replaced or appended to once, however many jobs ended. An error at one does not keep
    /// the others from being written.
    fn batch(&self, store: &Store) -> io::Result<()> {
        [
            self.replace(Kind::Feedback, &store.history, history::with),
            self.replace(Kind::Run, &store.usage, usage::with),
            journal::write(self, &store.journal),
            turns::keep(store),
        ]
        .into_iter()
        .collect()
    }

    /// Puts what waits into the file `path`, which has to survive a power loss, in one step.
    pub(super) fn replace(&self, kind: Kind, path: &Path, with: impl Fn(Option<&[u8]>, &[Vec<u8>]) -> io::Result<Vec<u8>>) -> io::Result<()> {
        if self.names(kind)?.is_empty() {
            return Ok(());
        }
        let _lock = store::lock(path, Wait::Release)?;
        self.forget_written(kind, path)?;
        let names = self.names(kind)?;
        let records = names.iter().filter_map(|name| self.read(name).transpose()).collect::<io::Result<Vec<_>>>()?;
        match store::bytes(path).and_then(|before| with(before.as_deref(), &records)) {
            // Damaged as a whole or of a later Borg: it stays as it is and takes nothing. The jobs have said so. What
            // only one record cannot be added to is no error here, since the others can.
            Err(e) if matches!(e.kind(), io::ErrorKind::InvalidData | io::ErrorKind::FileTooLarge) => names.iter().try_for_each(|name| gone(&self.file(name))),
            after => self.publish(kind, path, names, &after?),
        }
    }

    /// Each step leaves something that the next writer and every reader understand.
    pub(super) fn publish(&self, kind: Kind, path: &Path, names: Vec<String>, after: &[u8]) -> io::Result<()> {
        let draft = self.draft(path);
        store::draft(&draft, after)?;
        self.intend(kind, &Intent { names, after: None })?;
        store::publish(&draft, path)?;
        self.forget_written(kind, path)
    }

    fn forget_written(&self, kind: Kind, path: &Path) -> io::Result<()> {
        self.written(kind, path)?.map_or(Ok(()), |names| self.forget(kind, &names))
    }

    /// Whether something waits here for longer than a writer waits for a file. If none is at work, the ones before were
    /// ended too early, and the next one may be too.
    fn forsaken(&self) -> io::Result<bool> {
        let record = |name: &String| Kind::ALL.iter().any(|kind| name.ends_with(kind.ending()));
        let put = |name: &String| u64::from_str_radix(name.split('-').next()?, 16).ok();
        let oldest = self.entries()?.iter().filter(|name| record(name)).filter_map(put).min();
        let now = platform::now_ms()?;
        Ok(oldest.is_some_and(|put| u128::from(now.saturating_sub(put)) > HELD.as_millis()))
    }

    /// Removes what jobs that were killed did not finish to put here.
    fn sweep(&self) -> io::Result<()> {
        let owner = |name: &str| u32::from_str_radix(name.split('-').nth(1)?, 16).ok();
        let dead = |name: &String| name.ends_with(NEW) && owner(name).is_none_or(|pid| crate::procs::stat(pid).is_none());
        self.entries()?.iter().filter(|name| dead(name)).try_for_each(|name| gone(&self.file(name)))
    }
}
