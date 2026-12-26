use super::*;
use crate::schedule::history;
use crate::schedule::journal::bench::Files;
use crate::schedule::store::{Store, TEST_BOOT};

fn sample(peak_mib: u64) -> Observation {
    let initial = Demand { cpu: 8, memory_mib: 4096 };
    Observation {
        initial,
        maximum: initial,
        wall_ms: 3_600_000,
        peak_mib: Some(peak_mib),
        capacity: Capacity { cpu: 16, memory_mib: 32_768, available_mib: None },
        policy: Strategy::Explicit,
        quality: Quality::Rusage,
        ..Observation::default()
    }
}

#[test]
fn a_command_that_never_needed_its_request_is_counted_and_nothing_is_written() {
    let files = Files(std::env::temp_dir().join(format!("borg-replay-{}", std::process::id())));
    let state = Store::under(&files.0, TEST_BOOT.into());
    assert_eq!(report(&files.0).unwrap(), "history.json: not there\njobs.jsonl: not there\n");
    // Ten runs with 1 GiB of 4: three teach, then four small ones, a full one and two small ones.
    for _ in 0..10 {
        history::record(&state, &"a".repeat(64), sample(1024)).unwrap();
    }
    // The last of these four needs three.
    for gib in [1, 1, 1, 3] {
        history::record(&state, &"b".repeat(64), sample(gib * 1024)).unwrap();
    }
    let line = |ms: u64| {
        format!(
            r#"{{"v":1,"ms":{ms},"repo":"widgets","program":"make","started_ms":0,"ended_ms":3600000,"share":{{"cpu":4,"memory_mib":2048}},"busiest_milli":900,"peak_mib":100,"peak_by":"processes","held_back":"no","measured":"whole","exit":0,"outcome":"finished"}}"#
        )
    };
    let refused = r#"{"v":1,"ms":1,"repo":"widgets","outcome":"refused"}"#;
    std::fs::write(files.0.join("jobs.jsonl"), [line(1), refused.into(), line(2), line(3), line(4)].join("\n")).unwrap();
    let before: Vec<_> = std::fs::read_dir(&files.0).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    let text = report(&files.0).unwrap();
    println!("{text}");
    let expected = "\
history.json, 2 groups by exact commands
  14 jobs: 7 get less, 6 too few runs, 1 full turns
  reserved GiB hours: 56.0 before, 36.7 after (34% less)
  peak above the reservation: 0 before (0 MiB in all), 1 after (1792 MiB in all)
jobs.jsonl, 1 groups by repository and program
  4 jobs: 1 get less, 3 too few runs, 0 full turns
  reserved GiB hours: 8.0 before, 6.1 after (23% less)
  peak above the reservation: 0 before (0 MiB in all), 0 after (0 MiB in all)
";
    assert_eq!(text, expected);
    let after: Vec<_> = std::fs::read_dir(&files.0).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(after, before);
}
