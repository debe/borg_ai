use super::*;
use crate::schedule::journal::Share;
use crate::schedule::journal::bench::Files;
use crate::schedule::protocol::Spent;
use crate::schedule::store::TEST_BOOT;

const CAPACITY: Capacity = Capacity { cpu: 16, memory_mib: 32_768, available_mib: None };
const REQUEST: Demand = Demand { cpu: 8, memory_mib: 4096 };

/// A whole, successful run that used `mib`.
fn full(mib: u64) -> Run {
    Run {
        outcome: Outcome::Finished,
        exit: Some(0),
        asked_mib: Some(REQUEST.memory_mib),
        given: Share { cpu: REQUEST.cpu, memory_mib: REQUEST.memory_mib },
        peak_mib: Some(mib),
        peak_by: Some(PeakBy::Processes),
        measured: Some(Extent::Whole),
        client: false,
        borrowed: false,
    }
}

fn hints() -> Hints {
    Hints { cpu: Some(REQUEST.cpu), memory_mib: Some(REQUEST.memory_mib), ..Hints::default() }
}

fn ask(hints: Hints) -> Ask<'static> {
    Ask::new(("command", Some("kind")), hints, &Profile::default(), CAPACITY).unwrap()
}

fn sized(ask: &Ask<'_>, command: &[Run], kind: &[Run], turn: Spent) -> Size {
    let evidence = Evidence { command: command.to_vec(), kind: kind.to_vec() };
    Size::decide(ask, &evidence, |_, judged| protocol::size(judged, Some(turn))).unwrap()
}

fn given(command: &[Run]) -> u64 {
    let given = sized(&ask(hints()), command, &[], Spent::default()).given;
    assert_eq!(given.cpu, REQUEST.cpu, "a job has the CPUs it asks for");
    given.memory_mib
}

fn share(memory_mib: u64) -> Demand {
    Demand { memory_mib, ..REQUEST }
}

#[test]
fn three_runs_that_needed_less_give_the_next_one_less() {
    assert_eq!(given(&[full(500); 2]), REQUEST.memory_mib, "two say nothing");
    assert_eq!(given(&[full(500); 3]), 625, "a quarter more than the peak");
    assert_eq!(given(&[full(1); 3]), 2);
    let size = sized(&ask(hints()), &[full(500); 12], &[], Spent::default());
    assert_eq!(size.less().unwrap(), "requested 4096 MiB, gets 625: used at most 500 MiB in 12 runs");
}

#[test]
fn a_higher_need_counts_at_once_and_a_lower_one_when_the_old_runs_are_gone() {
    let mut runs = vec![full(100); RUNS];
    runs.push(full(1000));
    assert_eq!(given(&runs), 1250, "the latest run is never ignored");
    runs.push(full(100));
    assert_eq!(given(&runs), 125, "one of twenty is above the 95th percentile");
    let mut changed = vec![full(2000); RUNS];
    for lower in 1..RUNS {
        changed.push(full(100));
        let expected = if lower < RUNS - 1 { 2500 } else { 125 };
        assert_eq!(given(&changed), expected, "after {lower} runs of the changed command");
    }
}

#[test]
fn what_is_no_whole_successful_run_of_its_own_only_raises() {
    let failed = |mib| Run { exit: Some(1), ..full(mib) };
    let cancelled = |mib| Run { outcome: Outcome::Cancelled, ..full(mib) };
    let partial = |mib| Run { measured: Some(Extent::Partial), ..full(mib) };
    let borrowed = |mib| Run { borrowed: true, ..full(mib) };
    for other in [failed, cancelled, partial, borrowed] {
        assert_eq!(given(&[other(10); RUNS]), REQUEST.memory_mib, "it teaches no tiny need");
        let mut runs = vec![full(400); 3];
        runs.extend([other(10); 4]);
        assert_eq!(given(&runs), 500);
        runs.push(other(800));
        assert_eq!(given(&runs), 1000, "it needed at least that");
    }
}

#[test]
fn the_peak_of_one_process_is_not_that_of_the_job() {
    let largest_only = Run { peak_by: Some(PeakBy::Largest), ..full(100) };
    assert_eq!(given(&[largest_only; 5]), REQUEST.memory_mib);
}

#[test]
fn memory_goes_up_as_well_as_down_and_never_past_the_machine() {
    assert_eq!(given(&[full(6000); 3]), 7500, "more than asked for");
    assert_eq!(given(&[full(30_000); 3]), CAPACITY.memory_mib);
    let tight = Ask { pressure_mib: 900, ..ask(hints()) };
    assert_eq!(sized(&tight, &[full(100); 3], &[], Spent::default()).given.memory_mib, 900, "a limit that throttled it shows in no peak");
}

#[test]
fn the_kind_counts_until_the_command_itself_ran_often_enough() {
    let ask = ask(hints());
    let kind = [full(800); 3];
    let size = |command: &[Run], kind: &[Run]| sized(&ask, command, kind, Spent::default());
    assert_eq!(size(&[], &kind).given, share(1000));
    assert_eq!(size(&[full(100); 2], &kind).given, share(1000), "two runs of its own lower nothing");
    assert_eq!(size(&[full(1200)], &kind).given, share(1500), "but raise");
    assert_eq!(size(&[full(100); 3], &kind).given, share(125));
    assert_eq!(size(&[], &kind[..2]).given, REQUEST);
    assert!(size(&[], &kind).by_kind && !size(&[full(100); 3], &kind).by_kind);
    assert_eq!((ask.key(true), ask.key(false)), ("kind", "command"));
}

#[test]
fn every_fifth_smaller_share_is_the_request() {
    let size = sized(&ask(hints()), &[full(100); 3], &[], Spent::FULL);
    assert_eq!((size.sizing, size.given, size.less()), (Sizing::Refresh, REQUEST, None));
    assert_eq!(size.why(), "requested 8 CPU 4096 MiB, gets 8 CPU 4096 MiB: every fifth smaller share is the full request");
}

#[test]
fn the_older_learner_and_a_shared_daemon_keep_their_whole_estimate() {
    let runs = [full(100); 5];
    for policy in [Strategy::Baseline, Strategy::Probe, Strategy::Learned] {
        let timed = Ask { forecast: Forecast { policy, ..ask(hints()).forecast }, ..ask(hints()) };
        assert_eq!(sized(&timed, &runs, &[], Spent::default()).given, REQUEST);
    }
    let daemon = ask(Hints { shared_daemon: true, ..hints() });
    assert_eq!(sized(&daemon, &runs, &[], Spent::default()).given, REQUEST);
    let cold = ask(Hints::default());
    assert_eq!((cold.forecast.policy, cold.forecast.demand), (Strategy::Cold, Demand { cpu: 2, memory_mib: 1024 }));
    let size = sized(&cold, &runs, &[], Spent::default());
    assert_eq!((size.given, size.less()), (Demand { cpu: 2, memory_mib: 125 }, None), "nobody asked for more by a flag");
    assert_eq!(size.why(), "requested 1024 MiB, gets 125: used at most 100 MiB in 5 runs");
}

#[test]
fn a_command_seen_to_let_a_daemon_work_keeps_its_request_whatever_others_of_its_kind_used() {
    let ask = ask(hints());
    let small = full(11);
    let client = Run { measured: Some(Extent::Partial), client: true, ..small };
    let size = |command: &[Run], kind: &[Run]| sized(&ask, command, kind, Spent::default());
    let seen = size(&[client], &[small; 3]);
    assert_eq!((seen.given, seen.less()), (REQUEST, None), "its own run says so");
    assert!(seen.why().ends_with("its work is done by a shared daemon"), "{}", seen.why());
    assert_eq!(seen.under(&ask.forecast), seen);
    // Runs in which the client was too short to be seen teach no small need.
    let mut runs = vec![client];
    runs.resize(RUNS, small);
    assert_eq!(size(&runs, &[]).given, REQUEST);
    runs.push(small);
    assert_eq!(size(&runs, &[]).given, share(14), "it is no longer among the last");
    // One whose arguments are new each time has only its kind.
    let mixed = [small, client, small, small];
    assert_eq!(size(&[], &mixed).given, REQUEST);
    assert_eq!(size(&[small; 3], &mixed).given, share(14), "its own runs had none");
    let missed = Run { client: false, ..client };
    assert_eq!(size(&[missed], &[small, missed, small, small]).given, share(14), "partly measured for another reason");
}

#[test]
fn a_request_that_changed_under_the_queue_lock_counts() {
    let ask = ask(hints());
    let size = sized(&ask, &[full(100); 3], &[], Spent::default());
    assert_eq!(size.under(&ask.forecast), size);
    let other = Forecast { demand: share(5000), ..ask.forecast };
    assert_eq!(size.under(&other).given, other.demand);
    let other = Forecast { policy: Strategy::Baseline, ..ask.forecast };
    let size = size.under(&other);
    assert_eq!((size.given, size.less()), (REQUEST, None));
    assert_eq!(size.why(), "requested 8 CPU 4096 MiB, gets 8 CPU 4096 MiB: this command was timed with more and fewer CPUs");
}

fn state(name: &str) -> (Files, Store) {
    let files = Files(std::env::temp_dir().join(format!("borg-sizing-{name}-{}", std::process::id())));
    let store = Store::under(&files.0, TEST_BOOT.into());
    (files, store)
}

/// `usage.json` as three runs leave it.
fn known(store: &Store, command: &str) {
    for _ in 0..3 {
        usage::add(store, command, None, full(100)).unwrap();
    }
}

#[test]
fn an_estimate_takes_no_turn_and_a_run_without_a_share_gives_the_full_one_back() {
    let (_files, store) = state("turns");
    let key = "a".repeat(64);
    known(&store, &key);
    let ask = Ask { command: &key, kind: None, ..ask(hints()) };
    let less = |size: Size| size.given.memory_mib == 125;
    assert_eq!((0..9).filter(|_| less(peek(&store, &ask).unwrap())).count(), 9);
    assert!(!store.turns.exists());
    assert_eq!([(); 6].map(|()| less(take(&store, &ask))), [true, true, true, true, false, true]);
    for _ in 0..3 {
        take(&store, &ask);
    }
    let refresh = take(&store, &ask);
    assert_eq!(refresh.sizing, Sizing::Refresh);
    give_back(&store, &ask, &refresh);
    assert_eq!(peek(&store, &ask).unwrap().sizing, Sizing::Refresh, "the next one has it");
    assert_eq!(take(&store, &ask).sizing, Sizing::Refresh);
    let next = take(&store, &ask);
    assert!(less(next));
    give_back(&store, &ask, &next);
    assert!(less(peek(&store, &ask).unwrap()), "only a full turn is owed");
}

#[test]
fn without_a_usable_file_the_request_counts() {
    let (_files, store) = state("damaged");
    let key = "b".repeat(64);
    let ask = Ask { command: &key, kind: None, ..ask(hints()) };
    assert_eq!(take(&store, &ask).given, REQUEST, "no file");
    known(&store, &key);
    let good = std::fs::read(&store.usage).unwrap();
    let later = String::from_utf8(good.clone()).unwrap().replace(r#""version":1"#, r#""version":2"#);
    for bad in [&good[..good.len() / 2], b"", &[0; 100], later.as_bytes()] {
        std::fs::write(&store.usage, bad).unwrap();
        assert_eq!(take(&store, &ask).given, REQUEST);
        assert_eq!(std::fs::read(&store.usage).unwrap(), bad);
    }
    std::fs::write(&store.usage, good).unwrap();
    assert_eq!(take(&store, &ask).given, share(125));
    std::fs::write(&store.turns, r#"{"version":2,"later":true}"#).unwrap();
    assert_eq!(take(&store, &ask).given, REQUEST, "without a turn no smaller share");
    assert_eq!(std::fs::read(&store.turns).unwrap(), br#"{"version":2,"later":true}"#);
}

#[test]
fn what_others_of_the_kind_needed_is_no_reason_for_more_memory_than_a_flag_says() {
    let kind = [full(100), full(100), full(9000)];
    let explicit = ask(hints());
    assert_eq!(sized(&explicit, &[], &kind, Spent::default()).given.memory_mib, REQUEST.memory_mib);
    assert_eq!(sized(&explicit, &[], &kind, Spent::FULL).given.memory_mib, REQUEST.memory_mib);
    assert_eq!(sized(&explicit, &[full(4000)], &kind, Spent::default()).given.memory_mib, 5000, "its own run did");
    let estimated = ask(Hints { memory_mib: None, ..hints() });
    assert_eq!(sized(&estimated, &[], &kind, Spent::default()).given.memory_mib, 11_250, "nobody said how much");
}

#[test]
fn more_memory_than_the_request_is_said_but_not_waited_for() {
    let size = sized(&ask(hints()), &[full(6000); 3], &[], Spent::default());
    assert_eq!((size.given, size.least()), (share(7500), REQUEST));
    assert_eq!(size.more(size.given).unwrap(), "requested 4096 MiB, gets 7500: used at most 6000 MiB in 3 runs");
    assert_eq!(size.more(size.least()), None);
    let less = sized(&ask(hints()), &[full(100); 3], &[], Spent::default());
    assert_eq!((less.least(), less.more(less.given)), (less.given, None));
}

#[test]
fn a_run_that_sizing_leaves_alone_says_why() {
    let say = |policy, shared_daemon| not_sized(Hints { shared_daemon, ..hints() }, policy);
    assert_eq!(say(Strategy::Learned, false), "this command was timed with more and fewer CPUs");
    assert_eq!(say(Strategy::Explicit, true), "its work is done by a shared daemon");
}
