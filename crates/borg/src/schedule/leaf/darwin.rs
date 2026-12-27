//! A job on macOS. The kernel has no group for its processes, so they are looked for (tree.rs) and asked one by one for
//! what they use. Nothing here confines them or sends them a signal: Borg ends the process group of the command, and leaves
//! alone what left it.
//!
//! **Memory** is the sum of what the system charges each process for (`ri_phys_footprint`): files that are mapped count
//! for nobody, but memory that processes share, also after a fork, counts in full for each. So a job can look bigger than
//! it is, never smaller for that reason.
//!
//! Costs: a look asks for every process of the machine who its parent is, then for the times and the memory of the job's
//! own: under a millisecond for 900 processes. The owner looks once a second while the command runs, and at its end.

use std::io;
use std::time::{Duration, Instant};

use super::Look;
use super::tree::{Listed, Member, Time, Tree};
use crate::schedule::{Backend, Counters, CpuSet, Grant, LeafId, Pending, Process, Row, daemon, run};

/// Guard: how often the owner of a job looks for its processes while the command runs.
const LOOK: Duration = Duration::from_secs(1);
/// Guard: a look during which a process ended counts for nothing, as its time may be in two places. After this many the
/// next look has to do.
const PASSES: u32 = 4;
/// The processes of one job, from one look to the next.
pub(in crate::schedule) struct Leaf {
    tree: Tree,
    looked: Option<Instant>,
    seen: Option<Seen>,
}

/// What a look found beside the CPU time.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::schedule) struct Seen {
    /// Of all the job's processes together. None if one of them hides it, or nobody was there.
    pub memory: Option<u64>,
    /// One of them lets a daemon outside do its work.
    pub client: bool,
}

fn unavailable() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "job cgroups are unavailable")
}

impl Leaf {
    /// `root` is the command, a child of the borg `owner`.
    pub(in crate::schedule) fn of(owner: Process, root: Process) -> Self {
        Self { tree: Tree::new(root, owner.pid), looked: None, seen: None }
    }

    pub(in crate::schedule) fn create(_owner: Process, _ticket: u64, _sibling: bool, _key: blake3::Hash) -> io::Result<Option<Self>> {
        Err(unavailable())
    }

    pub(in crate::schedule) fn claim(_owner: Process, _ticket: u64, _id: LeafId, _beside: u32) -> io::Result<Self> {
        Err(unavailable())
    }

    pub(in crate::schedule) fn killer(&self) -> io::Result<Option<std::fs::File>> {
        Err(unavailable())
    }

    pub(in crate::schedule) fn open(row: &Row) -> io::Result<Self> {
        row.child.map(|root| Self::of(row.owner, root)).ok_or_else(unavailable)
    }

    /// No cgroup has this one.
    pub(in crate::schedule) fn id(&self) -> &LeafId {
        static NONE: LeafId = LeafId { device: 0, root: 0, parents: Vec::new(), inode: 0 };
        &NONE
    }

    /// The queue names the command, which is enough to find the others.
    pub(in crate::schedule) fn recorded(&self) -> Option<&LeafId> {
        None
    }

    pub(in crate::schedule) fn place(&self, _child: Process, _grant: &Grant, _soft_limit: bool) -> io::Result<Option<Backend>> {
        Err(unavailable())
    }

    pub(in crate::schedule) fn read(&self, _name: &'static str, buffer: &mut String) -> io::Result<()> {
        buffer.clear();
        Err(unavailable())
    }

    /// The CPU time so far, or nothing at all between two looks.
    pub(in crate::schedule) fn sample(&mut self) -> Counters {
        let running = listed(self.tree.root().pid).is_some_and(|root| root.live);
        if running && self.looked.is_some_and(|last| last.elapsed() < LOOK) {
            return Counters::default();
        }
        Counters { cpu_usage_us: self.look(), ..Counters::default() }
    }

    /// Whether everything the job did was seen, as far as can be told.
    pub(in crate::schedule) fn whole(&self) -> bool {
        !self.tree.partial()
    }

    /// Looks at all of the job's processes now. Returns their CPU time in microseconds, if they all tell it.
    fn look(&mut self) -> Option<u64> {
        self.looked = Some(Instant::now());
        self.seen = None;
        let members = (0..PASSES).find_map(|_| self.pass())?;
        self.tree.take(members).and_then(micros)
    }

    /// None if one of them ended meanwhile and was waited for: its parent may have its time by now. Memory has no such
    /// trouble: what is gone needs none.
    fn pass(&mut self) -> Option<Vec<Member>> {
        let mut members = self.members()?;
        let mut memory = Some(0_u64);
        for member in &mut members {
            let usage = usage(member.listed.pid);
            member.used = usage.map(|usage| Time {
                own: usage.ri_user_time.saturating_add(usage.ri_system_time),
                children: usage.ri_child_user_time.saturating_add(usage.ri_child_system_time),
            });
            if member.listed.live {
                let bytes = usage.map(|usage| usage.ri_phys_footprint).or_else(|| listed(member.listed.pid).is_none_or(|now| !now.live).then_some(0));
                memory = memory.zip(bytes).map(|(sum, bytes)| sum.saturating_add(bytes));
            }
        }
        let client = self.seen.is_some_and(|seen| seen.client) || members.iter().any(|member| member.listed.live && member.listed.client);
        self.seen = Some(Seen { memory: memory.filter(|&bytes| bytes > 0), client });
        members.iter().all(there).then_some(members)
    }

    fn members(&self) -> Option<Vec<Member>> {
        Some(self.tree.members(&all()?, birth))
    }

    pub(in crate::schedule) fn interval_peak(&mut self) -> Option<u64> {
        None
    }

    /// Nothing here holds a process, so none can leave its place.
    pub(in crate::schedule) fn coverage(&self, _grant: &Grant, _pending: Option<&Pending>) -> super::Coverage {
        super::Coverage::Exact
    }

    pub(in crate::schedule) fn apply(
        &mut self,
        _write: crate::schedule::protocol::Write<'_>,
        _last: super::Reading<'_>,
        _attempt: &mut super::Attempt,
    ) -> io::Result<()> {
        Err(unavailable())
    }

    /// Nobody knows. The end of a job is that of the command's process group, as run.rs looks at it: what left that group
    /// neither gets a signal nor holds the job up.
    pub(in crate::schedule) fn empty(&self) -> bool {
        true
    }

    /// Asks nobody. A number is all there is to send a signal to, and it may be another process by then (tree.rs).
    pub(in crate::schedule) fn ask(&self, _group: libc::pid_t, _signal: libc::c_int) -> io::Result<()> {
        Ok(())
    }

    /// What the last look found, once: whoever asks more often than that must not take it for a new one.
    pub(in crate::schedule) fn seen(&mut self) -> Option<Seen> {
        self.seen.take()
    }

    /// The command starts now. What was there before was only borg, waiting to become it.
    pub(in crate::schedule) fn begin(&mut self) {
        (self.looked, self.seen) = (None, None);
    }

    pub(in crate::schedule) fn lodge(&self, _child: Process) -> io::Result<()> {
        Err(unavailable())
    }

    pub(in crate::schedule) fn confine(&self, _ids: &CpuSet) -> io::Result<()> {
        Err(unavailable())
    }

    pub(in crate::schedule) fn strain(&self) -> Option<(u64, u64)> {
        None
    }

    /// There is nothing to remove.
    pub(in crate::schedule) fn remove(&self) -> io::Result<()> {
        Ok(())
    }
}

/// What a view keeps of a job from one look to the next: who its processes were.
#[derive(Default)]
pub(in crate::schedule) struct Sight(Option<Leaf>);

impl Sight {
    pub(in crate::schedule) fn look(&mut self, row: &Row) -> Option<Look> {
        if self.0.as_ref().map(|leaf| leaf.tree.root()) != row.child {
            self.0 = Leaf::open(row).ok();
        }
        let leaf = self.0.as_mut()?;
        let begun = Instant::now();
        // Nobody there is not a job that used nothing.
        let cpu_used_us = leaf.look().filter(|_| !leaf.tree.vacant());
        Some(Look { begun, done: Instant::now(), cpu_used_us, memory_bytes: leaf.seen.and_then(|seen| seen.memory) })
    }
}

/// Every process of the machine.
fn all() -> Option<Vec<Listed>> {
    /// Method: processes that start between the count and the list.
    const MORE: usize = 64;
    // SAFETY: a null buffer of no size asks for the number of processes only.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let mut pids: Vec<libc::pid_t> = vec![0; usize::try_from(count).ok()?.saturating_add(MORE)];
    loop {
        let bytes = libc::c_int::try_from(size_of_val(pids.as_slice())).ok()?;
        // SAFETY: libproc writes at most `bytes` bytes of pid_t values to the allocated buffer.
        let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        let count = usize::try_from(count).ok().filter(|&count| count > 0)?;
        if count < pids.len() {
            pids.truncate(count);
            return Some(pids.into_iter().filter_map(|pid| listed(u32::try_from(pid).ok()?)).collect());
        }
        pids.resize(count.checked_mul(2)?, 0);
    }
}

/// None for one that is gone. It tells of every user's processes, but not when they started.
fn listed(pid: u32) -> Option<Listed> {
    // SAFETY: a plain C struct of integers and characters, all zeroes valid.
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(size_of::<libc::proc_bsdshortinfo>()).ok()?;
    // SAFETY: proc_pidinfo fills at most `size` bytes of the struct; arg 1 includes those that ended.
    let n = unsafe { libc::proc_pidinfo(libc::pid_t::try_from(pid).ok()?, libc::PROC_PIDT_SHORTBSDINFO, 1, (&raw mut info).cast(), size) };
    let name = info.pbsi_comm.map(libc::c_char::cast_unsigned);
    let name = name.split(|&byte| byte == 0).next().and_then(|name| std::str::from_utf8(name).ok());
    (n == size).then_some(Listed {
        pid,
        parent: info.pbsi_ppid,
        group: info.pbsi_pgid,
        live: info.pbsi_status != libc::SZOMB,
        client: name.is_some_and(daemon::client),
    })
}

/// When it started. None if it is gone or has the rights of another user.
fn birth(pid: u32) -> Option<u64> {
    run::identity(pid).ok().map(|process| process.birth)
}

/// Whether it still has its number. Asked in this order: one that is listed after it did not say when it started was
/// there, and hides it.
fn there(member: &Member) -> bool {
    let same = birth(member.listed.pid).is_none_or(|birth| birth == member.birth);
    same && listed(member.listed.pid).is_some()
}

/// None if it is gone or has the rights of another user.
fn usage(pid: u32) -> Option<libc::rusage_info_v4> {
    // SAFETY: a plain C struct of integers, all zeroes valid.
    let mut usage: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    // SAFETY: with this flavor the kernel fills a struct of just this type, whose address it takes in place of a pointer
    // to one.
    let result = unsafe { libc::proc_pid_rusage(libc::pid_t::try_from(pid).ok()?, libc::RUSAGE_INFO_V4, (&raw mut usage).cast()) };
    (result == 0).then_some(usage)
}

/// `mach_timebase_info_data_t`: a tick lasts `numer / denom` nanoseconds.
#[derive(Default)]
#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

// SAFETY: as `<mach/mach_time.h>` declares it, in the system library that every program has. The libc crate has it too, but
// deprecated.
unsafe extern "C" {
    fn mach_timebase_info(info: *mut Timebase) -> libc::c_int;
}

/// The kernel counts CPU time in ticks of its own clock.
fn micros(ticks: u64) -> Option<u64> {
    /// Derived: nanoseconds in a microsecond.
    const NS_PER_US: u128 = 1000;
    let mut base = Timebase::default();
    // SAFETY: the call only fills the struct.
    if unsafe { mach_timebase_info(&raw mut base) } != libc::KERN_SUCCESS {
        return None;
    }
    let ns = (u128::from(ticks) * u128::from(base.numer)).checked_div(u128::from(base.denom))?;
    u64::try_from(ns / NS_PER_US).ok()
}

#[cfg(test)]
mod tests;
