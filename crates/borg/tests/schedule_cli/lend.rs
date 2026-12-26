//! A job on CPUs that another one has reserved and leaves idle, with real processes and a real scope. Whether the machine
//! ever has idle CPUs is not ours to say: a test that found none says so and checks nothing.

use super::*;

/// How long a test looks for idle CPUs. One look needs three seconds of them.
const IDLE_WAIT: Duration = Duration::from_secs(60);

/// Says which CPUs it was told, may use, and how the group beside its own is weighed, before and after its share.
const JOB: &str = r#"scope=/sys/fs/cgroup$(dirname "$(cut -d: -f3 /proc/self/cgroup)")
look() { echo "$BORG_SCHEDULE_CPU $(cat "$scope/cpu.idle") $(grep Cpus_allowed_list /proc/self/status | cut -f2)" >"$1"; }
echo "$scope" >scope; look first; touch borrowing
while [ -e borrowing ] && [ ! -e again ]; do sleep 0.02; done; look second
while [ -e borrowing ] && [ ! -e end ]; do sleep 0.02; done; sleep 600 & echo $! >left; exit 3"#;

struct Lending {
    b: Boxed,
    all: u32,
    owner: Option<Child>,
}

impl Lending {
    /// An owner that holds all CPUs that can be reserved and sleeps.
    fn new(name: &str) -> Option<Self> {
        Self::owning(name, None)
    }

    /// The same with an owner of `cpu` CPUs.
    fn owning(name: &str, cpu: Option<u32>) -> Option<Self> {
        let all = u32::try_from(std::thread::available_parallelism().unwrap().get()).unwrap() - 1;
        if all < 3 {
            eprintln!("not checked: lending needs four CPUs");
            return None;
        }
        let b = Boxed::new(name);
        b.caps(all, 512);
        // The first job of a home finds no queue in memory yet.
        success(b.command(&["schedule", "run", "--cpu", "1", "--memory-mib", "16", "--", "/bin/true"]));
        let mut owner = b.command(&["schedule", "run", "--cpu", &cpu.unwrap_or(all).to_string(), "--memory-mib", "16", "--", "/bin/sh", "-c"]);
        owner.arg("touch owns; while [ -e owns ]; do sleep 0.02; done").stderr(Stdio::null());
        let owner = Some(owner.spawn().unwrap());
        until("the owner", || b.work().join("owns").exists());
        Some(Self { b, all, owner })
    }

    fn job(&self, more: &[&str], script: &str) -> Command {
        self.sized(2, more, script)
    }

    fn sized(&self, cpu: u32, more: &[&str], script: &str) -> Command {
        let mut job = self.b.command(&["schedule", "run", "--cpu", &cpu.to_string(), "--memory-mib", "16"]);
        for name in ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"] {
            if let Some(value) = std::env::var_os(name) {
                job.env(name, value);
            }
        }
        job.args(more).args(["--", "/bin/sh", "-c", script]).stdout(Stdio::null()).stderr(Stdio::piped());
        job
    }

    /// Starts a job and waits until it borrows. None if it does not.
    fn borrower(&self) -> Option<Child> {
        self.borrowing(&mut self.job(&[], JOB))
    }

    fn borrowing(&self, job: &mut Command) -> Option<Child> {
        let mut job = job.spawn().unwrap();
        let start = Instant::now();
        while !self.b.work().join("borrowing").exists() {
            if start.elapsed() > IDLE_WAIT {
                eprintln!("not checked: no CPU was idle for long enough, or no service manager made a scope");
                // SAFETY: asks this test's own child to stop, which was not waited for.
                unsafe { libc::kill(job.id().cast_signed(), libc::SIGTERM) };
                job.wait().unwrap();
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // The command runs before its row says so.
        until("the row", || self.b.rows().iter().any(|row| row["lend"] == "borrows" && row["phase"] == "running"));
        Some(job)
    }

    fn said(&self, file: &str) -> Vec<String> {
        fs::read_to_string(self.b.work().join(file)).unwrap().split_whitespace().map(str::to_owned).collect()
    }

    fn scope(&self) -> PathBuf {
        PathBuf::from(self.said("scope").remove(0))
    }

    fn touch(&self, file: &str) {
        fs::write(self.b.work().join(file), "").unwrap();
    }

    fn owner_ends(&mut self) {
        fs::remove_file(self.b.work().join("owns")).unwrap();
        assert!(self.owner.take().unwrap().wait().unwrap().success());
    }

    /// Nothing of the job is left: not what its command started, and not its scope.
    fn nothing_left(&self) {
        let left = self.said("left").remove(0);
        assert!(!Path::new("/proc").join(left).exists());
        until("the scope is gone", || !self.scope().exists());
    }

    fn last_line(&self) -> Value {
        serde_json::from_str(fs::read_to_string(self.b.state("jobs.jsonl")).unwrap().lines().last().unwrap()).unwrap()
    }
}

impl Drop for Lending {
    fn drop(&mut self) {
        // What waits for these files ends.
        let _ = fs::remove_file(self.b.work().join("owns"));
        let _ = fs::remove_file(self.b.work().join("borrowing"));
        if let Some(mut owner) = self.owner.take() {
            let _ = owner.wait();
        }
    }
}

fn cpus(list: &str) -> usize {
    let one = |part: &str| {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        to.parse::<usize>().unwrap() - from.parse::<usize>().unwrap() + 1
    };
    list.split(',').map(one).sum()
}

#[test]
fn a_job_starts_on_idle_cpus_of_others_and_gets_its_own_before_a_later_one() {
    let Some(mut t) = Lending::new("lend") else { return };
    let Some(job) = t.borrower() else { return };
    let first = t.said("first");
    assert_eq!((first[0].as_str(), first[1].as_str()), ("2", "1"), "it is told what it asked for, and gives way");
    assert!(cpus(&first[2]) > 2, "{first:?}");
    let status = t.b.status();
    let of = |status: &Value, borrows: bool| status["running"].as_array().unwrap().iter().find(|job| job["borrows"] == borrows).cloned().unwrap();
    assert_eq!((&status["reserved"]["cpu"], &status["lent"]), (&json!(t.all), &json!(2)));
    let borrower = of(&status, true);
    assert_eq!((&borrower["cpu"], &borrower["charged"], &borrower["cpu_ids"]), (&json!(2), &json!({"cpu":0, "memory_mib":16}), &json!([])));
    assert_eq!(borrower["asked"], json!({"cpu":2, "memory_mib":16}));
    let text = String::from_utf8(success(t.b.command(&["schedule", "status"])).stdout).unwrap();
    assert!(text.contains("\nlent: 2 CPU ") && text.contains(" borrows "), "{text}");
    let top = String::from_utf8(success(t.b.command(&["top", "--once"])).stdout).unwrap();
    assert!(top.contains(&format!("{0} of {0} reserved · 2 lent", t.all)) && top.contains(" borrows "), "{top}");
    // Its share is its own at once, and it cannot be changed.
    let resize = t.b.command(&["schedule", "resize", &borrower["ticket"].to_string(), "--cpu", "1", "--json"]).output().unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&resize.stdout).unwrap()["reason"], "unsupported");

    // Everything that can be reserved, behind the borrower in the line.
    let later = t.b.command(&["schedule", "run", "--cpu", &t.all.to_string(), "--memory-mib", "16", "--no-borrow", "--", "/bin/sh", "-c", "touch later"]);
    let mut later = { later }.stderr(Stdio::null()).spawn().unwrap();
    until("the later one waits", || t.b.rows().len() == 3);
    t.owner_ends();
    until("a share of its own", || t.b.status()["running"].as_array().unwrap().iter().any(|job| job["backend"] == "affinity"));
    let status = t.b.status();
    let own = of(&status, false);
    assert_eq!((&own["charged"]["cpu"], &status["reserved"]["cpu"], &status["lent"]), (&json!(2), &json!(2), &json!(0)));
    assert_eq!(own["cpu_ids"].as_array().unwrap().len(), 2);
    assert!(!t.b.work().join("later").exists());
    t.touch("again");
    until("the second look", || t.b.work().join("second").exists() && t.said("second").len() == 3);
    let second = t.said("second");
    assert_eq!((second[1].as_str(), cpus(&second[2])), ("0", 2), "{second:?}");
    t.touch("end");
    let out = job.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", err(&out));
    assert!(err(&out).contains(" borrows 2 CPU ") && err(&out).contains(" has a share of its own now: 2 CPU"), "{}", err(&out));
    assert!(later.wait().unwrap().success());
    t.nothing_left();
}

#[test]
fn a_borrower_that_never_gets_a_share_ends_like_any_job_and_teaches_nothing() {
    let Some(t) = Lending::new("lend-end") else { return };
    let Some(job) = t.borrower() else { return };
    let history = |t: &Lending| serde_json::from_slice::<Value>(&fs::read(t.b.state("history.json")).unwrap()).unwrap();
    let before = history(&t);
    t.touch("again");
    t.touch("end");
    let out = job.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", err(&out));
    t.nothing_left();
    let line = t.last_line();
    let ran = line["ended_ms"].as_u64().unwrap() - line["started_ms"].as_u64().unwrap();
    assert!(line["borrowed_ms"].as_u64().is_some_and(|ms| ms <= ran + 1000), "{line}");
    assert_eq!((&line["asked"]["cpu"], &line["share"]["cpu"]), (&json!(2), &json!(2)), "{line}");
    assert_eq!(history(&t), before, "how long it took is no measure for a run with a share");
    let usage: Value = serde_json::from_slice(&fs::read(t.b.state("usage.json")).unwrap()).unwrap();
    let runs: Vec<_> =
        usage["keys"].as_object().unwrap().values().flat_map(|key| key["runs"].as_array().unwrap()).filter(|run| run["borrowed"] == true).collect();
    assert!(!runs.is_empty(), "{usage}");
}

#[test]
fn stopping_borg_ends_a_borrower_and_its_scope() {
    let Some(t) = Lending::new("lend-stop") else { return };
    let Some(job) = t.borrower() else { return };
    // SAFETY: asks this test's own child to stop, which was not waited for.
    unsafe { libc::kill(job.id().cast_signed(), libc::SIGTERM) };
    let out = job.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(143), "{}", err(&out));
    until("the scope is gone", || !t.scope().exists());
    until("its row is gone", || t.b.rows().len() == 1);
}

#[test]
fn a_job_that_must_not_borrow_waits_while_a_later_one_does() {
    let Some(mut t) = Lending::new("lend-not") else { return };
    let first = t.job(&["--no-borrow"], "touch alone").spawn().unwrap();
    until("the first one waits", || t.b.rows().len() == 2);
    let Some(job) = t.borrower() else {
        t.owner_ends();
        first.wait_with_output().unwrap();
        return;
    };
    assert!(!t.b.work().join("alone").exists());
    assert_eq!(t.b.status()["waiting"].as_array().unwrap().len(), 1);
    t.touch("again");
    t.touch("end");
    assert_eq!(job.wait_with_output().unwrap().status.code(), Some(3));
    t.owner_ends();
    let out = first.wait_with_output().unwrap();
    assert!(out.status.success() && !err(&out).contains("borrow"), "{}", err(&out));
}

/// It is on for everybody. The variable switches it off for whatever it reaches, the option for one job, and neither
/// needs the other.
#[test]
fn a_job_may_borrow_unless_the_variable_or_its_option_says_no() {
    let Some(t) = Lending::new("lend-off") else { return };
    let mut possible = true;
    for (value, more, may) in
        [(Some("on"), None, true), (None, None, true), (Some("off"), None, false), (None, Some("--no-borrow"), false), (Some("on"), Some("--no-borrow"), false)]
    {
        let case = format!("{value:?} {more:?}");
        // One look takes three seconds of idle CPUs: only a job that must not borrow is given time for it.
        let mut args = vec!["--wait-seconds", if may { "2" } else { "6" }];
        args.extend(more);
        let mut job = t.job(&args, "touch ran");
        if let Some(value) = value {
            job.env("BORG_LEND", value);
        }
        let job = job.spawn().unwrap();
        until("its row", || t.b.rows().len() == 2);
        let lend = t.b.rows()[1].get("lend").cloned();
        if value == Some("on") && may && lend.is_none() {
            eprintln!("not checked: whether a job may borrow, as none may here, like over ssh or in a container");
            possible = false;
        }
        assert_eq!(lend, (may && possible).then(|| Value::from("may")), "{case}");
        let out = job.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(125), "{case}: {}", err(&out));
        assert!(!t.b.work().join("ran").exists() && !err(&out).contains("borrow"), "{case}: {}", err(&out));
    }
}

/// As in a container or over ssh without a user session.
#[test]
fn without_a_service_manager_a_job_waits_as_it_always_did() {
    let Some(t) = Lending::new("lend-none") else { return };
    let mut job = t.job(&["--wait-seconds", "6"], "touch ran");
    let out = job.env_remove("DBUS_SESSION_BUS_ADDRESS").env("XDG_RUNTIME_DIR", t.b.path("none")).output().unwrap();
    assert_eq!(out.status.code(), Some(125), "{}", err(&out));
    assert!(!t.b.work().join("ran").exists());
    assert!(!err(&out).contains("borrow") && !err(&out).contains("scope"), "{}", err(&out));
}

impl Lending {
    /// A `busctl` that makes the scope and then takes the right to write `file` in it from its owner.
    fn without(&self, file: &str) -> String {
        let bin = self.b.path("bin");
        fs::create_dir_all(&bin).unwrap();
        let script = format!(
            r#"#!/bin/sh
/usr/bin/busctl "$@" || exit
for arg; do case $arg in *.scope) scope=/sys/fs/cgroup/user.slice/user-$(id -u).slice/user@$(id -u).service/$arg;; esac; done
until [ -e "$scope/{file}" ]; do sleep 0.01; done
chmod a-w "$scope/{file}"; echo "$scope" >{0}/new; mv {0}/new {0}/made"#,
            self.b.work().display()
        );
        fs::write(bin.join("busctl"), script).unwrap();
        fs::set_permissions(bin.join("busctl"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        format!("{}:/usr/bin:/bin", bin.display())
    }

    /// Whether the scope was made.
    fn made(&self) -> bool {
        let start = Instant::now();
        while !self.b.work().join("made").exists() {
            if start.elapsed() > IDLE_WAIT {
                eprintln!("not checked: no CPU was idle for long enough, or no service manager made a scope");
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }
}

#[test]
fn a_job_that_cannot_enter_its_scope_has_not_started_and_keeps_its_place_in_line() {
    let Some(mut t) = Lending::new("lend-shut") else { return };
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        return eprintln!("not checked: root may write anything");
    }
    let job = t.job(&[], "echo ran >>ran; sleep 1").env("PATH", t.without("cgroup.procs")).spawn().unwrap();
    // One that came later and needs everything.
    until("the first one waits", || t.b.rows().len() == 2);
    let later = t.sized(t.all, &["--no-borrow"], "echo later >>ran").spawn().unwrap();
    let made = t.made();
    if made {
        until("it waits again", || t.b.rows().iter().any(|row| row["phase"] == "waiting" && row["ticket"] == 3 && row.get("lend").is_none()));
        assert!(!t.b.work().join("ran").exists());
        until("the scope is gone", || {
            let made = fs::read_to_string(t.b.work().join("made")).unwrap();
            !Path::new(made.trim()).exists()
        });
    }
    t.owner_ends();
    let out = job.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", err(&out));
    let later = later.wait_with_output().unwrap();
    assert!(later.status.success() && !err(&later).contains("was lost"), "{}", err(&later));
    assert_eq!(fs::read_to_string(t.b.work().join("ran")).unwrap(), "ran\nlater\n");
    if !made {
        return;
    }
    assert!(err(&out).contains("; it waits for a share") && err(&out).matches(" queued ").count() == 1, "{}", err(&out));
    let lines = fs::read_to_string(t.b.state("jobs.jsonl")).unwrap();
    let line: Value = lines.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).find(|line| line["ticket"] == 3).unwrap();
    assert!(line["released_ms"].as_u64() >= line["ended_ms"].as_u64(), "{line}");
    assert_eq!((&line["outcome"], &line["share"]["cpu"]), (&json!("finished"), &json!(2)), "{line}");
    assert!(line.get("borrowed_ms").is_none(), "{line}");
}

/// What it was given for the loan is not what it got.
#[test]
fn a_job_that_waits_again_after_a_failed_loan_can_still_time_out() {
    let Some(t) = Lending::new("lend-late") else { return };
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        return eprintln!("not checked: root may write anything");
    }
    let out = t.job(&["--wait-seconds", "20"], "touch ran").env("PATH", t.without("cgroup.procs")).output().unwrap();
    assert_eq!(out.status.code(), Some(125), "{}", err(&out));
    let line = t.last_line();
    assert_eq!(line["outcome"], "timed_out", "{line} {}", err(&out));
    assert!(["share", "largest", "started_ms", "released_ms"].iter().all(|name| line.get(name).is_none()), "{line}");
    if !err(&out).contains("; it waits for a share") {
        eprintln!("not checked: no CPU was idle for long enough, or no service manager made a scope");
    }
}

/// `systemd-run` for a job whose group can have none below it, so that nobody can tell where it runs, as for one of a
/// login that is not below the user's service manager.
fn hidden(job: &Command) -> Command {
    let mut run = Command::new("/usr/bin/systemd-run");
    run.args(["--user", "--scope", "--quiet", "--collect", "--", "/bin/sh", "-c"]);
    run.arg(r#"echo 0 >"/sys/fs/cgroup$(cut -d: -f3 /proc/self/cgroup)/cgroup.max.descendants" && exec "$0" "$@""#);
    run.arg(job.get_program()).args(job.get_args()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    if let Some(dir) = job.get_current_dir() {
        run.current_dir(dir);
    }
    run.env_clear().envs(job.get_envs().filter_map(|(name, value)| Some((name, value?))));
    run
}

/// The first four CPUs this test may use, or None if there are no more than these.
fn four_of_more() -> Option<Vec<u64>> {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let list = status.lines().find_map(|line| line.strip_prefix("Cpus_allowed_list:")).unwrap().trim();
    let range = |part: &str| {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        from.parse::<u64>().unwrap()..=to.parse().unwrap()
    };
    let cpus = list.split(',').flat_map(range).collect::<Vec<_>>();
    (cpus.len() > 4).then(|| cpus[..4].to_vec())
}

#[test]
fn a_borrower_stands_still_while_a_job_it_cannot_give_way_to_has_all_its_cpus() {
    let Some(four) = four_of_more() else { return eprintln!("not checked: it needs five CPUs") };
    let Some(mut t) = Lending::owning("lend-still", Some(2)) else { return };
    // With four CPUs the borrower can reserve three, of which the owner leaves it one.
    success(t.b.command(&["evolution", "--max-cpu", "auto", "--apply"]));
    // First in line, and it must not borrow itself.
    let first = t.sized(t.all, &["--no-borrow"], "touch wide; while [ -e wide ]; do sleep 0.02; done");
    let first = hidden(&first).spawn().unwrap();
    until("the first one waits", || t.b.rows().len() == 2);
    let narrow = t.job(&[], JOB);
    let mut job = Command::new("/usr/bin/taskset");
    job.args(["-c", &four.iter().map(u64::to_string).collect::<Vec<_>>().join(",")]);
    job.arg(narrow.get_program()).args(narrow.get_args()).current_dir(t.b.work());
    job.env_clear().envs(narrow.get_envs().filter_map(|(name, value)| Some((name, value?))));
    let job = t.borrowing(job.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()));
    let most = || fs::read_to_string(t.scope().join("cpu.max")).unwrap_or_default().trim().to_owned();
    assert!(job.is_none() || most() == "max 100000");
    fs::remove_file(t.b.work().join("owns")).unwrap();
    until("the wide one", || t.b.work().join("wide").exists());
    if job.is_some() {
        let has_all = |row: &Value| four.iter().all(|cpu| row["grant"]["cpu_ids"].as_array().unwrap().contains(&json!(cpu)));
        if t.b.rows().iter().any(|row| row["ticket"] == 3 && row["leaf"].is_null() && has_all(row)) {
            until("it stands still", || most() == "1000 100000");
        } else {
            eprintln!("not checked: the wide job leaves it a CPU, or has a group of its own");
        }
    }
    fs::remove_file(t.b.work().join("wide")).unwrap();
    let out = first.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", err(&out));
    let Some(job) = job else { return };
    until("a share of its own", || t.b.rows().iter().any(|row| row["ticket"] == 4 && row.get("lend").is_none()));
    until("it runs again", || most() == "max 100000");
    t.touch("again");
    t.touch("end");
    let out = job.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", err(&out));
    assert!(!err(&out).contains("control unconfirmed"), "{}", err(&out));
    assert!(t.owner.take().unwrap().wait().unwrap().success());
    t.nothing_left();
}

/// The limit for jobs was lowered below what the borrower asked for.
#[test]
fn a_borrower_that_no_longer_fits_the_machine_holds_up_nobody() {
    let Some(mut t) = Lending::new("lend-never") else { return };
    let Some(job) = t.borrower() else { return };
    t.b.caps(1, 512);
    t.owner_ends();
    until("it leaves the line", || t.b.rows()[0]["lend"] == "stays");
    // Two could pass it anyway.
    for _ in 0..3 {
        success(t.b.command(&["schedule", "run", "--cpu", "1", "--memory-mib", "16", "--wait-seconds", "0", "--", "/bin/true"]));
    }
    t.touch("again");
    t.touch("end");
    let out = job.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", err(&out));
    assert!(err(&out).contains("infeasible: 2 CPU requested, capacity 1 CPU"), "{}", err(&out));
    t.nothing_left();
}

#[test]
fn a_borrower_that_cannot_take_its_share_gives_it_back_and_holds_up_nobody() {
    let Some(mut t) = Lending::new("lend-stays") else { return };
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        return eprintln!("not checked: root may write anything");
    }
    let job = t.job(&[], JOB).env("PATH", t.without("cpu.idle")).spawn().unwrap();
    if !t.made() {
        t.owner_ends();
        until("it runs", || t.b.work().join("borrowing").exists());
        t.touch("again");
        t.touch("end");
        job.wait_with_output().unwrap();
        return;
    }
    until("it borrows", || t.b.rows().iter().any(|row| row["lend"] == "borrows" && row["phase"] == "running"));
    t.owner_ends();
    until("it leaves the line", || t.b.rows()[0]["lend"] == "stays");
    let status = t.b.status();
    assert_eq!((&status["reserved"]["cpu"], &status["lent"], &status["running"][0]["borrows"]), (&json!(0), &json!(2), &json!(true)));
    // All CPUs are for whoever comes now.
    let mut next = t.b.command(&["schedule", "run", "--cpu", &t.all.to_string(), "--memory-mib", "16", "--wait-seconds", "0"]);
    next.args(["--", "/bin/true"]);
    success(next);
    t.touch("again");
    until("the second look", || t.b.work().join("second").exists() && t.said("second").len() == 3);
    let (first, second) = (t.said("first"), t.said("second"));
    assert_eq!(first, second, "as before: behind everybody, on every CPU");
    t.touch("end");
    let out = job.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", err(&out));
    assert!(err(&out).contains("could not take a share of its own"), "{}", err(&out));
    t.nothing_left();
}
