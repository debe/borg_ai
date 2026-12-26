use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use super::*;
use crate::schedule::journal::bench::Files;

/// One that its peak tells from the others.
fn run(peak_mib: u64) -> Run {
    Run {
        outcome: Outcome::Cancelled,
        exit: None,
        asked_mib: None,
        given: Share { cpu: 1, memory_mib: 64 },
        peak_mib: Some(peak_mib),
        peak_by: None,
        measured: None,
        client: false,
        borrowed: false,
    }
}

/// The file `before` with one more run of `key`.
fn one_more(before: Option<&[u8]>, key: &str, run: Run) -> Vec<u8> {
    extended(before, &[Added { command: key.into(), kind: None, run }]).unwrap()
}

fn key(n: usize) -> String {
    format!("{n:064x}")
}

fn state(name: &str) -> (Files, Store) {
    let files = Files(std::env::temp_dir().join(format!("borg-usage-{name}-{}", std::process::id())));
    let store = Store::under(&files.0, store::TEST_BOOT.into());
    (files, store)
}

fn kept(store: &Store, key: &str) -> Option<Vec<u64>> {
    let bytes = fs::read(&store.usage).unwrap();
    let file = parse(&bytes).unwrap();
    file.keys.get(key).map(|entry| runs(entry.runs).unwrap().iter().filter_map(|run| run.peak_mib).collect())
}

#[test]
fn a_run_is_kept_under_its_command_and_its_kind_and_the_oldest_goes_first() {
    let (_files, store) = state("runs");
    add(&store, &key(1), Some(&key(9)), run(0)).unwrap();
    for n in 1..=RUNS as u64 {
        add(&store, &key(2), Some(&key(9)), run(n)).unwrap();
    }
    add(&store, &key(3), None, run(77)).unwrap();
    assert_eq!(kept(&store, &key(1)), Some(vec![0]));
    assert_eq!(kept(&store, &key(9)), Some((1..=RUNS as u64).collect()));
    assert_eq!(kept(&store, &key(3)), Some(vec![77]));
    assert_eq!(fs::metadata(&store.usage).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(crate::live::lock_path(&store.usage).is_file());
}

#[test]
fn a_run_that_waits_for_the_disk_counts_like_one_that_is_there() {
    let (_files, store) = state("waits");
    add(&store, &key(1), None, run(0)).unwrap();
    let desk = Desk::open(&store);
    let hand = |n| desk.put(Kind::Run, &Added { command: key(1).into(), kind: Some(key(9).into()), run: run(n) }).unwrap();
    let peaks = |command: usize| {
        let found = evidence(&store, &key(command), Some(&key(9))).unwrap();
        [found.command, found.kind].map(|runs| runs.iter().filter_map(|run| run.peak_mib).collect::<Vec<_>>())
    };
    let most = RUNS as u64;
    (1..=2).for_each(hand);
    assert_eq!((peaks(1), peaks(2)), ([vec![0, 1, 2], vec![1, 2]], [vec![], vec![1, 2]]));
    (3..=most).for_each(hand);
    let all = [(1..=most).collect::<Vec<_>>(), (1..=most).collect()];
    assert_eq!(peaks(1), all);
    late::write_all(&store).unwrap();
    assert_eq!((peaks(1), kept(&store, &key(1))), (all.clone(), Some(all[0].clone())));
}

#[test]
fn a_key_that_cannot_be_read_stays_and_the_others_get_their_runs() {
    let (_files, store) = state("one-key");
    add(&store, &key(1), None, run(1)).unwrap();
    let odd = r#"[{"outcome":"odd"}]"#;
    let bytes = format!(r#"{{"version":1,"sequence":1,"keys":{{"{}":{{"updated":1,"runs":{odd}}}}}}}"#, key(1));
    fs::write(&store.usage, bytes).unwrap();
    let added = |n, kind: Option<usize>| Added { command: key(n).into(), kind: kind.map(|n| key(n).into()), run: run(5) };
    for (added, fits) in [(added(1, None), false), (added(2, Some(1)), false), (added(2, Some(3)), true)] {
        assert_eq!(takes(Some(&fs::read(&store.usage).unwrap()), &added).is_ok(), fits, "the job says so");
        Desk::open(&store).put(Kind::Run, &added).unwrap();
    }
    late::write_all(&store).unwrap();
    assert_eq!((kept(&store, &key(2)), kept(&store, &key(3))), (Some(vec![5, 5]), Some(vec![5])));
    assert!(fs::read_to_string(&store.usage).unwrap().contains(odd));
}

#[test]
fn the_key_used_longest_ago_goes_first() {
    let mut bytes = None;
    let mut use_key = |n| bytes = Some(one_more(bytes.as_deref(), &key(n), run(1)));
    (0..KEYS).for_each(&mut use_key);
    use_key(0);
    use_key(KEYS);
    let bytes = bytes.unwrap();
    let file = parse(&bytes).unwrap();
    assert_eq!(file.keys.len(), KEYS);
    let has = |n| file.keys.contains_key(key(n).as_str());
    assert_eq!([has(0), has(1), has(2), has(KEYS)], [true, false, true, true]);
}

#[test]
fn what_is_not_known_is_not_written_and_older_runs_stay_as_they_were() {
    let first = one_more(None, &key(1), run(5));
    let expected = format!(
        r#"{{"version":1,"sequence":1,"keys":{{"{}":{{"updated":1,"runs":[{{"outcome":"cancelled","given":{{"cpu":1,"memory_mib":64}},"peak_mib":5}}]}}}}}}"#,
        key(1)
    );
    assert_eq!(String::from_utf8(first.clone()).unwrap(), expected);
    let second = String::from_utf8(one_more(Some(&first), &key(2), run(6))).unwrap();
    assert!(second.contains(r#""updated":1,"runs":[{"outcome":"cancelled","given":{"cpu":1,"memory_mib":64},"peak_mib":5}"#), "{second}");
    let client = one_more(None, &key(1), Run { client: true, ..run(5) });
    assert!(known(&client, &key(1), None).unwrap().command[0].client);
}

#[test]
fn a_file_borg_cannot_read_is_left_as_it_is() {
    let (_files, store) = state("damaged");
    let one = |version: u32, updated: u64, key: &str, runs: &str| {
        format!(r#"{{"version":{version},"sequence":4,"keys":{{"{key}":{{"updated":{updated},"runs":{runs}}}}}}}"#)
    };
    let good = one(1, 4, &key(1), "[]");
    let many: Vec<_> = (0..=KEYS).map(|n| format!(r#""{}":{{"updated":1,"runs":[]}}"#, key(n))).collect();
    let cases = [
        ("{".to_owned(), "damaged"),
        (String::new(), "invalid state document"),
        (good.replace("\"sequence\"", "\"other\":1,\"sequence\""), "damaged"),
        (one(0, 4, &key(1), "[]"), "damaged"),
        (one(1, 5, &key(1), "[]"), "damaged"),
        (one(1, 0, &key(1), "[]"), "damaged"),
        (one(1, 4, "cargo test", "[]"), "damaged"),
        (one(1, 4, &key(1), r#"[{"outcome":"finished"}]"#), "damaged"),
        (good.replace(":4,", &format!(":{},", u64::MAX)), "damaged"),
        (format!(r#"{{"version":1,"sequence":4,"keys":{{{}}}}}"#, many.join(",")), "damaged"),
        (one(2, 4, &key(1), "[]"), "later borg"),
        (r#"{"version":7,"runs":[]}"#.to_owned(), "later borg"),
    ];
    add(&store, &key(1), None, run(1)).unwrap();
    for (text, why) in cases {
        fs::write(&store.usage, &text).unwrap();
        let error = add(&store, &key(1), None, run(1)).unwrap_err().to_string();
        assert!(error.contains(why), "{text}: {error}");
        assert_eq!(fs::read_to_string(&store.usage).unwrap(), text);
    }
    fs::write(&store.usage, good).unwrap();
    add(&store, &key(1), None, run(1)).unwrap();
    assert_eq!(kept(&store, &key(1)), Some(vec![1]));
}

#[test]
fn runs_that_end_together_are_all_kept() {
    let (_files, store) = state("together");
    std::thread::scope(|scope| {
        for n in 0..8 {
            let store = &store;
            scope.spawn(move || add(store, &key(1), Some(&key(2)), run(n)).unwrap());
        }
    });
    for n in [1, 2] {
        let mut runs = kept(&store, &key(n)).unwrap();
        runs.sort_unstable();
        assert_eq!(runs, (0..8).collect::<Vec<_>>());
    }
}

#[test]
fn only_the_runs_of_the_two_keys_are_read() {
    let (_files, store) = state("evidence");
    assert!(evidence(&store, &key(1), None).unwrap().command.is_empty());
    add(&store, &key(1), Some(&key(9)), run(1)).unwrap();
    add(&store, &key(2), Some(&key(9)), run(2)).unwrap();
    let peaks = |runs: Vec<Run>| runs.iter().filter_map(|run| run.peak_mib).collect::<Vec<_>>();
    // Another key's runs may be anything: they are not looked at.
    let text = fs::read_to_string(&store.usage).unwrap();
    let mut file = parse(text.as_bytes()).unwrap();
    let odd = to_raw_value("odd").unwrap();
    file.keys.get_mut(key(2).as_str()).unwrap().runs = &odd;
    fs::write(&store.usage, serde_json::to_vec(&file).unwrap()).unwrap();
    let found = evidence(&store, &key(1), Some(&key(9))).unwrap();
    assert_eq!((peaks(found.command), peaks(found.kind)), (vec![1], vec![1, 2]));
    assert!(evidence(&store, &key(2), None).is_err());
}

#[test]
fn runs_that_are_written_together_are_as_if_one_came_after_the_other() {
    let runs: Vec<_> = (0..70).map(|n| (key(usize::try_from(n).unwrap() % 3), run(n))).collect();
    let added: Vec<_> = runs.iter().map(|(command, run)| Added { command: command.into(), kind: Some(key(9).into()), run: *run }).collect();
    let mut one_by_one = Vec::new();
    for added in &added {
        one_by_one = extended((!one_by_one.is_empty()).then_some(&one_by_one[..]), std::slice::from_ref(added)).unwrap();
    }
    let (first, rest) = added.split_at(25);
    let first = extended(None, first).unwrap();
    assert_eq!(extended(Some(&first), rest).unwrap(), one_by_one);
}
