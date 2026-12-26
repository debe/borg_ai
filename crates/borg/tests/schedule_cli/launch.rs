//! Real scheduler owners contend and die independently. Child stdin is also their release barrier.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, PipeWriter, Write as _};
use std::os::fd::FromRawFd as _;
use std::os::unix::ffi::OsStringExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

const BORG: &str = env!("CARGO_BIN_EXE_borg");
/// Guard against a hang, not a speed claim: every step syncs, and a build may still be writing back.
const LIMIT: Duration = Duration::from_secs(30);

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let mut path = std::env::temp_dir().join("borg-schedule-XXXXXX").into_os_string().into_vec();
        path.push(0);
        // SAFETY: mkdtemp receives a writable NUL-terminated template and only changes its suffix.
        assert!(!unsafe { libc::mkdtemp(path.as_mut_ptr().cast()) }.is_null());
        path.pop();
        let home = Self(PathBuf::from(OsString::from_vec(path)));
        let out = home.command().args(["evolution", "--features", "none", "--max-cpu", "1", "--max-memory-mib", "512", "--apply"]).output().unwrap();
        code(&out, 0);
        home
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(BORG);
        cmd.env_clear().env("HOME", &self.0).env("BORG_UPDATE_CHECK", "off").env("PATH", "/usr/bin:/bin").current_dir(&self.0).stdin(Stdio::null());
        cmd
    }

    fn run(&self, label: &str, flags: &[&str]) -> Command {
        let mut cmd = self.command();
        cmd.args(["schedule", "run", "--label", label, "--cpu", "1", "--memory-mib", "32"])
            .args(flags)
            .arg("--")
            .env("BORG_HOME", self.path(&format!("store-{label}")));
        cmd
    }

    fn shell(&self, label: &str, flags: &[&str], script: &str) -> Command {
        let mut cmd = self.run(label, flags);
        cmd.args(["/bin/sh", "-c", script]);
        cmd
    }

    fn job(&self, name: &str, mut cmd: Command) -> Job {
        let (reader, writer) = io::pipe().unwrap();
        self.spawn(name, cmd.stdin(reader), Some(writer))
    }

    fn spawn(&self, name: &str, cmd: &mut Command, input: Option<PipeWriter>) -> Job {
        let stdout = self.path(&format!("{name}.stdout"));
        let stderr = self.path(&format!("{name}.stderr"));
        let child = cmd.stdout(File::create(&stdout).unwrap()).stderr(File::create(&stderr).unwrap()).spawn().unwrap();
        Job { child, input, stdout, stderr, reaped: false }
    }

    fn status(&self) -> Value {
        let out = self.command().args(["schedule", "status", "--json"]).output().unwrap();
        code(&out, 0);
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn pid(&self, marker: &str) -> u32 {
        let path = self.path(marker);
        until(marker, || fs::read_to_string(&path).ok()?.trim().parse().ok())
    }

    fn free(&self) {
        let status = self.status();
        assert_eq!(status["waiting"], serde_json::json!([]));
        assert_eq!(status["running"], serde_json::json!([]));
        let mut cmd = self.run("probe", &["--wait-seconds", "0"]);
        cmd.arg("/usr/bin/true");
        self.job("probe", cmd).exit(0);
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        super::end_jobs(&self.0);
        super::forget_memory(&self.path(".local/state/borg/schedule"));
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Job {
    child: Child,
    input: Option<PipeWriter>,
    stdout: PathBuf,
    stderr: PathBuf,
    reaped: bool,
}

impl Job {
    fn release(&mut self) {
        drop(self.input.take());
    }

    fn signal(&self, signal: libc::c_int) {
        assert!(!self.reaped);
        // SAFETY: only signal our own spawned, still-unreaped child; not a PID from fixture output.
        let result = unsafe { libc::kill(libc::pid_t::try_from(self.child.id()).unwrap(), signal) };
        assert!(result == 0, "signal failed: {}", io::Error::last_os_error());
    }

    fn collect(&mut self) -> Output {
        let status = until("schedule owner exit", || self.child.try_wait().unwrap());
        self.reaped = true;
        Output { status, stdout: fs::read(&self.stdout).unwrap(), stderr: fs::read(&self.stderr).unwrap() }
    }

    fn exit(&mut self, expected: i32) -> Output {
        let output = self.collect();
        code(&output, expected);
        output
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.release();
        if !self.reaped {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn code(out: &Output, expected: i32) {
    assert_eq!(out.status.code(), Some(expected), "{out:?}");
}

fn until<T>(event: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < deadline, "did not observe {event}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn contains(status: &Value, section: &str, label: &str) -> bool {
    status[section].as_array().unwrap().iter().any(|row| row["label"] == label)
}

#[test]
fn independent_owners_serialize_exactly_once_and_wait_failure_never_launches() {
    let home = Home::new();
    let start = "printf '%s\n' \"$0\" >>launches; printf '%s\n' \"$$\" >\"$0.started\"; IFS= read -r line; exit 0";
    let mut first = home.shell("first", &[], start);
    first.arg("first");
    let mut first = home.job("first", first);
    home.pid("first.started");
    let mut second = home.shell("second", &[], start);
    second.arg("second");
    let mut second = home.job("second", second);
    until("second queued behind first", || {
        let status = home.status();
        (contains(&status, "running", "first") && contains(&status, "waiting", "second")).then_some(())
    });
    for (name, wait) in [("immediate", "0"), ("timeout", "1")] {
        home.job(name, home.shell(name, &["--wait-seconds", wait], "touch unexpected-launch")).exit(125);
    }
    assert!(!home.path("unexpected-launch").exists());
    assert_eq!(fs::read_to_string(home.path("launches")).unwrap(), "first\n");
    first.release();
    first.exit(0);
    home.pid("second.started");
    second.release();
    second.exit(0);
    assert_eq!(fs::read_to_string(home.path("launches")).unwrap(), "first\nsecond\n");
    home.free();
}

// Two independent pipe readers keep the tree alive without consuming CPU or leaving a sleep
// process behind. The leader exits on TERM, the second shell deliberately ignores it.
const TREE: &str = r#"
    trap 'exit 43' TERM
    exec 3<&0
    /bin/sh -c 'trap "" TERM; printf "%s\n" "$$" >descendant; IFS= read -r line; :' <&3 &
    printf '%s\n' "$$" >leader
    if [ "$0" = drain ]; then exit 37; fi
    wait "$!"
"#;

#[cfg(target_os = "linux")]
fn live(pid: u32) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
    !matches!(stat.rsplit_once(") ").map(|(_, fields)| &fields[..1]), Some("Z" | "X"))
}

#[cfg(target_os = "macos")]
fn live(pid: u32) -> bool {
    // SAFETY: all-zero is valid for this C struct.
    let mut state: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(size_of_val(&state)).unwrap();
    // SAFETY: output struct is sized exactly for PROC_PIDTBSDINFO with arg 0 (live only).
    unsafe { libc::proc_pidinfo(libc::c_int::try_from(pid).unwrap(), libc::PROC_PIDTBSDINFO, 0, (&raw mut state).cast(), size) == size }
}

/// Nobody releases the descendant, and it ignores the request to end.
#[test]
fn a_descendant_holds_the_share_after_the_leader_only_until_it_is_ended() {
    let home = Home::new();
    let mut cmd = home.shell("drain", &[], TREE);
    cmd.arg("drain");
    let mut owner = home.job("drain", cmd);
    let leader = home.pid("leader");
    let descendant = home.pid("descendant");
    until("leader gone with descendant still blocked", || (!live(leader) && live(descendant)).then_some(()));
    home.job("contender", home.shell("contender", &["--wait-seconds", "0"], "touch overlapped")).exit(125);
    assert!(!home.path("overlapped").exists());
    let output = owner.exit(37);
    assert!(String::from_utf8_lossy(&output.stderr).contains("stopping the processes it left behind"), "{output:?}");
    assert!(!live(descendant));
    home.free();
}

/// A worker in a session of its own, and one in the command's group. Each notes every request to end and
/// then goes, so a worker that was not asked would be killed without a note.
#[cfg(target_os = "linux")]
#[test]
fn a_worker_in_another_session_is_asked_to_end_before_it_is_killed() {
    let script = r#"
        exec 3<&0
        worker='trap "echo asked >>$0.asked" TERM; echo "$$" >"$0"; IFS= read -r line; sleep 0.2; echo left >>"$0.asked"'
        setsid /bin/sh -c "$worker" detached <&3 &
        /bin/sh -c "$worker" grouped <&3 &
        while [ ! -s detached ] || [ ! -s grouped ]; do sleep 0.01; done
        trap 'exit 43' TERM
        echo "$$" >leader
        if [ "$0" = leave ]; then exit 37; fi
        wait
    "#;
    for (name, expected) in [("leave", 37), ("stop", 43)] {
        let home = Home::new();
        let mut cmd = home.shell(name, &[], script);
        cmd.arg(name);
        let mut owner = home.job(name, cmd);
        home.pid("leader");
        let worker = home.pid("detached");
        let of = |pid: &str| fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap_or_default();
        if of(&worker.to_string()) == of("self") {
            eprintln!("not checked: jobs have no cgroup of their own here, so such a worker holds no share");
            return;
        }
        if name == "stop" {
            owner.signal(libc::SIGTERM);
        }
        owner.exit(expected);
        for worker in ["grouped.asked", "detached.asked"] {
            assert_eq!(fs::read_to_string(home.path(worker)).unwrap_or_default(), "asked\nleft\n", "{name}: {worker}");
        }
        home.free();
    }
}

#[test]
fn term_forwarding_escalates_to_the_descendant_after_leader_exits() {
    let home = Home::new();
    let mut owner = home.job("tree", home.shell("tree", &[], TREE));
    home.pid("leader");
    let descendant = home.pid("descendant");
    owner.signal(libc::SIGTERM);
    // Don't release stdin: only forwarded TERM can produce the leader's 43, and only the later
    // group kill can make the TERM-ignoring descendant stop before the base grant is released.
    owner.exit(43);
    assert!(!live(descendant), "descendant survived TERM and the escalation");
    home.free();
}

#[test]
fn watchdog_reclaims_group_and_next_owner_prunes_the_dead_lease() {
    use std::os::unix::process::ExitStatusExt as _;
    let home = Home::new();
    let mut owner = home.job("tree", home.shell("tree", &[], TREE));
    let leader = home.pid("leader");
    let descendant = home.pid("descendant");
    owner.signal(libc::SIGKILL);
    assert_eq!(owner.collect().status.signal(), Some(libc::SIGKILL));
    until("watchdog killed leader and descendant without stdin release", || (!live(leader) && !live(descendant)).then_some(()));
    home.free();
}

#[cfg(target_os = "linux")]
fn private_origin() -> PathBuf {
    let text = fs::read_to_string("/proc/self/cgroup").unwrap();
    let group = text.lines().find_map(|line| line.strip_prefix("0::/")).unwrap();
    let origin = PathBuf::from("/sys/fs/cgroup").join(group);
    assert!(origin.ends_with("borg-origin"), "requires a private DelegateSubgroup=borg-origin");
    origin
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires a private cgroup delegation; interrupt after mkdir and before the queue records the leaf"]
fn unrecorded_leaf_is_reclaimed_when_the_launch_pipe_closes() {
    use std::os::unix::fs::MetadataExt as _;
    let origin = private_origin();
    let home = Home::new();
    let mut child = Command::new("/bin/sh")
        .args(["-c", r#"exec "$0" schedule --launch 3 4 -- /bin/sh -c 'touch forbidden' 3<&0 4>&1"#, BORG])
        .env_clear()
        .env("HOME", &home.0)
        .env("BORG_SCHEDULE_TICKET", "1")
        .current_dir(&home.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // Authorize a descendant of the private origin. Name each directory by its inode,
    // starting at the visible cgroup2 root, as the supervisor's gate does.
    let mut parent = PathBuf::from("/sys/fs/cgroup");
    let mut key = blake3::Hasher::new();
    let root = parent.metadata().unwrap();
    key.update(&root.dev().to_le_bytes()).update(&root.ino().to_le_bytes());
    for component in origin.strip_prefix("/sys/fs/cgroup").unwrap() {
        parent.push(component);
        key.update(&parent.metadata().unwrap().ino().to_le_bytes());
    }
    let gate = child.stdin.as_mut().unwrap();
    gate.write_all(b"C").unwrap();
    gate.write_all(key.finalize().as_bytes()).unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut offers = serde_json::Deserializer::from_reader(output).into_iter::<Value>();
        let _ = tx.send(offers.next());
    });
    let offer = rx.recv_timeout(LIMIT).unwrap().unwrap().unwrap();
    let leaf = origin.join(format!("borg-{}-1", std::process::id()));
    assert_eq!(offer["inode"], leaf.metadata().unwrap().ino());
    assert!(fs::read_to_string(leaf.join("cgroup.procs")).unwrap().is_empty());
    drop(child.stdin.take());
    assert_eq!(until("abort before go", || child.try_wait().unwrap()).code(), Some(125));
    assert!(!home.path("forbidden").exists());
    assert!(!leaf.try_exists().unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires private cgroup delegation with cgroup.kill and setsid"]
fn delegated_cancellation_and_owner_death_reach_a_worker_in_another_session() {
    use std::os::unix::process::ExitStatusExt as _;
    let origin = private_origin();
    for signal in [libc::SIGTERM, libc::SIGKILL] {
        let home = Home::new();
        let script = r#"
            exec 3<&0
            setsid /bin/sh -c 'echo "$$" >detached; read -r line' <&3 &
            echo "$$" >leader
            exit 37
        "#;
        let mut owner = home.job("tree", home.shell("tree", &[], script));
        let leader = home.pid("leader");
        let worker = home.pid("detached");
        until("drain after leader exit", || (!live(leader) && live(worker)).then_some(()));
        let worker_pid = libc::pid_t::try_from(worker).unwrap();
        // SAFETY: getsid only queries membership, this PID is never used to signal a process.
        assert_eq!(unsafe { libc::getsid(worker_pid) }, worker_pid);
        let name = format!("borg-{}-1", owner.child.id());
        let descendant = origin.join(&name);
        let leaf = if descendant.is_dir() { descendant } else { origin.parent().unwrap().join(name) };
        assert!(fs::read_to_string(leaf.join("cgroup.procs")).unwrap().lines().any(|pid| pid.parse() == Ok(worker)));
        home.job("competitor", home.shell("competitor", &["--wait-seconds", "0"], "touch overlapped")).exit(125);
        owner.signal(signal);
        if signal == libc::SIGKILL {
            assert_eq!(owner.collect().status.signal(), Some(signal));
        } else {
            owner.exit(37);
        }
        until("detached worker killed before stdin release", || (!live(worker)).then_some(()));
        home.free();
        assert!(!home.path("overlapped").exists());
        assert!(!leaf.try_exists().unwrap());
    }
}

#[test]
fn owner_forwards_int_and_hup_and_preserves_signal_status() {
    for (signal, name) in [(libc::SIGINT, "INT"), (libc::SIGHUP, "HUP")] {
        let home = Home::new();
        let fixture = format!("trap 'trap - {name}; kill -{name} \"$$\"' {name}; echo \"$$\" >ready; IFS= read -r line; exit 99");
        let mut owner = home.job("signal", home.shell("signal", &[], &fixture));
        home.pid("ready");
        owner.signal(signal);
        owner.exit(128 + signal);
        home.free();
    }
}

#[test]
fn nested_run_is_rejected_even_with_a_free_independent_pool() {
    let home = Home::new();
    let other = Home::new();
    let mut cmd =
        home.shell("outer", &[], r#"HOME=$1; export HOME; exec "$2" schedule run --memory-mib 32 --wait-seconds 0 -- /bin/sh -c 'touch nested-launch'"#);
    cmd.arg("sh").arg(&other.0).arg(BORG);
    let output = home.job("outer", cmd).exit(125);
    assert!(String::from_utf8_lossy(&output.stderr).contains("nested"), "{output:?}");
    assert!(!home.path("nested-launch").exists());
    home.free();
}

#[test]
fn exact_non_utf8_executable_cwd_and_args_with_help_and_inherited_pipes() {
    let home = Home::new();
    // macOS refuses a file name that is not UTF-8; the arguments and stdin keep such bytes there too.
    let (cwd, name): (&[u8], &[u8]) = if cfg!(target_os = "linux") { (b"cwd-\xff", b"child-\xfe") } else { (b"cwd", b"child") };
    let cwd = home.0.join(OsString::from_vec(cwd.to_vec()));
    fs::create_dir(&cwd).unwrap();
    let name = OsString::from_vec(name.to_vec());
    let exe = cwd.join(&name);
    fs::write(&exe, "#!/bin/sh\nprintf '%s\\000' \"$@\"\nprintf '%s\\n' 'child stderr' >&2\ncat\nexit 53\n").unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    let mut cmd = home.run("bytes", &[]);
    cmd.current_dir(&cwd).env("PATH", ":/usr/bin:/bin").arg(name).arg("--help").arg(OsString::from_vec(b"a\xffb".to_vec())).arg("");
    let mut job = home.job("bytes", cmd);
    job.input.as_mut().unwrap().write_all(b"stdin-\xfe\n").unwrap();
    job.release();
    let output = job.exit(53);
    assert_eq!(&output.stdout, b"--help\0a\xffb\0\0stdin-\xfe\n");
    assert!(String::from_utf8_lossy(&output.stderr).contains("child stderr\n"));
}

#[test]
fn missing_denied_and_bad_format_are_not_shell_commands_or_real_exits() {
    let home = Home::new();
    fs::write(home.path("denied"), "#!/bin/sh\ntouch side-effect\n").unwrap();
    fs::write(home.path("text"), "touch side-effect\n").unwrap();
    fs::set_permissions(home.path("text"), fs::Permissions::from_mode(0o700)).unwrap();
    for (program, expected) in [("./missing", 127), ("./denied", 126), ("./text", 126)] {
        let mut cmd = home.run("bad", &[]);
        cmd.arg(program);
        let out = home.job("bad", cmd).exit(expected);
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("exec:"), "{out:?}");
    }
    assert!(!home.path("side-effect").exists());
    for (script, expected) in [("echo real; exit 127", 127), ("echo real; exit 126", 126), ("echo real; kill -TERM $$", 143)] {
        let out = home.job("real", home.shell("real", &[], script)).exit(expected);
        assert_eq!(&out.stdout, b"real\n");
    }
    home.free();
}

#[test]
fn file_stdin_is_passed_through_but_a_terminal_is_not() {
    let home = Home::new();
    let mut command = home.run("file", &[]);
    fs::write(home.path("input"), b"from file\n").unwrap();
    command.arg("/bin/cat").stdin(File::open(home.path("input")).unwrap());
    let output = home.spawn("file", &mut command, None).exit(0);
    assert_eq!(&output.stdout, b"from file\n");

    let (mut master, mut slave) = (-1, -1);
    // SAFETY: outputs are valid fds on success; optional terminal configuration pointers are null.
    let opened = unsafe { libc::openpty(&raw mut master, &raw mut slave, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
    assert_eq!(opened, 0);
    // SAFETY: openpty returned two new descriptors with no other Rust owner.
    let (_master, slave) = unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) };
    let mut command = home.run("tty", &[]);
    command.arg("/bin/cat").stdin(slave);
    // Keep the master open: inherited terminal stdin would block waiting for a line.
    let output = home.spawn("tty", &mut command, None).exit(0);
    assert!(output.stdout.is_empty());
}

fn hold_queue(home: &Home) -> File {
    let queue = File::options().read(true).write(true).open(home.path(".local/state/borg/schedule/queue.json.lock")).unwrap();
    queue.lock().unwrap();
    queue
}

/// A finished job gives its resources back however long the queue is busy. A stop signal ends the
/// wait: whoever comes next recovers what a dead owner held.
#[test]
fn a_finished_job_outwaits_a_busy_queue_until_it_is_told_to_stop() {
    for stop in [false, true] {
        let home = Home::new();
        let mut owner = home.job("patient", home.shell("patient", &[], "echo $$ >started; IFS= read -r line; exit 7"));
        let leader = home.pid("started");
        let queue = hold_queue(&home);
        owner.release();
        until("command finished", || (!live(leader)).then_some(()));
        thread::sleep(Duration::from_secs(3));
        assert!(owner.child.try_wait().unwrap().is_none(), "gave up its release");
        let mut held = Some(queue);
        if stop {
            owner.signal(libc::SIGINT);
        } else {
            held = None;
        }
        let output = owner.exit(7);
        drop(held);
        let log = String::from_utf8_lossy(&output.stderr);
        assert_eq!(log.contains("release unconfirmed"), stop, "{log}");
        let state = home.path(".local/state/borg/schedule");
        until("the line", || super::waiting(&state).is_empty().then_some(()));
        let jobs = fs::read_to_string(state.join("jobs.jsonl")).unwrap();
        let line: Value = serde_json::from_str(jobs.trim_end()).unwrap();
        // The signal came after the command had ended by itself, so it did not cancel it.
        assert_eq!((&line["outcome"], &line["exit"]), (&"finished".into(), &7.into()), "{line}");
        assert_eq!(line.get("released_ms").is_none(), stop, "a share not confirmed free is not recorded as free: {line}");
        if !stop {
            let held = line["released_ms"].as_u64().unwrap() - line["ended_ms"].as_u64().unwrap();
            assert!(held >= 2_500, "{line}");
        }
        assert_eq!(log.matches("waiting for the scheduler queue").count(), 1, "{log}");
        home.free();
    }
}

/// It holds nothing, so its own limit and a stop signal end it even if the queue stays busy.
#[test]
fn a_waiting_job_gives_up_in_time_beside_a_busy_queue() {
    for (wait, signal, status, why) in [("1", None, 125, "scheduler queue is busy"), ("900", Some(libc::SIGINT), 130, "cancelled")] {
        let home = Home::new();
        let mut first = home.job("first", home.shell("first", &[], "echo $$ >started; IFS= read -r line; exit 0"));
        home.pid("started");
        let mut second = home.job("second", home.shell("second", &["--wait-seconds", wait], "touch unexpected"));
        until("second waits", || contains(&home.status(), "waiting", "second").then_some(()));
        let queue = hold_queue(&home);
        if let Some(signal) = signal {
            second.signal(signal);
        }
        let log = String::from_utf8_lossy(&second.exit(status).stderr).into_owned();
        // The release after it meets the same lock and says so too: only the last line is the verdict.
        assert_eq!(log.lines().last(), Some(format!("borg schedule: {why}").as_str()), "{log}");
        assert!(!home.path("unexpected").exists());
        drop(queue);
        first.release();
        first.exit(0);
        home.free();
    }
}

/// Another process may write the queue at any moment. That is no lack of capacity.
#[test]
fn a_single_try_outlasts_a_short_queue_write() {
    let home = Home::new();
    home.free();
    let queue = hold_queue(&home);
    let mut once = home.job("once", home.shell("once", &["--wait-seconds", "0"], "exit 9"));
    thread::sleep(Duration::from_millis(300));
    assert!(once.child.try_wait().unwrap().is_none(), "refused over a busy lock");
    drop(queue);
    once.exit(9);
    home.free();
}
