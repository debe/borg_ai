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
    /// Open past the screen's end: macOS drops what nobody has read once the last one closes.
    _slave: fs::File,
    child: Child,
}

impl Terminal {
    fn start(cmd: Command) -> Self {
        Self::sized(cmd, 30)
    }

    fn sized(mut cmd: Command, rows: u16) -> Self {
        let (mut master, mut slave) = (-1, -1);
        let mut size = libc::winsize { ws_row: rows, ws_col: 100, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: fresh descriptor out-pointers, default name/termios and valid window size.
        let result = unsafe { libc::openpty(&raw mut master, &raw mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &raw mut size) };
        assert_eq!(result, 0);
        // SAFETY: openpty returned two new descriptors; each becomes a File exactly once.
        let (master, slave) = unsafe { (fs::File::from_raw_fd(master), fs::File::from_raw_fd(slave)) };
        let child = cmd.stdin(slave.try_clone().unwrap()).stdout(slave.try_clone().unwrap()).stderr(Stdio::inherit()).spawn().unwrap();
        Self { master, _slave: slave, child }
    }

    /// Whether the screen has written something, within `ms`.
    fn readable(&self, ms: i32) -> bool {
        let mut pfd = libc::pollfd { fd: self.master.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one writable pollfd, the descriptor remains open for the call.
        let ready = unsafe { libc::poll(&raw mut pfd, 1, ms) };
        assert!(ready >= 0, "{}", std::io::Error::last_os_error());
        ready > 0
    }

    fn frame(&mut self, expected: &str) -> String {
        let mut frame = String::new();
        let mut buffer = [0; 8192];
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let ready = self.readable(1500);
            assert!(Instant::now() < end, "waiting for {expected}: {frame}");
            if !ready {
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
                eprintln!("frame:\n{frame:?}");
                return frame;
            }
        }
    }

    fn keys(&mut self, bytes: &[u8]) {
        self.master.write_all(bytes).unwrap();
    }

    fn resize(&self, rows: u16) {
        let size = libc::winsize { ws_row: rows, ws_col: 100, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: TIOCSWINSZ only reads the live, initialised size of our own open terminal.
        assert_eq!(unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &raw const size) }, 0);
    }

    /// Whether the terminal echoes and collects lines, as a shell's does.
    fn cooked(&self) -> bool {
        // SAFETY: an all-zero termios is valid, and tcgetattr overwrites it.
        let mut modes: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: our own open terminal, a live out-pointer.
        assert_eq!(unsafe { libc::tcgetattr(self.master.as_raw_fd(), &raw mut modes) }, 0);
        modes.c_lflag & (libc::ICANON | libc::ECHO) == libc::ICANON | libc::ECHO
    }

    fn quit(&mut self) {
        self.keys(b"q");
        self.ended();
    }

    /// The screen ended by itself, successfully, and left the terminal as a shell expects it.
    fn ended(&mut self) {
        until("terminal quit", || self.child.try_wait().unwrap().is_some_and(|s| s.success()));
        assert!(self.cooked(), "echo and line input are back");
        // What it wrote is still there, or on its way through the kernel.
        let (mut rest, mut buffer) = (Vec::new(), [0; 8192]);
        while self.readable(500) {
            let n = self.master.read(&mut buffer).unwrap();
            rest.extend_from_slice(&buffer[..n]);
        }
        assert!(rest.ends_with(b"\x1b[?25h\x1b[?1049l"), "the cursor and the shell's screen are back: {}", String::from_utf8_lossy(&rest));
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A screen without what its jobs use at that moment (used.rs) and the room that takes beside other jobs.
fn without_use(screen: &str) -> String {
    let mut parts = screen.split(", uses ");
    let mut plain = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        plain.push_str(&part[part.find("  ").unwrap()..]);
    }
    // Columns are at least two spaces apart.
    while plain.contains("   ") {
        plain = plain.replace("   ", "  ");
    }
    plain
}

/// The line of `ticket` in a screen, with the time it shows in the middle.
fn assert_job(screen: &str, ticket: u64, state: &str, rest: &str) {
    let screen = &without_use(screen);
    let line = screen.lines().find(|l| l.trim_start_matches("\x1b[H").starts_with(&format!("J{ticket} "))).unwrap_or_else(|| panic!("no J{ticket}: {screen}"));
    let (time, tail) =
        line.split_once(state).unwrap_or_else(|| panic!("J{ticket} is not {state}: {line}")).1.split_once(rest).unwrap_or_else(|| panic!("{rest:?}: {line}"));
    assert!(time.trim().ends_with('s') && time.trim().starts_with(|c: char| c.is_ascii_digit()), "{line}: {tail}");
}

/// A screen whose job times and the space before them are gone: two screens are never taken at once. Neither is the line
/// with the load of the whole machine and what is available on it.
fn without_times(screen: &str) -> String {
    let word = |w: &str| if w.ends_with('s') && w.starts_with(|c: char| c.is_ascii_digit()) { "TIME".to_owned() } else { w.to_owned() };
    screen.lines().filter(|l| !l.contains(" reserved · ")).map(|l| l.split_whitespace().map(word).collect::<Vec<_>>().join(" ") + "\n").collect()
}

#[test]
fn a_job_shows_the_drone_that_queued_it_and_what_for() {
    let b = Boxed::new("top-drone");
    b.caps(1, 128);
    let now = i64::try_from(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()).unwrap();
    let presence = b.path("other-store/presence");
    fs::create_dir_all(&presence).unwrap();
    for (session, started) in [("s-first", 1), ("s-second", 2)] {
        let record = json!({
            "session":session, "harness":"claude", "engineer":"ann@example.com", "repo":"widgets", "collective":"default",
            "event":"prompt", "ms":now, "started":now + started,
        });
        fs::write(presence.join(format!("{session}.json")), record.to_string()).unwrap();
    }
    let queue = |name: &str, session: &str| {
        let mut cmd = b.command(&["schedule", "run", "--cpu", "1", "--memory-mib", "16", "--label", name]);
        cmd.env("CLAUDE_CODE_SESSION_ID", session)
            .args(["--", "/bin/sh", "-c", "touch $0; while [ ! -e $0.go ]; do sleep 0.02; done", name, "--password", "hunter2", "\x1b[31m"])
            .stdout(Stdio::null());
        cmd.spawn().unwrap()
    };
    let mut known = queue("api", "s-second");
    until("the first job", || b.work().join("api").exists());
    let mut unknown = queue("web", "s-gone");
    until("the second job", || b.rows().len() == 2);

    let once = screen(&b, &["--once"]);
    assert_job(&once, 1, "running", "  1 CPU  16 MB  widgets · claude #2  api: sh -c touch $0;");
    assert_job(&once, 2, "waiting", "  1 CPU  16 MB  work · claude  web: sh -c touch $0;");
    let status = String::from_utf8(success(b.command(&["schedule", "status"])).stdout).unwrap();
    assert_job(&status, 1, "running", "  1 CPU  16 MB  widgets · claude #2  api: sh -c touch $0;");
    let json = b.status();
    let (first, second) = (&json["running"][0], &json["waiting"][0]);
    assert_eq!((&first["drone"], &first["session"], &first["label"]), (&json!("widgets · claude #2"), &json!("s-second"), &json!("api")));
    assert_eq!((&second["drone"], &second["session"]), (&Value::Null, &json!("s-gone")));
    assert_eq!(first["dir"], json!(b.work().canonicalize().unwrap()));
    assert_eq!(first["command"], "sh -c touch $0; while [ ! -e $0.go ]; do sleep 0.02; done api --password [REDACTED] [31m");
    for text in [&once, &status, &json.to_string()] {
        assert!(!text.contains("hunter2") && !text.contains('\x1b'), "{text}");
    }
    let jobs = once.lines().filter(|l| l.starts_with('J')).collect::<String>();
    assert!(!jobs.contains("ann"), "a job is a drone's: {jobs}");

    for name in ["api", "web"] {
        fs::write(b.work().join(format!("{name}.go")), "").unwrap();
    }
    assert!(known.wait().unwrap().success() && unknown.wait().unwrap().success());
    // The same drones once the jobs are over.
    let mut term = Terminal::start(command(&b));
    term.keys(b"j");
    let ended = term.frame("J2 finished");
    let who = |ticket: &str| ended.lines().find(|l| l.contains(ticket)).unwrap_or_else(|| panic!("{ended}")).to_owned();
    assert!(who("J1 finished").contains("  widgets · claude #2  "), "{ended}");
    assert!(who("J2 finished").contains("  claude") && !who("J2 finished").contains("widgets"), "{ended}");
    term.quit();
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
    assert_eq!(without_times(&without_use(&once)), without_times(&without_use(&screen(&b, &[]))));
    assert_eq!(json, screen(&b, &["--json"]));
    assert_eq!(filtered, screen(&b, &["--dir", "."]));
    let mut term = Terminal::start(command(&b));
    let frame = term.frame("hidden: sh");
    for shown in [&once, &frame] {
        assert!(shown.contains("LOCAL JOBS  1 running  3 waiting"), "{shown}");
        assert!(shown.contains("1 of 1 reserved · ") && shown.contains("16 MB of 128 MB reserved · "), "{shown}");
        for (ticket, state, what) in [(1, "running", "same: sh -c echo"), (2, "waiting", "same: sh -c echo"), (3, "waiting", "sh -c echo")] {
            assert_job(shown, ticket, state, &format!("  1 CPU  16 MB  work  {what}"));
        }
        assert_job(shown, 4, "waiting", "  1 CPU  16 MB  work  hidden: sh");
        assert!(!shown.contains(" more"), "a line that says one more takes the place of that one: {shown}");
    }
    b.release("one", one);
    let promoted = term.frame("J2 running");
    assert_job(&promoted, 2, "running", "  1 CPU  16 MB  work  same: sh");
    assert_job(&promoted, 4, "waiting", "  1 CPU  16 MB  work  hidden: sh");
    assert!(!promoted.contains("J1 "));
    b.release("two", two);
    b.release("three", three);
    b.release("four", four);
    assert!(term.frame("").contains("no drones yet"));
    term.quit();
    assert!(!screen(&b, &["--once"]).contains("LOCAL JOBS"));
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
    let ticket = "  1 CPU  16 MB  work  compile: sh -c echo";
    for args in [&[][..], &["--once"], &["--json"], &["--dir", "."]] {
        let out = top().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(err(&out).starts_with(diagnostic), "{}", err(&out));
        if args.is_empty() || args == ["--once"] {
            let stdout = String::from_utf8(out.stdout).unwrap();
            assert_eq!(stdout.lines().count(), 3, "{stdout}");
            assert!(stdout.starts_with("LOCAL JOBS  1 running  0 waiting\n"), "{stdout}");
            assert_job(&stdout, 1, "running", ticket);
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
    assert!(without_use(&broken).contains(ticket) && !broken.contains(text), "{broken:?}");
    assert!(!broken.contains("\x1b[1m"), "NO_COLOR must also apply to job rows");
    let rows = broken.trim_start_matches("\x1b[H").trim_end_matches("\x1b[J").split_terminator("\x1b[K");
    assert!(rows.clone().count() <= 30 && rows.map(|l| l.trim_start_matches(['\r', '\n'])).all(|l| l.chars().count() <= 100), "{broken:?}");
    assert_eq!(fs::read(&log).unwrap(), unread, "no view showed or acknowledged the message");

    fs::remove_file(config).unwrap();
    let recovered = term.frame(text);
    assert!(without_use(&recovered).contains(ticket) && !recovered.contains(diagnostic), "{recovered:?}");
    term.quit();
    b.release("worker", job);
    assert_eq!(borg::msg::lines(&home).into_iter().filter(|l| matches!(l, borg::msg::Line::Seen(_))).count(), 1);
}

/// Down, a byte at a time: a slow connection may split what a key sends.
const SPLIT_DOWN: [&[u8]; 3] = [b"\x1b", b"[", b"B"];

#[test]
fn the_jobs_view_scrolls_to_every_job_and_leaves_messages_unread() {
    let b = Boxed::new("top-jobs-view");
    b.caps(1, 128);
    let names = ["one", "two", "three", "four", "five", "six"];
    let start = |i: usize| {
        let child = b.running(names[i], Some(names[i]));
        until("the job queued", || b.state("queue.json").exists() && b.rows().len() == i + 1);
        child
    };
    let mut jobs: Vec<Child> = (0..5).map(start).collect();
    let mut term = Terminal::sized(command(&b), 6);
    let collapsed = term.frame("+2 more  j all jobs");
    assert!(collapsed.contains("J3 ") && !collapsed.contains("J4 "), "{collapsed}");
    assert!(!term.cooked(), "keys arrive one by one");

    // A line each for the count, both resources and the keys.
    term.resize(7);
    term.keys(b"j");
    let first = term.frame("1-3 of 5");
    assert!(first.contains("1 of 1 reserved") && first.contains("J1 ") && first.contains("J3 ") && !first.contains("borg top "), "{first}");
    for byte in SPLIT_DOWN {
        term.keys(byte);
        std::thread::sleep(Duration::from_millis(50));
    }
    let second = term.frame("2-4 of 5");
    assert!(!second.contains("J1 ") && second.contains("J4 "), "{second}");
    term.keys(b"\x1b[15~\x1b[6~");
    assert!(term.frame("3-5 of 5").contains("five: sh"));
    term.keys(b"\x1bOA");
    term.frame("2-4 of 5");
    term.keys(b"\x1b[H");
    term.frame("1-3 of 5");
    term.keys(b"\x1b[F");
    term.frame("3-5 of 5");

    let text = "Please review the build";
    success(b.command(&["tell", "--from", "fixture-sender", "engineer", text]));
    let home = b.path("other-store");
    let seen = || borg::msg::lines(&home).into_iter().filter(|l| matches!(l, borg::msg::Line::Seen(_))).count();
    // A job queued after the message shows, so the screen has read the message too.
    jobs.push(start(5));
    assert!(!term.frame("3-5 of 6").contains(text));
    assert_eq!(seen(), 0, "a view without messages acknowledges none");
    term.resize(30);
    let all = term.frame("J6 ");
    assert!(all.contains("J1 ") && !all.contains(" of 6") && all.contains("j back  q quit") && !all.contains(text), "{all}");
    assert_eq!(seen(), 0);
    term.keys(b"j");
    assert!(term.frame(text).contains("j all jobs  q quit"));
    assert_eq!(seen(), 1, "back on the screen that shows it");
    term.keys(b"\x1b");
    term.ended();

    // An interrupt ends the jobs view as it ends the other one.
    let mut term = Terminal::start(command(&b));
    term.frame("J6 ");
    term.keys(b"j");
    term.frame("j back  q quit");
    // SAFETY: signals only our own spawned child, which nobody has waited for yet.
    assert_eq!(unsafe { libc::kill(libc::pid_t::try_from(term.child.id()).unwrap(), libc::SIGINT) }, 0);
    term.ended();
    for (name, job) in names.iter().zip(jobs) {
        b.release(name, job);
    }
}

/// Finished jobs show only in the jobs view, below the live ones, as soon as they end.
#[test]
fn the_jobs_view_lists_finished_jobs_and_no_other_screen_does() {
    let b = Boxed::new("top-finished");
    b.caps(1, 128);
    let run = |label: &str, script: &str| {
        let args = ["schedule", "run", "--cpu", "1", "--memory-mib", "16", "--label", label, "--", "/bin/sh", "-c", script];
        b.command(&args).output().unwrap().status.code()
    };
    let mut term = Terminal::sized(command(&b), 12);
    term.frame("no drones yet");
    term.keys(b"j");
    term.frame("no local jobs, and none recorded yet");
    assert_eq!((run("first", "exit 0"), run("second", "exit 3")), (Some(0), Some(3)));
    let alone = term.frame("J2 failed (3)");
    let at = |frame: &str, text: &str| frame.find(text).unwrap_or_else(|| panic!("no {text}: {frame}"));
    assert!(at(&alone, "J2 failed (3)") < at(&alone, "J1 finished"), "{alone}");
    assert!(alone.contains("  1 CPU  16 MB  ") && alone.contains("first: sh") && alone.contains("LOCAL JOBS  0 running  0 waiting"), "{alone}");
    assert!(!screen(&b, &["--once"]).contains("LOCAL JOBS"));

    let live = b.running("live", Some("live"));
    let both = term.frame("live: sh");
    assert!(at(&both, "J3 ") < at(&both, "J2 failed") && both.contains("0 waiting") && both.contains("1 of 1 reserved"), "{both}");
    let once = screen(&b, &["--once"]);
    assert!(once.contains("J3 ") && !once.contains("J2 ") && !once.contains("ago"), "{once}");
    term.keys(b"j");
    let normal = term.frame("j all jobs");
    assert!(normal.contains("J3 ") && !normal.contains("J2 ") && !normal.contains("J1 "), "{normal}");
    term.resize(6);
    term.keys(b"j");
    term.frame("1-2 of 3");
    term.quit();
    b.release("live", live);
}
