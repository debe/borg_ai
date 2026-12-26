use std::sync::atomic::AtomicU64;

use super::*;
use crate::schedule::history::{self, Feedback, History};
use crate::schedule::journal::bench::Files;
use crate::schedule::store::{TEST_BOOT, Wait};
use crate::schedule::{Capacity, Demand, Observation, journal, usage};

fn key(n: u8) -> String {
    format!("{n:064x}")
}

fn sample() -> Observation {
    let initial = Demand { cpu: 1, memory_mib: 64 };
    Observation { initial, maximum: initial, capacity: Capacity { cpu: 4, memory_mib: 4096, available_mib: None }, ..Observation::default() }
}

/// Without memory: everything is in the state folder, which goes with the test.
fn plain(name: &str) -> (Files, Store) {
    let files = Files(std::env::temp_dir().join(format!("borg-late-{name}-{}", std::process::id())));
    let _ = fs::remove_dir_all(&files.0);
    fs::create_dir_all(&files.0).unwrap();
    let store = Store::under(&files.0, TEST_BOOT.into());
    (files, store)
}

pub(in crate::schedule) fn teach(store: &Store, n: u8) {
    history::hand_over(store, &Desk::open(store), &Feedback { key: key(n).into(), origin: None, sample: sample() }).unwrap();
}

fn line(ticket: u64) -> Vec<u8> {
    format!(r#"{{"v":1,"ms":{},"ticket":{ticket},"outcome":"finished"}}"#, 1_800_000_000_000 + ticket).into_bytes()
}

fn leave(shelf: &Shelf, ticket: u64) {
    shelf.put(Kind::Line, &line(ticket)).unwrap();
}

fn tickets(text: &[u8]) -> Vec<u64> {
    text.split(|&b| b == b'\n').filter_map(journal::parse).filter_map(|line| line.ticket).collect()
}

/// How many runs are known: in the file, and with what waits.
fn taught(store: &Store) -> (usize, usize) {
    let count = |h: History| h.profiles().map(|profile| profile.samples().count()).sum();
    (store.history.exists().then(|| History::read(&store.history).unwrap()).map_or(0, count), count(History::load(store).unwrap()))
}

fn only(store: &Store) -> Shelf {
    let mut all = Shelf::all(store);
    assert_eq!(all.len(), 1);
    all.remove(0)
}

#[test]
fn what_waits_counts_at_once_and_arrives_once() {
    let (_files, store) = plain("arrives");
    assert_eq!(taught(&store), (0, 0));
    (1..=3).for_each(|n| teach(&store, n));
    assert_eq!(taught(&store), (0, 3));
    assert_eq!(history::profile(&store, &key(2)).len(), 1);
    writer::all(&store).unwrap();
    assert_eq!(taught(&store), (3, 3));
    assert!(!only(&store).waits().unwrap() && only(&store).intent(Kind::Feedback).unwrap().is_none());
    writer::all(&store).unwrap();
    assert_eq!(taught(&store), (3, 3));
    // An older Borg, or another shelf, wrote in between: what waits is added to that.
    teach(&store, 4);
    history::record(&store, &key(5), sample()).unwrap();
    assert_eq!(taught(&store), (4, 5));
    writer::all(&store).unwrap();
    assert_eq!(taught(&store), (5, 5));
}

/// Every end that a writer can come to between two of its steps.
#[test]
fn a_replaced_file_has_each_record_once_wherever_the_last_writer_ended() {
    let next = |store: &Store, shelf: &Shelf, names: &[String]| {
        let records: Vec<_> = names.iter().map(|name| shelf.read(name).unwrap().unwrap()).collect();
        store::draft(&shelf.draft(&store.history), &history::with(store::bytes(&store.history).unwrap().as_deref(), &records).unwrap()).unwrap();
    };
    for steps in 0..=5 {
        let (_files, store) = plain(&format!("ends-{steps}"));
        history::record(&store, &key(9), sample()).unwrap();
        (1..=2).for_each(|n| teach(&store, n));
        let shelf = only(&store);
        let names = shelf.names(Kind::Feedback).unwrap();
        if steps >= 1 {
            next(&store, &shelf, &names);
        }
        if steps >= 2 {
            shelf.intend(Kind::Feedback, &Intent { names: names.clone(), after: None }).unwrap();
        }
        if steps >= 3 {
            store::publish(&shelf.draft(&store.history), &store.history).unwrap();
        }
        if steps >= 4 {
            fs::remove_file(shelf.file(&names[0])).unwrap();
        }
        if steps >= 5 {
            fs::remove_file(shelf.file(&names[1])).unwrap();
        }
        let written = if steps >= 3 { 3 } else { 1 };
        assert_eq!(taught(&store), (written, 3), "after step {steps}");
        // Another job ends before the next writer comes.
        teach(&store, 3);
        assert_eq!(taught(&store), (written, 4), "after step {steps}");
        writer::all(&store).unwrap();
        assert_eq!(taught(&store), (4, 4), "after step {steps}");
        assert!(!shelf.waits().unwrap() && !shelf.draft(&store.history).exists(), "after step {steps}");
    }
}

/// The word of the rename is there before it, whatever happens right after.
#[test]
fn a_file_is_replaced_only_after_the_word_of_it() {
    let (_files, store) = plain("before");
    (1..=2).for_each(|n| teach(&store, n));
    let shelf = only(&store);
    let mut names = shelf.names(Kind::Feedback).unwrap();
    let records: Vec<_> = names.iter().map(|name| shelf.read(name).unwrap().unwrap()).collect();
    // A folder cannot be removed as a file, so the writer fails as soon as it has replaced the file.
    fs::create_dir(shelf.file("folder")).unwrap();
    names.insert(0, "folder".to_owned());
    shelf.publish(Kind::Feedback, &store.history, names, &history::with(None, &records).unwrap()).unwrap_err();
    assert_eq!((taught(&store), shelf.names(Kind::Feedback).unwrap().len()), ((2, 2), 2));
    fs::remove_dir(shelf.file("folder")).unwrap();
    writer::all(&store).unwrap();
    assert_eq!((taught(&store), shelf.waits().unwrap()), ((2, 2), false));
}

/// The file is replaced between the look at what waits and the look at the file.
#[test]
fn a_reader_looks_again_when_the_file_changed_meanwhile() {
    let (_files, store) = plain("again");
    teach(&store, 1);
    let mut looks = 0;
    let mut look = |busy: bool| {
        together(&store.history, || {
            let waiting = only(&store).waiting(Kind::Feedback, &store.history).unwrap();
            if looks == 0 || busy {
                teach(&store, 2);
                writer::all(&store).unwrap();
            }
            looks += 1;
            waiting
        })
        .unwrap()
    };
    let (bytes, waiting) = look(false);
    assert_eq!((bytes, waiting), (store::bytes(&store.history).unwrap(), vec![]));
    let (bytes, waiting) = look(true);
    assert_eq!((bytes, waiting), (store::bytes(&store.history).unwrap(), vec![]), "and that ends");
    assert_eq!(looks, 2 + usize::from(LOOKS));
}

#[test]
fn a_word_nobody_can_read_writes_no_record_twice() {
    let (_files, store) = plain("word");
    teach(&store, 1);
    let shelf = only(&store);
    fs::write(shelf.file(Kind::Feedback.intent()), "{\"na").unwrap();
    writer::all(&store).unwrap();
    assert_eq!(taught(&store), (0, 0), "it may have been written");
    teach(&store, 2);
    writer::all(&store).unwrap();
    assert_eq!(taught(&store), (1, 1));
}

#[test]
fn an_appended_file_has_each_line_once_wherever_the_last_writer_ended() {
    let whole = |tickets: &[u64]| tickets.iter().flat_map(|&n| [line(n), b"\n".to_vec()].concat()).collect::<Vec<u8>>();
    // What the last writer got into the file, whether another Borg dropped the old line since, which replaces the
    // file, and what the writer removed.
    let torn = &whole(&[2])[..20];
    let unended = &whole(&[2])[..whole(&[2]).len() - 1];
    for (case, (added, pruned, removed)) in [
        (vec![], false, 0),
        (whole(&[2]), false, 0),
        ([&whole(&[2]), torn].concat(), false, 0),
        (torn.to_vec(), false, 0),
        (unended.to_vec(), false, 0),
        (whole(&[2, 3]), false, 0),
        (whole(&[2, 3]), true, 0),
        (whole(&[2, 3]), false, 1),
    ]
    .into_iter()
    .enumerate()
    {
        let (_files, store) = plain(&format!("append-{case}"));
        let before = whole(&[1]);
        fs::write(&store.journal, &before).unwrap();
        let shelf = Shelf::make(&store).unwrap();
        (2..=3).for_each(|n| leave(&shelf, n));
        let names = shelf.names(Kind::Line).unwrap();
        let end = fs::metadata(&store.journal).unwrap();
        let after = Some(End { device: std::os::unix::fs::MetadataExt::dev(&end), inode: std::os::unix::fs::MetadataExt::ino(&end), len: end.len() });
        shelf.intend(Kind::Line, &Intent { names: names.clone(), after }).unwrap();
        if pruned {
            store::replace_unsynced(&store.journal, &added).unwrap();
        } else {
            fs::write(&store.journal, [before, added].concat()).unwrap();
        }
        names.iter().take(removed).for_each(|name| fs::remove_file(shelf.file(name)).unwrap());
        leave(&shelf, 4);
        writer::all(&store).unwrap();
        assert_eq!(tickets(&fs::read(&store.journal).unwrap()), [1, 2, 3, 4][usize::from(pruned)..], "case {case}");
        assert!(!shelf.waits().unwrap());
    }
}

/// A record is waiting or in the file at every moment, and never both.
#[test]
fn a_reader_beside_a_writer_misses_and_doubles_nothing() {
    const JOBS: u64 = 120;
    let (_files, store) = plain("reader");
    let (begun, put) = (AtomicU64::new(0), AtomicU64::new(0));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for n in 0..JOBS {
                begun.fetch_add(1, Ordering::SeqCst);
                teach(&store, u8::try_from(n % 20).unwrap());
                put.fetch_add(1, Ordering::SeqCst);
            }
        });
        scope.spawn(|| {
            while put.load(Ordering::SeqCst) < JOBS {
                writer::all(&store).unwrap();
            }
        });
        while put.load(Ordering::SeqCst) < JOBS {
            let least = put.load(Ordering::SeqCst);
            let seen = u64::try_from(taught(&store).1).unwrap();
            let most = begun.load(Ordering::SeqCst);
            assert!((least..=most).contains(&seen), "{seen} of {least} to {most}");
        }
    });
    writer::all(&store).unwrap();
    assert_eq!(taught(&store), (120, 120));
}

#[test]
fn a_shelf_takes_so_much_and_no_more() {
    let (_files, store) = plain("bound");
    let shelf = Shelf::make(&store).unwrap();
    (1..MOST).for_each(|n| fs::write(shelf.file(&n.to_string()), "").unwrap());
    let desk = Desk::open(&store);
    desk.put(Kind::Line, &serde_json::json!({"n": 1})).unwrap();
    for desk in [desk, Desk::open(&store)] {
        assert!(matches!(desk.put(Kind::Line, &serde_json::json!({"n": 2})), Err(LateError::Full)));
    }
    assert_eq!(shelf.entries().unwrap().len(), MOST);
    fs::remove_file(shelf.file("1")).unwrap();
    assert!(matches!(Desk::open(&store).put(Kind::Line, &"x".repeat(BYTES)), Err(LateError::Long)));
    assert_eq!(shelf.entries().unwrap().len(), MOST - 1);
}

#[test]
fn a_file_that_takes_nothing_stays_and_holds_up_no_other() {
    let (_files, store) = plain("damaged");
    teach(&store, 1);
    leave(&only(&store), 1);
    fs::write(&store.history, "{").unwrap();
    assert!(history::hand_over(&store, &Desk::open(&store), &Feedback { key: key(2).into(), origin: None, sample: sample() }).is_err(), "the job says so");
    writer::all(&store).unwrap();
    assert_eq!(fs::read(&store.history).unwrap(), b"{");
    assert_eq!(tickets(&fs::read(&store.journal).unwrap()), [1]);
    assert!(!only(&store).waits().unwrap());
    // A disk that has no room is another matter: the records wait for the next writer, and the others go on.
    fs::remove_file(&store.history).unwrap();
    teach(&store, 3);
    leave(&only(&store), 2);
    fs::create_dir(only(&store).draft(&store.history)).unwrap();
    writer::all(&store).unwrap_err();
    assert_eq!(tickets(&fs::read(&store.journal).unwrap()), [1, 2]);
    assert_eq!(taught(&store), (0, 1));
    fs::remove_dir(only(&store).draft(&store.history)).unwrap();
    writer::all(&store).unwrap();
    assert_eq!(taught(&store), (1, 1));
}

/// What one record cannot be added to costs the others nothing, and its job says so.
#[test]
fn a_record_that_does_not_fit_goes_alone() {
    let (_files, store) = plain("alone");
    let odd = Feedback { key: key(1).into(), origin: std::num::NonZeroU64::new(u64::MAX), sample: sample() };
    history::hand_over(&store, &Desk::open(&store), &odd).unwrap_err();
    only(&store).put(Kind::Feedback, &serde_json::to_vec(&odd).unwrap()).unwrap();
    teach(&store, 2);
    assert_eq!(taught(&store), (0, 1));
    writer::all(&store).unwrap();
    assert_eq!(taught(&store), (1, 1));
}

#[test]
fn what_is_no_record_goes_and_what_a_dead_job_began_too() {
    let (_files, store) = plain("sweep");
    let shelf = Shelf::make(&store).unwrap();
    for kind in Kind::ALL {
        fs::write(shelf.file(&format!("0{}", kind.ending())), "{\"odd\":1}").unwrap();
        fs::write(shelf.file(&format!("1{}", kind.ending())), "").unwrap();
    }
    leave(&shelf, 7);
    let begun = |pid: u32| format!("0-{pid:08x}-0.{NEW}");
    // Larger than any process number the kernel gives.
    for pid in [std::process::id(), 0x7fff_ffff] {
        fs::write(shelf.file(&begun(pid)), "").unwrap();
    }
    writer::all(&store).unwrap();
    assert_eq!(tickets(&fs::read(&store.journal).unwrap()), [7]);
    let mut left = shelf.entries().unwrap();
    left.sort();
    assert_eq!(left, [begun(std::process::id()), LOCK.to_owned()]);
}

#[test]
fn one_writer_at_a_time() {
    let (_files, store) = plain("one");
    leave(&Shelf::make(&store).unwrap(), 1);
    let first = only(&store).claim().unwrap().unwrap();
    writer::all(&store).unwrap();
    assert!(only(&store).waits().unwrap() && !store.journal.exists());
    drop(first);
    writer::all(&store).unwrap();
    assert!(!only(&store).waits().unwrap());
}

/// Its lock is held elsewhere for longer than a job would wait, and then free.
#[test]
fn a_busy_file_keeps_its_records() {
    let (_files, store) = plain("busy");
    teach(&store, 1);
    let lock = store::lock(&store.history, Wait::Admin).unwrap();
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| writer::all(&store));
        assert_eq!(taught(&store), (0, 1));
        drop(lock);
        writer.join().unwrap().unwrap();
    });
    assert_eq!(taught(&store), (1, 1));
}

#[test]
fn a_run_refused_before_there_was_a_scheduler_leaves_nothing() {
    let (files, _) = plain("nowhere");
    let gone = files.0.join("gone");
    let store = Store::under(&gone, TEST_BOOT.into());
    let argv = ["/bin/sh".into()];
    let spec = crate::schedule::Spec { argv: &argv, label: None, hints: crate::schedule::Hints::default(), no_borrow: false };
    let (desk, trail) = (Desk::open(&store), journal::Trail::default());
    journal::hand_over(&store, &desk, &spec, &trail, journal::Outcome::Refused);
    usage::hand_over(&store, &desk, &spec, &trail, journal::Outcome::Refused);
    wake(&store);
    assert!(!gone.exists());
}

/// As with `sudo -E`: what is made there would be closed to the owner. Everybody may write to `/tmp`, which is root's.
#[test]
fn nothing_is_made_in_the_state_folder_of_another_user() {
    let theirs = std::path::Path::new("/tmp");
    let store = Store::under(theirs, format!("not-ours-{}", std::process::id()));
    if store.own().is_ok() {
        eprintln!("skipped: /tmp is this user's");
        return;
    }
    let shelf = Files(store.shelf());
    let refused = Desk::open(&store).put(Kind::Line, &1).unwrap_err();
    assert!(refused.to_string().contains("belongs to user number"), "{refused}");
    assert!(!shelf.0.exists());
    // One that is there gets no lock and loses nothing.
    fs::create_dir(&shelf.0).unwrap();
    leave(&Shelf::Disk(shelf.0.clone()), 1);
    wake(&store);
    writer::all(&store).unwrap();
    assert!(!shelf.0.join(LOCK).exists());
    assert_eq!(Shelf::Disk(shelf.0.clone()).names(Kind::Line).unwrap().len(), 1);
}

#[test]
fn a_shelf_of_another_boot_is_thrown_away() {
    let (files, store) = plain("boot");
    let before = Store::under(&files.0, "11111111-2222-4333-8444-555555555555".into());
    teach(&before, 1);
    teach(&store, 2);
    assert_eq!(taught(&store), (0, 1));
    // Its removal may take as long as a disk likes: only the one writer of a shelf waits for it, and not before the records.
    let first = only(&store).claim().unwrap().unwrap();
    writer::all(&store).unwrap();
    assert!(before.shelf().exists());
    drop(first);
    writer::all(&store).unwrap();
    assert_eq!(taught(&store), (1, 1));
    assert!(!before.shelf().exists() && store.shelf().exists());
}

#[cfg(target_os = "linux")]
mod memory {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;
    use crate::schedule::place::tests::Room;

    #[test]
    fn records_wait_in_memory_for_their_user_alone_and_outlive_a_new_queue() {
        let room = Room::new("late");
        let store = Store::roomy(&room);
        teach(&store, 1);
        leave(&only(&store), 1);
        assert!(!store.shelf().exists() && fs::read_dir(&room.state).unwrap().next().is_none(), "the job wrote nothing to the disk");
        let shelf = fs::read_dir(room.user()).unwrap().next().unwrap().unwrap().path();
        let name = shelf.file_name().unwrap().to_str().unwrap().strip_suffix("-late").unwrap();
        assert!(name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit()), "{name}");
        for entry in fs::read_dir(&shelf).unwrap().map(Result::unwrap) {
            let name = entry.file_name().into_string().unwrap();
            assert_eq!(entry.metadata().unwrap().permissions().mode() & 0o777, 0o600, "{name}");
            let known = name.trim_end_matches(".feedback").trim_end_matches(".line");
            assert!(known.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'), "{name}");
        }
        assert_eq!(fs::metadata(&shelf).unwrap().permissions().mode() & 0o777, 0o700);
        // The queue moves to memory, is lost and made again. Each time its own folder begins empty.
        for _ in 0..2 {
            store.change(Wait::Admin, |q| Ok((q.issue()?, true))).unwrap();
            fs::remove_dir_all(room.user().join(name)).unwrap();
        }
        assert_eq!(taught(&store), (0, 1));
        writer::all(&store).unwrap();
        assert_eq!((taught(&store), tickets(&fs::read(&store.journal).unwrap())), ((1, 1), vec![1]));
        assert_eq!(fs::metadata(&store.history).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn the_writer_copies_the_turns_too() {
        let room = Room::new("late-turns");
        let store = Store::roomy(&room);
        store.change(Wait::Admin, |q| Ok((q.issue()?, true))).unwrap();
        crate::schedule::turns::give_back(&store, &key(1)).unwrap();
        assert!(!store.turns.exists());
        teach(&store, 1);
        writer::all(&store).unwrap();
        assert!(store.turns.exists());
    }

    #[test]
    fn without_the_memory_they_wait_in_the_state_folder_and_a_writer_takes_both() {
        let room = Room::new("late-both");
        let store = Store::roomy(&room);
        teach(&store, 1);
        let shelf = fs::read_dir(room.user()).unwrap().next().unwrap().unwrap().path();
        let aside = room.shm.join("aside");
        // Something else has the name for a while.
        fs::rename(&shelf, &aside).unwrap();
        fs::write(&shelf, "").unwrap();
        teach(&store, 2);
        assert_eq!(fs::metadata(store.shelf()).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(taught(&store), (0, 1));
        fs::remove_file(&shelf).unwrap();
        fs::rename(&aside, &shelf).unwrap();
        assert_eq!(taught(&store), (0, 2));
        writer::all(&store).unwrap();
        assert_eq!(taught(&store), (2, 2));
    }

    #[test]
    fn the_views_show_a_job_whose_line_waits_and_show_it_once() {
        let room = Room::new("late-views");
        let store = Store::roomy(&room);
        let mut recent = journal::Recent::of(Store::roomy(&room));
        let mut ledger = journal::Ledger::at(Some(store.journal.clone()));
        let mut seen = || {
            recent.refresh();
            let waiting = lines(&store);
            ledger.refresh();
            let shown = {
                let missing = ledger.missing(&waiting);
                ledger.records.iter().chain(&missing).filter_map(|job| job.ticket).collect::<Vec<_>>()
            };
            (recent.tickets(), shown)
        };
        assert_eq!(seen(), (vec![], vec![]));
        let shelf = Shelf::make(&store).unwrap();
        leave(&shelf, 1);
        leave(&shelf, 2);
        assert_eq!(seen(), (vec![2, 1], vec![1, 2]));
        writer::all(&store).unwrap();
        assert_eq!(seen(), (vec![2, 1], vec![1, 2]));
        // The file is as it was.
        leave(&shelf, 3);
        assert_eq!(seen(), (vec![3, 2, 1], vec![1, 2, 3]));
        // Written, and not removed yet.
        shelf.put(Kind::Line, &line(2)).unwrap();
        assert_eq!(seen(), (vec![3, 2, 1], vec![1, 2, 3]));
    }
}
