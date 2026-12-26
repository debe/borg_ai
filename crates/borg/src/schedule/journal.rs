//! The jobs that ended: `jobs.jsonl` beside the queue, one line per `borg schedule run`. The live views
//! read a job from its process; this is what is left of it, for this user on this machine only.
//!
//! **What is stored** is [`Line`] and nothing else: no argument, path, directory, error text, or value of
//! the environment but the session's id. The program is a file name. The first word of a command that never
//! ran may be anything, a URL with a password too, so it is a program only if it leads to one.
//!
//! **When:** a job leaves its line in memory (late.rs) after its share is given back and its verdict is said. A process
//! that nobody waits for appends what has come together, and a view shows both. A failure that the job can see is one
//! line on stderr. A borg that was killed leaves none, nor does a run refused before this machine had a
//! scheduler directory: a refusal over broken settings creates none.
//!
//! **The file** has a stable sibling lock of its own. An append first ends a line that a power loss tore.
//! Nothing is synced per job. Lines are pruned as a prefix, by an atomic replace under the same lock, at
//! most once a day; the lock file's modification time is the day of the last try. After a break without
//! jobs, the first try goes by the last job before the break ([`expired`]), the next one by today's.
//!
//! Costs: an append is O(its lines): one byte read, one write. For a job: one small file in memory, and for a command that never ran a look along `PATH`. A prune is O(file), once a day. A view is one `stat`
//! while nothing changed, else O(tail) (recent.rs), or for the whole month O(appended) (ledger.rs). Before a job queues, its session's variables are
//! read, with several of them its ancestors too (procs.rs `ANCESTRY`), and the repository is looked up.

pub(super) mod bench;
mod ledger;
mod recent;
mod trail;

use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::os::unix::fs::{FileExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::gauge::{CpuBy, Extent, Held, PeakBy};
use super::late::{Desk, End, Intent, Kind, LateError, Shelf};
use super::store::{self, Store, Wait};
use super::usage::Run;
use super::{Demand, Spec, platform, report};
use crate::{clock, install, names, worktree};

pub(super) use ledger::{Kept, Ledger, Name, Record};
pub(crate) use recent::{Past, Recent};
pub(super) use recent::{parse, whereabouts};
pub(super) use trail::{Ending, Outcome, Trail};

#[cfg(test)]
mod tests;

/// Protocol: a reader skips lines of another version. A new field needs none; a new outcome does.
const VERSION: u32 = 1;
/// Baseline: how long a finished job is kept: a month of work to look back on.
pub(super) const KEEP_MS: u64 = 30 * clock::DAY_MS.unsigned_abs();
/// Baseline: how often old lines are looked for. Rewriting the file for every job would cost O(file) each.
const PRUNE_EVERY: Duration = Duration::from_millis(clock::DAY_MS.unsigned_abs());
/// Guard: the longest session id recorded. Harnesses use UUIDs and short words.
const SESSION_BYTES: usize = 128;

/// Text of a line, borrowed from it unless it holds an escape. A bare `Option<Cow<str>>` would copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Text<'a>(#[serde(borrow)] Cow<'a, str>);

/// A share as a line holds it. Unlike `Demand`, the queue's, it accepts a resource that a later borg adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Share {
    pub cpu: u32,
    pub memory_mib: u64,
}

impl From<Demand> for Share {
    fn from(Demand { cpu, memory_mib }: Demand) -> Self {
        Self { cpu, memory_mib }
    }
}

/// One finished job. What borg does not know is absent, never 0. Times are Unix milliseconds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Line<'a> {
    v: u32,
    /// When its job left the line: the end of the job for whoever looks back, and its age.
    pub ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<u64>,
    #[serde(borrow, default, skip_serializing_if = "Option::is_none")]
    session: Option<Text<'a>>,
    #[serde(borrow, default, skip_serializing_if = "Option::is_none")]
    harness: Option<Text<'a>>,
    #[serde(borrow, default, skip_serializing_if = "Option::is_none")]
    repo: Option<Text<'a>>,
    #[serde(borrow, default, skip_serializing_if = "Option::is_none")]
    label: Option<Text<'a>>,
    #[serde(borrow, default, skip_serializing_if = "Option::is_none")]
    program: Option<Text<'a>>,
    /// When `borg schedule run` was called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    queued_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    started_ms: Option<u64>,
    /// When the command itself ended. Processes it left behind keep the share until `released_ms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended_ms: Option<u64>,
    /// Only when this borg gave the share back itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    released_ms: Option<u64>,
    /// What it asked for by a flag, or Borg's own estimate; its memory in `share` may be another (sizing.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asked: Option<Share>,
    /// What it got.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    share: Option<Share>,
    /// The most CPUs and the most memory it held, each at any time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub largest: Option<Share>,
    /// The fewest CPUs and the least memory it held, each at any time. Only if one of them is less than in `share`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    smallest: Option<Share>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cpu_ms: Option<u64>,
    /// The most CPUs it used over about five seconds, in thousandths of one, and how that was found (gauge.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    busiest_milli: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    busiest_by: Option<CpuBy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    peak_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    peak_by: Option<PeakBy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    held_back: Option<Held>,
    /// Whether all of the job was measured. Only a job that ran has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    measured: Option<Extent>,
    /// How long it ran on idle CPUs of others, before it had a share of its own or ended (lend.rs). Its time then says
    /// little about the command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    borrowed_ms: Option<u64>,
    /// The command's own, or why it could not be executed (126, 127).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exit: Option<i32>,
    outcome: Outcome,
}

impl<'a> Line<'a> {
    /// How long the command ran, if it did.
    pub(super) fn took_ms(&self) -> Option<u64> {
        Some(self.ended_ms?.saturating_sub(self.started_ms?))
    }

    /// The run of a job that ran, and what is on record of its kind. For the replay only: not what it asked for.
    pub(super) fn ran(&self) -> Option<([Option<Cow<'a, str>>; 2], Run)> {
        let text = |text: &Option<Text<'a>>| text.as_ref().map(|text| text.0.clone());
        let run = Run {
            outcome: self.outcome,
            exit: self.exit,
            asked_mib: None,
            given: self.asked.or(self.share)?,
            peak_mib: self.peak_mib,
            peak_by: self.peak_by,
            measured: self.measured,
            client: false,
            borrowed: self.borrowed_ms.is_some(),
        };
        Some(([text(&self.repo), text(&self.program)], run))
    }
}

/// All that pruning asks of a line, whatever its version.
#[derive(Deserialize)]
struct Dated {
    ms: u64,
}

/// Leaves the line of a run that ended for the disk. Never fails: it says so on stderr.
pub(super) fn hand_over(store: &Store, desk: &Desk, spec: &Spec<'_>, trail: &Trail, outcome: Outcome) {
    let left = || -> Result<(), LateError> {
        let line = trail.line(spec, outcome, wall_ms()?);
        if line.ticket.is_none() && store.journal.parent().is_none_or(|dir| !dir.exists()) {
            return Ok(());
        }
        appendable(&store.journal)?;
        desk.put(Kind::Line, &line)
    };
    if let Err(e) = left() {
        report(format_args!("this job is missing from the finished jobs: {e}"));
    }
}

pub(super) fn wall_ms() -> io::Result<u64> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
    u64::try_from(since.as_millis()).map_err(io::Error::other)
}

/// Whether the file, if there is one, takes a line: nobody hears the process that writes it.
fn appendable(path: &Path) -> io::Result<()> {
    match OpenOptions::new().append(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        opened => regular(&opened?.metadata()?),
    }
}

fn regular(meta: &std::fs::Metadata) -> io::Result<()> {
    if meta.is_file() { Ok(()) } else { Err(store::invalid("not a regular file")) }
}

/// Appends the lines that wait on `shelf`, each once, also if an earlier writer came to its end on the way.
pub(super) fn write(shelf: &Shelf, path: &Path) -> io::Result<()> {
    if shelf.names(Kind::Line)?.is_empty() {
        return Ok(());
    }
    let lock = store::lock(path, Wait::Release)?;
    forget_written(shelf, path)?;
    let earlier = write_all(shelf, path)?;
    pruned(&lock.0, path, earlier, wall_ms()?)
}

/// Removes the lines that the last writer appended before it came to its end.
fn forget_written(shelf: &Shelf, path: &Path) -> io::Result<()> {
    let Some(intent) = shelf.intent(Kind::Line)? else { return Ok(()) };
    let lines = waiting(shelf, &intent.names)?;
    let there = since(path, intent.after)?;
    shelf.forget(Kind::Line, lines.iter().take(leading(&there, &lines)).map(|(name, _)| name))
}

/// Returns the length of the file before the lines.
fn write_all(shelf: &Shelf, path: &Path) -> io::Result<u64> {
    let names = shelf.names(Kind::Line)?;
    let lines = waiting(shelf, &names)?;
    let end = open(path)?.metadata()?;
    let after = Some(End { device: end.dev(), inode: end.ino(), len: end.len() });
    shelf.intend(Kind::Line, &Intent { names: names.clone(), after })?;
    let earlier = append(path, &joined(lines.iter().map(|(_, line)| line.as_slice())))?;
    // Also those that are no lines of Borg's.
    shelf.forget(Kind::Line, &names)?;
    Ok(earlier)
}

/// Those of `names` that are still there and lines of Borg's.
fn waiting(shelf: &Shelf, names: &[String]) -> io::Result<Vec<(String, Vec<u8>)>> {
    let line = |name: &String| shelf.read(name).transpose().map(|line| line.map(|line| (name.clone(), line)));
    names.iter().filter_map(line).filter(|line| line.as_ref().map_or(true, |(_, line)| parse(line).is_some())).collect()
}

/// What was appended to the file since it ended at `end`; all of it if it is another one by now.
fn since(path: &Path, end: Option<End>) -> io::Result<Vec<u8>> {
    let (mut file, meta) = match store::reader(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        opened => opened?,
    };
    let same = |end: &End| (end.device, end.inode) == (meta.dev(), meta.ino()) && end.len <= meta.len();
    file.seek(SeekFrom::Start(end.filter(same).map_or(0, |end| end.len)))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// How many of `lines` are in `there`. They were appended in this order, so only the first ones can be.
fn leading(there: &[u8], lines: &[(String, Vec<u8>)]) -> usize {
    let mut there = there.split(|&b| b == b'\n');
    lines.iter().take_while(|(_, line)| there.any(|found| found == line)).count()
}

/// The line end in front is for a torn last line only.
fn joined<'l>(lines: impl Iterator<Item = &'l [u8]>) -> Vec<u8> {
    let mut bytes = vec![b'\n'];
    for line in lines {
        bytes.extend_from_slice(line);
        bytes.push(b'\n');
    }
    bytes
}

/// Removes old lines among the first `earlier` bytes, once a day.
fn pruned(lock: &File, path: &Path, earlier: u64, now: u64) -> io::Result<()> {
    if due(lock, UNIX_EPOCH + Duration::from_millis(now))? { prune(path, earlier, now) } else { Ok(()) }
}

/// Private from the moment it exists: nobody else can open it before `append` looks at its mode.
fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).append(true).create(true).mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
}

/// Adds `lines`, which start with a line end that only a torn file needs. Returns the length before it.
fn append(path: &Path, lines: &[u8]) -> io::Result<u64> {
    let mut file = open(path)?;
    let meta = file.metadata()?;
    regular(&meta)?;
    if meta.mode() & 0o077 != 0 {
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    let torn = match meta.len().checked_sub(1) {
        None => false,
        Some(last) => {
            let mut byte = [0];
            file.read_exact_at(&mut byte, last)?;
            byte != *b"\n"
        }
    };
    file.write_all(lines.get(usize::from(!torn)..).unwrap_or_default())?;
    Ok(meta.len())
}

/// Whether the last try is a day away, and marks this one. A clock that was ahead and then set back leaves a
/// mark in the future: a day away in that direction counts too, or nothing would be pruned until then.
fn due(lock: &File, now: SystemTime) -> io::Result<bool> {
    let last = lock.metadata()?.modified()?;
    let away = now.duration_since(last).unwrap_or_else(|ahead| ahead.duration());
    if away < PRUNE_EVERY {
        return Ok(false);
    }
    // Before the try: one that fails is not repeated for every job.
    lock.set_modified(now)?;
    Ok(true)
}

/// Drops what is too old of the first `earlier` bytes; what was just appended is after them.
fn prune(path: &Path, earlier: u64, now: u64) -> io::Result<()> {
    let bytes = std::fs::read(path)?;
    let before = usize::try_from(earlier).ok().and_then(|n| bytes.get(..n)).unwrap_or_default();
    match bytes.get(expired(before, now)..) {
        Some(kept) if kept.len() < bytes.len() => store::replace(path, kept),
        _ => Ok(()),
    }
}

/// How many of the first bytes are lines past `KEEP_MS`. Lines are in the order they were written, so only a
/// prefix can be: everything up to the last old line before the first recent one. A line without a date, or
/// from the future, is as old as the lines after it.
///
/// Age counts from the last job before this one, not from now: a clock that just jumped ahead makes every
/// line look old. The jump has to last until the next try, a day later, to count as time that passed.
fn expired(bytes: &[u8], now: u64) -> usize {
    let dated = |line: &[u8]| serde_json::from_slice::<Dated>(line).ok().map(|d| d.ms);
    let Some(last) = bytes.rsplit(|&b| b == b'\n').find_map(dated) else { return 0 };
    let cutoff = last.min(now).saturating_sub(KEEP_MS);
    let (mut at, mut cut) = (0, 0);
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        at += line.len();
        match dated(line) {
            Some(ms) if ms < cutoff => cut = at,
            Some(ms) if ms <= now => break,
            _ => {}
        }
    }
    cut
}

/// The session's id, unless the variable holds something else: only what ids are made of, so no path.
pub(super) fn session(id: &str) -> Option<&str> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':');
    (!id.is_empty() && id.len() <= SESSION_BYTES && id.bytes().all(plain)).then_some(id)
}

/// The file name of the program. If it did not run, `word` may as well be a command line in quotes, an
/// assignment, a URL or a directory: it counts only when it leads to an executable file.
fn program(word: &OsStr, ran: bool) -> Option<String> {
    let path = Path::new(word);
    let found = || match word.to_str() {
        Some(name) if !name.contains('/') => install::which(name).is_some(),
        _ => install::executable(path),
    };
    if ran || found() { file_name(path) } else { None }
}

fn file_name(path: &Path) -> Option<String> {
    Some(names::clean(&path.file_name()?.to_string_lossy())).filter(|name| !name.is_empty())
}

/// The repository `dir` is in, by the name of its main work tree, or of the directory that holds its hidden
/// bare one; None outside one. A home directory that is one is named after its owner, so it has none either.
pub(super) fn repo(dir: &Path) -> Option<String> {
    let (_, common) = worktree::git_dirs(dir)?;
    let around = common.parent()?;
    // `.git` itself, or what a `.git` file beside it points at. Convention: `.bare` also without that file.
    let inside = common.file_name() == Some(OsStr::new(".bare")) || worktree::git_dirs(around).is_some_and(|(root, git)| root == around && git == common);
    if !inside {
        // A bare repository or a submodule.
        return file_name(&common).map(|name| name.strip_suffix(".git").map(str::to_owned).unwrap_or(name));
    }
    let home = std::env::var_os("HOME").and_then(|home| Path::new(&home).canonicalize().ok());
    if home.as_deref() == Some(around) { None } else { file_name(around) }
}
