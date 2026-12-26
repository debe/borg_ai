use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;

use serde_json::{Value, json};

use super::*;
use crate::clock::DAY_MS;
use crate::schedule::describe::tests::drone;
use crate::schedule::{Backend, Change, Lend, Pending, Process, Reason};

/// 2027-01-15 08:00 UTC: every test says what time it is.
const NOW: u64 = 1_800_000_000_000;
const DAY: u64 = DAY_MS.unsigned_abs();

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Home {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("borg-overview-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(store::directory_in(&dir)).unwrap();
        std::fs::create_dir_all(dir.join(".config/borg")).unwrap();
        Self(dir)
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(self.0.join(file))
            .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))
            .unwrap();
    }

    fn jobs(&self, lines: &[String]) {
        self.write(".local/state/borg/schedule/jobs.jsonl", &lines.concat());
    }

    fn monitor(&self) -> Monitor {
        Monitor::new(Some(self.0.clone()))
    }

    /// What a page gets, in days of UTC.
    fn view(&self, range: Range, drones: &[Drone]) -> Value {
        utc(&self.monitor(), range, drones)
    }
}

fn utc(monitor: &Monitor, range: Range, drones: &[Drone]) -> Value {
    let day = |ms| i64::try_from(ms / DAY).unwrap();
    serde_json::to_value(monitor.shelf().answer(range, &monitor.waiting(), &Reader::new(drones), day)).unwrap()
}

fn line(ticket: u64, ms: u64, rest: &str) -> String {
    format!("{{\"v\":1,\"ms\":{ms},\"ticket\":{ticket},\"outcome\":\"finished\"{}{rest}}}\n", if rest.is_empty() { "" } else { "," })
}

fn range(from: u64, to: u64) -> Range {
    Range::new(from, to).unwrap()
}

fn tickets(view: &Value) -> Vec<u64> {
    view["jobs"].as_array().unwrap().iter().map(|job| job["ticket"].as_u64().unwrap()).collect()
}

const POLICY: &str = ".config/borg/evolution.json";
const QUEUE: &str = ".local/state/borg/schedule/queue.json";

#[test]
fn a_range_is_ordered_and_no_longer_than_jobs_are_kept() {
    assert_eq!(Range::new(NOW - 30 * DAY, NOW), Ok(Range { from_ms: NOW - 30 * DAY, to_ms: NOW }));
    assert_eq!(Range::new(NOW - 30 * DAY - 1, NOW), Err(RangeError::Long));
    assert_eq!([Range::new(NOW, NOW), Range::new(NOW + 1, NOW)], [Err(RangeError::Order); 2]);
    assert!(Range::new(LATEST_MS - 1, LATEST_MS).is_ok());
    assert_eq!(Range::new(LATEST_MS, LATEST_MS + 1), Err(RangeError::Late));
}

#[test]
fn a_range_includes_its_start_and_not_its_end_and_lists_the_newest_first() {
    let home = Home::new("edges");
    // The third line was written while the clock was behind.
    home.jobs(&[line(1, NOW - 11, ""), line(2, NOW - 10, ""), line(3, NOW - 1, ""), line(4, NOW - 5, ""), line(5, NOW, "")]);
    let view = home.view(range(NOW - 10, NOW), &[]);
    assert_eq!((tickets(&view), &view["totals"]["jobs"], &view["since_ms"]), (vec![3, 4, 2], &json!(3), &json!(NOW - 11)));
    assert_eq!((&view["truncated"], &view["omitted"], &view["skipped"]), (&json!(false), &json!(0), &json!(0)));
    let none = home.view(range(NOW + 1, NOW + 2), &[]);
    assert_eq!((&none["state"], tickets(&none), &none["totals"], &none["days"]), (&json!("ok"), vec![], &json!({"jobs":0, "failed":0}), &json!([])));
}

#[test]
fn a_job_whose_line_waits_for_the_disk_is_listed_and_counted() {
    let home = Home::new("waits");
    home.jobs(&[line(1, NOW - 2, "")]);
    let shelf = Store::of(&home.0).unwrap().shelf();
    std::fs::create_dir(&shelf).unwrap();
    // The first one is written, and not removed yet.
    std::fs::write(shelf.join("0.line"), line(1, NOW - 2, "")).unwrap();
    std::fs::write(shelf.join("1.line"), line(2, NOW - 1, "")).unwrap();
    let monitor = home.monitor();
    let view = serde_json::to_value(monitor.overview(range(NOW - 10, NOW), &[])).unwrap();
    assert_eq!((tickets(&view["history"]), &view["history"]["totals"]["jobs"]), (vec![2, 1], &json!(2)));
    assert!(monitor.files().contains(&shelf), "a page hears of it");
}

#[test]
fn a_long_list_is_cut_and_says_so_while_the_sums_cover_all_of_it() {
    let home = Home::new("cut");
    let lines = |n: u64| (1..=n).map(|i| line(i, NOW - DAY + i, r#""exit":1"#)).collect::<Vec<_>>();
    let most = LISTED as u64;
    home.jobs(&lines(most));
    let whole = home.view(range(NOW - DAY, NOW), &[]);
    assert_eq!((whole["jobs"].as_array().unwrap().len(), &whole["truncated"], &whole["omitted"]), (LISTED, &json!(false), &json!(0)));
    home.jobs(&lines(most + 7));
    let cut = home.view(range(NOW - DAY, NOW), &[]);
    let listed = tickets(&cut);
    assert_eq!((listed.len(), listed[0], listed[LISTED - 1]), (LISTED, most + 7, 8));
    assert_eq!((&cut["truncated"], &cut["omitted"]), (&json!(true), &json!(7)));
    assert_eq!(cut["totals"], json!({"jobs":most + 7, "failed":most + 7}));
    assert_eq!((&cut["days"][0]["jobs"], &cut["by_repo"]["top"][0]["totals"]["jobs"]), (&json!(most + 7), &json!(most + 7)));
}

#[test]
fn a_sum_counts_only_the_jobs_that_have_its_numbers() {
    let home = Home::new("sums");
    let share = |cpu: u32| format!(r#"{{"cpu":{cpu},"memory_mib":16}}"#);
    let ran = |cpu: u32, most: u32| {
        format!(r#""queued_ms":1000,"started_ms":3000,"ended_ms":7000,"released_ms":8000,"share":{},"largest":{}"#, share(cpu), share(most))
    };
    home.jobs(&[
        line(1, NOW, &format!(r#"{},"cpu_ms":6000,"exit":0"#, ran(2, 2))),
        // It borrowed a CPU for nobody knows how long.
        line(2, NOW, &format!(r#"{},"cpu_ms":9000,"exit":3"#, ran(2, 3))),
        // Nothing measured, and no confirmed return.
        line(3, NOW, &format!(r#"{},"exit":0"#, ran(2, 2))),
        line(4, NOW, &format!(r#""queued_ms":1000,"started_ms":1000,"ended_ms":2000,"share":{0},"largest":{0},"cpu_ms":5"#, share(1))),
        // Its turn never came, and it came but the program could not be executed.
        line(5, NOW, &format!(r#""queued_ms":{}"#, NOW - 900)).replace("finished", "timed_out"),
        line(6, NOW, &format!(r#""queued_ms":1000,"share":{0},"largest":{0},"exit":127"#, share(1))).replace("finished", "not_started"),
        // It gave CPUs back on the way, and took them again.
        line(9, NOW, &format!(r#"{},"smallest":{},"cpu_ms":9000,"exit":0"#, ran(2, 2), share(1))),
        // It ran without a share of its own.
        line(8, NOW, &format!(r#"{},"cpu_ms":9000,"exit":0,"borrowed_ms":10"#, ran(2, 2))),
        line(7, NOW, r#""exit":130"#).replace("finished", "cancelled"),
    ]);
    let view = home.view(range(NOW, NOW + 1), &[]);
    let sums = json!({"jobs":9, "failed":1, "waited":{"jobs":7, "ms":10_900}, "cpu":{"jobs":1, "used_ms":6000, "reserved_ms":10_000}});
    assert_eq!(view["totals"], sums);
}

/// A machine that was a day ahead when it started, until its clock was set.
#[test]
fn the_history_starts_with_its_oldest_job_not_with_its_first_line() {
    let home = Home::new("ahead");
    home.jobs(&[line(1, NOW + DAY, ""), line(2, NOW + 2, ""), line(3, NOW + 1, ""), line(4, NOW + 3, "")]);
    let view = home.view(range(NOW, NOW + 10), &[]);
    assert_eq!((&view["since_ms"], tickets(&view)), (&json!(NOW + 1), vec![4, 2, 3]));
}

/// As a page gets it, by the calendar of the system: the clocks go back in the second of these nights.
#[test]
fn a_job_belongs_to_the_local_day_it_ended() {
    if !crate::clock::tests::in_central_europe("schedule::overview::tests::a_job_belongs_to_the_local_day_it_ended") {
        return;
    }
    // 2027-10-31 has 25 hours: from 22:00 UTC the day before to 23:00 UTC.
    let midnight = 1_824_933_600_000;
    assert_eq!(stats_day(midnight), "2027-10-30");
    let home = Home::new("days");
    home.jobs(&[
        line(1, midnight - 1, ""),
        line(2, midnight, r#""queued_ms":1"#),
        line(3, midnight + 25 * 3_600_000 - 1, ""),
        line(4, midnight + 25 * 3_600_000, ""),
    ]);
    let view = serde_json::to_value(home.monitor().overview(range(midnight - DAY, midnight + 2 * DAY), &[])).unwrap()["history"].clone();
    let days: Vec<_> = view["days"].as_array().unwrap().iter().map(|day| (day["day"].as_str().unwrap(), day["jobs"].as_u64().unwrap())).collect();
    assert_eq!(days, [("2027-10-30", 1), ("2027-10-31", 2), ("2027-11-01", 1)]);
    assert_eq!(view["by_repo"]["top"][0]["days"], view["days"], "a group has the same days");
}

fn stats_day(ms: u64) -> String {
    crate::stats::day(i64::try_from(ms).unwrap())
}

#[test]
fn groups_keep_drones_apart_that_are_called_the_same() {
    let home = Home::new("groups");
    let by = |ticket, session: &str, rest: &str| line(ticket, NOW, &format!(r#""session":"{session}","harness":"claude","repo":"widgets"{rest}"#));
    home.jobs(&[
        by(1, "s-1", r#","label":"api","program":"cargo""#),
        by(2, "s-2", r#","program":"cargo""#),
        by(3, "s-2", r#","program":"cargo""#),
        by(4, "s-old", r#","label":"api","program":"make""#),
        by(5, "s-older", ""),
        by(6, "s-oldest", ""),
        line(7, NOW, ""),
    ]);
    // Two drones of two collectives with one name, another drone, and a teammate's machine.
    let mut away = drone("s-old", "Bob", "elsewhere", "claude", "", 1);
    away.node = "key".into();
    let drones = [
        drone("s-1", "Ann", "widgets", "claude", "", 1),
        drone("s-2", "Ann", "widgets", "claude", "", 1),
        drone("s-9", "Ann", "gadgets", "claude", "", 1),
        away,
    ];
    let view = home.view(range(NOW, NOW + 1), &drones);
    let groups = |kind: &str| -> Vec<(Value, Value, u64)> {
        view[kind]["top"].as_array().unwrap().iter().map(|g| (g["name"].clone(), g["session"].clone(), g["totals"]["jobs"].as_u64().unwrap())).collect()
    };
    let same = || json!("widgets · claude");
    assert_eq!(groups("by_drone"), [(same(), Value::Null, 3), (same(), json!("s-2"), 2), (same(), json!("s-1"), 1), (Value::Null, Value::Null, 1)]);
    assert_eq!(groups("by_repo"), [(json!("widgets"), Value::Null, 6), (Value::Null, Value::Null, 1)]);
    assert_eq!(groups("by_job"), [(Value::Null, Value::Null, 3), (json!("api"), Value::Null, 2), (json!("cargo"), Value::Null, 2)]);
    let named: Vec<_> = view["jobs"].as_array().unwrap().iter().map(|job| (job["ticket"].as_u64().unwrap(), job["drone"].clone())).collect();
    assert!(named.contains(&(1, same())) && named.contains(&(3, same())) && named.contains(&(4, Value::Null)), "{named:?}");
    assert!(view.get("rest").is_none() && view["by_job"].get("rest").is_none());
}

#[test]
fn the_smallest_groups_are_summed_up_and_counted() {
    let home = Home::new("rest");
    let mut lines: Vec<_> = (0..GROUPS as u64 + 3).map(|i| line(i, NOW - DAY * (i % 2), &format!(r#""label":"l{i}","exit":1"#))).collect();
    lines.push(line(99, NOW, &format!(r#""label":"l{}""#, GROUPS + 2)));
    home.jobs(&lines);
    let names = &home.view(range(NOW - 2 * DAY, NOW + 1), &[])["by_job"];
    assert_eq!((names["top"].as_array().unwrap().len(), &names["top"][0]["name"]), (GROUPS, &json!(format!("l{}", GROUPS + 2))));
    let rest = &names["rest"];
    assert_eq!((&rest["groups"], &rest["totals"]), (&json!(3), &json!({"jobs":3, "failed":3})));
    let days: Vec<_> = rest["days"].as_array().unwrap().iter().map(|d| d["day"].as_str().unwrap()).collect();
    assert_eq!(days, [stats_day(NOW - DAY), stats_day(NOW)]);
}

#[test]
fn each_part_that_cannot_be_read_says_so_and_hides_no_other() {
    let home = Home::new("states");
    let look = || serde_json::to_value(home.monitor().overview(range(NOW, NOW + DAY), &[])).unwrap();
    let state = |view: &Value| ["queue", "history"].map(|part| view[part]["state"].as_str().unwrap().to_owned());
    home.write(POLICY, r#"{"features":["scheduling"]}"#);
    let new = look();
    assert_eq!((state(&new), &new["scheduling"]), (["ok".into(), "empty".into()], &json!("on")));
    assert_eq!(
        new["queue"],
        json!({"state":"ok", "reserved":{"cpu":0, "cpu_ids":[], "memory_mib":0}, "lent":0, "used":{"cpu_milli":0, "memory_mib":0}, "jobs":[]})
    );
    home.jobs(&[]);
    assert_eq!(look()["history"], json!({"state":"empty", "skipped":0}));
    home.jobs(&["torn\n".into(), line(1, NOW, "").replace("\"v\":1", "\"v\":2")]);
    assert_eq!(look()["history"], json!({"state":"empty", "skipped":2}));

    home.jobs(&[line(1, NOW, "")]);
    home.write(POLICY, r#"{"features":[],"max_cpu":1}"#);
    let off = look();
    assert_eq!((state(&off), &off["scheduling"], &off["capacity"]["cpu"]), (["ok".into(), "ok".into()], &json!("off"), &json!(1)));
    home.write(QUEUE, "{");
    let queue = look();
    assert_eq!((&queue["queue"], tickets(&queue["history"])), (&json!({"state":"unreadable", "reason":"damaged"}), vec![1]));
    assert!(queue["capacity"]["cpu_ids"].as_array().is_some_and(|ids| !ids.is_empty()) && queue["load"].is_number(), "{queue}");
    home.write(POLICY, "[]");
    let broken = look();
    assert_eq!((&broken["scheduling"], broken.get("capacity"), tickets(&broken["history"])), (&json!("unreadable"), None, vec![1]));

    std::fs::remove_file(home.0.join(QUEUE)).unwrap();
    let journal = home.0.join(".local/state/borg/schedule/jobs.jsonl");
    std::fs::remove_file(&journal).unwrap();
    std::fs::create_dir(&journal).unwrap();
    let history = look();
    assert_eq!((state(&history), &history["history"]), (["ok".into(), "unreadable".into()], &json!({"state":"unreadable"})));
    let nobody = serde_json::to_value(Monitor::new(None).overview(range(NOW, NOW + DAY), &[])).unwrap();
    assert_eq!((state(&nobody), &nobody["scheduling"]), (["unreadable".into(), "unreadable".into()], &json!("unreadable")));
    assert!(Monitor::new(None).files().is_empty());
}

/// A panic in one look must not take the page's history away for good.
#[test]
fn a_look_that_failed_leaves_the_next_one_a_fresh_start() {
    let home = Home::new("poison");
    home.jobs(&[line(1, NOW, "")]);
    let monitor = home.monitor();
    utc(&monitor, range(NOW, NOW + 1), &[]);
    std::thread::scope(|scope| {
        let look = scope.spawn(|| {
            let mut shelf = monitor.shelf();
            shelf.ledger.records.clear();
            panic!("half done");
        });
        assert!(look.join().is_err());
    });
    assert_eq!(tickets(&utc(&monitor, range(NOW, NOW + 1), &[])), [1]);
    assert!(!monitor.past.is_poisoned());
}

fn job(ticket: u64, phase: Phase, cpus: &[u32]) -> Row {
    let me = Process::current().unwrap();
    let ids: CpuSet = cpus.iter().copied().collect();
    let request = Demand { cpu: ids.len(), memory_mib: 16 * u64::from(ids.len()) };
    let mut row = Row { ticket, phase, owner: me, request, allowed: (0..16).collect(), deadline: u64::MAX, profile: "0".repeat(64), ..Row::default() };
    if phase != Phase::Waiting {
        row.grant(ids);
    }
    if matches!(phase, Phase::Running | Phase::Draining) {
        row.child = Some(me);
    }
    row
}

fn queue(home: &Path, rows: Vec<Row>) -> Value {
    Store::of(home).unwrap().fill(rows).unwrap();
    serde_json::to_value(Monitor::new(Some(home.to_owned())).overview(range(NOW, NOW + 1), &[])).unwrap()["queue"].clone()
}

#[test]
fn live_jobs_and_reservations_are_the_boards_numbers() {
    let home = Home::new("live");
    let mut growing = job(1, Phase::Running, &[3, 7]);
    growing.grant.backend = Backend::Cpuset;
    let from = growing.grant.current;
    growing.leaf = Some(crate::schedule::LeafId { device: 1, root: 1, parents: Vec::new(), inode: 1 });
    growing.revision = 1;
    growing.step = Some(crate::schedule::Step::Issued);
    growing.pending = Some(Pending { revision: 1, from, to: Demand { cpu: 3, ..from }, cpu_ids: [3, 7, 9].into_iter().collect(), reason: Reason::Operator });
    let rows = vec![growing, job(2, Phase::Starting, &[1]), job(3, Phase::Draining, &[0]), job(4, Phase::Waiting, &[1, 2])];
    let (cpu, memory_mib) = snapshot(&rows).reserved();
    let view = queue(&home.0, rows);
    assert_eq!(view["reserved"], json!({"cpu":cpu, "cpu_ids":[0, 1, 3, 7, 9], "memory_mib":memory_mib}));
    let field = |name: &str| view["jobs"].as_array().unwrap().iter().map(|job| job[name].clone()).collect::<Vec<_>>();
    assert_eq!(field("ticket"), [1, 2, 3, 4]);
    assert_eq!(field("phase"), ["running", "starting", "draining", "waiting"]);
    assert_eq!(field("cpu"), [2, 1, 1, 2], "as borg schedule status shows them");
    assert_eq!(field("reserved")[0], json!({"cpu":3, "cpu_ids":[3, 7, 9], "memory_mib":32}));
    let sum: u64 = field("reserved").iter().filter_map(|r| r["cpu"].as_u64()).sum();
    assert_eq!(sum, u64::from(cpu));
    assert_eq!(field("reserved")[3], Value::Null);
    assert_eq!(field("largest")[0], json!({"cpu":3, "memory_mib":32}), "the change on its way counts");
    assert_eq!(field("started_ms").iter().map(Value::is_u64).collect::<Vec<_>>(), [true, false, true, false]);
    assert!(field("queued_ms").iter().all(Value::is_u64) && field("expected_ms").iter().all(Value::is_null), "{view}");
    // Its own process still runs: nothing says that the command ended.
    assert_eq!(field("held_after_end"), [false; 4]);
}

/// Raised and back at what it asked for: after two changes the most it held is on record, after more it may not be.
#[test]
fn what_a_share_was_before_is_said_only_if_it_is_on_record() {
    let share = |cpu: u32, memory_mib: u64| Demand { cpu, memory_mib };
    let held = |backend: Backend, fixed_cpu: bool, changes: &[Demand]| {
        let mut row = job(1, Phase::Running, &[1, 2]);
        (row.grant.backend, row.grant.fixed_cpu) = (backend, fixed_cpu);
        for &to in changes {
            let from = std::mem::replace(&mut row.grant.current, to);
            row.last_change = Some(Change { revision: 1, from, to, reason: Reason::CpuPressure, elapsed_ms: 1 });
            row.changes += 1;
        }
        let job = serde_json::to_value(live(&row, Details::default(), None, None)).unwrap();
        assert_eq!(job["smallest"], json!(share(2, 32)));
        job["largest"].clone()
    };
    let both = Backend::CgroupCpuset;
    assert_eq!(held(both, false, &[]), json!(share(2, 32)));
    assert_eq!(held(both, false, &[share(3, 32)]), json!(share(3, 32)));
    assert_eq!(held(both, false, &[share(3, 32), share(2, 32)]), json!(share(3, 32)));
    let back = [share(3, 32), share(4, 32), share(3, 32), share(2, 32)];
    assert_eq!(held(both, false, &back), json!({}));
    assert_eq!(held(Backend::Cpuset, false, &back), json!({"memory_mib":32}), "nothing can change its memory");
    assert_eq!(held(both, true, &[share(2, 64), share(2, 96), share(2, 32)]), json!({"cpu":2}), "nor its CPUs, if it was given --cpu");
    let waiting = serde_json::to_value(live(&job(2, Phase::Waiting, &[1]), Details::default(), None, None)).unwrap();
    assert_eq!((&waiting["smallest"], &waiting["largest"]), (&Value::Null, &Value::Null));
}

#[test]
fn a_borrower_is_told_apart_and_adds_nothing_to_what_is_reserved() {
    let home = Home::new("borrows");
    let asked = Demand { cpu: 2, memory_mib: 16 };
    let mut borrower = job(2, Phase::Waiting, &[1, 2]);
    (borrower.phase, borrower.child, borrower.asked) = (Phase::Running, Some(borrower.owner), Some(asked));
    borrower.borrow();
    let view = queue(&home.0, vec![job(1, Phase::Running, &[3]), borrower]);
    assert_eq!((&view["reserved"]["cpu"], &view["reserved"]["cpu_ids"], &view["lent"]), (&json!(1), &json!([3]), &json!(2)));
    let [owner, borrower] = [&view["jobs"][0], &view["jobs"][1]];
    assert_eq!((&owner["borrows"], &borrower["borrows"], &borrower["cpu"]), (&json!(false), &json!(true), &json!(2)));
    assert_eq!((&owner["in_line"], &borrower["in_line"]), (&json!(false), &json!(true)), "it waits for CPUs of its own");
    assert_eq!((&owner["asked"], &borrower["asked"]), (&Value::Null, &json!({"cpu":2, "memory_mib":16})));
    assert_eq!((&borrower["reserved"]["cpu"], &borrower["reserved"]["cpu_ids"]), (&json!(0), &json!([])));
}

/// One that could not take its share stays a borrower to its end, and holds up nobody.
#[test]
fn a_borrower_that_left_the_line_says_so() {
    let mut row = job(1, Phase::Running, &[1]);
    let show = |row: &Row| {
        let live = live(row, Details::default(), None, None);
        (live.borrows, live.in_line)
    };
    row.lend = Lend::Borrows;
    assert_eq!(show(&row), (true, true));
    row.lend = Lend::Stays;
    assert_eq!(show(&row), (true, false));
    assert_eq!(show(&job(2, Phase::Waiting, &[1])), (false, true));
}

/// Else its share of now would be taken for one it had from its start.
#[test]
fn a_job_that_borrowed_before_it_got_its_share_says_for_how_long() {
    let show = |row: &Row| serde_json::to_value(live(row, Details::default(), None, None)).unwrap();
    let own = job(1, Phase::Running, &[1]);
    assert_eq!(show(&own)["borrowed_ms"], Value::Null);
    let promoted = show(&Row { borrowed_ms: Some(3000), ..own });
    assert_eq!((&promoted["borrows"], &promoted["borrowed_ms"]), (&json!(false), &json!(3000)));
}

#[test]
fn a_share_that_outlives_its_command_is_marked() {
    let mut child = std::process::Command::new("/bin/sh").args(["-c", "exit 0"]).spawn().unwrap();
    let mut row = job(1, Phase::Draining, &[0]);
    let (_, _, birth) = crate::procs::stat(child.id()).unwrap();
    row.child = Some(Process { pid: child.id(), birth });
    child.wait().unwrap();
    assert!(live(&row, Details::default(), Clock::read(), None).held_after_end);
}

/// The variable that names a session may hold anything.
#[test]
fn only_an_id_passes_for_a_session() {
    let show = |session: &str| live(&job(1, Phase::Waiting, &[0]), Details { session: Some(session.into()), ..Details::default() }, None, None).session;
    assert_eq!(show("0b7c1a52-3f4e"), Some("0b7c1a52-3f4e".into()));
    assert_eq!([show("/home/ann/x"), show("two words"), show("")], [None, None, None]);
}

/// Three runs of the command `key`, each with `cpu` CPUs for `wall_ms`.
fn ran_before(store: &Store, key: &str, capacity: Capacity, cpu: u32, wall_ms: u64) {
    let demand = Demand { cpu, memory_mib: 1024 };
    for _ in 0..3 {
        let sample = crate::schedule::Observation {
            initial: demand,
            maximum: demand,
            wall_ms,
            cpu_ms: Some(100_000),
            peak_mib: Some(100),
            capacity,
            quality: crate::schedule::Quality::Cgroup,
            placed: true,
            ..Default::default()
        };
        crate::schedule::history::record(store, key, sample).unwrap();
    }
}

#[test]
fn a_job_shows_how_long_its_command_usually_takes() {
    let home = Home::new("usual");
    let capacity = Capacity { cpu: 8, memory_mib: 4096, available_mib: None };
    let store = Store::of(&home.0).unwrap();
    let key = "a".repeat(64);
    ran_before(&store, &key, capacity, 1, 120_000);
    ran_before(&store, &key, capacity, 2, 60_000);
    let measured = History::load(&store).unwrap();
    let mut row = job(1, Phase::Running, &[0, 1]);
    assert_eq!(usual(&row, Some(&measured), Some(capacity)), None, "another command");
    row.profile = key;
    assert_eq!(usual(&row, Some(&measured), Some(capacity)), Some(60_000));
    assert_eq!([usual(&row, None, Some(capacity)), usual(&row, Some(&measured), None)], [None, None]);
    // It holds one CPU by now, and was queued for two.
    row.grant.current.cpu = 1;
    assert_eq!((view::demand(&row).cpu, usual(&row, Some(&measured), Some(capacity))), (1, Some(60_000)));
}

/// As a page gets it. Earlier runs count only on a machine of the same size, so they are of this one.
#[test]
fn the_overview_says_how_long_a_live_job_usually_takes() {
    let home = Home::new("usual-view");
    let policy = evolution::load_from(&evolution::path_in(&home.0)).unwrap();
    let key = "a".repeat(64);
    ran_before(&Store::of(&home.0).unwrap(), &key, platform::limits(&policy, 0).unwrap().capacity, 1, 120_000);
    let known = Row { profile: key, ..job(1, Phase::Running, &[0]) };
    let view = queue(&home.0, vec![known, job(2, Phase::Waiting, &[1])]);
    assert_eq!([&view["jobs"][0]["expected_ms"], &view["jobs"][1]["expected_ms"]], [&json!(120_000), &Value::Null]);
}

use answers::KEPT;
use totals::GROUPS;

/// How many answers are kept, and the one for `range`.
fn asked(monitor: &Monitor, range: Range, drones: &[Drone]) -> (usize, Vec<u64>) {
    let listed = tickets(&utc(monitor, range, drones));
    (monitor.shelf().answers.len(), listed)
}

/// A range that ends now is another one at every look.
#[test]
fn an_answer_is_given_again_only_for_a_range_with_the_same_jobs() {
    let home = Home::new("again");
    home.jobs(&[line(1, NOW, ""), line(2, NOW + 100, ""), line(3, NOW + 200, "")]);
    let monitor = home.monitor();
    assert_eq!(asked(&monitor, range(NOW + 50, NOW + 150), &[]), (1, vec![2]));
    for (from, to) in [(NOW + 1, NOW + 101), (NOW + 100, NOW + 200)] {
        assert_eq!(asked(&monitor, range(from, to), &[]), (1, vec![2]), "the farthest each end can move: {from} {to}");
    }
    assert_eq!(asked(&monitor, range(NOW, NOW + 150), &[]), (2, vec![2, 1]));
    assert_eq!(asked(&monitor, range(NOW + 50, NOW + 201), &[]), (3, vec![3, 2]));
    assert_eq!(asked(&monitor, range(NOW + 101, NOW + 150), &[]), (4, vec![]), "none is an answer too");
    assert_eq!(asked(&monitor, range(NOW + 150, NOW + 200), &[]), (4, vec![]));
    assert_eq!(asked(&monitor, range(NOW, NOW + 201), &[]), (KEPT, vec![3, 2, 1]), "the oldest one goes");
}

/// The size that the documentation gives (docs/statistics.md, docs/design/constants.md): the most jobs listed, and the
/// most groups of each kind with a job on each of 30 days.
#[test]
fn the_longest_answer_is_about_as_long_as_documented() {
    let home = Home::new("size");
    let job = |i: u64| {
        let (group, ms) = (i % 60, NOW - i * 25 * 60_000);
        let share = r#"{"cpu":2,"memory_mib":2048}"#;
        let times = format!(r#""queued_ms":{0},"started_ms":{0},"ended_ms":{ms},"released_ms":{ms}"#, ms - 60_000);
        let names = format!(
            r#""session":"0b7c1a52-3f4e-4c55-9d1e-0000000000{group:02}","harness":"claude","repo":"service-{group:02}","label":"integration-{group:02}""#
        );
        line(
            i,
            ms,
            &format!(
                r#"{names},"program":"gradlew",{times},"asked":{share},"share":{share},"largest":{share},"cpu_ms":120000,"busiest_milli":1900,"busiest_by":"window","peak_mib":900,"peak_by":"processes","measured":"whole","exit":0"#
            ),
        )
    };
    home.jobs(&(0..1_720).map(job).collect::<Vec<_>>());
    let drones: Vec<_> =
        (0..60).map(|n| drone(&format!("0b7c1a52-3f4e-4c55-9d1e-0000000000{n:02}"), "Ann", &format!("service-{n:02}"), "claude", "", n)).collect();
    let all = range(NOW - 30 * DAY + 1, NOW + 1);
    let size = home.view(all, &drones).to_string().len();
    assert!((1_000_000..1_300_000).contains(&size), "{size}");
}

#[test]
fn no_answer_outlives_what_it_was_made_of() {
    let home = Home::new("stale");
    let all = range(NOW - 10, NOW + 10);
    let of = |ticket, ms| line(ticket, ms, r#""session":"s-1""#);
    home.jobs(&[of(1, NOW)]);
    let monitor = home.monitor();
    assert_eq!(asked(&monitor, all, &[]).1, [1]);
    // An append, a file in its place that is as long, a line that waits, and the file gone.
    home.jobs(&[of(1, NOW), of(2, NOW + 1)]);
    assert_eq!(asked(&monitor, all, &[]), (1, vec![2, 1]));
    std::fs::rename(home.0.join(".local/state/borg/schedule/jobs.jsonl"), home.0.join("old")).unwrap();
    home.jobs(&[of(3, NOW), of(4, NOW + 1)]);
    assert_eq!(asked(&monitor, all, &[]), (1, vec![4, 3]));
    let shelf = Store::of(&home.0).unwrap().shelf();
    std::fs::create_dir(&shelf).unwrap();
    std::fs::write(shelf.join("0.line"), of(5, NOW + 2)).unwrap();
    assert_eq!(asked(&monitor, all, &[]), (1, vec![5, 4, 3]));
    let named = |name| utc(&monitor, all, &[drone("s-1", name, "widgets", "claude", "", 1)])["jobs"][0]["drone"].clone();
    assert_eq!([named("Ann"), utc(&monitor, all, &[])["jobs"][0]["drone"].clone()], [json!("widgets · claude"), Value::Null]);
    std::fs::remove_file(home.0.join(".local/state/borg/schedule/jobs.jsonl")).unwrap();
    std::fs::remove_file(shelf.join("0.line")).unwrap();
    assert_eq!(utc(&monitor, all, &[]), json!({"state":"empty", "skipped":0}));
}
