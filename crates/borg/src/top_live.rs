//! `borg top` on a terminal: one live screen, Unix top style. It redraws every second in the terminal's
//! alternate screen, fits the window, and quits on `q`, Esc or Ctrl-C with the terminal as it was.
//!
//! Under the header, a line on borg itself when it has news (top.rs `version_line`: a newer release, a
//! member on another mesh protocol), then the local jobs (jobs.rs). The screen per collective: a header with the drones by state, then the drones as a table with what
//! each is doing and its unread messages, its lesson selection line (top.rs `Selection`) when it has
//! one, its hand-offs not taken yet, then the collective's last few messages. `frame` is pure over its inputs (`Coll`); `run` is
//! the terminal around it, and acknowledges the messages to the engineer a frame showed when no
//! session runs it (`acknowledge_shown`, top.rs `engineer_looks`). `j` changes to a screen of jobs alone
//! (jobs.rs `Place`), then the finished ones, which shows no message and so acknowledges none. Piped or with `--once` / `--json`,
//! `borg top` prints once instead (top.rs).
//!
//! Costs: O(jobs + drones) per frame, besides each collective's recent messages. A gathering reads the
//! scheduler's queue and policy once and each live job's process at most once (schedule/board.rs), and the
//! tail of the finished jobs only when their file changed (schedule/journal/recent.rs); the
//! collectives' own part (top.rs `gather`) reads their stores, and collectives.json again for each of them.
//! A key (keys.rs) redraws what the last gathering read and reads nothing itself.

use std::collections::HashSet;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::clock::ago;
use crate::collective::Share;
use crate::msg::Message;
use crate::presence::State;
use crate::schedule::{Board, Past, Recent, Watch};
use crate::top::{self, Drone, Inbox};

mod jobs;
mod keys;

use jobs::Place;
pub(crate) use jobs::printed;
use keys::{Action, Keys};

/// One collective's data for a frame.
pub struct Coll {
    pub name: String,
    /// Its store, where the messages the frame shows the engineer are acknowledged.
    pub home: PathBuf,
    pub share: Share,
    pub drones: Vec<Drone>,
    pub inbox: Inbox,
    /// Its lesson selection line (top.rs `selection_line`), when `borg top` shows one.
    pub select: Option<String>,
    /// Its hand-offs not taken yet, a line each (handoff/ `top_lines`).
    pub handoffs: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum St {
    Plain,
    Bold,
    Dim,
    Head,
    Green,
    Cyan,
    Yellow,
}

impl St {
    fn code(self) -> &'static str {
        match self {
            St::Plain => "",
            St::Bold => "\x1b[1m",
            St::Dim => "\x1b[2m",
            St::Head => "\x1b[7m",
            St::Green => "\x1b[32m",
            St::Cyan => "\x1b[36m",
            St::Yellow => "\x1b[33m",
        }
    }
}

/// One screen line of styled pieces.
#[derive(Default)]
struct Ln(Vec<(St, String)>);

impl Ln {
    fn add(mut self, st: St, s: impl Into<String>) -> Self {
        self.0.push((st, s.into()));
        self
    }

    fn len(&self) -> usize {
        self.0.iter().map(|(_, s)| s.chars().count()).sum()
    }

    /// At most `w` columns, a cut piece ending in `…`; a `Head` line is padded to `w` (a full bar).
    fn render(&self, w: usize, color: bool) -> String {
        let mut out = String::new();
        let mut left = w;
        let total = self.len();
        for (st, s) in &self.0 {
            if left == 0 {
                break;
            }
            let n = s.chars().count();
            let text: String =
                if n <= left && !(total > w && n == left) { s.clone() } else { s.chars().take(left.saturating_sub(1)).collect::<String>() + "…" };
            left -= text.chars().count().min(left);
            if color && *st != St::Plain {
                out.push_str(st.code());
                out.push_str(&text);
                out.push_str("\x1b[0m");
            } else {
                out.push_str(&text);
            }
        }
        if self.0.first().is_some_and(|(st, _)| *st == St::Head) && left > 0 {
            let pad = " ".repeat(left);
            out.push_str(&if color { format!("{}{pad}\x1b[0m", St::Head.code()) } else { pad });
        }
        out
    }

    /// Whether `render(w)` shows any of the line's last `n` columns: all of them when the line fits,
    /// else those before the `…` it is cut at (top.rs `shows_last`: `render` cuts as top.rs `cut`).
    fn shows_last(&self, n: usize, w: usize) -> bool {
        top::shows_last(self.len(), n, w)
    }
}

/// Local wall-clock time of `ms` as HH:MM:SS.
fn clock(ms: i64) -> String {
    let Some(tm) = crate::clock::local(ms) else { return "--:--:--".into() };
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Display: the columns of a drone's label in the table: a name, a repo and a harness of common length.
const LABEL: usize = 34;

fn pad(s: &str, n: usize) -> String {
    let c = s.chars().count();
    if c > n { s.chars().take(n.saturating_sub(1)).collect::<String>() + "…" } else { format!("{s}{}", " ".repeat(n - c)) }
}

/// A drone's state word and its colour.
fn state_style(s: &str) -> St {
    match s {
        "working" => St::Green,
        "waiting" => St::Cyan,
        "idle" | "paused" => St::Yellow,
        _ => St::Dim,
    }
}

/// The first line of `s` worth reading: no blank line, no bare `<tag>` line (a woken turn's notification).
fn first_line(s: &str) -> String {
    let tag = |l: &str| l.starts_with('<') && l.ends_with('>') && !l.contains(' ');
    let words = |l: &str| l.split_whitespace().collect::<Vec<_>>().join(" ");
    s.lines().map(str::trim).find(|l| !l.is_empty() && !tag(l)).map(words).unwrap_or_default()
}

/// What a drone's last prompt asked, a woken turn's notification as such.
fn doing(prompt: &str) -> String {
    match first_line(prompt) {
        s if s.is_empty() && !prompt.trim().is_empty() => "(woken for work)".into(),
        s => s,
    }
}

type Size = (usize, usize);
type Shown<'a> = Vec<(usize, &'a Message)>;

struct Frame<'a> {
    lines: Vec<Ln>,
    shown: Shown<'a>,
}

/// The screen: at most `h` lines of at most `w` columns, and per collective (its index in `cs`) the
/// messages its lines show: those within the height whose line, cut to the width, still shows some of
/// its text: a line cut before the text names only who wrote to whom, and `run` acknowledges what the
/// engineer read, as msg.rs `deliver` shows a drone at least the start of a message's text. Both
/// the version notice and local jobs occupy space before any message line is numbered.
pub fn frame<'a>(cs: &'a [Coll], header: (Option<&str>, Option<&Board>), now: i64, size: Size, color: bool) -> (Vec<String>, Shown<'a>) {
    let (w, h) = size;
    let (version, jobs) = header;
    let jobs = jobs.filter(|b| b.has_news());
    let mut lines = vec![headline(cs, jobs.is_some(), now, w)];
    if let Some(v) = version {
        lines.push(Ln::default().add(St::Yellow, v));
    }
    if let Some(b) = jobs {
        lines.extend(jobs::section(b, lines.len(), size));
    }
    if cs.is_empty() {
        lines.push(Ln::default());
        lines.push(Ln::default().add(St::Dim, "no drones yet: sessions show here once their hooks run (borg setup wires them)"));
    }
    let mut frame = Frame { lines, shown: Vec::new() };
    for (i, c) in cs.iter().enumerate() {
        if frame.lines.len() >= h {
            break;
        }
        board(&mut frame.lines, c, now);
        frame.messages(i, c, now, size);
    }
    (frame.lines.iter().take(h).map(|l| l.render(w, color)).collect(), frame.shown)
}

fn error_frame(error: &str, jobs: Option<&Board>, size: Size, color: bool) -> Vec<String> {
    let Some(jobs) = jobs.filter(|b| b.has_news()) else { return vec![error.to_owned()] };
    let (w, h) = size;
    std::iter::once(Ln::default().add(St::Plain, error)).chain(jobs::section(jobs, 1, size)).take(h).map(|l| l.render(w, color)).collect()
}

fn headline(cs: &[Coll], jobs: bool, now: i64, w: usize) -> Ln {
    let all: Vec<&Drone> = cs.iter().flat_map(|c| &c.drones).collect();
    let count = |s: State| all.iter().filter(|d| d.state == s && !d.paused).count();
    let head = Ln::default()
        .add(St::Bold, format!("borg top {}", clock(now)))
        .add(St::Plain, format!("   {} drone(s): ", all.len()))
        .add(St::Green, format!("{} working ", count(State::Working)))
        .add(St::Cyan, format!("{} waiting ", count(State::Waiting)))
        .add(St::Yellow, format!("{} idle ", count(State::Idle)))
        .add(St::Dim, format!("{} ended", count(State::Ended)));
    let hints = if jobs { &["j all jobs  q quit", "q quit"][..] } else { &["q quit"] };
    let gap = |hint: &str| w.saturating_sub(head.len() + hint.len());
    match hints.iter().find(|hint| gap(hint) >= 2) {
        Some(hint) => {
            let gap = gap(hint);
            head.add(St::Plain, " ".repeat(gap)).add(St::Dim, *hint)
        }
        None => head,
    }
}

fn board(lines: &mut Vec<Ln>, c: &Coll, now: i64) {
    lines.push(Ln::default());
    let share = if c.share == Share::Team { "team" } else { "local" };
    lines.push(Ln::default().add(St::Head, format!(" {} ", c.name)).add(St::Head, format!("· {share} · {} drone(s)", c.drones.len())));
    lines.push(Ln::default().add(
        St::Bold,
        format!(
            "  {}{}{}{}{}{}{}",
            pad("#", 4),
            pad("DRONE", LABEL + 1),
            pad("ON", top::HOST_CHARS + 1),
            pad("STATE", 13),
            pad("WAKE", 7),
            pad("IDLE", 6),
            pad("MSG", 5)
        ) + "DOING",
    ));
    let mut rows: Vec<&Drone> = c.drones.iter().collect();
    rows.sort_by_key(|d| (d.state == State::Ended, d.number));
    for d in rows {
        lines.push(drone_row(c, d, now));
    }
    if let Some(l) = &c.select {
        lines.push(Ln::default().add(St::Bold, "  SELECTION ").add(St::Dim, l.as_str()));
    }
    if !c.handoffs.is_empty() {
        lines.push(Ln::default().add(St::Bold, "  HAND-OFFS").add(St::Dim, format!("  {} not taken (borg handoff)", c.handoffs.len())));
        for l in &c.handoffs {
            lines.push(Ln::default().add(St::Plain, "  ").add(St::Cyan, l.as_str()));
        }
    }
}

fn drone_row(c: &Coll, d: &Drone, now: i64) -> Ln {
    let word = if d.paused { "paused" } else { d.state.name() };
    let host = c.inbox.names.host_cell(&d.node, top::HOST_CHARS);
    let ended = d.state == State::Ended;
    Ln::default()
        .add(St::Plain, "  ")
        .add(St::Dim, pad(&d.number.to_string(), 4))
        .add(if ended { St::Dim } else { St::Bold }, pad(&d.designation, LABEL))
        .add(St::Plain, " ")
        .add(St::Dim, pad(&host, top::HOST_CHARS))
        .add(St::Plain, " ")
        .add(state_style(word), pad(&format!("● {word}"), 13))
        .add(if c.inbox.listen.contains_key(&d.p.session) { St::Cyan } else { St::Dim }, pad(top::wake_cell(&c.inbox, d), 7))
        .add(St::Dim, pad(&ago(now - d.p.ms), 6))
        .add(if c.inbox.unread.get(&d.p.session).is_some_and(|n| *n > 0) { St::Cyan } else { St::Dim }, pad(&top::unread_cell(&c.inbox, d), 5))
        .add(if ended { St::Dim } else { St::Plain }, doing(&d.p.prompt))
}

impl<'a> Frame<'a> {
    fn messages(&mut self, i: usize, c: &'a Coll, now: i64, size: Size) {
        let (w, h) = size;
        if c.inbox.recent.is_empty() || self.lines.len() >= h {
            return;
        }
        self.lines.push(Ln::default().add(St::Bold, "  MESSAGES").add(St::Dim, format!("  {} in the last day", c.inbox.day)));
        for m in c.inbox.recent.iter().take(h - self.lines.len()) {
            let st = if m.asks() { St::Cyan } else { St::Plain };
            let whole = top::message_line(&c.drones, &c.inbox.names, &c.inbox.here, m);
            // The columns of its text, which `message_line` ends with (none when it does not, so
            // that only a line shown whole counts).
            let text = if whole.ends_with(m.text.as_str()) { m.text.chars().count() } else { 0 };
            let line = Ln::default().add(St::Plain, "  ").add(St::Dim, pad(&ago(now - m.ms), 6)).add(st, whole);
            if line.shows_last(text, w) {
                self.shown.push((i, m));
            }
            self.lines.push(line);
        }
    }
}

/// Acknowledges the messages to the engineer a frame of `cs` showed (`shown`, `frame`'s) as the
/// engineer of the repo at `cwd` (top.rs `acknowledge`; `acked`: the ids this screen already passed
/// on), only when the engineer is the one looking: `caller` (msg.rs `caller`) finds no session over the
/// drones of `cs` (top.rs `engineer_looks`), as the printed screen and `borg inbox` decide. A harness
/// may run a drone's commands on a pseudo-terminal, where a plain `borg top` is this screen.
fn acknowledge_shown(
    cs: &[Coll],
    shown: &[(usize, &Message)],
    cwd: &str,
    caller: impl Fn(&[Drone]) -> Result<Option<(String, &'static str)>, crate::msg::MsgError>,
    acked: &mut HashSet<String>,
    now: i64,
) {
    if shown.is_empty() || !top::engineer_looks(caller, cs.iter().map(|c| c.drones.as_slice())) {
        return;
    }
    for (i, c) in cs.iter().enumerate() {
        let mine: Vec<&Message> = shown.iter().filter(|(j, _)| *j == i).map(|(_, m)| *m).collect();
        top::acknowledge(&c.home, cwd, &mine, acked, now);
    }
}

// ---------------------------------------------------------------- the terminal

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(sig: libc::c_int) {
    if sig != libc::SIGWINCH {
        STOP.store(true, Ordering::SeqCst);
    }
}

/// Writes to the terminal at once. One that is gone is an error, not the panic of `print!`.
fn put(text: &str) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

/// The terminal while the screen runs: alternate screen, no cursor, keys unbuffered and unechoed.
/// Dropping it puts everything back.
struct Term {
    saved: Option<libc::termios>,
}

impl Term {
    fn enter() -> Term {
        let mut saved = None;
        if std::io::stdin().is_terminal() {
            // SAFETY: `libc::termios` is a plain struct of integer fields and integer arrays, so all-zero
            // bytes are a valid value; `tcgetattr` overwrites it before it is read.
            let mut t: libc::termios = unsafe { std::mem::zeroed() };
            // SAFETY: `t` is a live, correctly typed local that outlives the call; fd 0 is a terminal
            // (checked above), and on failure the struct is not used.
            if unsafe { libc::tcgetattr(0, &mut t) } == 0 {
                saved = Some(t);
                t.c_lflag &= !(libc::ICANON | libc::ECHO);
                t.c_cc[libc::VMIN] = 0;
                t.c_cc[libc::VTIME] = 0;
                // SAFETY: `t` is a live `termios` that `tcgetattr` filled; `tcsetattr` only reads it.
                unsafe { libc::tcsetattr(0, libc::TCSANOW, &t) };
            }
        }
        for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGWINCH] {
            // SAFETY: `libc::sigaction` holds a handler address, a `sigset_t` bit set, integer flags and an
            // optional restorer pointer; all-zero is valid (empty mask, no flags, no restorer).
            let mut sa: libc::sigaction = unsafe { std::mem::zeroed() };
            sa.sa_sigaction = on_signal as *const () as usize;
            // SAFETY: `sa` is a live, fully initialised local; a null old-action pointer is allowed.
            // `on_signal` is an `extern "C" fn(c_int)` matching `sa_handler` (no SA_SIGINFO) and only
            // does an atomic store, which is async-signal-safe.
            unsafe { libc::sigaction(sig, &sa, std::ptr::null_mut()) };
        }
        let _ = put("\x1b[?1049h\x1b[?25l");
        Term { saved }
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        let _ = put("\x1b[0m\x1b[?25h\x1b[?1049l");
        if let Some(t) = self.saved {
            // SAFETY: `t` is a live copy of the `termios` that `tcgetattr` returned; `tcsetattr` only
            // reads it.
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &t) };
        }
    }
}

fn size() -> Size {
    // SAFETY: `libc::winsize` is four `c_ushort` fields, so all-zero bytes are a valid value.
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: TIOCGWINSZ takes a `*mut winsize`, and `ws` is a live, correctly typed local that outlives
    // the call; the ioctl writes only that struct.
    if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col > 0 && ws.ws_row > 0 {
        (ws.ws_col as usize, ws.ws_row as usize)
    } else {
        (100, 30)
    }
}

fn draw(lines: &[String]) -> std::io::Result<()> {
    let mut out = String::from("\x1b[H");
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            out.push_str("\r\n");
        }
        out.push_str(l);
        out.push_str("\x1b[K");
    }
    out.push_str("\x1b[J");
    put(&out)
}

/// What one gathering read. The jobs, live and finished, are None with `--dir`, which shows none.
struct Data {
    colls: Result<(Vec<Coll>, Option<String>), String>,
    jobs: Option<(Board, Past)>,
}

impl Data {
    fn gather(dir: Option<&str>, recent: &mut Recent, watch: &mut Watch) -> Self {
        let now = crate::learn::now_ms();
        let colls = top::gather(dir, now).map_err(|e| format!("borg top: {e}"));
        let drones = || colls.iter().flat_map(|(cs, _)| cs).flat_map(|c| &c.drones);
        let jobs = dir.is_none().then(|| (crate::schedule::board(drones(), watch), recent.past(drones(), now)));
        Self { colls, jobs }
    }
}

/// What the screen keeps from one frame to the next.
struct Screen {
    color: bool,
    /// Whose messages a frame acknowledges (top.rs `engineer_dir`), and those it already did.
    cwd: String,
    acked: HashSet<String>,
    /// Where the jobs-only view stands, while it is open.
    place: Option<Place>,
}

impl Screen {
    fn lines(&mut self, data: &Data, size: Size) -> Vec<String> {
        if let (Some(place), Some((jobs, past))) = (&mut self.place, &data.jobs) {
            return place.screen(jobs, past, data.colls.as_ref().err().map(String::as_str), size, self.color);
        }
        let jobs = data.jobs.as_ref().map(|(live, _)| live);
        match &data.colls {
            Ok((cs, version)) => {
                let now = crate::learn::now_ms();
                let (lines, shown) = frame(cs, (version.as_deref(), jobs), now, size, self.color);
                acknowledge_shown(cs, &shown, &self.cwd, crate::msg::caller, &mut self.acked, now);
                lines
            }
            Err(e) => error_frame(e, jobs, size, self.color),
        }
    }

    /// Opens the jobs-only view at its top, or closes it.
    fn toggle(&mut self) {
        self.place = if self.place.is_none() { Some(Place::default()) } else { None };
    }
}

/// Display: how old what the live screen shows may get before it gathers again.
const REFRESH: Duration = Duration::from_secs(1);

/// The live screen until the engineer quits.
pub fn run(dir: Option<&str>) -> i32 {
    let mut screen = Screen { color: std::env::var_os("NO_COLOR").is_none(), cwd: top::engineer_dir(dir), acked: HashSet::new(), place: None };
    let term = Term::enter();
    let mut keys = Keys::new(term.saved.is_some());
    let (mut recent, mut watch) = (Recent::new(), Watch::default());
    let mut data = Data::gather(dir, &mut recent, &mut watch);
    let mut due = Instant::now() + REFRESH;
    while !STOP.load(Ordering::SeqCst) {
        if draw(&screen.lines(&data, size())).is_err() {
            break;
        }
        match keys.next(due) {
            Action::Refresh => {
                data = Data::gather(dir, &mut recent, &mut watch);
                due = Instant::now() + REFRESH;
            }
            Action::Redraw => {}
            Action::Quit => break,
            Action::Jobs if data.jobs.is_some() => screen.toggle(),
            Action::Jobs => {}
            Action::Scroll(by) => {
                if let Some(place) = &mut screen.place {
                    place.scroll(by);
                }
            }
        }
    }
    drop(term);
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_fits_its_width_and_a_head_bar_fills_it() {
        let l = Ln::default().add(St::Bold, "abcdef").add(St::Plain, "ghij");
        assert_eq!(l.render(20, false), "abcdefghij");
        assert_eq!(l.render(10, false), "abcdefghij");
        assert_eq!(l.render(7, false), "abcdef…");
        assert_eq!(l.render(4, false), "abc…");
        assert_eq!(Ln::default().add(St::Head, " g7 ").render(8, false), " g7     ");
        assert_eq!(l.render(7, true), "\x1b[1mabcdef\x1b[0m…");
        // The last 4 columns ("ghij"): whole at 10, "g" at 8, none at 7 (the cut's `…` is not one).
        assert!(l.shows_last(4, 10) && l.shows_last(4, 8) && !l.shows_last(4, 7) && !l.shows_last(4, 0));
        assert!(l.shows_last(0, 10) && !l.shows_last(0, 9), "no columns show only on a line that fits");
    }

    #[test]
    fn the_screen_fits_the_window_and_counts_the_drones() {
        let cs = vec![Coll {
            name: "corp".into(),
            home: PathBuf::new(),
            share: Share::Team,
            drones: crate::top::tests_fixture(),
            inbox: crate::top::tests_inbox(),
            select: None,
            handoffs: Vec::new(),
        }];
        let f = frame(&cs, (None, None), 10_000_000, (100, 6), false).0;
        assert_eq!(f.len(), 6, "{f:#?}");
        assert!(f.iter().all(|l| l.chars().count() <= 100), "{f:#?}");
        assert!(frame(&cs, (None, None), 10_000_000, (40, 6), false).0.iter().all(|l| l.chars().count() <= 40));
        assert!(f[0].contains("3 drone(s): 0 working 1 waiting 1 idle 0 ended") && f[0].ends_with("q quit"), "{}", f[0]);
        assert!(f[2].starts_with(" corp · team · 3 drone(s)"), "{}", f[2]);
        assert!(f[4].contains("Alice · borg-ai · claude") && f[4].contains("● paused"), "{}", f[4]);
        assert!(f[5].contains("Bob · borg-ai · claude") && !f[5].contains('@') && f[5].contains("bob-laptop"), "{}", f[5]);
        assert!(f[4].contains(" 2    fix"), "the unread count: {}", f[4]);
        let full = frame(&cs, (None, None), 10_000_000, (100, 40), false).0;
        let at = full.iter().position(|l| l.starts_with("  MESSAGES  3 in the last day")).expect("the messages section");
        assert!(
            full[at + 1].contains("1m") && full[at + 1].ends_with("Alice · borg-ai · claude #2 asks -> Alice · borg-ai · claude: which test flakes?"),
            "{}",
            full[at + 1]
        );
        assert_eq!(full.len(), at + 4, "{full:#?}");
        let empty = frame(&[], (None, None), 0, (60, 10), false).0;
        assert!(empty[2].starts_with("no drones yet"), "{empty:#?}");
    }

    /// What a frame shows the engineer is what its lines hold: a window too short for the messages
    /// shows (and so acknowledges, `run`) only those it kept; a window too narrow shows only the
    /// messages whose line, cut to the width, still shows some of the text.
    #[test]
    fn a_frame_names_the_messages_it_shows() {
        let cs = vec![Coll {
            name: "corp".into(),
            home: PathBuf::new(),
            share: Share::Team,
            drones: crate::top::tests_fixture(),
            inbox: crate::top::tests_inbox(),
            select: None,
            handoffs: Vec::new(),
        }];
        let ids = |h: usize, w: usize| frame(&cs, (None, None), 10_000_000, (w, h), false).1.into_iter().map(|(i, m)| (i, m.id.clone())).collect::<Vec<_>>();
        let all: Vec<(usize, String)> = cs[0].inbox.recent.iter().map(|m| (0, m.id.clone())).collect();
        let (lines, _) = frame(&cs, (None, None), 10_000_000, (200, 40), false);
        assert_eq!(ids(40, 200), all, "{lines:#?}");
        let at = lines.iter().position(|l| l.starts_with("  MESSAGES")).expect("the messages section");
        assert_eq!(ids(at + 2, 200), all[..1], "the first message line only");
        let jobs = jobs::tests::board(1);
        let (pushed, shown) = frame(&cs, (None, Some(&jobs)), 10_000_000, (200, at + 2), false);
        assert_eq!((&pushed[1], &pushed[3]), (&jobs.title, &jobs.lines[0]));
        assert!(shown.is_empty(), "job rows hid the only previously visible message");
        let (_, shown) = frame(&cs, (None, Some(&jobs)), 10_000_000, (200, at + 5), false);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].1.id, all[0].1);
        assert!(ids(at + 1, 200).is_empty(), "the section's head, no message");
        // The lines: "  1m    Alice · borg-ai · claude #2 asks -> Alice · borg-ai · claude: " (70 columns)
        // then 18 of text, "  2m    Alice -> collective: " (29) then 15, "  3m    Six of Six on feedfeedfeed
        // -> zzzz9999: " (48) then 4.
        let line = |w: usize, k: usize| frame(&cs, (None, None), 10_000_000, (w, 40), false).0[at + 1 + k].clone();
        assert!(ids(40, 30).is_empty(), "each cut before its text: {:?}", line(30, 0));
        assert_eq!(ids(40, 40), all[1..2], "only the second shows any text: {:?}", line(40, 1));
        assert!(line(49, 2).ends_with("zzzz9999: …") && line(49, 1).ends_with("release at five"), "{:?}", line(49, 2));
        assert_eq!(ids(40, 49), all[1..2], "the third's cut leaves only its `…` after the recipient");
        assert!(line(50, 2).ends_with("zzzz9999: d…"), "{:?}", line(50, 2));
        assert_eq!(ids(40, 50), all[1..], "the third shows its text's first character");
        assert!(line(71, 0).ends_with("Alice · borg-ai · claude: …"), "{:?}", line(71, 0));
        assert_eq!(ids(40, 71), all[1..]);
        assert!(line(72, 0).ends_with("Alice · borg-ai · claude: w…"), "{:?}", line(72, 0));
        assert_eq!(ids(40, 72), all);
    }

    /// The live screen acknowledges the messages to the engineer a frame shows (`run`, top.rs
    /// `acknowledge`): one whose line a narrow pane cuts before its text is not among them.
    #[test]
    fn a_narrow_pane_does_not_show_a_message_to_the_engineer_cut_before_its_text() {
        let from = crate::msg::Sender { by: "aaaa1111-x".into(), name: "One of Three".into(), harness: "claude".into(), node: "n1".into() };
        let m = Message::new(crate::msg::TELL, &from, "engineer", None, 10_000_000 - 60_000, "please review the sync fix");
        let cs = vec![Coll {
            name: "corp".into(),
            home: PathBuf::new(),
            share: Share::Team,
            drones: crate::top::tests_fixture(),
            inbox: Inbox { recent: vec![m.clone()], ..crate::top::tests_inbox() },
            select: None,
            handoffs: Vec::new(),
        }];
        let (lines, shown) = frame(&cs, (None, None), 10_000_000, (47, 40), false);
        let at = lines.iter().position(|l| l.starts_with("  MESSAGES")).expect("the messages section");
        assert_eq!(lines[at + 1], "  1m    Alice · borg-ai · claude -> engineer: …", "the sender as its drone is named now");
        assert!(shown.is_empty(), "{shown:?}", shown = shown.iter().map(|(_, m)| &m.id).collect::<Vec<_>>());
        let (lines, shown) = frame(&cs, (None, None), 10_000_000, (48, 40), false);
        assert_eq!(lines[at + 1], "  1m    Alice · borg-ai · claude -> engineer: p…");
        assert_eq!(shown.iter().map(|(i, m)| (*i, m.id.clone())).collect::<Vec<_>>(), [(0, m.id.clone())]);
    }

    /// The calling session msg.rs `caller` tells from a shell whose session variables are `sessions` and
    /// harness pids `pids` (its own `pick`), whatever the shell running the tests sets.
    fn shell(
        sessions: Vec<(String, &'static str)>,
        pids: Vec<(u32, &'static str)>,
    ) -> impl Fn(&[Drone]) -> Result<Option<(String, &'static str)>, crate::msg::MsgError> {
        move |ds| crate::msg::pick(sessions.clone(), &pids, ds, Vec::new)
    }

    /// The live screen acknowledges the messages to the engineer a frame showed only when no session
    /// runs it (`acknowledge_shown`, top.rs `engineer_looks`): a harness that runs a drone's commands on
    /// a pseudo-terminal gets this screen for a plain `borg top`. A session variable, or opencode's pid,
    /// naming a drone of another collective on the screen or none, is a session's; a terminal is the engineer's.
    #[test]
    fn a_session_running_the_live_screen_acknowledges_nothing_as_the_engineer() {
        let base = std::env::temp_dir().join(format!("borg-top-live-ack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (home, work) = (base.join("store"), base.join("work"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let git = |a: &[&str]| std::process::Command::new("git").arg("-C").arg(&work).args(a).output().is_ok_and(|o| o.status.success());
        assert!(git(&["init", "-q"]) && git(&["config", "user.email", "ann@x"]));
        let here = crate::msg::node(&home);
        let from = crate::msg::Sender { by: "aaaa1111-x".into(), name: "One of Three".into(), harness: "claude".into(), node: here.clone() };
        let m = Message::new(crate::msg::TELL, &from, crate::msg::ENGINEER, None, 10_000_000 - 3_000, "the build is green");
        crate::msg::send(&home, m.clone(), 10_000_000).unwrap();
        let pid = std::process::id();
        let mut side = crate::top::tests_fixture();
        let oc = side.iter_mut().find(|d| d.node.is_empty()).expect("a local drone");
        oc.p.harness = "opencode".into();
        oc.p.pid = Some(pid);
        let cs = vec![
            Coll {
                name: "corp".into(),
                home: home.clone(),
                share: Share::Local,
                drones: Vec::new(),
                inbox: Inbox { recent: vec![m.clone()], here, ..Inbox::default() },
                select: None,
                handoffs: Vec::new(),
            },
            Coll {
                name: "side".into(),
                home: base.join("side"),
                share: Share::Local,
                drones: side,
                inbox: Inbox::default(),
                select: None,
                handoffs: Vec::new(),
            },
        ];
        let (_, shown) = frame(&cs, (None, None), 10_000_000, (100, 40), false);
        assert_eq!(shown.iter().map(|(i, m)| (*i, m.id.as_str())).collect::<Vec<_>>(), [(0, m.id.as_str())], "the frame shows it");
        let seen = || crate::msg::lines(&home).into_iter().filter(|l| matches!(l, crate::msg::Line::Seen(_))).count();
        let cwd = work.display().to_string();
        let shells = [
            ("Claude Code", shell(vec![("eeee5555-x".into(), "claude")], Vec::new())),
            ("opencode, its drone in the other collective", shell(Vec::new(), vec![(pid, "opencode")])),
            ("opencode without a hook record", shell(Vec::new(), vec![(pid + 1, "opencode")])),
        ];
        for (what, caller) in shells {
            acknowledge_shown(&cs, &shown, &cwd, caller, &mut HashSet::new(), 10_000_000);
            assert_eq!(seen(), 0, "{what}: acknowledged nothing as the engineer");
        }
        acknowledge_shown(&cs, &shown, &cwd, shell(Vec::new(), Vec::new()), &mut HashSet::new(), 10_000_000);
        assert_eq!(seen(), 1, "a terminal: the engineer's");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A collective's selection line sits under its drones and above its messages, cut to the width.
    #[test]
    fn the_selection_line_sits_between_the_drones_and_the_messages() {
        let line = "learned, gate 0.120 (quality it may still risk below the fixed rule) · 480 checks";
        let cs = vec![Coll {
            name: "corp".into(),
            home: PathBuf::new(),
            share: Share::Team,
            drones: crate::top::tests_fixture(),
            inbox: crate::top::tests_inbox(),
            select: Some(line.into()),
            handoffs: Vec::new(),
        }];
        let full = frame(&cs, (None, None), 10_000_000, (200, 40), false).0;
        let at = full.iter().position(|l| l.starts_with("  SELECTION ")).expect("the selection line");
        assert_eq!(full[at], format!("  SELECTION {line}"));
        assert!(full[at - 1].contains("Alice · borg-ai · claude #2") && full[at + 1].starts_with("  MESSAGES"), "{full:#?}");
        assert!(frame(&cs, (None, None), 10_000_000, (40, 40), false).0.iter().all(|l| l.chars().count() <= 40));
    }

    /// The line on borg itself sits right under the header, cut to the width; without one the screen is
    /// as before.
    #[test]
    fn the_line_on_borg_itself_sits_under_the_header() {
        let cs = vec![Coll {
            name: "corp".into(),
            home: PathBuf::new(),
            share: Share::Team,
            drones: crate::top::tests_fixture(),
            inbox: crate::top::tests_inbox(),
            select: None,
            handoffs: Vec::new(),
        }];
        let v = "borg 9.0.0 is released, this is 0.7.0: borg update";
        let with = frame(&cs, (Some(v), None), 10_000_000, (200, 40), false).0;
        let without = frame(&cs, (None, None), 10_000_000, (200, 40), false).0;
        assert_eq!(with[1], v);
        assert_eq!(with[0], without[0]);
        assert_eq!(&with[2..], &without[1..], "the rest moves down one line");
        assert!(frame(&cs, (Some(v), None), 10_000_000, (30, 40), false).0[1].chars().count() <= 30);
    }
}
