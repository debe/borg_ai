//! The queue in memory, with real commands. Every home of a test has a folder of its own, which goes with it.

use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// The first namespaces of the machine: only there a queue moves to memory.
pub(super) fn on_the_machine() -> bool {
    let first = |name: &str, id: &str| fs::read_link(format!("/proc/self/ns/{name}")).is_ok_and(|link| link.to_string_lossy().contains(id));
    let yes = first("user", "4026531837") && first("pid", "4026531836");
    if !yes {
        eprintln!("skipped: in a container the queue stays on the disk");
    }
    yes
}

fn pointer(b: &Boxed) -> Value {
    serde_json::from_slice(&fs::read(b.state("queue.json")).unwrap()).unwrap()
}

fn folder(b: &Boxed) -> PathBuf {
    memory_folder(&b.path(STATE)).unwrap()
}

fn in_memory(b: &Boxed) -> bool {
    !pointer(b)["memory"].is_null()
}

/// The stopped owner of a job. It goes on when this is dropped, also if the test failed.
struct Stopped(libc::pid_t);

impl Stopped {
    fn new(row: &Value) -> Self {
        let pid = libc::pid_t::try_from(row["owner"]["pid"].as_i64().unwrap()).unwrap();
        // SAFETY: sends a signal to a borg this test started and has not reaped, no pointers involved.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGSTOP) }, 0);
        Self(pid)
    }
}

impl Drop for Stopped {
    fn drop(&mut self) {
        // SAFETY: as in `new`. A stopped process cannot have ended.
        unsafe { libc::kill(self.0, libc::SIGCONT) };
    }
}

fn started(b: &Boxed, name: &str) -> bool {
    b.work().join(name).is_file()
}

#[test]
fn the_queue_moves_only_after_the_jobs_of_the_disk_queue_ended() {
    if !on_the_machine() {
        return;
    }
    let b = Boxed::new("memory-move");
    b.caps(2, 128);
    let one = b.running("one", None);
    until("first launched", || started(&b, "one"));
    // What an older borg with a running job has: the same rows, on the disk.
    let folder = folder(&b);
    fs::copy(folder.join("queue.json"), b.state("queue.tmp")).unwrap();
    fs::rename(b.state("queue.tmp"), b.state("queue.json")).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    let two = b.running("two", None);
    until("second launched", || started(&b, "two"));
    assert!(!in_memory(&b) && b.rows().len() == 2 && !folder.exists());
    b.release("one", one);
    assert!(!in_memory(&b));
    b.release("two", two);
    success(b.command(&["schedule", "run", "--", "/usr/bin/true"]));
    assert!(in_memory(&b) && b.rows().is_empty());
    assert_eq!(b.queue()["next"], 4, "tickets go on");
    let modes = [&folder, &folder.join("queue.json")].map(|path| path.metadata().unwrap().mode() & 0o777);
    assert_eq!(modes, [0o700, 0o600]);
}

/// Both owners are stopped, as with Ctrl-Z, so that the waiting job is surely the first to see the loss.
#[test]
fn a_deleted_queue_starts_nobody_until_the_running_jobs_are_back_in_it() {
    if !on_the_machine() {
        return;
    }
    let b = Boxed::new("memory-loss");
    b.caps(2, 128);
    let one = b.running("one", None);
    until("first launched", || started(&b, "one"));
    let two = b.running("two", None);
    until("second launched", || started(&b, "two"));
    let three = b.running("three", None);
    until("third waits", || b.rows().len() == 3);
    let before = b.rows();
    let (first, second) = (Stopped::new(&before[0]), Stopped::new(&before[1]));
    fs::remove_dir_all(folder(&b)).unwrap();
    until("the waiting job is back", || folder(&b).join("queue.json").exists());
    let status = b.status();
    assert_eq!((status["running"].as_array().unwrap().len(), status["waiting"][0]["ticket"].as_u64()), (0, Some(3)), "{status}");
    assert!([1, 2].contains(&status["missing"].as_u64().unwrap()) && !started(&b, "three"));
    let text = String::from_utf8(success(b.command(&["schedule", "status"])).stdout).unwrap();
    assert!(text.contains("has a share but has not entered it again: no job starts until it does or ends"), "{text}");
    drop(second);
    until("the second job is back", || b.rows().len() == 2);
    assert_eq!(b.status()["missing"], 1);
    drop(first);
    until("the first job is back", || b.rows().len() == 3);
    assert_eq!(b.status()["missing"], Value::Null);
    let same = |rows: &[Value]| rows.iter().map(|row| ["ticket", "owner", "child", "grant", "phase"].map(|key| row[key].clone())).collect::<Vec<_>>();
    assert_eq!(same(&b.rows()), same(&before));
    assert!(!started(&b, "three"));
    b.release("one", one);
    until("third launched", || started(&b, "three"));
    b.release("two", two);
    b.release("three", three);
    assert!(b.rows().is_empty());
}

/// Runs `args` as root of a user namespace, after `setup`. None if this machine allows no such sandbox.
fn inside(b: &Boxed, setup: &str, args: &[&str]) -> Option<Output> {
    unshared(b, "-Um", setup, args)
}

/// The same with other `namespaces`.
fn unshared(b: &Boxed, namespaces: &str, setup: &str, args: &[&str]) -> Option<Output> {
    let script = format!(r#"{{ {setup}; }} || exit 99; exec "$@""#);
    let borg = b.command(args);
    let mut c = Command::new("/usr/bin/unshare");
    c.args([namespaces, "--map-root-user", "/bin/sh", "-c", &script, "sh"]).arg(borg.get_program()).args(borg.get_args()).current_dir(b.work()).env_clear();
    for (key, value) in borg.get_envs() {
        value.map(|value| c.env(key, value));
    }
    let out = c.stdin(Stdio::null()).output().ok()?;
    let refused = out.status.code() == Some(99) || err(&out).contains("unshare:");
    if refused {
        eprintln!("skipped: no sandbox here: {}", err(&out));
    }
    (!refused).then_some(out)
}

/// Where `/dev/shm` is another one.
fn sandboxed(b: &Boxed, args: &[&str]) -> Option<Output> {
    inside(b, "mount -t tmpfs none /dev/shm", args)
}

/// The kernel ends every process of such a container with its first one.
#[test]
fn a_job_that_is_all_of_a_container_leaves_its_records_on_the_disk() {
    let b = Boxed::new("memory-short");
    b.caps(2, 128);
    for n in 1..=3 {
        let mount = "mount -t proc proc /proc && mount -t tmpfs none /dev/shm";
        let Some(out) = unshared(&b, "-Umpf", mount, &["schedule", "run", "--", "/usr/bin/true"]) else { return };
        assert!(out.status.success(), "{}", err(&out));
        assert_eq!(waiting(&b.path(STATE)), Vec::<PathBuf>::new());
        assert_eq!(fs::read_to_string(b.state("jobs.jsonl")).unwrap().lines().count(), n);
        let history: Value = serde_json::from_slice(&fs::read(b.state("history.json")).unwrap()).unwrap();
        assert_eq!(history["sequence"], n);
    }
}

/// The same user with another number, as in a rootless container that shares `/dev/shm`.
#[test]
fn a_user_namespace_uses_the_queue_and_makes_it_again_for_everybody() {
    if !on_the_machine() {
        return;
    }
    let b = Boxed::new("memory-mapped");
    b.caps(2, 128);
    success(b.command(&["schedule", "run", "--", "/usr/bin/true"]));
    let before = pointer(&b);
    for _ in ["there", "lost"] {
        let Some(out) = inside(&b, "true", &["schedule", "run", "--", "/usr/bin/true"]) else { return };
        assert!(out.status.success(), "{}", err(&out));
        assert!(folder(&b).join("queue.json").exists() && pointer(&b) == before);
        assert_eq!(b.status()["missing"], Value::Null);
        fs::remove_dir_all(folder(&b)).unwrap();
    }
}

/// As with `sudo -E`: the state folder is somebody else's. Without a pointer in it nothing but its owner tells.
#[test]
fn a_state_folder_of_another_user_starts_nothing_and_shows_nothing() {
    const THEIRS: &str = "/usr/bin";
    let b = Boxed::new("memory-theirs");
    b.caps(2, 128);
    success(b.command(&["schedule", "run", "--", "/usr/bin/true"]));
    if fs::metadata(THEIRS).unwrap().uid() == fs::metadata(b.path(STATE)).unwrap().uid() {
        eprintln!("skipped: this user owns the system");
        return;
    }
    let setup = format!("mount --rbind {THEIRS} {}", b.path(STATE).display());
    for args in [&["schedule", "run", "--", "/bin/sh", "-c", "touch inside"][..], &["schedule", "status"], &["schedule", "status", "--json"]] {
        let Some(out) = inside(&b, &setup, args) else { return };
        assert!(!out.status.success() && err(&out).contains("and this borg runs as 0: it starts no job and shows none"), "{}", err(&out));
        assert_eq!(err(&out).matches("borg schedule:").count(), 1, "the reason once, and nothing about records: {}", err(&out));
        assert!(out.stdout.is_empty() && !b.work().join("inside").exists());
    }
}

/// The state folder on another file system, with the same inode and the same pointer, and a lock file of its own.
#[test]
fn a_clone_of_the_state_folder_does_not_share_the_queue() {
    if !on_the_machine() {
        return;
    }
    let b = Boxed::new("memory-clone");
    b.caps(2, 128);
    for dir in ["upper", "scratch"] {
        fs::create_dir(b.path(dir)).unwrap();
    }
    let at = |path: &str| b.path(path).display().to_string();
    let state = at(STATE);
    let setup = format!("mount -t overlay none -o userxattr,lowerdir={state},upperdir={},workdir={} {state}", at("upper"), at("scratch"));
    let one = b.running("one", None);
    until("first launched", || started(&b, "one"));
    let before = (pointer(&b), b.rows());
    let run = ["schedule", "run", "--", "/bin/sh", "-c", "touch inside"];
    let clone = || {
        let out = inside(&b, &setup, &run);
        // The kernel leaves a folder there that nobody may enter, and so nobody can remove.
        let _ = fs::set_permissions(b.path("scratch/work"), fs::Permissions::from_mode(0o700));
        out
    };
    let Some(out) = clone() else { return b.release("one", one) };
    assert!(!out.status.success() && err(&out).contains("of which this one is a copy"), "{}", err(&out));
    assert!(!b.work().join("inside").exists());
    assert_eq!((pointer(&b), b.rows()), before);
    b.release("one", one);
    // Nobody needs it now. The clone gets its own queue: from a user namespace that is one on its disk.
    let (before, queue) = (pointer(&b), b.queue());
    let out = clone().unwrap();
    assert!(out.status.success() && b.work().join("inside").exists(), "{}", err(&out));
    assert_eq!((pointer(&b), b.queue()), (before, queue));
    let own: Value = serde_json::from_slice(&fs::read(b.path("upper/queue.json")).unwrap()).unwrap();
    assert!(own["memory"].is_null() && own["rows"] == json!([]), "{own}");
}

/// What a failed test does: its jobs still run when the home goes.
#[test]
fn a_test_that_fails_leaves_no_job_and_no_folder() {
    if !on_the_machine() {
        return;
    }
    let b = Boxed::new("memory-left");
    b.caps(2, 128);
    let mut one = b.running("one", None);
    until("first launched", || started(&b, "one"));
    let (folder, root) = (folder(&b), b.0.clone());
    drop(b);
    // It is on its way out, so this ends.
    one.wait().unwrap();
    assert_eq!((folder.exists(), root.exists()), (false, false));
}

#[test]
fn a_sandbox_without_the_folder_refuses_and_starts_no_queue_of_its_own() {
    if !on_the_machine() {
        return;
    }
    let b = Boxed::new("memory-sandbox");
    b.caps(2, 128);
    let run = ["schedule", "run", "--", "/bin/sh", "-c", "touch inside"];
    // The first one here: its memory is its own, so the queue stays on the disk, for everybody.
    if let Some(out) = sandboxed(&b, &run) {
        assert!(out.status.success(), "{}", err(&out));
        assert!(!in_memory(&b) && b.work().join("inside").exists());
        fs::remove_file(b.work().join("inside")).unwrap();
    }
    let one = b.running("one", None);
    until("first launched", || started(&b, "one"));
    let before = (pointer(&b), b.rows());
    assert!(in_memory(&b));
    let refuses = |out: Output| {
        assert_ne!(out.status.code(), Some(0));
        assert!(err(&out).contains("the queue is in memory, in /dev/shm/borg-") && err(&out).contains("Run it outside the sandbox"), "{}", err(&out));
    };
    if let Some(out) = sandboxed(&b, &run) {
        refuses(out);
        refuses(sandboxed(&b, &["schedule", "status"]).unwrap());
    }
    // The same without a sandbox: a pointer to another memory folder.
    let mut elsewhere = before.0.clone();
    elsewhere["memory"]["root"] = json!(elsewhere["memory"]["root"].as_u64().unwrap() + 1);
    fs::write(b.state("queue.json"), elsewhere.to_string()).unwrap();
    refuses(b.command(&run).output().unwrap());
    refuses(b.command(&["schedule", "status"]).output().unwrap());
    fs::write(b.state("queue.json"), before.0.to_string()).unwrap();
    assert!(!b.work().join("inside").exists());
    assert_eq!((pointer(&b), b.rows()), before);
    b.release("one", one);
}

/// As in a harness's sandbox that lets the agent write to its repo alone.
#[test]
fn a_sandbox_with_a_read_only_home_says_where_it_cannot_write_and_starts_nothing() {
    let b = Boxed::new("memory-read-only");
    let home = b.path("home");
    let mount = format!("mount --bind '{0}' '{0}' && mount -o remount,ro,bind '{0}'", home.display());
    let Some(out) = inside(&b, &mount, &["schedule", "run", "--", "/bin/sh", "-c", "touch inside"]) else { return };
    assert_eq!(out.status.code(), Some(125), "{}", err(&out));
    let said = format!("{} is not writable here", b.path(STATE).display());
    assert!(err(&out).contains(&said) && err(&out).contains("run it outside the sandbox"), "{}", err(&out));
    assert!(!b.work().join("inside").exists());
}
