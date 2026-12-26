//! The empty groups of dead owners. An owner removes the group of its job, also after a stop signal. Killed, it
//! cannot: its watchdog ends the job, and the next job of the same queue removes the group (store.rs `cleanup`).
//! Nobody does once that queue is gone, as with a temporary home, so every launch looks beside its own group.
//!
//! Only a name that Borg gives, only this user's, only an empty one, and only when no process of the machine has the
//! number in it. The kernel itself refuses to remove a group that has processes or groups of its own.

use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt as _;

use super::{controls, fd, path};
use crate::schedule::{Process, place};

/// Guard: groups one launch removes. The next one goes on.
const AT_ONCE: usize = 64;

struct Left {
    owner: u32,
    name: CString,
    inode: u64,
}

/// One listing of `parent`. Only with a group to remove, one pass over the machine's processes.
pub(super) fn sweep(parent: &File) -> io::Result<()> {
    // A process namespace hides the processes outside of it.
    if !place::shared() {
        return Ok(());
    }
    let mut left = abandoned(parent)?;
    spare_the_living(&mut left)?;
    for group in left {
        let same = |dir: File| Ok(dir.metadata()?.ino() == group.inode);
        match fd::directory(parent, &group.name).and_then(same).and_then(|same| if same { fd::rmdir(parent, &group.name) } else { Ok(()) }) {
            // Somebody else was faster, or it is not empty after all.
            Err(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ResourceBusy | ErrorKind::DirectoryNotEmpty) => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// The empty groups whose owner has no process of its number here.
fn abandoned(parent: &File) -> io::Result<Vec<Left>> {
    let user = place::user();
    let mut buffer = String::new();
    let mut left = Vec::new();
    for entry in fd::entries(parent)? {
        let entry = entry?;
        let Some(owner) = owner(&entry.file_name()).filter(|&pid| gone(pid)) else { continue };
        let name = fd::component(&entry.file_name())?;
        let Ok(dir) = fd::directory(parent, &name) else { continue };
        let meta = dir.metadata()?;
        let empty = fd::read(&dir, c"cgroup.events", &mut buffer).is_ok() && controls::field(&buffer, "populated") == Some(0);
        if empty && meta.uid() == user {
            left.push(Left { owner, name, inode: meta.ino() });
        }
        if left.len() == AT_ONCE {
            break;
        }
    }
    Ok(left)
}

/// The number in a name of [`path::name`], and in no other.
fn owner(name: &OsStr) -> Option<u32> {
    let (pid, ticket) = name.to_str()?.strip_prefix("borg-")?.split_once('-')?;
    let (pid, ticket) = (pid.parse().ok()?, ticket.parse().ok()?);
    let given = path::name(Process { pid, birth: 0 }, ticket).ok()?;
    (given.as_bytes() == name.as_encoded_bytes()).then_some(pid)
}

fn gone(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return false };
    // SAFETY: signal 0 only asks whether the process is there.
    (unsafe { libc::kill(pid, 0) }) != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// An owner in a sandbox wrote the number it has there. Any process with that number in any namespace keeps the group,
/// and so does a process that cannot be read.
fn spare_the_living(left: &mut Vec<Left>) -> io::Result<()> {
    if left.is_empty() {
        return Ok(());
    }
    for entry in std::fs::read_dir("/proc")? {
        let entry = entry?;
        if entry.file_name().to_str().is_none_or(|name| name.parse::<u32>().is_err()) {
            continue;
        }
        match std::fs::read(entry.path().join("status")) {
            // The name in it can be any bytes: the kernel cuts it, also inside a character.
            Ok(status) => {
                let status = String::from_utf8_lossy(&status);
                let numbers = numbers(&status).ok_or(ErrorKind::InvalidData)?;
                left.retain(|group| !numbers.split_ascii_whitespace().any(|n| n.parse() == Ok(group.owner)));
            }
            // It ended meanwhile.
            Err(e) if e.kind() == ErrorKind::NotFound || e.raw_os_error() == Some(libc::ESRCH) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The numbers a process has, in the machine's namespace first.
fn numbers(status: &str) -> Option<&str> {
    status.lines().find_map(|line| line.strip_prefix("NSpid:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_name_that_borg_gives_a_job_names_an_owner() {
        assert_eq!(owner(OsStr::new("borg-1346440-1")), Some(1_346_440));
        for name in
            ["borg-12-owner", "borg-origin", "borg-0-1", "borg-12-0", "borg-012-1", "borg-12-01", "borg-+12-1", "borg-12-1.scope", "borg-12", "xborg-12-1"]
        {
            assert_eq!(owner(OsStr::new(name)), None, "{name}");
        }
    }

    #[test]
    fn this_process_is_not_gone_and_has_its_number_in_every_list() {
        assert!(!gone(std::process::id()));
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        assert!(numbers(&status).unwrap().split_ascii_whitespace().any(|n| n.parse() == Ok(std::process::id())));
        assert_eq!(numbers("Name:\tx\nNSpid:\t812\t5\n"), Some("\t812\t5"));
        let left = |owner| Left { owner, name: c"x".into(), inode: 0 };
        let mut groups = vec![left(std::process::id())];
        spare_the_living(&mut groups).unwrap();
        assert!(groups.is_empty());
    }
}
