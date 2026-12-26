//! Force interleavings at the actual queue transaction boundaries. Only the OS readback is supplied
//! by the fixture; promotion, claims, death filtering, atomic replacement and receipts are real.

use crate::schedule::seat::Seat;
use std::fs;

#[cfg(target_os = "linux")]
use super::revision::readback;
use super::revision::{Facts, Readback, Review};
use super::*;
use crate::schedule::resize::{Submission, post, take};
use crate::schedule::{Backend, Capacity, Demand, LeafId, Mail, Store, Target};

fn pool(rows: &[Row]) -> crate::schedule::Pool {
    queue::pool(rows, &caps())
}

fn simulated(rows: &mut [Row]) -> crate::schedule::Pool {
    pool(rows)
}

fn caps() -> Limits {
    Limits { capacity: Capacity { cpu: 3, memory_mib: 320, available_mib: Some(320) }, shared_cpu: 3, allowed: [1, 5, 9].into_iter().collect(), private: None }
}

const TURN: control::Turn = control::Turn { ticket: 1, revision: 0, permitted: true };

struct Jobs {
    store: Store,
    process: Process,
}

impl Jobs {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("borg-transactions-{name}-{}", std::process::id()));
        let store = Store::under(&dir, crate::schedule::store::TEST_BOOT.into());
        let process = Process::current().unwrap();
        store
            .change(Wait::Admin, |q| {
                for id in [1, 5] {
                    let ticket = q.issue()?;
                    let mut row = Row {
                        ticket,
                        owner: process,
                        child: Some(process),
                        phase: Phase::Running,
                        profile: "a".repeat(64),
                        leaf: Some(LeafId { device: 1, root: 1, parents: vec![1], inode: ticket }),
                        allowed: caps().allowed,
                        request: Demand { cpu: 1, memory_mib: 128 },
                        ..Row::default()
                    };
                    row.grant([id].into_iter().collect());
                    row.grant.backend = Backend::CgroupCpuset;
                    q.rows.push(row);
                }
                Ok(((), true))
            })
            .unwrap();
        Self { store, process }
    }

    fn owner(&self, ticket: u64) -> Lease<'_> {
        Lease::new(&self.store, Seat::new(ticket, self.process, None, None))
    }

    fn edit<T>(&self, f: impl FnOnce(&mut Queue) -> io::Result<(T, bool)>) -> T {
        self.store.change(Wait::Admin, f).unwrap()
    }

    fn request(&self, ticket: u64, target: Target) -> Mail {
        let Submission::Posted(mail) = self.edit(|q| post(q, ticket, target, u64::MAX, |rows, _| Ok(pool(rows)))) else { panic!("expected accepted request") };
        mail
    }

    fn refused(&self, ticket: u64, target: Target, why: &str) {
        let Submission::Rejected(reply) = self.edit(|q| post(q, ticket, target, u64::MAX, |rows, _| Ok(pool(rows)))) else { panic!("accepted unsafe request") };
        assert_eq!(reply.result, Outcome::Refused);
        assert_eq!(reply.reason, why);
    }

    fn policy(&self) -> Guard {
        Guard::acquire(&self.store.queue.with_file_name("evolution.json")).unwrap()
    }

    /// Decide and publish under both real locks, then drop the authorized write unsent.
    fn decide(&self, f: impl for<'e> FnOnce(&mut Queue, &'e Guard) -> io::Result<(Issued<'e>, bool)>) -> Option<Arc<Claim>> {
        let guard = self.policy();
        let issued = self.store.change(Wait::Admin, |q| f(q, &guard)).unwrap();
        issued.map(|(write, _)| Arc::clone(write.claim()))
    }

    fn claim(&self, lease: &Lease<'_>) -> Option<Arc<Claim>> {
        self.decide(|q, e| {
            let control = Controller::new(&q.owned(lease.ticket(), lease.owner())?.grant);
            control.decide(q, &tick(lease), e, Signals::default(), simulated)
        })
    }

    /// Supply only kernel facts. Certification reacquires both real locks and decodes the
    /// bytes the decision published.
    fn review(&self, sample: &Tick<'_>, claim: &Arc<Claim>, facts: Facts) -> io::Result<Completion> {
        let (guard, locked) = self.store.fenced(None, Wait::Admin)?;
        locked.submit(Review { tick: sample, guard: &guard, claim, facts })
    }

    fn readback(&self, lease: &Lease<'_>, claim: &Arc<Claim>, seen: Readback) -> Option<Change> {
        self.review(&tick(lease), claim, facts(seen, caps())).unwrap().change
    }

    fn reply(&self, ticket: u64, mail: Mail) -> Option<Receipt> {
        self.edit(|q| Ok(take(q, ticket, mail, platform::now_ms()?)))
    }

    /// The owner cannot give back a live group's lanes. A later owner can once the group is gone.
    fn drain(&self, owner: Lease<'_>) -> bool {
        let ticket = owner.ticket();
        let held = |rows: &[Row]| rows.iter().find(|r| r.ticket == ticket).map(|r| (r.phase, r.charged_ids()));
        let before = held(&self.store.visible().unwrap()).unwrap().1;
        assert!(!owner.release());
        assert_eq!(held(&self.store.visible().unwrap()), Some((Phase::Draining, before)), "a live group keeps its lanes");
        // The same PID with another birth is a different process: this group is over. So is the tree.
        let gone = Process { birth: self.process.birth ^ 1, ..self.process };
        self.edit(|q| {
            q.owned(ticket, self.process)?.child = Some(gone);
            Ok(((), true))
        });
        assert!(!self.owner(ticket).release());
        assert!(held(&self.store.visible().unwrap()).is_some(), "an unproven tree keeps them on its own");
        self.edit(|q| {
            let row = q.owned(ticket, self.process)?;
            row.leaf = None;
            row.grant.backend = Backend::Affinity;
            (row.pending, row.step) = (None, None);
            Ok(((), true))
        });
        let clean = self.owner(ticket).release();
        assert_eq!(held(&self.store.visible().unwrap()), None);
        clean
    }

    fn assert_occupied(&self) {
        let rows = self.store.visible().unwrap();
        let pool = queue::pool(&rows, &caps());
        assert_eq!(pool.spare.cpu, 0);
        assert!(pool.free_ids.is_empty());
        assert!(rows[0].charged_ids().intersection(&rows[1].charged_ids()).is_empty());
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        fs::remove_dir_all(self.store.queue.parent().unwrap()).unwrap();
    }
}

fn facts(seen: Readback, limits: Limits) -> Facts {
    Facts { seen, limits: Some(limits), peers: true, sent: true, at: Instant::now() }
}

fn tick<'a>(lease: &'a Lease<'a>) -> Tick<'a> {
    Tick { lease, child: lease.owner(), elapsed: Duration::from_secs(2), sampled: Instant::now(), counters: Counters::default(), stalled: Some(false) }
}

/// A tick that meets the exit of the command is no gap in what was measured.
#[test]
fn a_command_that_ends_during_a_check_leaves_its_measurement_whole() {
    for (coverage, whole) in [(Coverage::Ended, true), (Coverage::Drift, false)] {
        let jobs = Jobs::new(&format!("ends-{coverage:?}"));
        let owner = jobs.owner(1);
        let mut controller = Controller::new(&owner.update(|row| Ok(row.grant)).unwrap());
        assert!(controller.propose(&tick(&owner), None, &mut None, |_| coverage, || Ok(caps())).unwrap().is_none(), "and it changes nothing");
        assert_eq!(controller.whole(), whole, "{coverage:?}");
    }
}

#[test]
fn psi_pressure_is_retained_when_waiters_prevent_relief_and_the_job_recovers() {
    let jobs = Jobs::new("psi-held");
    let owner = jobs.owner(1);
    let mut controller = Controller::new(&jobs.store.visible().unwrap()[0].grant);
    let mut sample = tick(&owner);
    let mut counters =
        Counters { high: Some(0), tree_high: Some(0), oom: Some(0), memory_some_us: Some(0), current_bytes: Some(120 * platform::MIB), ..Counters::default() };
    controller.baseline(counters);
    for n in 1..=3 {
        sample.elapsed = run::TICK * n;
        counters.memory_some_us = Some(u64::from(n.min(2)) * 10_000);
        sample.counters = counters;
        controller.signals(&sample, Coverage::Exact);
        let pool = crate::schedule::Pool { waiting: true, ..pool(&jobs.store.visible().unwrap()) };
        assert!(matches!(control::decide(TURN, &controller.window, &controller.grant, &pool, None).unwrap(), Decision::Hold(_)));
        assert!(controller.memory_pressure, "a measured stall is evidence before the second interval allows relief");
        assert_eq!(controller.window.memory_pressure(), n == 2);
    }
    assert!(!controller.window.memory_pressure());
}

#[test]
fn draining_workers_keep_and_update_the_measured_stall_without_accepting_resize() {
    let jobs = Jobs::new("drain-io");
    let owner = jobs.owner(1);
    let grant = owner
        .update(|row| {
            row.grant.backend = Backend::Affinity;
            Ok(row.grant)
        })
        .unwrap();
    let mut controller = Controller::new(&grant);
    let mut sample = tick(&owner);
    sample.stalled = Some(true);
    let flags = controller.signals(&sample, Coverage::Exact);
    jobs.decide(|q, e| controller.decide(q, &sample, e, flags, simulated));
    controller.published = flags;
    draining(&owner, false).unwrap();
    assert!(jobs.store.visible().unwrap()[0].io_stalled);
    for stalled in [false, true, false] {
        sample.elapsed += run::TICK;
        sample.stalled = Some(stalled);
        controller.check_drain(&sample, None, false).unwrap();
        let rows = jobs.store.visible().unwrap();
        assert_eq!((rows[0].phase, rows[0].io_stalled), (Phase::Draining, stalled));
        jobs.refused(1, Target::Cpu(2), "busy");
    }
}

#[test]
fn observed_affinity_escape_is_not_repaired_by_the_leader_or_its_exit() {
    for backend in [Backend::Affinity, Backend::CgroupAffinity] {
        let jobs = Jobs::new(&format!("affinity-drain-{backend:?}"));
        let owner = jobs.owner(1);
        let grant = owner
            .update(|row| {
                row.grant.backend = backend;
                Ok(row.grant)
            })
            .unwrap();
        let mut controller = Controller::new(&grant);
        let mut sample = tick(&owner);
        for coverage in [Coverage::Escaped, Coverage::Exact] {
            assert!(controller.propose(&sample, None, &mut None, |_| coverage, || Ok(caps())).unwrap().is_none());
            let p = pool(&jobs.store.visible().unwrap());
            assert!(p.drift && p.spare.cpu == 1);
            sample.elapsed += run::TICK;
        }
        assert!(!controller.whole());
        draining(&owner, false).unwrap();
        controller.check_drain(&sample, None, false).unwrap();
        assert!(pool(&jobs.store.visible().unwrap()).drift);
        jobs.drain(owner);
        assert!(!pool(&jobs.store.visible().unwrap()).drift);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_reduced_mask_neither_confirms_a_mailbox_nor_freezes_charged_spares() {
    let jobs = Jobs::new("contained");
    let owner = jobs.owner(1);
    let mut controller = Controller::new(&jobs.store.visible().unwrap()[0].grant);
    let sample = tick(&owner);
    let mail = jobs.request(1, Target::Cpu(1));
    let mut flags = controller.signals(&sample, Coverage::Exact);
    jobs.decide(|q, e| {
        flags.check_mail(&q.rows[0], || Coverage::Contained);
        controller.decide(q, &sample, e, flags, simulated)
    });
    assert_eq!(jobs.reply(1, mail).unwrap().result, Outcome::Refused);
    assert!(!pool(&jobs.store.visible().unwrap()).drift);
    let grow = jobs.request(1, Target::Cpu(2));
    let proposal = jobs.claim(&owner).unwrap();
    jobs.readback(&owner, &proposal, readback(Coverage::Drift, Coverage::Contained, false));
    assert!(jobs.reply(1, grow).is_none());
    jobs.assert_occupied();
    assert!(!pool(&jobs.store.visible().unwrap()).drift);
    jobs.readback(&owner, &proposal, Readback::Target);
    assert_eq!(jobs.reply(1, grow).unwrap().grant.cpu, 2);
    controller = Controller::new(&jobs.store.visible().unwrap()[0].grant);
    let flags = controller.signals(&sample, Coverage::Recallable);
    assert!(controller.uncertain);
    let pending = jobs.decide(|q, e| controller.decide(q, &sample, e, flags, |rows| crate::schedule::Pool { waiting: true, ..pool(rows) })).unwrap();
    let p = pending.pending;
    assert_eq!((p.reason, p.to.cpu, p.cpu_ids), (Reason::Waiting, 1, controller.grant.base_ids));
    jobs.readback(&owner, &pending, readback(Coverage::Recallable, Coverage::Drift, true));
    assert!(!pool(&jobs.store.visible().unwrap()).drift);
    jobs.assert_occupied();
}

#[cfg(target_os = "linux")]
#[test]
fn a_mailbox_claim_across_restored_coverage_still_obeys_measured_pressure() {
    let jobs = Jobs::new("restored-pressure");
    let owner = jobs.owner(1);
    let mut controller = Controller::new(&jobs.store.visible().unwrap()[0].grant);
    let mut sample = tick(&owner);
    sample.counters = Counters { high: Some(0), tree_high: Some(0), oom: Some(0), memory_some_us: Some(0), ..Counters::default() };
    sample.elapsed = run::TICK;
    controller.baseline(sample.counters);
    controller.signals(&sample, Coverage::Contained);
    let mail = jobs.request(1, Target::Cpu(2));
    sample.elapsed += run::TICK;
    sample.counters.memory_some_us = Some(5_000);
    let flags = controller.signals(&sample, Coverage::Exact);
    let change = jobs.decide(|q, e| controller.decide(q, &sample, e, flags, simulated));
    assert!(change.is_none());
    let reply = jobs.reply(1, mail).unwrap();
    assert_eq!((reply.result, reply.reason.as_str()), (Outcome::Refused, "pressure"));
    assert_eq!(pool(&jobs.store.visible().unwrap()).spare.cpu, 1);
}

#[test]
fn a_lost_writer_pass_carries_its_observed_escape_into_drain() {
    let jobs = Jobs::new("unpublished-escape");
    let owner = jobs.owner(1);
    let mut control = Controller::new(&jobs.store.visible().unwrap()[0].grant);
    control.signals(&tick(&owner), Coverage::Escaped);
    assert!(!pool(&jobs.store.visible().unwrap()).drift);
    draining(&owner, control.escaped).unwrap();
    assert!(pool(&jobs.store.visible().unwrap()).drift);
    jobs.refused(2, Target::MemoryMib(160), "busy");
}

#[test]
fn a_peer_escape_wins_over_later_exact_publication_and_pending_readback() {
    let jobs = Jobs::new("peer-fence");
    let owner = jobs.owner(1);
    let mail = jobs.request(1, Target::Cpu(2));
    let proposal = jobs.claim(&owner).unwrap();
    owner
        .update(|row| {
            assert!(row.record_coverage(Coverage::Escaped));
            Signals::default().publish(row);
            Ok(())
        })
        .unwrap();
    assert!(jobs.readback(&owner, &proposal, Readback::Target).is_none());
    assert_eq!(jobs.reply(1, mail).unwrap().result, Outcome::Unconfirmed);
    jobs.assert_occupied();
    draining(&owner, false).unwrap();
    assert!(pool(&jobs.store.visible().unwrap()).drift);
    assert!(jobs.reply(1, mail).is_none());
    assert!(!jobs.drain(owner));
    assert!(!pool(&jobs.store.visible().unwrap()).drift);
}

#[test]
fn losing_readback_keeps_both_operator_idle_and_memory_growth_deadlines() {
    let jobs = Jobs::new("cooldown");
    let owner = jobs.owner(1);
    for target in [Target::Cpu(2), Target::MemoryMib(160)] {
        let mut grant = jobs.store.visible().unwrap()[0].grant;
        let from = grant.current;
        match target {
            Target::Cpu(cpu) => {
                grant.current.cpu = cpu;
                grant.cpu_ids.insert(9);
            }
            Target::MemoryMib(mib) => grant.current.memory_mib = mib,
        }
        let mut controller = Controller::new(&grant);
        let change = Change { revision: 1, reason: Reason::Operator, elapsed_ms: 0, from, to: grant.current };
        controller.window.changed(Duration::ZERO, &change);
        let mut sample = tick(&owner);
        sample.counters = Counters { cpu_usage_us: Some(0), high: Some(0), tree_high: Some(0), oom: Some(0), memory_some_us: Some(0), ..Counters::default() };
        let budget = pool(&jobs.store.visible().unwrap());
        let steps = if matches!(target, Target::Cpu(_)) { 20 } else { 4 };
        for n in 1..=steps {
            sample.elapsed = run::TICK * n;
            if matches!(target, Target::MemoryMib(_)) && n >= 3 {
                sample.counters.high = Some(u64::from(n));
            }
            controller.signals(&sample, if n == 1 { Coverage::Drift } else { Coverage::Exact });
            let decision = control::decide(TURN, &controller.window, &grant, &budget, None).unwrap();
            assert_eq!(matches!(decision, Decision::Change { .. }), n == steps, "{target:?} after {n} intervals: {decision:?}");
        }
    }
}

#[test]
fn an_idle_cache_cannot_hide_memory_relief_after_a_waiter_dies() {
    let j = Jobs::new("stale-waiter");
    let lease = j.owner(1);
    let mut waiter = std::process::Command::new("/bin/cat").stdin(std::process::Stdio::piped()).spawn().unwrap();
    let pid = waiter.id();
    let owner = Process { pid, birth: crate::procs::stat(pid).unwrap().2 };
    let grant = j.edit(|q| {
        let ticket = q.issue()?;
        q.rows.push(Row {
            ticket,
            owner,
            profile: "b".repeat(64),
            deadline: u64::MAX,
            allowed: caps().allowed,
            request: Demand { cpu: 3, memory_mib: 80 },
            ..Row::default()
        });
        Ok((q.rows[0].grant, true))
    });
    let mut control = Controller::new(&grant);
    let mut tick = tick(&lease);
    tick.elapsed = Duration::from_millis(500);
    let baseline = Counters { high: Some(0), ..Counters::default() };
    control.baseline(baseline);
    assert!(!control.needed(&tick, Signals::default(), || Ok(caps())).unwrap());
    drop(waiter.stdin.take());
    waiter.wait().unwrap();
    tick.counters = Counters { high: Some(1), ..baseline };
    control.window.sample(tick.elapsed, tick.counters, &grant, Some(false));
    assert!(control.needed(&tick, Signals::default(), || Ok(caps())).unwrap(), "the old inode still has a waiting row");
    let growth = j.decide(|q, e| control.decide(q, &tick, e, Signals::default(), simulated)).unwrap();
    assert_eq!((growth.pending.reason, growth.pending.to.memory_mib), (Reason::MemoryPressure, 160));
    assert_eq!(j.store.visible().unwrap().len(), 2);
}

#[test]
fn confirmed_change_excludes_the_interval_crossing_a_slow_reservation() {
    let j = Jobs::new("late-write");
    let owner = j.owner(1);
    let mut controller = Controller::new(&j.store.visible().unwrap()[0].grant);
    let mail = j.request(1, Target::MemoryMib(192));
    let mut last = tick(&owner);
    last.counters = Counters {
        current_bytes: Some(1),
        interval_peak_bytes: Some(1),
        high: Some(0),
        tree_high: Some(0),
        oom: Some(0),
        memory_some_us: Some(0),
        ..Counters::default()
    };
    let flags = controller.signals(&last, Coverage::Exact);
    let pending = j.decide(|q, e| controller.decide(q, &last, e, flags, simulated)).unwrap();
    controller.pending = Some(Arc::clone(&pending));
    let at = last.sampled + Duration::from_millis(300);
    let done = j.review(&last, &pending, Facts { at, ..facts(Readback::Target, caps()) }).unwrap();
    let change = controller.finish(&last, &pending, done).unwrap();
    assert_eq!(change.elapsed_ms, 2300);
    assert_eq!(j.reply(1, mail).unwrap().result, Outcome::Applied);
    for _ in 0..20 {
        last.elapsed += run::TICK;
        assert!(!controller.signals(&last, Coverage::Exact).readiness.memory_ready);
    }
    last.elapsed += run::TICK;
    assert!(controller.signals(&last, Coverage::Exact).readiness.memory_ready);
}

#[test]
fn a_quiet_loan_notices_a_smaller_cap_even_without_a_new_queue_generation() {
    let j = Jobs::new("cached-loan");
    let owner = j.owner(1);
    let mail = j.request(1, Target::Cpu(2));
    let pending = j.claim(&owner).unwrap();
    j.readback(&owner, &pending, Readback::Target);
    assert_eq!(j.reply(1, mail).unwrap().result, Outcome::Applied);
    let mut control = Controller::new(&j.store.visible().unwrap()[0].grant);
    let tick = tick(&owner);
    assert!(!control.needed(&tick, Signals::default(), || Ok(caps())).unwrap());
    let mut smaller = caps();
    smaller.shared_cpu = 2;
    assert!(control.needed(&tick, Signals::default(), || Ok(smaller)).unwrap());
    let recall = j.decide(|q, e| control.decide(q, &tick, e, Signals::default(), |rows| queue::pool(rows, &smaller))).unwrap();
    assert_eq!((recall.pending.reason, recall.pending.to.cpu), (Reason::Budget, 1));
}

#[test]
fn losing_an_unused_local_lane_recalls_a_loan_even_if_the_shared_quota_did_not_change() {
    let jobs = Jobs::new("local-headroom");
    let owner = jobs.owner(1);
    let mail = jobs.request(1, Target::Cpu(2));
    let pending = jobs.claim(&owner).unwrap();
    jobs.readback(&owner, &pending, Readback::Target);
    assert_eq!(jobs.reply(1, mail).unwrap().result, Outcome::Applied);
    let mut controller = Controller::new(&jobs.store.visible().unwrap()[0].grant);
    let tick = tick(&owner);
    let wide = Limits { shared_cpu: 6, allowed: [1, 5, 9, 13].into_iter().collect(), ..caps() };
    let narrow = Limits { capacity: Capacity { cpu: 2, ..wide.capacity }, allowed: caps().allowed, ..wide };
    assert!(!controller.needed(&tick, Signals::default(), || Ok(wide)).unwrap());
    assert!(controller.needed(&tick, Signals::default(), || Ok(narrow)).unwrap());
    let rows = jobs.store.visible().unwrap();
    let budget = queue::pool(&rows, &narrow);
    assert_eq!(control::preflight(&controller.grant, &budget, Target::MemoryMib(160), false, false), Err("capacity"));
    let recall = jobs.decide(|q, e| controller.decide(q, &tick, e, Signals::default(), |rows| queue::pool(rows, &narrow))).unwrap();
    assert_eq!((recall.pending.reason, recall.pending.to.cpu), (Reason::Budget, 1));
}

#[test]
fn unchanged_needs_a_readback_inside_the_posted_revision() {
    let j = Jobs::new("stale-noop");
    let owner = j.owner(1);
    let mut flags = Signals::default();
    let control = Controller::new(&j.store.visible().unwrap()[0].grant);
    let mail = j.request(1, Target::Cpu(1));
    j.decide(|q, e| {
        flags.check_mail(&q.rows[0], || Coverage::Drift);
        control.decide(q, &tick(&owner), e, flags, simulated)
    });
    let reply = j.reply(1, mail).unwrap();
    assert_eq!((reply.result, reply.reason.as_str()), (Outcome::Refused, "drift"));
    assert!(queue::pool(&j.store.visible().unwrap(), &caps()).drift);
}

/// The queue was lost, and a job with a share has not come back yet.
#[test]
fn a_missing_job_stops_growth_at_the_request_and_at_the_owner() {
    let j = Jobs::new("absent");
    let owner = j.owner(1);
    let mail = j.request(1, Target::Cpu(2));
    let issued = j.decide(|q, e| {
        q.absent = Some(3);
        let control = Controller::new(&q.owned(1, j.process)?.grant);
        control.decide(q, &tick(&owner), e, Signals::default(), simulated)
    });
    assert!(issued.is_none());
    assert_eq!(j.reply(1, mail).unwrap().reason, "busy");
    let posted = j.edit(|q| {
        q.absent = Some(3);
        post(q, 1, Target::Cpu(2), u64::MAX, |rows, _| Ok(pool(rows)))
    });
    assert!(matches!(posted, Submission::Rejected(reply) if reply.reason == "busy"));
    j.request(1, Target::Cpu(2));
}

#[test]
fn simultaneous_growth_reserves_the_last_sparse_lane_once_even_before_readback() {
    let j = Jobs::new("growth");
    let owners = [j.owner(1), j.owner(2)];
    let mails = [j.request(1, Target::Cpu(2)), j.request(2, Target::Cpu(2))];
    let barrier = std::sync::Barrier::new(2);
    let pending = std::thread::scope(|scope| {
        // An owner's lease stays in its own thread.
        let workers = [1, 2].map(|ticket| {
            let (j, barrier) = (&j, &barrier);
            scope.spawn(move || {
                barrier.wait();
                let owner = std::mem::ManuallyDrop::new(j.owner(ticket));
                j.claim(&owner)
            })
        });
        workers.map(|worker| worker.join().unwrap())
    });
    let winner = usize::from(pending[0].is_none());
    let loser = 1 - winner;
    let proposal = pending[winner].as_ref().unwrap();
    assert_eq!(proposal.pending.cpu_ids.difference(&j.store.visible().unwrap()[winner].grant.cpu_ids), [9].into_iter().collect());
    assert!(pending[loser].is_none());
    // The winner may still be writing. Until it certifies, no peer can grow at all.
    assert_eq!(j.reply(owners[loser].ticket(), mails[loser]).unwrap().reason, "busy");
    j.assert_occupied();
    let owner = &owners[winner];
    assert!(j.reply(owner.ticket(), mails[winner]).is_none());
    j.readback(owner, proposal, Readback::Held(Coverage::Drift));
    assert!(queue::pool(&j.store.visible().unwrap(), &caps()).drift);
    j.assert_occupied();
    j.refused(owner.ticket(), Target::Cpu(1), "busy");
    assert!(j.reply(owner.ticket(), mails[winner]).is_none());
    let changed = j.readback(owner, proposal, Readback::Target).unwrap();
    assert_eq!(changed.revision, mails[winner].revision);
    j.assert_occupied();
    assert!(!queue::pool(&j.store.visible().unwrap(), &caps()).drift);
    assert_eq!(j.reply(owner.ticket(), mails[winner]).unwrap().result, Outcome::Applied);
    assert!(j.reply(owner.ticket(), mails[winner]).is_none(), "receipt consumed exactly once");
    j.refused(owners[loser].ticket(), Target::Cpu(2), "capacity");
    let returning = j.request(owner.ticket(), Target::Cpu(1));
    let release = j.claim(owner).unwrap();
    j.assert_occupied();
    j.refused(owners[loser].ticket(), Target::Cpu(2), "busy");
    let stale = j.review(&tick(owner), proposal, facts(Readback::Target, caps()));
    assert!(stale.is_err(), "stale original revision cannot confirm the return");
    j.assert_occupied();
    j.readback(owner, &release, Readback::Target);
    assert_eq!(j.reply(owner.ticket(), returning).unwrap().grant.cpu, 1);
    assert_eq!(queue::pool(&j.store.visible().unwrap(), &caps()).free_ids, [9].into_iter().collect());
}

#[test]
fn a_request_that_expires_during_the_decision_does_not_delay_a_recall() {
    let j = Jobs::new("expired-recall");
    let owner = j.owner(1);
    let grow = j.request(1, Target::Cpu(2));
    let proposal = j.claim(&owner).unwrap();
    j.readback(&owner, &proposal, Readback::Target);
    assert_eq!(j.reply(1, grow).unwrap().grant.cpu, 2);
    let late = j.request(1, Target::Cpu(2));
    let controller = Controller::new(&j.store.visible().unwrap()[0].grant);
    let waiting = |rows: &mut [Row]| crate::schedule::Pool { waiting: true, ..pool(rows) };
    let recall = j.decide(|q, e| {
        // The transaction's own expiry pass has already run.
        q.rows[0].mailbox.as_mut().unwrap().expires = 1;
        controller.decide(q, &tick(&owner), e, Signals::default(), waiting)
    });
    let pending = recall.unwrap().pending;
    assert_eq!((pending.reason, pending.to.cpu), (Reason::Waiting, 1));
    let reply = j.reply(1, late).unwrap();
    assert_eq!((reply.result, reply.reason.as_str()), (Outcome::Refused, "expired"));
}

#[test]
fn denial_expiry_busy_no_op_and_unsafe_requests_have_distinct_receipts() {
    let j = Jobs::new("receipts");
    let owner = j.owner(1);
    j.refused(1, Target::MemoryMib(100), "unsafe");
    j.refused(1, Target::MemoryMib(200), "capacity");
    let expired = j.request(1, Target::Cpu(2));
    j.refused(1, Target::MemoryMib(144), "busy");
    let reply = j.edit(|q| Ok(take(q, 1, expired, u64::MAX))).unwrap();
    assert_eq!(reply.reason, "expired");
    assert!(j.claim(&owner).is_none());
    let same = j.request(1, Target::Cpu(1));
    assert!(j.claim(&owner).is_none());
    j.refused(1, Target::Cpu(1), "busy");
    assert_eq!(j.reply(1, same).unwrap().result, Outcome::Unchanged);
    let denied = j.request(1, Target::MemoryMib(192));
    let pending = j.claim(&owner).unwrap();
    assert_eq!(queue::pool(&j.store.visible().unwrap(), &caps()).spare.memory_mib, 0);
    assert!(j.readback(&owner, &pending, Readback::Original).is_none());
    let reply = j.reply(1, denied).unwrap();
    assert_eq!((reply.result, reply.reason.as_str(), reply.grant.memory_mib), (Outcome::Refused, "denied", 128));
    assert_eq!(queue::pool(&j.store.visible().unwrap(), &caps()).spare.memory_mib, 64);
    owner
        .update(|r| {
            r.grant.fixed_cpu = true;
            Ok(())
        })
        .unwrap();
    j.refused(1, Target::Cpu(2), "fixed");
    owner
        .update(|r| {
            r.grant.backend = Backend::Affinity;
            Ok(())
        })
        .unwrap();
    j.refused(1, Target::MemoryMib(144), "unsupported");
}

#[test]
fn a_narrow_operator_uses_the_owners_capacity_not_its_own_or_the_childs() {
    use std::process::{Command, Stdio};
    let j = Jobs::new("different-operator");
    let mut owner = Command::new("/bin/cat").stdin(Stdio::piped()).spawn().unwrap();
    let pid = owner.id();
    let birth = crate::procs::stat(pid).unwrap().2;
    let request = j.edit(|q| {
        q.rows[0].owner = Process { pid, birth };
        post(q, 1, Target::Cpu(2), u64::MAX, |rows, target| {
            let mut limit = caps();
            if rows[target].owner.pid != pid {
                limit.capacity.cpu = 1;
            }
            Ok(queue::pool(rows, &limit))
        })
    });
    drop(owner.stdin.take());
    owner.wait().unwrap();
    assert!(matches!(request, Submission::Posted(_)));
}

#[test]
fn resize_distinguishes_death_before_or_during_capacity_discovery_from_state_failure() {
    use std::process::{Command, Stdio};
    let j = Jobs::new("lost-owner");
    let mut owner = Command::new("/bin/cat").stdin(Stdio::piped()).spawn().unwrap();
    let pid = owner.id();
    let birth = crate::procs::stat(pid).unwrap().2;
    // A rejected request does not write the queue. Record the owner in its own transaction.
    j.edit(|q| {
        q.rows[0].owner = Process { pid, birth };
        Ok(((), true))
    });
    let first = j.edit(|q| {
        let missing = io::ErrorKind::NotFound;
        let err = post(q, 1, Target::Cpu(2), u64::MAX, |_, _| Err(missing.into())).err().unwrap();
        assert_eq!(err.kind(), missing, "a live owner's read failure is not a dead ticket");
        post(q, 1, Target::Cpu(2), u64::MAX, |_, _| {
            drop(owner.stdin.take());
            owner.wait().unwrap();
            Err(io::Error::from(io::ErrorKind::NotFound))
        })
    });
    let second = j.edit(|q| post(q, 1, Target::Cpu(2), u64::MAX, |_, _| panic!("the recorded owner has already exited")));
    for result in [first, second] {
        let Submission::Rejected(reply) = result else { panic!("posted to a dead owner") };
        assert_eq!((reply.result, reply.reason.as_str()), (Outcome::Refused, "missing"));
    }
    let rows = j.store.visible().unwrap();
    assert_eq!((rows[0].ticket, rows[0].owner.pid, rows[0].charged().cpu), (1, pid, 1));
    assert!(rows[0].mailbox.is_none(), "the live child retains the charge, not a request");
}

#[test]
fn a_late_second_request_cannot_erase_an_unclaimed_expiry() {
    let j = Jobs::new("replace-expired");
    let owner = j.owner(1);
    let mut expired = j.request(1, Target::Cpu(2));
    expired.expires = platform::now_ms().unwrap();
    owner
        .update(|row| {
            row.mailbox = Some(expired);
            Ok(())
        })
        .unwrap();
    j.refused(1, Target::Cpu(1), "busy");
    let receipt = j.reply(1, expired).unwrap();
    assert_eq!((receipt.result, receipt.reason.as_str()), (Outcome::Refused, "expired"));
    let fresh = j.request(1, Target::Cpu(1));
    assert!(fresh.revision > expired.revision);
    assert!(j.reply(1, expired).is_none());
    j.claim(&owner);
    assert_eq!(j.reply(1, fresh).unwrap().result, Outcome::Unchanged);
}

#[test]
fn failed_commit_rename_publishes_neither_a_grant_nor_a_receipt() {
    let j = Jobs::new("rename");
    let owner = j.owner(1);
    let mail = j.request(1, Target::Cpu(2));
    let path = &j.store.queue;
    let previous = path.with_extension("previous");
    let guard = j.policy();
    let control = Controller::new(&j.store.visible().unwrap()[0].grant);
    let mut decided = false;
    let unpublished = j.store.change(Wait::Admin, |q| {
        let (issued, dirty) = control.decide(q, &tick(&owner), &guard, Signals::default(), simulated)?;
        decided = issued.is_some();
        fs::rename(path, &previous)?;
        fs::create_dir(path)?;
        Ok((issued, dirty))
    });
    assert!(decided && unpublished.is_err(), "a write authorized in memory must not outlive its failed publication");
    drop(unpublished);
    drop(guard);
    fs::remove_dir(path).unwrap();
    fs::rename(&previous, path).unwrap();
    let rows = j.store.visible().unwrap();
    assert_eq!((rows[0].charged().cpu, rows[0].step, rows[0].mailbox), (1, None, Some(mail)), "nothing is charged and the request is still open");
    let pending = j.claim(&owner).unwrap();
    let guard = j.policy();
    let failed = j
        .store
        .change(Wait::Admin, |q| {
            let result = Review { tick: &tick(&owner), guard: &guard, claim: &pending, facts: facts(Readback::Target, caps()) }.react(q)?;
            fs::rename(path, &previous)?;
            fs::create_dir(path)?;
            Ok(result)
        })
        .is_err();
    drop(guard);
    assert!(failed);
    fs::remove_dir(path).unwrap();
    fs::rename(previous, path).unwrap();
    assert!(j.reply(1, mail).is_none());
    let rows = j.store.visible().unwrap();
    assert_eq!((rows[0].grant.current.cpu, rows[0].charged().cpu, rows[0].changes), (1, 2, 0));
    assert_eq!(rows[0].step, Some(Step::Issued));
    let guard = j.policy();
    let again = j.store.change(Wait::Admin, |q| control.decide(q, &tick(&owner), &guard, Signals::default(), simulated));
    assert!(again.is_err(), "never reissue after a failed commit");
    drop(again);
    drop(guard);
    j.readback(&owner, &pending, Readback::Target);
    assert_eq!(j.reply(1, mail).unwrap().grant.cpu, 2);
    assert_eq!(j.store.visible().unwrap()[0].changes, 1);
}

#[test]
fn a_decision_without_room_leaves_no_trace_of_the_revision() {
    let j = Jobs::new("no-room");
    let owner = j.owner(1);
    let control = Controller::new(&j.store.visible().unwrap()[0].grant);
    let mail = j.request(1, Target::MemoryMib(192));
    // Fits what `control` was told, but not the net's own check of the same pool.
    let pending = Pending {
        revision: mail.revision,
        from: control.grant.current,
        to: Demand { cpu: 1, memory_mib: 192 },
        cpu_ids: control.grant.cpu_ids,
        reason: Reason::Operator,
    };
    let guard = j.policy();
    for (spare, coverage, why) in [(63, Coverage::Exact, "capacity"), (64, Coverage::Drift, "drift"), (64, Coverage::Escaped, "drift")] {
        j.edit(|q| {
            let before = serde_json::to_value(&*q)?;
            let mut pool = pool(&q.rows);
            pool.spare.memory_mib = spare;
            let (issued, reason) = control.issue(q, &tick(&owner), &guard, pending, (coverage, &pool))?;
            assert!(issued.is_none());
            assert_eq!((reason, serde_json::to_value(&*q)?), (why, before));
            Ok(((), false))
        });
    }
    drop(guard);
    let claim = j.claim(&owner).unwrap();
    assert_eq!((claim.pending, j.store.visible().unwrap()[0].step), (pending, Some(Step::Issued)));
}

/// The recheck after publication can still refuse. Only a budget that is gone, with nothing sent,
/// is a capacity refusal; the same readback after a write means the kernel denied it.
#[test]
fn an_unsent_write_reports_lost_room_and_a_sent_one_reports_denial() {
    let short = Limits { capacity: Capacity { cpu: 3, memory_mib: 256, available_mib: Some(256) }, ..caps() };
    for (sent, limits, why) in [(false, short, "capacity"), (false, caps(), "denied"), (true, short, "denied")] {
        let j = Jobs::new(&format!("unsent-{sent}-{why}"));
        let owner = j.owner(1);
        let mail = j.request(1, Target::MemoryMib(192));
        let claim = j.claim(&owner).unwrap();
        let done = j.review(&tick(&owner), &claim, Facts { sent, ..facts(Readback::Original, limits) }).unwrap();
        assert!(done.change.is_none() && !done.retained);
        let reply = j.reply(1, mail).unwrap();
        assert_eq!((reply.result, reply.reason.as_str(), reply.grant.memory_mib), (Outcome::Refused, why, 128));
        assert_eq!(j.store.visible().unwrap()[0].charged().memory_mib, 128);
    }
}

#[test]
fn immediate_exit_settles_mail_even_without_a_separate_draining_pass() {
    for boundary in 0..=1 {
        let j = Jobs::new(&format!("exit-{boundary}"));
        let owner = j.owner(1);
        let request = j.request(1, Target::Cpu(2));
        if boundary > 0 {
            j.claim(&owner).unwrap();
        }
        owner.release();
        let reply = j.reply(1, request).unwrap();
        assert_eq!(reply.result, if boundary == 1 { Outcome::Unconfirmed } else { Outcome::Refused });
        assert_eq!(reply.reason, "exited");
        assert!(j.reply(1, request).is_none());
    }
}

#[test]
fn cancellation_at_each_boundary_keeps_the_whole_charge_until_drain() {
    for boundary in 0..=3 {
        let j = Jobs::new(&format!("stop-{boundary}"));
        let owner = j.owner(1);
        let mail = j.request(1, Target::Cpu(2));
        if boundary > 0 {
            let proposal = j.claim(&owner).unwrap();
            if boundary == 2 {
                j.readback(&owner, &proposal, Readback::Held(Coverage::Drift));
            }
            if boundary == 3 {
                j.readback(&owner, &proposal, Readback::Target);
            }
        }
        draining(&owner, false).unwrap();
        let reply = j.reply(1, mail).unwrap();
        let expected = match boundary {
            0 => Outcome::Refused,
            3 => Outcome::Applied,
            _ => Outcome::Unconfirmed,
        };
        assert_eq!(reply.result, expected);
        if boundary > 0 {
            j.assert_occupied();
        }
        j.drain(owner);
        assert_eq!(j.store.visible().unwrap()[0].ticket, 2);
    }
}

#[test]
fn dead_owner_with_live_child_stays_charged_at_each_write_boundary() {
    for boundary in 0..=3 {
        let j = Jobs::new(&format!("death-{boundary}"));
        let owner = j.owner(1);
        let mail = j.request(1, Target::Cpu(2));
        if boundary > 0 {
            let proposal = j.claim(&owner).unwrap();
            if boundary == 2 {
                j.readback(&owner, &proposal, Readback::Held(Coverage::Drift));
            }
            if boundary == 3 {
                j.readback(&owner, &proposal, Readback::Target);
            }
        }
        owner
            .update(|row| {
                row.owner.birth += 1;
                Ok(())
            })
            .unwrap();
        let rows = j.store.visible().unwrap();
        assert_eq!(rows[0].ticket, 1);
        assert_eq!(rows[0].charged().cpu, if boundary == 0 { 1 } else { 2 });
        let reply = j.reply(1, mail).unwrap();
        assert_eq!(
            reply.result,
            match boundary {
                0 => Outcome::Refused,
                3 => Outcome::Applied,
                _ => Outcome::Unconfirmed,
            }
        );
        assert!(j.reply(1, mail).is_none());
        j.refused(1, Target::Cpu(2), "missing");
    }
}

/// Certification can miss its turn, and the exit then ends all further tries.
#[test]
fn an_uncertified_change_is_given_up_in_drain_and_keeps_its_charge() {
    for (sent, settled) in [(true, Step::Unresolved), (false, Step::NotSent)] {
        let jobs = Jobs::new(&format!("drain-issued-{sent}"));
        let owner = jobs.owner(1);
        let mut controller = Controller::new(&jobs.store.visible().unwrap()[0].grant);
        jobs.request(1, Target::Cpu(2));
        controller.pending = jobs.claim(&owner);
        (controller.sent, controller.unsettled) = (sent, true);
        draining(&owner, false).unwrap();
        let step = || jobs.store.visible().unwrap()[0].step;
        assert_eq!(step(), Some(Step::Issued));
        jobs.assert_occupied();
        let busy = jobs.policy();
        assert!(controller.check_drain(&tick(&owner), None, false).is_ok(), "a drain report needs no policy lock");
        drop(busy);
        assert_eq!(step(), Some(settled));
        jobs.assert_occupied();
    }
}

#[test]
fn a_growth_beside_an_uncovered_peer_is_never_confirmed() {
    for (peers, outcome) in [(true, Outcome::Applied), (false, Outcome::Unconfirmed)] {
        let jobs = Jobs::new(&format!("certify-peers-{peers}"));
        let owner = jobs.owner(1);
        let mail = jobs.request(1, Target::Cpu(2));
        let claim = jobs.claim(&owner).unwrap();
        let done = jobs.review(&tick(&owner), &claim, Facts { peers, ..facts(Readback::Target, caps()) }).unwrap();
        assert_eq!(done.uncertain, !peers);
        assert_eq!(jobs.reply(1, mail).unwrap().result, outcome);
        jobs.assert_occupied();
    }
}
