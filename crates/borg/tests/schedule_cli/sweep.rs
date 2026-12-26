//! The empty group that a killed borg leaves, when its queue is never used again.

use std::io::{BufRead as _, BufReader, Write as _};

use super::*;

/// A number no process of the machine is likely to have, for one that only a sandbox knows.
const INSIDE: u32 = 4_000_000;

struct Groups(Vec<PathBuf>);

impl Drop for Groups {
    fn drop(&mut self) {
        for group in &self.0 {
            let _ = fs::remove_dir(group);
        }
    }
}

/// The group this test may make others in, as the jobs it starts do.
fn own_group() -> Option<PathBuf> {
    let text = fs::read_to_string("/proc/self/cgroup").ok()?;
    let group = PathBuf::from("/sys/fs/cgroup").join(text.lines().find_map(|line| line.strip_prefix("0::/"))?);
    let probe = group.join(format!("borg-test-{}", std::process::id()));
    let able = fs::create_dir(&probe).is_ok() && fs::OpenOptions::new().write(true).open(group.join("cgroup.procs")).is_ok();
    let _ = fs::remove_dir(&probe);
    if !able || !memory::on_the_machine() {
        eprintln!("skipped: no groups can be made here");
        return None;
    }
    Some(group)
}

fn dead() -> u32 {
    let mut child = Command::new("/usr/bin/true").spawn().unwrap();
    child.wait().unwrap();
    child.id()
}

/// A process that is number [`INSIDE`] in a process namespace of its own, until its stdin closes.
fn sandboxed_process() -> Option<Child> {
    let script = format!("echo {} > /proc/sys/kernel/ns_last_pid || exit 9; /bin/sh -c 'echo $$; exec cat'", INSIDE - 1);
    let mut child = Command::new("/usr/bin/unshare")
        .args(["-Umpf", "--mount-proc", "--map-root-user", "/bin/sh", "-c", &script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut line = String::new();
    BufReader::new(child.stdout.take()?).read_line(&mut line).ok()?;
    if line.trim().parse() == Ok(INSIDE) {
        return Some(child);
    }
    drop(child.stdin.take());
    let _ = child.wait();
    None
}

#[test]
fn a_launch_removes_the_empty_groups_of_dead_owners_and_no_others() {
    let Some(group) = own_group() else { return };
    let named = |name: String| group.join(name);
    let me = std::process::id();
    let gone = [named(format!("borg-{}-1", dead())), named(format!("borg-{}-4711", dead()))];
    let mut kept = vec![
        named(format!("borg-{me}-4711")),
        named(format!("borg-{}-0", dead())),
        named(format!("borg-{}-owner", dead())),
        named(format!("borgs-{}-1", dead())),
    ];
    let full = named(format!("borg-{}-2", dead()));
    let nested = named(format!("borg-{}-3", dead()));
    let sandbox = sandboxed_process();
    if sandbox.is_some() {
        kept.push(named(format!("borg-{INSIDE}-1")));
    } else {
        eprintln!("skipped: no process namespace here");
    }
    kept.extend([nested.join("inner"), full.clone()]);
    // Inner groups go first.
    let groups = Groups(kept.iter().chain(&gone).chain([&nested]).cloned().collect());
    for path in &groups.0 {
        fs::create_dir_all(path).unwrap();
    }
    let b = Boxed::new("sweep");
    // The kernel cuts its name inside the last letter, so that it is no text: it must not end the search.
    let program = b.path("aaaaaaaaaaaaaa\u{e4}");
    std::os::unix::fs::symlink("/bin/cat", &program).unwrap();
    let mut worker = Command::new(&program).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    fs::write(full.join("cgroup.procs"), worker.id().to_string()).unwrap();

    b.caps(1, 128);
    success(b.command(&["schedule", "run", "--label", "next", "--memory-mib", "16", "--", "/usr/bin/true"]));

    assert_eq!(gone.iter().filter(|path| path.exists()).collect::<Vec<_>>(), Vec::<&PathBuf>::new());
    assert_eq!(kept.iter().filter(|path| !path.exists()).collect::<Vec<_>>(), Vec::<&PathBuf>::new());
    worker.stdin.take().unwrap().flush().unwrap();
    worker.wait().unwrap();
    if let Some(mut child) = sandbox {
        drop(child.stdin.take());
        child.wait().unwrap();
    }
}
