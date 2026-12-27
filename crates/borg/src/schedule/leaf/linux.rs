//! Never alter a shared group. The launch gate keeps the child single-threaded until placement is
//! verified, and the admitted owner's unreaped child is the only numeric PID we may move.

mod controls;
mod creation;
mod delegation;
mod fd;
mod members;
mod nest;
mod path;
mod scope;
mod sweep;

use std::cell::RefCell;
use std::ffi::CString;
use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt as _;
use std::time::Instant;

use super::{Attempt, Coverage, Look, Reading, Share};
use crate::schedule::protocol::Write;
use crate::schedule::{Backend, Counters, CpuSet, Grant, LeafId, Pending, Process, Reason, Row, platform};

pub(in crate::schedule) use self::creation::Creation;
use self::delegation::refused;
pub(in crate::schedule) use self::nest::Nest;
pub(in crate::schedule) use self::scope::{Manager, Pace, Scope};

/// Guard: a second pass finds what the first one missed; a job that still has other processes after this many
/// starts them faster than borg looks.
const PASSES: u32 = 8;

pub(in crate::schedule) struct Leaf {
    dir: File,
    parent: File,
    origin: Option<File>,
    nested: bool,
    sibling_policy: Option<delegation::Policy>,
    writable: bool,
    name: CString,
    id: LeafId,
    buffer: RefCell<String>,
    peaks: Option<controls::Peaks>,
}

impl Leaf {
    /// The still-gated helper creates the leaf and pins it until go. If the owner dies before
    /// recording its inode, the helper observes EOF and removes the empty leaf itself.
    pub(in crate::schedule) fn create(owner: Process, ticket: u64, sibling: bool, key: blake3::Hash) -> io::Result<Option<Self>> {
        if owner.pid != std::os::unix::process::parent_id() || !owner.alive() {
            return Err(refused("cgroup creation requires the live queue owner"));
        }
        let name = path::name(owner, ticket)?;
        let mut parent = path::creation_parent(0)?;
        if !sibling {
            parent.descend()?;
        } else if parent.origin.is_none() {
            return Err(refused("dedicated cgroup origin changed before creation"));
        }
        if path::parent_key(&parent.id) != key {
            return Err(refused("cgroup parent changed before creation"));
        }
        Self::create_in(parent, name)
    }

    /// Claim only the fresh identity offered by our own launch pipe. A persisted row cannot
    /// authorize control. The supervisor and gated child must still see the same parent: the group of `beside`,
    /// zero for this process.
    pub(in crate::schedule) fn claim(owner: Process, ticket: u64, id: LeafId, beside: u32) -> io::Result<Self> {
        let mut parent = path::creation_parent(beside)?;
        if parent.id.parents != id.parents {
            parent.descend()?;
        }
        parent.id.inode = id.inode;
        if owner.pid != std::process::id() || parent.id != id {
            return Err(refused("cgroup parent changed before placement"));
        }
        let name = path::name(owner, ticket)?;
        let dir = path::named(&parent.dir, &name, &id)?;
        Ok(Self {
            dir,
            parent: parent.dir,
            origin: parent.origin,
            nested: parent.nested,
            sibling_policy: None,
            writable: true,
            name,
            id,
            buffer: RefCell::default(),
            peaks: None,
        })
    }

    /// Pin the termination endpoint before moving any work. Without it a setsid worker could
    /// keep an owned leaf populated indefinitely after the job was cancelled.
    pub(in crate::schedule) fn killer(&self) -> io::Result<Option<File>> {
        if !self.writable || !self.linked() {
            return Err(refused("unverified cgroup termination endpoint"));
        }
        delegation::writer(&self.dir, c"cgroup.kill")
    }

    fn create_in(parent: path::Parent, name: CString) -> io::Result<Option<Self>> {
        let mut buffer = String::new();
        let source = parent.origin.as_ref().unwrap_or(&parent.dir);
        if !delegation::domain(source, &mut buffer) || delegation::writer(&parent.dir, c"cgroup.procs")?.is_none() {
            return Ok(None);
        }
        // A denied mkdir (including ancestor depth/descendant limits) made no change.
        if fd::mkdir(&parent.dir, &name).is_err() {
            return Ok(None);
        }
        let dir = fd::directory(&parent.dir, &name)?;
        let meta = dir.metadata()?;
        let mut id = parent.id;
        id.inode = meta.ino();
        let leaf = Self {
            dir,
            parent: parent.dir,
            origin: parent.origin,
            nested: parent.nested,
            sibling_policy: None,
            writable: true,
            name,
            id,
            buffer: RefCell::new(buffer),
            peaks: None,
        };
        if leaf.usable() {
            Ok(Some(leaf))
        } else {
            leaf.remove()?;
            Ok(None)
        }
    }

    fn usable(&self) -> bool {
        if !self.empty() || !self.linked() {
            return false;
        }
        let useful = {
            let mut buffer = self.buffer.borrow_mut();
            delegation::domain(&self.dir, &mut buffer) && controls::useful(&self.dir, &mut buffer)
        };
        useful && self.pristine_sibling().is_ok()
    }

    fn pristine_sibling(&self) -> io::Result<Option<delegation::Policy>> {
        self.origin.as_ref().map(|origin| delegation::Policy::pristine(origin, &self.dir, &mut self.buffer.borrow_mut())).transpose()
    }

    fn sibling_authorized(&self, policy: Option<&delegation::Policy>) -> bool {
        match (&self.origin, policy) {
            (None, None) => true,
            (Some(origin), Some(policy)) => {
                let inspected = || delegation::clear(origin) && delegation::clear(&self.dir);
                self.linked() && (self.nested || inspected()) && policy.matches(origin, &self.dir, &mut self.buffer.borrow_mut())
            }
            _ => false,
        }
    }

    /// Check lateral placement again immediately before opening the launch gate.
    pub(in crate::schedule) fn launch_authorized(&self) -> bool {
        self.writable && self.sibling_authorized(self.sibling_policy.as_ref())
    }

    /// Open an existing lease for measurement or verified cleanup, not control.
    pub(in crate::schedule) fn open(row: &Row) -> io::Result<Self> {
        let id = row.leaf.as_ref().ok_or_else(|| io::Error::new(ErrorKind::NotFound, "job has no cgroup"))?;
        let name = path::name(row.owner, row.ticket)?;
        Self::reopen(path::reopen(id)?, name, id)
    }

    fn reopen(parent: File, name: CString, id: &LeafId) -> io::Result<Self> {
        let dir = path::named(&parent, &name, id)?;
        Ok(Self {
            dir,
            parent,
            origin: None,
            nested: false,
            sibling_policy: None,
            writable: false,
            name,
            id: id.clone(),
            buffer: RefCell::default(),
            peaks: None,
        })
    }

    pub(in crate::schedule) fn id(&self) -> &LeafId {
        &self.id
    }

    /// As the queue names it.
    pub(in crate::schedule) fn recorded(&self) -> Option<&LeafId> {
        Some(&self.id)
    }

    /// `None` proves the child remains in the inherited group and can use static placement.
    /// An error may mean it moved: close the gate and keep the leaf charged while draining.
    /// Without `soft_limit` the memory of the grant is only reserved: nothing throttles the job at it.
    pub(in crate::schedule) fn place(&mut self, child: Process, grant: &Grant, soft_limit: bool) -> io::Result<Option<Backend>> {
        self.validate_placement(child, grant)?;
        let Ok(policy) = self.pristine_sibling() else {
            self.verify_fallback(child)?;
            return Ok(None);
        };
        let Some(inherited) = placement_affinity(child.pid, &grant.cpu_ids)? else { return Ok(None) };
        let Some(enabled) = self.enter(child, (grant, soft_limit), policy)? else { return Ok(None) };
        let backend = placed_backend(child.pid, &grant.cpu_ids, &inherited, enabled)?;
        if running(Some(self), child, &Grant { backend, ..*grant }) != Coverage::Exact || !self.launch_authorized() {
            return Err(refused("kernel did not confirm initial cgroup placement"));
        }
        Ok(Some(backend))
    }

    /// Places the child of a borrower: with no CPU of its own it keeps the mask it was born with. An error may mean that it
    /// moved.
    pub(in crate::schedule) fn lodge(&self, child: Process) -> io::Result<()> {
        self.validate_source(child)?;
        let entered = self.move_child(child, &fd::writer(&self.dir, c"cgroup.procs")?, None)?;
        if entered && self.member(child) { Ok(()) } else { Err(refused("gated child did not enter the owned cgroup")) }
    }

    /// Gives every process of the job the CPUs `ids` and no others. One that starts meanwhile inherits them, or is
    /// found by the next pass.
    pub(in crate::schedule) fn confine(&self, ids: &CpuSet) -> io::Result<()> {
        for _ in 0..PASSES {
            let mut settled = Ok(true);
            members::each(&self.dir, &mut self.buffer.borrow_mut(), |pid| {
                if let Ok(so_far) = settled {
                    settled = members::confine(pid, ids).map(|held| so_far && held);
                }
            })?;
            if settled? {
                return Ok(());
            }
        }
        Err(refused("the job starts processes faster than they can be placed"))
    }

    fn validate_placement(&self, child: Process, grant: &Grant) -> io::Result<()> {
        if grant.cpu_ids.is_empty() || grant.cpu_ids.len() != grant.current.cpu {
            return Err(refused("initial cgroup placement is no longer verifiable"));
        }
        self.validate_source(child)
    }

    fn validate_source(&self, child: Process) -> io::Result<()> {
        if !self.writable || !self.in_source(child) || !self.empty() || !self.linked() || !owned_child(child) {
            return Err(refused("initial cgroup placement is no longer verifiable"));
        }
        Ok(())
    }

    fn enter(&mut self, child: Process, (grant, soft_limit): (&Grant, bool), mut policy: Option<delegation::Policy>) -> io::Result<Option<(bool, bool)>> {
        let Some(mover) = delegation::writer(&self.dir, c"cgroup.procs")? else { return Ok(None) };
        let enabled = self.initialize_controls(grant, soft_limit)?;
        if let Some(policy) = &mut policy {
            let cpus = enabled.0.then_some(&grant.cpu_ids);
            let high = enabled.1.then(|| controls::memory_bytes(grant.current.memory_mib)).transpose()?;
            if !policy.allow_controls(cpus, high) {
                self.verify_fallback(child)?;
                return Ok(None);
            }
        }
        if !self.move_child(child, &mover, policy.as_ref())? {
            return Ok(None);
        }
        if !self.member(child) {
            return Err(refused("gated child did not enter the owned cgroup"));
        }
        self.sibling_policy = policy;
        Ok(Some(enabled))
    }

    fn initialize_controls(&self, grant: &Grant, soft_limit: bool) -> io::Result<(bool, bool)> {
        let mut buffer = self.buffer.borrow_mut();
        let cpuset = controls::initial_cpus(&self.dir, &grant.cpu_ids, &mut buffer)?;
        let memory = soft_limit && controls::initial_memory(&self.dir, grant.current.memory_mib, &mut buffer)?;
        Ok((cpuset, memory))
    }

    fn move_child(&self, child: Process, mover: &File, policy: Option<&delegation::Policy>) -> io::Result<bool> {
        if !self.in_source(child) {
            return Err(refused("gated child is no longer in the inherited cgroup"));
        }
        // The watcher's earlier permission to try a sibling is not authority to migrate.
        if !self.sibling_authorized(policy) {
            self.verify_fallback(child)?;
            return Ok(false);
        }
        let result = controls::write_value(mover, u64::from(child.pid), &mut self.buffer.borrow_mut());
        match result {
            Ok(()) => Ok(true),
            Err(err) if fd::unavailable(&err) && self.empty() && self.in_source(child) => Ok(false),
            Err(err) => Err(err),
        }
    }

    fn verify_fallback(&self, child: Process) -> io::Result<()> {
        if self.empty() && self.in_source(child) { Ok(()) } else { Err(refused("gated child is no longer proven to be in the inherited cgroup")) }
    }

    pub(in crate::schedule) fn read(&self, name: &'static str, buffer: &mut String) -> io::Result<()> {
        let name = match name {
            "io.stat" => c"io.stat",
            "io.pressure" => c"io.pressure",
            "cgroup.events" => c"cgroup.events",
            "cpu.max" => c"cpu.max",
            "memory.max" => c"memory.max",
            "memory.current" => c"memory.current",
            "memory.stat" => c"memory.stat",
            _ => {
                buffer.clear();
                if name.contains('/') || matches!(name, "." | "..") {
                    return Err(io::Error::new(ErrorKind::InvalidInput, "invalid cgroup interface name"));
                }
                return fd::read(&self.dir, &fd::component(name.as_ref())?, buffer);
            }
        };
        fd::read(&self.dir, name, buffer)
    }

    pub(in crate::schedule) fn limits(&self, policy: &crate::evolution::Policy, pid: u32) -> io::Result<crate::schedule::Limits> {
        platform::job_limits(policy, pid, &mut self.buffer.borrow_mut(), |name, buffer| self.read(name, buffer))
    }

    pub(in crate::schedule) fn sample(&mut self) -> Counters {
        controls::sample(&self.dir, self.buffer.get_mut())
    }

    pub(in crate::schedule) fn interval_peak(&mut self) -> Option<u64> {
        if self.peaks.is_none() {
            self.peaks = controls::Peaks::open(&self.dir).ok();
        }
        self.peaks.as_mut()?.roll()
    }

    /// Read the same controls for competing grants and for descendants after leader exit.
    /// Both sides of an unresolved change remain charged; neither proves exact placement.
    pub(in crate::schedule) fn coverage(&self, grant: &Grant, pending: Option<&Pending>) -> Coverage {
        let mut buffer = self.buffer.borrow_mut();
        let mut result = Coverage::Exact;
        if grant.backend.live_cpu() {
            result = self.mask_coverage(grant, pending, &mut buffer);
            if result.drift() {
                return result;
            }
        }
        if grant.backend.live_memory() {
            let Ok(limit) = controls::memory_bytes(grant.charged(pending).memory_mib) else { return Coverage::Drift };
            let Some(bytes) = controls::scalar(&self.dir, c"memory.high", &mut buffer) else { return Coverage::Drift };
            if bytes > limit {
                return Coverage::Drift;
            }
            if bytes < limit {
                return Coverage::Contained;
            }
        }
        if pending.is_some() { Coverage::Contained } else { result }
    }

    fn mask_coverage(&self, grant: &Grant, pending: Option<&Pending>, buffer: &mut String) -> Coverage {
        let ids = grant.charged_ids(pending);
        let mut exact = true;
        let mut base_intact = grant.current.cpu > grant.base.cpu;
        let covered = controls::check_masks(&self.dir, buffer, |actual| {
            exact &= actual == ids;
            base_intact &= actual.covers(&grant.base_ids);
            ids.covers(&actual)
        });
        if !covered {
            Coverage::Drift
        } else if exact {
            Coverage::Exact
        } else if base_intact {
            Coverage::Recallable
        } else {
            Coverage::Contained
        }
    }

    /// Only a just-published issue from the live owner authorizes this syscall. A reopened leaf,
    /// including one with matching persisted IDs, never acquires the writable capability.
    pub(in crate::schedule) fn apply(&mut self, write: Write<'_>, last: Reading<'_>, attempt: &mut Attempt) -> io::Result<()> {
        let claim = write.claim();
        let grant = &claim.grant;
        let pending = &claim.pending;
        if !self.writable || self.id != claim.leaf || !self.linked() || !grant.permits(pending) {
            return Err(refused("invalid cgroup resize transition"));
        }
        attempt.coverage = running(Some(self), claim.child, grant);
        let recall = attempt.coverage == Coverage::Recallable && pending.to.cpu == grant.base.cpu && matches!(pending.reason, Reason::Waiting | Reason::Budget);
        if attempt.coverage != Coverage::Exact && !recall {
            return Err(refused("kernel no longer matches the confirmed grant"));
        }
        let result = if pending.to.cpu != pending.from.cpu { self.apply_cpus(&write, attempt) } else { self.apply_memory(&write, last, attempt) };
        if placement(Some(self), claim.child, grant) == Coverage::Escaped {
            attempt.coverage = Coverage::Escaped;
        }
        result
    }

    fn before_write(&self, write: &Write<'_>, attempt: &mut Attempt) -> io::Result<()> {
        #[cfg(borg_scheduler_test)]
        crate::schedule::barriers::at("membership")?;
        let claim = write.claim();
        let coverage = placement(Some(self), claim.child, &claim.grant);
        if coverage != Coverage::Exact {
            attempt.coverage = coverage;
            return Err(refused("child left the owned placement before resize"));
        }
        if crate::schedule::run::cancelled().is_some() || !self.linked() {
            return Err(refused("job no longer authorizes control"));
        }
        attempt.sent = true;
        Ok(())
    }

    fn apply_cpus(&mut self, write: &Write<'_>, attempt: &mut Attempt) -> io::Result<()> {
        let ids = &write.claim().pending.cpu_ids;
        controls::check_cpus(ids, platform::affinity(0)?.intersection(&platform::online()?))?;
        let file = fd::writer(&self.dir, c"cpuset.cpus")?;
        self.before_write(write, attempt)?;
        controls::write_cpus(&file, ids, self.buffer.get_mut())
    }

    fn apply_memory(&mut self, write: &Write<'_>, last: Reading<'_>, attempt: &mut Attempt) -> io::Result<()> {
        let pending = &write.claim().pending;
        let file = fd::writer(&self.dir, c"memory.high")?;
        let bytes = controls::memory_bytes(pending.to.memory_mib)?;
        if pending.to.memory_mib < pending.from.memory_mib && !controls::memory_return(&self.dir, bytes, last, self.peaks.as_ref(), self.buffer.get_mut()) {
            return Err(refused("memory return is no longer safe"));
        }
        self.before_write(write, attempt)?;
        controls::write_value(&file, bytes, self.buffer.get_mut())
    }

    pub(in crate::schedule) fn empty(&self) -> bool {
        let mut buffer = self.buffer.borrow_mut();
        match fd::read(&self.dir, c"cgroup.events", &mut buffer) {
            Ok(()) => controls::field(&buffer, "populated") == Some(0),
            // Linux cannot remove a populated group or rename it out of the pinned parent.
            // A missing event file by itself is not evidence that the leaf was removed.
            Err(_) => path::named(&self.parent, &self.name, &self.id).is_err_and(|err| err.kind() == ErrorKind::NotFound),
        }
    }

    pub(in crate::schedule) fn remove(&self) -> io::Result<()> {
        if !self.empty() {
            return Err(refused("owned cgroup is not proven empty"));
        }
        // On gate EOF the helper can clean up first. An absent name is success; a different
        // inode at that name is still an identity error and must never reach rmdir.
        match path::verify(&self.parent, &self.name, &self.id).and_then(|()| self.prune()).and_then(|()| fd::rmdir(&self.parent, &self.name)) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    /// The job may have left groups of its own. Only empty ones can go, innermost first: the
    /// kernel refuses every other `rmdir`. One open directory at a time, however deep they nest.
    fn prune(&self) -> io::Result<()> {
        while let Some(mut name) = fd::subgroup(&self.dir)? {
            let mut parent = self.dir.try_clone()?;
            let removed = loop {
                let dir = match fd::directory(&parent, &name) {
                    Ok(dir) => dir,
                    Err(e) => break Err(e),
                };
                match fd::subgroup(&dir)? {
                    None => break fd::rmdir(&parent, &name),
                    Some(inner) => (parent, name) = (dir, inner),
                }
            };
            match removed {
                // The helper or another owner may be cleaning up too.
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                other => other?,
            }
        }
        Ok(())
    }

    /// Sends `signal` to every process of the job outside the process group `group`.
    pub(in crate::schedule) fn ask(&self, group: libc::pid_t, signal: libc::c_int) -> io::Result<()> {
        members::each(&self.dir, &mut self.buffer.borrow_mut(), |pid| members::ask(&self.dir, pid, group, signal))
    }

    /// The resident memory of all the job's processes together, or None if they cannot all be seen. `share` is kept
    /// from one look at this job to the next.
    pub(in crate::schedule) fn resident_bytes(&self, share: &mut Share) -> Option<u64> {
        let (mut all, mut seen) = (members::Resident::default(), Some(()));
        members::each(&self.dir, &mut self.buffer.borrow_mut(), |pid| seen = seen.and_then(|()| all.add(pid))).ok()?;
        seen?;
        Some(all.bytes(share)).filter(|&bytes| bytes > 0)
    }

    /// Whether one of the job's processes lets a daemon outside do its work. A short one may be missed.
    pub(in crate::schedule) fn runs_client(&self) -> bool {
        let mut found = false;
        // What cannot be listed is no client that was seen.
        let _ = members::each(&self.dir, &mut self.buffer.borrow_mut(), |pid| found = found || members::is_client(pid));
        found
    }

    /// The CPU time the job has used so far, in microseconds. Every cgroup counts it.
    pub(in crate::schedule) fn cpu_used_us(&self) -> Option<u64> {
        let mut buffer = self.buffer.borrow_mut();
        fd::read(&self.dir, c"cpu.stat", &mut buffer).ok()?;
        controls::field(&buffer, "usage_usec")
    }

    /// The CPU time the job has used, and the time some process of it waited for a CPU, in microseconds.
    pub(in crate::schedule) fn strain(&self) -> Option<(u64, u64)> {
        let used = self.cpu_used_us()?;
        Some((used, controls::pressure(&self.dir, c"cpu.pressure", &mut self.buffer.borrow_mut())?))
    }

    /// The memory the job uses now, as the kernel or else its processes count it.
    pub(in crate::schedule) fn memory_bytes(&self, share: &mut Share) -> Option<u64> {
        let counted = controls::scalar(&self.dir, c"memory.current", &mut self.buffer.borrow_mut());
        counted.or_else(|| self.resident_bytes(share))
    }

    fn linked(&self) -> bool {
        path::verify(&self.parent, &self.name, &self.id).is_ok()
    }

    fn member(&self, child: Process) -> bool {
        self.contains(&self.dir, child, true)
    }

    fn in_source(&self, child: Process) -> bool {
        self.contains(self.origin.as_ref().unwrap_or(&self.parent), child, false)
    }

    fn contains(&self, dir: &File, child: Process, subtree: bool) -> bool {
        let mut buffer = self.buffer.borrow_mut();
        let members = if fd::read(dir, c"cgroup.procs", &mut buffer).is_ok() { buffer.as_str() } else { "" };
        belongs_to(dir, child, members, subtree)
    }
}

/// A taskset-style mask is not a cgroup control. Narrowing spends no extra lanes, but a
/// widened mask may be inherited by workers that outlive or diverge from their leader.
fn affinity(child: Process, grant: &Grant) -> Coverage {
    if !matches!(grant.backend, Backend::Affinity | Backend::CgroupAffinity) {
        return Coverage::Exact;
    }
    match platform::affinity(child.pid) {
        Ok(actual) if grant.cpu_ids.covers(&actual) => Coverage::Exact,
        Ok(_) => Coverage::Escaped,
        Err(_) if child.alive() => Coverage::Drift,
        Err(_) => Coverage::Ended,
    }
}

/// What a view keeps of a job from one look to the next.
#[derive(Default)]
pub(in crate::schedule) struct Sight(Share);

impl Sight {
    pub(in crate::schedule) fn look(&mut self, row: &Row) -> Option<Look> {
        let leaf = Leaf::open(row).ok()?;
        let begun = Instant::now();
        let cpu_used_us = leaf.cpu_used_us();
        let done = Instant::now();
        Some(Look { begun, done, cpu_used_us, memory_bytes: leaf.memory_bytes(&mut self.0) })
    }
}

pub(super) fn placement(leaf: Option<&Leaf>, child: Process, grant: &Grant) -> Coverage {
    let mask = affinity(child, grant);
    if mask == Coverage::Escaped {
        return mask;
    }
    if let Some(leaf) = leaf
        && !leaf.member(child)
    {
        // A concurrent exit is not proof of an escape. A live task outside the owned
        // hierarchy could already have forked workers there, even if it returns later.
        return if child.alive() { Coverage::Escaped } else { Coverage::Ended };
    }
    mask
}

/// One running-job readback for sampling, pre-write validation and receipt confirmation.
pub(in crate::schedule) fn running(leaf: Option<&Leaf>, child: Process, grant: &Grant) -> Coverage {
    super::retained(leaf, Some(child), grant, None)
}

/// No command has started yet. Even a narrower launch mask would misstate the initial grant.
pub(in crate::schedule) fn ready(leaf: Option<&Leaf>, child: Process, grant: &Grant) -> bool {
    if let Some(leaf) = leaf
        && !leaf.member(child)
    {
        return false;
    }
    if matches!(grant.backend, Backend::Affinity | Backend::CgroupAffinity) && platform::affinity(child.pid).ok() != Some(grant.cpu_ids) {
        return false;
    }
    super::retained(leaf, None, grant, None) == Coverage::Exact && leaf.is_none_or(Leaf::launch_authorized)
}

// The shared group's process list is a live iteration. A missing PID isn't proof that the
// gated helper moved. Require positive membership evidence and the same live process for both
// initial placement and subsequent controls; never authorize merely because a read failed.
fn belongs_to(dir: &File, child: Process, members: &str, subtree: bool) -> bool {
    let listed = members.lines().any(|line| line.parse::<u32>() == Ok(child.pid));
    (listed || path::contains_pid(dir, child.pid, subtree)) && child.alive()
}

fn placement_affinity(pid: u32, ids: &CpuSet) -> io::Result<Option<CpuSet>> {
    let inherited = match platform::affinity(pid) {
        Err(err) if fd::unavailable(&err) || err.raw_os_error() == Some(libc::ENOSYS) => return Ok(None),
        result => result?,
    };
    let eligible = platform::affinity(0)?.intersection(&platform::online()?);
    controls::check_cpus(ids, inherited.intersection(&eligible))?;
    Ok(Some(inherited))
}

fn placed_backend(pid: u32, ids: &CpuSet, inherited: &CpuSet, enabled: (bool, bool)) -> io::Result<Backend> {
    let (cpuset, memory) = enabled;
    if cpuset {
        controls::check_cpus(ids, platform::affinity(pid)?)?;
        return Ok(if memory { Backend::CgroupCpuset } else { Backend::Cpuset });
    }
    let pinned = platform::pin(pid, ids)? == Backend::Affinity;
    if !pinned && !platform::affinity(pid)?.difference(inherited).is_empty() {
        return Err(refused("cgroup migration widened inherited affinity"));
    }
    Ok(match (memory, pinned) {
        (true, true) => Backend::CgroupAffinity,
        (true, false) => Backend::Cgroup,
        (false, true) => Backend::Affinity,
        (false, false) => Backend::Advisory,
    })
}

fn owned_child(child: Process) -> bool {
    // The supervisor keeps this child unreaped until after all possible control operations.
    crate::procs::stat(child.pid).is_some_and(|(_, parent, birth)| parent == std::process::id() && birth == child.birth)
}

/// No process operation is authorized by a persisted PID. Only the recorded inode can be retired.
pub(in crate::schedule) fn remove_retired(owner: Process, ticket: u64, id: &LeafId) -> io::Result<()> {
    let reopen = || Leaf::reopen(path::reopen(id)?, path::name(owner, ticket)?, id);
    match reopen() {
        Ok(leaf) => leaf.remove(),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Release only once the leaf is proven empty or absent in the original visible hierarchy.
pub(in crate::schedule) fn retains(row: &Row) -> bool {
    match Leaf::open(row) {
        Ok(leaf) => !leaf.empty(),
        Err(err) => err.kind() != ErrorKind::NotFound,
    }
}

#[cfg(test)]
mod tests;
