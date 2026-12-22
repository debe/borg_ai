//! Read real terminal frames, not a second invocation of the text renderer. No fast path or
//! test-only refresh rate: the running screen must notice promotions and cleanup itself.

use std::io::{Read as _, Write as _};
use std::os::fd::{AsRawFd as _, FromRawFd as _};

use super::*;

fn command(b: &Boxed) -> Command {
    let mut cmd = b.command(&["top"]);
    cmd.env_remove("BORG_CONFIG");
    cmd
}

fn screen(b: &Boxed, args: &[&str]) -> String {
    let mut cmd = command(b);
    cmd.args(args);
    String::from_utf8(success(cmd).stdout).unwrap()
}

struct Terminal {
    master: fs::File,
    child: Child,
}

impl Terminal {
    fn start(mut cmd: Command) -> Self {
        let (mut master, mut slave) = (-1, -1);
        let mut size = libc::winsize { ws_row: 30, ws_col: 100, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: fresh descriptor out-pointers, default name/termios and valid window size.
        let result = unsafe { libc::openpty(&raw mut master, &raw mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &raw mut size) };
        assert_eq!(result, 0);
        // SAFETY: openpty returned two new descriptors; each becomes a File exactly once.
        let (master, slave) = unsafe { (fs::File::from_raw_fd(master), fs::File::from_raw_fd(slave)) };
        let child = cmd.stdin(slave.try_clone().unwrap()).stdout(slave).stderr(Stdio::inherit()).spawn().unwrap();
        Self { master, child }
    }

    fn frame(&mut self, expected: &str) -> String {
        let mut frame = String::new();
        let mut buffer = [0; 8192];
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let mut pfd = libc::pollfd { fd: self.master.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one writable pollfd, the descriptor remains open for the call.
            let ready = unsafe { libc::poll(&raw mut pfd, 1, 1500) };
            assert!(ready >= 0 && Instant::now() < end, "waiting for {expected}: {frame}");
            if ready == 0 {
                continue;
            }
            let n = self.master.read(&mut buffer).unwrap();
            assert_ne!(n, 0, "unexpected EOF: {frame}");
            frame.push_str(&String::from_utf8_lossy(&buffer[..n]));
            if let Some(i) = frame.rfind("\x1b[H") {
                frame.drain(..i);
            }
            let matches = if expected.is_empty() { !frame.contains("LOCAL JOBS") } else { frame.contains(expected) };
            if frame.contains("\x1b[J") && matches {
                eprintln!("100x30 frame:\n{frame:?}");
                return frame;
            }
        }
    }

    fn quit(&mut self) {
        self.master.write_all(b"q").unwrap();
        until("terminal quit", || self.child.try_wait().unwrap().is_some_and(|s| s.success()));
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn live_and_once_show_only_local_tickets_and_preserve_json_and_directory_views() {
    let b = Boxed::new("top");
    b.caps(1, 128);
    let json = screen(&b, &["--json"]);
    let filtered = screen(&b, &["--dir", "."]);
    assert!(!screen(&b, &[]).contains("LOCAL JOBS"));
    assert!(!b.path(STATE).exists());
    let one = b.running("one", Some("same"));
    until("first", || b.work().join("one").exists());
    let two = b.running("two", Some("same"));
    until("second", || b.rows().len() == 2);
    let three = b.running("three", None);
    until("third", || b.rows().len() == 3);
    let four = b.running("four", Some("hidden"));
    until("overflow", || b.rows().len() == 4);
    let once = screen(&b, &["--once"]);
    assert_eq!(once, screen(&b, &[]));
    assert_eq!(json, screen(&b, &["--json"]));
    assert_eq!(filtered, screen(&b, &["--dir", "."]));
    let mut term = Terminal::start(command(&b));
    let frame = term.frame("+1 more");
    for visible in ["LOCAL JOBS  1 running  3 waiting", "J1 running 1 CPU 16 MiB same", "J2 waiting 1 CPU 16 MiB same", "J3 waiting 1 CPU 16 MiB -", "+1 more"]
    {
        assert!(once.contains(visible) && frame.contains(visible), "{visible}: {once} {frame}");
    }
    assert!(!once.contains("hidden") && !frame.contains("hidden"));
    b.release("one", one);
    let promoted = term.frame("J2 running 1 CPU 16 MiB same");
    assert!(promoted.contains("J4 waiting 1 CPU 16 MiB hidden") && !promoted.contains("J1 running"));
    b.release("two", two);
    b.release("three", three);
    b.release("four", four);
    assert!(term.frame("").contains("no drones yet"));
    term.quit();
    assert!(!screen(&b, &[]).contains("LOCAL JOBS"));
    fs::write(b.state("queue.json"), "!").unwrap();
    assert!(screen(&b, &["--once"]).contains("LOCAL JOBS unavailable"));
    assert_eq!(json, screen(&b, &["--json"]));
    assert_eq!(filtered, screen(&b, &["--dir", "."]));
}

#[test]
fn malformed_collectives_keep_local_jobs_and_leave_unshown_messages_unread() {
    let b = Boxed::new("top-broken-config");
    b.caps(1, 128);
    let text = "Please review the build";
    success(b.command(&["tell", "--from", "fixture-sender", "engineer", text]));
    let home = b.path("other-store");
    let log = borg::msg::path(&home);
    let unread = fs::read(&log).unwrap();
    let job = b.running("worker", Some("compile"));
    until("worker started", || b.work().join("worker").is_file());
    let config = b.work().join("collectives.json");
    fs::write(&config, "{").unwrap();
    let top = || {
        let mut cmd = command(&b);
        cmd.env("BORG_CONFIG", "collectives.json");
        cmd
    };
    let diagnostic = "borg top: collectives.json: EOF while parsing an object";
    let ticket = "J1 running 1 CPU 16 MiB compile";
    for args in [&[][..], &["--once"], &["--json"], &["--dir", "."]] {
        let out = top().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(err(&out).starts_with(diagnostic), "{}", err(&out));
        if args.is_empty() || args == ["--once"] {
            let stdout = String::from_utf8(out.stdout).unwrap();
            assert_eq!(stdout.lines().collect::<Vec<_>>(), ["LOCAL JOBS  1 running  0 waiting", ticket]);
        } else {
            assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        }
    }
    let mut filtered = top();
    filtered.args(["--dir", "."]);
    let mut filtered = Terminal::start(filtered);
    assert!(!filtered.frame(diagnostic).contains("LOCAL JOBS"));
    filtered.quit();

    let mut term = Terminal::start(top());
    let broken = term.frame(diagnostic);
    assert!(broken.contains(ticket) && !broken.contains(text), "{broken:?}");
    assert!(!broken.contains("\x1b[1m"), "NO_COLOR must also apply to job rows");
    let rows = broken.trim_start_matches("\x1b[H").trim_end_matches("\x1b[J").split_terminator("\x1b[K");
    assert!(rows.clone().count() <= 30 && rows.map(|l| l.trim_start_matches(['\r', '\n'])).all(|l| l.chars().count() <= 100), "{broken:?}");
    assert_eq!(fs::read(&log).unwrap(), unread, "no view showed or acknowledged the message");

    fs::remove_file(config).unwrap();
    let recovered = term.frame(text);
    assert!(recovered.contains(ticket) && !recovered.contains(diagnostic), "{recovered:?}");
    term.quit();
    b.release("worker", job);
    assert_eq!(borg::msg::lines(&home).into_iter().filter(|l| matches!(l, borg::msg::Line::Seen(_))).count(), 1);
}
