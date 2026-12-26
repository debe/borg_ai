use super::*;
use crate::schedule::journal::bench::Files;
use crate::schedule::protocol::{self, Need};

fn state(name: &str) -> (Files, Store) {
    let files = Files(std::env::temp_dir().join(format!("borg-turns-{name}-{}", std::process::id())));
    let store = Store::under(&files.0, store::TEST_BOOT.into());
    (files, store)
}

fn key(n: usize) -> String {
    format!("{n:064x}")
}

fn shrink(store: &Store, key: &str) -> Sizing {
    take(store, key, |turn| protocol::size(Need::Below, Some(turn))).unwrap()
}

#[test]
fn drones_that_start_at_once_take_turns_too() {
    let (_files, store) = state("drones");
    let full = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..5 {
            scope.spawn(|| {
                for _ in 0..5 {
                    if shrink(&store, &key(1)) == Sizing::Refresh {
                        full.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            });
        }
    });
    assert_eq!(full.into_inner(), 5, "one of every five, whoever runs it");
}

#[test]
fn a_file_nobody_can_read_starts_again_and_the_oldest_key_goes_first() {
    let (_files, store) = state("damaged");
    for n in 0..=PROFILES {
        shrink(&store, &key(n));
    }
    let entries = || File::parse(&std::fs::read(&store.turns).unwrap()).unwrap().keys.len();
    assert_eq!(entries(), PROFILES);
    assert_eq!((peek(&store, &key(0)), peek(&store, &key(1)).spent()), (Spent::default(), 1));
    for bad in ["", "\0\0\0", "{", r#"{"version":1,"sequence":1,"keys":{"x":{"updated":1,"smaller":1}}}"#] {
        std::fs::write(&store.turns, bad).unwrap();
        assert_eq!(peek(&store, &key(1)), Spent::default());
        assert_eq!(shrink(&store, &key(1)), Sizing::Less(Spent::new(1).unwrap()), "{bad}");
        assert_eq!(entries(), 1);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn turns_are_taken_in_memory_and_copied_to_the_disk_later() {
    let room = crate::schedule::place::tests::Room::new("turns");
    let store = Store::roomy(&room);
    let (one, two) = ("a".repeat(64), "b".repeat(64));
    give_back(&store, &one).unwrap();
    let first = std::fs::read(&store.turns).unwrap();
    // The queue moves to memory. Its folder begins with the turns of the disk.
    store.change(Wait::Admin, |q| Ok((q.issue()?, true))).unwrap();
    give_back(&store, &two).unwrap();
    assert_eq!([&one, &two].map(|key| peek(&store, key)), [Spent::FULL; 2]);
    assert_eq!(std::fs::read(&store.turns).unwrap(), first, "no job waits for the disk");
    keep(&store).unwrap();
    std::fs::remove_dir_all(room.user()).unwrap();
    assert_eq!([&one, &two].map(|key| peek(&store, key)), [Spent::FULL; 2], "after a logout the copy counts");
}
