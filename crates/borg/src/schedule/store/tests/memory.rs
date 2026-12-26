//! The queue in memory: when it goes there, who may use it, and what a loss leaves.

use super::*;
use crate::schedule::place::tests::Room;
use crate::schedule::place::unreachable;

const LATER: &str = "36f83995-c500-4156-9e2d-849c3ce8dda2";

fn store(room: &Room, boot: &str) -> Store {
    Store::at(&room.state, boot.into(), room.state.join("evolution.json"), Some(room.memory()))
}

fn add(q: &mut Queue) -> io::Result<(u64, bool)> {
    let ticket = q.issue()?;
    q.rows.push(Row { allowed: [ticket as u32].into_iter().collect(), ..job(Process::current()?, ticket) });
    q.rows.last_mut().unwrap().grant([ticket as u32].into_iter().collect());
    Ok((ticket, true))
}

/// A running owner with its row and its claim.
fn owner(state: &Store) -> Seat {
    state
        .change(Wait::Admin, |q| {
            let (ticket, _) = add(q)?;
            let claim = q.claim(state, ticket)?;
            let row = q.rows.last_mut().unwrap();
            (row.phase, row.child) = (Phase::Running, Some(row.owner));
            claim.as_ref().map(Claim::granted).transpose()?;
            Ok((Seat::new(ticket, row.owner, claim, Some(row.clone())), true))
        })
        .unwrap()
}

fn tickets(state: &Store) -> Vec<u64> {
    state.visible().unwrap().iter().map(|row| row.ticket).collect()
}

fn absent(state: &Store) -> Option<u64> {
    let seen = state.visible_queue().unwrap().absent;
    assert_eq!(state.change(Wait::Admin, |q| Ok((q.absent, false))).unwrap(), seen, "a view and a writer agree");
    seen
}

fn pointer(state: &Store) -> Option<Pointer> {
    match state.entry().unwrap() {
        Entry::Pointer(pointer, _) => Some(pointer),
        _ => None,
    }
}

fn own_folder(room: &Room) -> PathBuf {
    fs::read_dir(room.user()).unwrap().next().unwrap().unwrap().path()
}

/// The file and its folder, as they are.
fn on_disk(state: &Store) -> (Vec<u8>, u64) {
    (fs::read(&state.queue).unwrap(), fs::metadata(&state.queue).unwrap().ino())
}

#[test]
fn a_queue_moves_once_nobody_needs_anything_in_it() {
    let room = Room::new("move");
    let state = store(&room, TEST_BOOT);
    let q = Queue { next: 4, ..state.empty() };
    let row = job(Process::current().unwrap(), 3);
    let receipt = crate::schedule::Receipt {
        expires: u64::MAX,
        ..crate::schedule::Receipt::new(2, 1, crate::schedule::Outcome::Applied, "test", Demand { cpu: 1, memory_mib: 1 })
    };
    prepare(&room.state).unwrap();
    for busy in [Queue { rows: vec![row], ..Queue { next: 4, ..state.empty() } }, Queue { receipts: vec![receipt], ..q }] {
        state.write(&busy).unwrap();
        // The last thing in it goes in this transaction. Only the next one finds it clear.
        state
            .change(Wait::Admin, |q| {
                (q.rows, q.receipts) = Default::default();
                Ok(((), true))
            })
            .unwrap();
        assert!(pointer(&state).is_none() && !room.user().exists());
    }
    let ticket = state.change(Wait::Admin, add).unwrap();
    assert_eq!(ticket, 4, "tickets go on");
    assert_eq!(pointer(&state).unwrap().next, 5);
    let (queue, folder) = (own_folder(&room).join(QUEUE), own_folder(&room));
    assert_eq!(state.watched(), [state.queue.clone(), queue.clone()]);
    assert_eq!(fs::metadata(&queue).unwrap().mode() & 0o777, 0o600);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    // From now on the disk is only read.
    let (before, files) = (on_disk(&state), names(&room.state));
    let marked = fs::metadata(crate::live::lock_path(&state.queue)).unwrap().modified().unwrap();
    assert_eq!(state.change(Wait::Admin, add).unwrap(), 5);
    assert_eq!((tickets(&state), on_disk(&state), names(&room.state)), (vec![4, 5], before, files));
    assert_eq!(fs::metadata(crate::live::lock_path(&state.queue)).unwrap().modified().unwrap(), marked);
}

fn names(dir: &Path) -> Vec<std::ffi::OsString> {
    let mut names: Vec<_> = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    names.sort();
    names
}

#[test]
fn a_pointer_of_an_earlier_boot_is_an_empty_queue_with_later_tickets() {
    let room = Room::new("boot");
    let state = store(&room, TEST_BOOT);
    assert_eq!([(); 3].map(|()| state.change(Wait::Admin, add).unwrap()), [1, 2, 3]);
    fs::remove_dir_all(room.user()).unwrap();
    let next = store(&room, LATER);
    assert!(next.visible().unwrap().is_empty() && absent(&next).is_none());
    assert_eq!(next.stamp().unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(next.change(Wait::Admin, add).unwrap(), 2, "as far as the pointer knew");
    assert_eq!(pointer(&next).unwrap().boot, LATER);
    assert_eq!(tickets(&next), [2]);
}

#[test]
fn whoever_cannot_see_the_place_refuses_and_leaves_everything() {
    let (room, other) = (Room::new("hidden"), Room::new("hidden-other"));
    let state = store(&room, TEST_BOOT);
    state.change(Wait::Admin, add).unwrap();
    let before = on_disk(&state);
    let inside = Store { memory: Some(other.memory()), ..store(&room, TEST_BOOT) };
    let none = Store { memory: None, ..store(&room, TEST_BOOT) };
    for sandbox in [&inside, &none] {
        let refused = sandbox.change(Wait::Admin, |_| -> io::Result<((), bool)> { panic!("nothing may be decided on another queue") });
        for error in [refused.unwrap_err(), sandbox.visible().unwrap_err(), sandbox.stamp().unwrap_err()] {
            assert!(unreachable(&error), "{error}");
        }
        assert!(Snapshot::default().poll(sandbox).is_err_and(|e| unreachable(&e)));
    }
    assert_eq!((on_disk(&state), names(&other.shm).len()), (before, 0));
    // Damage is something else.
    fs::write(own_folder(&room).join(QUEUE), "{").unwrap();
    let damaged = state.visible().unwrap_err();
    assert!(damaged.kind() == io::ErrorKind::InvalidData && !unreachable(&damaged));
    assert!(state.change(Wait::Admin, add).is_err(), "a damaged queue of this boot is not replaced");
}

/// A copy, a snapshot, or the same folder mounted again: the pointer is the same, the lock file may not be.
#[test]
fn a_copied_pointer_is_refused_while_its_queue_is_in_use_and_then_replaced() {
    let (room, copy) = (Room::new("copied"), Room::new("copied-copy"));
    let state = store(&room, TEST_BOOT);
    let running = owner(&state);
    let copied = Store::at(&copy.state, TEST_BOOT.into(), copy.state.join("evolution.json"), Some(room.memory()));
    let take = || fs::copy(&state.queue, &copied.queue).unwrap();
    take();
    let refused = copied.change(Wait::Admin, |_| -> io::Result<((), bool)> { panic!("nothing may be decided on another queue") });
    assert!(unreachable(&refused.unwrap_err()) && unreachable(&copied.visible().unwrap_err()));
    assert_eq!(tickets(&state), [1]);
    state.change(Wait::Admin, |q| Ok((q.rows.clear(), true))).unwrap();
    drop(running);
    // Nobody needs it, or it is gone.
    for folders in [2, 1] {
        assert!(copied.visible().unwrap().is_empty() && absent(&copied).is_none());
        assert_eq!(copied.stamp().unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(copied.change(Wait::Admin, add).unwrap(), 2);
        assert_eq!((tickets(&copied), fs::read_dir(room.user()).unwrap().count()), (vec![2], folders));
        assert!(tickets(&state).is_empty(), "each has its own");
        fs::remove_dir_all(room.user()).unwrap();
        take();
    }
}

/// Only a Borg in the original folder could tidy up its queue, and there may be none any more.
#[test]
fn a_copied_pointer_is_not_refused_for_what_the_dead_left() {
    let (room, copy) = (Room::new("dead"), Room::new("dead-copy"));
    let state = store(&room, TEST_BOOT);
    let copied = Store::at(&copy.state, TEST_BOOT.into(), copy.state.join("evolution.json"), Some(room.memory()));
    let live = Process::current().unwrap();
    let dead = Process { birth: live.birth + 1, ..live };
    let receipt = |expires| crate::schedule::Receipt {
        expires,
        ..crate::schedule::Receipt::new(2, 1, crate::schedule::Outcome::Applied, "test", Demand { cpu: 1, memory_mib: 1 })
    };
    // Only what is in the file counts: the row of a job that crashed, and a note about the group of an earlier one.
    let left = |owner, expires| {
        state
            .change(Wait::Admin, |q| {
                q.next = 5;
                q.rows = vec![job(owner, 3)];
                q.cleanup = vec![Cleanup { ticket: 1, owner: dead, leaf: leaf(1) }];
                q.receipts = vec![receipt(expires)];
                Ok(((), true))
            })
            .unwrap();
        fs::copy(&state.queue, &copied.queue).unwrap();
    };
    for (owner, expires) in [(live, 1), (dead, u64::MAX)] {
        left(owner, expires);
        assert!(unreachable(&copied.visible().unwrap_err()));
        assert!(unreachable(&copied.change(Wait::Admin, add).unwrap_err()), "a job or a caller still needs it");
    }
    left(dead, 1);
    let original = fs::read(own_folder(&room).join(QUEUE)).unwrap();
    assert!(copied.visible().unwrap().is_empty() && absent(&copied).is_none());
    assert_eq!(copied.change(Wait::Admin, add).unwrap(), 5);
    assert_eq!(tickets(&copied), [5]);
    assert_ne!(pointer(&copied).unwrap().place(), pointer(&state).unwrap().place());
    assert!(fs::read_dir(room.user()).unwrap().any(|dir| fs::read(dir.unwrap().path().join(QUEUE)).unwrap() == original), "the original stays as it was");
}

#[test]
fn a_loss_is_no_empty_queue_until_every_owner_is_back() {
    let room = Room::new("loss");
    let state = store(&room, TEST_BOOT);
    let (first, second) = (owner(&state), owner(&state));
    for seat in [&first, &second] {
        state.keep(seat).unwrap();
    }
    let rows = |state: &Store| encode(&state.load().unwrap().rows.iter().map(|row| (row.ticket, row.owner, row.grant)).collect::<Vec<_>>()).unwrap();
    let before = rows(&state);
    fs::remove_dir_all(room.user()).unwrap();
    let (files, shm) = (names(&room.state), names(&room.shm));
    assert!(tickets(&state).is_empty() && state.visible_queue().unwrap().absent.is_some());
    assert_eq!((names(&room.state), names(&room.shm)), (files, shm), "a view makes nothing again");
    // Somebody new comes first. It gets a later ticket and learns who is missing.
    let late = state.change(Wait::Admin, |q| add(q).map(|(ticket, dirty)| ((ticket, q.absent), dirty))).unwrap();
    assert!(late.0 == 3 && late.1.is_some(), "{late:?}");
    state.keep(&second).unwrap();
    assert_eq!((absent(&state), tickets(&state)), (Some(1), vec![2, 3]));
    state.keep(&first).unwrap();
    assert_eq!((absent(&state), tickets(&state)), (None, vec![1, 2, 3]));
    state.change(Wait::Admin, |q| Ok((q.rows.pop(), true))).unwrap();
    assert_eq!(rows(&state), before, "the same ticket, owner and share");
    assert_eq!(state.load().unwrap().rows[0].revision, 1, "a lost request had the number before");
    // The file alone, with the folder still there.
    fs::remove_file(own_folder(&room).join(QUEUE)).unwrap();
    assert!(absent(&state).is_some());
    // An owner that ends instead of coming back is waited for no longer.
    drop(first);
    assert_eq!(absent(&state), Some(2));
    drop(second);
    assert_eq!(absent(&state), None);
}

#[test]
fn a_waiter_comes_back_unless_its_time_is_over_and_a_released_share_does_not() {
    let room = Room::new("waiter");
    let state = store(&room, TEST_BOOT);
    let wait = |deadline| {
        state
            .change(Wait::Admin, |q| {
                let ticket = q.issue()?;
                let me = Process::current()?;
                let row = Row {
                    ticket,
                    owner: me,
                    deadline,
                    profile: "d".repeat(64),
                    request: Demand { cpu: 1, memory_mib: 4 },
                    allowed: [6].into_iter().collect(),
                    ..Row::default()
                };
                q.rows.push(row.clone());
                Ok((Seat::new(ticket, me, q.claim(&state, ticket)?, Some(row)), true))
            })
            .unwrap()
    };
    // Its time ends while it is not in the queue.
    let (patient, over, running) = (wait(u64::MAX), wait(u64::MAX), owner(&state));
    let late = Row { deadline: 1, ..state.load().unwrap().rows.remove(1) };
    over.note(&Queue { rows: vec![late], ..state.empty() }, None);
    running.free();
    fs::remove_dir_all(room.user()).unwrap();
    // It decided on a grant that could not be written.
    patient.granted().unwrap();
    assert_eq!(state.visible_queue().unwrap().absent, Some(patient.ticket));
    for seat in [&patient, &over, &running] {
        state.keep(seat).unwrap();
    }
    assert_eq!((absent(&state), tickets(&state)), (None, vec![patient.ticket]));
}

#[test]
fn a_loss_between_reading_and_writing_costs_nobody_a_row() {
    let room = Room::new("race");
    let state = store(&room, TEST_BOOT);
    let running = owner(&state);
    let added = state
        .change(Wait::Admin, |q| {
            fs::remove_dir_all(room.user())?;
            add(q)
        })
        .unwrap();
    assert_eq!((absent(&state), tickets(&state)), (None, vec![running.ticket, added]));
}

#[test]
fn a_place_that_cannot_be_made_again_is_left_for_the_disk_only_with_everybody() {
    let room = Room::new("remake");
    let state = store(&room, TEST_BOOT);
    let (first, second) = (owner(&state), owner(&state));
    fs::remove_dir_all(room.user()).unwrap();
    fs::write(room.user(), "somebody else was faster").unwrap();
    let before = on_disk(&state);
    assert!(state.submit_as(Some(&first), Wait::Admin, Stay).is_err());
    assert_eq!(on_disk(&state), before, "an older borg would take it for a whole queue");
    drop(second);
    state.submit_as(Some(&first), Wait::Admin, Stay).unwrap();
    assert!(pointer(&state).is_none());
    assert_eq!((absent(&state), tickets(&state)), (None, vec![first.ticket]));
}

#[test]
fn without_a_folder_or_claims_the_queue_stays_on_the_disk() {
    let room = Room::new("stays");
    fs::write(room.user(), "foreign").unwrap();
    let state = store(&room, TEST_BOOT);
    state.change(Wait::Admin, add).unwrap();
    assert!(pointer(&state).is_none() && tickets(&state) == [1]);
    drop(room);
    let room = Room::new("stays-unclaimed");
    let state = store(&room, TEST_BOOT);
    prepare(&room.state).unwrap();
    fs::create_dir(&state.owners).unwrap();
    let seat = owner(&state);
    assert!(!seat.claimed() && pointer(&state).is_none() && tickets(&state) == [1]);
    // In memory a job without a claim would be forgotten with the queue.
    fs::remove_dir(&state.owners).unwrap();
    state.change(Wait::Admin, |q| Ok((q.rows.clear(), true))).unwrap();
    state.change(Wait::Admin, add).unwrap();
    assert!(pointer(&state).is_some());
    let _ = fs::remove_file(&state.owners);
    fs::create_dir(&state.owners).unwrap();
    assert!(state.change(Wait::Admin, |q| Ok((q.claim(&state, 9)?.is_some(), true))).is_err());
}

#[test]
fn a_quiet_owner_does_not_read_the_queue() {
    let room = Room::new("quiet");
    let state = store(&room, TEST_BOOT);
    let seat = owner(&state);
    state.keep(&seat).unwrap();
    state.change(Wait::Admin, add).unwrap();
    READS.set(0);
    state.keep(&seat).unwrap();
    assert_eq!(READS.get(), 0, "in memory a change of another job is none of its business");
}

#[test]
fn an_older_borg_fails_on_a_pointer_and_says_what_to_do() {
    let room = Room::new("older");
    let state = store(&room, TEST_BOOT);
    state.change(Wait::Admin, add).unwrap();
    let error = serde_json::from_slice::<Queue>(&fs::read(&state.queue).unwrap()).unwrap_err().to_string();
    assert!(error.contains("needs borg 0.18 or newer") && error.contains("delete ~/.local/state/borg/schedule/queue.json"), "{error}");
    assert!(on_disk(&state).0.len() < POINTER_BYTES as usize, "{}", on_disk(&state).0.len());
}
