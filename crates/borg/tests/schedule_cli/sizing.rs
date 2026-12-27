//! Memory follows what earlier runs used, CPUs never do: real commands, run until what they used decides. Nothing here
//! goes by the clock.

use super::used::{measured, run};
use super::*;

/// Writes down the share it sees.
const WORK: &str = r#"echo "$BORG_SCHEDULE_CPU $BORG_SCHEDULE_MEMORY_MIB" >>got; sleep 1.2; :"#;
/// Far above what a shell needs.
const ASKED: u64 = 256;

fn work(b: &Boxed) -> Command {
    run(b, (1, ASKED), &["/bin/sh", "-c", WORK])
}

/// One more run: its memory, and what Borg said about it.
fn again(b: &Boxed) -> (u64, String) {
    let out = success(work(b));
    let got = fs::read_to_string(b.work().join("got")).unwrap();
    let (cpu, memory) = got.lines().last().unwrap().split_once(' ').unwrap();
    let line: Value = serde_json::from_str(fs::read_to_string(b.state("jobs.jsonl")).unwrap().lines().last().unwrap()).unwrap();
    eprintln!("{line}");
    assert_eq!((cpu, &line["asked"]), ("1", &json!({"cpu":1, "memory_mib":ASKED})));
    assert_eq!(line["share"]["memory_mib"].to_string(), memory);
    (memory.parse().unwrap(), err(&out))
}

fn estimate(b: &Boxed) -> Value {
    b.json(&["schedule", "estimate", "--cpu", "1", "--memory-mib", &ASKED.to_string(), "--json", "--", "/bin/sh", "-c", WORK])
}

fn why(b: &Boxed) -> String {
    estimate(b)["why"].as_str().unwrap().to_owned()
}

#[test]
fn a_small_command_gets_less_memory_after_enough_runs_and_its_request_every_fifth_time() {
    let b = Boxed::new("sizing-small");
    b.caps(1, 512);
    assert_eq!(again(&b).0, ASKED);
    if measured(&b).is_none() {
        return;
    }
    assert_eq!(estimate(&b)["memory_mib"], json!(ASKED), "one run says nothing");
    assert_eq!((again(&b).0, again(&b).0), (ASKED, ASKED));
    let (less, said) = again(&b);
    assert!(less < ASKED && said.contains(&format!("requested {ASKED} MiB, gets {less}: used at most ")), "{said}");
    // An estimate takes no turn, however often it is asked.
    for _ in 0..3 {
        assert_eq!(why(&b), why(&b));
        assert!(again(&b).0 < ASKED);
    }
    assert!(why(&b).contains("every fifth"), "{}", why(&b));
    assert_eq!(estimate(&b)["requested"], json!({"cpu":1, "memory_mib":ASKED}));
    // A run that gets no share does not use the full turn up.
    let holder = b.running("holder", None);
    until("the holder", || b.work().join("holder").exists());
    let mut refused = b.command(&["schedule", "run", "--cpu", "1", "--memory-mib", &ASKED.to_string(), "--wait-seconds", "0", "--", "/bin/sh", "-c", WORK]);
    let refused = refused.output().unwrap();
    assert_eq!(refused.status.code(), Some(125), "{}", err(&refused));
    b.release("holder", holder);
    assert_eq!(again(&b).0, ASKED);
    assert!(!why(&b).contains("every fifth"));
    // Whether a request can ever run is asked of the request.
    b.caps(1, ASKED - 1);
    let out = work(&b).output().unwrap();
    assert!(out.status.code() == Some(125) && err(&out).contains(&format!("infeasible: 1 CPU {ASKED} MiB")), "{}", err(&out));
}

/// The peak that Borg sums up over processes may be more than the machine ever has free.
#[test]
fn a_need_above_the_request_does_not_keep_a_command_waiting() {
    let b = Boxed::new("sizing-raised");
    b.caps(2, 512);
    if std::thread::available_parallelism().unwrap().get() < 3 {
        eprintln!("not checked: two jobs at once need a third CPU");
        return;
    }
    let argv = ["/bin/sh", "-c", "echo $BORG_SCHEDULE_MEMORY_MIB >>got; sleep 1.2; :"];
    for _ in 0..3 {
        success(run(&b, (1, 64), &argv));
    }
    if measured(&b).is_none() || !side_by_side() {
        return;
    }
    let mut file: Value = serde_json::from_slice(&fs::read(b.state("usage.json")).unwrap()).unwrap();
    for key in file["keys"].as_object_mut().unwrap().values_mut() {
        key["runs"].as_array_mut().unwrap().iter_mut().for_each(|run| run["peak_mib"] = json!(40_000));
    }
    fs::write(b.state("usage.json"), file.to_string()).unwrap();
    let holder = b.running("holder", None);
    until("the holder", || b.work().join("holder").exists());
    let mut now = b.command(&["schedule", "run", "--cpu", "1", "--memory-mib", "64", "--wait-seconds", "0", "--"]);
    now.args(argv);
    let said = err(&success(now));
    b.release("holder", holder);
    let got: u64 = fs::read_to_string(b.work().join("got")).unwrap().lines().last().unwrap().parse().unwrap();
    assert!((64..=512 - 16).contains(&got), "what the holder left, if the machine has it: {got}");
    assert_eq!(got > 64, said.contains(&format!("requested 64 MiB, gets {got}: used at most 40000 MiB")), "{said}");
}

/// Commands differ too often to learn from: an idle CPU is lent while the job runs, not taken from the next one.
#[test]
fn an_idle_command_gets_the_cpus_it_asks_for_every_time() {
    let b = Boxed::new("sizing-cpu");
    if std::thread::available_parallelism().unwrap().get() < 4 {
        eprintln!("not checked: three CPUs for one job need a fourth");
        return;
    }
    b.caps(3, 512);
    for _ in 0..6 {
        success(run(&b, (3, 64), &["/bin/sh", "-c", "echo $BORG_SCHEDULE_CPU >>got; sleep 0.2; :"]));
    }
    assert_eq!(fs::read_to_string(b.work().join("got")).unwrap(), "3\n".repeat(6));
}
