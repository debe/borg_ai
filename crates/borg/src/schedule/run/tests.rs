use super::*;
use std::io::{ErrorKind, Read as _};
use std::os::fd::OwnedFd;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::process::Command;

#[test]
fn a_truncated_creation_authorization_never_reaches_preparation() {
    let (permit, mut gate) = io::pipe().unwrap();
    let (mut output, report) = io::pipe().unwrap();
    gate.write_all(b"C\x01").unwrap();
    drop(gate);
    let result = child::await_go(File::from(OwnedFd::from(permit)), &mut File::from(OwnedFd::from(report)));
    assert_eq!(result.unwrap_err().kind(), ErrorKind::UnexpectedEof);
    assert_eq!(output.read(&mut [0]).unwrap(), 0);
}

#[test]
fn cancellation_during_an_incomplete_offer_reaps_a_stopped_helper() {
    let (mut errors, writer) = io::pipe().unwrap();
    let mut helper = Command::new("/bin/sh").args(["-c", "printf 'x{'; kill -STOP $$; exit 99"]).process_group(0).stdout(writer).spawn().unwrap();
    let leader = Leader::new(&mut helper, false).unwrap();
    let mut started = [0];
    errors.read_exact(&mut started).unwrap();
    let mut polls = 0;
    let result = child::offer(&mut errors, || {
        polls += 1;
        polls >= 3
    });
    assert!(result.unwrap_err().to_string().contains("cancelled"));
    drop(leader);
    assert_eq!(helper.try_wait().unwrap().unwrap().signal(), Some(libc::SIGKILL));
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires a private delegated borg-origin with writable cgroup2 parent"]
fn interrupted_creator_recovers_only_the_witnessed_generation() {
    use crate::schedule::{leaf::Creation, platform};
    use std::fs;
    use std::process::Stdio;
    let (_, origin) = platform::cgroup(0).unwrap();
    assert!(origin.ends_with("borg-origin"));
    for (ticket, replace) in [(1, false), (2, true)] {
        let watch = Creation::watch(ticket, 0).unwrap();
        let parent = if watch.sibling { origin.parent().unwrap() } else { origin.as_path() };
        let path = parent.join(format!("borg-{}-{ticket}", std::process::id()));
        let mut helper = Command::new("/bin/sh")
            .args(["-c", "mkdir \"$1\" && printf x && kill -STOP $$", "sh"])
            .arg(&path)
            .process_group(0)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = helper.stdout.take().unwrap();
        let mut leader = Leader::new(&mut helper, false).unwrap();
        leader.creation = Some(watch);
        let mut made = [0];
        output.read_exact(&mut made).unwrap();
        assert!(path.is_dir());
        assert!(Creation::watch(ticket, 0).is_none(), "a pre-existing leaf is not ours");
        if replace {
            fs::remove_dir(&path).unwrap();
            fs::create_dir(&path).unwrap();
        }
        // No inode was offered; the child cannot perform its own cleanup.
        drop(leader);
        assert_eq!(helper.try_wait().unwrap().unwrap().signal(), Some(libc::SIGKILL));
        assert_eq!(path.try_exists().unwrap(), replace);
        if replace {
            fs::remove_dir(path).unwrap();
        }
    }
}

#[cfg(target_os = "linux")]
mod delegated_preparation {
    use super::*;
    use crate::schedule::{leaf::Creation, platform};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Stdio;

    const PREPARER: &str = "BORG_TEST_DELEGATED_PREPARER";

    struct Group(PathBuf);

    impl Group {
        fn create(path: PathBuf) -> Self {
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Group {
        fn drop(&mut self) {
            let _ = fs::remove_dir(&self.0);
        }
    }

    #[test]
    #[ignore = "requires a private delegated borg-origin with writable cgroup2 parent"]
    fn preparation_cannot_create_under_an_unwatched_parent() {
        if std::env::var_os(PREPARER).is_some() {
            let permit = File::open("/proc/self/fd/0").unwrap();
            let mut report = File::options().write(true).open("/proc/self/fd/2").unwrap();
            let code = match child::await_go(permit, &mut report) {
                Ok(false) => 0,
                Err(e) if e.kind() == ErrorKind::WouldBlock => 125,
                _ => 1,
            };
            std::process::exit(code);
        }
        let (_, watched_origin) = platform::cgroup(0).unwrap();
        assert!(watched_origin.ends_with("borg-origin"));
        let outside = Group::create(watched_origin.with_file_name(format!("borg-preparation-test-{}", std::process::id())));
        // Both groups support the dedicated-origin shape, so sibling mode alone cannot reject.
        let outside_origin = Group::create(outside.0.join("borg-origin"));
        exercise(3, &watched_origin, None, false);
        exercise(4, &watched_origin, Some(&outside_origin.0), false);
        exercise(5, &watched_origin, Some(&outside_origin.0), true);
    }

    fn exercise(ticket: u64, origin: &Path, moved_to: Option<&Path>, preexisting: bool) {
        let (permit, mut gate) = io::pipe().unwrap();
        let (mut errors, report) = io::pipe().unwrap();
        let module = module_path!().split_once("::").unwrap().1;
        let test = format!("{module}::preparation_cannot_create_under_an_unwatched_parent");
        let mut helper = Command::new("/proc/self/exe")
            .args(["--ignored", "--exact", &test])
            .env(PREPARER, "1")
            .env("BORG_SCHEDULE_TICKET", ticket.to_string())
            .process_group(0)
            .stdin(permit)
            .stdout(Stdio::null())
            .stderr(report)
            .spawn()
            .unwrap();
        let pid = helper.id();
        let mut leader = Leader::new(&mut helper, false).unwrap();
        let source = moved_to.unwrap_or(origin);
        if moved_to.is_some() {
            fs::write(source.join("cgroup.procs"), pid.to_string()).unwrap();
        }
        let sibling = Creation::watch(ticket, 0).unwrap().sibling;
        let parent = if sibling { source.parent().unwrap() } else { source };
        let candidate = parent.join(format!("borg-{}-{ticket}", std::process::id()));
        let _foreign = preexisting.then(|| Group::create(candidate.clone()));
        let offered = leader.offer((ticket, 0), &mut gate, &mut errors);
        if moved_to.is_some() {
            assert!(offered.is_err(), "preparation must reject the unwatched parent");
            assert_eq!(candidate.try_exists().unwrap(), preexisting);
        } else {
            assert!(offered.unwrap().is_some());
            assert!(candidate.is_dir());
        }
        drop(gate);
        let status = leader.child.wait();
        leader.owned = false;
        drop(leader);
        assert_eq!(status.unwrap().code(), Some(if moved_to.is_some() { 125 } else { 0 }));
        assert_eq!(candidate.try_exists().unwrap(), preexisting);
    }
}
