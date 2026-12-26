//! Memory control for an ordinary user. What restricts a move beside the inherited group cannot be
//! inspected without privileges, but nothing below that group can leave its restrictions. A group
//! that holds processes cannot share out memory, so Borg first moves itself, and only itself, into
//! a room of its own below. The gated helper is born there; the job's group then stands beside it.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use super::delegation::{self, refused};
use super::{controls, fd, path};
use crate::runner::run_capped;
use crate::schedule::{platform, report};

/// Controllers a job's group can use, if they were delegated to this group at all.
const WANTED: [&str; 2] = ["memory", "cpuset"];

/// Guard: a service manager that does not answer costs live control, not the job.
const MANAGER_WAIT: Duration = Duration::from_secs(2);

/// Undone on drop. A killed owner cannot do that: its service manager removes the whole service.
pub(in crate::schedule) struct Nest {
    site: Site,
    room: File,
    name: CString,
    /// What Borg itself switched on, outermost first.
    shared: Vec<(File, &'static str)>,
}

impl Nest {
    /// `None` changed nothing. An error means that the move could not be undone, so nothing may start.
    pub(in crate::schedule) fn enter() -> io::Result<Option<Self>> {
        let mut buffer = String::new();
        let Some(site) = Site::dedicated(&mut buffer) else { return Ok(None) };
        let name = path::room(std::process::id())?;
        if fd::mkdir(&site.origin, &name).is_err() {
            return Ok(None);
        }
        let room = fd::directory(&site.origin, &name)?;
        let mut nest = Self { site, room, name, shared: Vec::new() };
        if nest.settle(&mut buffer).is_ok() {
            return Ok(Some(nest));
        }
        let undone = nest.undo(&mut buffer);
        std::mem::forget(nest);
        undone.map(|()| None)
    }

    fn settle(&mut self, buffer: &mut String) -> io::Result<()> {
        controls::write_value(&fd::writer(&self.room, c"cgroup.procs")?, u64::from(std::process::id()), buffer)?;
        if !path::contains_pid(&self.room, std::process::id(), false) || !vacant(&self.site.origin, buffer) {
            return Err(refused("inherited group is not empty after the owner moved"));
        }
        for (dir, name) in self.site.missing(buffer)? {
            fd::write(&fd::writer(&dir, c"cgroup.subtree_control")?, &format!("+{name}"))?;
            let confirmed = listed(&dir, c"cgroup.subtree_control", name, buffer);
            self.shared.push((dir, name));
            if !confirmed {
                return Err(refused("delegated controller was not shared"));
            }
        }
        Ok(())
    }

    /// Never while a job's group is left: without the controller its workers would lose their limit.
    fn undo(&mut self, buffer: &mut String) -> io::Result<()> {
        if subgroups(&self.site.origin)? != 1 {
            return Err(refused("the owner's group is not the only one left"));
        }
        while let Some((dir, name)) = self.shared.last() {
            fd::write(&fd::writer(dir, c"cgroup.subtree_control")?, &format!("-{name}"))?;
            self.shared.pop();
        }
        controls::write_value(&fd::writer(&self.site.origin, c"cgroup.procs")?, u64::from(std::process::id()), buffer)?;
        fd::rmdir(&self.site.origin, &self.name)
    }
}

impl Drop for Nest {
    fn drop(&mut self) {
        if let Err(e) = self.undo(&mut String::new()) {
            report(format_args!("owner group cleanup unconfirmed: {e}"));
        }
    }
}

/// A service that exists for this one process, and the group in it where Borg was started.
struct Site {
    service: File,
    origin: File,
    controllers: Vec<&'static str>,
}

impl Site {
    /// The service manager started exactly this PID, gave the service to this user to divide, and
    /// nobody divided it or joined it yet.
    fn dedicated(buffer: &mut String) -> Option<Self> {
        let started = std::env::var("SYSTEMD_EXEC_PID").is_ok_and(|pid| pid.parse() == Ok(std::process::id()));
        let parent = path::creation_parent(0).ok()?;
        let (service, nested) = (parent.dir, parent.nested);
        let origin = parent.origin.filter(|_| started && !nested)?;
        // A verified move beside the group needs none of this.
        if delegation::clear(&origin) || !private(&service, &origin, buffer) {
            return None;
        }
        let given = delegated()?;
        let given = |name: &str| given.split_ascii_whitespace().any(|entry| entry == name);
        let controllers: Vec<_> = WANTED.into_iter().filter(|name| given(name) && listed(&service, c"cgroup.controllers", name, buffer)).collect();
        controllers.contains(&"memory").then_some(Self { service, origin, controllers })
    }

    /// Outermost first: a group can only share what it was given.
    fn missing(&self, buffer: &mut String) -> io::Result<Vec<(File, &'static str)>> {
        let mut missing = Vec::new();
        for dir in [&self.service, &self.origin] {
            for &name in &self.controllers {
                if !listed(dir, c"cgroup.subtree_control", name, buffer) {
                    missing.push((dir.try_clone()?, name));
                }
            }
        }
        Ok(missing)
    }
}

/// What the service manager says it delegated to exactly this process in exactly this group. Neither
/// owning the directory nor a visible controller proves that: a shared slice can have both.
fn delegated() -> Option<String> {
    let (mount, member) = platform::cgroup(std::process::id())?;
    let service = Path::new("/").join(member.parent()?.strip_prefix(mount).ok()?);
    let personal = service.iter().any(|part| part.as_encoded_bytes().starts_with(b"user@"));
    let mut ask = Command::new("systemctl");
    ask.arg(if personal { "--user" } else { "--system" });
    ask.args(["show", "--property=Type,Restart,RestartForceExitStatus,Delegate,DelegateControllers,DelegateSubgroup,MainPID,ControlGroup", "--"])
        .arg(service.file_name()?);
    let answer = String::from_utf8(run_capped(ask, None, MANAGER_WAIT)?).ok()?;
    let value = |key: &str| answer.lines().find_map(|line| line.split_once('=').filter(|(name, _)| *name == key).map(|(_, value)| value));
    // A unit that runs more than one command would find the group of a killed owner still divided.
    let single = value("Type") != Some("oneshot") && value("Restart") == Some("no") && value("RestartForceExitStatus") == Some("");
    let ours = single
        && value("Delegate") == Some("yes")
        && value("DelegateSubgroup") == Some("borg-origin")
        && value("MainPID")?.parse() == Ok(std::process::id())
        && value("ControlGroup") == service.to_str();
    value("DelegateControllers").filter(|_| ours).map(str::to_owned)
}

fn private(service: &File, origin: &File, buffer: &mut String) -> bool {
    // SAFETY: geteuid has no preconditions and cannot fail.
    let user = unsafe { libc::geteuid() };
    let owned = |dir: &File| dir.metadata().is_ok_and(|meta| meta.uid() == user);
    let undivided = |buffer: &mut String| fd::read(origin, c"cgroup.subtree_control", buffer).is_ok() && buffer.trim_ascii().is_empty();
    owned(service)
        && owned(origin)
        && delegation::domain(origin, buffer)
        && vacant(service, buffer)
        && alone(origin, buffer)
        && undivided(buffer)
        && matches!((subgroups(service), subgroups(origin)), (Ok(1), Ok(0)))
}

fn listed(dir: &File, file: &CStr, name: &str, buffer: &mut String) -> bool {
    fd::read(dir, file, buffer).is_ok() && buffer.split_ascii_whitespace().any(|entry| entry == name)
}

fn alone(dir: &File, buffer: &mut String) -> bool {
    fd::read(dir, c"cgroup.procs", buffer).is_ok() && buffer.trim_ascii().parse() == Ok(std::process::id())
}

fn vacant(dir: &File, buffer: &mut String) -> bool {
    fd::read(dir, c"cgroup.procs", buffer).is_ok() && buffer.is_empty()
}

fn subgroups(dir: &File) -> io::Result<usize> {
    let mut count = 0;
    for entry in fd::entries(dir)? {
        match entry?.file_type() {
            Ok(kind) => count += usize::from(kind.is_dir()),
            // Gone between listing and reading.
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(count)
}
