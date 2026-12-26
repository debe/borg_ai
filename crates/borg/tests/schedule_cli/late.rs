//! What an ended job leaves for the disk, with real commands. A test holds the lock of a file for as long as it
//! likes: that is a disk that takes nothing.

use super::*;

fn busy(b: &Boxed, file: &str) -> fs::File {
    let lock = fs::File::options().create(true).append(true).open(b.path(STATE).join(format!("{file}.lock"))).unwrap();
    lock.lock().unwrap();
    lock
}

/// The processes that write for this home.
#[cfg(target_os = "linux")]
fn writers(b: &Boxed) -> Vec<libc::pid_t> {
    let home = format!("HOME={}", b.path("home").display());
    let read = |pid: libc::pid_t, name: &str| fs::read(format!("/proc/{pid}/{name}")).unwrap_or_default();
    let ours = |&pid: &libc::pid_t| {
        read(pid, "cmdline").split(|&b| b == 0).skip(1).eq([&b"schedule"[..], b"--late", b""])
            && read(pid, "environ").split(|&b| b == 0).any(|var| var == home.as_bytes())
    };
    fs::read_dir("/proc").unwrap().filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok()).filter(ours).collect()
}

fn ready(name: &str) -> Boxed {
    let b = Boxed::new(name);
    b.caps(2, 128);
    success(b.command(&["schedule", "run", "--", "/usr/bin/true"]));
    // Its writer is done, so that the next one finds nothing but what the test leaves.
    b.state("jobs.jsonl");
    end_jobs(&b.path("home"));
    b
}

fn count(b: &Boxed) -> [usize; 3] {
    let read = |file: &str| fs::read_to_string(b.state(file)).unwrap();
    let json = |file: &str| -> Value { serde_json::from_str(&read(file)).unwrap() };
    let runs = json("usage.json")["keys"].as_object().unwrap().values().map(|key| key["runs"].as_array().unwrap().len()).max().unwrap();
    [read("jobs.jsonl").lines().count(), usize::try_from(json("history.json")["sequence"].as_u64().unwrap()).unwrap(), runs]
}

/// The reads end because every copy of the pipe is closed, and the writer is still there.
#[cfg(target_os = "linux")]
#[test]
fn whoever_waits_for_the_callers_pipes_or_session_does_not_wait_for_the_writer() {
    use std::io::Read as _;
    use std::os::fd::AsRawFd as _;
    use std::os::unix::process::CommandExt as _;

    let b = ready("late-pipes");
    let lock = busy(&b, "history.json");
    let (mut out, stdout) = std::io::pipe().unwrap();
    let (mut other, extra) = std::io::pipe().unwrap();
    let fd = extra.as_raw_fd();
    let mut cmd = b.command(&["schedule", "run", "--", "/bin/sh", "-c", "echo out"]);
    cmd.stdout(stdout.try_clone().unwrap()).stderr(stdout);
    // SAFETY: between fork and exec only fcntl is called, with integers. The pipe stays open across the spawn.
    unsafe {
        cmd.pre_exec(move || if libc::fcntl(fd, libc::F_SETFD, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
    let mut child = cmd.spawn().unwrap();
    drop((cmd, extra));
    let mut text = String::new();
    out.read_to_string(&mut text).unwrap();
    other.read_to_string(&mut String::new()).unwrap();
    assert!(child.wait().unwrap().success() && text.contains("out\n"), "{text}");
    let [writer] = writers(&b)[..] else { panic!("no writer, or more than one") };
    // SAFETY: getsid only reads kernel state.
    assert_eq!(unsafe { libc::getsid(writer) }, writer, "a session of its own");
    assert_eq!(fs::read_link(format!("/proc/{writer}/cwd")).unwrap(), Path::new("/"));
    let group = fs::read_to_string("/proc/self/cgroup").unwrap();
    if let Some((manager, _)) = group.trim().rsplit_once("::").and_then(|(_, path)| path.split_once(".service/")) {
        let home = format!("{manager}.service/init.scope");
        let open = fs::File::options().write(true).open(format!("/sys/fs/cgroup{home}/cgroup.procs"));
        if manager.contains("/user@") && open.is_ok() {
            until("the writer to leave the caller's group", || fs::read_to_string(format!("/proc/{writer}/cgroup")).unwrap().trim().ends_with(&home));
        }
    }
    drop(lock);
    assert_eq!(count(&b), [2, 2, 1]);
}

#[test]
fn the_next_job_knows_what_the_last_one_taught_while_the_disk_takes_nothing() {
    let b = ready("late-taught");
    let lock = busy(&b, "history.json");
    let samples = || b.json(&["schedule", "estimate", "--json", "--", "/bin/sleep", "0.01"])["samples"].clone();
    assert_eq!(samples(), 0);
    success(b.command(&["schedule", "run", "--label", "taught", "--", "/bin/sleep", "0.01"]));
    assert!(!waiting(&b.path(STATE)).is_empty());
    assert_eq!(samples(), 1);
    drop(lock);
    assert_eq!(count(&b), [2, 2, 1]);
    assert_eq!(samples(), 1);
}

/// Jobs keep ending while the disk is stuck. One process waits for it, whatever their number; asked to end it does,
/// and the next job's writer brings everything to the disk.
#[cfg(target_os = "linux")]
#[test]
fn one_writer_waits_for_a_stuck_disk_and_the_next_one_goes_on_after_it() {
    let b = ready("late-stuck");
    let lock = busy(&b, "history.json");
    let run = || success(b.command(&["schedule", "run", "--", "/usr/bin/true"]));
    (0..4).for_each(|_| drop(run()));
    until("the others to find that there is one", || writers(&b).len() == 1);
    let [writer] = writers(&b)[..] else { panic!("the only writer ended") };
    assert_eq!(waiting(&b.path(STATE)).len(), 12);
    // SAFETY: asks the writer of this test's own home to stop, no pointers involved.
    assert_eq!(unsafe { libc::kill(writer, libc::SIGTERM) }, 0);
    until("it to end", || writers(&b).is_empty());
    assert_eq!(waiting(&b.path(STATE)).len(), 12, "nothing is lost with it");
    drop(lock);
    run();
    assert_eq!(count(&b), [6, 6, 6]);
}

/// Something waits for so long that no writer can have lived to write it. So the job sees to it that its own does.
#[cfg(target_os = "linux")]
#[test]
fn a_job_stays_until_its_writer_is_done_if_the_ones_before_were_ended_too_early() {
    let b = ready("late-stays");
    let lock = busy(&b, "history.json");
    let shelf = shelves(&b.path(STATE)).into_iter().find(|shelf| shelf.is_dir()).unwrap();
    fs::write(shelf.join("0000000000000001-00000001-00000000.line"), r#"{"v":1,"ms":1800000000000,"outcome":"finished"}"#).unwrap();
    let start = || {
        let mut job = b.command(&["schedule", "run", "--", "/usr/bin/true"]).stderr(Stdio::piped()).spawn().unwrap();
        let waits = |pid| {
            fs::read_dir(format!("/proc/{pid}/fd"))
                .into_iter()
                .flatten()
                .flatten()
                .any(|fd| fs::read_link(fd.path()).is_ok_and(|to| to.ends_with("history.json.lock")))
        };
        until("the writer to wait for the file", || job.try_wait().unwrap().is_some() || writers(&b).into_iter().any(waits));
        assert!(job.try_wait().unwrap().is_none(), "the job left its writer alone");
        (job, writers(&b)[0])
    };
    // Asked to stop it goes, and says what that means.
    let (mut job, writer) = start();
    let stop = |pid: libc::pid_t| {
        // SAFETY: asks a borg of this test's own home to stop, no pointers involved.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
    };
    stop(job.id().try_into().unwrap());
    until("the job to go", || job.try_wait().unwrap().is_some());
    let out = job.wait_with_output().unwrap();
    assert!(out.status.success() && err(&out).contains("waits for the next one to end: the disk is busy"), "{out:?}");
    stop(writer);
    until("the writer to end", || writers(&b).is_empty());
    let (mut job, _) = start();
    drop(lock);
    assert!(job.wait().unwrap().success());
    assert!(waiting(&b.path(STATE)).is_empty(), "it went before its writer was done");
    assert_eq!(count(&b), [4, 3, 3]);
}

/// The writer works in another directory.
#[test]
fn a_home_that_is_given_from_here_is_the_writers_too() {
    let b = ready("late-relative");
    let mut cmd = b.command(&["schedule", "run", "--", "/usr/bin/true"]);
    success({
        cmd.current_dir(b.path("")).env("HOME", "home");
        cmd
    });
    let [runs, sequence, _] = count(&b);
    assert_eq!([runs, sequence], [2, 2]);
}

/// Such as the writers of jobs that a test suite inside starts: until the job ends they have no other parent.
#[cfg(target_os = "linux")]
#[test]
fn a_job_reaps_the_ended_processes_that_others_let_go_of() {
    let b = Boxed::new("late-orphans");
    b.caps(1, 128);
    let script = "(setsid sh -c 'echo $$ > new; mv new orphan' &); while [ ! -e go ]; do sleep 0.02; done";
    let mut job = b.command(&["schedule", "run", "--", "/bin/sh", "-c", script]).spawn().unwrap();
    until("the orphan to come", || b.work().join("orphan").exists());
    let orphan = fs::read_to_string(b.work().join("orphan")).unwrap();
    until("it to be reaped", || !Path::new("/proc").join(orphan.trim()).exists());
    fs::write(b.work().join("go"), "").unwrap();
    assert!(job.wait().unwrap().success());
}

/// It ends in the group of its parent, where the job looks for ended processes that nobody else waits for. A process it
/// leaves in its first group keeps the job watching for a while after that.
#[cfg(target_os = "linux")]
#[test]
fn a_command_that_leaves_its_group_keeps_its_exit_code_and_its_usage() {
    const MOVES: &str = "BORG_TEST_LEAVES_ITS_GROUP";
    if let Some(leftover) = std::env::var_os(MOVES) {
        if leftover == "1" {
            // Not waited for on purpose: the job stops it.
            drop(Command::new("sleep").arg("600").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
        }
        // SAFETY: these only take integers. This process leads no session, and its parent is in the same one.
        assert_eq!(unsafe { libc::setpgid(0, libc::getpgid(libc::getppid())) }, 0);
        std::process::exit(7);
    }
    let b = Boxed::new("late-moves");
    b.caps(1, 128);
    let this = std::env::current_exe().unwrap();
    for leftover in ["0", "1"] {
        let mut cmd = b.command(&["schedule", "run", "--"]);
        cmd.arg(&this).args(["--exact", "late::a_command_that_leaves_its_group_keeps_its_exit_code_and_its_usage"]);
        let out = cmd.env(MOVES, leftover).output().unwrap();
        assert_eq!(out.status.code(), Some(7), "{out:?}");
        assert!(!err(&out).contains("could not read child usage"), "{}", err(&out));
        assert_eq!(err(&out).contains("stopping the processes it left behind"), leftover == "1", "{}", err(&out));
    }
}

#[test]
fn more_than_the_memory_should_hold_is_not_kept_and_said() {
    let b = ready("late-full");
    let lock = busy(&b, "history.json");
    success(b.command(&["schedule", "run", "--", "/usr/bin/true"]));
    let shelf = waiting(&b.path(STATE))[0].parent().unwrap().to_owned();
    let names = || fs::read_dir(&shelf).unwrap().count();
    for n in names()..3072 {
        fs::write(shelf.join(format!("fill-{n}")), "").unwrap();
    }
    let out = b.command(&["schedule", "run", "--", "/bin/sh", "-c", "exit 41"]).output().unwrap();
    assert_eq!(out.status.code(), Some(41));
    assert_eq!(err(&out).matches("too many records wait for the disk").count(), 3, "{}", err(&out));
    assert_eq!(names(), 3072);
    drop(lock);
    end_jobs(&b.path("home"));
    assert_eq!(count(&b), [2, 2, 2]);
}

#[test]
fn without_the_memory_folder_the_records_take_another_way() {
    let b = ready("late-disk");
    let shelf = PathBuf::from(format!("{}-late", memory_folder(&b.path(STATE)).unwrap().display()));
    if shelf.exists() {
        fs::remove_dir_all(&shelf).unwrap();
        fs::write(&shelf, "").unwrap();
    }
    success(b.command(&["schedule", "run", "--", "/usr/bin/true"]));
    assert_eq!(count(&b), [2, 2, 2]);
    assert!(fs::read_dir(b.path(STATE)).unwrap().any(|entry| entry.unwrap().file_name().as_encoded_bytes().starts_with(b"late-")));
}
