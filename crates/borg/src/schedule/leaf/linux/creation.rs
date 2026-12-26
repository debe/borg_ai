//! Cover the interval between the gated helper's mkdir and its inode report. The owner reserves
//! the PID/ticket name in the pinned parent before allowing creation. After a failed launch it
//! accepts only a single new generation of that absent name, never a pre-existing or replaced one.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, ErrorKind, Read as _};
use std::os::fd::{AsRawFd as _, FromRawFd as _};
use std::os::unix::fs::MetadataExt as _;

use super::{Leaf, LeafId, Process, delegation, fd, path, refused, sweep};

pub(in crate::schedule) struct Creation {
    pub(in crate::schedule) sibling: bool,
    events: File,
    parent: File,
    name: CString,
    id: LeafId,
}

impl Creation {
    /// Without recovery evidence, skip leaf creation and keep static placement. The helper is in the group of `beside`,
    /// zero for this process.
    pub(in crate::schedule) fn watch(ticket: u64, beside: u32) -> Option<Self> {
        let mut parent = path::creation_parent(beside).ok()?;
        let sibling = parent.nested || parent.origin.as_ref().is_some_and(delegation::clear);
        if !sibling {
            parent.descend().ok()?;
        }
        fd::writer(&parent.dir, c"cgroup.procs").ok()?;
        // Housekeeping: what cannot be removed now is there for the next launch, and holds nothing.
        let _ = sweep::sweep(&parent.dir);
        let name = path::name(Process::current().ok()?, ticket).ok()?;
        let events = watch(&parent.dir)?;
        if !fd::directory(&parent.dir, &name).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
            return None;
        }
        Some(Self { sibling, events, parent: parent.dir, name, id: parent.id })
    }

    pub(in crate::schedule) fn authorization(&self) -> (bool, blake3::Hash) {
        (self.sibling, path::parent_key(&self.id))
    }

    /// The creator has been reaped. Pin the candidate before consuming the events and require
    /// the very same mount, parent, inode and name again at removal, with populated=0.
    pub(in crate::schedule) fn recover(mut self) -> io::Result<()> {
        let dir = match fd::directory(&self.parent, &self.name) {
            Ok(dir) => dir,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        self.id.inode = dir.metadata()?.ino();
        if !single_creation(&mut self.events, &self.name)? {
            return Err(refused("unreported cgroup creation is ambiguous"));
        }
        Leaf::reopen(self.parent, self.name, &self.id)?.remove()
    }
}

fn watch(dir: &File) -> Option<File> {
    let path = CString::new(format!("/proc/self/fd/{}", dir.as_raw_fd())).ok()?;
    // SAFETY: only integer flags are passed; a successful call returns a new owned descriptor.
    let raw = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    if raw < 0 {
        return None;
    }
    // SAFETY: `raw` is a new, valid descriptor with no other owner.
    let events = unsafe { File::from_raw_fd(raw) };
    let changes = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVE | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_ONLYDIR;
    // SAFETY: `path` is NUL-terminated and both the directory and event descriptors remain open.
    let wd = unsafe { libc::inotify_add_watch(raw, path.as_ptr(), changes) };
    (wd >= 0).then_some(events)
}

fn single_creation(events: &mut File, name: &CStr) -> io::Result<bool> {
    // Capacity hint: several name events per read, including neighbours' simultaneous launches.
    let mut buffer = [0; 4096];
    let mut created = false;
    loop {
        let n = match events.read(&mut buffer) {
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(created),
            Ok(0) => return Ok(false),
            n => n?,
        };
        if !accept_events(&buffer[..n], name, &mut created)? {
            return Ok(false);
        }
    }
}

fn accept_events(mut bytes: &[u8], name: &CStr, created: &mut bool) -> io::Result<bool> {
    while !bytes.is_empty() {
        let (mask, entry, rest) = event(bytes)?;
        if entry == name {
            if *created || mask != (libc::IN_CREATE | libc::IN_ISDIR) {
                return Ok(false);
            }
            *created = true;
        }
        bytes = rest;
    }
    Ok(true)
}

fn event(bytes: &[u8]) -> io::Result<(u32, &CStr, &[u8])> {
    let invalid = || refused("incomplete cgroup creation evidence");
    let (header, tail) = bytes.split_at_checked(size_of::<libc::inotify_event>()).ok_or_else(invalid)?;
    // SAFETY: a complete, possibly unaligned kernel event header. All fields are integers.
    let header = unsafe { header.as_ptr().cast::<libc::inotify_event>().read_unaligned() };
    // Overflow, watch removal and parent events have no child name. Never ignore such a gap.
    let (name, rest) = tail.split_at_checked(header.len as usize).ok_or_else(invalid)?;
    let name = CStr::from_bytes_until_nul(name).map_err(|_| invalid())?;
    Ok((header.mask, name, rest))
}
