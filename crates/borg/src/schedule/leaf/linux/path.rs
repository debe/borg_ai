//! Resolve a leaf inside its recorded cgroup2 mount without ever persisting a path.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirEntryExt as _, MetadataExt as _};
use std::path::Path;

use crate::schedule::{LeafId, Process, platform};

use super::fd;

pub(super) fn name(owner: Process, ticket: u64) -> io::Result<CString> {
    if owner.pid == 0 || ticket == 0 {
        return Err(io::Error::new(ErrorKind::InvalidInput, "invalid cgroup owner or ticket"));
    }
    fd::component(format!("borg-{}-{ticket}", owner.pid).as_ref())
}

/// The owner's own group below a dedicated origin (`nest.rs`). No ticket ends like this.
pub(super) fn room(owner: u32) -> io::Result<CString> {
    fd::component(format!("borg-{owner}-owner").as_ref())
}

/// Either this process or, for the gated helper, the owner that started it.
fn own_room(name: &std::ffi::OsStr) -> bool {
    [std::process::id(), std::os::unix::process::parent_id()].iter().any(|&pid| room(pid).is_ok_and(|room| room.as_bytes() == name.as_encoded_bytes()))
}

/// The original group is pinned separately when the job stands beside it.
pub(super) struct Parent {
    pub(super) dir: File,
    pub(super) origin: Option<File>,
    /// `origin` is the owner's room: both groups stay below everything that restricted the owner.
    pub(super) nested: bool,
    pub(super) id: LeafId,
}

/// Bind the wire authorization to the device, visible mount root and every ancestor of the
/// pinned mkdir directory. Fixed-width inode encodings keep the gate size independent of depth.
pub(super) fn parent_key(id: &LeafId) -> blake3::Hash {
    let mut key = blake3::Hasher::new();
    for inode in [id.device, id.root].into_iter().chain(id.parents.iter().copied()) {
        key.update(&inode.to_le_bytes());
    }
    key.finalize()
}

/// Where the group of a job is made: in the group of `pid`, zero for this process, or beside a dedicated one.
pub(super) fn creation_parent(pid: u32) -> io::Result<Parent> {
    let (mount, current) = platform::cgroup(pid).ok_or_else(unavailable)?;
    let root = fd::root(&mount)?;
    creation_from(root, relative(&mount, &current)?)
}

fn relative<'a>(mount: &Path, current: &'a Path) -> io::Result<&'a Path> {
    current.strip_prefix(mount).map_err(|_| unavailable())
}

pub(super) fn creation_from(root: File, current: &Path) -> io::Result<Parent> {
    let meta = root.metadata()?;
    let mut id = LeafId { device: meta.dev(), root: meta.ino(), parents: Vec::new(), inode: 0 };
    let mut dir = root;
    let mut parts = current.iter().peekable();
    let mut dedicated = false;
    while let Some(part) = parts.next() {
        let next = fd::directory(&dir, &fd::component(part)?)?;
        let meta = next.metadata()?;
        if meta.dev() != id.device {
            return Err(unavailable());
        }
        let nested = dedicated && own_room(part);
        dedicated = part == "borg-origin";
        if parts.peek().is_none() && (dedicated || nested) {
            return Ok(Parent { dir, origin: Some(next), nested, id });
        }
        id.parents.push(meta.ino());
        dir = next;
    }
    Ok(Parent { dir, origin: None, nested: false, id })
}

pub(super) fn reopen(id: &LeafId) -> io::Result<File> {
    let (mount, current) = platform::cgroup(0).ok_or_else(unavailable)?;
    let root = fd::root(&mount).map_err(|_| unavailable())?;
    lookup(&root, relative(&mount, &current)?, id)
}

pub(super) fn lookup(root: &File, current: &Path, id: &LeafId) -> io::Result<File> {
    if !fd::same(&root.metadata()?, id.device, id.root) {
        return Err(unavailable());
    }
    if let Some(dir) = current_prefix(root, current, id)? {
        return Ok(dir);
    }
    let mut dir = root.try_clone()?;
    for &inode in &id.parents {
        dir = child_inode(&dir, id.device, inode)?.ok_or_else(gone)?;
    }
    Ok(dir)
}

fn current_prefix(root: &File, current: &Path, id: &LeafId) -> io::Result<Option<File>> {
    let mut dir = root.try_clone()?;
    let mut components = current.iter();
    for &inode in &id.parents {
        let Some(part) = components.next() else { return Ok(None) };
        let Ok(next) = fd::directory(&dir, &fd::component(part)?) else { return Ok(None) };
        if !fd::same(&next.metadata()?, id.device, inode) {
            return Ok(None);
        }
        dir = next;
    }
    Ok(Some(dir))
}

fn child_inode(dir: &File, device: u64, inode: u64) -> io::Result<Option<File>> {
    for entry in fd::entries(dir).map_err(|_| unavailable())? {
        let entry = entry.map_err(|_| moved())?;
        if entry.ino() != inode || !entry.file_type().map_err(|_| moved())?.is_dir() {
            continue;
        }
        let name = fd::component(&entry.file_name())?;
        return open_child_inode(dir, &name, device, inode).map(Some);
    }
    Ok(None)
}

fn open_child_inode(dir: &File, name: &CStr, device: u64, inode: u64) -> io::Result<File> {
    let next = fd::directory(dir, name).map_err(|_| moved())?;
    if !fd::same(&next.metadata().map_err(|_| moved())?, device, inode) {
        return Err(moved());
    }
    Ok(next)
}

pub(super) fn named(dir: &File, name: &CStr, id: &LeafId) -> io::Result<File> {
    if let Some(file) = matching_name(dir, name, id)? {
        return Ok(file);
    }
    // The unified hierarchy disallows rename. The old inode cannot be under another name.
    Err(gone())
}

fn matching_name(dir: &File, name: &CStr, id: &LeafId) -> io::Result<Option<File>> {
    match fd::directory(dir, name) {
        Ok(file) => {
            let meta = file.metadata().map_err(|_| moved())?;
            if meta.dev() != id.device {
                return Err(moved());
            }
            Ok((meta.ino() == id.inode).then_some(file))
        }
        Err(err) if err.kind() == ErrorKind::NotADirectory => Ok(None),
        Err(err) => Err(err),
    }
}

pub(super) fn verify(dir: &File, name: &CStr, id: &LeafId) -> io::Result<()> {
    let mut parent = dir.try_clone()?;
    for &inode in id.parents.iter().rev() {
        if !fd::same(&parent.metadata()?, id.device, inode) {
            return Err(moved());
        }
        parent = fd::directory(&parent, c"..")?;
    }
    if !fd::same(&parent.metadata()?, id.device, id.root) {
        return Err(moved());
    }
    matching_name(dir, name, id)?.ok_or_else(moved)?;
    Ok(())
}

fn unavailable() -> io::Error {
    io::Error::new(ErrorKind::Unsupported, "recorded cgroup2 mount is not visible")
}

fn moved() -> io::Error {
    io::Error::new(ErrorKind::WouldBlock, "owned cgroup identity changed")
}

fn gone() -> io::Error {
    io::Error::new(ErrorKind::NotFound, "owned cgroup is gone")
}

/// The gated source must match exactly. A job can move workers into its own subgroups;
/// the pinned ancestor still enforces the reservation even if cgroup.procs no longer lists them.
pub(super) fn contains_pid(dir: &File, pid: u32, subtree: bool) -> bool {
    let Some((mount, member)) = platform::cgroup(pid) else { return false };
    let Ok(expected) = dir.metadata() else { return false };
    member
        .ancestors()
        .take_while(|p| p.starts_with(&mount) && (subtree || *p == member))
        .any(|path| path.metadata().is_ok_and(|actual| fd::same(&actual, expected.dev(), expected.ino())))
}

impl Parent {
    /// Undo the dedicated-origin exception. The selected parent then remains an ancestor of
    /// both the supervisor and the job, even when origin policy cannot be inspected.
    pub(super) fn descend(&mut self) -> io::Result<()> {
        if let Some(origin) = self.origin.take() {
            self.id.parents.push(origin.metadata()?.ino());
            self.dir = origin;
        }
        Ok(())
    }
}
