//! What a job used, by real commands: what Borg writes down and shows against what the command itself says it
//! used. A stand-in under another name is a link to `sh`: a coreutils that is one binary refuses other names.
//! Lower bounds come from CPU time really consumed, since a busy machine may give a job less of it.

use std::os::unix::fs::PermissionsExt;

use super::*;

/// Prints the CPU time of the shell and of its children that ended, in milliseconds.
const TIMES: &str = r#"times | tr 'ms' '  ' | awk '{ sum += ($1 + $3) * 60 + $2 + $4 } END { printf "%d\n", sum * 1000 }' >used"#;

/// Keeps a process of its own busy for some seconds.
fn spin(seconds: &str) -> String {
    format!("{{ sh -c 'while :; do :; done' & p=$!; sleep {seconds}; kill $p; wait $p; }}")
}

pub fn run(b: &Boxed, share: (u32, u64), argv: &[&str]) -> Command {
    let mut cmd = b.command(&["schedule", "run", "--cpu", &share.0.to_string(), "--memory-mib", &share.1.to_string(), "--"]);
    cmd.args(argv).stdout(Stdio::null()).stderr(Stdio::piped());
    cmd
}

/// The last line of jobs.jsonl.
fn last(b: &Boxed) -> Value {
    let text = fs::read_to_string(b.state("jobs.jsonl")).unwrap();
    serde_json::from_str(text.lines().last().unwrap()).unwrap()
}

/// The last line of jobs.jsonl, or None where the job had no cgroup of its own to be measured by. macOS needs none.
pub fn measured(b: &Boxed) -> Option<Value> {
    let line = last(b);
    eprintln!("{line}");
    if line["measured"] == "whole" {
        return Some(line);
    }
    assert_ne!(std::env::consts::OS, "macos", "{line}");
    assert!(line["busiest_by"] != "window" && line["busiest_by"] != "life", "{line}");
    eprintln!("not checked: jobs have no cgroup of their own here");
    None
}

fn number(line: &Value, field: &str) -> u64 {
    line[field].as_u64().unwrap_or_else(|| panic!("{field}: {line}"))
}

/// `n` busy processes for `seconds` on `cpus` CPUs. Returns the line, and the CPU time they say they used.
fn busy(b: &Boxed, cpus: u32, n: usize, seconds: &str) -> Option<(Value, u64)> {
    let one = format!("{} &", spin(seconds));
    success(run(b, (cpus, 64), &["/bin/sh", "-c", &format!("{} wait; {TIMES}", one.repeat(n))]));
    let used = fs::read_to_string(b.work().join("used")).unwrap().trim().parse().unwrap();
    measured(b).map(|line| (line, used))
}

/// A run under five seconds counts over its whole life. A starved machine may stretch it beyond: then windows
/// that overlap by less than one of them cover it, and none is busier than the busiest.
fn assert_life((line, used): (Value, u64), n: u64) {
    let (busiest, wall) = (number(&line, "busiest_milli"), number(&line, "ended_ms") - number(&line, "started_ms"));
    let covered = if line["busiest_by"] == "life" { wall } else { 2 * wall };
    assert!(line["busiest_by"] == "life" || wall > 4500, "{line}");
    // The end is seen a pass later than it was, and `times` counts in hundredths.
    assert!(busiest * (covered + 150) / 1000 + 50 >= used, "{used} ms used: {line}");
    assert!(busiest <= n * 1000 + 50, "{line}");
}

#[test]
fn one_and_three_busy_processes_show_as_that_many_cpus() {
    let b = Boxed::new("used-busy");
    let cpus = std::thread::available_parallelism().unwrap().get();
    b.caps(u32::try_from(cpus.saturating_sub(1).clamp(1, 3)).unwrap(), 512);
    let Some(one) = busy(&b, 1, 1, "2") else { return };
    assert_life(one, 1);
    if cpus < 4 {
        eprintln!("not checked: three CPUs for one job need a fourth");
        return;
    }
    let three = busy(&b, 3, 3, "2").unwrap();
    assert_life(three.clone(), 3);
    if three.1 > 4000 {
        assert!(number(&three.0, "busiest_milli") > 1500, "more than one of them counts: {}", three.0);
    }
}

/// Six seconds busy, then two idle: the idle ones do not count.
#[test]
fn a_longer_run_counts_by_its_busiest_five_seconds() {
    let b = Boxed::new("used-window");
    b.caps(1, 512);
    success(run(&b, (1, 64), &["/bin/sh", "-c", &format!("{}; {TIMES}; sleep 2", spin("6"))]));
    let used: u64 = fs::read_to_string(b.work().join("used")).unwrap().trim().parse().unwrap();
    let Some(line) = measured(&b) else { return };
    assert_eq!(line["busiest_by"], "window");
    // A window of up to 5.6 s misses at most a second of the six, in which one process uses one second.
    assert!(number(&line, "busiest_milli") * 56 / 10 + 1100 >= used, "{used} ms used: {line}");
    assert!(number(&line, "busiest_milli") <= 1050, "{line}");
}

#[test]
fn a_job_with_more_to_do_than_its_share_says_it_was_held_back_and_an_idle_one_does_not() {
    let b = Boxed::new("used-held");
    b.caps(1, 512);
    let Some((line, _)) = busy(&b, 1, 2, "2") else { return };
    let used = number(&line, "busiest_milli");
    if cfg!(target_os = "macos") {
        // Nothing keeps a job to its CPUs there, nor says that it waited for one, as when other programs take them.
        assert_eq!(line["held_back"] == "share", used >= 850, "{line}");
        success(run(&b, (1, 64), &["/bin/sleep", "1"]));
        let idle = measured(&b).unwrap();
        assert!(idle.get("held_back").is_none() && number(&idle, "busiest_milli") < 100, "{idle}");
        return;
    }
    assert!(used <= 1050, "two processes share one CPU: {line}");
    // Other programs may take some of that CPU: then the job waited without using all of it.
    let why = if used >= 850 { "share" } else { "pressure" };
    assert_eq!(line["held_back"], why, "{line}");
    success(run(&b, (1, 64), &["/bin/sleep", "1"]));
    let idle = measured(&b).unwrap();
    assert_eq!((&idle["held_back"], number(&idle, "busiest_milli") < 100), (&json!("no"), true), "{idle}");
}

/// What a short command leaves behind gets two seconds to end, and two more if it does not listen.
#[test]
fn the_time_borg_gives_leftovers_to_end_does_not_make_a_need_look_smaller() {
    let b = Boxed::new("used-left");
    b.caps(1, 512);
    // One child of the shell may not outlive it, so `times` counts the busy one only.
    for left in ["sleep 60 &", "sh -c 'trap \"\" TERM; sleep 60; :' &"] {
        success(run(&b, (1, 64), &["/bin/sh", "-c", &format!("{left} {}; {TIMES}", spin("1.5"))]));
        let used = fs::read_to_string(b.work().join("used")).unwrap().trim().parse().unwrap();
        // macOS need not say what a process used that Borg had to stop: it is nobody's child any more.
        let line = if cfg!(target_os = "macos") { last(&b) } else { measured(&b).unwrap_or_default() };
        if line.is_null() {
            return;
        }
        assert!(line["measured"] == "whole" || cfg!(target_os = "macos"), "{line}");
        assert!(number(&line, "released_ms") - number(&line, "ended_ms") >= 1900, "{line}");
        assert_life((line, used), 1);
    }
}

/// Its client only waits, so a small need is not what the command needed.
#[test]
fn a_command_whose_work_a_daemon_may_do_is_measured_in_part() {
    let b = Boxed::new("used-daemon");
    b.caps(1, 512);
    symlink("/bin/sh", b.work().join("gradlew")).unwrap();
    success(run(&b, (1, 64), &["./gradlew", "-c", ":", "--no-daemon", "build"]));
    let alone = measured(&b).is_some();
    success(run(&b, (1, 64), &["./gradlew", "-c", ":", "build"]));
    let text = fs::read_to_string(b.state("jobs.jsonl")).unwrap();
    let line: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!((&line["measured"], &line["outcome"]), (&json!("partial"), &json!("finished")));
    let file: Value = serde_json::from_slice(&fs::read(b.state("usage.json")).unwrap()).unwrap();
    let kind = file["keys"].as_object().unwrap().values().find(|key| key["runs"].as_array().unwrap().len() == 2).unwrap();
    assert_eq!(kind["runs"][0]["measured"], if alone { "whole" } else { "partial" }, "{file}");
    assert_eq!(kind["runs"][1]["measured"], "partial", "{file}");
}

/// How much each process of the short job below holds.
const HOLDS: usize = 40;

/// Most commands are short. A look from before the start, when there was only a waiting borg, must not pass for one.
#[test]
fn a_job_of_little_more_than_a_second_is_measured_with_all_its_processes() {
    let b = Boxed::new("used-short");
    b.caps(2, 1024);
    let mut cmd = run(&b, (2, 512), &["/bin/sh", "-c", "for i in 1 2 3 4; do \"$0\" --exact used::stand_in >/dev/null & done; wait"]);
    cmd.arg(std::env::current_exe().unwrap()).env("BORG_TEST_HOLDS", "1");
    success(cmd);
    let Some(line) = measured(&b) else { return };
    assert!(line["peak_by"] == "processes" || line["peak_by"] == "cgroup", "{line}");
    assert!((4 * HOLDS as u64..8 * HOLDS as u64).contains(&number(&line, "peak_mib")), "{line}");
}

/// Borg has no safe way to stop what left the job's process group there, so it neither waits for it nor stops it.
#[test]
#[cfg(target_os = "macos")]
fn a_process_that_left_the_group_does_not_hold_up_the_job_and_goes_on() {
    let b = Boxed::new("used-detached");
    b.caps(1, 512);
    success(run(&b, (1, 64), &["/bin/sh", "-c", "set -m; (sleep 6; echo done >left) >/dev/null 2>&1 </dev/null & sleep 1.2"]));
    let left = b.work().join("left");
    assert!(!left.exists(), "the job waited for it");
    let until = std::time::Instant::now() + Duration::from_secs(60);
    while fs::read_to_string(&left).unwrap_or_default() != "done\n" {
        assert!(std::time::Instant::now() < until, "it was stopped");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// By itself no test: what [`client`] starts on macOS, and the processes of the short job.
#[test]
fn stand_in() {
    if std::env::var_os("BORG_TEST_HOLDS").is_some() {
        let held = vec![1_u8; HOLDS << 20];
        std::thread::sleep(Duration::from_millis(1100));
        std::hint::black_box(held);
    }
    if std::env::var_os("BORG_TEST_CLIENT").is_some() {
        std::thread::sleep(Duration::from_millis(2500));
    }
}

/// Puts a program called `docker` into the work tree. Returns the shell line that starts it for 2.5 seconds.
fn client(b: &Boxed) -> &'static str {
    fs::create_dir(b.work().join("bin")).unwrap();
    let docker = b.work().join("bin/docker");
    if cfg!(target_os = "macos") {
        // A process has the name of the file there, not of a link to it, and a copy of a system program is not run.
        let program = std::env::current_exe().unwrap();
        fs::hard_link(&program, &docker).or_else(|_| fs::copy(&program, &docker).map(drop)).unwrap();
        "BORG_TEST_CLIENT=1 ./bin/docker --exact used::stand_in >/dev/null"
    } else {
        symlink("/bin/sh", docker).unwrap();
        "./bin/docker -c 'sleep 2.5; :'"
    }
}

/// Named on the command line or started by a script: what the client uses is not what the command needs, so the
/// room that was asked for stays reserved.
#[test]
fn a_command_that_lets_a_daemon_work_keeps_what_it_asked_for() {
    let b = Boxed::new("used-client");
    b.caps(2, 512);
    if std::thread::available_parallelism().unwrap().get() < 3 {
        eprintln!("not checked: two CPUs for one job need a third");
        return;
    }
    symlink("/bin/sh", b.work().join("docker")).unwrap();
    fs::write(b.work().join("image"), format!("{}\n:\n", client(&b))).unwrap();
    for argv in [&["./docker", "-c", "sleep 0.6; :"][..], &["/bin/sh", "-c", "./docker -c 'sleep 0.6; :'; :"], &["/bin/sh", "./image"]] {
        for _ in 0..4 {
            let out = success(run(&b, (2, 64), argv));
            let text = fs::read_to_string(b.state("jobs.jsonl")).unwrap();
            let line: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
            assert_eq!((&line["measured"], &line["share"]), (&json!("partial"), &json!({"cpu":2, "memory_mib":64})), "{argv:?}: {line}");
            assert!(!err(&out).contains("requested"), "{}", err(&out));
        }
    }
}

/// All targets of a Makefile are one kind: those that only sleep must not speak for the one with a client.
#[test]
fn a_target_that_lets_a_daemon_work_is_not_sized_by_the_other_targets() {
    let b = Boxed::new("used-target");
    b.caps(2, 512);
    if std::thread::available_parallelism().unwrap().get() < 3 {
        eprintln!("not checked: two CPUs for one job need a third");
        return;
    }
    // Stands in for make, which not every machine has.
    fs::write(b.work().join("make"), format!("#!/bin/sh\ncase $1 in lint) sleep 1.2;; *) {};; esac\n:\n", client(&b))).unwrap();
    fs::set_permissions(b.work().join("make"), PermissionsExt::from_mode(0o755)).unwrap();
    let target = |argv: &[&str]| {
        let out = success(run(&b, (2, 64), argv));
        let text = fs::read_to_string(b.state("jobs.jsonl")).unwrap();
        let line: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
        (line["share"]["cpu"].as_u64().unwrap(), line["measured"].clone(), err(&out))
    };
    target(&["./make", "image"]);
    let whole = (0..3).filter(|_| target(&["./make", "lint"]).1 == "whole").count();
    for argv in [&["./make", "image"][..], &["./make", "image", "TAG=2"]] {
        let (cpu, measured, said) = target(argv);
        assert_eq!((cpu, measured), (2, json!("partial")), "{argv:?}: {said}");
        assert!(!said.contains("requested"), "{argv:?}: {said}");
    }
    if whole == 3 {
        let said = target(&["./make", "lint"]).2;
        assert!(said.contains("requested 64 MiB, gets "), "it is sized by its own runs: {said}");
    }
}

#[test]
fn a_command_that_removes_or_renames_its_directory_is_kept_under_the_one_it_started_in() {
    let b = Boxed::new("used-moved");
    b.caps(1, 512);
    let dir = b.path("scratch");
    let moves: [[&[&str]; 2]; 2] =
        [[&["/bin/rm", "-rf", "../scratch"], &["/bin/rm", "-f", "./none"]], [&["/bin/mv", "../scratch", "../moved"], &["/bin/mv", "./a", "./b"]]];
    for argvs in moves {
        for argv in argvs {
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join(".git/objects")).unwrap();
            fs::write(dir.join("a"), "").unwrap();
            let mut cmd = run(&b, (1, 64), argv);
            cmd.current_dir(&dir);
            let out = success(cmd);
            assert!(!err(&out).contains("not kept"), "{}", err(&out));
            let text = fs::read_to_string(b.state("jobs.jsonl")).unwrap();
            let line: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
            assert_eq!(line["repo"], "scratch", "{line}");
        }
    }
    let read = |name: &str| -> Value { serde_json::from_slice(&fs::read(b.state(name)).unwrap()).unwrap() };
    let (history, usage) = (read("history.json"), read("usage.json"));
    let keys = usage["keys"].as_object().unwrap();
    let commands = history["profiles"].as_object().unwrap();
    assert_eq!(commands.len(), 4);
    assert!(commands.keys().all(|key| keys.contains_key(key)), "{commands:?}\n{usage}");
    let mut counts: Vec<_> = keys.values().map(|key| key["runs"].as_array().unwrap().len()).collect();
    counts.sort_unstable();
    assert_eq!(counts, [1, 1, 1, 1, 2, 2], "four commands of two kinds: {usage}");
}

/// Two children hold 100 MB each: neither the shell nor the larger child alone shows it.
#[test]
fn memory_held_by_children_counts_together() {
    let b = Boxed::new("used-memory");
    b.caps(1, 512);
    let hold = "{ head -c 100000000 /dev/zero; sleep 2.5; } | tail -c 100000000 >/dev/null &";
    success(run(&b, (1, 256), &["/bin/sh", "-c", &format!("{} wait", hold.repeat(2))]));
    let Some(line) = measured(&b) else { return };
    assert!(["processes", "cgroup"].contains(&line["peak_by"].as_str().unwrap()), "{line}");
    let peak = number(&line, "peak_mib");
    assert!((190..300).contains(&peak), "{line}");
}

#[test]
fn runs_are_kept_for_the_next_one_with_what_they_asked_for_and_how_they_ended() {
    let b = Boxed::new("used-kept");
    b.caps(1, 512);
    let kept = || -> Value { serde_json::from_slice(&fs::read(b.state("usage.json")).unwrap()).unwrap() };
    let runs = |file: &Value| file["keys"].as_object().unwrap().values().map(|key| key["runs"].as_array().unwrap().clone()).collect::<Vec<_>>();
    success(run(&b, (1, 64), &["/bin/sleep", "0.1"]));
    success(b.command(&["schedule", "run", "--", "/bin/sleep", "0.2"]));
    let file = kept();
    let mut found = runs(&file);
    found.sort_by_key(Vec::len);
    assert_eq!(found.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1, 2], "two commands of one kind: {file}");
    let [asked, chosen] = &found[2][..] else { panic!("{file}") };
    assert_eq!((&asked["asked_mib"], &asked["given"]), (&json!(64), &json!({"cpu":1, "memory_mib":64})));
    assert_eq!((&asked["outcome"], &asked["exit"]), (&json!("finished"), &json!(0)));
    assert!(asked.get("wall_ms").is_none() && asked["measured"].is_string() && asked["peak_mib"].as_u64() > Some(0), "{asked}");
    assert!(chosen.get("asked_mib").is_none() && chosen["given"]["cpu"].is_u64(), "{chosen}");
    let text = file.to_string();
    assert!(!text.contains("sleep") && !text.contains('/'), "{text}");
    assert_eq!(b.state("usage.json").metadata().unwrap().mode() & 0o777, 0o600);

    // A command that never ran, and one that was refused, need nothing that anybody could learn from.
    assert_eq!(run(&b, (1, 64), &["no-such-program"]).output().unwrap().status.code(), Some(127));
    assert_eq!(run(&b, (1, 4096), &["/bin/sleep", "0.1"]).output().unwrap().status.code(), Some(125));
    assert_eq!(kept(), file);

    let mut stopped = run(&b, (1, 64), &["/bin/sh", "-c", "touch up; exec sleep 60"]).spawn().unwrap();
    until("the command", || b.work().join("up").exists());
    // SAFETY: signals only our own spawned child, which nobody has waited for yet.
    assert_eq!(unsafe { libc::kill(libc::pid_t::try_from(stopped.id()).unwrap(), libc::SIGTERM) }, 0);
    assert_eq!(stopped.wait().unwrap().code(), Some(143));
    let after = runs(&kept()).concat();
    assert_eq!(after.iter().filter(|run| run["outcome"] == "cancelled" && run["exit"] == 143).count(), 1, "a shell's command has no kind: {after:?}");
}

#[test]
fn a_damaged_or_later_file_is_reported_once_and_changes_nothing_else() {
    let b = Boxed::new("used-damaged");
    b.caps(1, 512);
    success(run(&b, (1, 64), &["/usr/bin/true"]));
    for (text, why) in [("{\"version\":1}", "usage.json is damaged"), ("{\"version\":2}", "from a later borg")] {
        fs::write(b.state("usage.json"), text).unwrap();
        let out = run(&b, (1, 64), &["/bin/sh", "-c", "exit 41"]).output().unwrap();
        assert_eq!(out.status.code(), Some(41));
        assert_eq!(err(&out).matches("usage.json").count(), 1, "{}", err(&out));
        assert!(err(&out).contains(why), "{}", err(&out));
        assert_eq!(fs::read_to_string(b.state("usage.json")).unwrap(), text);
    }
    assert_eq!(fs::read_to_string(b.state("jobs.jsonl")).unwrap().lines().count(), 3);
}

#[test]
fn the_views_show_what_a_running_job_uses_beside_its_share() {
    let b = Boxed::new("used-now");
    b.caps(1, 512);
    let mut job = run(&b, (1, 64), &["/bin/sh", "-c", "touch up; while [ ! -e go ]; do :; done"]).spawn().unwrap();
    until("the command", || b.work().join("up").exists());
    let waiting = run(&b, (1, 64), &["/usr/bin/true"]).spawn().unwrap();
    until("a waiting job", || b.rows().len() == 2);
    let status = b.status();
    let mut top = b.command(&["top", "--once"]);
    top.env_remove("BORG_CONFIG");
    let screen = String::from_utf8(success(top).stdout).unwrap();
    fs::write(b.work().join("go"), "").unwrap();
    assert!(job.wait().unwrap().success() && waiting.wait_with_output().unwrap().status.success());

    let running = &status["running"][0];
    eprintln!("{status}\n{screen}");
    assert!(status["waiting"][0].get("used").is_none(), "{status}");
    assert_eq!((&status["used"], &status["reserved"]), (&running["used"], &json!({"cpu":1, "memory_mib":64})));
    let line = screen.lines().find(|line| line.starts_with("J1 ")).unwrap();
    let cpu = screen.lines().find(|line| line.starts_with("CPU ")).unwrap();
    if measured(&b).is_none() {
        assert_eq!(running["used"], json!({"cpu_milli":null, "memory_mib":null}));
        assert!(line.contains(" 1 CPU, uses -  ") && cpu.contains(" · - used · "), "{screen}");
        return;
    }
    // Any share of a CPU that a busy machine leaves it, but not none, and no more than there is.
    assert!((1..=1100).contains(&running["used"]["cpu_milli"].as_u64().unwrap()), "{status}");
    assert!(running["used"]["memory_mib"].as_u64().unwrap() > 0, "{status}");
    let uses = line.split_once(" 1 CPU, uses ").unwrap().1.split_once(' ').unwrap().0;
    assert!(uses.parse::<f64>().is_ok_and(|cpus| cpus <= 1.1), "{line}");
    assert!(cpu.contains(&format!(" · {uses} used · ")) && line.contains("64 MB, uses "), "{screen}");
}
