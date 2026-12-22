//! Descriptor-relative access: a replaced cgroup name never redirects a control write.

use std::ffi::{CStr, CString, OsStr};
use std::fs::{self, File, Metadata, ReadDir};
use std::io::{self, ErrorKind, Read as _, Write as _};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd as _, FromRawFd as _};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::Path;

/// Protocol: a private job cgroup directory grants directory access only to its owner.
const PRIVATE_MODE: libc::mode_t = 0o700;

pub(super) fn component(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_bytes()).map_err(|_| io::Error::new(ErrorKind::InvalidInput, "invalid cgroup component"))
}

pub(super) fn root(path: &Path) -> io::Result<File> {
    let file = File::options().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)?;
    let mut stat = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: `stat` is a writable statfs and `file` owns the open descriptor.
    if unsafe { libc::fstatfs(file.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful fstatfs initialized the structure.
    if unsafe { stat.assume_init() }.f_type != libc::CGROUP2_SUPER_MAGIC {
        return Err(io::Error::new(ErrorKind::Unsupported, "cgroup2 mount unavailable"));
    }
    Ok(file)
}

pub(super) fn directory(dir: &File, name: &CStr) -> io::Result<File> {
    open(dir, name, libc::O_RDONLY | libc::O_DIRECTORY)
}

fn open(dir: &File, name: &CStr, flags: libc::c_int) -> io::Result<File> {
    // SAFETY: `name` is a valid C string and `dir` remains open; none of the flags creates a file.
    let raw = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags | libc::O_CLOEXEC | libc::O_NOFOLLOW) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat returned a new descriptor owned by this function.
    Ok(unsafe { File::from_raw_fd(raw) })
}

pub(super) fn mkdir(dir: &File, name: &CStr) -> io::Result<()> {
    // SAFETY: `name` is a valid C string, `dir` remains open, and this creates only one directory.
    if unsafe { libc::mkdirat(dir.as_raw_fd(), name.as_ptr(), PRIVATE_MODE) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

pub(super) fn rmdir(dir: &File, name: &CStr) -> io::Result<()> {
    // SAFETY: `name` is a valid C string and `dir` remains open. The kernel requires an empty directory.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), libc::AT_REMOVEDIR) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

pub(super) fn entries(dir: &File) -> io::Result<ReadDir> {
    // Self's open descriptor pins the directory, even if its path has since been renamed.
    fs::read_dir(format!("/proc/self/fd/{}", dir.as_raw_fd()))
}

/// Any one directory below `dir`.
pub(super) fn subgroup(dir: &File) -> io::Result<Option<CString>> {
    for entry in entries(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            return component(&entry.file_name()).map(Some);
        }
    }
    Ok(None)
}

pub(super) fn same(meta: &Metadata, device: u64, inode: u64) -> bool {
    meta.dev() == device && meta.ino() == inode
}

pub(super) fn read(dir: &File, name: &CStr, buffer: &mut String) -> io::Result<()> {
    buffer.clear();
    open(dir, name, libc::O_RDONLY | libc::O_NONBLOCK)?.read_to_string(buffer).map(|_| ()).inspect_err(|_| buffer.clear())
}

pub(super) fn peak(dir: &File) -> io::Result<File> {
    open(dir, c"memory.peak", libc::O_RDWR | libc::O_NONBLOCK)
}

pub(super) fn writer(dir: &File, name: &CStr) -> io::Result<File> {
    // O_NONBLOCK on memory.high prevents synchronous reclaim in the supervisor.
    open(dir, name, libc::O_WRONLY | libc::O_NONBLOCK)
}

pub(super) fn write(mut file: &File, value: &str) -> io::Result<()> {
    // cgroup commands, including cgroup.procs, must be sent in one write.
    if file.write(value.as_bytes())? == value.len() { Ok(()) } else { Err(io::Error::new(ErrorKind::WriteZero, "short cgroup write")) }
}

pub(super) fn unavailable(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem | ErrorKind::Unsupported)
}
