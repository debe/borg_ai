//! The kernel's side of the memory folder.

use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd as _, FromRawFd as _, RawFd};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::Path;

use super::{Base, PlaceError};

/// Protocol: the names the kernel gives the first user and process namespace of a machine (`PROC_*_INIT_INO`).
const USERS: (&str, &str) = ("/proc/self/ns/user", "user:[4026531837]");
const PROCESSES: (&str, &str) = ("/proc/self/ns/pid", "pid:[4026531836]");

fn first((path, name): (&str, &str)) -> bool {
    std::fs::read_link(path).is_ok_and(|found| found.as_os_str() == OsStr::new(name))
}

/// Whether this process has a process namespace that is not the machine's.
pub(super) fn contained() -> bool {
    !first(PROCESSES)
}

/// Sandboxes and containers often have a `/dev/shm` of their own. One that led the queue there would lock out
/// everybody else, so only a process of the machine itself may start a queue in memory.
pub(super) fn shared() -> bool {
    first(USERS) && first(PROCESSES)
}

/// `/dev/shm` itself may be a link: only the system can make it one.
pub(super) fn base(path: &Path) -> Result<Base, PlaceError> {
    let dir = File::options().read(true).custom_flags(libc::O_PATH | libc::O_DIRECTORY).open(path)?;
    let meta = dir.metadata()?;
    let mut stat = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: `stat` is a writable statfs and `dir` owns the open descriptor.
    if unsafe { libc::fstatfs(dir.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: successful fstatfs initialized the structure.
    let memory = unsafe { stat.assume_init() }.f_type == libc::TMPFS_MAGIC;
    let kept = meta.mode() & 0o022 == 0 || meta.mode() & 0o1000 != 0;
    Ok(Base { device: meta.dev(), inode: meta.ino(), safe: memory && kept, dir })
}

pub(super) fn step(dir: &File, name: &str) -> io::Result<File> {
    let name = CString::new(name)?;
    // SAFETY: open_how holds only integers, for which zero is valid and means unset.
    let mut how: libc::open_how = unsafe { std::mem::zeroed() };
    how.flags = (libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC).unsigned_abs().into();
    how.resolve = libc::RESOLVE_BENEATH | libc::RESOLVE_NO_SYMLINKS | libc::RESOLVE_NO_XDEV;
    // SAFETY: `name` is NUL-terminated, `how` is a whole open_how of the size passed, and `dir` stays open.
    let raw = unsafe { libc::syscall(libc::SYS_openat2, dir.as_raw_fd(), name.as_ptr(), &raw const how, size_of::<libc::open_how>()) };
    let raw = RawFd::try_from(raw).map_err(|_| io::Error::other("invalid descriptor"))?;
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat2 returned a new descriptor that nothing else owns.
    Ok(unsafe { File::from_raw_fd(raw) })
}
