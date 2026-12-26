//! A previous owner may die at any point. Only proven deaths are reusable; a corrupt row never
//! becomes capacity, and a read-only view never rewrites the underlying generation.

use super::*;
use crate::schedule::seat::Seat;

thread_local! {
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SYNCS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static WRITES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) fn count_read() {
    READS.set(READS.get() + 1);
}
pub(super) fn count_sync() {
    SYNCS.set(SYNCS.get() + 1);
}
pub(super) fn count_write() {
    WRITES.set(WRITES.get() + 1);
}

#[test]
fn idle_snapshots_parse_only_new_generations_and_cannot_authorize_a_stale_change() {
    use crate::schedule::reconcile::{Controller, Tick};
    use crate::schedule::{Backend, Capacity, Counters, LeafId, Lease, Limits};

    let d = root("idle");
    prepare(&d).unwrap();
    let state = Store::under(&d, TEST_BOOT.into());
    let p = Process::current().unwrap();
    for (count, loan) in [1_u32, 8, 32].into_iter().flat_map(|n| [(n, false), (n, true)]) {
        let mut q = state.empty();
        let width = count * 2;
        let capacity = || {
            Ok(Limits {
                capacity: Capacity { cpu: width, memory_mib: 4096, available_mib: None },
                shared_cpu: width,
                allowed: (0..width).collect(),
                private: None,
            })
        };
        for id in 0..count {
            let ticket = q.issue().unwrap();
            let mut row = job(p, ticket);
            row.allowed = [id, id + count].into_iter().collect();
            row.grant([id].into_iter().collect());
            if loan {
                row.grant.current.cpu = 2;
                row.grant.cpu_ids = row.allowed;
            }
            row.phase = Phase::Running;
            row.child = Some(p);
            row.grant.backend = Backend::CgroupCpuset;
            row.leaf = Some(LeafId { device: 1, root: 1, parents: Vec::new(), inode: ticket });
            q.rows.push(row);
        }
        state.write(&q).unwrap();
        // Exercise the actual owner's control window and decision to open a writer transaction,
        // not just the inode cache. Supply a quiet verified kernel interval for each owner.
        let mut counters = Counters {
            current_bytes: Some(1),
            high: Some(0),
            tree_high: Some(0),
            oom: Some(0),
            memory_some_us: Some(0),
            cpu_usage_us: Some(0),
            ..Counters::default()
        };
        let mut owners: Vec<_> = q
            .rows
            .iter()
            .map(|row| {
                let mut control = Controller::new(&row.grant);
                control.baseline(counters);
                (Lease::new(&state, Seat::new(row.ticket, p, None, None)), control)
            })
            .collect();
        READS.set(0);
        WRITES.set(0);
        for n in 1..=20 {
            counters.cpu_usage_us = Some(u64::from(n) * 400_000);
            for (lease, control) in &mut owners {
                let tick = Tick { lease, child: p, elapsed: run::TICK * n, sampled: Instant::now(), counters, stalled: Some(false) };
                assert!(control.propose(&tick, None, &mut None, |_| crate::schedule::leaf::Coverage::Exact, capacity).unwrap().is_none());
            }
        }
        eprintln!("{count} supervisors, loan={loan}, 20 ticks: {} inode polls, {} snapshot reads, {} writes", count * 20, READS.get(), WRITES.get());
        assert_eq!((READS.get(), WRITES.get()), (count as usize, 0));
        state
            .change(Wait::Admin, |q| {
                q.rows.clear();
                Ok(((), true))
            })
            .unwrap();
        assert!(
            state
                .change(Wait::Admin, |q| {
                    q.owned(1, p)?.label = Some("stale".into());
                    Ok(((), true))
                })
                .is_err()
        );
        for (lease, control) in &mut owners {
            let tick = Tick { lease, child: p, elapsed: run::TICK * 21, sampled: Instant::now(), counters, stalled: Some(false) };
            assert_eq!(
                control.propose(&tick, None, &mut None, |_| crate::schedule::leaf::Coverage::Exact, capacity).err().unwrap().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }
    fs::remove_dir_all(d).unwrap();
}

/// A child forked by another thread keeps a copy of the open lock file until it execs.
#[test]
fn a_released_lock_is_free_even_while_a_forked_copy_is_open() {
    let d = root("inherited-lock");
    let path = d.join("queue.json");
    let held = lock(&path, Wait::Admin).unwrap();
    let inherited = held.0.try_clone().unwrap();
    drop(held);
    assert!(lock_file(&path).unwrap().try_lock().is_ok());
    drop(inherited);
    let policy = d.join("evolution.json");
    let held = Guard::acquire(&policy).unwrap();
    let inherited = held.inherited().unwrap();
    drop(held);
    assert!(Guard::try_acquire(&policy).unwrap().is_some());
    drop(inherited);
    fs::remove_dir_all(d).unwrap();
}

fn root(case: &str) -> PathBuf {
    std::env::temp_dir().join(format!("borg-queue-{case}-{}", std::process::id()))
}

fn job(owner: Process, ticket: u64) -> Row {
    let ids = [5].into_iter().collect();
    let mut row =
        Row { ticket, owner, phase: Phase::Starting, profile: "c".repeat(64), allowed: ids, request: Demand { cpu: 1, memory_mib: 40 }, ..Row::default() };
    row.grant(ids);
    row
}

#[test]
fn losing_a_row_before_mail_expiry_refuses_only_unclaimed_requests() {
    use crate::schedule::{Backend, Mail, Pending};
    let mut row = job(Process::current().unwrap(), 1);
    row.phase = Phase::Running;
    row.grant.backend = Backend::Cgroup;
    row.mailbox = Some(Mail { target: Target::MemoryMib(60), expires: 100, revision: 1 });
    let mut replies = Vec::new();
    row.revision = 1;
    assert!(!row.expire_mail(10, &mut replies));
    assert!(row.stop(20, &mut replies));
    assert_eq!((replies[0].result, replies[0].revision), (Outcome::Refused, 1));
    assert!(!row.stop(21, &mut replies));
    let from = row.grant.current;
    row.phase = Phase::Running;
    row.revision = 2;
    row.pending = Some(Pending { revision: 2, from, to: Demand { memory_mib: 60, ..from }, cpu_ids: row.grant.cpu_ids, reason: Reason::Operator });
    row.step = Some(Step::Issued);
    assert!(row.stop(30, &mut replies));
    assert!(!row.stop(31, &mut replies));
    assert_eq!((replies[1].result, replies[1].revision), (Outcome::Unconfirmed, 2));
    assert_eq!(replies.len(), 2);
}

#[test]
fn old_outstanding_work_is_visible_but_never_becomes_an_issue_permit() {
    use crate::schedule::{Backend, Pending};
    let d = root("upgrade");
    prepare(&d).unwrap();
    let state = Store::under(&d, TEST_BOOT.into());
    let owner = Process::current().unwrap();
    let mut q = state.empty();
    q.version = DRAINED;
    let mut row = job(owner, q.issue().unwrap());
    row.child = Some(owner);
    row.phase = Phase::Running;
    row.leaf = Some(LeafId { device: 1, root: 2, parents: vec![], inode: 3 });
    row.grant.backend = Backend::Cgroup;
    let from = row.grant.current;
    row.revision = 1;
    row.pending = Some(Pending { revision: 1, from, to: Demand { memory_mib: 60, ..from }, cpu_ids: row.grant.cpu_ids, reason: Reason::Operator });
    q.rows.push(row);
    state.write(&q).unwrap();
    assert_eq!(state.visible().unwrap()[0].charged().memory_mib, 60);
    let refuse = || {
        let before = fs::read(&state.queue).unwrap();
        let error = state.change(Wait::Admin, |q| Ok((q.issue()?, true))).unwrap_err();
        assert!(error.to_string().contains("an older borg still has jobs"), "{error}");
        assert_eq!(fs::read(&state.queue).unwrap(), before);
    };
    refuse();
    q.version = ACTIVE;
    state.write(&q).unwrap();
    assert_eq!(state.visible().unwrap_err().kind(), io::ErrorKind::InvalidData, "pending v2 needs an explicit stage");
    q.rows.clear();
    q.version = DRAINED;
    // It never expires by itself, however long a busy disk takes.
    Receipt::new(1, 1, Outcome::Unconfirmed, "exited", from).deliver(&mut q.receipts, u64::MAX);
    state.write(&q).unwrap();
    refuse();
    q.receipts[0].expires = 1;
    state.write(&q).unwrap();
    state
        .change(Wait::Admin, |q| {
            let ticket = q.issue()?;
            q.rows.push(job(owner, ticket));
            Ok(((), true))
        })
        .unwrap();
    let loaded = state.load().unwrap();
    assert_eq!((loaded.version, loaded.rows[0].ticket), (ACTIVE, 2));
    assert!(loaded.receipts.is_empty());
    state
        .change(Wait::Admin, |q| {
            q.rows.clear();
            Ok(((), true))
        })
        .unwrap();
    let bytes = fs::read_to_string(&state.queue).unwrap();
    let downgraded = state.load().unwrap();
    assert_eq!((downgraded.version, downgraded.next), (DRAINED, 3));
    assert!(!bytes.contains("cleanup"));
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_reused_pid_expired_waiter_and_previous_boot_do_not_occupy_capacity() {
    let d = root("recovery");
    prepare(&d).unwrap();
    let process = Process::current().unwrap();
    let state = Store::under(&d, TEST_BOOT.into());
    let mut q = state.empty();
    let stale = Process { birth: process.birth + 1, ..process };
    q.rows.push(job(stale, 1));
    q.rows.push(Row {
        owner: process,
        ticket: 2,
        profile: "d".repeat(64),
        deadline: 1,
        request: Demand { cpu: 1, memory_mib: 4 },
        allowed: [6].into_iter().collect(),
        ..Row::default()
    });
    q.next = 3;
    state.write(&q).unwrap();
    assert!(state.visible().unwrap().is_empty());
    assert_eq!(state.load().unwrap().rows.len(), 2, "read-only views filter in memory");
    state
        .change(Wait::Admin, |q| {
            assert!(q.rows.is_empty());
            let n = q.issue()?;
            q.rows.push(job(process, n));
            Ok(((), true))
        })
        .unwrap();
    assert_eq!(state.visible().unwrap()[0].ticket, 3);
    let fresh = Store::under(&d, "36f83995-c500-4156-9e2d-849c3ce8dda2".into());
    assert!(fresh.visible().unwrap().is_empty());
    assert_eq!(fresh.load().unwrap().issue().unwrap(), 4);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn overlapping_charges_untrusted_labels_and_failed_write_cannot_escape_validation() {
    let d = root("validation");
    prepare(&d).unwrap();
    let state = Store::under(&d, TEST_BOOT.into());
    let p = Process::current().unwrap();
    let mut q = state.empty();
    q.next = 3;
    q.rows.push(job(p, 1));
    q.rows.push(job(p, 2));
    state.write(&q).unwrap();
    assert!(state.visible().is_err());
    q.rows.pop();
    q.rows[0].label = Some("bad\nlabel".into());
    state.write(&q).unwrap();
    assert!(state.visible().is_err());
    q.rows[0].label = Some("valid-job".into());
    state.write(&q).unwrap();
    fs::create_dir(state.queue.with_extension("json.tmp")).unwrap();
    let failed = state.change(Wait::Admin, |q| {
        q.rows.clear();
        Ok(((), true))
    });
    assert!(failed.is_err());
    assert_eq!(state.visible().unwrap()[0].label.as_deref(), Some("valid-job"));
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn malformed_boot_is_corruption_even_with_a_live_lease() {
    let d = root("boot-corruption");
    prepare(&d).unwrap();
    let state = Store::under(&d, TEST_BOOT.into());
    let mut q = state.empty();
    let ticket = q.issue().unwrap();
    q.rows.push(job(Process::current().unwrap(), ticket));
    state.write(&q).unwrap();
    let mut snapshot = Snapshot::default();
    assert_eq!(snapshot.poll(&state).unwrap().rows[0].ticket, ticket);
    assert_eq!(state.visible().unwrap()[0].ticket, ticket);

    for corrupted in ["not-a-uuid", "00000000-0000-0000-0000-000000000000", "36F83995-C500-4156-9E2D-849C3CE8DDA1", "36f83995-c500-4156-9e2d-849c3ce8dda1\n"] {
        q.boot = corrupted.into();
        state.write(&q).unwrap();
        assert_eq!(snapshot.poll(&state).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(state.visible().unwrap_err().kind(), io::ErrorKind::InvalidData);
        let changed = state.change(Wait::Admin, |_| -> io::Result<((), bool)> { panic!("a corrupt queue cannot authorize admission") });
        assert_eq!(changed.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn oversized_sparse_queue_refuses_admission_and_snapshots() {
    let d = root("oversized");
    prepare(&d).unwrap();
    let state = Store::under(&d, TEST_BOOT.into());
    let mut q = state.empty();
    let ticket = q.issue().unwrap();
    q.rows.push(job(Process::current().unwrap(), ticket));
    state.write(&q).unwrap();
    let mut snapshot = Snapshot::default();
    assert_eq!(snapshot.poll(&state).unwrap().rows[0].ticket, ticket);

    let file = File::options().write(true).open(&state.queue).unwrap();
    let len = file.metadata().unwrap().len();
    file.set_len(STATE_BYTES_LIMIT as u64 + 1).unwrap();
    assert_eq!(snapshot.poll(&state).unwrap_err().kind(), io::ErrorKind::FileTooLarge);
    assert_eq!(state.visible().unwrap_err().kind(), io::ErrorKind::FileTooLarge);
    let changed = state.change(Wait::Admin, |_| -> io::Result<((), bool)> { panic!("an oversized queue cannot authorize admission") });
    assert_eq!(changed.unwrap_err().kind(), io::ErrorKind::FileTooLarge);
    file.set_len(len).unwrap();
    assert_eq!(state.visible().unwrap()[0].ticket, ticket);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn oversized_sparse_history_is_cold_and_not_replaced() {
    use crate::schedule::{Capacity, Observation, history};

    let d = root("oversized-history");
    let state = Store::under(&d, TEST_BOOT.into());
    let key = "a".repeat(64);
    let demand = Demand { cpu: 1, memory_mib: 40 };
    let sample = Observation {
        capacity: Capacity { cpu: demand.cpu, memory_mib: demand.memory_mib, available_mib: None },
        initial: demand,
        maximum: demand,
        ..Observation::default()
    };
    history::record(&state, &key, sample).unwrap();
    assert_eq!(history::profile(&state, &key).len(), 1);
    let file = File::options().write(true).open(&state.history).unwrap();
    let len = file.metadata().unwrap().len();
    let oversized = STATE_BYTES_LIMIT as u64 + 1;
    file.set_len(oversized).unwrap();

    assert_eq!(history::profile(&state, &key).len(), 0);
    assert_eq!(history::record(&state, &key, sample).unwrap_err().kind(), io::ErrorKind::FileTooLarge);
    let meta = state.history.metadata().unwrap();
    assert_eq!((meta.ino(), meta.len()), (file.metadata().unwrap().ino(), oversized));
    file.set_len(len).unwrap();
    assert_eq!(history::profile(&state, &key).len(), 1);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn state_does_not_parse_a_valid_prefix_when_the_open_file_grows() {
    let d = root("growing");
    let state = Store::under(&d, TEST_BOOT.into());
    prepare(&d).unwrap();
    state.write(&state.empty()).unwrap();
    let (opened, old) = reader(&state.queue).unwrap();
    File::options().append(true).open(&state.queue).unwrap().write_all(b" ").unwrap();
    assert_eq!(decode::<Queue>(&opened, old.len()).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert!(state.visible().unwrap().is_empty(), "the complete file is valid JSON");
    fs::remove_dir_all(d).unwrap();
}

fn leaf(ticket: u64) -> LeafId {
    LeafId { device: 1, root: 2, parents: vec![], inode: ticket }
}

#[test]
fn a_full_cleanup_backlog_keeps_the_next_row_and_can_still_shrink() {
    let owner = Process::current().unwrap();
    let mut q = Store::under(&root("backlog"), TEST_BOOT.into()).empty();
    let last = u64::try_from(MAX_JOBS).unwrap() + 1;
    q.next = last + 2;
    q.cleanup = (1..last).map(|ticket| Cleanup { ticket, owner, leaf: leaf(ticket) }).collect();
    q.rows = vec![job(owner, last), job(owner, last + 1)];
    q.rows[0].leaf = Some(leaf(last));
    assert!(!q.retire(0), "one more identity would not fit");
    assert_eq!((q.rows.len(), q.cleanup.len()), (2, MAX_JOBS));
    assert!(q.retire(1), "a row without a group needs no place in the backlog");
    q.validate().unwrap();
    assert!(Cleared(vec![Cleanup { ticket: 1, owner, leaf: leaf(1) }]).react(&mut q).unwrap().1);
    assert!(q.retire(0));
    assert_eq!((q.rows.len(), q.cleanup.last().unwrap().ticket), (0, last));
    q.validate().unwrap();
}

#[test]
fn switching_from_v1_keeps_the_group_of_a_dead_owner_for_cleanup() {
    let live = Process::current().unwrap();
    let dead = Process { birth: live.birth + 1, ..live };
    let mut q = Store::under(&root("v1-leaf"), TEST_BOOT.into()).empty();
    (q.version, q.next) = (DRAINED, 3);
    q.rows = vec![job(dead, 1), job(dead, 2)];
    q.rows[1].leaf = Some(leaf(2));
    q.rows.iter_mut().for_each(|row| row.phase = Phase::Waiting);
    assert!(q.recover(platform::now_ms().unwrap()).unwrap());
    assert!(q.rows.is_empty() && !q.drained());
    assert_eq!(q.cleanup.iter().map(|item| (item.ticket, item.owner)).collect::<Vec<_>>(), [(2, dead)]);
}

/// What a power loss can leave of a file that was replaced without a sync.
fn wrecks(good: &[u8]) -> [Vec<u8>; 5] {
    let mut hole = good.to_vec();
    hole[good.len() / 2..].fill(0);
    [Vec::new(), vec![0; good.len()], good[..good.len() / 2].to_vec(), hole, b"{".to_vec()]
}

#[test]
fn a_queue_wrecked_before_this_boot_is_empty_and_one_wrecked_in_it_is_an_error() {
    let d = root("power-loss");
    let state = Store::under(&d, TEST_BOOT.into());
    let owner = Process::current().unwrap();
    let submit = |state: &Store| {
        state.change(Wait::Admin, |q| {
            let ticket = q.issue()?;
            q.rows.push(job(owner, ticket));
            Ok((ticket, true))
        })
    };
    assert_eq!(submit(&state).unwrap(), 1);
    let good = fs::read(&state.queue).unwrap();
    // This boot began in an hour: what is on the disk now is older than it.
    let next =
        || Store { booted: || Ok(SystemTime::now() + Duration::from_secs(3600)), ..Store::under(&root("power-loss"), TEST_BOOT.replace("dda1", "dda2")) };
    for wreck in wrecks(&good) {
        fs::write(&state.queue, &wreck).unwrap();
        fs::write(crate::live::lock_path(&state.queue), TEST_BOOT).unwrap();
        let now = Store::under(&d, TEST_BOOT.replace("dda1", "dda2"));
        for damaged in [&state, &now] {
            assert_eq!(damaged.visible().unwrap_err().kind(), io::ErrorKind::InvalidData, "written since this boot began");
            assert_eq!(submit(damaged).unwrap_err().kind(), io::ErrorKind::InvalidData);
        }
        assert_eq!(fs::read(&state.queue).unwrap(), wreck, "an error leaves the evidence");
        let next = next();
        assert!(next.visible().unwrap().is_empty());
        assert_eq!(submit(&next).unwrap(), 1, "tickets start again");
        assert_eq!(next.visible().unwrap()[0].ticket, 1);
        // The clock says it is old, but a Borg of this boot wrote a queue: the clock is wrong.
        fs::write(&state.queue, &wreck).unwrap();
        assert_eq!(next.visible().unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn only_what_cannot_be_decoded_is_forgiven_and_never_without_a_clock() {
    let d = root("not-forgiven");
    prepare(&d).unwrap();
    let old = |booted: fn() -> io::Result<SystemTime>| Store { booted, ..Store::under(&d, TEST_BOOT.into()) };
    let next = old(|| Ok(SystemTime::now() + Duration::from_secs(3600)));
    fs::write(&next.queue, "").unwrap();
    assert!(next.visible().unwrap().is_empty());
    assert!(old(|| Err(invalid("no clock"))).visible().is_err());
    assert!(old(|| Ok(SystemTime::now())).visible().is_err(), "within a second of the boot is in doubt");
    let mut q = next.empty();
    q.next = 0;
    next.write(&q).unwrap();
    assert!(next.visible().is_err(), "whole but wrong is no power loss");
    fs::remove_file(&next.queue).unwrap();
    fs::create_dir(&next.queue).unwrap();
    assert!(next.visible().is_err(), "no file at all is no power loss");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_boot_is_named_once_and_replaces_the_one_before() {
    let d = root("boot-mark");
    let state = Store::under(&d, TEST_BOOT.into());
    let path = crate::live::lock_path(&state.queue);
    let publish = |state: &Store| state.change(Wait::Admin, |_| Ok(((), true))).unwrap();
    assert!(!marked(&path, TEST_BOOT));
    publish(&state);
    publish(&state);
    assert_eq!(fs::read_to_string(&path).unwrap(), TEST_BOOT);
    let boot = TEST_BOOT.replace("dda1", "dda2");
    fs::write(&path, "longer than any boot id, from who knows where").unwrap();
    publish(&Store::under(&d, boot.clone()));
    assert_eq!(fs::read_to_string(&path).unwrap(), boot);
    assert!(marked(&path, &boot) && !marked(&path, TEST_BOOT));
    fs::remove_dir_all(d).unwrap();
}

/// Synced under the queue lock, one file keeps every other job waiting for as long as the disk is busy.
#[test]
fn only_what_borg_learned_waits_for_the_disk() {
    let d = root("sync");
    prepare(&d).unwrap();
    let state = Store::under(&d, TEST_BOOT.into());
    let synced = |write: &dyn Fn()| {
        SYNCS.set(0);
        WRITES.set(0);
        write();
        (WRITES.get(), SYNCS.get())
    };
    assert_eq!(synced(&|| state.change(Wait::Admin, |_| Ok(((), true))).unwrap()), (1, 0), "queue.json");
    assert_eq!(synced(&|| replace_unsynced(&state.turns, b"{}").unwrap()), (1, 0), "turns.json");
    assert_eq!(synced(&|| crate::schedule::late::tests::teach(&state, 1)).1, 0, "a job that ends");
    assert_eq!(synced(&|| crate::schedule::late::write_all(&state).unwrap()), (2, 1), "the word of it in memory, and history.json, by the writer");
    assert_eq!(synced(&|| replace(&state.usage, b"{}").unwrap()), (1, 1), "a policy, and what tests record");
    fs::remove_dir_all(d).unwrap();
}

#[cfg(target_os = "linux")]
mod memory;

/// A new access time is a write, and the first read of a replaced file would cause one.
#[cfg(target_os = "linux")]
#[test]
fn reading_leaves_the_access_time_alone() {
    let dir = std::env::temp_dir().join(format!("borg-atime-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("queue.json");
    let old = UNIX_EPOCH + Duration::from_secs(1_000_000);
    let aged = |path: &Path| {
        fs::write(path, "{}").unwrap();
        File::options().write(true).open(path).unwrap().set_times(fs::FileTimes::new().set_accessed(old)).unwrap();
    };
    let kept = |path: &Path| fs::metadata(path).unwrap().accessed().unwrap() == old;
    aged(&path);
    fs::read(&path).unwrap();
    let told = !kept(&path);
    aged(&path);
    assert_eq!(bytes(&path).unwrap().unwrap(), b"{}");
    let state = kept(&path);
    crate::evolution::source(&path).unwrap();
    let policy = kept(&path);
    let lock = crate::live::lock_path(&path);
    aged(&lock);
    let held = lock_file(&path).unwrap();
    assert!(!names(&held, TEST_BOOT));
    let locked = kept(&lock);
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!((state, policy, locked), (true, true, true));
    if !told {
        eprintln!("this file system keeps no access times, so the test shows nothing here");
    }
}
