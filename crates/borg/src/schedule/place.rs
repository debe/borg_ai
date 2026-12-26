//! Where the queue of one state folder is. On Linux it lives in memory, because even a replaced file that nobody
//! syncs can wait for a busy disk (up to 47 s beside heavy writers) under the lock that every other job needs.
//! Everywhere else, and wherever `/dev/shm` cannot be trusted, it stays on the disk: same code, another folder.
//!
//! **One queue.** `queue.json` in the state folder is the only word on where the queue is, read under the queue's
//! lock, which stays on the disk: it is a queue, or a [`Pointer`] to one in memory. `protocol/place.rs` decides what
//! follows from it, for writers and views alike, and is proven there. Nobody guesses: whoever cannot reach the place
//! a pointer names refuses.
//!
//! **What proves the place:** the same file system and the same folder as `/dev/shm`, and a path below it without a
//! link or a mount. Then a name that is missing is missing for everybody, and not hidden from this process. It is made
//! again where the pointer says, so that everybody finds it.
//!
//! **Whose it is.** Only the owner of the state folder uses the queue, in memory or on the disk ([`owned`]), whatever
//! number a user namespace gives him: a file that root would make there could not be used by anybody else. And only the state folder that the pointer was
//! written in ([`digest`]). A copy of it, a snapshot, or the same one mounted again has the pointer too, but maybe not
//! the same lock file: it refuses while somebody needs the queue, and else begins one of its own.
//!
//! **Who may be there.** Everybody can write to `/dev/shm`, but its sticky bit lets nobody else rename or remove a
//! folder of this user. The folder is opened without following links, has to be this user's and closed to others, and
//! is used through its descriptor from then on. Its name shows a user number and a digest.
//!
//! It goes away when the last session of the user ends (systemd-logind, `RemoveIPC`) or the machine stops, also the
//! one of a state folder that is gone by then.

use std::fs::{self, DirBuilder, File, Metadata};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(test)]
pub(in crate::schedule) mod tests;

/// Protocol: what a Borg up to 0.17, which knows no pointer, prints when it reads one.
const NOTICE: &str =
    "the queue is in memory and needs borg 0.18 or newer. For an older borg wait until no job runs, then delete ~/.local/state/borg/schedule/queue.json";
/// Protocol: what the name of a queue's folder is followed by for the one beside it (late.rs).
const BESIDE: &str = "-late";
/// Guard: somebody who cleans up may take the empty parent folder away between two steps, but not for ever.
const TRIES: u8 = 16;

/// Why the memory folder cannot be used.
#[derive(Debug, thiserror::Error)]
pub(super) enum PlaceError {
    #[error(
        "the queue is in memory, in {folder}, and this process cannot use it ({why}). Run it outside the sandbox or container, as the user whose jobs these are, or share /dev/shm with it. If no job runs, deleting ~/.local/state/borg/schedule/queue.json starts a new queue"
    )]
    Unreachable { folder: String, why: String },
    #[error("{0} belongs to somebody else")]
    Foreign(String),
    #[error("{0} is no folder")]
    NoFolder(String),
    #[error("/dev/shm is no memory that is safe to share")]
    Unsafe,
    #[error("this process may see another /dev/shm than the rest of the machine")]
    Private,
    #[error(
        "{folder} belongs to user number {owner}, and this borg runs as {user}: it starts no job and shows none. Run it as the owner, or give that folder to the user who should have it"
    )]
    NotYours { folder: String, owner: u32, user: u32 },
    #[error("{0} has no room left for the queue. Remove files you do not need from /dev/shm")]
    Full(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl PlaceError {
    /// Whether it is worth a word that the queue stays on the disk. A system without the memory folder is as good.
    pub fn matters(&self) -> bool {
        !matches!(self, Self::Unsafe | Self::Private) && !matches!(self, Self::Io(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::Unsupported))
    }
}

impl From<PlaceError> for io::Error {
    fn from(error: PlaceError) -> Self {
        match error {
            PlaceError::Io(error) => error,
            other => Self::new(ErrorKind::PermissionDenied, other),
        }
    }
}

/// Whether `error` says that this process cannot reach the queue or may not use it, and not that it is damaged.
pub(super) fn unreachable(error: &io::Error) -> bool {
    matches!(error.get_ref().and_then(|inner| inner.downcast_ref()), Some(PlaceError::Unreachable { .. } | PlaceError::NotYours { .. }))
}

/// Whether this process has the user and process namespaces of the machine itself.
#[cfg(target_os = "linux")]
pub(super) fn shared() -> bool {
    linux::shared()
}

/// Whether all processes that this one starts may end with it: a container or a sandbox goes with its first process.
pub(super) fn contained() -> bool {
    #[cfg(target_os = "linux")]
    return linux::contained();
    #[cfg(not(target_os = "linux"))]
    false
}

pub(super) fn user() -> u32 {
    // SAFETY: takes nothing, touches no memory and cannot fail.
    unsafe { libc::geteuid() }
}

/// Whether the state folder is `user`'s. Asked before anything is read or made there: what another user, such as root
/// with this home, writes there is closed to the owner, with the queue on the disk as well as in memory.
pub(super) fn owned(folder: &Path, meta: &Metadata, user: u32) -> Result<(), PlaceError> {
    if meta.uid() == user { Ok(()) } else { Err(PlaceError::NotYours { folder: folder.display().to_string(), owner: meta.uid(), user }) }
}

/// What stands in `queue.json` once the queue is in memory. Written once per move.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pointer {
    /// [`NOTICE`]: a text where an older Borg expects a number.
    version: String,
    pub boot: String,
    /// The next ticket at the time of the move: later ones start no lower.
    pub next: u64,
    memory: Place,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Place {
    /// The memory file system, and its folder that is mounted at `/dev/shm`.
    device: u64,
    root: u64,
    user: u32,
    folder: String,
}

impl Pointer {
    pub fn new(boot: &str, next: u64, folder: &Folder) -> Self {
        Self { version: NOTICE.to_owned(), boot: boot.to_owned(), next, memory: folder.place.clone() }
    }

    pub fn place(&self) -> &Place {
        &self.memory
    }

    pub fn unreachable(&self, why: String) -> PlaceError {
        PlaceError::Unreachable { folder: format!("/dev/shm/borg-{}", self.memory.user), why }
    }
}

/// The memory folder of one queue, open and checked. Its files are reached through the descriptor.
#[derive(Debug)]
pub(super) struct Folder {
    dir: File,
    place: Place,
    /// Another one for every time the queue was made anew.
    pub generation: u64,
    /// Somebody opened it or the one above to others.
    wide: bool,
}

impl Folder {
    pub fn file(&self, name: &str) -> PathBuf {
        inside(&self.dir, name)
    }

    pub fn place(&self) -> &Place {
        &self.place
    }

    /// For its user alone. Only for a writer: a view changes nothing.
    pub fn close(&self) -> io::Result<()> {
        if self.wide {
            for name in [".", ".."] {
                fs::set_permissions(self.file(name), fs::Permissions::from_mode(0o700))?;
            }
        }
        Ok(())
    }

    /// Why nothing can be written here.
    pub fn refused(&self, error: io::Error) -> PlaceError {
        let folder = format!("/dev/shm/borg-{}", self.place.user);
        match error.kind() {
            ErrorKind::ReadOnlyFilesystem | ErrorKind::PermissionDenied => PlaceError::Unreachable { folder, why: error.to_string() },
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => PlaceError::Full(folder),
            _ => error.into(),
        }
    }
}

/// `name` in an open folder, whatever became of the folder's own name.
fn inside(dir: &File, name: &str) -> PathBuf {
    use std::os::fd::AsRawFd as _;
    PathBuf::from(format!("/proc/self/fd/{}/{name}", dir.as_raw_fd()))
}

/// What became of the place a pointer names.
#[derive(Debug)]
pub(super) enum Reach {
    There(Folder),
    /// Gone for everybody. Somebody else may have taken the name.
    Gone,
    /// The pointer came here from another state folder: a copy of it has the same one, and so has the same one mounted
    /// again. The queue is that folder's, if it is still there.
    Another(Option<Folder>),
    Hidden(PlaceError),
}

/// The folder for memory files that every process of the machine shares.
#[derive(Clone, Debug)]
pub(super) struct Memory {
    base: PathBuf,
    user: u32,
    /// Whether the other processes of this user see the same memory folder.
    shared: fn() -> bool,
}

impl Memory {
    /// None on a system without one.
    pub fn system() -> Option<Self> {
        #[cfg(target_os = "linux")]
        return Some(Self { base: PathBuf::from("/dev/shm"), user: user(), shared: linux::shared });
        #[cfg(not(target_os = "linux"))]
        None
    }

    #[cfg(all(test, target_os = "linux"))]
    pub fn at(base: &Path) -> Self {
        Self { base: base.to_owned(), user: user(), shared: || true }
    }

    fn named(&self, user: u32) -> String {
        self.base.join(format!("borg-{user}")).display().to_string()
    }

    /// Where a view may look for changes of the queue that `pointer` names.
    pub fn path(&self, pointer: &Pointer, name: &str) -> PathBuf {
        self.base.join(format!("borg-{}", pointer.memory.user)).join(&pointer.memory.folder).join(name)
    }

    /// The place `pointer` names for the state folder `state`.
    pub fn reach(&self, pointer: &Pointer, state: &Path) -> Reach {
        let place = &pointer.memory;
        let hidden = |why: String| Reach::Hidden(pointer.unreachable(why));
        let own = match folder_of(state) {
            Ok(folder) => folder == place.folder,
            Err(e) => return hidden(e.to_string()),
        };
        let base = match self.open() {
            Ok(base) => base,
            Err(e) => return hidden(e.to_string()),
        };
        if (base.device, base.inode) != (place.device, place.root) {
            return hidden("/dev/shm is another one here".to_owned());
        }
        match self.enter(&base, place) {
            Ok(folder) if own => Reach::There(folder),
            Ok(folder) => Reach::Another(Some(folder)),
            Err(e) if self.gone(&e) => {
                if own {
                    Reach::Gone
                } else {
                    Reach::Another(None)
                }
            }
            Err(e) => hidden(e.to_string()),
        }
    }

    /// Whether this user's folder is gone. While it was there, nobody else could have put anything under its name. In a
    /// user namespace a folder may only look like somebody else's.
    fn gone(&self, error: &PlaceError) -> bool {
        match error {
            PlaceError::Foreign(_) => (self.shared)(),
            PlaceError::NoFolder(_) => true,
            PlaceError::Io(e) => e.kind() == ErrorKind::NotFound,
            _ => false,
        }
    }

    /// An empty folder for the queue of the state folder `state`, in place of any earlier one. Under the queue's lock.
    ///
    /// # Errors
    /// The queue has to stay on the disk.
    pub fn make(&self, state: &Path) -> Result<Folder, PlaceError> {
        if !(self.shared)() {
            return Err(PlaceError::Private);
        }
        let folder = folder_of(state)?;
        let base = self.open()?;
        let place = Place { device: base.device, root: base.inode, user: self.user, folder };
        self.fill(&base, &place, true)
    }

    /// The folder beside the queue's for what ended jobs leave (late.rs), which stays when the queue is made anew.
    /// With `make` it is made if it is not there.
    pub fn beside(&self, state: &Path, make: bool) -> Result<Folder, PlaceError> {
        let base = self.open()?;
        let place = Place { device: base.device, root: base.inode, user: self.user, folder: folder_of(state)? + BESIDE };
        match self.enter(&base, &place) {
            Err(PlaceError::Io(e)) if make && e.kind() == ErrorKind::NotFound => {}
            found => return found,
        }
        if (self.shared)() { self.fill(&base, &place, false) } else { Err(PlaceError::Private) }
    }

    /// Where a view may look for changes in it.
    pub fn beside_path(&self, state: &Path) -> io::Result<PathBuf> {
        Ok(self.base.join(format!("borg-{}", self.user)).join(folder_of(state)? + BESIDE))
    }

    /// The place of a pointer again, after [`Self::reach`] found it gone.
    pub fn remake(&self, place: &Place) -> Result<Folder, PlaceError> {
        let base = self.open()?;
        if (base.device, base.inode) != (place.device, place.root) {
            return Err(PlaceError::Unsafe);
        }
        self.fill(&base, place, true)
    }

    fn fill(&self, base: &Base, place: &Place, empty: bool) -> Result<Folder, PlaceError> {
        if !base.safe {
            return Err(PlaceError::Unsafe);
        }
        let mut tries = 1;
        loop {
            match self.build(base, place, empty) {
                Err(PlaceError::Io(e)) if e.kind() == ErrorKind::NotFound && tries < TRIES => tries += 1,
                made => return made,
            }
        }
    }

    fn build(&self, base: &Base, place: &Place, empty: bool) -> Result<Folder, PlaceError> {
        create(&inside(&base.dir, &format!("borg-{}", place.user)))?;
        let (user, _) = self.own(&base.dir, place)?;
        let folder = inside(&user, &place.folder);
        match if empty { fs::remove_dir_all(&folder) } else { Ok(()) } {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
            _ => create(&folder)?,
        }
        let folder = self.enter(base, place)?;
        folder.close()?;
        Ok(folder)
    }

    /// This user's folder, whoever made something under that name first, and whether it is open to others.
    fn own(&self, base: &File, place: &Place) -> Result<(File, bool), PlaceError> {
        let name = self.named(place.user);
        let dir = step(base, &format!("borg-{}", place.user)).map_err(|e| if link(&e) { PlaceError::NoFolder(name.clone()) } else { e.into() })?;
        let meta = self.checked(&dir, name)?;
        Ok((dir, wide(&meta)))
    }

    fn enter(&self, base: &Base, place: &Place) -> Result<Folder, PlaceError> {
        let name = format!("{}/{}", self.named(place.user), place.folder);
        let (user, above) = self.own(&base.dir, place)?;
        let dir = step(&user, &place.folder).map_err(|e| if link(&e) { PlaceError::NoFolder(name.clone()) } else { e.into() })?;
        let meta = self.checked(&dir, name)?;
        Ok(Folder { dir, place: place.clone(), generation: meta.ino(), wide: above || wide(&meta) })
    }

    fn checked(&self, dir: &File, name: String) -> Result<Metadata, PlaceError> {
        let meta = dir.metadata()?;
        if meta.uid() == self.user { Ok(meta) } else { Err(PlaceError::Foreign(name)) }
    }

    fn open(&self) -> Result<Base, PlaceError> {
        #[cfg(target_os = "linux")]
        return linux::base(&self.base);
        #[cfg(not(target_os = "linux"))]
        Err(PlaceError::Unsafe)
    }
}

struct Base {
    dir: File,
    device: u64,
    inode: u64,
    /// In memory, and nobody can take away what somebody else made.
    safe: bool,
}

/// One folder down, without following a link or leaving the file system.
fn step(dir: &File, name: &str) -> io::Result<File> {
    #[cfg(target_os = "linux")]
    return linux::step(dir, name);
    #[cfg(not(target_os = "linux"))]
    Err(io::Error::new(ErrorKind::Unsupported, format!("no memory folder {name} in {dir:?}")))
}

fn create(path: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => Err(e),
        _ => Ok(()),
    }
}

/// A link or a file has the name.
fn link(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR))
}

fn wide(meta: &Metadata) -> bool {
    meta.mode() & 0o777 != 0o700
}

/// The name of the memory folder for the state folder `state`.
fn folder_of(state: &Path) -> io::Result<String> {
    Ok(digest(&fs::metadata(state)?))
}

/// What tells one state folder from any other. A snapshot or a clone of its file system differs only in the device,
/// and that number may also change when a home is mounted again: no owner lives then, since each has a file open there.
fn digest(state: &Metadata) -> String {
    let born = state.created().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).map_or(0, |at| at.as_nanos());
    let mut hash = blake3::Hasher::new();
    hash.update(&state.dev().to_le_bytes()).update(&state.ino().to_le_bytes()).update(&born.to_le_bytes());
    hash.finalize().to_hex()[..32].to_owned()
}
