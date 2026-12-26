//! What a run leaves in jobs.jsonl, by the real command: one line for every way it can end, with nothing of
//! its arguments, directory or environment in it.

use super::*;

/// In every argument, directory and variable of these runs.
const MARKER: &str = "hunter2";
/// What only a command that ran has.
const USED: [&str; 6] = ["busiest_milli", "busiest_by", "peak_mib", "peak_by", "held_back", "measured"];
const SESSION: &str = "CLAUDE_CODE_SESSION_ID";

fn lines(b: &Boxed) -> Vec<Value> {
    let text = fs::read_to_string(b.state("jobs.jsonl")).unwrap_or_default();
    assert!(text.is_empty() || text.ends_with('\n'), "{text}");
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// The only line added since there were `known`.
fn added(b: &Boxed, known: usize) -> Value {
    let mut all = lines(b);
    assert_eq!(all.len(), known + 1, "{all:#?}");
    all.remove(known)
}

/// `borg schedule run` in a directory with the marker, inside a repository without it.
fn run(b: &Boxed, flags: &[&str], argv: &[&str]) -> Command {
    let dir = b.path("widgets").join(MARKER);
    if !dir.exists() {
        fs::create_dir_all(&dir).unwrap();
        git(&b.path("widgets"), &["init", "-q"]);
    }
    let mut cmd = b.command(&["schedule", "run", "--cpu", "1", "--memory-mib", "16"]);
    cmd.args(flags).arg("--").args(argv).current_dir(dir).env(SESSION, "s-1").env("SECRET", MARKER).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd
}

fn signal(child: &Child, signal: libc::c_int) {
    // SAFETY: signals only our own spawned child, which nobody has waited for yet.
    assert_eq!(unsafe { libc::kill(libc::pid_t::try_from(child.id()).unwrap(), signal) }, 0);
}

fn absent(line: &Value, fields: &[&str]) {
    for field in fields {
        assert!(line.get(field).is_none(), "{field}: {line}");
    }
}

#[test]
fn every_way_a_run_ends_writes_one_line_without_its_arguments() {
    let b = Boxed::new("journal");
    b.caps(1, 128);
    let code = |mut cmd: Command| cmd.output().unwrap().status.code();
    let who = |line: &Value| (line["session"].clone(), line["harness"].clone(), line["repo"].clone());
    let known = (json!("s-1"), json!("claude"), json!("widgets"));
    let share = json!({"cpu":1, "memory_mib":16});

    assert_eq!(code(run(&b, &["--label", "api"], &["/bin/sh", "-c", "sleep 0.3", MARKER])), Some(0));
    let ok = added(&b, 0);
    assert_eq!((&ok["v"], &ok["outcome"], &ok["exit"], &ok["ticket"]), (&json!(1), &json!("finished"), &json!(0), &json!(1)));
    assert_eq!((&ok["label"], &ok["program"], &ok["share"], &ok["largest"]), (&json!("api"), &json!("sh"), &share, &share));
    assert_eq!(who(&ok), known);
    let at = |field: &str| ok[field].as_u64().unwrap_or_else(|| panic!("{field}: {ok}"));
    let times = ["queued_ms", "started_ms", "ended_ms", "released_ms", "ms"].map(at);
    assert!(times.is_sorted() && times[2] - times[1] >= 290, "{ok}");
    assert!(at("cpu_ms") < 10_000 && at("peak_mib") > 0, "{ok}");

    assert_eq!(code(run(&b, &[], &["/bin/sh", "-c", "exit 41", MARKER])), Some(41));
    let failed = added(&b, 1);
    assert_eq!((&failed["outcome"], &failed["exit"]), (&json!("finished"), &json!(41)));
    absent(&failed, &["label"]);

    // Never executed: a command line in one word, an assignment, a URL and a directory are no programs.
    let place = b.path("widgets").join(MARKER);
    let words = [("make --password hunter2", 127), ("TOKEN=hunter2", 127), ("https://ann:hunter2@example.com", 127), (place.to_str().unwrap(), 126)];
    for (i, (word, exit)) in words.into_iter().enumerate() {
        assert_eq!(code(run(&b, &[], &[word])), Some(exit), "{word}");
        let line = added(&b, 2 + i);
        assert_eq!((&line["outcome"], &line["exit"]), (&json!("not_started"), &json!(exit)));
        assert!(line["released_ms"].is_u64() && line["share"] == share, "{line}");
        absent(&line, &[&["program", "started_ms", "ended_ms", "cpu_ms"][..], &USED].concat());
    }

    let unrun = [&["started_ms", "ended_ms", "released_ms", "share", "largest", "cpu_ms", "exit"][..], &USED].concat();
    assert_eq!(code(run(&b, &[], &["/bin/sh", "-c", "exit 0"])), Some(0));
    let mut large = b.command(&["schedule", "run", "--memory-mib", "4096", "--", "/bin/sh", MARKER]);
    large.env(SESSION, "s-1");
    assert_eq!(code(large), Some(125));
    let refused = added(&b, 7);
    assert_eq!((&refused["outcome"], &refused["program"], &refused["session"]), (&json!("refused"), &json!("sh"), &json!("s-1")));
    absent(&refused, &[&["ticket", "repo"][..], &unrun].concat());
    // Its directory has a space and a `=` in its name.
    let tools = b.path("My hunter2=x");
    fs::create_dir(&tools).unwrap();
    symlink("/bin/sh", tools.join("gradlew")).unwrap();
    let mut nested = run(&b, &[], &[tools.join("gradlew").to_str().unwrap(), MARKER]);
    nested.env("BORG_SCHEDULE_TICKET", "1");
    assert_eq!(code(nested), Some(125));
    let nested = added(&b, 8);
    assert_eq!((&nested["outcome"], &nested["program"]), (&json!("refused"), &json!("gradlew")));
    absent(&nested, &["ticket"]);

    let holder = b.running("holder", None);
    until("the holder", || b.work().join("holder").exists());
    assert_eq!(code(run(&b, &["--wait-seconds", "0"], &["/bin/sh", MARKER])), Some(125));
    let once = added(&b, 9);
    assert_eq!(once["outcome"], "timed_out");
    absent(&once, &[&["ticket"][..], &unrun].concat());
    assert_eq!(code(run(&b, &["--wait-seconds", "1"], &["/bin/sh", MARKER])), Some(125));
    let late = added(&b, 10);
    assert_eq!(late["outcome"], "timed_out");
    assert!(late["ticket"].is_u64() && late["ms"].as_u64().unwrap() - late["queued_ms"].as_u64().unwrap() >= 900, "{late}");
    absent(&late, &unrun);

    let mut waiting = run(&b, &[], &["/bin/sh", MARKER]).spawn().unwrap();
    until("a waiting job", || b.rows().len() == 2);
    signal(&waiting, libc::SIGINT);
    assert_eq!(waiting.wait().unwrap().code(), Some(130));
    let dropped = added(&b, 11);
    assert_eq!(dropped["outcome"], "cancelled");
    assert!(dropped["ticket"].is_u64(), "{dropped}");
    absent(&dropped, &unrun);
    b.release("holder", holder);
    let held = added(&b, 12);
    assert_eq!(held["repo"], Value::Null, "a directory is no repository");
    absent(&held, &["session", "harness"]);

    let mut running = run(&b, &[], &["/bin/sh", "-c", "touch started; exec sleep 60", MARKER]).spawn().unwrap();
    until("the command", || b.path("widgets").join(MARKER).join("started").exists());
    signal(&running, libc::SIGTERM);
    assert_eq!(running.wait().unwrap().code(), Some(143));
    let stopped = added(&b, 13);
    assert_eq!((&stopped["outcome"], &stopped["exit"]), (&json!("cancelled"), &json!(143)));
    assert!(["started_ms", "ended_ms", "released_ms", "cpu_ms"].iter().all(|f| stopped[f].is_u64()), "{stopped}");
    assert_eq!(who(&stopped), known);

    let text = fs::read_to_string(b.state("jobs.jsonl")).unwrap();
    assert!(!text.contains(MARKER) && !text.contains('/') && !text.contains("SECRET"), "{text}");
}

/// Scheduling belongs to no collective, so `off` does not keep a job out of the record. The pages that say what
/// `off` means have to say so.
#[test]
fn a_job_in_a_repo_that_is_off_is_recorded_and_the_pages_say_so() {
    let b = Boxed::new("journal-off");
    b.caps(1, 128);
    fs::write(b.path("ignored.json"), r#"{"default":"off","collectives":[]}"#).unwrap();
    let mut job = run(&b, &["--label", "build"], &["/usr/bin/true"]);
    let route = success(b.command(&["collective", b.path("widgets").to_str().unwrap()]));
    assert!(String::from_utf8_lossy(&route.stdout).starts_with("off: "), "{route:?}");
    assert!(job.output().unwrap().status.success());
    let line = added(&b, 0);
    assert_eq!((&line["repo"], &line["session"], &line["label"], &line["program"]), (&json!("widgets"), &json!("s-1"), &json!("build"), &json!("true")));

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (page, said) in [
        ("README.md", "**Every queued job is recorded on your machine,** also in repos that are off"),
        ("plugins/borg/skills/setup/SKILL.md", "That includes repos where Borg is otherwise off."),
        ("docs/learning.md", "are still recorded, on this machine only"),
        ("docs/configuration.md", "it records jobs in repos that are `off` too"),
        ("crates/borg/assets/skills/borg/references/collectives.md", "A job queued with `borg schedule` is still recorded"),
    ] {
        let text = fs::read_to_string(root.join(page)).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(text.contains(said), "{page}: {said}");
        assert!(!text.contains("Borg records nothing") && !text.contains("Borg reads and writes nothing"), "{page}");
    }
}

/// The command's exit code and output are its own, whatever becomes of the record.
#[test]
fn a_record_that_cannot_be_written_changes_nothing_else() {
    let b = Boxed::new("journal-broken");
    b.caps(1, 128);
    let script = ["/bin/sh", "-c", "echo out; echo err >&2; exit 41"];
    let good = run(&b, &[], &script).output().unwrap();
    fs::remove_file(b.state("jobs.jsonl")).unwrap();
    fs::create_dir(b.state("jobs.jsonl")).unwrap();
    let bad = run(&b, &[], &script).output().unwrap();
    assert_eq!((good.status.code(), bad.status.code()), (Some(41), Some(41)));
    assert_eq!((&good.stdout[..], &bad.stdout[..]), (&b"out\n"[..], &b"out\n"[..]));
    assert!(!err(&good).contains("missing from the finished jobs"), "{}", err(&good));
    let log = err(&bad);
    assert!(log.lines().any(|l| l == "err"), "{log}");
    assert_eq!(log.lines().count(), err(&good).lines().count() + 1, "{log}");
    assert!(log.lines().last().unwrap().starts_with("borg schedule: this job is missing from the finished jobs: "), "{log}");
}

/// A record that is busy for as long as anybody likes holds up neither the next job nor this borg.
#[test]
fn a_busy_record_holds_nobody_up() {
    let b = Boxed::new("journal-busy");
    b.caps(1, 128);
    success(run(&b, &[], &["/usr/bin/true"]));
    b.state("jobs.jsonl");
    let lock = fs::File::open(b.path(STATE).join("jobs.jsonl.lock")).unwrap();
    lock.lock().unwrap();
    for code in [3, 4] {
        let out = run(&b, &[], &["/bin/sh", "-c", &format!("exit {code}")]).output().unwrap();
        assert_eq!(out.status.code(), Some(code));
        assert!(!err(&out).contains("missing"), "{}", err(&out));
    }
    // Nobody was waited for: the lock is still held.
    assert_eq!(fs::read_to_string(b.path(STATE).join("jobs.jsonl")).unwrap().lines().count(), 1);
    drop(lock);
    let codes: Vec<_> = lines(&b).iter().map(|line| line["exit"].clone()).collect();
    assert_eq!(codes, [0, 3, 4]);
}

#[test]
fn a_process_left_behind_keeps_the_share_after_the_command_ended() {
    let b = Boxed::new("journal-left");
    b.caps(1, 128);
    let out = run(&b, &[], &["/bin/sh", "-c", "sleep 3 >/dev/null 2>&1 & exit 5"]).output().unwrap();
    assert_eq!(out.status.code(), Some(5));
    let line = added(&b, 0);
    let at = |field: &str| line[field].as_u64().unwrap();
    assert!(at("ended_ms") - at("started_ms") < 2_000, "{line}");
    assert!(at("released_ms") - at("ended_ms") >= 2_000, "{line}");
    assert_eq!(line["outcome"], "finished");
}

/// Two harnesses, one in the other's shell: both variables are set, and the job is the inner one's.
#[cfg(target_os = "linux")]
#[test]
fn a_nested_harness_records_the_inner_session() {
    let b = Boxed::new("journal-nested");
    b.caps(1, 128);
    for name in ["claude", "omp", "other"] {
        symlink("/bin/sh", b.path(name)).unwrap();
    }
    let cases = [("claude", "omp", Some("inner-omp")), ("omp", "claude", Some("outer-claude")), ("claude", "other", None)];
    for (i, (outer, inner, expected)) in cases.into_iter().enumerate() {
        // The command after each keeps its shell from being replaced by what it starts.
        let script = format!("../{inner} -c '{BIN} schedule run -- /usr/bin/true; :'; :");
        let cmd = b.command(&[]);
        let mut shell = Command::new(b.path(outer));
        shell.args(["-c", &script]).current_dir(b.work()).env_clear().envs(cmd.get_envs().filter_map(|(k, v)| Some((k, v?))));
        shell.env(SESSION, "outer-claude").env("PI_SESSION_ID", "inner-omp");
        success(shell);
        let line = added(&b, i);
        assert_eq!(line.get("session").and_then(Value::as_str), expected, "{inner} in {outer}: {line}");
        assert_eq!(line.get("harness").and_then(Value::as_str), expected.map(|_| inner));
    }
}
