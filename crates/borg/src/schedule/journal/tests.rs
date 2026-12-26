use std::os::unix::ffi::OsStrExt as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::recent::{Past, Tail, parse};
use super::*;
use crate::schedule::describe::tests::drone;

/// Any day in 2027: every test says what time it is.
const NOW: u64 = 1_800_000_000_000;
const DAY: u64 = KEEP_MS / 30;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("borg-journal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("jobs.jsonl")
    }

    fn tickets(&self) -> Vec<u64> {
        let bytes = std::fs::read(self.file()).unwrap();
        bytes.split(|&b| b == b'\n').filter_map(parse).filter_map(|line| line.ticket).collect()
    }

    fn mode(&self) -> u32 {
        self.file().metadata().unwrap().mode() & 0o777
    }

    /// The last try to prune was at `ms`.
    fn tried(&self, ms: u64) {
        let lock = File::create(self.0.join("jobs.jsonl.lock")).unwrap();
        lock.set_modified(UNIX_EPOCH + Duration::from_millis(ms)).unwrap();
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn line(ticket: u64, ms: u64) -> Line<'static> {
    parse(format!(r#"{{"v":1,"ms":{ms},"ticket":{ticket},"outcome":"finished"}}"#).as_bytes()).unwrap().into_owned()
}

fn text(ticket: u64, ms: u64) -> String {
    serde_json::to_string(&line(ticket, ms)).unwrap() + "\n"
}

/// What a writer does with one line, at the time `now`.
fn write(path: &Path, line: &Line<'_>, now: u64) -> io::Result<()> {
    let line = serde_json::to_vec(line)?;
    let lock = store::lock(path, Wait::Admin)?;
    let earlier = append(path, &joined([line.as_slice()].into_iter()))?;
    pruned(&lock.0, path, earlier, now)
}

/// Again while the file is busy, when nothing was written: writers without a pause can starve one another.
fn add(dir: &Dir, ticket: u64, ms: u64) {
    loop {
        match write(&dir.file(), &line(ticket, ms), ms) {
            Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
            result => return result.unwrap(),
        }
    }
}

#[test]
fn parallel_appends_each_keep_their_line() {
    let dir = Dir::new("parallel");
    std::thread::scope(|scope| {
        for writer in 0..8 {
            let dir = &dir;
            scope.spawn(move || (1..=25).for_each(|i| add(dir, writer * 25 + i, NOW)));
        }
    });
    let mut tickets = dir.tickets();
    tickets.sort_unstable();
    assert_eq!(tickets, (1..=200).collect::<Vec<_>>());
    assert_eq!(std::fs::read_to_string(dir.file()).unwrap().lines().count(), 200, "no blank and no broken line");
}

/// Every day drops one old line by a replace of the file, while two writers append without a pause. Each day
/// waits for lines of theirs, or the replaces would keep the lock to themselves.
#[test]
fn an_append_during_a_prune_is_not_lost() {
    let dir = Dir::new("append-prune");
    let old: String = (0..29).map(|day| text(100_000 + day, NOW - (30 - day) * DAY)).collect();
    // Weight that a replace has to copy, or the race would hardly ever be met.
    let weight: String = (0..4_000).map(|_| text(200_000, NOW)).collect();
    std::fs::write(dir.file(), old + &weight).unwrap();
    dir.tried(NOW);
    let (clock, appended) = (AtomicU64::new(NOW), AtomicU64::new(0));
    std::thread::scope(|scope| {
        let writers = [1, 1_001].map(|first| {
            let (dir, clock, appended) = (&dir, &clock, &appended);
            scope.spawn(move || {
                for ticket in first..first + 100 {
                    add(dir, ticket, clock.load(Ordering::Relaxed));
                    appended.fetch_add(1, Ordering::Relaxed);
                }
            })
        });
        for day in 1..=29 {
            while appended.load(Ordering::Relaxed) < 2 * day && !writers.iter().all(|w| w.is_finished()) {
                std::thread::yield_now();
            }
            add(&dir, 300_000 + day, NOW + day * DAY);
            clock.store(NOW + day * DAY, Ordering::Relaxed);
        }
    });
    let mut kept = dir.tickets();
    // The very last days may stay: a writer can be a few days behind the clock.
    assert!(!kept.iter().any(|t| (100_000..100_020).contains(t)), "the old lines went, so the file was replaced");
    kept.retain(|t| *t < 100_000);
    kept.sort_unstable();
    assert_eq!(kept, (1..=100).chain(1_001..=1_100).collect::<Vec<_>>());
}

#[test]
fn a_torn_last_line_does_not_swallow_the_next_one() {
    let dir = Dir::new("torn");
    add(&dir, 1, NOW);
    let whole = text(2, NOW);
    let mut file = OpenOptions::new().append(true).open(dir.file()).unwrap();
    file.write_all(&whole.as_bytes()[..whole.len() / 2]).unwrap();
    add(&dir, 3, NOW);
    add(&dir, 4, NOW);
    assert_eq!(dir.tickets(), [1, 3, 4]);
    // Only the line end is missing: nothing is lost.
    file.write_all(text(5, NOW).trim_end().as_bytes()).unwrap();
    add(&dir, 6, NOW);
    assert_eq!(dir.tickets(), [1, 3, 4, 5, 6]);
}

#[test]
fn a_reader_skips_what_it_cannot_read_and_accepts_new_fields() {
    let dir = Dir::new("damaged");
    let newer = text(3, NOW).replacen("\"v\":1", "\"v\":2", 1);
    let wider = text(4, NOW).replacen('{', "{\"colour\":[\"blue\"],", 1);
    let strange = text(5, NOW).replace("finished", "exploded");
    let bytes =
        [text(1, NOW).as_bytes(), b"\xff\x00{\n\n[]\n{\"v\":1}\n", newer.as_bytes(), wider.as_bytes(), strange.as_bytes(), text(6, NOW).as_bytes()].concat();
    std::fs::write(dir.file(), bytes).unwrap();
    assert_eq!(dir.tickets(), [1, 4, 6]);
}

/// In every object of a line, not only at its top.
#[test]
fn a_share_with_a_resource_of_a_later_borg_is_read() {
    let json = r#"{"v":1,"ms":1,"share":{"cpu":1,"memory_mib":16,"io":3},"largest":{"gpu":{"n":1},"cpu":2,"memory_mib":32},"outcome":"finished"}"#;
    let line = parse(json.as_bytes()).unwrap();
    assert_eq!((line.share, line.largest), (Some(Share { cpu: 1, memory_mib: 16 }), Some(Share { cpu: 2, memory_mib: 32 })));
}

#[test]
fn text_is_borrowed_from_the_line_unless_it_is_escaped() {
    let json = r#"{"v":1,"ms":1,"repo":"widgets","label":"a\"b","outcome":"timed_out"}"#;
    let line = parse(json.as_bytes()).unwrap();
    assert!(matches!(line.repo, Some(Text(Cow::Borrowed("widgets")))));
    assert_eq!(line.label, Some(Text("a\"b".into())));
    assert_eq!(line.outcome, Outcome::TimedOut);
}

#[test]
fn a_run_borg_knows_nothing_about_has_no_zeros() {
    let argv = ["/bin/sh".into(), "all".into()];
    let spec = Spec { argv: &argv, label: None, hints: crate::schedule::Hints::default(), no_borrow: false };
    let trail = Trail::default();
    let line = trail.line(&spec, Outcome::Refused, NOW);
    assert_eq!(serde_json::to_string(&line).unwrap(), format!(r#"{{"v":1,"ms":{NOW},"program":"sh","outcome":"refused"}}"#));
}

#[test]
fn the_file_is_private_from_its_creation_through_a_prune() {
    let dir = Dir::new("mode");
    drop(open(&dir.file()).unwrap());
    assert_eq!(dir.mode(), 0o600, "before the first line is in");
    add(&dir, 1, NOW - 32 * DAY);
    assert_eq!(dir.mode(), 0o600);
    std::fs::set_permissions(dir.file(), std::fs::Permissions::from_mode(0o644)).unwrap();
    add(&dir, 2, NOW - DAY);
    assert_eq!(dir.mode(), 0o600, "another program's copy is private again");
    dir.tried(NOW - DAY);
    add(&dir, 3, NOW);
    assert_eq!((dir.tickets(), dir.mode()), (vec![2, 3], 0o600));
}

/// A reader never sees half a prune: the generation it opened stays as it was.
#[test]
fn a_prune_leaves_an_open_reader_its_whole_file() {
    let dir = Dir::new("atomic");
    let before = text(1, NOW - 32 * DAY) + &text(2, NOW - DAY);
    std::fs::write(dir.file(), &before).unwrap();
    dir.tried(NOW - DAY);
    let open = File::open(dir.file()).unwrap();
    add(&dir, 3, NOW);
    assert_eq!(dir.tickets(), [2, 3]);
    assert_eq!(io::read_to_string(open).unwrap(), before + &text(3, NOW));
}

#[test]
fn old_lines_go_once_a_day_and_the_last_thirty_days_stay() {
    let dir = Dir::new("daily");
    let lines = [text(1, NOW - 31 * DAY), "torn\n".into(), text(2, NOW - 30 * DAY - 2), text(3, NOW - 30 * DAY + 1), text(4, NOW - 1)];
    std::fs::write(dir.file(), lines.concat()).unwrap();
    dir.tried(NOW - DAY + 1);
    add(&dir, 5, NOW);
    assert_eq!(dir.tickets(), [1, 2, 3, 4, 5], "not a day yet");
    dir.tried(NOW - DAY);
    add(&dir, 6, NOW);
    assert_eq!(dir.tickets(), [3, 4, 5, 6]);
    let text = std::fs::read_to_string(dir.file()).unwrap();
    assert!(!text.contains("torn"), "a damaged line goes with its neighbours: {text}");
    // The try itself is the mark: the next one is a day away.
    std::fs::write(dir.file(), self::text(7, NOW - 40 * DAY) + &text).unwrap();
    add(&dir, 8, NOW + DAY - 1);
    assert_eq!(dir.tickets()[0], 7);
    add(&dir, 9, NOW + DAY);
    assert_ne!(dir.tickets()[0], 7);
}

#[test]
fn a_clock_that_jumps_deletes_nothing_and_stops_no_prune() {
    let dir = Dir::new("clock");
    let good: String = (1..=20).map(|i| text(i, NOW - (21 - i) * DAY)).collect();
    std::fs::write(dir.file(), &good).unwrap();
    dir.tried(NOW - DAY);
    // A year ahead for an hour, with two jobs, then right again.
    add(&dir, 21, NOW + 365 * DAY);
    add(&dir, 22, NOW + 365 * DAY + 3_600_000);
    add(&dir, 23, NOW + 3_600_000);
    assert_eq!(dir.tickets(), (1..=23).collect::<Vec<_>>());
    // Back to 1970 and right again.
    add(&dir, 24, 1);
    add(&dir, 25, NOW + 7_200_000);
    assert_eq!(dir.tickets(), (1..=25).collect::<Vec<_>>());
    // The lines dated a year ahead do not keep the old ones, and go with those around them.
    add(&dir, 26, NOW + 15 * DAY);
    add(&dir, 27, NOW + 16 * DAY);
    assert_eq!(dir.tickets(), (6..=27).collect::<Vec<_>>());
    add(&dir, 28, NOW + 40 * DAY);
    // The first job after a break prunes by the last one before it, the next day's by this one.
    assert!(dir.tickets().contains(&25), "{:?}", dir.tickets());
    add(&dir, 29, NOW + 41 * DAY);
    assert_eq!(dir.tickets(), [26, 27, 28, 29]);
}

#[test]
fn a_file_that_starts_in_the_future_is_still_pruned() {
    let day = |days: u64| text(days, NOW + days * DAY);
    let ahead = text(1_000, NOW + 40_000 * DAY);
    let old = ahead.clone() + &day(0) + &day(1) + &day(31);
    assert_eq!(expired(old.as_bytes(), NOW + 32 * DAY), (ahead.clone() + &day(0)).len());
    let fresh = ahead + &day(31);
    assert_eq!(expired(fresh.as_bytes(), NOW + 32 * DAY), 0, "nothing says that it is old");
    assert_eq!(expired(b"torn\n{}\n", NOW), 0);
    assert_eq!(expired(b"", NOW), 0);
}

#[test]
fn only_a_file_name_an_id_and_a_repository_get_in() {
    let program = |word: &[u8], ran| program(OsStr::from_bytes(word), ran);
    assert_eq!(program(b"/opt/My Tools/gradlew", true).as_deref(), Some("gradlew"));
    assert_eq!(program(b"./a tool", true).as_deref(), Some("a tool"));
    assert_eq!(program(b"b\xff\x1b[2J", true).as_deref(), Some("b\u{fffd} [2J"));
    assert_eq!(program("é".repeat(500).as_bytes(), true).unwrap().chars().count(), names::CHARS);
    assert_eq!([program(b"/", true), program(b"..", true)], [None, None]);

    // What never ran is a program only where one is.
    let dir = Dir::new("program");
    let tools = dir.0.join("My Tools=x");
    std::fs::create_dir(&tools).unwrap();
    for (name, mode) in [("gradlew", 0o755), ("notes", 0o644)] {
        std::fs::write(tools.join(name), "").unwrap();
        std::fs::set_permissions(tools.join(name), std::fs::Permissions::from_mode(mode)).unwrap();
    }
    let refused = |word: &OsStr| super::program(word, false);
    assert_eq!(refused(tools.join("gradlew").as_os_str()).as_deref(), Some("gradlew"));
    assert_eq!(refused(OsStr::new("sh")).as_deref(), Some("sh"), "along PATH");
    assert_eq!([refused(tools.as_os_str()), refused(tools.join("notes").as_os_str()), refused(tools.join("gone").as_os_str())], [None, None, None]);
    for word in [
        "",
        "/",
        "/bin/sh --key=/a/b secret",
        "sh -c secret",
        "TOKEN=ab/cd",
        "TOKEN=ab sh",
        "https://user:pw@example.com",
        "db://user:pw@host?mode=off",
        "hunter2",
    ] {
        assert_eq!(refused(OsStr::new(word)), None, "{word}");
    }

    assert_eq!(session("0b7c1a52-3f4e-4d6a"), Some("0b7c1a52-3f4e-4d6a"));
    let long = "a".repeat(SESSION_BYTES + 1);
    assert_eq!([session("/home/ann/x"), session("two words"), session(&long)], [None, None, None]);
}

#[test]
fn a_repository_is_named_after_its_main_work_tree() {
    let dir = Dir::new("repo");
    let git = |at: &Path, args: &[&str]| {
        let mut cmd = std::process::Command::new("git");
        cmd.env("GIT_CONFIG_NOSYSTEM", "1").arg("-C").arg(at).args(["-c", "user.name=T", "-c", "user.email=t@example.com"]).args(args);
        assert!(cmd.output().unwrap().status.success(), "{args:?}");
    };
    let main = dir.0.join("widgets");
    std::fs::create_dir_all(main.join("deep/inside")).unwrap();
    assert_eq!(repo(&main), None, "a directory is no repository");
    git(&main, &["init", "-q"]);
    git(&main, &["commit", "-qm", "base", "--allow-empty"]);
    git(&main, &["worktree", "add", "-q", "--detach", "../private-name"]);
    git(&dir.0, &["clone", "-q", "--bare", "widgets", "gadgets.git"]);
    git(&dir.0.join("gadgets.git"), &["worktree", "add", "-q", "--detach", "../other-name"]);
    assert_eq!(repo(&main.join("deep/inside")).as_deref(), Some("widgets"));
    assert_eq!(repo(&dir.0.join("private-name")).as_deref(), Some("widgets"));
    assert_eq!(repo(&dir.0.join("other-name")).as_deref(), Some("gadgets"));

    // A bare clone kept inside the project, with a `.git` file that points at it, under any name; and `.bare`
    // without that file.
    for (project, bare, pointer) in [("gizmos", ".bare", true), ("sprockets", "store.git", true), ("levers", ".bare", false)] {
        let root = dir.0.join(project);
        std::fs::create_dir(&root).unwrap();
        git(&dir.0, &["clone", "-q", "--bare", "widgets", &format!("{project}/{bare}")]);
        if pointer {
            std::fs::write(root.join(".git"), format!("gitdir: ./{bare}\n")).unwrap();
        }
        git(&root.join(bare), &["worktree", "add", "-q", "--detach", "../main"]);
        assert_eq!(repo(&root.join("main")).as_deref(), Some(project), "{bare}");
    }
    // A repository of its own inside another's work tree is not that one.
    git(&main, &["clone", "-q", "--bare", ".", "inner.git"]);
    git(&main.join("inner.git"), &["worktree", "add", "-q", "--detach", "../../inner-tree"]);
    assert_eq!(repo(&dir.0.join("inner-tree")).as_deref(), Some("inner"));
}

#[test]
fn the_view_reads_the_newest_jobs_and_only_a_file_that_changed() {
    let dir = Dir::new("recent");
    let mut recent = Recent::at(Some(dir.file()));
    recent.refresh();
    assert_eq!(recent.tail, Tail::Missing);
    std::fs::write(dir.file(), "").unwrap();
    assert!(recent.refresh() && recent.tail == Tail::Read(Vec::new()), "empty is not missing");

    // Many more than the view lists, and far more bytes than it reads.
    let all: String = (1..=3_000).map(|i| text(i, NOW)).collect();
    assert!(all.len() > 128 * 1024);
    std::fs::write(dir.file(), all).unwrap();
    let tickets = |recent: &mut Recent| {
        let read = recent.refresh();
        let Tail::Read(jobs) = &recent.tail else { panic!("{:?}", recent.tail) };
        (read, jobs.len(), jobs[0].ticket, jobs[jobs.len() - 1].ticket)
    };
    assert_eq!(tickets(&mut recent), (true, 100, Some(3_000), Some(2_901)));
    assert_eq!(tickets(&mut recent), (false, 100, Some(3_000), Some(2_901)));
    add(&dir, 3_001, NOW);
    assert_eq!(tickets(&mut recent), (true, 100, Some(3_001), Some(2_902)));

    std::fs::remove_file(dir.file()).unwrap();
    std::fs::create_dir(dir.file()).unwrap();
    recent.refresh();
    assert_eq!(recent.tail, Tail::Unreadable);
    std::fs::remove_dir(dir.file()).unwrap();
    recent.refresh();
    assert_eq!(recent.tail, Tail::Missing);
}

/// Two drones of one repo and harness, and a session no drone has: only the stored session tells them apart.
#[test]
fn a_finished_job_shows_the_drone_of_its_session_as_it_is_called_now() {
    let dir = Dir::new("drone");
    let job =
        |session: &str| format!(r#"{{"v":1,"ms":{NOW},"session":"{session}","harness":"claude","repo":"widgets","program":"sh","outcome":"refused"}}"#) + "\n";
    std::fs::write(dir.file(), job("s-gone") + &job("s-second") + &job("s-first")).unwrap();
    let drones = [("s-first", ""), ("s-second", " #2"), ("s-third", " #3")].map(|(session, n)| drone(session, "Ann Example", "widgets", "claude", n, 1));
    let mut recent = Recent::at(Some(dir.file()));
    let now = i64::try_from(NOW).unwrap();
    let Past::Shown(lines) = recent.past(&drones, now) else { panic!("{:?}", recent.tail) };
    let who: Vec<_> = lines.iter().map(|line| line.split("  ").map(str::trim).find(|cell| cell.starts_with("widgets")).unwrap()).collect();
    assert_eq!(who, ["widgets · claude", "widgets · claude #2", "widgets · claude"]);
    // The names are today's, though the file did not change.
    let renamed = [drone("s-first", "Ann Example", "widgets", "claude", " #7", 1)];
    let Past::Shown(lines) = recent.past(&renamed, now) else { panic!("{:?}", recent.tail) };
    assert!(lines[0].contains("widgets · claude #7") && !lines[1].contains('#'), "{lines:#?}");
}

/// A share that was lowered and raised again leaves no other trace.
#[test]
fn the_least_a_job_held_is_kept_only_if_it_got_more_at_first() {
    let spec = Spec { argv: &[], label: None, hints: crate::schedule::Hints::default(), no_borrow: false };
    let demand = |cpu, memory_mib| Demand { cpu, memory_mib };
    let trail = Trail::default();
    trail.granted(demand(8, 64));
    let held = || {
        let line = trail.line(&spec, Outcome::Finished, 0);
        (line.share, line.largest, line.smallest)
    };
    let share = |cpu, memory_mib| Some(Share { cpu, memory_mib });
    trail.resized(demand(12, 64));
    assert_eq!(held(), (share(8, 64), share(12, 64), None));
    trail.resized(demand(2, 128));
    trail.resized(demand(8, 64));
    assert_eq!(held(), (share(8, 64), share(12, 128), share(2, 64)));
    trail.waits_again();
    assert_eq!(held(), (None, None, None));
}

/// The longest line this version writes, times the lines shown, fits the bytes read.
#[test]
fn the_longest_line_fits_the_tail() {
    let argv = ["\u{10ffff}".repeat(names::CHARS).into()];
    let label = "l".repeat(48);
    let spec = Spec { argv: &argv, label: Some(&label), hints: crate::schedule::Hints::default(), no_borrow: false };
    let trail = Trail::default();
    let most = Some(u64::MAX);
    let share = Some(Share { cpu: u32::MAX, memory_mib: u64::MAX });
    let long = "s".repeat(SESSION_BYTES);
    let line = Line {
        ms: u64::MAX,
        ticket: most,
        session: Some(Text(long.as_str().into())),
        harness: Some(Text("antigravity".into())),
        repo: Some(Text("\u{10ffff}".repeat(names::CHARS).into())),
        queued_ms: most,
        started_ms: most,
        ended_ms: most,
        released_ms: most,
        asked: share,
        share,
        largest: share,
        smallest: share,
        cpu_ms: most,
        busiest_milli: Some(u32::MAX),
        busiest_by: Some(CpuBy::Window),
        peak_mib: most,
        peak_by: Some(PeakBy::Processes),
        held_back: Some(Held::Pressure),
        measured: Some(Extent::Partial),
        borrowed_ms: most,
        exit: Some(i32::MIN),
        ..trail.line(&spec, Outcome::NotStarted, 0)
    };
    let bytes = serde_json::to_string(&line).unwrap().len() + 1;
    assert!(bytes < 1_280, "{bytes}");
}

fn ledger(dir: &Dir) -> Ledger {
    Ledger::at(Some(dir.file()))
}

fn known(ledger: &mut Ledger) -> Vec<u64> {
    ledger.refresh();
    ledger.records.iter().filter_map(|record| record.ticket).collect()
}

#[test]
fn the_ledger_reads_only_what_was_appended() {
    let dir = Dir::new("ledger-append");
    let mut ledger = ledger(&dir);
    assert_eq!((known(&mut ledger), ledger.kept), (vec![], Kept::Missing));
    add(&dir, 1, NOW);
    add(&dir, 2, NOW);
    assert_eq!((known(&mut ledger), ledger.kept), (vec![1, 2], Kept::Read));
    let before = ledger.read;
    assert_eq!((known(&mut ledger), ledger.read), (vec![1, 2], before));
    add(&dir, 3, NOW);
    assert_eq!(known(&mut ledger), [1, 2, 3]);
    assert_eq!(ledger.read - before, text(3, NOW).len() as u64);
}

#[test]
fn a_pruned_or_replaced_file_is_read_again() {
    let dir = Dir::new("ledger-prune");
    let mut ledger = ledger(&dir);
    std::fs::write(dir.file(), text(1, NOW - 32 * DAY) + &text(2, NOW - DAY)).unwrap();
    assert_eq!(known(&mut ledger), [1, 2]);
    dir.tried(NOW - DAY);
    add(&dir, 3, NOW);
    assert_eq!(known(&mut ledger), [2, 3], "a prune");

    // Another file of the same size, and of more: each with the line the last one ended with.
    let put = |text: String| {
        std::fs::write(dir.0.join("new"), text).unwrap();
        std::fs::rename(dir.0.join("new"), dir.file()).unwrap();
    };
    put(text(8, NOW - DAY) + &text(3, NOW));
    assert_eq!(known(&mut ledger), [8, 3], "the same size");
    put(text(9, NOW - DAY) + &text(3, NOW) + &text(4, NOW));
    assert_eq!(known(&mut ledger), [9, 3, 4], "longer");
    std::fs::remove_file(dir.file()).unwrap();
    assert_eq!((known(&mut ledger), ledger.kept), (vec![], Kept::Missing));
}

/// Borg never does that, but another program may: the file stays and its bytes change.
#[test]
fn a_file_rewritten_in_place_is_read_again() {
    let dir = Dir::new("ledger-rewrite");
    let mut ledger = ledger(&dir);
    std::fs::write(dir.file(), text(1, NOW) + &text(2, NOW)).unwrap();
    assert_eq!(known(&mut ledger), [1, 2]);
    // The time of the change is all that tells a rewrite of the same size: wait until the system's clock for it moved.
    let changed = |path: &Path| path.metadata().map(|m| (m.ctime(), m.ctime_nsec())).unwrap();
    let first = changed(&dir.file());
    while changed(&dir.file()) == first {
        std::fs::write(dir.file(), text(5, NOW) + &text(2, NOW)).unwrap();
    }
    assert_eq!(known(&mut ledger), [5, 2], "the same size and the same last line");
    std::fs::write(dir.file(), text(6, NOW) + &text(7, NOW) + &text(8, NOW)).unwrap();
    assert_eq!(known(&mut ledger), [6, 7, 8], "longer, with another line where the last one was");
}

#[test]
fn a_torn_last_line_counts_once_it_is_whole() {
    let dir = Dir::new("ledger-torn");
    let mut ledger = ledger(&dir);
    let half = text(2, NOW);
    let (start, end) = half.split_at(half.len() / 2);
    let mut file = OpenOptions::new().create(true).append(true).open(dir.file()).unwrap();
    file.write_all((text(1, NOW) + start).as_bytes()).unwrap();
    assert_eq!((known(&mut ledger), ledger.skipped), (vec![1], 0), "it may still be written");
    file.write_all(end.trim_end().as_bytes()).unwrap();
    assert_eq!(known(&mut ledger), [1, 2], "whole but for its line end");
    add(&dir, 3, NOW);
    assert_eq!((known(&mut ledger), ledger.skipped), (vec![1, 2, 3], 0));
    // One that is never completed: the next append ends it.
    file.write_all(start.as_bytes()).unwrap();
    assert_eq!((known(&mut ledger), ledger.skipped), (vec![1, 2, 3], 0));
    add(&dir, 4, NOW);
    assert_eq!((known(&mut ledger), ledger.skipped), (vec![1, 2, 3, 4], 1));
}

/// Zeros from a damaged file system, or another program's text.
#[test]
fn a_line_no_borg_writes_is_skipped_without_being_held() {
    let dir = Dir::new("ledger-long");
    let mut ledger = ledger(&dir);
    let most = usize::try_from(recent::TAIL).unwrap();
    let padded = |ticket: u64, len: usize| {
        let line = text(ticket, NOW);
        [line.trim_end(), &" ".repeat(len - line.len()), "\n"].concat()
    };
    std::fs::write(dir.file(), padded(1, most) + &padded(2, most + 1)).unwrap();
    assert_eq!((known(&mut ledger), ledger.skipped), (vec![1], 1), "the longest line that is read, and one more byte");

    let mut file = OpenOptions::new().append(true).open(dir.file()).unwrap();
    file.write_all(&vec![0; 8 * most]).unwrap();
    assert_eq!((known(&mut ledger), ledger.skipped), (vec![1], 1), "it may still be written");
    // The next append ends it, and it is the last line for now.
    file.write_all(b"\n").unwrap();
    assert_eq!((known(&mut ledger), ledger.skipped), (vec![1], 2));
    assert!(ledger.held() <= 2 * most, "{} bytes", ledger.held());
    let before = ledger.read;
    add(&dir, 3, NOW);
    assert_eq!((known(&mut ledger), ledger.read - before), (vec![1, 3], text(3, NOW).len() as u64), "only what was appended");
    file.write_all(&[b" ".repeat(2 * most), b"\n".to_vec()].concat()).unwrap();
    assert_eq!((known(&mut ledger), ledger.skipped), (vec![1, 3], 3), "a long blank line is damage too");
}

/// The numbers of the module's doc and of docs/statistics.md.
#[test]
fn a_busy_month_takes_as_much_memory_as_documented() {
    let dir = Dir::new("ledger-memory");
    bench::fill(&dir.file()).unwrap();
    let mut ledger = ledger(&dir);
    ledger.refresh();
    assert_eq!(ledger.records.len(), 9_000);
    let bytes = ledger.listed();
    assert!((5_000_000..5_550_000).contains(&bytes), "{bytes} bytes");
}

#[test]
fn a_record_keeps_every_field_and_each_text_once() {
    let dir = Dir::new("ledger-fields");
    let session = "s".repeat(SESSION_BYTES);
    let line = |ticket: u64| {
        format!(
            r#"{{"v":1,"ms":{NOW},"ticket":{ticket},"session":"{session}","harness":"claude","repo":"widgets","label":"api","program":"sh","queued_ms":1,"started_ms":2,"ended_ms":3,"released_ms":4,"share":{{"cpu":1,"memory_mib":16}},"largest":{{"cpu":2,"memory_mib":32}},"smallest":{{"cpu":1,"memory_mib":8}},"cpu_ms":5,"peak_mib":6,"exit":7,"outcome":"finished"}}"#
        )
    };
    let odd = r#"{"v":1,"ms":1,"session":"/home/ann/x","repo":"a\u001b[2J","label":" ","outcome":"refused"}"#;
    std::fs::write(dir.file(), format!("{}\n{}\n{odd}\n", line(1), line(2))).unwrap();
    let mut ledger = ledger(&dir);
    known(&mut ledger);
    let json = |i: usize| serde_json::to_string(&ledger.records[i]).unwrap();
    assert_eq!(json(1), line(2).replacen(r#""v":1,"#, "", 1));
    let text = |i: usize| ledger.records[i].repo.as_ref().unwrap().as_str().as_ptr();
    assert_eq!(text(0), text(1), "one text for both");
    assert_eq!(json(2), r#"{"ms":1,"repo":"a [2J","outcome":"refused"}"#);
}
