//! `borg top [--dir DIR] [--once] [--json]`: the drones of each collective, one screen.
//!
//! Local drones come from presence records (presence.rs), remote ones from what the mesh daemon
//! last heard from members (only for a collective that may sync). A drone is labelled by who runs it
//! where: "Ann Example · borg-ai · claude" (names.rs names the engineer), with "#2", "#3" by start order
//! when drones share a label (ended ones too, so no two show the same), and numbered by start order
//! across both, the short handle to type; a remote one shows the host it runs on. `--dir` shows only
//! the collective DIR routes to; otherwise every collective on this machine that has drones. On a
//! terminal it is a live screen until `q` (top_live.rs); piped, or with `--once`, it prints the text
//! once; `--json` prints the same data for scripts.
//!
//! Messages (msg.rs): each local drone's unread count (what its next prompt or tool call shows), and
//! the collective's last few messages, one line each. A remote drone's reads are claimed on its node.
//! A sender is named as the drone it is now, else by what its line claims, with the machine the mesh
//! checked it against (`sender`).
//! The messages to the engineer the screen shows some of the text of are acknowledged as theirs when no
//! session runs it, as `borg inbox` acknowledges what it lists from a terminal (`engineer_looks`,
//! `acknowledge`): a drone's `borg top`, printed or live, acknowledges nothing; `--json` acknowledges
//! nothing.
//!
//! Lesson selection (select.rs): one line per collective once its summary has folded a graded check,
//! or while a policy other than the default (a switch) or the monitor's revert decides (`Selection`);
//! `--json` carries it in full as `select`. `borg status` prints the same line, borg web the rest.
//!
//! borg itself (`version_line`): one line over the collectives when a newer release exists (update.rs)
//! or a member's mesh protocol differs from this node's (protocol.rs), none otherwise. `borg status`
//! and `borg doctor` say the rest; `--json` leaves it out.

use std::collections::{BTreeMap, HashSet};
use std::io::{IsTerminal, Write};
use std::path::Path;

use serde::Serialize;
use serde_json::{Value, json};

use crate::clock::{DAY_MS, ago};
use crate::collective::{self, Route, Share};
use crate::msg::{self, Address, Message};
use crate::names::{self, Book};
use crate::presence::{self, Presence, State};
use crate::{install, learn, protocol, select, steer, update};

#[derive(Debug, Clone, Serialize)]
pub struct Drone {
    /// Its label, "Ann Example · borg-ai · claude" (`label`), "#2" on when a drone started earlier under
    /// the same one, ended or not.
    pub designation: String,
    /// 1-based start order: the short handle to type.
    pub number: usize,
    /// The member key of the node it runs on; empty for this machine.
    pub node: String,
    /// The node's machine as names.rs `Book::host` names it; empty for this machine.
    pub host: String,
    pub state: State,
    /// Paused by a steering directive (local drones only).
    pub paused: bool,
    #[serde(flatten)]
    pub p: Presence,
}

/// The messages side of a collective's screen.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Inbox {
    /// Per local drone's session, the messages not shown to it yet.
    pub unread: BTreeMap<String, usize>,
    /// The newest `RECENT` messages, newest first.
    pub recent: Vec<Message>,
    /// The messages sent in the last day.
    pub day: usize,
    /// This node as messages name it (msg.rs `node`).
    #[serde(skip)]
    pub here: String,
    /// Who is who, for the lines of `recent` (names.rs).
    #[serde(skip)]
    pub names: Book,
    /// Per local drone's session that listens for wakes (listen.rs), whether its waiter runs.
    pub listen: BTreeMap<String, crate::listen::Status>,
}

/// Display: how many messages the screen lists.
pub const RECENT: usize = 5;

/// What separates a drone label's parts (`label`).
pub const SEP: &str = " · ";

const NUMBERS: [&str; 20] = [
    "One",
    "Two",
    "Three",
    "Four",
    "Five",
    "Six",
    "Seven",
    "Eight",
    "Nine",
    "Ten",
    "Eleven",
    "Twelve",
    "Thirteen",
    "Fourteen",
    "Fifteen",
    "Sixteen",
    "Seventeen",
    "Eighteen",
    "Nineteen",
    "Twenty",
];

pub fn word(n: usize) -> String {
    NUMBERS.get(n.wrapping_sub(1)).map(|s| s.to_string()).unwrap_or_else(|| n.to_string())
}

/// A drone's label: its engineer as `names` names them, its repo and its harness. Every part may be a
/// peer's, so each is cleaned (names.rs `clean`).
pub fn label(names: &Book, p: &Presence) -> String {
    let part = |s: &str, none: &str| Some(names::clean(s)).filter(|s| !s.is_empty()).unwrap_or_else(|| none.to_string());
    let who = if p.engineer.is_empty() { String::new() } else { names.display(&p.engineer) };
    format!("{}{SEP}{}{SEP}{}", part(&who, "someone"), part(&p.repo, "?"), part(&p.harness, "?"))
}

/// A label as a message line carries it (msg.rs `Message::name`, which a node of any version checks
/// against msg.rs `label`): its separators as " - ", then only what that keeps, e.g. "Ann Example -
/// borg-ai - claude". Readers name the sender anew (`sender_name`); this is what one that cannot shows.
pub fn wire(label: &str) -> String {
    msg::label(&label.replace(SEP, " - ")).trim_matches(|c| c == ' ' || c == '-').to_string()
}

/// The sender of `m` as an agent's context names it (msg.rs `line` and a session's `borg inbox`,
/// listen.rs `summary`): `name` (`sender_name`) as `wire` keeps it, else the name `m` was sent under
/// (msg.rs `sender_label`). A label holds peers' values (a git user.name, a repo, a harness) that may
/// carry "(", "[" or ":", which beside borg's own words would pass for them: a forged "(claude, node …)
/// [id]:" ahead of the node the mesh checked. A view for the engineer's eyes shows `name` as it is.
pub fn for_agent(name: &str, m: &Message) -> String {
    let w = wire(name);
    if w.is_empty() { msg::sender_label(m) } else { w }
}

/// A label as typed or carried, for comparing: separators and case aside.
fn typed(s: &str) -> String {
    s.replace(SEP, " - ").replace(" #", " ").to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The drones of the collective stored at `home` (pure over its inputs, for tests), labelled with
/// `names`.
pub fn assemble(
    local: Vec<Presence>,
    remote: Vec<presence::Remote>,
    names: &Book,
    now: i64,
    alive: impl Fn(u32) -> bool,
    paused: impl Fn(&Presence) -> bool,
) -> Vec<Drone> {
    let mut all: Vec<(String, Presence, State, bool)> = local
        .into_iter()
        .map(|p| {
            let s = presence::state(&p, now, &alive);
            let z = s != State::Ended && paused(&p);
            (String::new(), p, s, z)
        })
        .collect();
    // A remote pid means nothing here: its state comes from its events and age only.
    all.extend(remote.into_iter().map(|r| {
        let s = presence::state(&r.p, now, |_| true);
        (r.key, r.p, s, false)
    }));
    all.sort_by(|a, b| (a.1.started, &a.0, &a.1.session).cmp(&(b.1.started, &b.0, &b.1.session)));
    // Drones sharing a label (as typed: case aside) are told apart by start order, ended ones counted
    // too: no two show the same, and one keeps its label while the record of an earlier one lives.
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    all.into_iter()
        .enumerate()
        .map(|(i, (node, p, state, paused))| {
            let mut designation = label(names, &p);
            let n = seen.entry(typed(&designation)).or_default();
            *n += 1;
            if *n > 1 {
                designation = format!("{designation} #{n}");
            }
            let host = if node.is_empty() { String::new() } else { names.host(&node) };
            Drone { designation, number: i + 1, node, host, state, paused, p }
        })
        .collect()
}

/// The drones of the collective stored at `home` as of `now`; remote ones only if it may sync.
pub fn drones(home: &Path, may_sync: bool, now: i64) -> Vec<Drone> {
    named(home, may_sync, now).0
}

/// `drones`, with the name book they were labelled with (names.rs), for naming what they say.
pub fn named(home: &Path, may_sync: bool, now: i64) -> (Vec<Drone>, Book) {
    let remote = if may_sync { presence::remote(home, now) } else { Vec::new() };
    let names = Book::of(home, &remote);
    let ds = assemble(presence::local(home, now), remote, &names, now, presence::alive, |p| steer::paused(home, &p.session, Some(p.started), now));
    (ds, names)
}

/// The drones and the name book a reader names a message's sender with (`sender_name`): every one the
/// store holds, without asking whether one is paused.
pub fn roster(home: &Path, now: i64) -> (Vec<Drone>, Book) {
    let remote = presence::remote(home, now);
    let names = Book::of(home, &remote);
    (assemble(presence::local(home, now), remote, &names, now, presence::alive, |_| false), names)
}

/// The messages of the store at `home` for its `drones` as of `now` (one read of the log, one
/// directory listing per local drone that has a message), named with `names`.
pub fn inbox(home: &Path, drones: &[Drone], names: Book, now: i64) -> Inbox {
    let listen = listen_of(home, drones);
    if std::fs::metadata(msg::path(home)).is_err() {
        return Inbox { listen, names, ..Inbox::default() };
    }
    let all: Vec<Message> = msg::read(home).into_iter().filter(|m| now - m.ms <= msg::TTL_MS).collect();
    let here = msg::node(home);
    let unread = unread_of(home, drones, &here, &all, now);
    let day = all.iter().filter(|m| now - m.ms <= DAY_MS).count();
    let mut recent = all;
    recent.sort_by(|a, b| (b.ms, &b.id).cmp(&(a.ms, &a.id)));
    recent.truncate(RECENT);
    Inbox { unread, recent, day, here, names, listen }
}

/// Acknowledges the messages to the engineer among `shown`, the ones a screen of the store at `home`
/// put in front of them, as the engineer of the repo at `cwd` (msg.rs `ack_engineer`), as `borg inbox`
/// does for what it lists. `done` holds the ids an earlier frame of the same screen already passed on,
/// so a live screen asks git for the engineer and reads the log's seen lines once per new message to
/// an engineer, never on every frame; the ids are recorded whether the write worked or not (best
/// effort, as the inbox's: unacknowledged, a message holds its sender's window until it expires).
/// Only for a screen the engineer looks at (`engineer_looks`); `--json` is for scripts, not the
/// engineer's eyes, and acknowledges nothing.
pub fn acknowledge(home: &Path, cwd: &str, shown: &[&Message], done: &mut HashSet<String>, now: i64) {
    let to_engineer: Vec<&Message> =
        shown.iter().copied().filter(|m| matches!(Address::parse(&m.to), Some(Address::Engineer { .. })) && !done.contains(&m.id)).collect();
    if to_engineer.is_empty() {
        return;
    }
    let _ = msg::ack_engineer(home, cwd, &to_engineer, now);
    done.extend(to_engineer.iter().map(|m| m.id.clone()));
}

/// Whether the engineer is the one looking at a screen of the collectives whose drones are `drones`:
/// `caller` (msg.rs `caller`, the session whose shell runs this command) finds no session over any of
/// them, as `borg inbox` acknowledges as the engineer only when it finds none. A harness runs a drone's
/// commands piped, or on a pseudo-terminal where a plain `borg top` is the live screen (top_live.rs),
/// and in the engineer's repo, so without this test a drone's `borg top` would acknowledge as the
/// engineer what only its model saw: its senders' windows to the engineer opened,
/// the messages read on every node. A shell naming sessions `caller` cannot tell apart is a session's
/// too. Every collective's drones count, not only those of the one acknowledged in: opencode's shell
/// names its session only through the drone of its pid, which may be another collective's.
pub fn engineer_looks<'a>(
    caller: impl Fn(&[Drone]) -> Result<Option<(String, &'static str)>, msg::MsgError>,
    mut drones: impl Iterator<Item = &'a [Drone]>,
) -> bool {
    drones.all(|ds| matches!(caller(ds), Ok(None)))
}

/// The directory whose git identity names the engineer looking at the screen: `dir` made absolute, else
/// the current directory (as `borg inbox` takes it).
pub(crate) fn engineer_dir(dir: Option<&str>) -> String {
    let d = dir.map_or_else(|| std::env::current_dir().unwrap_or_default(), std::path::PathBuf::from);
    std::path::absolute(&d).unwrap_or(d).display().to_string()
}

/// Per local drone's session that listens for wakes, whether its waiter runs (one stat for any other).
fn listen_of(home: &Path, drones: &[Drone]) -> BTreeMap<String, crate::listen::Status> {
    drones
        .iter()
        .filter(|d| d.node.is_empty() && d.state != State::Ended)
        .filter_map(|d| crate::listen::status(home, &d.p.session).map(|s| (d.p.session.clone(), s)))
        .collect()
}

/// A drone's wake as the screen shows it: `on` (it listens, the next stop starts its waiter), `waiter`
/// (its waiter runs), `-` (it is never woken, or this node cannot tell).
pub fn wake_cell(inbox: &Inbox, d: &Drone) -> &'static str {
    inbox.listen.get(&d.p.session).map_or("-", |s| s.name())
}

/// Per live local drone's session, how many of the already-read `all` messages were not shown to it
/// (`here`: this node, msg.rs `node`).
pub fn unread_of(home: &Path, drones: &[Drone], here: &str, all: &[Message], now: i64) -> BTreeMap<String, usize> {
    drones
        .iter()
        .filter(|d| d.node.is_empty() && d.state != State::Ended)
        .map(|d| (d.p.session.clone(), msg::unread(home, all, here, &d.p.session, d.p.started, now)))
        .collect()
}

/// The drone of `drones` that is `session` on `node` (`here`: this node).
fn drone_at<'a>(drones: &'a [Drone], here: &str, node: &str, session: &str) -> Option<&'a Drone> {
    drones.iter().find(|d| d.p.session == session && if d.node.is_empty() { node == here } else { d.node == node })
}

/// The drone that sent `m` (its node and `by`), as `sender` names it; None for the engineer or a
/// session borg top does not list (`here`: this node).
pub fn sender_drone<'a>(drones: &'a [Drone], here: &str, m: &Message) -> Option<&'a Drone> {
    drone_at(drones, here, &m.node, &m.by)
}

/// The drone `to` names, as `recipient` finds it; None for a broadcast, the engineer or a session
/// borg top does not list (`here`: this node).
pub fn recipient_drone<'a>(drones: &'a [Drone], here: &str, to: &str) -> Option<&'a Drone> {
    match Address::parse(to) {
        Some(Address::Session { id, node: Some(n) }) => drone_at(drones, here, n, id),
        Some(Address::Session { id, node: None }) => drones.iter().find(|d| d.p.session == id),
        _ => None,
    }
}

/// Who sent `m`, by name alone: the drone its (node, `by`) pair is now (its label), the engineer as
/// `names` names them, else the name it was sent under (msg.rs `sender_label`, the start of `by`
/// without one). Every reader of a message names its sender so (msg.rs `line` and `inbox`, listen.rs
/// `summary`): a label sent under shifts, the drone's own stays.
pub fn sender_name(drones: &[Drone], names: &Book, here: &str, m: &Message) -> String {
    match Address::parse(&m.by) {
        Some(Address::Engineer { email: "" }) => msg::ENGINEER.into(),
        Some(Address::Engineer { email }) => names.display(email),
        _ => sender_drone(drones, here, m).map_or_else(|| msg::sender_label(m), |d| d.designation.clone()),
    }
}

/// Who sent `m`, as the screen says it (`sender_name`). Every part but the node is the sender's claim,
/// so a line from another node than `here` says which machine it came from (names.rs `Book::host`:
/// signed by that node's key, as the line is).
pub fn sender(drones: &[Drone], names: &Book, here: &str, m: &Message) -> String {
    let name = sender_name(drones, names, here, m);
    if m.node == here { name } else { format!("{name} on {}", names.host(&m.node)) }
}

/// Whom `to` names, as the screen says it: `local` (this machine's sessions), `collective` (every
/// member's), the engineer, the drone it is, else the start of the session id (msg.rs `short_session`).
/// Another node's `local` (it never travels, msg.rs `stays_here`) is named with that node's machine.
pub fn recipient(drones: &[Drone], names: &Book, here: &str, to: &str) -> String {
    match Address::parse(to) {
        Some(Address::Engineer { email }) if !email.is_empty() => names.display(email),
        Some(Address::Local { node }) if node == here => msg::LOCAL.into(),
        Some(Address::Local { node }) => format!("{} on {}", msg::LOCAL, names.host(node)),
        Some(Address::All) => msg::COLLECTIVE.into(),
        Some(Address::Session { id, .. }) => recipient_drone(drones, here, to).map_or_else(|| msg::short_session(id), |d| d.designation.clone()),
        Some(a) => a.to_string(),
        None => msg::short_session(to),
    }
}

/// One message as one screen line (without its age): `sender -> recipient: text` (msg.rs keeps the
/// text on one line, its whitespace collapsed).
pub fn message_line(drones: &[Drone], names: &Book, here: &str, m: &Message) -> String {
    let ask = if m.asks() { " asks" } else { "" };
    format!("{}{ask} -> {}: {}", sender(drones, names, here, m), recipient(drones, names, here, &m.to), m.text)
}

/// A drone's unread count as the screen shows it: `-` where this node cannot tell (a remote or ended one).
pub fn unread_cell(inbox: &Inbox, d: &Drone) -> String {
    inbox.unread.get(&d.p.session).map_or_else(|| "-".into(), usize::to_string)
}

/// Which drone `target` names: "local", "collective" or "all", a label (any case, its separators as
/// " · " or " - "), else the label as a message carries it (`wire`: ASCII only, at most msg.rs `NAME`
/// characters), a number ("2", or "Two" and "Two of Five" as before labels) or a session id (or a
/// unique prefix of at least 4 characters). `Ok(None)` is every drone. No two drones show one label
/// (`assemble`), so a label names one drone or, as typed or carried, says how many it matches. Live
/// first, then local, for an id or prefix: one that matches a running drone names it over an ended one
/// (which never reads a message), and among those one on this machine over one on another node; a
/// remote drone is named only when none here matches as well (or by its number, which names one drone
/// of all).
///
/// # Errors
/// `Miss::Nobody` when no label, number or session matches; `Miss::Other` when more than one does, or a
/// number names no drone.
pub fn resolve<'a>(drones: &'a [Drone], target: &str) -> Result<Option<&'a Drone>, Miss> {
    let t = target.trim();
    if [msg::ALL, msg::COLLECTIVE, msg::LOCAL].iter().any(|w| t.eq_ignore_ascii_case(w)) {
        return Ok(None);
    }
    let key = typed(t);
    let mut labelled: Vec<&Drone> = drones.iter().filter(|d| typed(&d.designation) == key).collect();
    if labelled.is_empty() {
        labelled = drones.iter().filter(|d| typed(&wire(&d.designation)) == key).collect();
    }
    match labelled.as_slice() {
        [d] => return Ok(Some(d)),
        [] => {}
        more => return Err(Miss::Labels { target: target.into(), n: more.len() }),
    }
    let first = t.split_whitespace().next().unwrap_or_default();
    let number = first.parse::<usize>().ok().or_else(|| NUMBERS.iter().position(|w| w.eq_ignore_ascii_case(first)).map(|i| i + 1));
    if let Some(n) = number {
        return drones.iter().find(|d| d.number == n).map(Some).ok_or_else(|| Miss::Number { target: target.into(), n: drones.len() });
    }
    let hits: Vec<&Drone> = drones.iter().filter(|d| d.p.session == t || (t.len() >= 4 && d.p.session.starts_with(t))).collect();
    if hits.is_empty() {
        return Err(Miss::Nobody { target: target.into() });
    }
    pick(hits, target)
}

/// Why `resolve` names no drone; `target` is the word as given.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Miss {
    /// No label, number or session matches: the word may name someone else (msg.rs `person`).
    #[error("no drone or session {target:?} (`borg top`)")]
    Nobody { target: Box<str> },
    /// `n` drones show the label.
    #[error("{target:?} names {n} drones: give the number (`borg top`)")]
    Labels { target: Box<str>, n: usize },
    /// A number past the `n` drones.
    #[error("no drone {target}: there are {n} (`borg top`)")]
    Number { target: Box<str>, n: usize },
    /// An id or prefix that matches `n` sessions, none of them preferred (`pick`).
    #[error("{target:?} names {n} sessions: give the number or more of the session id (`borg top`)")]
    Sessions { target: Box<str>, n: usize },
}

/// The one of `hits` (sessions an id or prefix matches) that `target` names: live over ended, then this
/// machine's over a member's.
fn pick<'a>(mut hits: Vec<&'a Drone>, target: &str) -> Result<Option<&'a Drone>, Miss> {
    if hits.iter().any(|d| d.state != State::Ended) {
        hits.retain(|d| d.state != State::Ended);
    }
    if hits.iter().any(|d| d.node.is_empty()) {
        hits.retain(|d| d.node.is_empty());
    }
    match hits.as_slice() {
        [d] => Ok(Some(d)),
        _ => Err(Miss::Sessions { target: target.into(), n: hits.len() }),
    }
}

/// Display: the characters of one message line on the printed screen (`render`): about one wide
/// terminal line after the age column; `borg inbox --show` prints the whole text.
const MESSAGE_CHARS: usize = 120;

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) }
}

/// Whether a line of `total` columns, cut to `width` as `cut` cuts it (its first `width - 1` and `…`;
/// top_live.rs cuts its lines the same), still shows any of its last `last` columns: all of them when
/// the line fits, else those before the `…`. A message's line ends with its text, and one cut before
/// any of it names only who wrote to whom.
pub fn shows_last(total: usize, last: usize, width: usize) -> bool {
    total <= width || total.saturating_sub(last) < width.saturating_sub(1)
}

/// Whether the printed screen's line for `m` (`render`: its `message_line` cut to `MESSAGE_CHARS`)
/// shows some of its text, as a live screen's must (top_live.rs `frame`): only then did the engineer
/// read it there, and only then does the printed screen acknowledge it (`screen_of`).
fn prints_text(drones: &[Drone], names: &Book, here: &str, m: &Message) -> bool {
    shows_last(message_line(drones, names, here, m).chars().count(), m.text.chars().count(), MESSAGE_CHARS)
}

/// One collective's screen.
pub fn render(name: &str, share: Share, drones: &[Drone], inbox: &Inbox, now: i64) -> String {
    let working = drones.iter().filter(|d| matches!(d.state, State::Working | State::Waiting)).count();
    let remote = drones.iter().filter(|d| !d.node.is_empty()).count();
    let share = match share {
        Share::Team => "team",
        Share::Local => "local, never leaves this machine",
    };
    let mut s = format!("{name} ({share}): {} drone(s), {working} active, {remote} remote\n", drones.len());
    if !drones.is_empty() {
        s.push_str(&drone_table(drones, inbox, now));
    }
    if !inbox.recent.is_empty() {
        s.push_str(&format!("  messages: {} in the last day, {} unread\n", inbox.day, inbox.unread.values().sum::<usize>()));
        for m in &inbox.recent {
            s.push_str(&format!("  {:>6}  {}\n", ago(now - m.ms), cut(&message_line(drones, &inbox.names, &inbox.here, m), MESSAGE_CHARS)));
        }
    }
    s
}

/// Display: the characters of a drone's label in the printed table (`drone_table`): a name, a repo and
/// a harness of common length.
const LABEL_CHARS: usize = 36;
/// Display: the characters of a host in a drone table (here and top_live.rs, cut by names.rs `Book::host_cell`).
pub const HOST_CHARS: usize = 14;

fn drone_table(drones: &[Drone], inbox: &Inbox, now: i64) -> String {
    let mut s = format!(
        "  {:>3}  {:<LABEL_CHARS$} {:<8} {:<HOST_CHARS$} {:<8} {:<6} {:>6} {:>6}  {:<40} {}\n",
        "#", "DRONE", "SESSION", "ON", "STATE", "WAKE", "IDLE", "UNREAD", "DOING", "FILES"
    );
    for d in drones {
        let state = if d.paused { "paused" } else { d.state.name() };
        let line = format!(
            "  {:>3}  {:<LABEL_CHARS$} {:<8} {:<HOST_CHARS$} {:<8} {:<6} {:>6} {:>6}  {:<40} {}",
            d.number,
            cut(&d.designation, LABEL_CHARS),
            cut(&d.p.session, 8),
            inbox.names.host_cell(&d.node, HOST_CHARS),
            state,
            wake_cell(inbox, d),
            ago(now - d.p.ms),
            unread_cell(inbox, d),
            cut(&d.p.prompt, 40),
            d.p.files.join(", ")
        );
        s.push_str(line.trim_end());
        s.push('\n');
    }
    s
}

pub fn to_json(name: &str, share: Share, drones: &[Drone]) -> Value {
    json!({"collective": name, "share": if share == Share::Team { "team" } else { "local" }, "drones": drones})
}

/// `to_json` with the messages side: each local drone's `unread`, and the collective's `messages`.
pub fn to_json_with(name: &str, share: Share, drones: &[Drone], inbox: &Inbox) -> Value {
    let mut v = to_json(name, share, drones);
    if let Some(ds) = v["drones"].as_array_mut() {
        for (o, d) in ds.iter_mut().zip(drones) {
            if let Some(n) = inbox.unread.get(&d.p.session) {
                o["unread"] = json!(n);
            }
            if let Some(l) = inbox.listen.get(&d.p.session) {
                o["listen"] = json!(l);
            }
        }
    }
    v["messages"] = json!({"day": inbox.day, "recent": inbox.recent});
    v
}

// ---------------------------------------------------------------- lesson selection

/// Lesson selection (select.rs) as the monitor shows it: one line per collective in `borg status` and
/// `borg top`, in full on borg web's Conscience tab (`/api/select`). Every number is read from the
/// store's selection summary (select/summary.rs `load`: its counts, its fit, its monitor) and the
/// policy's own functions, never refitted here; only shares, the declaration's difference and the
/// latency quantiles are taken of the summary's counts. A section the summary does not carry yet is
/// empty, which every surface shows as not measured yet, never as 0. Spend is measured and shown, and
/// priced only under a budget an engineer set for the collective (`budget`).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Selection {
    /// The policy a hook started from this environment runs under (select.rs `Policy::name`): `learned`
    /// (the default), `fixed` (`BORG_SELECT=fixed`), `cap` or `attention` under an evaluation switch.
    pub policy: &'static str,
    /// The policy a hook runs under when no switch is set (select.rs `precedence` without one): the
    /// fixed rule until the pre-registered checks pass (tasks/todo.md, amendment 2026-10-29).
    pub default: &'static str,
    /// What decides: the policy, or `reverted` (select.rs `REVERTED_SOURCE`) when the monitor saw harm
    /// beyond the gate's share and put the fixed rule back (sticky).
    pub source: &'static str,
    /// The conservative gate's budget (select.rs `Log::gate`): the replayed quality (mistakes avoided)
    /// the learned policy may still risk below the fixed rule, at the collective's risk share (`Test::risk`,
    /// select/policy.rs `remaining_at`). Not money. 0 at cold start, where every decision is the fixed
    /// rule's.
    pub gate: f64,
    /// The two parts the gate adds (select/policy.rs `gate_parts`), at the same risk share: the
    /// allowance the fixed rule's value accrued, and the ledger's `DELTA` quantile (≤ 0 once the
    /// deviations cost). A gate of 0 with a positive allowance is spent, not a cold start. Both 0
    /// where `gate` is (another policy, a revert).
    pub allowance: f64,
    pub ledger: f64,
    /// The fit decisions draw from (select/policy.rs `Fit::key`); empty: the prior.
    pub fit: String,
    /// The bytes of `outcomes.jsonl` the summary has folded.
    pub at: u64,
    /// The graded checks and the sessions folded.
    pub checks: u64,
    pub sessions: u64,
    /// Per decision type the summary counts, the decisions that differed from the fixed rule's (`part`)
    /// of those made (`whole`): `route`, the learned checks under the current fit whose routes did, on
    /// evidence or by a played draw of the question-count test (select/summary.rs `Gate`; the test's
    /// own draws, all-time, are in `test`). The pool's size and early delivery are not counted yet.
    pub deviations: Vec<Count>,
    /// Per reason a learned decision fell back to the fixed rule (select/summary.rs `FELL_BACK`, named as
    /// the record's `reason`: `lock_busy`, `lock_failed`, `unrecorded`), the graded checks it did
    /// (`part`) of those folded (`whole`, `checks`), every reason listed: a guard that binds often shows.
    pub fallbacks: Vec<Count>,
    /// What selection spent per cost source: its model calls, `stop` and `live` checks (select/summary.rs
    /// `Spent`). Judging rides in them: a check's call also judges its session's pending questions and
    /// placebos (predict.rs `judge_section`). `borg learn`'s own calls are not selection's; `borg stats`
    /// counts them (stats.rs `MODEL_CALL`).
    pub spend: Vec<Spend>,
    /// The spend budget an engineer set for the collective and its price; None without one.
    pub budget: Option<Budget>,
    /// Effects with their intervals: grade × route, ask vs free, free vs placebo, dilution, the spread
    /// between sessions and between lessons.
    pub effects: Vec<Estimate>,
    /// The forgetting half-life chosen, in session ticks; `Some(0)`: no forgetting.
    pub half_life: Option<u32>,
    /// Label health: the judged share per route (a verdict: changed, ignored or not arisen), the shares
    /// of the judge's answers from `predict::PURE_UNCLEAR_FROM` on that were unclear (overall and per
    /// route), not arisen and a remaining consequence, the placebo rate.
    pub labels: Vec<Count>,
    /// Label health: how the apply/skip declaration moves the judge (a random half is judged without it).
    pub declaration: Option<Estimate>,
    /// The delivery rates the fit learned (select/policy.rs `Rates`): `free_stop`, `free_live` and
    /// `ask_live` weigh a route's value, `later` and `wait` are only shown. None before a fit.
    pub delivery: Option<select::policy::Rates>,
    /// The monitor's off-policy estimate and its health; None before it weighed a labelled apply.
    pub evaluation: Option<Evaluation>,
    /// What the checks measure for the learned policy at no cost to the fixed rule's quality; None
    /// before a graded check is folded.
    pub measurement: Option<Measurement>,
    /// The pool's yield by fill position.
    pub pool: Vec<Yield>,
    /// Stop check latency per harness against its stop budget.
    pub latency: Vec<Latency>,
    /// The learned policy's randomised question-count test; None under another policy while the
    /// summary counts none of its checks.
    pub test: Option<Test>,
    /// Label health: the judge's effective length per model (judge_length.rs), the session-end judge's
    /// prompt budget: the answered share per prompt-size step and what is explored. Read from the
    /// store's judge cost lines by `selection`; empty from `Selection::of`.
    pub judge: Vec<crate::judge_length::Length>,
    /// The pool's exploration share in force (whole.rs `boundary_share`: the boundary draw's share of the
    /// budget and the tail's of the dropped lessons; 0 with `BORG_BOUNDARY=off`), and the miss causes of
    /// the detached checks' pool log (pools.rs `misses`, with its size). Read by `selection`; 0 and None
    /// from `Selection::of`, and None before a check logged its pool.
    pub boundary: f64,
    pub misses: Option<crate::pools::Misses>,
    /// The store's ranking (rank.rs, `ranking`): the order its pools fill in and how far it moved from
    /// today's. Read by `selection`; None from `Selection::of`, and None while the store has no model.
    pub ranking: Option<Ranking>,
    /// Why the store's model file is refused (rank.rs `RankError`: another version, a torn file, a hash
    /// not its content's), so the hooks fill pools in today's order; None when it reads or is missing.
    /// `borg status` says it; the page does not read it yet, so it is serialised only when set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ranking_refused: Option<String>,
}

/// A store's ranking (rank.rs) as `borg status` and the web's Conscience tab show it (`ranking_line`).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Ranking {
    /// Whether the hooks fill the store's pools in its learned order (rank.rs `RankModel::in_use`); false:
    /// today's order, and `because` says why.
    pub learned: bool,
    /// Why today's order fills the pools (`because`): no change label yet, a failed fit, or the learned
    /// order measured worse; None when the learned order is in use. `reverted`: that last reason (rank.rs
    /// `RankModel::reverted`), whose text already holds the value.
    pub because: Option<String>,
    pub reverted: bool,
    /// Its forgetting's half-life in sessions (None: none), and the features whose coefficients moved off
    /// their prior mean (`RankModel::moved`) of all (`rank::K`).
    pub half_life: Option<u32>,
    pub moved: usize,
    pub features: usize,
    /// What it was fit on: sessions, the shown lessons it read, the rows it fit (every positive and the
    /// sampled negatives), positives, whether the fit converged; when it was fit (epoch ms).
    pub sessions: u32,
    pub shown: u32,
    pub rows: u32,
    pub positives: u32,
    pub converged: bool,
    pub at_ms: i64,
    /// The pool checks a learned order filled in the whole pool log (all time, not the refit's window),
    /// and of them those whose prefix differed from today's (pools.rs `Misses::learned`, `moved`).
    pub checks: u64,
    pub differs: u64,
    /// The learned orders that filled the store's pools against today's: logged − today in changes per
    /// check with its 95% interval, over the checks a learned order filled in the newest sessions the
    /// refit read (`sessions`; rank.rs `RankModel::value`, measured at the refit; `n` the checks); None
    /// before a learned order filled one.
    pub value: Option<Estimate>,
}

/// The randomised question-count test of the learned policy (select/policy.rs `choose`; docs/delivery.md
/// "The question-count test"), all-time as the summary counts it (select/summary.rs `Experiment`), never
/// recounted from the log. On a live check, of the k lessons below grade 3 the fixed rule delivers and
/// that may go free, s drawn uniformly in 0..=k are asked and the rest handed over: nothing is withheld.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Test {
    /// The share of the fixed rule's value the gate may risk on it: the collective's `risk` in
    /// collectives.json (select.rs `risk_of`), else select/policy.rs `ALPHA`. 0: the test is off.
    pub risk: f64,
    /// Whether the collective sets `risk` (false: the default `ALPHA`).
    pub set: bool,
    /// Checks the test drew a count for (played or refused by the gate), and of them the control arm's
    /// (`experiment_control`: s is the fixed rule's own count, so it routed as the fixed rule).
    pub ran: u64,
    pub control: u64,
    /// Of them, checks the gate refused it: the draw's risk did not fit what the gate may still risk, so
    /// the fixed rule decided (source `gate`).
    pub refused: u64,
    /// The sessions with a check the test drew a count for.
    pub sessions: u64,
    /// Of `ran`, the drawn checks the summary still holds, which the readout's estimates read
    /// (select/replay.rs `TestReadout::kept`): compaction drops the oldest checks, never the counts.
    pub kept: u64,
    /// Per k, how often each s was drawn (`draws[s]`, s from 0 to k) and the checks refused at that k.
    pub by_k: Vec<Draws>,
    /// The pre-registered readout (select/replay.rs `test_readout`): due after `TEST_CHECKS` checks drawn
    /// in `TEST_MIN_SESSIONS` sessions with one (`due_min_sessions`), or `TEST_SESSIONS` sessions alone,
    /// and only then estimated, each with its session-bootstrap
    /// 95% interval: per number m ≥ 2 of the test's questions asked, the test's top lesson's change rate
    /// against asked alone (`dilution`, unit `points changed`), and asking a grade 2 against handing it
    /// over (`ask_free`, unit `points changed`). Empty and None until due, or with no drawn check.
    pub due: bool,
    pub due_checks: u64,
    pub due_sessions: u64,
    pub due_min_sessions: u64,
    pub dilution: Vec<Estimate>,
    pub ask_free: Option<Estimate>,
}

/// The test's checks at one k (`Test::by_k`): uniform draws give each s about `ran / (k + 1)`.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Draws {
    pub k: u32,
    pub draws: Vec<u64>,
    pub refused: u64,
}

impl Test {
    /// The summary's counts (select/summary.rs `Experiment`) and its readout (select/replay.rs
    /// `test_readout`), under the risk share `risk` the collective sets (None: `ALPHA`).
    #[must_use]
    pub fn of(summary: &select::summary::Summary, risk: Option<f64>) -> Test {
        use select::replay::{TEST_CHECKS, TEST_MIN_SESSIONS, TEST_SESSIONS, test_readout};
        let e = &summary.experiment;
        let (ran, refused) = e.totals();
        let r = test_readout(summary);
        // An estimate as a share of 1 scaled to percent, named; none without a value.
        let estimate = |name: String, unit: &str, x: &crate::ope::Estimate| {
            x.value.map(|v| Estimate { name, unit: unit.into(), mean: 100.0 * v, lo: 100.0 * x.lo, hi: 100.0 * x.hi, n: x.n as u64 })
        };
        let mut by_k: Vec<Draws> = Vec::new();
        let at = |by_k: &mut Vec<Draws>, k: u32| match by_k.iter().position(|d| d.k == k) {
            Some(i) => i,
            None => {
                by_k.push(Draws { k, draws: vec![0; k as usize + 1], refused: 0 });
                by_k.len() - 1
            }
        };
        for &(k, s, n) in &e.ran {
            let i = at(&mut by_k, k);
            if let Some(c) = by_k[i].draws.get_mut(s as usize) {
                *c += n;
            }
        }
        for &(k, n) in &e.refused {
            let i = at(&mut by_k, k);
            by_k[i].refused += n;
        }
        by_k.sort_by_key(|d| d.k);
        Test {
            risk: risk.unwrap_or(select::policy::ALPHA),
            set: risk.is_some(),
            ran,
            control: e.control,
            refused,
            sessions: u64::from(e.sessions),
            kept: r.kept,
            by_k,
            due: r.due,
            due_checks: TEST_CHECKS,
            due_sessions: u64::from(TEST_SESSIONS),
            due_min_sessions: u64::from(TEST_MIN_SESSIONS),
            dilution: r.by_asked.iter().filter_map(|(m, x)| estimate(format!("{m} asked − 1 asked"), "points changed", x)).collect(),
            ask_free: r.ask_free.as_ref().and_then(|x| estimate("grade 2 asked − handed over".into(), "points changed", x)),
        }
    }
}

/// `part` of `whole` (a share), named.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Count {
    pub name: String,
    pub part: u64,
    pub whole: u64,
}

/// One cost source's spend over the sessions folded (`Selection::sessions`).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Spend {
    /// `stop` or `live`.
    pub source: String,
    pub calls: u64,
    /// The extra rounds it cost the sessions (a stop block is one).
    pub rounds: u64,
    pub usd: f64,
}

/// An engineer's budget for the collective (`collectives.json` `budget`, select.rs `budget_of`): the
/// pool tokens its checks may read per session on average, what they read per session, and the price
/// per pool token the policy weighs a larger pool against (select/policy.rs `price`, λ).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Budget {
    pub tokens: f64,
    pub spent: f64,
    pub price: f64,
}

/// An effect and its interval, as the policy reports them.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Estimate {
    pub name: String,
    /// `points` (percentage points of P(changed and avoids)), `coefficient` (a value-model coefficient,
    /// on the logit scale), `logit` (a spread's standard deviation), or the question-count test's
    /// readout's `percent changed` (the share of judged lessons that changed the work) and `points
    /// changed` (a difference of such shares).
    pub unit: String,
    pub mean: f64,
    pub lo: f64,
    pub hi: f64,
    /// The labelled units behind it.
    pub n: u64,
}

/// The monitor's weighted estimate (select/policy.rs `Monitor`), the auto-revert's evidence, and how
/// far it can be trusted.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Evaluation {
    /// The learned policy's sessions it read.
    pub sessions: u64,
    /// Per apply, (policy − fixed rule) + α × the fixed rule's value, and the confidence sequence's
    /// upper bound on it (None until enough sessions): below 0 the store reverts to the fixed rule.
    pub mean: f64,
    pub ucb: Option<f64>,
    /// The labelled units weighed, and their effective number ((Σw)² / Σw²).
    pub units: u64,
    pub ess: f64,
    /// The largest weight against the mean weight.
    pub max_weight: f64,
    /// The units whose weight was truncated.
    pub truncated: u64,
}

/// What the checks measure for the learned policy without costing the fixed rule any quality: under the
/// fixed default the placebo collects the not-now labels the fixed rule's own history cannot give
/// (tasks/todo.md, amendment 2026-10-29). Counted over the applies the summary keeps, as `labels`
/// counts its placebo rows (select/summary.rs `Apply`, its route and label).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Measurement {
    /// Placebos drawn: applies no route delivered, judged blindly where a free delivery would be; the
    /// fixed rule's draw and the learned policy's withheld ones (select.rs module doc: Placebos).
    pub placebos: u64,
    /// Of them, those the judge gave a verdict that says something (changed or ignored).
    pub judged: u64,
    /// Of the placebos, those withheld from a delivery (a chance of being withheld above 0,
    /// select/summary.rs `Apply::pw`); and the mean of that chance over the applies with one, 0 for
    /// none (no check could withhold).
    pub withheld: u64,
    pub psi: f64,
    /// The withheld placebos whose point arose (changed, ignored, or the consequence remains) that could
    /// also have been delivered (p + pf above 0; not one withheld at a chance of 1), and how many make
    /// the withholding readout due (select/replay.rs `LIFT_ARISEN`, pooled over stores there; this
    /// store's alone here).
    pub arisen: u64,
    pub arisen_needed: u64,
    /// The tail samples' lessons shown past the pool budget, and those that applied (whole.rs `tail`,
    /// select/summary.rs `Pool::tail`): the yield past the budget, learned under every policy.
    pub tail_shown: u64,
    pub tail_applied: u64,
    /// The judged placebos after which not now's fit rests mostly on its labels (policy.rs
    /// `NOT_LEARNED_UNTIL`): display only.
    pub placebos_needed: u64,
}

/// The pool's yield at fill positions `from..to` (0 first): of the lessons shown there, those applied,
/// and the fitted chance (monotone over positions).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Yield {
    pub from: u32,
    pub to: u32,
    pub shown: u64,
    pub applied: u64,
    pub rate: f64,
}

/// One harness's stop check latency against its stop budget, over the stops' model calls the summary
/// keeps (select/summary.rs `Pool::stops`, the newest `LATENCY_KEEP`).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Latency {
    pub harness: String,
    pub checks: u64,
    /// The calls' median and 95th percentile (nearest rank, `QUANTILES`).
    pub p50_ms: u64,
    pub p95_ms: u64,
    /// Its stop budget (harness `Caps::stop_budget`); None: it names none.
    pub budget_ms: Option<u64>,
    /// Calls that failed: they answered nothing (ran out of the time the budget left them, or the CLI
    /// erred), so their checks asked nothing.
    pub over: u64,
    /// The newest call's time (epoch ms; 0: none logged one): a blocking check is rare since 0.7.7
    /// (`BORG_ASYNC=off`), so the reading may be old.
    pub last_ms: i64,
}

/// Display: the latency quantiles shown, the median and the 95th percentile (the tail a stop budget
/// must hold, as the pool's latency model reads it: select/policy.rs `pool_feasible`).
const QUANTILES: [f64; 2] = [0.50, 0.95];

/// The nearest-rank `q` quantile of the ascending `sorted`; 0 for none.
fn quantile(sorted: &[u64], q: f64) -> u64 {
    let rank = ((q * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len().max(1));
    sorted.get(rank - 1).copied().unwrap_or(0)
}

impl Selection {
    /// What `summary` says, under `policy` and the risk share `risk` its collective sets (select.rs
    /// `risk_of`; None: the default): copied from the summary, its fit and its monitor, never refitted.
    /// What it does not hold yet stays empty: not measured.
    #[must_use]
    pub fn of(summary: &select::summary::Summary, policy: select::Policy, risk: Option<f64>) -> Selection {
        use select::summary::{LIVE, Label, STOP};
        let s = summary;
        let learned = policy == select::Policy::Learned;
        let reverted = learned && s.monitor.reverted;
        let default = select::precedence(None, None, false).name();
        let count = |name: &str, part: usize, whole: usize| Count { name: name.into(), part: part as u64, whole: whole as u64 };
        // Every session folded, the compacted ones too, as the spend and pool tokens are.
        let (sessions, checks) = s.checked();
        let deviations = match s.gate.checks {
            0 => Vec::new(),
            n => vec![count("route", s.gate.deviated as usize, n as usize)],
        };
        // Folded with every graded check, as `checks` is: none before one is.
        let fallbacks = select::summary::FELL_BACK
            .iter()
            .zip(s.fell_back)
            .filter(|_| checks > 0)
            .map(|(reason, n)| Count { name: (*reason).into(), part: n, whole: checks })
            .collect();
        let spend = [("stop", STOP), ("live", LIVE)]
            .into_iter()
            .filter(|(_, i)| s.spend[*i].calls > 0)
            .map(|(source, i)| Spend { source: source.into(), calls: s.spend[i].calls, rounds: s.spend[i].rounds, usd: s.spend[i].usd })
            .collect();
        let budget = s.fit.budget.map(|tokens| Budget { tokens, spent: s.pool.tokens as f64 / sessions.max(1) as f64, price: s.fit.lambda });
        // A verdict (select/summary.rs `Label::verdict`): changed, ignored or not arisen.
        let judged = |l: Label| l.verdict();
        // Per route, its applies and those judged: the label health's rows, and the placebo's the
        // measurement's. A free apply of a lesson its session had is dropped at delivery as given before,
        // so no verdict can come of it: out of its row, as it is out of the summary's delivery tallies
        // (select/summary.rs `Apply::had`). A question of one is delivered unless done by then and
        // judged as any other, and a placebo is judged blind, never delivered: in, had or not.
        let of = |route: select::Route| {
            let of: Vec<_> = s.applies.iter().filter(|a| a.route == route && (route != select::Route::Free || !a.had)).collect();
            (of.iter().filter(|a| judged(a.label)).count(), of.len())
        };
        let mut labels = Vec::new();
        for (name, route) in [("judged, asked", select::Route::Ask), ("judged, free", select::Route::Free), ("judged, placebo", select::Route::Placebo)] {
            let (part, whole) = of(route);
            labels.push(count(name, part, whole));
        }
        // Every answer of the judge from `predict::PURE_UNCLEAR_FROM` on, the pending ones too, each
        // apply's latest (`Apply::jv`): the pure unclear share is the 0.7.5 target (docs/evidence.md),
        // overall and per route, not arisen and a remaining consequence apart from it. An older
        // `asked_unclear` also held a remaining consequence: in none of them.
        let answers: Vec<_> = s.applies.iter().filter(|a| a.jv >= crate::predict::PURE_UNCLEAR_FROM && (judged(a.label) || a.label.pending())).collect();
        let share = |name: &str, label: Label, route: Option<select::Route>| {
            let of: Vec<_> = answers.iter().filter(|a| route.is_none_or(|r| a.route == r)).collect();
            count(name, of.iter().filter(|a| a.label == label).count(), of.len())
        };
        for (name, label) in [("unclear", Label::Unclear), ("not arisen", Label::NotArisen), ("consequence remains", Label::Remains)] {
            labels.push(share(name, label, None));
        }
        for (name, route) in [("unclear, asked", select::Route::Ask), ("unclear, free", select::Route::Free), ("unclear, placebo", select::Route::Placebo)] {
            labels.push(share(name, Label::Unclear, Some(route)));
        }
        let later = s.applies.iter().filter(|a| matches!(a.route, select::Route::Not | select::Route::Placebo)).count();
        let (placebos_judged, placebos) = of(select::Route::Placebo);
        // Withholding: the applies with a chance of being withheld, those withheld (placebos), and of
        // these the ones whose point arose among those that could also have been delivered (p + pf
        // above 0), as the lift readout's due counts them (select/replay.rs `withholding`).
        let chances: Vec<f64> = s.applies.iter().map(|a| a.pw).filter(|w| *w > 0.0).collect();
        let withheld: Vec<_> = s.applies.iter().filter(|a| a.route == select::Route::Placebo && a.pw > 0.0).collect();
        let arisen = withheld.iter().filter(|a| a.p + a.pf > 0.0 && matches!(a.label, Label::Changed | Label::Ignored | Label::Remains)).count();
        labels.push(count("placebo", placebos, later));
        labels.retain(|c| c.whole > 0);
        let measurement = (checks > 0).then_some(Measurement {
            placebos: placebos as u64,
            judged: placebos_judged as u64,
            withheld: withheld.len() as u64,
            psi: if chances.is_empty() { 0.0 } else { chances.iter().sum::<f64>() / chances.len() as f64 },
            arisen: arisen as u64,
            arisen_needed: select::replay::LIFT_ARISEN,
            tail_shown: s.pool.tail.0,
            tail_applied: s.pool.tail.1,
            placebos_needed: select::policy::NOT_LEARNED_UNTIL,
        });
        // The declaration's effect on the judge: the changed share of judged questions with it minus without.
        let share = |stripped: bool| {
            let of: Vec<_> = s.applies.iter().filter(|a| a.route == select::Route::Ask && judged(a.label) && a.stripped == stripped).collect();
            (of.iter().filter(|a| a.label == Label::Changed).count() as f64, of.len() as f64)
        };
        let ((c1, n1), (c0, n0)) = (share(false), share(true));
        let declaration = (n1 > 0.0 && n0 > 0.0).then(|| {
            let (r1, r0) = (c1 / n1, c0 / n0);
            let se = (r1 * (1.0 - r1) / n1 + r0 * (1.0 - r0) / n0).sqrt();
            let mean = 100.0 * (r1 - r0);
            Estimate { name: "declaration".into(), unit: "points".into(), mean, lo: mean - 100.0 * Z95 * se, hi: mean + 100.0 * Z95 * se, n: (n1 + n0) as u64 }
        });
        let pool = s
            .pool
            .bins
            .iter()
            .enumerate()
            .filter(|(_, (shown, _))| *shown > 0)
            .map(|(b, &(shown, applied))| Yield {
                from: (1u32 << b) - 1,
                to: (1u32 << (b + 1)) - 1,
                shown,
                applied,
                rate: s.fit.pool.yields.get(b).map_or(applied as f64 / shown as f64, |(a, b)| a / (a + b)),
            })
            .collect();
        let (allowance, ledger) = if learned && !reverted { select::policy::gate_parts(&s.gate, risk.unwrap_or(select::policy::ALPHA)) } else { (0.0, 0.0) };
        let mon = &s.monitor;
        let evaluation = (mon.sessions > 0).then(|| Evaluation {
            sessions: u64::from(mon.sessions),
            mean: mon.mean,
            ucb: mon.ucb,
            units: u64::from(mon.labelled),
            ess: mon.ess,
            max_weight: mon.max_weight,
            truncated: u64::from(mon.truncated),
        });
        let latency = s
            .pool
            .stops
            .iter()
            .filter(|(_, calls)| !calls.is_empty())
            .map(|(harness, calls)| {
                let mut ms: Vec<u64> = calls.iter().map(|&(ms, _)| u64::from(ms)).collect();
                ms.sort_unstable();
                let budget = crate::harness::ALL.iter().find(|h| h.name() == harness).and_then(|h| h.caps().stop_budget);
                Latency {
                    harness: harness.clone(),
                    checks: ms.len() as u64,
                    p50_ms: quantile(&ms, QUANTILES[0]),
                    p95_ms: quantile(&ms, QUANTILES[1]),
                    budget_ms: budget.map(|b| u64::try_from(b.as_millis()).unwrap_or(u64::MAX)),
                    over: calls.iter().filter(|(_, failed)| *failed).count() as u64,
                    last_ms: s.pool.stop_last.get(harness).copied().unwrap_or(0),
                }
            })
            .collect();
        Selection {
            policy: policy.name(),
            default,
            source: if reverted { select::REVERTED_SOURCE } else { policy.name() },
            gate: if learned && !reverted { select::policy::remaining_at(&s.gate, risk.unwrap_or(select::policy::ALPHA)) } else { 0.0 },
            allowance,
            ledger,
            fit: s.fit.key.clone(),
            at: s.at,
            checks,
            sessions,
            deviations,
            fallbacks,
            spend,
            budget,
            effects: s.fit.model.as_ref().map(|m| effects(m, s.fit.labels)).unwrap_or_default(),
            half_life: s.fit.model.as_ref().map(|_| s.fit.half_life.unwrap_or(0)),
            labels,
            declaration,
            delivery: (!s.fit.key.is_empty()).then(|| s.fit.rates.clone()),
            evaluation,
            measurement,
            pool,
            latency,
            test: (learned || s.experiment.totals() != (0, 0)).then(|| Test::of(s, risk)),
            judge: Vec::new(),
            boundary: 0.0,
            misses: None,
            ranking: None,
            ranking_refused: None,
        }
    }

    /// Whether `borg top` shows the line: once the summary has folded a graded check, or while another
    /// policy than the default (a switch) or the monitor's revert decides.
    #[must_use]
    pub fn shown(&self) -> bool {
        self.checks > 0 || self.source != self.default
    }
}

/// Method: the normal quantile of a 95% interval, for the estimates the monitoring shows.
const Z95: f64 = 1.96;

/// The value model's coefficients with their 95% intervals (unit `coefficient`, logit scale), from `n`
/// labels, then the spread of the session, lesson and judge effects (unit `logit`, a standard
/// deviation, shown as a point).
fn effects(m: &select::policy::Model, n: u32) -> Vec<Estimate> {
    let p = select::policy::P;
    if m.beta.len() != p || m.chol.len() != p * p {
        return Vec::new();
    }
    // The covariance is chol · cholᵀ: a coefficient's variance is the sum of squares of its row.
    let sd = |k: usize| m.chol[k * p..=k * p + k].iter().map(|x| x * x).sum::<f64>().sqrt();
    let mut out: Vec<Estimate> = (0..p)
        .map(|k| Estimate {
            name: select::policy::NAMES[k].into(),
            unit: "coefficient".into(),
            mean: m.beta[k],
            lo: m.beta[k] - Z95 * sd(k),
            hi: m.beta[k] + Z95 * sd(k),
            n: u64::from(n),
        })
        .collect();
    for (name, v) in ["session spread", "lesson spread", "judge spread"].into_iter().zip(m.spread) {
        out.push(Estimate { name: name.into(), unit: "logit".into(), mean: v, lo: v, hi: v, n: u64::from(n) });
    }
    out
}

/// The selection of the store whose lessons file is `lessons`, under `policy` (select.rs `policy`).
#[must_use]
pub fn selection(lessons: &Path, policy: select::Policy) -> Selection {
    let mut s = Selection::of(&select::summary::load(lessons), policy, select::risk_of(lessons));
    // The store's judge cost lines are in its `state/`, beside its lessons; the judge this environment runs.
    let current = crate::hook::judge_model(&std::env::var("BORG_PREDICT_MODEL").unwrap_or_default());
    s.judge = crate::judge_length::lengths(&lessons.with_file_name("state"), &current);
    s.boundary = crate::whole::boundary_share();
    // The pool log beside the store's outcomes (pools.rs `path`).
    s.misses = lessons.parent().map(crate::pools::misses).filter(|m| m.checks > 0);
    match lessons.parent().map(|home| ranking(home, s.misses.as_ref())) {
        Some(Ok(r)) => s.ranking = r,
        Some(Err(e)) => s.ranking_refused = Some(e.to_string()),
        None => {}
    }
    s
}

/// The ranking of the store at `home` (`Ranking`): its model (rank.rs `stored`), the checks a learned
/// order filled from the pool log's fold `misses` (pools.rs `Misses`), and the value the refit measured
/// (rank.rs `RankModel::value`; never computed here). None without a model file.
///
/// # Errors
///
/// As rank.rs `read`: a model file that cannot be read or is refused.
pub fn ranking(home: &Path, misses: Option<&crate::pools::Misses>) -> Result<Option<Ranking>, crate::rank::RankError> {
    let Some(m) = crate::rank::stored(home)? else { return Ok(None) };
    let value =
        m.value
            .map(|v| Estimate { name: "logged − today".into(), unit: "changes per check".into(), mean: v.mean, lo: v.lo, hi: v.hi, n: u64::from(v.checks) });
    Ok(Some(Ranking {
        learned: m.in_use(),
        because: m.today_because().map(|t| today_because(t, value.as_ref())),
        reverted: m.today_because() == Some(crate::rank::Today::Reverted),
        half_life: m.half_life,
        moved: m.moved(),
        features: crate::rank::K,
        sessions: m.sessions,
        shown: m.shown,
        rows: m.rows,
        positives: m.positives,
        converged: m.converged,
        at_ms: m.at_ms,
        checks: misses.map_or(0, |x| x.learned),
        differs: misses.map_or(0, |x| x.moved),
        value,
    }))
}

/// Why a store's ranking is today's (`Ranking::because`, shown by `ranking_line` and the web's Conscience
/// tab): no change label to fit on, a fit that failed, or the learned order measured worse (`value`, the
/// refit's measure; rank.rs module doc states when a revert lifts).
#[must_use]
pub fn today_because(t: crate::rank::Today, value: Option<&Estimate>) -> String {
    use crate::rank::Today;
    match (t, value) {
        (Today::NoLabel, _) => "no change label to learn from yet".into(),
        (Today::FitFailed, _) => "the fit failed, so today's stays".into(),
        (Today::Reverted, Some(v)) => format!(
            "the learned order measured worse: {:+.2} [{:+.2}, {:+.2}] changes per check over {} checks; today's holds while that evidence stays in the newest {} sessions",
            v.mean,
            v.lo,
            v.hi,
            v.n,
            crate::select::policy::FIT_SESSIONS
        ),
        (Today::Reverted, None) => {
            format!("the learned order measured worse; today's holds while that evidence stays in the newest {} sessions", crate::select::policy::FIT_SESSIONS)
        }
    }
}

/// The store's ranking as one line (`borg status`): the order in use, and for a learned one its
/// half-life, the features it moved, how often it changed a pool's prefix and its value against today's;
/// for a model file the hooks refuse (`Selection::ranking_refused`), why.
#[must_use]
pub fn ranking_line(r: Option<&Ranking>, refused: Option<&str>) -> String {
    if let Some(why) = refused {
        return format!("today's order (the model file is refused: {why}; the next `borg learn` writes a new one)");
    }
    let Some(r) = r else {
        return "today's order (no model yet: `borg learn` fits one once the store logs its pools)".into();
    };
    let fit = format!("fit on {} sessions, {} changes of {} shown lessons ({} rows fit)", r.sessions, r.positives, r.shown, r.rows);
    let value = r.value.as_ref().map(|v| {
        format!(
            "learned orders against today's on their checks of the newest {} sessions: {:+.2} [{:+.2}, {:+.2}] changes per check over {} checks",
            r.sessions, v.mean, v.lo, v.hi, v.n
        )
    });
    if !r.learned {
        let why = r.because.as_deref().unwrap_or("no learned order in use");
        let mut parts = vec![format!("today's order: {why} · {fit}")];
        // A revert's reason already holds the value.
        parts.extend(value.filter(|_| !r.reverted));
        return parts.join(" · ");
    }
    let half = r.half_life.map_or("no forgetting".to_string(), |h| format!("half-life {h} sessions"));
    let mut parts = vec![format!("learned ({half}, {} of {} features moved off today's) · {fit}", r.moved, r.features)];
    parts.push(match r.checks {
        0 => "no pool check filled by it yet".into(),
        n => format!("filled {n} pool checks in all, prefix differed from today's in {} ({:.0}%)", r.differs, 100.0 * r.differs as f64 / n as f64),
    });
    parts.push(value.unwrap_or_else(|| "value against today's not measured yet (measured at the next refit after a learned order fills a pool)".into()));
    parts.join(" · ")
}

/// `n` with its thousands grouped (`72,000`).
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// One judge's effective length as one line (`borg status`): the budget and whether evidence moved it,
/// the answered share per prompt-size step with what it decided, and the step explored with its chance.
#[must_use]
pub fn judge_length_line(l: &crate::judge_length::Length) -> String {
    use crate::judge_length::Decision;
    let start = crate::hook::END_START_BUDGET;
    let how = if l.start {
        "the start: no decided step moved it".to_string()
    } else if l.chars > start {
        format!("measured, up from the start {}", grouped(start))
    } else {
        format!("measured, down from the start {}", grouped(start))
    };
    let mut parts = vec![format!("{}: session-end budget {} chars ({how})", l.model, grouped(l.chars))];
    let measured: Vec<String> = l
        .steps
        .iter()
        .filter(|s| s.sent > 0)
        .map(|s| {
            let what = match s.decision {
                Decision::Reference => format!("reference, line {:.0}%", 100.0 * l.line.unwrap_or(0.0)),
                Decision::Below => "below the reference".into(),
                Decision::Holds => "holds".into(),
                Decision::Fails => "fails".into(),
                Decision::Open => "open".into(),
            };
            format!("≤{} {:.0}% of {} [{:.0}–{:.0}%] {what}", grouped(s.upto), 100.0 * s.answered as f64 / s.sent as f64, s.sent, 100.0 * s.lo, 100.0 * s.hi)
        })
        .collect();
    parts.push(if measured.is_empty() { "no judge call measured yet".into() } else { format!("answered by prompt size: {}", measured.join(", ")) });
    if l.line.is_none() && !measured.is_empty() {
        parts.push(format!(
            "no reference yet (the smallest steps with {} lessons in {} calls)",
            crate::judge_length::REFERENCE_LESSONS,
            crate::judge_length::MIN_CALLS
        ));
    }
    parts.push(match l.explore {
        Some(up) if l.steps.iter().any(|s| s.upto == up && s.decision == Decision::Fails) => {
            format!("exploring the failed ≤{} on {:.0}% of session-end passes", grouped(up), 100.0 * l.psi)
        }
        Some(up) => format!("exploring ≤{} on {:.0}% of session-end passes", grouped(up), 100.0 * l.psi),
        None => "nothing explored".into(),
    });
    parts.join(" · ")
}

/// `s` as one line (`borg status`, `borg top`): what decides (the default named as such, a policy
/// opted into by its switch), then the checks folded, how often the policy deviated from the fixed
/// rule, the learned decisions the fixed rule took over per reason (only those that happened), the
/// question-count test (`test_line`), what the checks measure for the learned policy (placebos), the
/// monitor's reading (the
/// auto-revert's evidence) with its weights' effective number and largest weight, the stops' latency
/// per harness against its stop budget, and what selection spent per session; a budget and its price
/// only where an engineer set one.
#[must_use]
pub fn selection_line(s: &Selection) -> String {
    let default = s.source == s.default;
    let head = match s.source {
        select::REVERTED_SOURCE => "REVERTED to the fixed rule: the monitor saw harm beyond the gate's share (sticky)".to_string(),
        "learned" => {
            let opt = if default { "" } else { " (opt-in, BORG_SELECT=learned)" };
            if s.gate > 0.0 {
                format!("learned{opt}, gate {:.3} (quality it may still risk below the fixed rule)", s.gate)
            } else if s.fit.is_empty() || s.allowance <= 0.0 {
                format!("learned{opt}, cold start: gate 0, every decision the fixed rule's")
            } else {
                // The ledger's quantile used the allowance up: a deviation passes only on its own
                // positive evidence (select/policy.rs `choose`: risk ≤ 0).
                format!("learned{opt}, gate spent (ledger q05 {:+.3} against allowance {:.3}), deviations need positive evidence", s.ledger, s.allowance)
            }
        }
        "fixed" if default => "the fixed rule (the default; BORG_SELECT=learned opts in to the learned policy)".into(),
        "fixed" => "the fixed rule (BORG_SELECT=fixed)".into(),
        "cap" => "the fixed rule with an ask cap (BORG_STOP_ASK_CAP, evaluation only)".into(),
        "attention" => "attention's cut (BORG_STOP_ATTENTION=on, evaluation only)".into(),
        other => other.to_string(),
    };
    if s.checks == 0 {
        return format!("{head} · no graded check folded yet");
    }
    let mut parts = vec![head, format!("{} checks", s.checks)];
    if !s.deviations.is_empty() {
        parts.push(format!("deviated: {}", s.deviations.iter().map(|c| format!("{} {}/{}", c.name, c.part, c.whole)).collect::<Vec<_>>().join(", ")));
    }
    let fell: Vec<String> = s.fallbacks.iter().filter(|c| c.part > 0).map(|c| format!("{} {}", c.name, c.part)).collect();
    if !fell.is_empty() {
        parts.push(format!("learned decisions the fixed rule took over: {}", fell.join(", ")));
    }
    if let Some(t) = &s.test {
        parts.push(test_line(t));
    }
    if let Some(m) = &s.measurement {
        // Withholding's share and the lift readout's progress, once a check could withhold.
        match m.psi > 0.0 {
            true => {
                parts.push(format!("placebos {} drawn ({} withheld, mean withhold chance {:.0}%), {} judged", m.placebos, m.withheld, 100.0 * m.psi, m.judged));
                parts.push(match m.arisen >= m.arisen_needed {
                    true => format!("lift readout due: {} arisen withheld placebos (borg debug select --replay)", m.arisen),
                    false => format!("lift readout due at {} arisen withheld placebos, {} so far", m.arisen_needed, m.arisen),
                });
            }
            false => parts.push(format!("placebos {} drawn, {} judged", m.placebos, m.judged)),
        }
        if m.tail_shown > 0 {
            parts.push(format!("tail {} shown past the pool, {} applied", m.tail_shown, m.tail_applied));
        }
    }
    if let Some(m) = &s.misses {
        parts.push(misses_line(m, s.boundary));
    }
    if let Some(e) = &s.evaluation {
        let reading = match e.ucb {
            Some(u) => format!("monitor {:+.3}, bound {u:+.3} over {} sessions (below 0 reverts)", e.mean, e.sessions),
            None => format!("monitor {:+.3} over {} sessions, no bound yet", e.mean, e.sessions),
        };
        parts.push(format!("{reading}, ESS {:.0} of {} weighed, largest weight {:.1}× the mean", e.ess, e.units, e.max_weight));
    }
    if !s.latency.is_empty() {
        let secs = |ms: u64| format!("{:.1} s", ms as f64 / 1000.0);
        let each: Vec<String> = s
            .latency
            .iter()
            .map(|l| {
                let budget = l.budget_ms.map_or_else(String::new, |b| format!(" of {}", secs(b)));
                let failed = if l.over > 0 { format!(", {} failed", l.over) } else { String::new() };
                let last = if l.last_ms > 0 { format!(", last {}", crate::stats::day(l.last_ms)) } else { String::new() };
                format!("{} {}{budget}{failed}{last}", l.harness, secs(l.p95_ms))
            })
            .collect();
        parts.push(format!("stop p95 {}", each.join("; ")));
    }
    if s.sessions > 0 && !s.spend.is_empty() {
        let n = s.sessions as f64;
        let (usd, rounds) = s.spend.iter().fold((0.0, 0), |(u, r), x| (u + x.usd, r + x.rounds));
        parts.push(format!("${:.2} and {:.1} extra rounds per session ({} sessions)", usd / n, rounds as f64 / n, s.sessions));
    }
    if let Some(b) = &s.budget {
        parts.push(format!("budget {:.0} pool tokens per session: {:.0} read, price {:.2e} per token", b.tokens, b.spent, b.price));
    }
    parts.join(" · ")
}

/// The pool log as one part of the selection line (pools.rs `Misses`): the checks it holds and its size,
/// the exploration share, and of the first applies at grade ≥ 2 those the fill order ranked low (past
/// half the pool, or shown only by a draw past it) with their causes, the most frequent first.
#[must_use]
pub fn misses_line(m: &crate::pools::Misses, share: f64) -> String {
    let size = format!("{:.1} MB", m.at as f64 / 1_048_576.0);
    let explore = if share > 0.0 {
        format!("exploration {:.0}% of the budget and of the dropped lessons", 100.0 * share)
    } else {
        "exploration off (BORG_BOUNDARY=off)".into()
    };
    let head = format!("pool log {} checks ({size}), {explore}", m.checks);
    if m.positives == 0 {
        return format!("{head}, no first apply at grade ≥ 2 yet");
    }
    let mut causes: Vec<&(String, u64)> = m.causes.iter().filter(|(_, n)| *n > 0).collect();
    causes.sort_by_key(|c| std::cmp::Reverse(c.1));
    let why = if causes.is_empty() { String::new() } else { format!(": {}", causes.iter().map(|(c, n)| format!("{c} {n}")).collect::<Vec<_>>().join(", ")) };
    format!("{head}, {} of {} first applies at grade ≥ 2 ranked low ({} shown by a draw){why}", m.low, m.positives, m.drawn)
}

/// `borg status`'s line of the turn-end check: where it runs (detached, check_async.rs, or at the stop
/// with `BORG_ASYNC=off`), and what the detached checks did (`t`, stats.rs `async_tally`): model calls,
/// failed ones and those that took their whole limit, jobs a newer stop superseded or that found the
/// session ended, the call limit a check gets now (`limit`, check_async.rs `call_limit`), the largest
/// peak memory, and the lessons a check showed its model (an `a2` line costs more, so fewer fit).
#[must_use]
pub fn async_line(t: &crate::stats::AsyncTally, on: bool, limit: std::time::Duration, line: &str) -> String {
    let head = if on { "detached, the stop never waits (BORG_ASYNC=off checks at the stop)" } else { "at the stop, which waits for it (BORG_ASYNC=off)" };
    let mut parts = vec![head.to_string()];
    if on {
        parts.push(format!("call limit now {} s", limit.as_secs()));
    }
    if t.checks + t.superseded + t.gone + t.unstarted > 0 {
        let at_limit = format!("{} at the limit, {} s last", t.timed_out, t.limit_ms / 1000);
        parts.push(format!("{} detached checks (${:.2}), {} failed ({at_limit})", t.checks, t.usd, t.failed));
        parts.push(format!("{} superseded by a newer stop, {} after the session ended", t.superseded, t.gone));
        if t.unstarted > 0 {
            parts.push(format!("{} never started (their job could not be written or run)", t.unstarted));
        }
        parts.push(format!("peak memory {} MB", t.rss_kb.div_ceil(1024)));
        parts.push(format!("{:.1} lessons shown per check (line {line})", t.lessons));
    }
    parts.join(" · ")
}

/// The question-count test as one part of the selection line: the checks it ran, its controls, those
/// the gate refused, those the summary still holds once compaction dropped some (`kept`, what the
/// readout reads), the risk share in force (`set` names the collective's own; 0 says it is off), and
/// the readout: when it is due, and once due its ask-against-free estimate.
fn test_line(t: &Test) -> String {
    let risk = if t.set { format!("risk {:.2} (the collective's)", t.risk) } else { format!("risk {:.2}", t.risk) };
    match (t.ran, t.risk <= 0.0) {
        (0, true) => return "question-count test off (risk 0)".into(),
        (0, false) => return format!("question-count test: no check yet, {risk}"),
        _ => {}
    }
    let kept = if t.kept < t.ran { format!(", {} still in the summary", t.kept) } else { String::new() };
    let head =
        format!("question-count test {} drawn ({} control, {} refused by the gate{kept}) in {} sessions, {risk}", t.ran, t.control, t.refused, t.sessions);
    match (&t.ask_free, t.due) {
        (Some(e), true) => format!("{head}; readout: grade 2 asked − handed over {:+.1} [{:+.1}, {:+.1}] points changed", e.mean, e.lo, e.hi),
        (None, true) => format!("{head}; readout due, no judged grade 2 on both routes yet"),
        (_, false) => format!("{head}; readout after {} checks in {} sessions, or {} sessions", t.due_checks, t.due_min_sessions, t.due_sessions),
    }
}

/// `render` with the collective's selection line under it, when `borg top` shows one (`Selection::shown`).
#[must_use]
pub fn render_with(name: &str, share: Share, drones: &[Drone], inbox: &Inbox, select: Option<&Selection>, now: i64) -> String {
    let mut s = render(name, share, drones, inbox, now);
    if let Some(sel) = select.filter(|s| s.shown()) {
        s.push_str(&format!("  selection: {}\n", selection_line(sel)));
    }
    s
}

/// The hand-offs not taken yet under a collective's screen (handoff/ `top_lines`), each cut to a
/// message's width; nothing when there are none.
pub fn handoffs_text(lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut s = format!("  hand-offs: {} not taken (borg handoff)\n", lines.len());
    for l in lines {
        s.push_str(&format!("    {}\n", cut(l, MESSAGE_CHARS)));
    }
    s
}

/// The line over the collectives when borg itself needs the engineer, none otherwise: a newer release
/// than this borg (`checked`, the last release check; ignored while `check` is off,
/// `BORG_UPDATE_CHECK=off`), then per store in `stores` (only one with `mesh/`) each member nothing
/// syncs with, and each member on an older protocol with what it misses (protocol.rs `NOTES`). A
/// member on this node's protocol, even on a newer borg, is no news here (`borg status` lists it).
pub fn version_line<'a>(stores: impl IntoIterator<Item = &'a Path>, checked: Option<&update::Checked>, check: bool) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(l) = checked.and_then(|c| c.latest.as_deref()).filter(|l| check && update::newer(l, update::VERSION)) {
        parts.push(format!("borg {l} is released, this is {}: borg update", update::VERSION));
    }
    let aliases = collective::aliases();
    let ours = protocol::current();
    for home in stores.into_iter().filter(|h| h.join("mesh").is_dir()) {
        let versions = protocol::versions(home);
        let mismatches = protocol::mismatches(home);
        let name = |key: &str| aliases.display(&protocol::member(key, versions.get(key)));
        for (key, m) in &mismatches {
            parts.push(format!("nothing syncs with {} ({}, this node {})", name(key), m.theirs, m.ours));
        }
        for (key, v) in versions.iter().filter(|(k, v)| v.protocol < ours && !mismatches.contains_key(*k)) {
            parts.push(format!("{} on /{} misses {}", name(key), v.protocol, protocol::misses(v.protocol, ours)));
        }
    }
    parts.dedup();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The collectives to show: the one `dir` routes to, or every one on this machine.
fn routes(dir: Option<&str>) -> Result<Vec<Route>, TopError> {
    let cfg = collective::load()?;
    let base = learn::home();
    Ok(match dir {
        Some(d) => vec![collective::route(cfg.as_ref(), d, &base)].into_iter().filter(|r| *r != Route::Off).collect(),
        None => install::collectives(cfg.as_ref(), &base),
    })
}

/// Every collective to show with its drones, and the line on borg itself over them (`version_line`,
/// over every collective `dir` routes to, shown or not) (top_live.rs).
///
/// # Errors
/// `TopError::Config` when the collectives config cannot be read.
pub fn gather(dir: Option<&str>, now: i64) -> Result<(Vec<crate::top_live::Coll>, Option<String>), TopError> {
    let mut out = Vec::new();
    let routes = routes(dir)?;
    let stores: Vec<&Path> = routes
        .iter()
        .filter_map(|r| match r {
            Route::Collective { home, .. } => Some(home.as_path()),
            Route::Off => None,
        })
        .collect();
    let version = version_line(stores, update::checked().as_ref(), update::on());
    for r in &routes {
        let Route::Collective { name, home, share } = r else { continue };
        presence::prune(home, now);
        let (mut ds, names) = named(home, collective::may_sync(r), now);
        for d in &mut ds {
            d.p.engineer = names.display(&d.p.engineer);
        }
        let inbox = inbox(home, &ds, names, now);
        let handoffs = crate::handoff::top_lines(home, now);
        if ds.is_empty() && inbox.recent.is_empty() && handoffs.is_empty() && dir.is_none() {
            continue;
        }
        // Every frame: the cache and its tail, never a rebuild of the whole log (select/summary.rs `peek`);
        // the checks' hooks keep the cache current.
        let lessons = home.join("lessons.jsonl");
        let summary = select::summary::peek(&lessons);
        let select = Some(Selection::of(&summary, select::policy(), select::risk_of(&lessons))).filter(Selection::shown).map(|s| selection_line(&s));
        out.push(crate::top_live::Coll { name: name.clone(), home: home.clone(), share: *share, drones: ds, inbox, select, handoffs });
    }
    Ok((out, version))
}

/// The printed screen, with the line on borg itself first (`version_line`; not in `--json`).
fn screen(dir: Option<&str>, json_out: bool, now: i64, jobs: &[String]) -> Result<String, TopError> {
    let routes = routes(dir)?;
    let text = screen_of(&routes, dir.is_some(), &engineer_dir(dir), msg::caller, json_out, now);
    if json_out {
        return Ok(text);
    }
    let stores = routes.iter().filter_map(|r| match r {
        Route::Collective { home, .. } => Some(home.as_path()),
        Route::Off => None,
    });
    let mut header = String::new();
    if let Some(v) = version_line(stores, update::checked().as_ref(), update::on()) {
        header.push_str(&v);
        header.push_str("\n\n");
    }
    for line in jobs {
        header.push_str(line);
        header.push('\n');
    }
    if header.is_empty() {
        Ok(text)
    } else {
        header.push_str(&text);
        Ok(header)
    }
}

/// The printed screen (or `--json`) of the collectives `routes`, `one` when `--dir` named the one to
/// show (shown even with nothing in it); when `caller` finds no session (`engineer_looks`), the text
/// screen acknowledges the messages to the engineer of the repo at `cwd` whose text it prints
/// (`prints_text`, `acknowledge`).
fn screen_of(
    routes: &[Route],
    one: bool,
    cwd: &str,
    caller: impl Fn(&[Drone]) -> Result<Option<(String, &'static str)>, msg::MsgError>,
    json_out: bool,
    now: i64,
) -> String {
    let mut text = String::new();
    let mut all = Vec::new();
    // Every collective's drones, and what each store's text screen printed: whether the engineer is
    // the one looking, and so acknowledges it, is known once all are gathered.
    let (mut gathered, mut printed) = (Vec::new(), Vec::new());
    for r in routes {
        let Route::Collective { name, home, share } = r else { continue };
        presence::prune(home, now);
        let (mut ds, names) = named(home, collective::may_sync(r), now);
        // An engineer shows by name (names.rs: their alias, else their git user.name), peers' too.
        for d in &mut ds {
            d.p.engineer = names.display(&d.p.engineer);
        }
        let inbox = inbox(home, &ds, names, now);
        let sel = selection(&home.join("lessons.jsonl"), select::policy());
        let handoffs = crate::handoff::top_lines(home, now);
        if json_out {
            let mut v = to_json_with(name, *share, &ds, &inbox);
            v["select"] = json!(sel);
            v["handoffs"] = crate::handoff::board(home, now)["handoffs"].take();
            all.push(v);
        } else if !ds.is_empty() || !inbox.recent.is_empty() || !handoffs.is_empty() || one {
            text.push_str(&render_with(name, *share, &ds, &inbox, Some(&sel), now));
            text.push_str(&handoffs_text(&handoffs));
            text.push('\n');
            printed.push((home, inbox.recent.into_iter().filter(|m| prints_text(&ds, &inbox.names, &inbox.here, m)).collect::<Vec<_>>()));
        }
        gathered.push(ds);
    }
    if !printed.is_empty() && engineer_looks(caller, gathered.iter().map(Vec::as_slice)) {
        let mut done = HashSet::new();
        for (home, recent) in &printed {
            acknowledge(home, cwd, &recent.iter().collect::<Vec<_>>(), &mut done, now);
        }
    }
    if json_out {
        return serde_json::to_string_pretty(&all).unwrap_or_default() + "\n";
    }
    if text.is_empty() {
        text = "no drones (borg top lists sessions whose hooks ran in the last day)\n".into();
    }
    text
}

pub fn main(args: &[&str]) -> i32 {
    let (mut dir, mut once, mut json_out) = (None, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match *a {
            "--dir" if dir.is_none() => match it.next() {
                Some(d) => dir = Some(*d),
                None => return usage("--dir needs a value"),
            },
            "--once" => once = true,
            "--json" => json_out = true,
            a => return usage(&format!("unknown flag {a}")),
        }
    }
    if !json_out && !once && std::io::stdout().is_terminal() {
        return crate::top_live::run(dir);
    }
    print_screen(dir, json_out)
}

fn print_screen(dir: Option<&str>, json_out: bool) -> i32 {
    // Local scheduling state does not depend on collective routing.
    let jobs = if dir.is_none() && !json_out { crate::schedule::top_lines() } else { Vec::new() };
    match screen(dir, json_out, learn::now_ms(), &jobs) {
        Ok(s) => {
            print!("{s}");
            0
        }
        Err(e) => {
            eprintln!("borg top: {e}");
            if !jobs.is_empty() {
                let mut out = std::io::stdout().lock();
                // A closed pipe must not replace the configuration failure.
                let _ = jobs.iter().try_for_each(|line| writeln!(out, "{line}"));
            }
            1
        }
    }
}

fn usage(why: &str) -> i32 {
    eprintln!("borg top: {why}\nusage: borg top [--once] [--json] [--dir DIR]");
    2
}

/// Why `borg top` cannot show collectives: their config cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum TopError {
    #[error(transparent)]
    Config(#[from] collective::ConfigError),
}

#[cfg(test)]
pub(crate) fn tests_fixture() -> Vec<Drone> {
    tests::fixture()
}

#[cfg(test)]
pub(crate) fn tests_inbox() -> Inbox {
    tests::inbox_fixture()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_async_line_says_where_the_check_runs_and_what_it_did() {
        use crate::stats::AsyncTally;
        let secs = std::time::Duration::from_secs(45);
        assert_eq!(super::async_line(&AsyncTally::default(), false, secs, "a2"), "at the stop, which waits for it (BORG_ASYNC=off)");
        let fresh = super::async_line(&AsyncTally::default(), true, secs, "a2");
        assert_eq!(fresh, "detached, the stop never waits (BORG_ASYNC=off checks at the stop) · call limit now 45 s");
        let t =
            AsyncTally { checks: 12, failed: 2, timed_out: 1, superseded: 3, gone: 1, unstarted: 0, limit_ms: 45_000, rss_kb: 38_000, lessons: 41.3, usd: 0.5 };
        let l = super::async_line(&t, true, secs, "a2");
        for part in [
            "12 detached checks ($0.50), 2 failed (1 at the limit, 45 s last)",
            "3 superseded by a newer stop, 1 after the session ended",
            "peak memory 38 MB",
            "41.3 lessons shown per check (line a2)",
        ] {
            assert!(l.contains(part), "{part}: {l}");
        }
        assert!(!l.contains("never started"), "{l}");
        let lost = super::async_line(&AsyncTally { unstarted: 2, ..t }, true, secs, "a2");
        assert!(lost.contains("2 never started (their job could not be written or run)"), "{lost}");
    }

    use super::*;

    fn p(session: &str, engineer: &str, started: i64, ms: i64, event: &str, prompt: &str, files: &[&str]) -> Presence {
        Presence {
            session: session.into(),
            harness: "claude".into(),
            engineer: engineer.into(),
            repo: "borg-ai".into(),
            collective: "corp".into(),
            prompt: prompt.into(),
            files: files.iter().map(|f| f.to_string()).collect(),
            event: event.into(),
            ms,
            started,
            pid: None,
        }
    }

    const NOW: i64 = 10_000_000;

    pub(crate) fn fixture() -> Vec<Drone> {
        let local = vec![
            p("aaaa1111-x", "alice@x", 100, NOW - 5_000, "post_tool", "fix the flaky sync test", &["crates/borg-mesh/src/sync.rs", "src/recon.rs"]),
            p("cccc3333-x", "alice@x", 300, NOW - presence::IDLE_MS - 60_000, "stop", "write the release notes for the mesh daemon and more words", &[]),
        ];
        let remote = vec![bobs(p("bbbb2222-y", "bob@y", 200, NOW - 120_000, "stop", "review PR 42", &["README.md"]))];
        assemble(local, remote, &book(), NOW, |_| true, |p| p.session.starts_with("aaaa"))
    }

    /// A drone of Bob's node, whose machine record names its host and Bob.
    fn bobs(p: Presence) -> presence::Remote {
        let names = vec![presence::Named { email: "bob@y".into(), name: "Bob".into() }];
        let machine = presence::Machine { host: "bob-laptop".into(), names, ..presence::Machine::default() };
        presence::Remote { p, key: "beefcafe".repeat(8), sig: String::new(), machine: Some(serde_json::to_string(&machine).unwrap()), msig: String::new() }
    }

    /// The fixture's names: Alice learned here, Bob from his machine record.
    pub(crate) fn book() -> Book {
        let remote = [bobs(p("bbbb2222-y", "bob@y", 200, NOW - 120_000, "stop", "", &[]))];
        Book::from_parts([("alice@x".to_string(), "Alice".to_string())].into(), &remote)
    }

    fn message(by: &str, name: &str, to: &str, kind: msg::Kind, ms: i64, text: &str) -> Message {
        message_on("n1", by, name, to, kind, ms, text)
    }

    fn message_on(node: &str, by: &str, name: &str, to: &str, kind: msg::Kind, ms: i64, text: &str) -> Message {
        let from = msg::Sender { by: by.into(), name: name.into(), harness: "claude".into(), node: node.into() };
        Message::new(kind, &from, to, None, ms, text)
    }

    pub(crate) fn inbox_fixture() -> Inbox {
        Inbox {
            unread: [("aaaa1111-x".to_string(), 2), ("cccc3333-x".to_string(), 0)].into_iter().collect(),
            recent: vec![
                message("cccc3333-x", "Three of Three", "aaaa1111-x", msg::ASK, NOW - 60_000, "which   test\nflakes?"),
                message("engineer:alice@x", "alice@x", msg::ALL, msg::TELL, NOW - 120_000, "release at five"),
                message_on(&"feed".repeat(16), "gone-session", "Six of Six", "zzzz9999-q", msg::TELL, NOW - 180_000, "done"),
            ],
            day: 3,
            here: "n1".into(),
            names: book(),
            listen: [("aaaa1111-x".to_string(), crate::listen::Status::Waits), ("cccc3333-x".to_string(), crate::listen::Status::Listens)]
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn renders_one_screen_per_collective() {
        let out = render("corp", Share::Team, &fixture(), &inbox_fixture(), NOW);
        let expected = "\
corp (team): 3 drone(s), 2 active, 1 remote
    #  DRONE                                SESSION  ON             STATE    WAKE     IDLE UNREAD  DOING                                    FILES
    1  Alice · borg-ai · claude             aaaa111… here           paused   waiter     5s      2  fix the flaky sync test                  crates/borg-mesh/src/sync.rs, src/recon.rs
    2  Bob · borg-ai · claude               bbbb222… bob-laptop     waiting  -          2m      -  review PR 42                             README.md
    3  Alice · borg-ai · claude #2          cccc333… here           idle     on        31m      0  write the release notes for the mesh da…
  messages: 3 in the last day, 2 unread
      1m  Alice · borg-ai · claude #2 asks -> Alice · borg-ai · claude: which test flakes?
      2m  Alice -> collective: release at five
      3m  Six of Six on feedfeedfeed -> zzzz9999: done
";
        assert_eq!(out, expected, "\n{out}");
        let none = Inbox::default();
        assert_eq!(render("private", Share::Local, &[], &none, NOW), "private (local, never leaves this machine): 0 drone(s), 0 active, 0 remote\n");
    }

    /// A store's selection after 480 checks: the learned policy opted into, with gate budget, its route
    /// deviations, the placebos the checks drew, the monitor's reading and weights, spend from both
    /// check channels.
    fn learned() -> Selection {
        let spend = |source: &str, rounds, usd| Spend { source: source.into(), calls: 1, rounds, usd };
        let evaluation = Evaluation { sessions: 12, mean: 0.004, ucb: Some(0.031), units: 300, ess: 180.0, max_weight: 6.5, truncated: 3 };
        Selection {
            policy: "learned",
            default: "fixed",
            source: "learned",
            gate: 0.12,
            checks: 480,
            sessions: 12,
            deviations: vec![Count { name: "route".into(), part: 5, whole: 400 }],
            spend: vec![spend("stop", 4, 3.0), spend("live", 0, 2.04)],
            evaluation: Some(evaluation),
            measurement: Some(Measurement {
                placebos: 40,
                judged: 31,
                withheld: 12,
                psi: 0.08,
                arisen: 5,
                arisen_needed: 93,
                tail_shown: 12,
                tail_applied: 3,
                placebos_needed: 100,
            }),
            test: Some(Test {
                risk: 0.1,
                ran: 30,
                control: 9,
                refused: 4,
                sessions: 6,
                kept: 30,
                due_checks: 300,
                due_sessions: 30,
                due_min_sessions: 15,
                ..Test::default()
            }),
            ..Selection::default()
        }
    }

    /// The judge's effective length in a store's selection (`borg status`, borg web, `borg top --json`):
    /// read from the store's judge cost lines per model, the current judge listed even without any; its
    /// line names the budget, each measured step's share with its decision, and what is explored.
    #[test]
    fn the_judges_effective_length_is_read_from_the_stores_cost_lines_and_shown() {
        let home = std::env::temp_dir().join(format!("borg-top-judge-length-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("state")).unwrap();
        let line = |chars: usize, n: u64, a: u64| {
            format!(
                "judge call=1 pending={n} resolved={a} chars={chars} returned= unmatched= verdicts=changed:{a},ignored:0,not_arisen:0,consequence_remains:0,unclear:{} reason_chars=1 model=x:big at=end\n",
                n - a
            )
            .repeat(10)
        };
        std::fs::write(home.join("state/s.cost"), line(30_000, 40, 20) + &line(70_000, 30, 15) + &line(100_000, 30, 15)).unwrap();
        let sel = selection(&home.join("lessons.jsonl"), select::policy());
        let big = sel.judge.iter().find(|l| l.model == "x:big").expect("the store's judge");
        assert_eq!((big.chars, big.start, big.explore), (108_000, false, Some(162_000)));
        assert_eq!(
            judge_length_line(big),
            "x:big: session-end budget 108,000 chars (measured, up from the start 72,000) · answered by prompt size: ≤32,000 50% of 400 [45–55%] reference, line 42%, ≤72,000 50% of 300 [44–56%] holds, ≤108,000 50% of 300 [44–56%] holds · exploring ≤162,000 on 20% of session-end passes"
        );
        let v = serde_json::to_value(&sel).unwrap();
        assert_eq!(v["judge"].as_array().map(|a| a.iter().any(|j| j["model"] == "x:big" && j["chars"] == 108_000)), Some(true), "{v}");
        let none = crate::judge_length::Length::of("y:new", &crate::judge_length::Steps::new());
        assert_eq!(
            judge_length_line(&none),
            "y:new: session-end budget 72,000 chars (the start: no decided step moved it) · no judge call measured yet · exploring ≤108,000 on 20% of session-end passes"
        );
        assert_eq!((grouped(0), grouped(999), grouped(1_000), grouped(1_234_567)), ("0".into(), "999".into(), "1,000".into(), "1,234,567".into()));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The ranking line: no model, today's with each reason (no change label, a failed fit, the learned
    /// order measured worse), and a learned order with how far it moved the pools and the refit's
    /// measured value.
    #[test]
    fn the_ranking_line_says_which_order_fills_the_pool() {
        use crate::rank::Today;
        assert!(ranking_line(None, None).starts_with("today's order (no model yet"), "{}", ranking_line(None, None));
        let today = Ranking {
            because: Some(today_because(Today::NoLabel, None)),
            features: 8,
            sessions: 54,
            shown: 44_842,
            rows: 10_575,
            positives: 0,
            converged: true,
            ..Ranking::default()
        };
        assert_eq!(
            ranking_line(Some(&today), None),
            "today's order: no change label to learn from yet · fit on 54 sessions, 0 changes of 44842 shown lessons (10575 rows fit)"
        );
        let worse = Estimate { mean: -0.3, lo: -0.6, hi: -0.02, n: 40, ..Estimate::default() };
        let reverted =
            Ranking { because: Some(today_because(Today::Reverted, Some(&worse))), reverted: true, value: Some(worse), positives: 485, ..today.clone() };
        assert_eq!(
            ranking_line(Some(&reverted), None),
            "today's order: the learned order measured worse: -0.30 [-0.60, -0.02] changes per check over 40 checks; today's holds while that evidence stays in the newest 256 sessions · fit on 54 sessions, 485 changes of 44842 shown lessons (10575 rows fit)"
        );
        assert!(
            ranking_line(Some(&Ranking { because: Some(today_because(Today::FitFailed, None)), ..today.clone() }), None)
                .starts_with("today's order: the fit failed, so today's stays · ")
        );
        let learned = Ranking { learned: true, because: None, half_life: Some(8), moved: 2, checks: 40, differs: 10, positives: 485, ..today };
        assert_eq!(
            ranking_line(Some(&learned), None),
            "learned (half-life 8 sessions, 2 of 8 features moved off today's) · fit on 54 sessions, 485 changes of 44842 shown lessons (10575 rows fit) · filled 40 pool checks in all, prefix differed from today's in 10 (25%) · value against today's not measured yet (measured at the next refit after a learned order fills a pool)"
        );
        let valued = Ranking { value: Some(Estimate { mean: 0.3, lo: 0.02, hi: 0.6, n: 40, ..Estimate::default() }), checks: 0, half_life: None, ..learned };
        assert!(
            ranking_line(Some(&valued), None).ends_with("no pool check filled by it yet · learned orders against today's on their checks of the newest 54 sessions: +0.30 [+0.02, +0.60] changes per check over 40 checks"),
            "{}",
            ranking_line(Some(&valued), None)
        );
    }

    /// A store's ranking from its model file: none without one; a learned one with the pool log's counts.
    #[test]
    fn the_ranking_reads_the_stores_model_and_the_pool_logs_counts() {
        let home = std::env::temp_dir().join(format!("borg-top-ranking-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(ranking(&home, None).unwrap(), None);
        let mut m = crate::rank::RankModel { half_life: Some(16), sessions: 9, positives: 4, rows: 30, ..crate::rank::RankModel::prior() };
        m.coef[crate::rank::VECTOR] = 1.5;
        m.sd[crate::rank::VECTOR] = 0.4;
        m.hash = m.content_hash();
        crate::rank::write(&home, &m).unwrap();
        let misses = crate::pools::Misses { learned: 7, moved: 3, ..Default::default() };
        let r = ranking(&home, Some(&misses)).unwrap().unwrap();
        assert_eq!((r.learned, r.half_life, r.moved, r.features, r.checks, r.differs, r.value), (true, Some(16), 1, 8, 7, 3, None));
        assert_eq!((r.because, r.reverted), (None, false));
        assert!(r.converged, "the prior's fit converged");
        // A model file the hooks refuse is no "no model yet": the status line says why.
        let text = std::fs::read_to_string(crate::rank::path(&home)).unwrap();
        std::fs::write(crate::rank::path(&home), text.replacen(r#""v":1"#, r#""v":2"#, 1)).unwrap();
        let s = selection(&home.join("lessons.jsonl"), select::Policy::Learned);
        assert_eq!(s.ranking, None);
        let line = ranking_line(s.ranking.as_ref(), s.ranking_refused.as_deref());
        assert!(line.contains("refused") && line.contains("version 2 (this binary reads 1)"), "{line}");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The pool log's part of the selection line: its checks, size and share, then the low first applies
    /// by cause, the most frequent first, causes that never happened left out.
    #[test]
    fn the_misses_line_names_the_causes_of_low_first_applies() {
        let causes = |v: &[(&str, u64)]| v.iter().map(|(c, n)| (c.to_string(), *n)).collect();
        let m = crate::pools::Misses {
            at: 3 * 1_048_576 / 2,
            checks: 40,
            positives: 12,
            low: 5,
            drawn: 2,
            causes: causes(&[("scope", 0), ("no_word_match", 1), ("demoted", 3), ("other", 1)]),
            ..Default::default()
        };
        assert_eq!(
            misses_line(&m, 0.15),
            "pool log 40 checks (1.5 MB), exploration 15% of the budget and of the dropped lessons, 5 of 12 first applies at grade ≥ 2 ranked low (2 shown by a draw): demoted 3, no_word_match 1, other 1"
        );
        let none = crate::pools::Misses { positives: 0, ..m };
        assert!(misses_line(&none, 0.0).ends_with("exploration off (BORG_BOUNDARY=off), no first apply at grade ≥ 2 yet"), "{}", misses_line(&none, 0.0));
    }

    #[test]
    fn the_selection_line_says_what_decides_and_prices_spend_only_under_a_budget() {
        use select::Policy;
        use select::summary::Summary;
        let fresh = |policy, default| Selection { default, ..Selection::of(&Summary::default(), policy, None) };
        // The fixed rule as the default names itself so and the opt-in; the learned policy opted into says so.
        let fixed = fresh(Policy::Fixed, "fixed");
        assert_eq!(selection_line(&fixed), "the fixed rule (the default; BORG_SELECT=learned opts in to the learned policy) · no graded check folded yet");
        assert!(!fixed.shown(), "the default with nothing folded: nothing to show on the drones screen");
        let opted = fresh(Policy::Learned, "fixed");
        assert_eq!(
            selection_line(&opted),
            "learned (opt-in, BORG_SELECT=learned), cold start: gate 0, every decision the fixed rule's · no graded check folded yet"
        );
        assert!(opted.shown(), "a switch decides: shown");
        // Where the learned policy is the default, the fixed rule is the switch.
        assert_eq!(selection_line(&fresh(Policy::Fixed, "learned")), "the fixed rule (BORG_SELECT=fixed) · no graded check folded yet");
        assert!(!fresh(Policy::Learned, "learned").shown() && fresh(Policy::Fixed, "learned").shown());
        let d = select::precedence(None, None, false);
        assert_eq!(Selection::of(&Summary::default(), Policy::Cap(2), None).default, d.name(), "the default is select.rs's, no switch set");
        assert!(!Selection::of(&Summary::default(), d, None).shown());
        let mut s = learned();
        let line = selection_line(&s);
        assert_eq!(
            line,
            "learned (opt-in, BORG_SELECT=learned), gate 0.120 (quality it may still risk below the fixed rule) · 480 checks · deviated: route 5/400 · question-count test 30 drawn (9 control, 4 refused by the gate) in 6 sessions, risk 0.10; readout after 300 checks in 15 sessions, or 30 sessions · placebos 40 drawn (12 withheld, mean withhold chance 8%), 31 judged · lift readout due at 93 arisen withheld placebos, 5 so far · tail 12 shown past the pool, 3 applied · monitor +0.004, bound +0.031 over 12 sessions (below 0 reverts), ESS 180 of 300 weighed, largest weight 6.5× the mean · $0.42 and 0.3 extra rounds per session (12 sessions)"
        );
        assert!(!line.contains("budget") && !line.contains("price"), "no budget set: spend measured, never priced: {line}");
        let mut early = learned();
        early.evaluation = Some(Evaluation { ucb: None, sessions: 3, units: 40, ess: 12.4, max_weight: 3.0, ..Evaluation::default() });
        let line = selection_line(&early);
        assert!(line.contains(" · monitor +0.000 over 3 sessions, no bound yet, ESS 12 of 40 weighed, largest weight 3.0× the mean · "), "{line}");
        early.latency = vec![
            Latency { harness: "codex".into(), checks: 20, p50_ms: 10_000, p95_ms: 19_000, budget_ms: Some(30_000), over: 1, last_ms: 1_793_711_932_342 },
            Latency { harness: "claude".into(), checks: 1, p50_ms: 4_000, p95_ms: 4_000, budget_ms: None, over: 0, last_ms: 0 },
        ];
        let line = selection_line(&early);
        assert!(
            line.contains(" · stop p95 codex 19.0 s of 30.0 s, 1 failed, last 2026-11-03; claude 4.0 s · $"),
            "per harness, against its stop budget, dated: {line}"
        );
        s.budget = Some(Budget { tokens: 30_000.0, spent: 24_000.0, price: 0.0002 });
        assert!(selection_line(&s).ends_with(" · budget 30000 pool tokens per session: 24000 read, price 2.00e-4 per token"), "{}", selection_line(&s));
        s.source = select::REVERTED_SOURCE;
        assert!(selection_line(&s).starts_with("REVERTED to the fixed rule"), "{}", selection_line(&s));
    }

    /// A gate of 0 is a cold start only without a fit or an allowance; a positive allowance the ledger's
    /// quantile used up is a spent gate, where a deviation needs positive evidence (a team store on
    /// 2026-10-31: allowance 0.076, ledger q05 −0.102, 74 evidence and test decisions that day).
    #[test]
    fn a_spent_gate_is_not_a_cold_start() {
        use select::Policy;
        use select::summary::{Gate, Summary};
        let line = |s: &Summary| selection_line(&Selection { default: "learned", ..Selection::of(s, Policy::Learned, None) });
        let mut s = Summary::default();
        s.fit.key = "3556601-bc6d6191".into();
        // A fit whose ledger accrued nothing yet: cold start.
        assert!(line(&s).starts_with("learned, cold start: gate 0, every decision the fixed rule's"), "{}", line(&s));
        s.gate = Gate { gain: vec![-0.1018; select::policy::DRAWS], allowance: 0.0760, ..Gate::default() };
        let spent = Selection::of(&s, Policy::Learned, None);
        assert_eq!((spent.gate, spent.allowance, spent.ledger), (0.0, 0.0760, -0.1018));
        assert!(line(&s).starts_with("learned, gate spent (ledger q05 -0.102 against allowance 0.076), deviations need positive evidence · "), "{}", line(&s));
        // No fit: whatever the ledger says, the prior decides as the fixed rule.
        s.fit.key.clear();
        assert!(line(&s).starts_with("learned, cold start: gate 0"), "{}", line(&s));
        // An allowance the ledger leaves room in: the gate as before.
        s.fit.key = "3556601-bc6d6191".into();
        s.gate.gain = vec![-0.05; select::policy::DRAWS];
        assert!(line(&s).starts_with("learned, gate 0.026 (quality it may still risk below the fixed rule)"), "{}", line(&s));
        // Another policy shows neither part.
        let fixed = Selection::of(&s, Policy::Fixed, None);
        assert_eq!((fixed.allowance, fixed.ledger), (0.0, 0.0));
    }

    /// `borg status`'s line, read from a store: one with nothing folded decides by the fixed rule under
    /// whichever policy; a switch names itself; no budget is mentioned.
    #[test]
    fn a_store_says_how_its_lessons_are_selected() {
        use select::Policy;
        let home = std::env::temp_dir().join(format!("borg-top-select-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let lessons = home.join("lessons.jsonl");
        std::fs::write(&lessons, "").unwrap();
        let line = |lessons: &Path, policy| selection_line(&selection(lessons, policy));
        assert!(line(&lessons, Policy::Learned).ends_with("cold start: gate 0, every decision the fixed rule's · no graded check folded yet"));
        assert!(line(&lessons, Policy::Fixed).starts_with("the fixed rule ("), "{}", line(&lessons, Policy::Fixed));
        assert!(line(&lessons, Policy::Cap(2)).contains("(BORG_STOP_ASK_CAP, evaluation only)"));
        let absent = home.join("absent").join("lessons.jsonl");
        assert!(line(&absent, Policy::Attention).contains("(BORG_STOP_ATTENTION=on, evaluation only)"), "no store: the prior");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// `borg top`'s screen keeps `render`'s text and adds the selection line under it only when shown.
    #[test]
    fn the_selection_line_follows_the_screen_when_shown() {
        let (ds, inbox) = (fixture(), inbox_fixture());
        let plain = render("corp", Share::Team, &ds, &inbox, NOW);
        assert_eq!(render_with("corp", Share::Team, &ds, &inbox, None, NOW), plain);
        let cold = Selection::of(&select::summary::Summary::default(), select::precedence(None, None, false), None);
        assert_eq!(render_with("corp", Share::Team, &ds, &inbox, Some(&cold), NOW), plain, "the default at cold start: no line");
        let s = learned();
        assert_eq!(render_with("corp", Share::Team, &ds, &inbox, Some(&s), NOW), format!("{plain}  selection: {}\n", selection_line(&s)));
    }

    /// The fields borg web's Conscience tab reads (ui api.rs `parse_select`); a budget is null unless set.
    #[test]
    fn the_selection_serialises_every_section_for_the_page() {
        let v = serde_json::to_value(learned()).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        let want = "allowance at boundary budget checks declaration default delivery deviations effects evaluation fallbacks fit gate half_life judge labels latency ledger measurement misses policy pool ranking sessions source spend test";
        assert_eq!(keys, want.split(' ').collect::<Vec<_>>());
        assert_eq!((&v["budget"], &v["spend"][0]["source"], &v["deviations"][0]["whole"]), (&Value::Null, &json!("stop"), &json!(400)));
        let mut keys: Vec<&str> = v["evaluation"].as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["ess", "max_weight", "mean", "sessions", "truncated", "ucb", "units"]);
        assert_eq!(
            (&v["default"], &v["measurement"]),
            (
                &json!("fixed"),
                &json!({"placebos": 40, "judged": 31, "withheld": 12, "psi": 0.08, "arisen": 5, "arisen_needed": 93, "tail_shown": 12, "tail_applied": 3, "placebos_needed": 100})
            )
        );
        let mut keys: Vec<&str> = v["test"].as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        let want = "ask_free by_k control dilution due due_checks due_min_sessions due_sessions kept ran refused risk sessions set";
        assert_eq!(keys, want.split(' ').collect::<Vec<_>>());
    }

    /// Label health's judged share of a route counts the applies a verdict can come of: a free apply of
    /// a lesson its session already had (an older fixed rule's, delivery dropped it as given before)
    /// is out of it, as it is out of the summary's delivery tallies; a question of a lesson handed over
    /// and not acted on is delivered and judged, so in.
    #[test]
    fn the_judged_share_leaves_out_what_its_session_already_had() {
        use crate::outcome::{self, Outcome};
        use select::summary::{Summary, fold};
        let rec = |kind: &str, check: &str, channel: &str, ms: i64| Outcome {
            kind: kind.into(),
            session: "s".into(),
            lessons: vec!["A".into()],
            check: check.into(),
            channel: channel.into(),
            ms,
            ..Default::default()
        };
        let graded = |check: &str, ms: i64| Outcome {
            grades: vec![2],
            ranks: vec![0],
            applied: 1,
            free: vec!["A".into()],
            pf: vec![1.0],
            policy: "fixed".into(),
            shown: 20,
            tokens: 6_000,
            ..rec(outcome::GRADED, check, "live", ms)
        };
        let log = [
            graded("c1", 10),
            Outcome { route: outcome::ROUTE_FREE.into(), ..rec(outcome::DELIVERY, "c1", "", 11) },
            Outcome { judge: 2, ..rec(outcome::CHANGED, "c1", "queued", 12) },
            graded("c2", 20),
            Outcome { route: outcome::ROUTE_DROPPED_DONE.into(), ..rec(outcome::DELIVERY, "c2", "", 21) },
            // B, handed over early and not acted on, is asked at c3: delivered, then judged.
            Outcome { lessons: vec!["B".into()], ..rec(outcome::ASKED, "", "early", 25) },
            Outcome { lessons: vec!["B".into()], grades: vec![3], chosen: vec!["B".into()], free: Vec::new(), p: vec![1.0], pf: vec![0.0], ..graded("c3", 30) },
            Outcome { lessons: vec!["B".into()], route: outcome::ROUTE_ASKED.into(), ..rec(outcome::DELIVERY, "c3", "", 31) },
            Outcome { lessons: vec!["B".into()], judge: 2, ..rec(outcome::CHANGED, "c3", "live", 32) },
        ];
        let text: String = log.iter().map(|o| format!("{}\n", serde_json::to_string(o).unwrap())).collect();
        let s = fold(&text, Summary::default());
        assert_eq!(s.applies.iter().map(|a| a.had).collect::<Vec<_>>(), [false, true, true], "c2's A was handed over at c1, c3's B early");
        let sel = Selection::of(&s, select::Policy::Fixed, None);
        let row = |name: &str| sel.labels.iter().find(|c| c.name == name).map(|c| (c.part, c.whole));
        assert_eq!(row("judged, free"), Some((1, 1)), "c1's delivered and judged; c2's had, out: {:?}", sel.labels);
        assert_eq!(row("judged, asked"), Some((1, 1)), "c3's question of what B's session had, judged: {:?}", sel.labels);
    }

    /// The verdict shares count the judge's answers from `predict::PURE_UNCLEAR_FROM` on, the pending ones
    /// too, overall and per route: an older `asked_unclear` (which also held a remaining consequence) is
    /// in none of them; an apply's latest answer is its own.
    #[test]
    fn the_verdict_shares_read_judge_three_answers_per_route() {
        use crate::outcome::{self, Outcome};
        use select::summary::{Summary, fold};
        let rec = |kind: &str, l: &str, check: &str, channel: &str, ms: i64, judge: u8| Outcome {
            kind: kind.into(),
            session: "s".into(),
            lessons: vec![l.into()],
            check: check.into(),
            channel: channel.into(),
            ms,
            judge,
            ..Default::default()
        };
        let graded = |check: &str, ms: i64, chosen: &[&str], free: &[&str], placebo: &[&str]| {
            let lessons: Vec<String> = chosen.iter().chain(free).chain(placebo).map(|l| l.to_string()).collect();
            let n = lessons.len();
            Outcome {
                grades: vec![2; n],
                ranks: (0..n as u16).collect(),
                applied: n as u16,
                chosen: chosen.iter().map(|l| l.to_string()).collect(),
                free: free.iter().map(|l| l.to_string()).collect(),
                placebo: placebo.iter().map(|l| l.to_string()).collect(),
                p: lessons.iter().map(|l| f64::from(u8::from(chosen.contains(&l.as_str())))).collect(),
                pf: lessons.iter().map(|l| f64::from(u8::from(free.contains(&l.as_str())))).collect(),
                psi: if placebo.is_empty() { 0.0 } else { 0.5 },
                policy: "fixed".into(),
                lessons,
                ..rec(outcome::GRADED, "", check, "stop", ms, 0)
            }
        };
        let deliver = |l: &str, check: &str, route: &str, ms: i64| Outcome { route: route.into(), ..rec(outcome::DELIVERY, l, check, "", ms, 0) };
        let log = [
            // Before 0.7.5: an unclear free delivery, in no share.
            graded("c0", 5, &[], &["O"], &[]),
            deliver("O", "c0", outcome::ROUTE_FREE, 6),
            rec(outcome::UNCLEAR, "O", "c0", "queued", 7, 2),
            graded("c1", 10, &["A", "B"], &["F", "G", "H"], &["P", "Q"]),
            deliver("A", "c1", outcome::ROUTE_ASKED, 11),
            deliver("B", "c1", outcome::ROUTE_ASKED, 11),
            deliver("F", "c1", outcome::ROUTE_FREE, 11),
            deliver("G", "c1", outcome::ROUTE_FREE, 11),
            deliver("H", "c1", outcome::ROUTE_FREE, 11),
            rec(outcome::CHANGED, "A", "c1", "stop", 20, 3),
            rec(outcome::UNCLEAR, "B", "c1", "stop", 20, 3),
            rec(outcome::UNCLEAR, "F", "c1", "queued", 20, 3),
            Outcome { at: outcome::AT_END.into(), ..rec(outcome::NOT_ARISEN, "F", "c1", "queued", 30, 3) },
            rec(outcome::REMAINS, "G", "c1", "queued", 20, 3),
            rec(outcome::UNCLEAR, "H", "c1", "queued", 20, 3),
            rec(outcome::UNCLEAR, "P", "c1", outcome::PLACEBO, 20, 3),
            rec(outcome::IGNORED, "Q", "c1", outcome::PLACEBO, 20, 3),
        ];
        let text: String = log.iter().map(|o| format!("{}\n", serde_json::to_string(o).unwrap())).collect();
        let sel = Selection::of(&fold(&text, Summary::default()), select::Policy::Fixed, None);
        let row = |name: &str| sel.labels.iter().find(|c| c.name == name).map(|c| (c.part, c.whole));
        assert_eq!(row("unclear"), Some((3, 7)), "B, H and P of seven judge-3 answers, O's older one out: {:?}", sel.labels);
        assert_eq!(row("not arisen"), Some((1, 7)));
        assert_eq!(row("consequence remains"), Some((1, 7)));
        assert_eq!(row("unclear, asked"), Some((1, 2)));
        assert_eq!(row("unclear, free"), Some((1, 3)), "F's end verdict replaced its unclear: {:?}", sel.labels);
        assert_eq!(row("unclear, placebo"), Some((1, 2)));
    }

    /// The placebos a fixed-rule store's checks drew, and those judged, as the summary folds them:
    /// a placebo judged ignored counts, one without a verdict is drawn only, a free lesson's verdict is
    /// not a placebo's; a tail sample's lessons shown and applied; a store with nothing folded has no
    /// measurement.
    #[test]
    fn the_measurement_counts_the_placebos_the_fixed_rule_drew_and_judged() {
        use crate::outcome::{self, Outcome};
        use select::summary::{Summary, fold};
        let rec = |kind: &str, lessons: &[&str], check: &str, channel: &str, ms: i64| Outcome {
            kind: kind.into(),
            session: "s".into(),
            lessons: lessons.iter().map(|l| l.to_string()).collect(),
            check: check.into(),
            channel: channel.into(),
            ms,
            ..Default::default()
        };
        let graded = Outcome {
            grades: vec![1, 1, 2],
            ranks: vec![0, 1, 2],
            applied: 3,
            free: vec!["C".into()],
            placebo: vec!["A".into(), "B".into()],
            psi: 0.5,
            policy: "fixed".into(),
            shown: 20,
            tokens: 6_000,
            ..rec(outcome::GRADED, &["A", "B", "C"], "c1", "stop", 10)
        };
        // A pool the budget cut, its tail sample of two past it, T2 of them applied.
        let tailed = Outcome {
            grades: vec![1],
            ranks: vec![0],
            applied: 1,
            policy: "fixed".into(),
            shown: 20,
            tokens: 6_000,
            tail: vec!["T1".into(), "T2".into()],
            pt: 0.5,
            fill: vec![21, 25, 21],
            ..rec(outcome::GRADED, &["T2"], "c2", "stop", 14)
        };
        let log = [
            graded,
            tailed,
            Outcome { route: outcome::ROUTE_PLACEBO.into(), ..rec(outcome::DELIVERY, &["A"], "c1", "", 11) },
            Outcome { route: outcome::ROUTE_PLACEBO.into(), ..rec(outcome::DELIVERY, &["B"], "c1", "", 11) },
            Outcome { judge: 2, ..rec(outcome::IGNORED, &["A"], "c1", outcome::PLACEBO, 12) },
            Outcome { judge: 2, ..rec(outcome::CHANGED, &["C"], "c1", "queued", 13) },
        ];
        let text: String = log.iter().map(|o| format!("{}\n", serde_json::to_string(o).unwrap())).collect();
        let sel = Selection::of(&fold(&text, Summary::default()), select::Policy::Fixed, None);
        assert_eq!(
            sel.measurement,
            Some(Measurement {
                placebos: 2,
                judged: 1,
                withheld: 0,
                psi: 0.0,
                arisen: 0,
                arisen_needed: select::replay::LIFT_ARISEN,
                tail_shown: 2,
                tail_applied: 1,
                placebos_needed: select::policy::NOT_LEARNED_UNTIL
            }),
            "{sel:?}"
        );
        assert!(selection_line(&sel).contains(" · 2 checks · placebos 2 drawn, 1 judged · tail 2 shown past the pool, 1 applied"), "{}", selection_line(&sel));
        assert_eq!(Selection::of(&Summary::default(), select::Policy::Fixed, None).measurement, None, "nothing folded: not measured");
    }

    /// The learned policy's withheld placebos (a chance of being withheld, `pw`, above 0) beside its
    /// drawn ones, as the summary folds them: counted apart, the mean chance over the applies with one,
    /// and those whose point arose toward the lift readout's due; the line says so. A drawn placebo
    /// (`pw` 0) and a delivered apply with a chance are no withheld placebo; one withheld at a chance of
    /// 1 (E, never deliverable) is, but its point arising counts nothing toward the due.
    #[test]
    fn the_measurement_counts_withheld_placebos_and_the_lift_readouts_progress() {
        use crate::outcome::{self, Outcome};
        use select::summary::{Summary, fold};
        let rec = |kind: &str, lessons: &[&str], channel: &str, ms: i64| Outcome {
            kind: kind.into(),
            session: "s".into(),
            lessons: lessons.iter().map(|l| l.to_string()).collect(),
            check: "c1".into(),
            channel: channel.into(),
            ms,
            ..Default::default()
        };
        // A withheld (pw ½), D asked though it could have been (pw ¼), C handed over, B drawn (pw 0), E
        // withheld outright (pw 1).
        let graded = Outcome {
            grades: vec![2, 1, 1, 2, 1],
            ranks: vec![0, 1, 2, 3, 4],
            applied: 5,
            chosen: vec!["D".into()],
            free: vec!["C".into()],
            placebo: vec!["A".into(), "E".into(), "B".into()],
            p: vec![0.25, 0.0, 0.0, 0.75, 0.0],
            pf: vec![0.25, 0.0, 1.0, 0.0, 0.0],
            pw: vec![0.5, 0.0, 0.0, 0.25, 1.0],
            psi: 1.0,
            policy: "learned".into(),
            ..rec(outcome::GRADED, &["A", "B", "C", "D", "E"], "live", 10)
        };
        let log = [
            graded,
            Outcome { judge: 3, ..rec(outcome::IGNORED, &["A"], outcome::PLACEBO, 12) },
            Outcome { judge: 3, ..rec(outcome::CHANGED, &["B"], outcome::PLACEBO, 12) },
            Outcome { judge: 3, ..rec(outcome::CHANGED, &["E"], outcome::PLACEBO, 12) },
        ];
        let text: String = log.iter().map(|o| format!("{}\n", serde_json::to_string(o).unwrap())).collect();
        let m = Selection::of(&fold(&text, Summary::default()), select::Policy::Learned, None).measurement.unwrap();
        assert_eq!((m.placebos, m.judged, m.withheld, m.psi, m.arisen, m.arisen_needed), (3, 3, 2, 1.75 / 3.0, 1, select::replay::LIFT_ARISEN), "{m:?}");
        let sel = Selection { measurement: Some(m.clone()), ..learned() };
        assert!(
            selection_line(&sel).contains(
                " · placebos 3 drawn (2 withheld, mean withhold chance 58%), 3 judged · lift readout due at 93 arisen withheld placebos, 1 so far · "
            ),
            "{}",
            selection_line(&sel)
        );
        let due = Selection { measurement: Some(Measurement { arisen: 93, ..m }), ..learned() };
        assert!(selection_line(&due).contains(" · lift readout due: 93 arisen withheld placebos (borg debug select --replay) · "), "{}", selection_line(&due));
    }

    /// The learned decisions the fixed rule took over, per reason, as the summary folds them from the
    /// checks' records: every reason a row of the graded checks folded, the line naming those that
    /// happened; nothing folded, no rows (not measured), and none happened, nothing on the line.
    #[test]
    fn the_selection_counts_the_learned_decisions_the_fixed_rule_took_over_by_reason() {
        use crate::outcome::{self, Outcome};
        use select::summary::{Summary, fold};
        let graded = |check: &str, policy: &str, reason: &str, ms: i64| Outcome {
            kind: outcome::GRADED.into(),
            session: "s".into(),
            lessons: vec!["A".into()],
            grades: vec![1],
            ranks: vec![0],
            applied: 1,
            free: vec!["A".into()],
            pf: vec![1.0],
            channel: "live".into(),
            check: check.into(),
            policy: policy.into(),
            reason: reason.into(),
            ms,
            ..Default::default()
        };
        let log = [
            graded("c1", "learned", "", 1),
            graded("c2", "fixed", outcome::DECIDED_BUSY, 2),
            graded("c3", "fixed", outcome::DECIDED_NO_RECORD, 3),
            graded("c4", "fixed", outcome::DECIDED_BUSY, 4),
        ];
        let lines = |log: &[Outcome]| log.iter().map(|o| format!("{}\n", serde_json::to_string(o).unwrap())).collect::<String>();
        let sel = Selection::of(&fold(&lines(&log), Summary::default()), select::Policy::Learned, None);
        let rows: Vec<(&str, u64, u64)> = sel.fallbacks.iter().map(|c| (c.name.as_str(), c.part, c.whole)).collect();
        assert_eq!(rows, [("lock_busy", 2, 4), ("lock_failed", 0, 4), ("unrecorded", 1, 4)]);
        let line = selection_line(&sel);
        assert!(line.contains(" · 4 checks · learned decisions the fixed rule took over: lock_busy 2, unrecorded 1 · "), "{line}");
        let none = Selection::of(&fold(&lines(&log[..1]), Summary::default()), select::Policy::Learned, None);
        assert!(none.fallbacks.iter().all(|c| c.part == 0) && none.fallbacks.len() == 3, "{none:?}");
        assert!(!selection_line(&none).contains("took over"), "{}", selection_line(&none));
        assert!(Selection::of(&Summary::default(), select::Policy::Learned, None).fallbacks.is_empty(), "nothing folded: not measured");
    }

    /// The sections the summary holds are filled from it: per known harness its stops' latency against
    /// the harness's stop budget (failed calls counted, live and unknown harnesses' left out), the
    /// monitor's reading and weights, the fitted delivery rates; a summary without them leaves them
    /// empty.
    #[test]
    fn the_selection_fills_latency_evaluation_and_delivery_from_the_summary() {
        use select::summary::{Summary, fold};
        let call = |harness: &str, channel: &str, dur_ms: u64, failed: bool| {
            let o = crate::outcome::Outcome {
                kind: "graded".into(),
                session: "s".into(),
                channel: channel.into(),
                harness: harness.into(),
                dur_ms,
                ms: dur_ms as i64,
                failed,
                tokens: 6_000,
                ..Default::default()
            };
            format!("{}\n", serde_json::to_string(&o).unwrap())
        };
        let mut log: String = (1..=20).map(|k| call("codex", "stop", k * 1_000, k == 20)).collect();
        log += &call("claude", "stop", 4_000, false);
        log += &call("codex", "live", 99_000, false);
        log += &call("nonesuch", "stop", 5_000, false);
        let mut s = fold(&log, Summary::default());
        s.monitor = select::policy::Monitor {
            sessions: 12,
            units: 400,
            mean: 0.004,
            ucb: Some(0.031),
            labelled: 300,
            ess: 180.0,
            max_weight: 6.5,
            truncated: 3,
            ..Default::default()
        };
        s.fit.key = "fit".into();
        s.fit.rates = select::policy::Rates { free_stop: 0.6, free_live: 0.8, later: 0.4, wait: 0.25, ask_live: 1.0 };
        let sel = Selection::of(&s, select::Policy::Learned, None);
        let budget = |h: &str| crate::harness::ALL.iter().find(|x| x.name() == h).and_then(|x| x.caps().stop_budget).map(|b| b.as_millis() as u64);
        assert!(budget("codex").is_some() && budget("claude").is_none(), "codex names a stop budget, claude none");
        let want = vec![
            Latency { harness: "claude".into(), checks: 1, p50_ms: 4_000, p95_ms: 4_000, budget_ms: None, over: 0, last_ms: 4_000 },
            Latency { harness: "codex".into(), checks: 20, p50_ms: 10_000, p95_ms: 19_000, budget_ms: budget("codex"), over: 1, last_ms: 20_000 },
        ];
        assert_eq!(sel.latency, want);
        let e = sel.evaluation.as_ref().expect("the monitor weighed labelled applies");
        assert_eq!(*e, Evaluation { sessions: 12, mean: 0.004, ucb: Some(0.031), units: 300, ess: 180.0, max_weight: 6.5, truncated: 3 });
        assert_eq!(sel.delivery.as_ref().map(|r| r.wait), Some(0.25));
        // Guard: a harness's newest `LATENCY_KEEP` stops are kept, the cache never grows past them.
        let keep = select::summary::LATENCY_KEEP as u64;
        let many: String = (1..=keep + 1).map(|k| call("claude", "stop", k, false)).collect();
        let kept = Selection::of(&fold(&many, Summary::default()), select::Policy::Learned, None);
        assert_eq!((kept.latency[0].checks, kept.latency[0].p50_ms), (keep, 1 + keep / 2), "the oldest call dropped");
        let cold = Selection::of(&Summary::default(), select::Policy::Learned, None);
        assert!(cold.latency.is_empty() && cold.evaluation.is_none() && cold.delivery.is_none(), "{cold:?}");
        assert_eq!((quantile(&[], 0.95), quantile(&[7], 0.5)), (0, 7));
    }

    /// A learned live check of the question-count test, as hook.rs logs it: lessons A (grade 2) and B
    /// (grade 1), its `source`, k and s.
    fn tested(check: &str, session: &str, ms: i64, source: &str, xk: Option<u32>, xs: Option<u32>) -> crate::outcome::Outcome {
        crate::outcome::Outcome {
            kind: crate::outcome::GRADED.into(),
            session: session.into(),
            lessons: vec!["A".into(), "B".into()],
            grades: vec![2, 1],
            ranks: vec![0, 1],
            applied: 2,
            check: check.into(),
            channel: "live".into(),
            policy: "learned".into(),
            source: source.into(),
            xk,
            xs,
            ms,
            ..Default::default()
        }
    }

    /// The test's section is the summary's fold of the graded records (select/summary.rs `Experiment`),
    /// never a recount: drawn counts by k and s, played or refused, the controls, the gate's refusals
    /// by k (each also drawn), the sessions with a drawn count; an evidence check, a refused evidence
    /// deviation and another policy's record count nowhere. The risk share is the collective's when set, else `ALPHA`; the section shows
    /// under the learned policy, and under another only while the summary counts some of its checks.
    #[test]
    fn the_test_section_is_the_summarys_fold_of_its_checks() {
        use select::policy::{ALPHA, EVIDENCE, EXPERIMENT, EXPERIMENT_CONTROL, GATE};
        use select::summary::{Summary, fold};
        let log = [
            tested("c1", "s1", 1, EXPERIMENT, Some(2), Some(1)),
            tested("c2", "s1", 2, EXPERIMENT_CONTROL, Some(2), Some(0)),
            tested("c3", "s2", 3, EXPERIMENT, Some(2), Some(1)),
            tested("c4", "s2", 4, GATE, Some(2), Some(1)),
            tested("c5", "s2", 5, GATE, Some(1), Some(0)),
            tested("c6", "s3", 6, EVIDENCE, None, None),
            tested("c7", "s3", 7, GATE, None, None),
            crate::outcome::Outcome { policy: "fixed".into(), ..tested("c8", "s3", 8, EXPERIMENT, Some(2), Some(2)) },
        ];
        let text: String = log.iter().map(|o| format!("{}\n", serde_json::to_string(o).unwrap())).collect();
        let s = fold(&text, Summary::default());
        let t = Selection::of(&s, select::Policy::Learned, Some(0.2)).test.expect("the learned policy shows its test");
        let draws = |k: u32, draws: Vec<u64>, refused: u64| Draws { k, draws, refused };
        assert_eq!((t.ran, t.control, t.refused, t.sessions), (5, 1, 2, 2), "{t:?}");
        assert_eq!(t.by_k, vec![draws(1, vec![1, 0], 1), draws(2, vec![1, 3, 0], 1)]);
        assert_eq!((t.risk, t.set), (0.2, true), "the collective's risk");
        assert!(!t.due && t.dilution.is_empty() && t.ask_free.is_none(), "5 checks, 2 sessions: not due, nothing estimated");
        assert_eq!((t.due_checks, t.due_sessions), (select::replay::TEST_CHECKS, u64::from(select::replay::TEST_SESSIONS)));
        let line = selection_line(&Selection::of(&s, select::Policy::Learned, Some(0.2)));
        assert!(
            line.contains(" · question-count test 5 drawn (1 control, 2 refused by the gate) in 2 sessions, risk 0.20 (the collective's); readout after 300 checks in 15 sessions, or 30 sessions · "),
            "{line}"
        );
        assert_eq!(t.kept, t.ran, "every drawn check still held: {t:?}");
        // Compaction dropped the oldest drawn check: the counts stay, the line says what the readout reads.
        let mut compacted = s.clone();
        compacted.checks.remove(0);
        let c = Selection::of(&compacted, select::Policy::Learned, Some(0.2)).test.unwrap();
        assert_eq!((c.ran, c.kept), (5, 4), "{c:?}");
        assert!(
            test_line(&c).starts_with("question-count test 5 drawn (1 control, 2 refused by the gate, 4 still in the summary) in 2 sessions"),
            "{}",
            test_line(&c)
        );
        let default = Selection::of(&s, select::Policy::Learned, None).test.unwrap();
        assert_eq!((default.risk, default.set), (ALPHA, false), "unset: the policy's ALPHA");
        // Off: said so while nothing ran.
        let cold = Selection::of(&Summary::default(), select::Policy::Learned, Some(0.0));
        assert_eq!(cold.test.as_ref().map(|t| (t.ran, t.risk)), Some((0, 0.0)));
        assert_eq!(test_line(cold.test.as_ref().unwrap()), "question-count test off (risk 0)");
        let none = Selection::of(&Summary::default(), select::Policy::Learned, None).test.unwrap();
        assert_eq!(test_line(&none), "question-count test: no check yet, risk 0.10");
        // Another policy: shown only while the summary counts the test's checks.
        assert!(Selection::of(&Summary::default(), select::Policy::Fixed, None).test.is_none());
        assert_eq!(Selection::of(&s, select::Policy::Fixed, None).test.map(|t| t.ran), Some(5), "an earlier opt-in's checks");
    }

    /// The gate shown is the one in force: the ledger's allowance at the collective's risk share
    /// (select/policy.rs `remaining_at`, which `choose` decides by), the default `ALPHA`'s unless set,
    /// and 0 at `risk` 0 with nothing gained.
    #[test]
    fn the_gate_shown_is_the_one_in_force_at_the_collectives_risk() {
        use select::summary::{Gate, Summary};
        let s = Summary { gate: Gate { gain: vec![0.0; select::policy::DRAWS], allowance: 0.3, ..Gate::default() }, ..Summary::default() };
        let gate = |risk: Option<f64>| Selection::of(&s, select::Policy::Learned, risk).gate;
        assert!((gate(None) - 0.3).abs() < 1e-12, "{}", gate(None));
        assert!((gate(Some(0.2)) - 0.6).abs() < 1e-12, "twice ALPHA: twice the allowance, {}", gate(Some(0.2)));
        assert_eq!(gate(Some(0.0)), 0.0, "risk 0");
    }

    /// Once due, the readout's estimates are the replay's (select/replay.rs `test_readout`) in percent:
    /// a grade 2 asked against handed over, which the line says, and no dilution at k = 1.
    #[test]
    fn the_test_readout_shows_the_replays_estimates_once_due() {
        use crate::outcome::{self, Outcome};
        use select::policy::EXPERIMENT;
        use select::summary::{Summary, fold};
        let sessions = u64::from(select::replay::TEST_SESSIONS);
        let mut text = String::new();
        let mut line = |o: &Outcome| text.push_str(&format!("{}\n", serde_json::to_string(o).unwrap()));
        for i in 0..sessions {
            let (session, check, ms) = (format!("s{i}"), format!("{i:012x}"), 10 * i as i64);
            // k = 1: A asked (s = 1) in even sessions, handed over (s = 0) in odd ones, each at 1/2.
            let asked = i % 2 == 0;
            let g = Outcome {
                lessons: vec!["A".into()],
                grades: vec![2],
                ranks: vec![0],
                applied: 1,
                chosen: if asked { vec!["A".into()] } else { Vec::new() },
                free: if asked { Vec::new() } else { vec!["A".into()] },
                p: vec![0.5],
                pf: vec![0.5],
                ..tested(&check, &session, ms, EXPERIMENT, Some(1), Some(u32::from(asked)))
            };
            line(&g);
            let rec = |kind: &str, ms: i64| Outcome {
                kind: kind.into(),
                session: session.clone(),
                lessons: vec!["A".into()],
                check: check.clone(),
                ms,
                ..Default::default()
            };
            let route = if asked { outcome::ROUTE_ASKED } else { outcome::ROUTE_FREE };
            line(&Outcome { route: route.into(), ..rec(outcome::DELIVERY, ms + 1) });
            // Every question changed the work, every hand-over was ignored.
            let verdict = if asked { outcome::CHANGED } else { outcome::IGNORED };
            line(&Outcome { judge: 2, channel: if asked { "live" } else { "queued" }.into(), ..rec(verdict, ms + 2) });
        }
        let s = fold(&text, Summary::default());
        let t = Selection::of(&s, select::Policy::Learned, None).test.unwrap();
        assert!(t.due && t.sessions == sessions, "{t:?}");
        let r = select::replay::test_readout(&s);
        let want = r.ask_free.as_ref().and_then(|x| x.value).expect("judged 2s on both routes");
        let e = t.ask_free.as_ref().expect("estimated once due");
        assert_eq!((e.mean, e.unit.as_str()), (100.0 * want, "points changed"));
        assert!(e.mean > 0.0, "asking changed the work, handing over did not: {e:?}");
        // At k = 1 no second question can dilute the first: dilution starts at 2 asked against 1.
        assert!(t.dilution.is_empty() && r.by_asked.is_empty(), "{t:?}");
        let line = selection_line(&Selection::of(&s, select::Policy::Learned, None));
        assert!(line.contains(&format!("; readout: grade 2 asked − handed over {:+.1} [", e.mean)), "{line}");
    }

    /// The unread count is what the next prompt would show: a message shown once no longer counts,
    /// broadcasts only to drones running when sent, never its own; no log costs no read.
    #[test]
    fn unread_counts_follow_the_shown_once_claims() {
        let home = std::env::temp_dir().join(format!("borg-top-inbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let ds = fixture();
        assert!(inbox(&home, &ds, book(), NOW).recent.is_empty());
        let here = msg::node(&home);
        msg::send(&home, message_on(&here, "cccc3333-x", "Three of Three", "aaaa1111-x", msg::TELL, NOW - 3_000, "look at recon"), NOW).unwrap();
        msg::send(&home, message_on(&here, "cccc3333-x", "Three of Three", msg::ALL, msg::TELL, NOW - 2_000, "lunch"), NOW).unwrap();
        let i = inbox(&home, &ds, book(), NOW);
        assert_eq!(i.unread.get("aaaa1111-x"), Some(&2), "{i:?}");
        assert_eq!(i.unread.get("cccc3333-x"), Some(&0), "its own broadcast");
        assert!(!i.unread.contains_key(&ds[1].p.session), "remote: claimed on its node");
        assert_eq!((i.day, i.recent[0].text.as_str()), (2, "lunch"));
        let caps = crate::harness::by_name("claude").expect("a harness").caps();
        let ev = json!({"session_id": "aaaa1111-x"});
        assert!(msg::deliver(&home, caps, "prompt", &ev, Some(100), NOW, None).is_some());
        assert_eq!(inbox(&home, &ds, book(), NOW).unread.get("aaaa1111-x"), Some(&0));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The acknowledgements (`by`, ids) in the store's messages log.
    fn seen_lines(home: &Path) -> Vec<(String, Vec<String>)> {
        msg::lines(home)
            .into_iter()
            .filter_map(|l| match l {
                msg::Line::Seen(s) => Some((s.by, s.ids)),
                msg::Line::Message(_) | msg::Line::Handoff { .. } => None,
            })
            .collect()
    }

    /// The calling session msg.rs `caller` tells from a shell whose session variables are `sessions` and
    /// harness pids `pids` (its own `pick`), whatever the shell running the tests sets.
    fn shell(
        sessions: Vec<(String, &'static str)>,
        pids: Vec<(u32, &'static str)>,
    ) -> impl Fn(&[Drone]) -> Result<Option<(String, &'static str)>, msg::MsgError> {
        move |ds| msg::pick(sessions.clone(), &pids, ds, Vec::new)
    }

    /// A store at `base`/`store` and a repo at `base`/`work` whose engineer is ann@x: one message to the
    /// engineer, one to a session. Returns the store, the repo and the message to the engineer.
    fn acked_fixture(base: &Path) -> (std::path::PathBuf, String, Message) {
        let _ = std::fs::remove_dir_all(base);
        let (home, work) = (base.join("store"), base.join("work"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let git = |a: &[&str]| std::process::Command::new("git").arg("-C").arg(&work).args(a).output().is_ok_and(|o| o.status.success());
        assert!(git(&["init", "-q"]) && git(&["config", "user.email", "ann@x"]));
        let here = msg::node(&home);
        let to_me = message_on(&here, "aaaa1111-x", "One of Three", msg::ENGINEER, msg::TELL, NOW - 3_000, "the build is green");
        let to_drone = message_on(&here, "cccc3333-x", "Three of Three", "aaaa1111-x", msg::TELL, NOW - 2_000, "look at recon");
        msg::send(&home, to_me.clone(), NOW).unwrap();
        msg::send(&home, to_drone, NOW).unwrap();
        (home, work.display().to_string(), to_me)
    }

    /// The printed screen acknowledges a message to the engineer it shows as the engineer of the repo
    /// it runs in, as `borg inbox` does from a terminal; a message to a session is never the engineer's
    /// to acknowledge, and `--json`, for scripts, acknowledges nothing.
    #[test]
    fn the_screen_acknowledges_the_messages_to_the_engineer_it_prints() {
        let base = std::env::temp_dir().join(format!("borg-top-ack-{}", std::process::id()));
        let (home, cwd, to_me) = acked_fixture(&base);
        let routes = [Route::Collective { name: "corp".into(), home: home.clone(), share: Share::Local }];
        let terminal = || shell(Vec::new(), Vec::new());
        let json = screen_of(&routes, true, &cwd, terminal(), true, NOW);
        assert!(json.contains("the build is green") && seen_lines(&home).is_empty(), "--json acknowledges nothing: {json}");
        let text = screen_of(&routes, true, &cwd, terminal(), false, NOW);
        assert!(text.contains("the build is green") && text.contains("look at recon"), "{text}");
        assert_eq!(seen_lines(&home), [("engineer:ann@x".to_string(), vec![to_me.id.clone()])], "the engineer's message only, as theirs");
        screen_of(&routes, true, &cwd, terminal(), false, NOW + 1_000);
        assert_eq!(seen_lines(&home).len(), 1, "acknowledged once: a later look writes no second line");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A drone's shell runs the screen piped and in the engineer's repo: it prints the message to the
    /// engineer and acknowledges nothing as them, as `borg inbox` would not. A session variable, two
    /// that no presence tells apart, or opencode's pid naming a drone of another collective on the
    /// screen: each is a session's; the same screen from a terminal acknowledges it.
    #[test]
    fn a_session_running_the_screen_acknowledges_nothing_as_the_engineer() {
        let base = std::env::temp_dir().join(format!("borg-top-ack-session-{}", std::process::id()));
        let (home, cwd, to_me) = acked_fixture(&base);
        let other = base.join("other");
        std::fs::create_dir_all(&other).unwrap();
        let pid = std::process::id();
        let oc = Presence { harness: "opencode".into(), pid: Some(pid), ..p("dddd4444-x", "ann@x", NOW - 9_000, NOW - 1_000, "prompt", "docs", &[]) };
        presence::write(&other, &oc).unwrap();
        let routes = [
            Route::Collective { name: "corp".into(), home: home.clone(), share: Share::Local },
            Route::Collective { name: "side".into(), home: other.clone(), share: Share::Local },
        ];
        let shells = [
            ("Claude Code", shell(vec![("eeee5555-x".into(), "claude")], Vec::new())),
            ("Codex in Claude Code, neither with presence", shell(vec![("eeee5555-x".into(), "claude"), ("ffff6666-x".into(), "codex")], Vec::new())),
            ("opencode, its drone in the other collective", shell(Vec::new(), vec![(pid, "opencode")])),
        ];
        for (what, caller) in shells {
            let text = screen_of(&routes, false, &cwd, caller, false, NOW);
            assert!(text.contains("the build is green"), "{what}: shown {text}");
            assert!(seen_lines(&home).is_empty() && seen_lines(&other).is_empty(), "{what}: acknowledged nothing as the engineer");
        }
        screen_of(&routes, false, &cwd, shell(Vec::new(), vec![(pid + 1, "opencode")]), false, NOW);
        assert_eq!(seen_lines(&home), [("engineer:ann@x".to_string(), vec![to_me.id.clone()])], "a terminal (no drone of its pid): the engineer's");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The printed screen acknowledges a message to the engineer only when its line, cut to
    /// `MESSAGE_CHARS`, still shows some of its text (`prints_text`), as the live screen does: a line
    /// whose sender and recipient fill it names only who wrote to whom, and its sender's window stays
    /// closed until the engineer reads the text elsewhere (`borg inbox`).
    #[test]
    fn the_printed_screen_acknowledges_only_the_messages_whose_text_it_prints() {
        let base = std::env::temp_dir().join(format!("borg-top-ack-cut-{}", std::process::id()));
        let (home, cwd, to_me) = acked_fixture(&base);
        // The engineer's address takes 60 columns, so a line's text starts after a sender's name + 66.
        let email = format!("{}@x", "a".repeat(58));
        assert!(std::process::Command::new("git").args(["-C", &cwd, "config", "user.email", &email]).output().is_ok_and(|o| o.status.success()));
        let (here, to) = (msg::node(&home), format!("{}:{email}", msg::ENGINEER));
        let one = message_on(&here, "bbbb2222-x", &"n".repeat(52), &to, msg::TELL, NOW - 1_500, "one character shows");
        let none = message_on(&here, "dddd4444-x", &"n".repeat(53), &to, msg::TELL, NOW - 1_000, "none shows");
        msg::send(&home, one.clone(), NOW).unwrap();
        msg::send(&home, none.clone(), NOW).unwrap();
        let routes = [Route::Collective { name: "corp".into(), home: home.clone(), share: Share::Local }];
        let text = screen_of(&routes, true, &cwd, shell(Vec::new(), Vec::new()), false, NOW);
        assert!(text.contains(&format!("{} -> {email}: o…", one.name)) && text.contains(&format!("{} -> {email}: …", none.name)), "{text}");
        let mut acked: Vec<String> = seen_lines(&home).into_iter().flat_map(|(by, ids)| ids.into_iter().map(move |id| format!("{by} {id}"))).collect();
        acked.sort();
        let mut want = [format!("{to} {}", to_me.id), format!("{to} {}", one.id)];
        want.sort();
        assert_eq!(acked, want, "the line that shows one character of its text is read; the one cut before it is not");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Guard (Q1 pacing): a live screen acknowledges a message once per screen, then skips it without
    /// asking git or reading the log's seen lines again, whatever the log holds by then; a message
    /// that arrives later is acknowledged at the frame that first shows it.
    #[test]
    fn a_live_screen_acknowledges_each_message_once() {
        let base = std::env::temp_dir().join(format!("borg-top-ack-once-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let home = base.clone();
        let here = msg::node(&home);
        let to_me = |by: &str, ms: i64, text: &str| message_on(&here, by, "a drone", msg::ENGINEER, msg::TELL, ms, text);
        let first = to_me("aaaa1111-x", NOW - 3_000, "the build is green");
        msg::send(&home, first.clone(), NOW).unwrap();
        let cwd = base.display().to_string();
        let mut done = HashSet::new();
        let recent = |now: i64| inbox(&home, &[], Book::default(), now).recent;
        acknowledge(&home, &cwd, &recent(NOW).iter().collect::<Vec<_>>(), &mut done, NOW);
        assert_eq!(seen_lines(&home).len(), 1, "{:?}", seen_lines(&home));
        assert!(done.contains(&first.id));
        // The log loses the acknowledgement (as a bound or a TTL may cut it): the next frame passes
        // the message by, its id already done.
        let kept: String = std::fs::read_to_string(msg::path(&home)).unwrap().lines().filter(|l| !l.contains("\"seen\"")).map(|l| format!("{l}\n")).collect();
        std::fs::write(msg::path(&home), kept).unwrap();
        acknowledge(&home, &cwd, &recent(NOW + 1_000).iter().collect::<Vec<_>>(), &mut done, NOW + 1_000);
        assert!(seen_lines(&home).is_empty(), "skipped: no second ack of a done id");
        // From another sender: the first's window holds its sender's next one until acknowledged.
        let second = to_me("cccc3333-x", NOW + 2_000, "and the docs");
        msg::send(&home, second.clone(), NOW + 2_000).unwrap();
        acknowledge(&home, &cwd, &recent(NOW + 3_000).iter().collect::<Vec<_>>(), &mut done, NOW + 3_000);
        assert_eq!(seen_lines(&home).into_iter().map(|(_, ids)| ids).collect::<Vec<_>>(), [vec![second.id.clone()]], "only the new one");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A line's `by` and `name` are its sender's claims: one from another node that names a local drone's
    /// session is not shown as that drone, and carries its node's machine.
    #[test]
    fn a_sender_is_tied_to_the_node_its_line_names() {
        let (ds, b) = (fixture(), book());
        let own = message("aaaa1111-x", "anything", msg::ALL, msg::TELL, NOW, "hi");
        assert_eq!(sender(&ds, &b, "n1", &own), "Alice · borg-ai · claude", "this node's drone, as it is named now");
        let forged = message_on("evil0123456789", "aaaa1111-x", "Alice - borg-ai - claude", msg::ALL, msg::TELL, NOW, "hi");
        assert_eq!(sender(&ds, &b, "n1", &forged), "Alice - borg-ai - claude on evil01234567", "the claim, with the node it came from");
        let remote = message_on(&"beefcafe".repeat(8), &ds[1].p.session, "x", msg::ALL, msg::TELL, NOW, "hi");
        assert_eq!(sender(&ds, &b, "n1", &remote), "Bob · borg-ai · claude on bob-laptop", "the remote drone on its own machine");
        let bob = message_on(&"beefcafe".repeat(8), "engineer:bob@y", "bob@y", msg::ALL, msg::TELL, NOW, "hi");
        assert_eq!(sender(&ds, &b, "n1", &bob), "Bob on bob-laptop", "an engineer by name");
        assert_eq!(recipient(&ds, &b, "n1", "aaaa1111-x@n1"), "Alice · borg-ai · claude");
        assert_eq!(recipient(&ds, &b, "n1", "aaaa1111-x@evil"), "aaaa1111", "not the local drone of that id");
        assert_eq!((recipient(&ds, &b, "n1", "engineer"), recipient(&ds, &b, "n1", msg::ALL)), ("engineer".into(), "collective".into()), "an `all` line");
        assert_eq!(recipient(&ds, &b, "n1", "engineer:bob@y"), "Bob");
        assert_eq!(recipient(&ds, &b, "n1", "engineer:git@carol.example"), "git@carol.example", "an unknown engineer's whole email");
        assert_eq!(recipient(&ds, &b, "n1", "local@n1"), "local");
        assert_eq!(recipient(&ds, &b, "n1", &format!("local@{}", "beefcafe".repeat(8))), "local on bob-laptop");
        assert_eq!(recipient(&ds, &b, "n1", "local@abcdefabcdefabcdef"), "local on abcdefabcdef", "an older node: its key's start");
    }

    /// Drones are labelled by who runs them where; ones sharing a label are numbered by start order,
    /// ended ones counted; the label a line carries stays one any node accepts.
    #[test]
    fn drones_are_labelled_by_engineer_repo_and_harness() {
        let ds = fixture();
        let labels: Vec<&str> = ds.iter().map(|d| d.designation.as_str()).collect();
        assert_eq!(labels, ["Alice · borg-ai · claude", "Bob · borg-ai · claude", "Alice · borg-ai · claude #2"]);
        assert_eq!(ds.iter().map(|d| (d.number, d.host.as_str())).collect::<Vec<_>>(), [(1, ""), (2, "bob-laptop"), (3, "")]);
        let ended = |s: &str, started| p(s, "alice@x", started, NOW - 5_000, "end", "", &[]);
        let live = |s: &str, started| p(s, "alice@x", started, NOW - 5_000, "prompt", "", &[]);
        let ds = assemble(vec![ended("e1", 1), live("l1", 2), ended("e2", 3), live("l2", 4), live("l3", 5)], vec![], &book(), NOW, |_| true, |_| false);
        let labels: Vec<&str> = ds.iter().map(|d| d.designation.as_str()).collect();
        let a = "Alice · borg-ai · claude";
        assert_eq!(labels, [a, &format!("{a} #2"), &format!("{a} #3"), &format!("{a} #4"), &format!("{a} #5")], "ended ones count: no two alike");
        // A drone keeps its label when an earlier one ends.
        let three = |first: Presence| assemble(vec![first, live("l2", 2), live("l3", 3)], vec![], &book(), NOW, |_| true, |_| false);
        let names = |ds: Vec<Drone>| ds.into_iter().map(|d| d.designation).collect::<Vec<_>>();
        assert_eq!(names(three(live("l1", 1))), names(three(ended("l1", 1))));
        // Labels told apart in case only are still two.
        let ann = Book::from_parts([("ann@x", "ann example"), ("ann2@x", "Ann Example")].map(|(e, n)| (e.to_string(), n.to_string())).into(), &[]);
        let ds =
            assemble(vec![p("s1", "ann@x", 1, NOW, "prompt", "", &[]), p("s2", "ann2@x", 2, NOW, "prompt", "", &[])], vec![], &ann, NOW, |_| true, |_| false);
        assert_eq!(names(ds), ["ann example · borg-ai · claude", "Ann Example · borg-ai · claude #2"]);
        let unknown = Presence { engineer: String::new(), repo: String::new(), ..p("u", "", 1, NOW, "prompt", "", &[]) };
        assert_eq!(label(&Book::default(), &unknown), "someone · ? · claude");
        let peer = Presence { engineer: "x\u{202E}@y".into(), repo: "r\nepo".into(), ..unknown.clone() };
        assert_eq!(label(&Book::default(), &peer), "x@y · r epo · claude", "a peer's parts are cleaned");
        // On the wire: ASCII a node of any version accepts.
        assert_eq!(wire("Alice · borg-ai · claude #2"), "Alice - borg-ai - claude 2");
        assert_eq!(wire("Jürgen Ä · app · omp"), "Jrgen - app - omp");
        assert_eq!(wire("李 · app · omp"), "app - omp");
        let from = msg::Sender { by: "s1".into(), name: wire("Jürgen Ä · borg-ai · claude #2"), harness: "claude".into(), node: "n1".into() };
        let m = Message::new(msg::TELL, &from, msg::ALL, None, NOW, "hi");
        assert!(m.well_formed() && m.name == from.name, "{m:?}");
    }

    /// The line on borg itself: a newer release (while the check is on), a member nothing syncs with and
    /// one on an older protocol with what it misses; nothing for a store without `mesh/` or members on
    /// this node's protocol.
    #[test]
    fn the_line_on_borg_itself_names_a_release_and_the_protocols_that_differ() {
        let home = std::env::temp_dir().join(format!("borg-top-version-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let newer = update::Checked { checked_ms: 1, latest: Some("99.0.0".into()), error: None };
        let current = update::Checked { latest: Some(update::VERSION.into()), ..newer.clone() };
        assert_eq!(version_line([home.as_path()], None, true), None);
        assert_eq!(version_line([home.as_path()], Some(&current), true), None);
        let release = format!("borg 99.0.0 is released, this is {}: borg update", update::VERSION);
        assert_eq!(version_line([home.as_path()], Some(&newer), true), Some(release.clone()));
        assert_eq!(version_line([home.as_path()], Some(&newer), false), None, "BORG_UPDATE_CHECK=off");

        let ours = protocol::current();
        let v = |protocol, engineer: Option<&str>| protocol::PeerVersion { borg: None, protocol, ms: 1, engineer: engineer.map(str::to_string) };
        protocol::note_version(&home, "k-same", &v(ours, Some("ann@x"))).unwrap();
        assert_eq!(version_line([home.as_path()], None, true), None, "a member on this node's protocol is no news");
        protocol::note_version(&home, "k-old", &v(ours - 1, Some("bob@x"))).unwrap();
        let mismatch = protocol::Mismatch { theirs: format!("borg/mesh/{}", ours + 1), ours: format!("borg/mesh/{ours}"), ms: 2 };
        protocol::note_mismatch(&home, "k-new", mismatch).unwrap();
        let line = version_line([home.as_path()], Some(&newer), true).unwrap();
        let old = format!("bob@x on /{} misses /{ours}: {}", ours - 1, protocol::note(ours).unwrap());
        let none = format!("nothing syncs with peer k-new (borg/mesh/{}, this node borg/mesh/{ours})", ours + 1);
        assert_eq!(line, format!("{release} · {none} · {old}"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn json_for_scripts() {
        let v = to_json_with("corp", Share::Team, &fixture(), &inbox_fixture());
        assert_eq!((v["drones"][0]["unread"].as_u64(), v["drones"][1].get("unread")), (Some(2), None));
        assert_eq!((v["messages"]["day"].as_u64(), v["messages"]["recent"][0]["kind"].as_str()), (Some(3), Some("ask")));
        assert_eq!(v["collective"], "corp");
        let d = &v["drones"];
        assert_eq!(d.as_array().unwrap().len(), 3);
        assert_eq!(d[0]["designation"], "Alice · borg-ai · claude");
        assert_eq!((d[0]["number"].as_u64(), d[1]["host"].as_str()), (Some(1), Some("bob-laptop")));
        assert_eq!(d[0]["session"], "aaaa1111-x");
        assert_eq!(d[0]["state"], "working");
        assert_eq!(d[0]["paused"], true);
        assert_eq!(d[1]["node"], "beefcafe".repeat(8));
        assert_eq!(d[1]["state"], "waiting");
        assert_eq!(d[2]["state"], "idle");
        assert_eq!(d[2]["files"], json!([]));
    }

    /// Local first: a prefix or id that matches a drone here and one of a member names the one here.
    #[test]
    fn a_name_matching_here_and_on_a_member_names_the_drone_here() {
        let local = vec![p("aaaa1111-x", "alice@x", 100, NOW - 5_000, "post_tool", "a", &[])];
        let remote = ["aaaa1111-x", "aaaa2222-z"].map(|s| presence::Remote {
            p: p(s, "bob@y", 50, NOW - 5_000, "post_tool", "b", &[]),
            key: "beefcafe".repeat(8),
            sig: String::new(),
            machine: None,
            msig: String::new(),
        });
        let ds = assemble(local, remote.into(), &Book::default(), NOW, |_| true, |_| false);
        for t in ["aaaa", "aaaa1111", "aaaa1111-x"] {
            let d = resolve(&ds, t).unwrap().unwrap();
            assert!(d.node.is_empty() && d.p.session == "aaaa1111-x", "{t}");
        }
        assert_eq!(resolve(&ds, "aaaa2").unwrap().unwrap().node, "beefcafe".repeat(8), "only a member's matches");
        assert!(!resolve(&ds, "One").unwrap().unwrap().node.is_empty(), "a number names one drone of all, wherever it runs");
    }

    /// An ended session here does not shadow a live one on a member's machine: it would never read the message.
    #[test]
    fn a_name_matching_an_ended_drone_here_and_a_live_member_names_the_live_one() {
        let local = vec![p("aaaa1111-x", "alice@x", 100, NOW - 5_000, "end", "a", &[])];
        let remote = vec![presence::Remote {
            p: p("aaaa2222-z", "bob@y", 50, NOW - 5_000, "post_tool", "b", &[]),
            key: "beefcafe".repeat(8),
            sig: String::new(),
            machine: None,
            msig: String::new(),
        }];
        let ds = assemble(local, remote, &Book::default(), NOW, |_| true, |_| false);
        let d = resolve(&ds, "aaaa").unwrap().unwrap();
        assert_eq!((d.p.session.as_str(), d.node.as_str()), ("aaaa2222-z", "beefcafe".repeat(8).as_str()), "the live one, though remote");
        assert!(resolve(&ds, "aaaa1111").unwrap().unwrap().node.is_empty(), "an ended drone is still named by its own id");
    }

    /// A label names the one drone that shows it, an ended one too, never a live one beside it.
    #[test]
    fn a_label_names_the_drone_that_shows_it_ended_or_not() {
        let ended = p("e1", "alice@x", 1, NOW - 5_000, "end", "", &[]);
        let live = p("l1", "alice@x", 2, NOW - 5_000, "prompt", "", &[]);
        let ds = assemble(vec![ended, live], vec![], &book(), NOW, |_| true, |_| false);
        assert_eq!(resolve(&ds, "Alice · borg-ai · claude").unwrap().unwrap().p.session, "e1");
        assert_eq!(resolve(&ds, "alice - borg-ai - claude #2").unwrap().unwrap().p.session, "l1");
    }

    /// The label as a message carries it (`wire`: ASCII only, at most msg.rs `NAME` characters) names
    /// its drone too; a carried form two labels share names neither.
    #[test]
    fn a_label_as_a_message_carries_it_names_its_drone() {
        let long = "Long Name ".repeat(6);
        let book = |pairs: &[(&str, &str)]| Book::from_parts(pairs.iter().map(|(e, n)| (e.to_string(), n.to_string())).collect(), &[]);
        let one = |s: &str, e: &str, started| p(s, e, started, NOW - 5_000, "prompt", "", &[]);
        let names = book(&[("j@x", "Jürgen Müller"), ("l@x", &long)]);
        let ds = assemble(vec![one("s-j", "j@x", 1), one("s-l", "l@x", 2)], vec![], &names, NOW, |_| true, |_| false);
        assert_eq!(resolve(&ds, "Jrgen Mller - borg-ai - claude").unwrap().unwrap().p.session, "s-j");
        let carried = wire(&ds[1].designation);
        assert!(carried.len() == msg::NAME && typed(&carried) != typed(&ds[1].designation), "{carried}");
        assert_eq!(resolve(&ds, &carried).unwrap().unwrap().p.session, "s-l");
        let names = book(&[("j@x", "Jürgen Müller"), ("k@x", "Jörgen Müller")]);
        let ds = assemble(vec![one("s-j", "j@x", 1), one("s-k", "k@x", 2)], vec![], &names, NOW, |_| true, |_| false);
        let err = resolve(&ds, "Jrgen Mller - borg-ai - claude").unwrap_err().to_string();
        assert!(err.contains("names 2 drones"), "{err}");
        assert_eq!(resolve(&ds, "Jörgen Müller · borg-ai · claude").unwrap().unwrap().p.session, "s-k", "the label itself names one");
    }

    /// Two machines of one long host stay apart in the drone table's ON column: the key's start stays.
    #[test]
    fn the_drone_table_keeps_twin_hosts_apart() {
        let mac = |key: &str, session: &str| {
            let machine = presence::Machine { host: "MacBook-Pro.local".into(), ..presence::Machine::default() };
            let p = p(session, "bob@y", 1, NOW - 5_000, "prompt", "", &[]);
            presence::Remote {
                p,
                key: key.repeat(64 / key.len()),
                sig: String::new(),
                machine: Some(serde_json::to_string(&machine).unwrap()),
                msig: String::new(),
            }
        };
        let remote = vec![mac("a1", "s-1"), mac("b2", "s-2")];
        let names = Book::from_parts(BTreeMap::new(), &remote);
        let ds = assemble(vec![], remote, &names, NOW, |_| true, |_| false);
        let table = drone_table(&ds, &Inbox { names, ..Inbox::default() }, NOW);
        assert!(table.contains("MacBoo… a1a1a1 ") && table.contains("MacBoo… b2b2b2 "), "{table}");
        let ds_host: Vec<&str> = ds.iter().map(|d| d.host.as_str()).collect();
        assert_eq!(ds_host, [format!("MacBook-Pro.local {}", "a1".repeat(6)), format!("MacBook-Pro.local {}", "b2".repeat(6))], "whole elsewhere");
    }

    #[test]
    fn resolves_drones_by_label_number_or_session() {
        let ds = fixture();
        assert_eq!(resolve(&ds, "Alice · borg-ai · claude").unwrap().unwrap().p.session, "aaaa1111-x");
        assert_eq!(resolve(&ds, "alice - BORG-AI - claude #2").unwrap().unwrap().p.session, "cccc3333-x", "any case, as the wire carries it");
        assert_eq!(resolve(&ds, "Alice - borg-ai - claude 2").unwrap().unwrap().p.session, "cccc3333-x", "the wire's form of #2");
        assert_eq!(resolve(&ds, "bob · borg-ai · claude").unwrap().unwrap().p.session, "bbbb2222-y");
        assert!(resolve(&ds, "Carol · borg-ai · claude").is_err());
        assert_eq!(resolve(&ds, "Two").unwrap().unwrap().p.session, "bbbb2222-y");
        assert_eq!(resolve(&ds, "two of three").unwrap().unwrap().p.session, "bbbb2222-y");
        assert_eq!(resolve(&ds, "3").unwrap().unwrap().p.session, "cccc3333-x");
        assert_eq!(resolve(&ds, "aaaa").unwrap().unwrap().p.session, "aaaa1111-x");
        assert!(resolve(&ds, "all").unwrap().is_none());
        assert!(resolve(&ds, "Four").is_err());
        assert!(resolve(&ds, "zzzz").is_err());
        // The misses keep the text borg printed when they were strings.
        assert_eq!(resolve(&ds, "Four").unwrap_err().to_string(), "no drone Four: there are 3 (`borg top`)");
        assert_eq!(resolve(&ds, "zzzz").unwrap_err(), Miss::Nobody { target: "zzzz".into() });
        assert_eq!(resolve(&ds, "zzzz").unwrap_err().to_string(), "no drone or session \"zzzz\" (`borg top`)");
        assert_eq!(
            Miss::Sessions { target: "ab\"c".into(), n: 2 }.to_string(),
            "\"ab\\\"c\" names 2 sessions: give the number or more of the session id (`borg top`)"
        );
        assert!(resolve(&ds, "aa").is_err(), "too short a prefix");
        assert!(["collective", "local"].iter().all(|w| resolve(&ds, w).unwrap().is_none()));
        assert_eq!(resolve(&ds, "bbbb").unwrap().unwrap().p.session, "bbbb2222-y", "nothing here matches: the member's");
        assert_eq!(word(21), "21");
    }
}
