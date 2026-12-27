//! Own the launch gate, process group and leader's wait status. Scheduling policy and reservations
//! belong to the supervisor callbacks, not to the OS wrapper.

mod child;
mod process;

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write as _};
use std::sync::atomic::{AtomicI32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::protocol::{self, Go, Over, Push};
use super::{Demand, LeafId, Process, report};
use crate::evolution::Guard;
use crate::runner::Watchdog;

pub(super) use child::{launch, program};
#[cfg(target_os = "macos")]
pub(super) use process::identity;

/// Method: cancellation, admission, lock and receipt polling bound the delay to the next observation.
pub(super) const POLL: Duration = Duration::from_millis(50);

/// Method: half-second pressure samples share one supervisor and status cadence.
pub(super) const TICK: Duration = Duration::from_millis(500);
/// Guard: time to end by themselves for processes that outlived the command, and again for all that
/// were asked to end, before they are killed.
pub(super) const STOP_GRACE: Duration = Duration::from_secs(2);
static SIGNAL: AtomicI32 = AtomicI32::new(0);

extern "C" fn record_signal(signal: libc::c_int) {
    let _ = SIGNAL.compare_exchange(0, signal, Ordering::Relaxed, Ordering::Relaxed);
}

/// Install once, before admission. In particular SIGCHLD must not auto-reap the group leader.
pub(super) fn trap() {
    // SAFETY: the handler only touches a lock-free atomic; SIGCHLD default preserves wait status.
    unsafe {
        crate::reexec::on_signals(&[libc::SIGINT, libc::SIGTERM, libc::SIGHUP], record_signal);
        libc::signal(libc::SIGCHLD, libc::SIG_DFL);
    }
}

pub(super) fn cancelled() -> Option<i32> {
    let signal = SIGNAL.load(Ordering::Relaxed);
    (signal != 0).then_some(signal)
}

/// What the watchdog holds for the job.
pub(super) struct Hold {
    /// Kills the whole tree.
    pub killer: Option<File>,
    /// The claim on the share (claims.rs). Dropped once the watchdog has its own.
    pub claim: Option<File>,
}

pub(super) trait Supervisor {
    /// Puts the gated `child` where its own group shall be made. Returns a process that stays there, zero for this one.
    fn lodge(&mut self, child: u32) -> io::Result<u32>;
    fn prepare(&mut self, child: Process, leaf: Option<LeafId>) -> io::Result<Hold>;
    /// The caller's empty `fence` receives E and must outlive the returned permission.
    fn start<'e>(&mut self, child: Process, watched: bool, fence: &'e mut Option<Guard>) -> io::Result<(Instant, Go<'e>)>;
    /// The command's permission is spent: from here on it runs.
    fn launched(&mut self);
    fn tick(&mut self, leader_live: bool);
    /// The command itself ended, `stopped` if a stop signal was passed on to it before. Its group may live on.
    fn exited(&mut self, stopped: bool);
    fn draining(&mut self);
    fn empty(&self) -> bool;
    /// Passes `signal` on to the job's processes that left its process group `group`.
    fn ask(&self, group: libc::pid_t, signal: libc::c_int);
    /// The job's process group still works although its tree is empty.
    fn strayed(&mut self);
}

pub(super) struct Exit {
    pub status: i32,
    pub launched: bool,
    pub cancelled: bool,
    pub wall_ms: u64,
    /// Lower bound from the last live observation; a long poll is not evidence of speedup.
    pub last_live_ms: u64,
    pub cpu_ms: Option<u64>,
    pub peak_mib: Option<u64>,
}

impl Exit {
    fn before_go(signal: i32) -> Self {
        Self { status: 128 + signal, launched: false, cancelled: true, wall_ms: 0, last_live_ms: 0, cpu_ms: None, peak_mib: None }
    }
}

pub(super) fn execute(argv: &[OsString], ticket: u64, demand: Demand, supervisor: &mut impl Supervisor) -> io::Result<Exit> {
    if let Some(signal) = cancelled() {
        return Ok(Exit::before_go(signal));
    }
    let subreaper = process::subreaper();
    let (mut child, permit, mut errors) = child::spawn(argv, ticket, demand)?;
    let mut leader = Leader::new(&mut child, subreaper)?;
    // Drop the permit before the leader guard on every failed preparation path.
    let mut gate = permit;
    let identity = leader.prepare_launch(supervisor, ticket, (&mut gate, &mut errors))?;
    if let Some(signal) = cancelled() {
        return Ok(Exit::before_go(signal));
    }
    let mut fence = None;
    let (started, go) = supervisor.start(identity, leader.watchdog.is_some(), &mut fence)?;
    if let Some(signal) = cancelled() {
        return Ok(Exit::before_go(signal));
    }
    child::release(gate, go)?;
    supervisor.launched();
    drop(fence);
    let (status, last_live) = supervise(&mut leader, identity, ticket, supervisor, started)?;
    let wall_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let last_live_ms = u64::try_from(last_live.duration_since(started).as_millis()).unwrap_or(u64::MAX);
    let usage = leader.finish();
    let cancelled = cancelled().is_some();
    let (status, launched) = child::outcome(errors, status);
    Ok(Exit {
        status,
        launched,
        cancelled,
        wall_ms,
        last_live_ms,
        cpu_ms: usage.as_ref().and_then(process::cpu_ms),
        peak_mib: usage.as_ref().and_then(process::peak_mib),
    })
}

/// The end of the command ends the job: what it left behind gets a grace and is then stopped, because
/// nobody waits for it any more while it would keep the share (`protocol::ending`).
fn supervise(leader: &mut Leader<'_>, identity: Process, ticket: u64, supervisor: &mut impl Supervisor, started: Instant) -> io::Result<(i32, Instant)> {
    let mut status = None;
    let mut last_live = started;
    let mut ended = None;
    let mut stop = Stop::default();
    let mut next_tick = started + TICK;
    loop {
        let now = Instant::now();
        stop.advance(leader, supervisor, ticket, ended, now)?;
        let just_exited = status.is_none() && exited(leader, supervisor, &stop, &mut status)?;
        let vacant = status.is_some() && supervisor.empty();
        let works = vacant && leader.group_has_work(identity);
        if let Some(code) = status
            && vacant
            && !works
        {
            // Don't include the wait for the queue lock in a completed command's timing or final sample.
            // A final mailbox is settled with release instead of writing a transient drain row.
            return Ok((code, last_live));
        }
        // Not a worker of the tree in the middle of its exit: that has left the cgroup too, but was counted there.
        if works && leader.group_strays(identity) {
            supervisor.strayed();
        }
        last_live = now;
        if just_exited {
            ended = Some(now);
            supervisor.draining();
        }
        if now >= next_tick {
            leader.collect();
            supervisor.tick(status.is_none());
            next_tick = now + TICK;
        }
        thread::sleep(POLL);
    }
}

/// Whether the command has ended by now; its `status` then is set.
fn exited(leader: &mut Leader<'_>, supervisor: &mut impl Supervisor, stop: &Stop, status: &mut Option<i32>) -> io::Result<bool> {
    *status = leader.observe()?;
    if status.is_some() {
        supervisor.exited(stop.asked.is_some());
    }
    Ok(status.is_some())
}

#[derive(Default)]
struct Stop {
    /// The last push: the request to end, then each kill.
    asked: Option<Instant>,
    kills: u32,
}

impl Stop {
    fn advance(&mut self, leader: &Leader<'_>, supervisor: &impl Supervisor, ticket: u64, ended: Option<Instant>, now: Instant) -> io::Result<()> {
        let signal = cancelled();
        if signal.is_none() && ended.is_none() {
            return Ok(());
        }
        let due = self.asked.or(ended).is_some_and(|since| now.duration_since(since) >= STOP_GRACE);
        match protocol::ending(ticket, Over { asked: self.asked.is_some(), stopped: signal.is_some(), due })? {
            Push::Wait => return Ok(()),
            Push::Ask => {
                if signal.is_none() {
                    report(format_args!("J{ticket} the command ended; stopping the processes it left behind"));
                }
                let signal = signal.unwrap_or(libc::SIGTERM);
                leader.signal(signal);
                // A worker with a session or a group of its own holds the share just the same.
                if leader.owned {
                    supervisor.ask(leader.pid, signal);
                }
            }
            Push::Force => {
                leader.signal(libc::SIGKILL);
                self.kills = self.kills.saturating_add(1);
                if self.kills == 2 {
                    report(format_args!("J{ticket} the system has not ended all its processes yet; they keep its share"));
                }
            }
        }
        self.asked = Some(now);
        Ok(())
    }
}

/// The launch gate forbids descendants during fallible setup. Once released, `supervise` keeps
/// the leader unreaped across every group signal and until the watchdog is confirmed stopped.
struct Leader<'a> {
    child: &'a mut std::process::Child,
    pid: libc::pid_t,
    watchdog: Option<Watchdog>,
    tree: Option<File>,
    #[cfg(target_os = "linux")]
    creation: Option<super::leaf::Creation>,
    owned: bool,
    subreaper: bool,
}

impl<'a> Leader<'a> {
    fn new(child: &'a mut std::process::Child, subreaper: bool) -> io::Result<Self> {
        let pid = libc::pid_t::try_from(child.id()).map_err(|_| io::Error::other("invalid schedule child PID"))?;
        Ok(Self {
            child,
            pid,
            watchdog: None,
            tree: None,
            owned: true,
            subreaper,
            #[cfg(target_os = "linux")]
            creation: None,
        })
    }

    fn offer(&mut self, (ticket, beside): (u64, u32), gate: &mut io::PipeWriter, errors: &mut io::PipeReader) -> io::Result<Option<LeafId>> {
        #[cfg(target_os = "linux")]
        let authorization = {
            self.creation = super::leaf::Creation::watch(ticket, beside);
            self.creation.as_ref().map(super::leaf::Creation::authorization)
        };
        #[cfg(target_os = "macos")]
        let authorization = {
            let _ = (ticket, beside);
            None
        };
        child::prepare(gate, authorization)?;
        let offered = child::offer(errors, || cancelled().is_some())?;
        #[cfg(target_os = "linux")]
        if offered.is_none() {
            self.creation = None;
        }
        Ok(offered)
    }

    fn prepare_launch(&mut self, supervisor: &mut impl Supervisor, ticket: u64, pipes: (&mut io::PipeWriter, &mut io::PipeReader)) -> io::Result<Process> {
        let beside = supervisor.lodge(self.child.id())?;
        let leaf = self.offer((ticket, beside), pipes.0, pipes.1)?;
        if self.observe()?.is_some() {
            return Err(io::Error::other("schedule launch helper exited before the gate"));
        }
        let identity = process::identity(self.child.id())?;
        let Hold { killer, claim } = supervisor.prepare(identity, leaf)?;
        self.tree = killer;
        // Placement and its recovery identity are published before the watchdog or workload start.
        #[cfg(target_os = "linux")]
        {
            self.creation = None;
        }
        self.watchdog =
            Some(Watchdog::start(self.pid, self.tree.as_ref(), claim.as_ref()).ok_or_else(|| io::Error::other("could not start schedule watchdog"))?);
        Ok(identity)
    }

    fn observe(&mut self) -> io::Result<Option<i32>> {
        let result = process::exit_status(self.pid);
        if result.as_ref().is_err_and(|e| e.raw_os_error() == Some(libc::ECHILD)) {
            // No longer an owned wait target; never signal a possibly recycled group ID.
            self.disarm();
            self.owned = false;
        }
        result
    }

    fn group_has_work(&self, identity: Process) -> bool {
        process::live_children(identity.pid, self.watchdog.as_ref().map(Watchdog::id), self.subreaper)
    }

    fn group_strays(&self, identity: Process) -> bool {
        process::working(identity.pid, self.watchdog.as_ref().map(Watchdog::id))
    }

    fn signal(&self, signal: libc::c_int) {
        if !self.owned {
            return;
        }
        if signal == libc::SIGKILL
            && let Some(mut tree) = self.tree.as_ref()
            && let Err(e) = tree.write_all(b"1")
        {
            report(format_args!("could not terminate the job cgroup: {e}"));
        }
        // SAFETY: own unreaped process created with PGID == PID; negative never denotes self.
        unsafe { libc::kill(-self.pid, signal) };
    }

    /// Reaps what others let go of and what has ended: nobody else can, and a long job may start many such processes.
    fn collect(&self) {
        if self.subreaper {
            process::reap_strays(self.pid);
        }
    }

    fn disarm(&mut self) {
        if let Some(mut watchdog) = self.watchdog.take() {
            watchdog.stop();
        }
    }

    fn finish(mut self) -> Option<libc::rusage> {
        self.disarm();
        self.collect();
        match process::reap(self.pid) {
            Ok(usage) => {
                self.owned = false;
                if self.subreaper {
                    process::reap_orphans(self.pid);
                }
                Some(usage)
            }
            Err(e) => {
                let _ = writeln!(io::stderr(), "schedule: could not read child usage: {e}");
                // The waitid status is still authoritative. Never signal now that the watchdog
                // is off: a failed reap may mean the leader is no longer ours.
                self.owned = false;
                None
            }
        }
    }
}

impl Drop for Leader<'_> {
    fn drop(&mut self) {
        if self.owned {
            // An unreleased helper may be stopped, unable to act on gate EOF. It cannot have
            // launched descendants. After go the live group and pinned tree are both covered.
            self.signal(libc::SIGKILL);
            self.disarm();
            let _ = self.child.wait();
        }
        #[cfg(target_os = "linux")]
        if let Some(guard) = self.creation.take()
            && let Err(e) = guard.recover()
        {
            report(format_args!("launch leaf cleanup unconfirmed: {e}"));
        }
    }
}

#[cfg(test)]
mod tests;
