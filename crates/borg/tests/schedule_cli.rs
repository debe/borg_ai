//! Local scheduler as unrelated processes with a shared HOME and isolated stores. Barriers are files
//! written by the real wrapped programs, never a prediction from the order the parents were spawned.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

#[path = "schedule_cli/examples.rs"]
mod examples;
#[path = "schedule_cli/journal.rs"]
mod journal;
#[path = "schedule_cli/late.rs"]
mod late;
#[path = "schedule_cli/launch.rs"]
mod launch;
#[cfg(target_os = "linux")]
#[path = "schedule_cli/lend.rs"]
mod lend;
#[cfg(target_os = "linux")]
#[path = "schedule_cli/memory.rs"]
mod memory;
#[path = "schedule_cli/sizing.rs"]
mod sizing;
#[cfg(target_os = "linux")]
#[path = "schedule_cli/sweep.rs"]
mod sweep;
#[path = "schedule_cli/top.rs"]
mod top;
#[path = "schedule_cli/used.rs"]
mod used;

#[cfg(target_os = "linux")]
#[path = "schedule_cli/live.rs"]
mod live;

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires an isolated transient cgroup delegation with PSI, memory and cpuset"]
fn delegated_live_resize() {
    live::delegated_live_resize();
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "builds a disposable offline crate under the checkout target"]
fn cold_rust_io() {
    live::cold_rust_io();
}

use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const BIN: &str = env!("CARGO_BIN_EXE_borg");
const STATE: &str = "home/.local/state/borg/schedule";
const FILE: &str = "home/.config/borg/evolution.json";

struct Boxed(PathBuf);

impl Drop for Boxed {
    fn drop(&mut self) {
        end_jobs(&self.path("home"));
        forget_memory(&self.path(STATE));
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Boxed {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("borg-job-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(root.join("work")).unwrap();
        Self(root)
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }
    /// What ended jobs left is in the files that hold it before a test looks at them.
    fn state(&self, file: &str) -> PathBuf {
        if ["history.json", "usage.json", "jobs.jsonl"].contains(&file) {
            until("the records to be on the disk", || waiting(&self.path(STATE)).is_empty());
        }
        self.path(STATE).join(file)
    }
    fn work(&self) -> PathBuf {
        self.path("work")
    }
    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.args(args)
            .current_dir(self.work())
            .env_clear()
            .env("HOME", self.path("home"))
            .env("BORG_HOME", self.path("other-store"))
            .env("BORG_CONFIG", self.path("ignored.json"))
            .env("BORG_UPDATE_CHECK", "off")
            .env("NO_COLOR", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null());
        cmd
    }
    fn caps(&self, cpu: u32, memory: u64) {
        let args = ["evolution", "--features", "none", "--max-cpu", &cpu.to_string(), "--max-memory-mib", &memory.to_string(), "--apply"];
        success(self.command(&args));
    }
    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_slice(&success(self.command(args)).stdout).unwrap()
    }
    fn queue(&self) -> Value {
        let file: Value = serde_json::from_slice(&fs::read(self.state("queue.json")).unwrap()).unwrap();
        if !file["memory"].is_null() {
            return serde_json::from_slice(&fs::read(memory_folder(&self.path(STATE)).unwrap().join("queue.json")).unwrap()).unwrap();
        }
        file
    }
    fn rows(&self) -> Vec<Value> {
        self.queue()["rows"].as_array().unwrap().clone()
    }
    fn status(&self) -> Value {
        self.json(&["schedule", "status", "--json"])
    }
    fn running(&self, name: &str, label: Option<&str>) -> Child {
        let mut c = self.command(&["schedule", "run", "--cpu", "1", "--memory-mib", "16"]);
        if let Some(l) = label {
            c.args(["--label", l]);
        }
        c.env("BORG_HOME", self.path(name))
            .env("OUT", name)
            .args(["--", "/bin/sh", "-c", "echo $BORG_SCHEDULE_TICKET >> $OUT; while [ -e $OUT ] && [ ! -e $OUT.go ]; do sleep 0.02; done"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }
    fn release(&self, name: &str, child: Child) {
        fs::write(self.work().join(format!("{name}.go")), "").unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", err(&out));
        assert_eq!(fs::read_to_string(self.work().join(name)).unwrap().lines().count(), 1);
    }
}

/// Ends what a failed test left running: an owner would make the memory folder again.
#[cfg(target_os = "linux")]
fn end_jobs(home: &Path) {
    let home = [b"HOME=", home.as_os_str().as_encoded_bytes()].concat();
    let ours = |pid: &libc::pid_t| {
        fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|exe| exe == Path::new(BIN))
            && fs::read(format!("/proc/{pid}/environ")).is_ok_and(|env| env.split(|&b| b == 0).any(|var| var == home))
    };
    let left =
        || -> Vec<libc::pid_t> { fs::read_dir("/proc").unwrap().filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok()).filter(ours).collect() };
    for pid in left() {
        // The watchdog of a job goes with its owner.
        if fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|line| line.split(|&b| b == 0).skip(1).take(2).eq([&b"schedule"[..], b"run"])) {
            // SAFETY: asks a borg of this test's own home to stop, no pointers involved.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
    }
    let start = Instant::now();
    while !left().is_empty() && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(not(target_os = "linux"))]
fn end_jobs(_: &Path) {}

/// The memory folder of the queue in the state folder `state`, if there is or was one.
fn memory_folder(state: &Path) -> Option<PathBuf> {
    let state = fs::metadata(state).ok()?;
    let born = state.created().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let name = blake3::Hasher::new().update(&state.dev().to_le_bytes()).update(&state.ino().to_le_bytes()).update(&born.to_le_bytes()).finalize().to_hex();
    Some(PathBuf::from(format!("/dev/shm/borg-{}/{}", state.uid(), &name[..32])))
}

/// The folders where records wait for the disk: beside the queue's, and one in the state folder.
fn shelves(state: &Path) -> Vec<PathBuf> {
    let disk = fs::read_dir(state).into_iter().flatten().flatten().map(|entry| entry.path());
    let disk = disk.filter(|path| path.file_name().unwrap().as_encoded_bytes().starts_with(b"late-"));
    memory_folder(state).map(|folder| PathBuf::from(format!("{}-late", folder.display()))).into_iter().chain(disk).collect()
}

/// The records that are not on the disk yet.
fn waiting(state: &Path) -> Vec<PathBuf> {
    let files = shelves(state).into_iter().flat_map(|shelf| fs::read_dir(shelf).into_iter().flatten().flatten()).map(|entry| entry.path());
    let mut records: Vec<_> = files.filter(|path| path.extension().is_some_and(|end| end == "feedback" || end == "run" || end == "line")).collect();
    records.sort();
    records
}

/// Before `state` goes.
fn forget_memory(state: &Path) {
    if let Some(folder) = memory_folder(state) {
        for folder in shelves(state).iter().chain([&folder]) {
            // A test may have put a file in its place.
            let _ = fs::remove_dir_all(folder).or_else(|_| fs::remove_file(folder));
        }
        // Only if nobody else has a queue there.
        let _ = folder.parent().map(fs::remove_dir);
    }
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
/// Whether a second job may start here. While a Mac says that its memory is short, one runs at a time.
fn side_by_side() -> bool {
    if cfg!(target_os = "linux") {
        return true;
    }
    let level = Command::new("/usr/sbin/sysctl").args(["-n", "kern.memorystatus_vm_pressure_level"]).output().unwrap();
    let normal = level.stdout == b"1\n";
    if !normal {
        eprintln!("not checked: this Mac is short of memory");
    }
    normal
}

fn success(mut c: Command) -> Output {
    let out = c.output().unwrap();
    assert!(out.status.success(), "{c:?}: {out:?}");
    out
}
fn until(why: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out: {why}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn diagnostics_are_read_only_and_bad_flags_do_not_create_state() {
    let b = Boxed::new("syntax");
    let estimate = b.json(&["schedule", "estimate", "--json", "--", "/usr/bin/true"]);
    assert_eq!(estimate["samples"], 0);
    assert_eq!(estimate["policy"], "cold");
    assert_eq!(estimate["expected_ms"], Value::Null);
    let status = b.status();
    assert_eq!(status["waiting"], json!([]));
    assert_eq!(status["running"], json!([]));
    for args in [
        &["run", "--cpu", "0"][..],
        &["run", "--memory-mib", "0"],
        &["status", "--json", "--json"],
        &["run", "--wait-seconds", "-1"],
        &["estimate", "--wait-seconds", "0"],
        &["estimate", "--label", "x"],
        &["run", "--label", "one", "--label", "two"],
        &["run", "--cpu", "1", "--cpu", "2"],
        &["run", "--json"],
        &["run", "--no-borrow", "--no-borrow"],
        &["estimate", "--no-borrow"],
        &["run", "--kind", "gradle"],
        &["run", "--label", "bad\nlabel"],
        &["run", "--label", "\x1b[2J"],
        &["run", "--label", "-bad"],
        &["run", "--label", ""],
        &["run", "--label", &"a".repeat(49)],
    ] {
        let out = b.command(&["schedule"]).args(args).args(["--", "/usr/bin/true"]).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    for args in [&["schedule", "run"][..], &["schedule", "run", "--"], &["schedule", "estimate", "--"], &["schedule", "status", "--json", "--json"]] {
        assert_eq!(b.command(args).output().unwrap().status.code(), Some(2), "{args:?}");
    }
    assert!(!b.path(STATE).exists());
}

#[test]
fn broken_policy_fails_before_creating_a_lock_and_infeasible_never_launches() {
    let b = Boxed::new("broken-policy");
    b.caps(1, 128);
    let args = ["schedule", "run", "--cpu", "2", "--", "/bin/sh", "-c", "touch executed"];
    let estimate = b.json(&["schedule", "estimate", "--cpu", "2", "--json", "--", "/usr/bin/true"]);
    assert_eq!(estimate["feasible"], false);
    fs::write(b.path(FILE), "not json").unwrap();
    let failure = b.command(&args).output().unwrap();
    assert_eq!(failure.status.code(), Some(125));
    assert!(err(&failure).contains("evolution.json"));
    assert!(!b.path(STATE).exists());
    fs::remove_file(b.path(FILE)).unwrap();
    b.caps(1, 128);
    let failure = b.command(&args).output().unwrap();
    assert_eq!(failure.status.code(), Some(125));
    assert!(err(&failure).contains("infeasible"));
    assert!(!b.work().join("executed").exists());
}

#[test]
fn single_lane_admission_serializes_different_stores_and_keeps_a_stable_ticket() {
    let b = Boxed::new("admission");
    b.caps(1, 128);
    let one = b.running("one", Some("same"));
    until("first launched", || b.work().join("one").is_file());
    let two = b.running("two", Some("same"));
    until("waiter visible", || b.rows().len() == 2);
    let status = b.status();
    let (active, waiter) = (&status["running"][0], &status["waiting"][0]);
    assert_ne!(active["ticket"], waiter["ticket"]);
    assert_eq!(active["label"], "same");
    assert_eq!(waiter["label"], "same");
    assert_eq!(active["cpu"], 1);
    assert_eq!(active["cpu_ids"].as_array().unwrap().len(), 1);
    assert_eq!(active["charged"]["memory_mib"], 16);
    let denied = b.command(&["schedule", "run", "--wait-seconds", "0", "--memory-mib", "1", "--", "/bin/sh", "-c", "touch forbidden"]).output().unwrap();
    assert_eq!(denied.status.code(), Some(125));
    assert!(!b.work().join("two").exists() && !b.work().join("forbidden").exists());
    b.release("one", one);
    until("second launched", || b.work().join("two").is_file());
    assert_eq!(b.rows()[0]["ticket"], waiter["ticket"]);
    let expired = b.command(&["schedule", "run", "--wait-seconds", "1", "--", "/bin/sh", "-c", "touch expired"]).output().unwrap();
    assert_eq!(expired.status.code(), Some(125));
    assert!(!b.work().join("expired").exists());
    assert_eq!(b.rows().len(), 1);
    b.release("two", two);
    assert!(b.rows().is_empty());
    assert_eq!(b.path(STATE).metadata().unwrap().mode() & 0o777, 0o700);
    for file in ["queue.json", "queue.json.lock", "history.json", "history.json.lock", "jobs.jsonl", "jobs.jsonl.lock"] {
        assert_eq!(b.state(file).metadata().unwrap().mode() & 0o777, 0o600, "{file}");
    }
}

/// Three independent processes race past a waiter that needs the whole budget. Whoever they are, two
/// get in, the third does not, and nobody else can take the room that then becomes free.
#[test]
fn racing_processes_overtake_a_blocked_waiter_twice_and_never_a_third_time() {
    if !side_by_side() {
        return;
    }
    let b = Boxed::new("overtake");
    b.caps(3, 64);
    let start = |name: &str, memory: &str, wait: &str| {
        let mut c = b.command(&["schedule", "run", "--cpu", "1", "--memory-mib", memory, "--wait-seconds", wait, "--label", name]);
        c.env("OUT", name)
            .args(["--", "/bin/sh", "-c", "echo $BORG_SCHEDULE_TICKET >> $OUT; while [ -e $OUT ] && [ ! -e $OUT.go ]; do sleep 0.02; done"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    };
    let started = |name: &str| b.work().join(name).exists();
    let row = |name: &str| b.rows().into_iter().find(|r| r["label"] == name);
    let passed = || row("wide").unwrap()["bypasses"].as_u64().unwrap();

    let holder = start("holder", "32", "60").spawn().unwrap();
    until("holder to run", || started("holder"));
    let wide = start("wide", "64", "60").spawn().unwrap();
    until("wide job to queue", || row("wide").is_some());
    let racers = ["r1", "r2", "r3"];
    let mut children: Vec<_> = racers.iter().map(|name| (*name, start(name, "16", "60").spawn().unwrap())).collect();
    until("two racers to run and the third to queue", || racers.iter().filter(|r| started(r)).count() == 2 && racers.iter().all(|r| row(r).is_some()));
    assert_eq!(passed(), 2);

    // One racer leaves. Its 16 MiB are free, but the wide job has no pass left to give.
    let first = children.iter().position(|(name, _)| started(name)).unwrap();
    let (name, child) = children.remove(first);
    b.release(name, child);
    let late = start("late", "16", "0").output().unwrap();
    assert_eq!(late.status.code(), Some(125), "{}", err(&late));
    assert!(err(&late).contains("timed out waiting for capacity"), "{}", err(&late));
    assert!(!started("late") && !started("wide"));
    assert_eq!((passed(), racers.iter().filter(|r| started(r)).count()), (2, 2), "a refused attempt neither spends nor starts anything");

    let second = children.iter().position(|(name, _)| started(name)).unwrap();
    let (name, child) = children.remove(second);
    b.release(name, child);
    assert!(!started("wide"));
    b.release("holder", holder);
    until("the overtaken job to run", || started("wide"));
    let (name, child) = children.remove(0);
    assert!(!started(name), "the third racer ran before the job it queued behind");
    b.release("wide", wide);
    until("the third racer to run", || started(name));
    b.release(name, child);
    assert!(b.rows().is_empty());
}

#[test]
fn a_reduced_cap_rejects_an_impossible_waiter_but_keeps_the_running_grant() {
    let b = Boxed::new("reduce-cap");
    b.caps(1, 128);
    let owner = b.running("owner", None);
    until("first launch", || b.work().join("owner").is_file());
    let mut blocked = b
        .command(&["schedule", "run", "--cpu", "1", "--memory-mib", "96", "--wait-seconds", "30", "--", "/bin/sh", "-c", "touch forbidden"])
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    until("queued before lowering cap", || b.rows().len() == 2);
    b.caps(1, 64);
    until("infeasible before the deadline", || blocked.try_wait().unwrap().is_some());
    let out = blocked.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(125));
    assert!(err(&out).contains("infeasible"), "{}", err(&out));
    assert_eq!(b.rows().len(), 1);
    b.release("owner", owner);
    success(b.command(&["schedule", "run", "--wait-seconds", "0", "--", "/usr/bin/true"]));
    assert!(!b.work().join("forbidden").exists());
}

#[test]
fn resize_is_one_absolute_target_and_never_widens_a_fixed_or_static_job() {
    let b = Boxed::new("resize");
    for args in [
        &["1"][..],
        &["0", "--cpu", "1"],
        &["label", "--cpu", "3"],
        &["1", "--cpu", "0"],
        &["J3", "--memory-mib", "0"],
        &["1", "--cpu", "2", "--memory-mib", "4"],
        &["1", "--cpu", "1", "--cpu", "2"],
        &["1", "--cpu", "1", "--json", "--json"],
        &["1", "--cpu", "3", "--", "child"],
        &["1", "--label", "job"],
        &["--memory-mib", "128"],
    ] {
        let out = b.command(&["schedule", "resize"]).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    assert!(!b.path(STATE).exists());
    b.caps(2, 256);
    let job = b.running("static", Some("fixed"));
    until("leader", || b.work().join("static").is_file());
    let status = b.status();
    let running = &status["running"][0];
    let id = running["ticket"].as_u64().unwrap();
    assert_eq!(running["live_cpu"], false);
    let request = |ticket: &str, dim: &str, value: &str| {
        let out = b.command(&["schedule", "resize", ticket, dim, value, "--json"]).output().unwrap();
        assert_eq!(out.status.code(), Some(125), "{out:?}");
        let refusal: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(refusal["result"], "refused");
        refusal["reason"].as_str().unwrap().to_owned()
    };
    let reason = request(&format!("J{id}"), "--cpu", "2");
    assert!(matches!(reason.as_str(), "unsupported" | "fixed"), "{reason}");
    if running["live_memory"] == false {
        assert_eq!(request(&id.to_string(), "--memory-mib", "64"), "unsupported");
    }
    assert_eq!(b.rows()[0]["grant"]["current"], json!({"cpu":1,"memory_mib":16}));
    assert!(b.rows()[0]["pending"].is_null());
    b.release("static", job);
    assert_eq!(request(&id.to_string(), "--cpu", "2"), "missing");
}

#[cfg(target_os = "linux")]
#[test]
fn launch_mask_is_the_reported_reservation_and_host_io_is_not_a_job_sample() {
    let b = Boxed::new("affinity");
    b.caps(1, 128);
    let job = b.running("mask", None);
    until("mask", || b.work().join("mask").is_file());
    let pid = b.rows()[0]["child"]["pid"].as_u64().unwrap();
    let status = b.status();
    let row = &status["running"][0];
    let io = &status["io"];
    assert!(io.get("devices").is_some() && io.get("stall_pct").is_some());
    if b.rows()[0]["leaf"].is_null() {
        assert_eq!(row["io"], json!({"devices":null,"stall_pct":null}));
        assert_eq!(row["control_drift"], false);
    }
    if row["backend"] != "advisory" && row["backend"] != "cgroup" {
        let text = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
        let mask = text.lines().find_map(|l| l.strip_prefix("Cpus_allowed_list:")).unwrap().trim();
        assert_eq!(mask, row["cpu_ids"][0].to_string());
    }
    b.release("mask", job);
}

#[test]
fn a_lock_consumes_the_wait_budget_and_cannot_be_bypassed() {
    let b = Boxed::new("lock");
    b.caps(1, 128);
    success(b.command(&["schedule", "run", "--", "/usr/bin/true"]));
    let lock = fs::File::open(b.state("queue.json.lock")).unwrap();
    lock.lock().unwrap();
    for seconds in ["0", "1"] {
        let start = Instant::now();
        let out = b.command(&["schedule", "run", "--wait-seconds", seconds, "--", "/bin/sh", "-c", "touch unlocked"]).output().unwrap();
        assert_eq!(out.status.code(), Some(125), "{}", err(&out));
        if seconds == "1" {
            assert!(start.elapsed() >= Duration::from_millis(950));
        }
        assert!(!b.work().join("unlocked").exists());
    }
    drop(lock);
    success(b.command(&["schedule", "run", "--wait-seconds", "0", "--", "/usr/bin/true"]));
}

#[test]
fn corrupt_state_fails_closed_but_bad_history_never_changes_the_exit() {
    let b = Boxed::new("corrupt");
    b.caps(1, 128);
    let q = b.state("queue.json");
    let h = b.state("history.json");
    fs::create_dir_all(b.path(STATE)).unwrap();
    fs::write(&q, "malformed").unwrap();
    let out = b.command(&["schedule", "run", "--", "/bin/sh", "-c", "touch unsafe"]).output().unwrap();
    assert_eq!(out.status.code(), Some(125));
    assert!(!b.work().join("unsafe").exists());
    assert_eq!(fs::read_to_string(&q).unwrap(), "malformed");
    fs::remove_file(&q).unwrap();
    fs::write(&h, "unreadable history").unwrap();
    let out = b.command(&["schedule", "run", "--", "/bin/sh", "-c", "exit 41"]).output().unwrap();
    assert_eq!(out.status.code(), Some(41));
    assert!(err(&out).contains("history"));
    assert_eq!(fs::read_to_string(&h).unwrap(), "unreadable history");
    assert!(b.rows().is_empty());
    let mut queue = b.queue();
    queue["next"] = json!(u64::MAX);
    fs::write(&q, queue.to_string()).unwrap();
    assert_eq!(b.command(&["schedule", "run", "--", "/usr/bin/true"]).output().unwrap().status.code(), Some(125));
}

fn git(cwd: &Path, args: &[&str]) {
    let mut c = Command::new("git");
    c.current_dir(cwd)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=Test", "-c", "user.email=a@b.test"])
        .args(args);
    success(c);
}

#[test]
fn a_worktree_shares_exact_relative_argv_but_clones_directories_and_args_are_cold() {
    let b = Boxed::new("profiles");
    b.caps(1, 128);
    git(&b.work(), &["init", "-q"]);
    git(&b.work(), &["commit", "-qm", "base", "--allow-empty"]);
    git(&b.work(), &["worktree", "add", "--detach", "../linked"]);
    git(&b.work(), &["clone", "-q", ".", "../clone"]);
    for dir in ["work/sub", "linked/sub", "clone/sub", "outside", "broken"] {
        fs::create_dir_all(b.path(dir)).unwrap();
    }
    fs::write(b.path("broken/.git"), "not a gitdir").unwrap();
    symlink(b.path("linked/sub"), b.path("alias")).unwrap();
    let samples = |dir: &str, extra: &[&str]| {
        let out = b.command(&["schedule", "estimate", "--json", "--", "/usr/bin/true"]).args(extra).current_dir(b.path(dir)).output().unwrap();
        assert!(out.status.success(), "{}", err(&out));
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["samples"].as_u64().unwrap()
    };
    for (i, (dir, label)) in [("work/sub", "private-label"), ("linked/sub", "b")].iter().enumerate() {
        let mut cmd = b.command(&["schedule", "run", "--label", label, "--", "/usr/bin/true"]);
        cmd.current_dir(b.path(dir));
        success(cmd);
        assert_eq!(samples("alias", &[]), (i + 1) as u64);
        assert_eq!(samples("work/sub", &[]), (i + 1) as u64);
    }
    for dir in ["work", "linked", "clone/sub", "outside", "broken"] {
        assert_eq!(samples(dir, &[]), 0, "{dir}");
    }
    assert_eq!(samples("work/sub", &["--help"]), 0);
    // macOS refuses a file name that is not UTF-8.
    let name = if cfg!(target_os = "linux") { vec![0xfd, b'G'] } else { b"raw".to_vec() };
    let raw = b.0.join(OsString::from_vec(name));
    fs::create_dir(&raw).unwrap();
    git(&raw, &["init", "-q"]);
    git(&raw, &["commit", "-qm", "base", "--allow-empty"]);
    git(&raw, &["worktree", "add", "--detach", "../raw-linked"]);
    let mut run = b.command(&["schedule", "run", "--", "/usr/bin/true"]);
    run.current_dir(&raw);
    success(run);
    assert_eq!(samples("raw-linked", &[]), 1);
    let binary = OsString::from_vec(vec![0xff, b'X']);
    let mut cmd = b.command(&["schedule", "run", "--", "/usr/bin/true"]);
    cmd.arg(&binary).current_dir(b.path("outside"));
    success(cmd);
    assert_eq!(samples("outside", &["�X"]), 0);
    assert_eq!(samples("broken", &[]), 0);
    let files = ["history.json", "queue.json"].map(|file| (file, fs::read_to_string(b.state(file)).unwrap()));
    for (file, raw) in files.into_iter().chain([("queue", b.queue().to_string())]) {
        for word in ["private-label", "/usr/bin/true", "--help", b.0.to_str().unwrap(), "other-store"] {
            assert!(!raw.contains(word), "{file} leaks {word}");
        }
    }
}
