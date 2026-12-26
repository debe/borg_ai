//! Who is alive with a ticket, known to the kernel and not to the queue. The queue in memory can vanish while jobs
//! run: the last logout removes it. Every owner therefore keeps a lock on one byte of `owners.lock`, at the offset of
//! its ticket: a shared one while it waits, an exclusive one from its grant until its share is proven free. The kernel
//! drops it when the last process that holds it is gone, so it cannot be forgotten, and it costs no write.
//!
//! **The rule:** nobody is given a share while a granted ticket has no row ([`Claims::absent`]). That needs no clock. An
//! owner enters its row again within one tick (seat.rs); until then the others wait. For an owner that is stopped they
//! wait until it goes on or ends: its job may be running, and nobody else knows with how much.
//!
//! The job's watchdog holds the lock too (runner.rs), so a share stays claimed while the job of a dead owner is killed.
//!
//! These are locks of the open file (`F_OFD_SETLK`), not `flock`: that one has no byte ranges. The file is one of its own,
//! since a network file system may turn the queue's `flock` into a lock on every byte.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;

use super::store::{MAX_JOBS, invalid};
use super::{Phase, Row};

/// Guard: a search ends in a file full of locks that no Borg made. Each lock costs one question and one more range.
const QUESTIONS: usize = 8 * MAX_JOBS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// It waits. Only its number is taken.
    Waits,
    Granted,
}

/// One owner's hold on its ticket.
#[derive(Debug)]
pub(super) struct Claim {
    file: File,
    ticket: u64,
}

impl Claim {
    /// For a ticket that waits. The caller holds the queue's lock.
    ///
    /// # Errors
    /// The file system has no such locks.
    pub fn new(path: &Path, ticket: u64) -> io::Result<Self> {
        let file =
            OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
        if !file.metadata()?.is_file() {
            return Err(invalid("invalid owners file"));
        }
        let claim = Self { file, ticket };
        lock(&claim.file, claim.ticket, Some(Kind::Waits))?;
        Ok(claim)
    }

    /// Before the grant is published.
    pub fn granted(&self) -> io::Result<()> {
        lock(&self.file, self.ticket, Some(Kind::Granted))
    }

    /// The grant was not published, or the job goes back in line.
    pub fn waits(&self) -> io::Result<()> {
        lock(&self.file, self.ticket, Some(Kind::Waits))
    }

    /// The same hold once more, for a process that may outlive this one.
    pub fn copy(&self) -> io::Result<File> {
        self.file.try_clone()
    }
}

impl Drop for Claim {
    /// Closing alone would leave it with a child another thread has forked and not yet exec'd.
    fn drop(&mut self) {
        let _ = lock(&self.file, self.ticket, None);
    }
}

/// The claims of one state folder, to look at.
pub(super) struct Claims(Option<File>);

impl Claims {
    /// Creates nothing: without the file nobody has claimed a ticket.
    pub fn open(path: &Path) -> io::Result<Self> {
        match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) {
            Ok(file) => Ok(Self(Some(file))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self(None)),
            Err(e) => Err(e),
        }
    }

    /// A ticket with a share that `rows` does not know. O(jobs) questions to the kernel.
    pub fn absent(&self, rows: &[Row]) -> io::Result<Option<u64>> {
        let known = |ticket| rows.binary_search_by_key(&ticket, |row| row.ticket).is_ok_and(|i| rows[i].phase != Phase::Waiting);
        self.find(Kind::Granted, |ticket| (!known(ticket)).then_some(ticket))
    }

    /// The highest ticket anybody has.
    pub fn highest(&self) -> io::Result<u64> {
        let mut highest = 0;
        self.find(Kind::Waits, |ticket| {
            highest = highest.max(ticket);
            None::<()>
        })?;
        Ok(highest)
    }

    /// The first answer of `ask` about a ticket claimed as `least` or more. The kernel names one lock of a range at a time.
    fn find<T>(&self, least: Kind, mut ask: impl FnMut(u64) -> Option<T>) -> io::Result<Option<T>> {
        let Some(file) = &self.0 else { return Ok(None) };
        let mut ranges = vec![(1, i64::MAX)];
        for _ in 0..QUESTIONS {
            let Some((from, to)) = ranges.pop() else { return Ok(None) };
            let Some(ticket) = claimed(file, least, from, to)? else { continue };
            if let Some(answer) = u64::try_from(ticket).ok().and_then(&mut ask) {
                return Ok(Some(answer));
            }
            if ticket > from {
                ranges.push((from, ticket - 1));
            }
            if ticket < to {
                ranges.push((ticket + 1, to));
            }
        }
        Err(invalid("too many claimed tickets"))
    }
}

#[cfg(target_os = "linux")]
fn range(kind: libc::c_int, from: i64, len: i64) -> io::Result<libc::flock> {
    let short = |n: libc::c_int| libc::c_short::try_from(n).map_err(io::Error::other);
    Ok(libc::flock { l_type: short(kind)?, l_whence: short(libc::SEEK_SET)?, l_start: from, l_len: len, l_pid: 0 })
}

/// Never waits: nobody else locks this ticket's byte.
#[cfg(target_os = "linux")]
fn lock(file: &File, ticket: u64, kind: Option<Kind>) -> io::Result<()> {
    use std::os::fd::AsRawFd as _;
    let kind = match kind {
        Some(Kind::Granted) => libc::F_WRLCK,
        Some(Kind::Waits) => libc::F_RDLCK,
        None => libc::F_UNLCK,
    };
    let ticket = i64::try_from(ticket).map_err(|_| invalid("ticket space exhausted"))?;
    let mut range = range(kind, ticket, 1)?;
    // SAFETY: `range` is a valid flock that outlives the call, and `file` stays open.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_OFD_SETLK, &raw mut range) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Some ticket in the range that is claimed as `least` or more, this process's own ones included.
#[cfg(target_os = "linux")]
fn claimed(file: &File, least: Kind, from: i64, to: i64) -> io::Result<Option<i64>> {
    use std::os::fd::AsRawFd as _;
    // What would be in the way of an exclusive lock is any claim, in the way of a shared one only an exclusive claim.
    let kind = if least == Kind::Waits { libc::F_WRLCK } else { libc::F_RDLCK };
    // A length of zero means to the end, wherever that is.
    let mut range = range(kind, from, if to == i64::MAX { 0 } else { to - from + 1 })?;
    // SAFETY: `range` is a valid flock that the kernel may overwrite, and `file` stays open.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_OFD_GETLK, &raw mut range) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((range.l_type != libc::c_short::try_from(libc::F_UNLCK).map_err(io::Error::other)?).then_some(range.l_start.max(from)))
}

#[cfg(not(target_os = "linux"))]
fn lock(_: &File, _: u64, kind: Option<Kind>) -> io::Result<()> {
    if kind.is_none() { Ok(()) } else { Err(io::ErrorKind::Unsupported.into()) }
}

#[cfg(not(target_os = "linux"))]
fn claimed(_: &File, _: Kind, _: i64, _: i64) -> io::Result<Option<i64>> {
    Ok(None)
}

#[cfg(test)]
#[cfg(target_os = "linux")]
mod tests;
